//! Standard-user macOS login autostart via ~/Library/LaunchAgents (zero admin required).

use crate::platform::{current_exe, AutostartMode, ErrorKind, PlatformError, PlatformResult};
use std::fs;
use std::path::{Path, PathBuf};

const AGENT_LABEL: &str = "com.nolux.app";

fn plist_path() -> PlatformResult<PathBuf> {
    let home = std::env::var_os("HOME").ok_or_else(|| {
        PlatformError::with_detail(ErrorKind::AutostartAgent, "HOME is not set")
    })?;
    Ok(PathBuf::from(home)
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{AGENT_LABEL}.plist")))
}

pub fn render_launch_agent_plist(exe: &Path) -> String {
    let escaped = xml_escape(&exe.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped}</string>
        <string>--autostart</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
</dict>
</plist>
"#
    )
}

fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn is_enabled() -> bool {
    plist_path().is_ok_and(|path| path.is_file())
}

pub fn refresh_if_enabled(_prefer_elevated: bool) -> PlatformResult<AutostartMode> {
    if is_enabled() {
        set_enabled(true)?;
        Ok(AutostartMode::UserRun)
    } else {
        Ok(AutostartMode::None)
    }
}

pub fn set_enabled(enabled: bool) -> PlatformResult<()> {
    let path = plist_path()?;
    let agent_error = PlatformError::wrap::<std::io::Error>(ErrorKind::AutostartAgent);
    if enabled {
        let exe = current_exe()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(agent_error)?;
        }
        fs::write(&path, render_launch_agent_plist(&exe))
            .map_err(PlatformError::wrap(ErrorKind::AutostartAgent))?;
    } else if path.exists() {
        fs::remove_file(&path).map_err(agent_error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::render_launch_agent_plist;
    use std::path::Path;

    #[test]
    fn launch_agent_plist_escapes_path_and_sets_autostart() {
        let plist = render_launch_agent_plist(Path::new(
            "/Applications/Nolux & Co.app/Contents/MacOS/Nolux",
        ));
        assert!(plist.contains("<string>com.nolux.app</string>"));
        assert!(plist.contains("Nolux &amp; Co.app/Contents/MacOS/Nolux"));
        assert!(plist.contains("<string>--autostart</string>"));
        assert!(plist.contains("<string>Aqua</string>"));
    }
}
