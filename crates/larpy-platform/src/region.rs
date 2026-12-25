//! Native Windows screen-region selection overlay.
//!
//! The flow is deliberately frozen-desktop based so the overlay never captures
//! itself:
//! 1. Capture the entire virtual desktop (all monitors, physical pixels).
//! 2. Build a dimmed copy of the frozen frame.
//! 3. Show a borderless topmost window covering the virtual desktop that paints
//!    the dimmed frame, with the un-dimmed selection rectangle on top.
//! 4. On mouse release, crop the frozen frame and save a PNG.
//! 5. Escape / right click cancels; display changes abort cleanly.

#![cfg(target_os = "windows")]

use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;
use std::sync::Once;

use larpy_core::LarpyError;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreatePen, CreateSolidBrush,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, GetDIBits, GetStockObject,
    InvalidateRect, Rectangle, ReleaseDC, SelectObject, SetBkMode, SetTextColor, StretchDIBits,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DEFAULT_GUI_FONT, DIB_RGB_COLORS, DT_LEFT, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, HDC, HGDIOBJ, NULL_BRUSH, PAINTSTRUCT, PS_SOLID, SRCCOPY,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowThreadProcessId, LoadCursorW, PostQuitMessage, RegisterClassExW, SetCursor,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, CS_HREDRAW,
    CS_VREDRAW, GWLP_USERDATA, HCURSOR, HICON, HMENU, HWND_TOPMOST, IDC_CROSS, MA_ACTIVATE, MSG,
    SWP_SHOWWINDOW, SW_SHOW, WM_CLOSE, WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WM_SETCURSOR,
    WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::screen::RegionCaptureOutcome;

static DPI_INIT: Once = Once::new();

