//! Manages Windows' hidden console-lock display-off timeout (`VIDEOCONLOCK`)
//! so AC lock-screen 0-nit blackout replaces abrupt monitor sleep and cleanly
//! restores the user's original value when disabled or when the service is removed.

use super::session::append_lock_log;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

fn power_state_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("nolux-service.state")))
        .unwrap_or_else(|| PathBuf::from("nolux-service.state"))
}

fn load_saved_videoconlock_ac() -> Option<u32> {
    fs::read_to_string(power_state_path())
        .ok()?
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("saved_videoconlock_ac=")
                .and_then(|v| v.parse::<u32>().ok())
        })
}

fn save_videoconlock_ac(value: Option<u32>) {
    let path = power_state_path();
    match value {
        Some(v) => {
            let _ = fs::write(path, format!("saved_videoconlock_ac={v}\r\n"));
        }
        None => {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn apply_keep_display_on_lock(keep_on: bool) {
    if keep_on {
        if load_saved_videoconlock_ac().is_none() {
            if let Some(current) = query_videoconlock_ac() {
                if current != 0 {
                    save_videoconlock_ac(Some(current));
                }
            }
        }
        if set_videoconlock_ac(0) {
            append_lock_log("set VIDEOCONLOCK AC=0 (keep display signal alive for 0 nit blackout)");
        }
    } else if let Some(previous) = load_saved_videoconlock_ac() {
        if set_videoconlock_ac(previous) {
            append_lock_log(&format!("restored VIDEOCONLOCK AC={previous}"));
        }
        save_videoconlock_ac(None);
    }
}

fn query_videoconlock_ac() -> Option<u32> {
    // `VIDEOCONLOCK` is hidden by default on Windows 10/11 (`Attributes=1`),
    // so `/qh` (query hidden) is required; `/query` omits hidden settings.
    let output = Command::new("powercfg.exe")
        .args(["/qh", "SCHEME_CURRENT", "SUB_VIDEO", "VIDEOCONLOCK"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    parse_videoconlock_ac(&text)
}

fn set_videoconlock_ac(seconds: u32) -> bool {
    let sec_str = seconds.to_string();
    let ok1 = Command::new("powercfg.exe")
        .args([
            "/setacvalueindex",
            "SCHEME_CURRENT",
            "SUB_VIDEO",
            "VIDEOCONLOCK",
            &sec_str,
        ])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .is_ok_and(|s| s.success());
    if !ok1 {
        return false;
    }
    Command::new("powercfg.exe")
        .args(["/setactive", "SCHEME_CURRENT"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .is_ok_and(|s| s.success())
}

fn parse_hex_value(line: &str) -> Option<u32> {
    let idx = line.find("0x").or_else(|| line.find("0X"))?;
    let hex: String = line[idx + 2..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    u32::from_str_radix(&hex, 16).ok()
}

pub fn parse_videoconlock_ac(text: &str) -> Option<u32> {
    for line in text.lines() {
        if (line.contains("Current AC") || line.contains("当前交流"))
            && (line.contains("0x") || line.contains("0X"))
        {
            if let Some(value) = parse_hex_value(line) {
                return Some(value);
            }
        }
    }
    // Locale-independent fallback: the last two hex values in `powercfg /qh`
    // are Current AC Power Setting Index and Current DC Power Setting Index.
    let hex_values: Vec<u32> = text.lines().filter_map(parse_hex_value).collect();
    if hex_values.len() >= 2 {
        Some(hex_values[hex_values.len() - 2])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::parse_videoconlock_ac;

    #[test]
    fn parses_english_powercfg_videoconlock_ac() {
        let sample = "\
Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced)
  Subgroup GUID: 7516b95f-f776-4464-8c53-06167f40cc99  (Display)
    Power Setting GUID: 8ec4b3a5-6868-48c2-be75-4f3044be88a7  (Console lock display off timeout)
      Minimum Possible Setting: 0x00000000
      Maximum Possible Setting: 0xffffffff
      Possible Settings increment: 0x00000001
      Possible Settings units: Seconds
    Current AC Power Setting Index: 0x0000003c
    Current DC Power Setting Index: 0x0000001e
";
        assert_eq!(parse_videoconlock_ac(sample), Some(60));
    }

    #[test]
    fn parses_chinese_powercfg_videoconlock_ac() {
        let sample = "\
电源方案 GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (平衡)
  子组 GUID: 7516b95f-f776-4464-8c53-06167f40cc99  (显示)
    电源设置 GUID: 8ec4b3a5-6868-48c2-be75-4f3044be88a7  (控制台锁定显示关闭超时)
      最小可能设置: 0x00000000
      最大可能设置: 0xffffffff
      可能设置增量: 0x00000001
      可能设置单位: 秒
    当前交流电源设置索引: 0x00000078
    当前直流电源设置索引: 0x0000003c
";
        assert_eq!(parse_videoconlock_ac(sample), Some(120));
    }
}
