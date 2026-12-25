//! Platform and display-environment detection (Windows, Linux, WSLg).

use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlatformInfo {
    pub platform: String,
    pub is_wsl: bool,
    pub wslg: bool,
    pub display_server: String,
    pub environment_label: String,
    pub notes: Vec<String>,
}

pub fn detect_platform_info() -> PlatformInfo {
    let env: HashMap<String, String> = std::env::vars().collect();
    let proc_version = std::fs::read_to_string("/proc/version").ok();
    detect_with(
        &env,
        proc_version.as_deref(),
        Path::new("/mnt/wslg"),
        Path::new("/tmp/.X11-unix"),
    )
}

pub fn detect_with(
    env: &HashMap<String, String>,
    proc_version: Option<&str>,
    wslg_mount: &Path,
    x11_dir: &Path,
) -> PlatformInfo {
    #[cfg(target_os = "windows")]
    {
        let _ = (env, proc_version, wslg_mount, x11_dir);
        PlatformInfo {
            platform: "windows".into(),
            is_wsl: false,
            wslg: false,
            display_server: "windows".into(),
            environment_label: "Windows".into(),
            notes: vec![
                "Native Windows region/full-screen capture and Windows Credential Manager are used when available."
                    .into(),
                "Native Windows global hotkeys are available for the main window when registration succeeds; in-app shortcuts also work while focused."
                    .into(),
            ],
        }
    }
    #[cfg(any(
        target_os = "linux",
        target_os = "macos",
        not(any(target_os = "windows", target_os = "linux", target_os = "macos"))
    ))]
    {
        let platform = if cfg!(target_os = "linux") {
            "linux"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            std::env::consts::OS
        };
        let is_wsl = detect_is_wsl(env, proc_version);
        let display_server = detect_display_server(env, x11_dir);
        let wslg = is_wsl
            && display_server != "none"
            && (env.contains_key("WAYLAND_DISPLAY") || wslg_mount.exists());
        let mut notes = Vec::new();
        if wslg {
            notes.push(
                "WSLg displays Linux GUI windows on the Windows desktop. Capturing Windows-host applications from WSL is not supported; import an image or run L.A.R.P.Y. natively on Windows to capture host windows."
                    .into(),
            );
        }
        if is_wsl && !wslg {
            notes.push(
                "WSL detected without a graphical display. A WSLg display is required to open the native window."
                    .into(),
            );
        }
        if display_server == "wayland" {
            notes.push(
                "Wayland session detected. Screen capture depends on available portal/CLI tools (for example grim or gnome-screenshot)."
                    .into(),
            );
        }
        let environment_label = if is_wsl {
            if wslg { "WSLg" } else { "WSL" }.to_string()
        } else if platform == "linux" {
            "Linux".into()
        } else {
            platform.to_string()
        };
        PlatformInfo {
            platform: platform.into(),
            is_wsl,
            wslg,
            display_server,
            environment_label,
            notes,
        }
    }
}

pub fn detect_is_wsl(env: &HashMap<String, String>, proc_version: Option<&str>) -> bool {
    if env.contains_key("WSL_DISTRO_NAME") || env.contains_key("WSL_INTEROP") {
        return true;
    }
    match proc_version {
        Some(version) => {
            let lower = version.to_ascii_lowercase();
            lower.contains("microsoft") && lower.contains("wsl")
        }
        None => false,
    }
}

fn wayland_available(env: &HashMap<String, String>) -> bool {
    let Some(wayland) = env
        .get("WAYLAND_DISPLAY")
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
    else {
        return false;
    };
    if Path::new(wayland).is_absolute() {
        return Path::new(wayland).exists();
    }
    if let Some(runtime) = env
        .get("XDG_RUNTIME_DIR")
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
    {
        return Path::new(runtime).join(wayland).exists();
    }
    // WSLg publishes its Wayland socket under /mnt/wslg/runtime-dir as well.
    Path::new("/mnt/wslg/runtime-dir").join(wayland).exists()
}

fn x11_available(env: &HashMap<String, String>, x11_dir: &Path) -> bool {
    let Some(display) = env
        .get("DISPLAY")
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
    else {
        return false;
    };
    if !display.starts_with(':') {
        return true;
    }
    let number = display[1..].split('.').next().unwrap_or("");
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let Ok(number) = number.parse::<u32>() else {
        return false;
    };
    x11_dir.join(format!("X{number}")).exists()
}

pub fn detect_display_server(env: &HashMap<String, String>, x11_dir: &Path) -> String {
    if wayland_available(env) {
        "wayland".into()
    } else if x11_available(env, x11_dir) {
        "x11".into()
    } else {
        "none".into()
    }
}
