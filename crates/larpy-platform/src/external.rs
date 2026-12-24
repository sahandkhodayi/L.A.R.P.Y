//! Safe external link opening (http/https only, no embedded credentials).

use larpy_core::LarpyError;
use url::Url;

const MAX_URL_LENGTH: usize = 2048;

pub fn validate_external_url(url: &str) -> Result<Url, LarpyError> {
    let candidate = url.trim();
    if candidate.is_empty() || candidate.len() > MAX_URL_LENGTH {
        return Err(LarpyError::InvalidInput("URL is not valid.".into()));
    }
    if candidate
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(LarpyError::InvalidInput("URL is not valid.".into()));
    }
    let parsed = Url::parse(candidate)
        .map_err(|_| LarpyError::InvalidInput("URL is not valid.".into()))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(LarpyError::InvalidInput(
            "Only http:// and https:// links can be opened.".into(),
        ));
    }
    if parsed.host_str().is_none() {
        return Err(LarpyError::InvalidInput("URL is not valid.".into()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(LarpyError::InvalidInput(
            "URLs with embedded credentials are not allowed.".into(),
        ));
    }
    Ok(parsed)
}

pub fn open_external_url(url: &str) -> Result<(), LarpyError> {
    let parsed = validate_external_url(url)?;
    let target = parsed.to_string();
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "start", "", &target]);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(&target);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(&target);
        command
    };
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
        .spawn()
        .map_err(|error| LarpyError::Platform(format!("Could not open link: {error}")))?;
    Ok(())
}
