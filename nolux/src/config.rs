use crate::state::DEFAULT_TIMEOUT_MS;
use std::path::PathBuf;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    pub timeout_ms: u32,
    pub paused: bool,
    pub admin_mode: bool,
    pub keep_display_on_lock: bool,
    path: PathBuf,
}

impl Config {
    pub fn load() -> Self {
        let path = default_config_path();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let parsed = parse_config(&text);
        Self {
            timeout_ms: parsed.timeout_ms,
            paused: parsed.paused,
            admin_mode: parsed.admin_mode,
            keep_display_on_lock: parsed.keep_display_on_lock,
            path,
        }
    }

    pub fn save(&self) {
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        #[cfg(target_os = "windows")]
        const NL: &str = "\r\n";
        #[cfg(not(target_os = "windows"))]
        const NL: &str = "\n";

        let text = format!(
            "; Nolux settings{NL}timeout_seconds={}{NL}paused={}{NL}admin_mode={}{NL}keep_display_on_lock={}{NL}",
            self.timeout_ms / 1_000,
            if self.paused { 1 } else { 0 },
            if self.admin_mode { 1 } else { 0 },
            if self.keep_display_on_lock { 1 } else { 0 },
        );
        let _ = std::fs::write(&self.path, text);
    }
}

#[cfg(target_os = "macos")]
fn default_config_path() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("Nolux")
            .join("nolux.ini");
    }
    PathBuf::from("nolux.ini")
}

#[cfg(not(target_os = "macos"))]
fn default_config_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.join("nolux.ini")))
        .unwrap_or_else(|| PathBuf::from("nolux.ini"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParsedConfig {
    pub timeout_ms: u32,
    pub paused: bool,
    pub admin_mode: bool,
    pub keep_display_on_lock: bool,
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

pub fn parse_config(text: &str) -> ParsedConfig {
    let mut parsed = ParsedConfig {
        timeout_ms: DEFAULT_TIMEOUT_MS,
        paused: false,
        admin_mode: false,
        keep_display_on_lock: true,
    };

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if let Some(value) = line.strip_prefix("timeout_seconds=") {
            if let Ok(seconds) = value.trim().parse::<u32>() {
                let ms = seconds.saturating_mul(1_000);
                if (1_000..=86_400_000).contains(&ms) {
                    parsed.timeout_ms = ms;
                }
            }
        } else if let Some(value) = line.strip_prefix("paused=") {
            if let Some(flag) = parse_bool(value) {
                parsed.paused = flag;
            }
        } else if let Some(value) = line.strip_prefix("admin_mode=") {
            if let Some(flag) = parse_bool(value) {
                parsed.admin_mode = flag;
            }
        } else if let Some(value) = line.strip_prefix("keep_display_on_lock=") {
            if let Some(flag) = parse_bool(value) {
                parsed.keep_display_on_lock = flag;
            }
        }
    }

    parsed
}

#[cfg(test)]
mod tests {
    use super::parse_config;
    use crate::state::DEFAULT_TIMEOUT_MS;

    #[test]
    fn parses_minimal_ini_with_defaults() {
        let parsed = parse_config("; Nolux settings\r\ntimeout_seconds=300\r\n");
        assert_eq!(parsed.timeout_ms, 300_000);
        assert!(!parsed.paused);
        assert!(!parsed.admin_mode);
        assert!(parsed.keep_display_on_lock);
    }

    #[test]
    fn parses_all_fields_and_rejects_invalid_timeout() {
        let parsed = parse_config(
            "timeout_seconds=0\npaused=1\nadmin_mode=1\nkeep_display_on_lock=0\n",
        );
        assert_eq!(parsed.timeout_ms, DEFAULT_TIMEOUT_MS);
        assert!(parsed.paused);
        assert!(parsed.admin_mode);
        assert!(!parsed.keep_display_on_lock);
    }
}