/// Ask Windows for per-monitor-v2 DPI awareness before we query virtual desktop
/// metrics or create the overlay window. Safe to call more than once.
pub fn init_dpi_awareness() {
    DPI_INIT.call_once(|| unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverlayOutcome {
    Pending,
    Selected,
    Cancelled,
    DisplayChanged,
}

struct OverlayState {
    width: i32,
    height: i32,
    original: Vec<u8>,
    dimmed: Vec<u8>,
    dragging: bool,
    start: (i32, i32),
    current: (i32, i32),
    selection: Option<(i32, i32, i32, i32)>,
    outcome: OverlayOutcome,
    cross_cursor: HCURSOR,
}

impl OverlayState {
    fn active_rect(&self) -> Option<(i32, i32, i32, i32)> {
        if self.dragging {
            normalize_rect(self.start, self.current)
        } else {
            self.selection
        }
    }
}

fn normalize_rect(a: (i32, i32), b: (i32, i32)) -> Option<(i32, i32, i32, i32)> {
    let x1 = a.0.min(b.0);
    let y1 = a.1.min(b.1);
    let x2 = a.0.max(b.0);
    let y2 = a.1.max(b.1);
    let width = x2 - x1;
    let height = y2 - y1;
    if width >= 3 && height >= 3 {
        Some((x1, y1, width, height))
    } else {
        None
    }
}

fn clamp_point(state: &OverlayState, x: i32, y: i32) -> (i32, i32) {
    (
        x.clamp(0, state.width.saturating_sub(1)),
        y.clamp(0, state.height.saturating_sub(1)),
    )
}

fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    let value = lparam.0;
    let x = (value & 0xFFFF) as i16 as i32;
    let y = ((value >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

fn bitmap_info(width: i32, height: i32, top_down: bool) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: if top_down { -height } else { height },
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [windows::Win32::Graphics::Gdi::RGBQUAD::default()],
    }
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
    if pointer.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *pointer;

    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut paint);
            paint_overlay(hdc, state);
            let _ = EndPaint(hwnd, &paint);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            SetCursor(state.cross_cursor);
            LRESULT(1)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            let clamped = clamp_point(state, x, y);
            state.dragging = true;
            state.start = clamped;
            state.current = clamped;
            state.selection = None;
            SetCapture(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if state.dragging {
                let (x, y) = lparam_xy(lparam);
                state.current = clamp_point(state, x, y);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if state.dragging {
                let (x, y) = lparam_xy(lparam);
                state.current = clamp_point(state, x, y);
                state.dragging = false;
                let _ = ReleaseCapture();
                if let Some(rect) = normalize_rect(state.start, state.current) {
                    state.selection = Some(rect);
                    state.outcome = OverlayOutcome::Selected;
                    PostQuitMessage(0);
                } else {
                    state.selection = None;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if (wparam.0 as u32 & 0xFFFF) as u16 == VK_ESCAPE.0 {
                if state.dragging {
                    state.dragging = false;
                    let _ = ReleaseCapture();
                }
                state.outcome = OverlayOutcome::Cancelled;
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            if state.dragging {
                state.dragging = false;
                let _ = ReleaseCapture();
            }
            state.outcome = OverlayOutcome::Cancelled;
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_CLOSE => {
            if state.dragging {
                state.dragging = false;
                let _ = ReleaseCapture();
            }
            state.outcome = OverlayOutcome::Cancelled;
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            state.outcome = OverlayOutcome::DisplayChanged;
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_overlay(hdc: HDC, state: &OverlayState) {
    let bmi = bitmap_info(state.width, state.height, true);
    let _ = StretchDIBits(
        hdc,
        0,
        0,
        state.width,
        state.height,
        0,
        0,
        state.width,
        state.height,
        Some(state.dimmed.as_ptr() as *const c_void),
        &bmi,
        DIB_RGB_COLORS,
        SRCCOPY,
    );

    let Some((sx, sy, sw, sh)) = state.active_rect() else {
        return;
    };

    // Draw the selected region from the bright frozen frame.
    let _ = StretchDIBits(
        hdc,
        sx,
        sy,
        sw,
        sh,
        sx,
        sy,
        sw,
        sh,
        Some(state.original.as_ptr() as *const c_void),
        &bmi,
        DIB_RGB_COLORS,
        SRCCOPY,
    );

    let pen = CreatePen(PS_SOLID, 2, rgb(0x4f, 0xd8, 0xc8));
    let old_pen = SelectObject(hdc, HGDIOBJ(pen.0));
    let hollow = GetStockObject(NULL_BRUSH);
    let old_brush = SelectObject(hdc, hollow);
    let _ = Rectangle(hdc, sx, sy, sx + sw, sy + sh);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    let _ = DeleteObject(HGDIOBJ(pen.0));

    // Dimension badge inside/above the selection.
    let label = format!("{sw} × {sh}");
    let mut wide: Vec<u16> = label.encode_utf16().collect();
    let badge_w = ((label.chars().count() as i32) * 9 + 20).max(92);
    let badge_h = 26;
    let bx = sx.min((state.width - badge_w).max(0));
    let by = if sy >= badge_h + 6 {
        sy - badge_h - 4
    } else {
        sy + 6
    };
    let badge = RECT {
        left: bx,
        top: by,
        right: bx + badge_w,
        bottom: by + badge_h,
    };
    let brush = CreateSolidBrush(rgb(0x0a, 0x10, 0x16));
    let _ = FillRect(hdc, &badge, brush);
    let _ = DeleteObject(HGDIOBJ(brush.0));
    let border = RECT {
        left: bx,
        top: by,
        right: bx + badge_w,
        bottom: by + 1,
    };
    let accent_brush = CreateSolidBrush(rgb(0x4f, 0xd8, 0xc8));
    let _ = FillRect(hdc, &border, accent_brush);
    let _ = DeleteObject(HGDIOBJ(accent_brush.0));

    let old_font = SelectObject(hdc, GetStockObject(DEFAULT_GUI_FONT));
    let _ = SetBkMode(hdc, TRANSPARENT);
    let _ = SetTextColor(hdc, rgb(0xe9, 0xf0, 0xf4));
    let mut rect = RECT {
        left: bx + 8,
        top: by + 3,
        right: bx + badge_w - 4,
        bottom: by + badge_h - 2,
    };
    let _ = DrawTextW(
        hdc,
        &mut wide,
        &mut rect,
        DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
    );
    SelectObject(hdc, old_font);
}

struct FrozenDesktop {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    /// Top-down BGRA pixels of the full virtual desktop.
    pixels: Vec<u8>,
}

unsafe fn capture_virtual_desktop() -> Result<FrozenDesktop, LarpyError> {
    let x = GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_XVIRTUALSCREEN);
    let y = GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_YVIRTUALSCREEN);
    let width = GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CXVIRTUALSCREEN);
    let height = GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CYVIRTUALSCREEN);
    if width <= 0 || height <= 0 {
        return Err(LarpyError::Capture(
            "Windows reported an invalid virtual desktop size.".into(),
        ));
    }
    let byte_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| LarpyError::Capture("The desktop is too large to capture.".into()))?;
    if byte_len > 600_000_000 {
        return Err(LarpyError::Capture(
            "The combined desktop is too large to capture safely.".into(),
        ));
    }

    let screen_dc = GetDC(HWND::default());
    if screen_dc.is_invalid() {
        return Err(LarpyError::Capture(
            "Windows did not provide a desktop device context.".into(),
        ));
    }
    let memory_dc = CreateCompatibleDC(screen_dc);
    let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
    if memory_dc.is_invalid() || bitmap.is_invalid() {
        if !memory_dc.is_invalid() {
            let _ = DeleteDC(memory_dc);
        }
        if !bitmap.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        let _ = ReleaseDC(HWND::default(), screen_dc);
        return Err(LarpyError::Capture(
            "Could not allocate the frozen desktop buffer.".into(),
        ));
    }
    let old = SelectObject(memory_dc, HGDIOBJ(bitmap.0));
    let blt = BitBlt(memory_dc, 0, 0, width, height, screen_dc, x, y, SRCCOPY);

    let mut pixels = vec![0u8; byte_len];
    let result = if blt.is_ok() {
        let mut bmi = bitmap_info(width, height, true);
        let lines = GetDIBits(
            memory_dc,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr() as *mut c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if lines == 0 {
            Err(LarpyError::Capture(
                "Windows could not read the frozen desktop pixels.".into(),
            ))
        } else {
            let mut index = 0usize;
            while index + 3 < pixels.len() {
                pixels[index + 3] = 255;
                index += 4;
            }
            Ok(FrozenDesktop {
                x,
                y,
                width,
                height,
                pixels,
            })
        }
    } else {
        Err(LarpyError::Capture(
            "Windows could not copy the desktop image (BitBlt failed).".into(),
        ))
    };

    SelectObject(memory_dc, old);
    let _ = DeleteObject(HGDIOBJ(bitmap.0));
    let _ = DeleteDC(memory_dc);
    let _ = ReleaseDC(HWND::default(), screen_dc);
    result
}

fn dim_pixels(pixels: &[u8]) -> Vec<u8> {
    let mut dimmed = pixels.to_vec();
    let mut index = 0usize;
    while index + 3 < dimmed.len() {
        dimmed[index] = ((dimmed[index] as u16) * 46 / 100) as u8;
        dimmed[index + 1] = ((dimmed[index + 1] as u16) * 46 / 100) as u8;
        dimmed[index + 2] = ((dimmed[index + 2] as u16) * 46 / 100) as u8;
        dimmed[index + 3] = 255;
        index += 4;
    }
    dimmed
}

fn crop_frozen(
    pixels: &[u8],
    desktop_width: i32,
    desktop_height: i32,
    rect: (i32, i32, i32, i32),
    output: &Path,
) -> Result<(), LarpyError> {
    let (sx, sy, sw, sh) = rect;
    if sx < 0 || sy < 0 || sw <= 0 || sh <= 0 || sx + sw > desktop_width || sy + sh > desktop_height
    {
        return Err(LarpyError::Capture(
            "The selected region was outside the captured desktop.".into(),
        ));
    }
    let mut rgba = Vec::with_capacity((sw as usize) * (sh as usize) * 4);
    for row in sy..(sy + sh) {
        let start = ((row as usize) * (desktop_width as usize) + sx as usize) * 4;
        for col in 0..sw as usize {
            let offset = start + col * 4;
            rgba.push(pixels[offset + 2]);
            rgba.push(pixels[offset + 1]);
            rgba.push(pixels[offset]);
            rgba.push(255);
        }
    }
    let image = image::RgbaImage::from_raw(sw as u32, sh as u32, rgba).ok_or_else(|| {
        LarpyError::Capture("Could not assemble the cropped screen region.".into())
    })?;
    image.save(output).map_err(|error| {
        LarpyError::Capture(format!("Could not save the captured region: {error}"))
    })?;
    Ok(())
}

/// Force the topmost overlay into the foreground even when L.A.R.P.Y. was
/// triggered by a global hotkey while another application was active.
unsafe fn activate_overlay(hwnd: HWND) {
    let current_thread = GetCurrentThreadId();
    let foreground = GetForegroundWindow();
    let foreground_thread = if foreground.0 != 0 {
        GetWindowThreadProcessId(foreground, None)
    } else {
        0
    };
    let attached = foreground_thread != 0
        && foreground_thread != current_thread
        && AttachThreadInput(current_thread, foreground_thread, true).as_bool();
    let _ = BringWindowToTop(hwnd);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(hwnd);
    if attached {
        let _ = AttachThreadInput(current_thread, foreground_thread, false);
    }
}

pub fn capture_region_windows(output: &Path) -> Result<RegionCaptureOutcome, LarpyError> {
    init_dpi_awareness();
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            LarpyError::Capture(format!("Could not prepare the capture folder: {error}"))
        })?;
    }

    let desktop = unsafe { capture_virtual_desktop()? };
    let dimmed = dim_pixels(&desktop.pixels);

    let hinstance = unsafe {
        GetModuleHandleW(None)
            .map(|module| HINSTANCE(module.0))
            .unwrap_or(HINSTANCE(0))
    };
    let class_name = w!("LarpyRegionOverlay");
    let cross_cursor = unsafe { LoadCursorW(HINSTANCE(0), IDC_CROSS).unwrap_or(HCURSOR(0)) };

    unsafe {
        let window_class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(overlay_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: HICON(0),
            hCursor: cross_cursor,
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(0),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: class_name,
            hIconSm: HICON(0),
        };
        if RegisterClassExW(&window_class) == 0 {
            // If the class already exists from an earlier capture in this
            // process, CreateWindowExW below still works. Otherwise report.
            let error = windows::Win32::Foundation::GetLastError();
            if error.0 != 1410 {
                return Err(LarpyError::Capture(format!(
                    "Could not register the Windows selection overlay (error {}).",
                    error.0
                )));
            }
        }

        let state = Box::into_raw(Box::new(OverlayState {
            width: desktop.width,
            height: desktop.height,
            original: desktop.pixels,
            dimmed,
            dragging: false,
            start: (0, 0),
            current: (0, 0),
            selection: None,
            outcome: OverlayOutcome::Pending,
            cross_cursor,
        }));

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!("L.A.R.P.Y. — Select a region (Esc to cancel)"),
            WS_POPUP,
            desktop.x,
            desktop.y,
            desktop.width,
            desktop.height,
            HWND::default(),
            HMENU(0),
            hinstance,
            Some(state as *const c_void),
        );
        if hwnd.0 == 0 {
            let error = windows::Win32::Foundation::GetLastError();
            drop(Box::from_raw(state));
            return Err(LarpyError::Capture(format!(
                "Could not create the Windows selection overlay (error {}).",
                error.0
            )));
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            desktop.x,
            desktop.y,
            desktop.width,
            desktop.height,
            SWP_SHOWWINDOW,
        );
        activate_overlay(hwnd);
        let _ = InvalidateRect(hwnd, None, false);

        let mut message = MSG::default();
        let mut message_error: Option<u32> = None;
        loop {
            let status = GetMessageW(&mut message, HWND::default(), 0, 0);
            if status.0 > 0 {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            } else {
                if status.0 < 0 {
                    message_error = Some(windows::Win32::Foundation::GetLastError().0);
                }
                break;
            }
        }

        let outcome = (*state).outcome;
        let selection = (*state).selection;
        let _ = DestroyWindow(hwnd);

        let result = if let Some(code) = message_error {
            Err(LarpyError::Capture(format!(
                "The Windows selection overlay message loop failed (error {code}). Try again."
            )))
        } else {
            match outcome {
                OverlayOutcome::Selected => match selection {
                    Some(rect) => crop_frozen(
                        &(*state).original,
                        desktop.width,
                        desktop.height,
                        rect,
                        output,
                    )
                    .map(|()| RegionCaptureOutcome::Captured {
                        width: rect.2 as u32,
                        height: rect.3 as u32,
                    }),
                    None => Err(LarpyError::Capture("No screen region was selected.".into())),
                },
                OverlayOutcome::Pending | OverlayOutcome::Cancelled => {
                    Ok(RegionCaptureOutcome::Cancelled)
                }
                OverlayOutcome::DisplayChanged => Err(LarpyError::Capture(
                    "The display configuration changed while selecting a region. Try again.".into(),
                )),
            }
        };
        drop(Box::from_raw(state));
        result
    }
}
