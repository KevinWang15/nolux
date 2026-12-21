//! Standard-user macOS login autostart via ~/Library/LaunchAgents (zero admin required).

use crate::platform::AutostartMode;
use std::fs;
use std::path::{Path, PathBuf};

const AGENT_LABEL: &str = "com.nolux.app";

fn plist_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or_else(|| "无法确定用户主目录（HOME 未设置）".to_string())?;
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

pub fn is_enabled() -> Result<bool, String> {
    Ok(plist_path()?.is_file())
}

pub fn refresh_if_enabled(_prefer_elevated: bool) -> Result<AutostartMode, String> {
    if is_enabled()? {
        set_enabled(true)?;
        Ok(AutostartMode::UserRun)
    } else {
        Ok(AutostartMode::None)
    }
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let path = plist_path()?;
    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("无法确定程序路径：{e}"))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("无法创建 LaunchAgents 目录：{e}"))?;
        }
        let plist = render_launch_agent_plist(&exe);
        fs::write(&path, plist).map_err(|e| format!("写入开机启动配置失败：{e}"))?;
    } else if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("删除开机启动配置失败：{e}"))?;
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
