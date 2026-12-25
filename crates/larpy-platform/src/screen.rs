//! Local screen capture (explicit user action only).
//!
//! Windows uses a native frozen-desktop region selection overlay covering the
//! full virtual desktop (multi-monitor + per-monitor DPI aware). Linux/WSLg
//! uses native CLI tools where available; WSLg cannot capture Windows-host
//! applications and reports that clearly.

#[cfg(not(target_os = "windows"))]
use std::io::Read;
use std::path::Path;
#[cfg(not(target_os = "windows"))]
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use larpy_core::LarpyError;

pub const REGION_CAPTURE_TIMEOUT: Duration = Duration::from_secs(180);
const FULLSCREEN_CAPTURE_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenCaptureInfo {
    pub supported: bool,
    pub methods: Vec<String>,
    pub notes: Vec<String>,
}

/// Outcome of an interactive region selection request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionCaptureOutcome {
    /// A region was selected and written to the output path.
    Captured { width: u32, height: u32 },
    /// The user cancelled (Escape / right click).
    Cancelled,
}

#[cfg(not(target_os = "windows"))]
fn captured_outcome(output: &Path) -> RegionCaptureOutcome {
    let (width, height) = image::image_dimensions(output).unwrap_or((0, 0));
    RegionCaptureOutcome::Captured { width, height }
}

