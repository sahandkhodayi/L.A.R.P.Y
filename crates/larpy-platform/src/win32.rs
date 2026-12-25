//! Win32 window-control helpers shared by capture and global hotkeys.
//! Only compiled on native Windows builds.

use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetSystemMetrics, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_RESTORE, SW_SHOW,
    WINDOWPLACEMENT,
};

pub fn enable_per_monitor_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

struct EnumState {
    process_id: u32,
    found: Vec<HWND>,
}

unsafe extern "system" fn enum_own_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam.0 as *mut EnumState);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != state.process_id {
        return BOOL(1);
    }
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 || len > 512 {
        return BOOL(1);
    }
    let mut buffer = vec![0u16; len as usize + 1];
    let copied = GetWindowTextW(hwnd, &mut buffer);
    if copied <= 0 {
        return BOOL(1);
    }
    let title = String::from_utf16_lossy(&buffer[..copied as usize]).to_ascii_uppercase();
    if title.contains("L.A.R.P.Y.") {
        state.found.push(hwnd);
    }
    BOOL(1)
}

/// Top-level windows belonging to this process whose title is L.A.R.P.Y.'s main window.
pub fn own_main_windows() -> Vec<HWND> {
    let mut state = EnumState {
        process_id: unsafe { GetCurrentProcessId() },
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_own_window),
            LPARAM((&mut state as *mut EnumState) as isize),
        );
    }
    state.found
}

pub fn hide_own_windows() -> bool {
    let windows = own_main_windows();
    let mut hid_any = false;
    for hwnd in windows {
        unsafe {
            if IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_HIDE);
                hid_any = true;
            }
        }
    }
    hid_any
}

pub fn restore_own_windows() -> bool {
    let windows = own_main_windows();
    let Some(hwnd) = windows.first().copied() else {
        return false;
    };
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let mut placement = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            let _ =
                windows::Win32::UI::WindowsAndMessaging::GetWindowPlacement(hwnd, &mut placement);
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

pub fn toggle_own_window_visibility() -> bool {
    let windows = own_main_windows();
    let Some(hwnd) = windows.first().copied() else {
        return false;
    };
    unsafe {
        if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_HIDE);
        } else {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
    true
}

pub fn ensure_window_on_screen(x: i32, y: i32, width: u32, height: u32) -> (i32, i32) {
    let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
    if vw <= 0 || vh <= 0 {
        return (x, y);
    }
    let w = width as i32;
    let h = height as i32;
    let fully_offscreen = x + w <= vx || x >= vx + vw || y + h <= vy || y >= vy + vh;
    if fully_offscreen {
        return (vx + (vw - w).max(0) / 2, vy + (vh - h).max(0) / 2);
    }
    let clamped_x = if w >= vw {
        vx
    } else {
        x.clamp(vx, vx + vw - w)
    };
    let clamped_y = if h >= vh {
        vy
    } else {
        y.clamp(vy, vy + vh - h)
    };
    (clamped_x, clamped_y)
}

// Keep unused import production-safe if a helper is trimmed later.
#[allow(dead_code)]
fn _keep_rect(_: RECT) {}
