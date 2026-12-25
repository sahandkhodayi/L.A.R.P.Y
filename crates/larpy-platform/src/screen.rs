//! Local screen capture (explicit user action only).
//!
//! Windows uses native PowerShell/System.Drawing screen capture. Linux/WSLg
//! uses whichever supported CLI capture tool is installed; WSLg cannot capture
//! Windows-host applications.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use larpy_core::LarpyError;

const CAPTURE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenCaptureInfo {
    pub supported: bool,
    pub methods: Vec<String>,
    pub notes: Vec<String>,
}

pub fn screen_capture_info() -> ScreenCaptureInfo {
    #[cfg(target_os = "windows")]
    {
        ScreenCaptureInfo {
            supported: find_in_path("powershell", &path_env()).is_some(),
            methods: vec!["Windows primary-screen capture (PowerShell/System.Drawing)".into()],
            notes: vec![
                "Captures the primary display after explicit user action. Region selection is not implemented in the Rust build; use image import for cropped content.".into(),
            ],
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let path = path_env();
        let env: std::collections::HashMap<String, String> = std::env::vars().collect();
        let is_wsl = env.contains_key("WSL_DISTRO_NAME")
            || env.contains_key("WSL_INTEROP")
            || std::fs::read_to_string("/proc/version")
                .map(|v| v.to_ascii_lowercase().contains("microsoft"))
                .unwrap_or(false);
        let mut methods = Vec::new();
        if !is_wsl {
            for tool in linux_capture_order(&env) {
                if find_in_path(tool, &path).is_some() {
                    methods.push(tool.to_string());
                }
            }
        }
        let mut notes = capture_notes(is_wsl, &env);
        if methods.is_empty() {
            if is_wsl {
                notes.push(
                    "WSLg screen capture is disabled because WSL cannot reliably capture Windows-host applications. Import an image instead, or run L.A.R.P.Y. natively on Windows to capture the desktop."
                        .into(),
                );
            } else {
                notes.push(
                    "Install grim (Wayland), scrot/x11-apps or ImageMagick import (X11) to enable full-screen capture. Image import and local preview always work."
                        .into(),
                );
            }
        }
        ScreenCaptureInfo {
            supported: !methods.is_empty(),
            methods,
            notes,
        }
    }
}

fn capture_notes(is_wsl: bool, env: &std::collections::HashMap<String, String>) -> Vec<String> {
    let mut notes = vec![
        "Full-screen capture only; region selection is not implemented in the Rust build.".into(),
    ];
    if is_wsl {
        notes.push(
            "WSLg cannot capture Windows-host applications. Run L.A.R.P.Y. natively on Windows to capture host windows, or import an image.".into(),
        );
    }
    if env.contains_key("WAYLAND_DISPLAY") {
        notes.push(
            "Wayland session: prefers grim / gnome-screenshot; X11-only tools may not see the screen."
                .into(),
        );
    }
    notes
}

fn path_env() -> std::ffi::OsString {
    std::env::var_os("PATH").unwrap_or_default()
}

fn find_in_path(tool: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    let extensions: Vec<String> = if cfg!(target_os = "windows") {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    for directory in std::env::split_paths(path) {
        for extension in &extensions {
            let candidate = if extension.is_empty()
                || tool
                    .to_ascii_lowercase()
                    .ends_with(&extension.to_ascii_lowercase())
            {
                directory.join(tool)
            } else {
                directory.join(format!("{tool}{extension}"))
            };
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn linux_capture_order(env: &std::collections::HashMap<String, String>) -> Vec<&'static str> {
    if env.contains_key("WAYLAND_DISPLAY") {
        vec!["grim", "gnome-screenshot", "scrot", "import"]
    } else {
        vec!["scrot", "gnome-screenshot", "import", "grim"]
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

/// Capture the primary/full screen to a PNG at `output` after explicit user request.
pub fn capture_fullscreen_png(output: &Path) -> Result<(), LarpyError> {
    capture_with_path(output, &path_env())
}

pub fn capture_with_path(output: &Path, path: &std::ffi::OsStr) -> Result<(), LarpyError> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            LarpyError::Capture(format!("Could not prepare the capture folder: {error}"))
        })?;
    }
    if output.exists() {
        let _ = std::fs::remove_file(output);
    }
    #[cfg(target_os = "windows")]
    {
        let _ = path;
        let output_escaped = output.to_string_lossy().replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bmp=New-Object System.Drawing.Bitmap $b.Width,$b.Height; $g=[System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size); $bmp.Save('{output_escaped}',[System.Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $bmp.Dispose()"
        );
        let mut command = Command::new("powershell");
        command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        match run_with_timeout(&mut command, CAPTURE_TIMEOUT) {
            Ok(true) if output.is_file() && file_nonempty(output) => return Ok(()),
            Ok(true) => {
                return Err(LarpyError::Capture(
                    "Screen capture reported success but produced no image.".into(),
                ))
            }
            Ok(false) => return Err(LarpyError::Capture(
                "Windows screen capture failed. Check desktop session permissions and try again."
                    .into(),
            )),
            Err(error) => {
                return Err(LarpyError::Capture(format!(
                    "Windows screen capture could not run: {error}"
                )))
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let env: std::collections::HashMap<String, String> = std::env::vars().collect();
        let candidates = linux_capture_order(&env);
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
                "import" => {
                    command.args(["-window", "root", &output.to_string_lossy()]);
                }
                _ => continue,
            }
            match run_with_timeout(&mut command, CAPTURE_TIMEOUT) {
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
        let is_wsl = env.contains_key("WSL_DISTRO_NAME")
            || env.contains_key("WSL_INTEROP")
            || std::fs::read_to_string("/proc/version")
                .map(|v| v.to_ascii_lowercase().contains("microsoft"))
                .unwrap_or(false);
        if is_wsl {
            Err(LarpyError::Capture(
                "Screen capture is not available from this WSLg session (WSLg cannot capture Windows-host applications). Import an image instead, or run L.A.R.P.Y. natively on Windows.".into(),
            ))
        } else if tried.is_empty() {
            Err(LarpyError::Capture(
                "No supported screen capture tool was found. Install grim (Wayland) or scrot/ImageMagick import (X11), or import an image instead.".into(),
            ))
        } else {
            Err(LarpyError::Capture(format!(
                "Screen capture failed with {} different capture tools. Check display permissions, or import an image instead.",
                tried.len()
            )))
        }
    }
}

fn file_nonempty(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.len() > 0)
        .unwrap_or(false)
}