pub fn screen_capture_info() -> ScreenCaptureInfo {
    #[cfg(target_os = "windows")]
    {
        ScreenCaptureInfo {
            supported: true,
            methods: vec!["Windows native region overlay (frozen virtual desktop)".into()],
            notes: vec![
                "L.A.R.P.Y. hides its window, freezes all monitors, and lets you drag a region. Press Esc or right-click to cancel."
                    .into(),
                "Multi-monitor and per-monitor DPI layouts are captured in physical pixels; the selection overlay is never included in the crop."
                    .into(),
            ],
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let env: std::collections::HashMap<String, String> = std::env::vars().collect();
        let path = path_env();
        capture_info_for(&env, &path, is_wsl_environment())
    }
}

#[cfg(not(target_os = "windows"))]
fn capture_info_for(
    env: &std::collections::HashMap<String, String>,
    path: &std::ffi::OsStr,
    is_wsl: bool,
) -> ScreenCaptureInfo {
    let mut notes = Vec::new();
    if is_wsl {
        notes.push(
            "WSLg cannot capture arbitrary Windows-host application windows. Import an image instead, or run L.A.R.P.Y. natively on Windows for the native region selector."
                .into(),
        );
        return ScreenCaptureInfo {
            supported: false,
            methods: Vec::new(),
            notes,
        };
    }
    let mut methods = Vec::new();
    let wayland = env
        .get("WAYLAND_DISPLAY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    if wayland {
        let has_slurp = find_in_path("slurp", path).is_some();
        let has_grim = find_in_path("grim", path).is_some();
        if has_slurp && has_grim {
            methods.push("slurp + grim region selection (Wayland)".to_string());
        } else {
            notes.push(
                "Wayland region capture needs both slurp and grim (for example `sudo apt install slurp grim`)."
                    .into(),
            );
        }
    }
    if find_in_path("scrot", path).is_some() {
        methods.push("scrot -s region selection (X11)".to_string());
    }
    if !wayland && find_in_path("maim", path).is_some() {
        methods.push("maim -s region selection (X11)".to_string());
    }
    if !wayland && find_in_path("import", path).is_some() {
        methods.push("ImageMagick import region selection (X11)".to_string());
    }
    if methods.is_empty() {
        notes.push(
            "Install slurp + grim (Wayland) or scrot / maim / ImageMagick import (X11) to enable region capture. Image import and local preview always work."
                .into(),
        );
    }
    if wayland && !methods.is_empty() {
        notes.push(
            "Wayland session: region selection uses slurp + grim. X11-only tools may not see the screen."
                .into(),
        );
    }
    ScreenCaptureInfo {
        supported: !methods.is_empty(),
        methods,
        notes,
    }
}

pub fn is_wsl_environment() -> bool {
    if std::env::var_os("WSL_DISTRO_NAME").is_some() || std::env::var_os("WSL_INTEROP").is_some() {
        return true;
    }
    std::fs::read_to_string("/proc/version")
        .map(|v| {
            let lower = v.to_ascii_lowercase();
            lower.contains("microsoft") && lower.contains("wsl")
        })
        .unwrap_or(false)
}

fn path_env() -> std::ffi::OsString {
    std::env::var_os("PATH").unwrap_or_default()
}

#[cfg(not(target_os = "windows"))]
fn find_in_path(tool: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    for directory in std::env::split_paths(path) {
        let candidate = directory.join(tool);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Capture the full screen to a PNG at `output` after explicit user request.
pub fn capture_fullscreen_png(output: &Path) -> Result<(), LarpyError> {
    capture_with_path(output, &path_env())
}

pub fn capture_with_path(output: &Path, path: &std::ffi::OsStr) -> Result<(), LarpyError> {
    prepare_output_path(output)?;
    #[cfg(target_os = "windows")]
    {
        let _ = path;
        let output_escaped = output.to_string_lossy().replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $v=[System.Windows.Forms.SystemInformation]::VirtualScreen; $bmp=New-Object System.Drawing.Bitmap $v.Width,$v.Height; $g=[System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($v.Location,[System.Drawing.Point]::Empty,$v.Size); $bmp.Save('{output_escaped}',[System.Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $bmp.Dispose()"
        );
        let mut command = Command::new("powershell");
        command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        match run_with_timeout(&mut command, FULLSCREEN_CAPTURE_TIMEOUT) {
            Ok(true) if output.is_file() && file_nonempty(output) => Ok(()),
            Ok(true) => Err(LarpyError::Capture(
                "Screen capture reported success but produced no image.".into(),
            )),
            Ok(false) => Err(LarpyError::Capture(
                "Windows screen capture failed. Check desktop session permissions and try again."
                    .into(),
            )),
            Err(error) => Err(LarpyError::Capture(format!(
                "Windows screen capture could not run: {error}"
            ))),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let env: std::collections::HashMap<String, String> = std::env::vars().collect();
        if is_wsl_environment() {
            return Err(LarpyError::Capture(
                "Screen capture is not available from this WSLg session (WSLg cannot capture Windows-host applications). Import an image instead, or run L.A.R.P.Y. natively on Windows.".into(),
            ));
        }
        let candidates = linux_fullscreen_order(&env);
        let mut tried = Vec::new();
        for tool in candidates {
            let Some(executable) = find_in_path(tool, path) else {
                continue;
            };
            tried.push(tool);
            let mut command = Command::new(&executable);
            match tool {
                "grim" => {
                    command.arg(output);
                }
                "gnome-screenshot" => {
                    command.args(["-f", &output.to_string_lossy()]);
                }
                "scrot" => {
                    command.arg(output);
                }
                "maim" => {
                    command.arg(output);
                }
                "import" => {
                    command.args(["-window", "root", &output.to_string_lossy()]);
                }
                _ => continue,
            }
            match run_with_timeout(&mut command, FULLSCREEN_CAPTURE_TIMEOUT) {
                Ok(true) if output.is_file() && file_nonempty(output) => return Ok(()),
                Ok(true) => {
                    let _ = std::fs::remove_file(output);
                    return Err(LarpyError::Capture(format!(
                        "Screen capture tool {tool} reported success but produced no image."
                    )));
                }
                Ok(false) => {
                    let _ = std::fs::remove_file(output);
                    continue;
                }
                Err(error) => {
                    let _ = std::fs::remove_file(output);
                    return Err(LarpyError::Capture(format!(
                        "Screen capture tool {tool} failed: {error}"
                    )));
                }
            }
        }
        if tried.is_empty() {
            Err(LarpyError::Capture(
                "No supported screen capture tool was found. Install grim (Wayland) or scrot/maim/ImageMagick import (X11), or import an image instead.".into(),
            ))
        } else {
            Err(LarpyError::Capture(format!(
                "Screen capture failed with {} different capture tools. Check display permissions, or import an image instead.",
                tried.len()
            )))
        }
    }
}

/// Interactive region selection. The caller must hide L.A.R.P.Y.'s main window
/// first on Windows so the frozen desktop does not contain the assistant.
pub fn capture_region_png(output: &Path) -> Result<RegionCaptureOutcome, LarpyError> {
    capture_region_with_path(output, &path_env())
}

pub fn capture_region_with_path(
    output: &Path,
    path: &std::ffi::OsStr,
) -> Result<RegionCaptureOutcome, LarpyError> {
    prepare_output_path(output)?;
    #[cfg(target_os = "windows")]
    {
        let _ = path;
        crate::region::capture_region_windows(output)
    }
    #[cfg(not(target_os = "windows"))]
    {
        capture_region_linux(output, path)
    }
}

#[cfg(not(target_os = "windows"))]
fn capture_region_linux(
    output: &Path,
    path: &std::ffi::OsStr,
) -> Result<RegionCaptureOutcome, LarpyError> {
    let env: std::collections::HashMap<String, String> = std::env::vars().collect();
    if is_wsl_environment() {
        return Err(LarpyError::Capture(
            "Region capture is not available from this WSLg session: WSLg cannot capture arbitrary Windows-host applications. Import an image instead, or run L.A.R.P.Y. natively on Windows for the native region selector.".into(),
        ));
    }
    let wayland = env
        .get("WAYLAND_DISPLAY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    let mut attempts: Vec<&str> = Vec::new();
    let mut missing_notes: Vec<String> = Vec::new();

    if wayland {
        match (find_in_path("slurp", path), find_in_path("grim", path)) {
            (Some(slurp), Some(grim)) => {
                attempts.push("slurp+grim");
                let mut slurp_cmd = Command::new(slurp);
                slurp_cmd.args(["-f", "%wx%h+%x+%y"]);
                match run_capture_command(&mut slurp_cmd, REGION_CAPTURE_TIMEOUT) {
                    Ok(outcome) if outcome.success => {
                        let geometry = String::from_utf8_lossy(&outcome.stdout).trim().to_string();
                        if geometry.is_empty() {
                            return Ok(RegionCaptureOutcome::Cancelled);
                        }
                        let mut grim_cmd = Command::new(grim);
                        grim_cmd.args(["-g", &geometry, &output.to_string_lossy()]);
                        match run_capture_command(&mut grim_cmd, FULLSCREEN_CAPTURE_TIMEOUT) {
                            Ok(outcome)
                                if outcome.success && output.is_file() && file_nonempty(output) =>
                            {
                                return Ok(RegionCaptureOutcome::Captured {
                                    width: image::image_dimensions(output)
                                        .map(|d| d.0)
                                        .unwrap_or(0),
                                    height: image::image_dimensions(output)
                                        .map(|d| d.1)
                                        .unwrap_or(0),
                                });
                            }
                            Ok(_) => {
                                let _ = std::fs::remove_file(output);
                                return Err(LarpyError::Capture(
                                    "grim could not capture the selected region.".into(),
                                ));
                            }
                            Err(error) => {
                                let _ = std::fs::remove_file(output);
                                return Err(LarpyError::Capture(format!("grim failed: {error}")));
                            }
                        }
                    }
                    Ok(_) => return Ok(RegionCaptureOutcome::Cancelled),
                    Err(error) => {
                        return Err(LarpyError::Capture(format!(
                            "Wayland region selection failed: {error}"
                        )));
                    }
                }
            }
            _ => {
                missing_notes.push("slurp + grim are not both installed".into());
            }
        }
    }

    if find_in_path("scrot", path).is_some() {
        attempts.push("scrot");
        let mut command =
            Command::new(find_in_path("scrot", path).unwrap_or_else(|| PathBuf::from("scrot")));
        command.args(["-s", &output.to_string_lossy()]);
        match run_capture_command(&mut command, REGION_CAPTURE_TIMEOUT) {
            Ok(outcome) if outcome.success && output.is_file() && file_nonempty(output) => {
                return Ok(captured_outcome(output));
            }
            Ok(_) => {
                let _ = std::fs::remove_file(output);
                return Ok(RegionCaptureOutcome::Cancelled);
            }
            Err(error) => {
                let _ = std::fs::remove_file(output);
                return Err(LarpyError::Capture(format!(
                    "scrot region selection failed: {error}"
                )));
            }
        }
    }

    if !wayland {
        if let Some(maim) = find_in_path("maim", path) {
            attempts.push("maim");
            let mut command = Command::new(maim);
            command.args(["-s", &output.to_string_lossy()]);
            match run_capture_command(&mut command, REGION_CAPTURE_TIMEOUT) {
                Ok(outcome) if outcome.success && output.is_file() && file_nonempty(output) => {
                    return Ok(captured_outcome(output));
                }
                Ok(_) => {
                    let _ = std::fs::remove_file(output);
                    return Ok(RegionCaptureOutcome::Cancelled);
                }
                Err(error) => {
                    let _ = std::fs::remove_file(output);
                    return Err(LarpyError::Capture(format!(
                        "maim region selection failed: {error}"
                    )));
                }
            }
        }
    }

    if let Some(import) = find_in_path("import", path) {
        if !wayland {
            attempts.push("import");
            let mut command = Command::new(import);
            command.arg(output);
            match run_capture_command(&mut command, REGION_CAPTURE_TIMEOUT) {
                Ok(outcome) if outcome.success && output.is_file() && file_nonempty(output) => {
                    return Ok(captured_outcome(output));
                }
                Ok(_) => {
                    let _ = std::fs::remove_file(output);
                    return Ok(RegionCaptureOutcome::Cancelled);
                }
                Err(error) => {
                    let _ = std::fs::remove_file(output);
                    return Err(LarpyError::Capture(format!(
                        "ImageMagick import region selection failed: {error}"
                    )));
                }
            }
        }
    }

    if attempts.is_empty() {
        let mut message = if wayland {
            "No Wayland region capture tools were found. Install slurp and grim, or import an image instead."
                .to_string()
        } else {
            "No supported region capture tool was found. Install slurp + grim (Wayland) or scrot/maim/ImageMagick import (X11), or import an image instead."
                .to_string()
        };
        if !missing_notes.is_empty() {
            message.push_str(&format!(" ({})", missing_notes.join("; ")));
        }
        Err(LarpyError::Capture(message))
    } else {
        Err(LarpyError::Capture(
            "Region capture was not completed. Try again or import an image instead.".into(),
        ))
    }
}

fn prepare_output_path(output: &Path) -> Result<(), LarpyError> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            LarpyError::Capture(format!("Could not prepare the capture folder: {error}"))
        })?;
    }
    if output.exists() {
        let _ = std::fs::remove_file(output);
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn linux_fullscreen_order(env: &std::collections::HashMap<String, String>) -> Vec<&'static str> {
    if env.contains_key("WAYLAND_DISPLAY") {
        vec!["grim", "gnome-screenshot", "scrot", "maim", "import"]
    } else {
        vec!["scrot", "maim", "gnome-screenshot", "import", "grim"]
    }
}

#[cfg(not(target_os = "windows"))]
struct CommandOutcome {
    success: bool,
    stdout: Vec<u8>,
}

#[cfg(not(target_os = "windows"))]
fn run_capture_command(command: &mut Command, timeout: Duration) -> Result<CommandOutcome, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    let mut stdout = child.stdout.take();
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut bytes = Vec::new();
                if let Some(mut pipe) = stdout.take() {
                    let _ = pipe.read_to_end(&mut bytes);
                }
                return Ok(CommandOutcome {
                    success: status.success(),
                    stdout: bytes,
                });
            }
            Ok(None) => {
                if started.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("timed out waiting for region selection".into());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn run_with_timeout(command: &mut Command, timeout: Duration) -> Result<bool, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) => {
                if started.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("timed out".into());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn file_nonempty(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.len() > 0)
        .unwrap_or(false)
}

#[cfg(all(test, not(target_os = "windows")))]
mod tests {
    use super::*;

    #[test]
    fn wslg_info_is_honest_about_host_capture() {
        let env = std::collections::HashMap::new();
        let info = capture_info_for(&env, std::ffi::OsStr::new(""), true);
        assert!(!info.supported);
        assert!(info.methods.is_empty());
        assert!(info.notes.iter().any(|note| note.contains("WSLg")));
    }

    #[test]
    fn linux_tool_detection_reports_available_methods() {
        let temp = std::env::temp_dir().join(format!(
            "larpy-region-tools-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&temp).unwrap();
        for tool in ["slurp", "grim"] {
            let path = temp.join(tool);
            std::fs::write(&path, b"#!/bin/sh\nexit 0\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mut perms = std::fs::metadata(&path).unwrap().permissions();
                perms.set_mode(0o755);
                std::fs::set_permissions(&path, perms).unwrap();
            }
        }
        let mut env = std::collections::HashMap::new();
        env.insert("WAYLAND_DISPLAY".to_string(), "wayland-0".to_string());
        let info = capture_info_for(&env, temp.as_os_str(), false);
        assert!(info.supported);
        assert!(info
            .methods
            .iter()
            .any(|method| method.contains("slurp + grim")));

        let none = capture_info_for(&env, std::ffi::OsStr::new(""), false);
        assert!(!none.supported);
        assert!(none
            .notes
            .iter()
            .any(|note| note.contains("slurp") || note.contains("grim")));

        let maim_path = temp.join("maim");
        std::fs::write(&maim_path, b"#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&maim_path).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&maim_path, perms).unwrap();
        }
        let x11_info = capture_info_for(&std::collections::HashMap::new(), temp.as_os_str(), false);
        assert!(x11_info.supported);
        assert!(x11_info
            .methods
            .iter()
            .any(|method| method.contains("maim -s")));

        let _ = std::fs::remove_dir_all(&temp);
    }
}
