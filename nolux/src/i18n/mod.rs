//! Localization.
//!
//! - [`Locale`] is the user-selectable UI language; English is the default.
//! - Every locale provides a complete [`Catalog`]: a missing key is a compile error, and unit tests
//!   verify that each translation uses exactly the same `{placeholders}` as English.
//! - Parameterized messages are filled with [`fill`] using named placeholders, so translators can
//!   reorder arguments freely.
//! - The active locale is process-wide state (comparable to `LC_MESSAGES`), so the GPUI dashboard
//!   and the native shell integrations (tray / menu bar, dialogs) always render consistently.
//!
//! This module is a leaf: it knows nothing about the rest of the application. Mapping domain
//! types (states, errors, notices) to text happens in the presentation layers that own them.

mod catalog;
mod en;
mod ja;
mod zh;

pub use catalog::Catalog;

use std::fmt::{Display, Write};
use std::sync::atomic::{AtomicU8, Ordering};

/// A supported UI language.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Locale {
    #[default]
    En,
    Zh,
    Ja,
}

impl Locale {
    /// All locales in the order they are offered to the user.
    pub const ALL: [Locale; 3] = [Locale::En, Locale::Zh, Locale::Ja];

    /// Canonical BCP 47 language code, used in the config file.
    pub const fn code(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Zh => "zh",
            Locale::Ja => "ja",
        }
    }

    /// The language's own name, shown in the language switcher.
    pub const fn native_name(self) -> &'static str {
        match self {
            Locale::En => "English",
            Locale::Zh => "中文",
            Locale::Ja => "日本語",
        }
    }

    /// Parses a language code or common alias (case-insensitive), e.g. `en-US`, `zh_CN`, `jp`.
    pub fn parse(raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_lowercase().replace('_', "-");
        let primary = normalized.split('-').next().unwrap_or_default();
        match primary {
            "en" | "english" => Some(Locale::En),
            "zh" | "cn" | "chinese" => Some(Locale::Zh),
            "ja" | "jp" | "japanese" => Some(Locale::Ja),
            _ => None,
        }
    }

    pub fn catalog(self) -> &'static Catalog {
        match self {
            Locale::En => &en::CATALOG,
            Locale::Zh => &zh::CATALOG,
            Locale::Ja => &ja::CATALOG,
        }
    }

    const fn to_u8(self) -> u8 {
        match self {
            Locale::En => 0,
            Locale::Zh => 1,
            Locale::Ja => 2,
        }
    }

    const fn from_u8(value: u8) -> Self {
        match value {
            1 => Locale::Zh,
            2 => Locale::Ja,
            _ => Locale::En,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Sets the process-wide UI locale.
pub fn set_locale(locale: Locale) {
    CURRENT.store(locale.to_u8(), Ordering::Release);
}

/// The process-wide UI locale.
pub fn locale() -> Locale {
    Locale::from_u8(CURRENT.load(Ordering::Acquire))
}

/// The catalog of the active locale.
pub fn t() -> &'static Catalog {
    locale().catalog()
}

/// Replaces `{name}` placeholders in `template` with the matching arguments.
///
/// Unknown placeholders are left untouched so a translation mistake stays visible instead of
/// silently dropping text.
pub fn fill(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                let name = &after[..close];
                match args.iter().find(|(key, _)| *key == name) {
                    Some((_, value)) => {
                        let _ = write!(out, "{value}");
                    }
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[close + 1..];
            }
            None => {
                out.push_str(&rest[open..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Human-readable duration (e.g. "1 min 30 sec") in the active locale.
pub fn duration(seconds: u32) -> String {
    duration_in(t(), seconds)
}

/// Human-readable duration using an explicit catalog.
pub fn duration_in(catalog: &Catalog, seconds: u32) -> String {
    let h = seconds / 3_600;
    let m = (seconds % 3_600) / 60;
    let s = seconds % 60;
    match (h, m, s) {
        (0, 0, s) => fill(catalog.duration_s, &[("s", &s)]),
        (0, m, 0) => fill(catalog.duration_m, &[("m", &m)]),
        (0, m, s) => fill(catalog.duration_ms, &[("m", &m), ("s", &s)]),
        (h, 0, 0) => fill(catalog.duration_h, &[("h", &h)]),
        (h, m, 0) => fill(catalog.duration_hm, &[("h", &h), ("m", &m)]),
        (h, 0, s) => fill(catalog.duration_hs, &[("h", &h), ("s", &s)]),
        (h, m, s) => fill(catalog.duration_hms, &[("h", &h), ("m", &m), ("s", &s)]),
    }
}

/// "N displays" with the correct plural form, using an explicit catalog.
pub fn displays_in(catalog: &Catalog, count: usize) -> String {
    if count == 1 {
        catalog.displays_one.to_string()
    } else {
        fill(catalog.displays_many, &[("n", &count)])
    }
}

/// "N displays" in the active locale.
pub fn displays(count: usize) -> String {
    displays_in(t(), count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn placeholders(text: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else { break };
            found.insert(after[..close].to_string());
            rest = &after[close + 1..];
        }
        found
    }

    #[test]
    fn every_locale_translates_every_key_with_matching_placeholders() {
        let reference = Locale::En.catalog().entries();
        for locale in Locale::ALL {
            let entries = locale.catalog().entries();
            assert_eq!(entries.len(), reference.len());
            for ((key, text), (ref_key, ref_text)) in entries.iter().zip(&reference) {
                assert_eq!(key, ref_key);
                assert!(!text.trim().is_empty(), "{locale:?}.{key} is empty");
                assert_eq!(
                    placeholders(text),
                    placeholders(ref_text),
                    "{locale:?}.{key} placeholders differ from English"
                );
            }
        }
    }

    #[test]
    fn parses_codes_and_aliases() {
        assert_eq!(Locale::parse("en"), Some(Locale::En));
        assert_eq!(Locale::parse("EN-us"), Some(Locale::En));
        assert_eq!(Locale::parse("zh_CN"), Some(Locale::Zh));
        assert_eq!(Locale::parse("zh-Hans"), Some(Locale::Zh));
        assert_eq!(Locale::parse("ja"), Some(Locale::Ja));
        assert_eq!(Locale::parse("jp"), Some(Locale::Ja));
        assert_eq!(Locale::parse("fr"), None);
        for locale in Locale::ALL {
            assert_eq!(Locale::parse(locale.code()), Some(locale));
        }
    }

    #[test]
    fn fills_named_placeholders_in_any_order() {
        assert_eq!(fill("{b} then {a}", &[("a", &1), ("b", &"x")]), "x then 1");
        assert_eq!(fill("keep {unknown}", &[]), "keep {unknown}");
        assert_eq!(fill("dangling {", &[]), "dangling {");
    }

    #[test]
    fn formats_durations_per_locale() {
        let en = Locale::En.catalog();
        assert_eq!(duration_in(en, 30), "30 sec");
        assert_eq!(duration_in(en, 60), "1 min");
        assert_eq!(duration_in(en, 90), "1 min 30 sec");
        assert_eq!(duration_in(en, 3_600), "1 hr");
        assert_eq!(duration_in(en, 3_665), "1 hr 1 min 5 sec");

        let zh = Locale::Zh.catalog();
        assert_eq!(duration_in(zh, 30), "30 秒");
        assert_eq!(duration_in(zh, 300), "5 分钟");
        assert_eq!(duration_in(zh, 5_400), "1 小时 30 分");

        let ja = Locale::Ja.catalog();
        assert_eq!(duration_in(ja, 90), "1分30秒");
        assert_eq!(duration_in(ja, 3_605), "1時間5秒");
    }

    #[test]
    fn pluralizes_display_counts() {
        let en = Locale::En.catalog();
        assert_eq!(displays_in(en, 1), "1 display");
        assert_eq!(displays_in(en, 3), "3 displays");
        assert_eq!(displays_in(Locale::Zh.catalog(), 2), "2 块显示器");
        assert_eq!(displays_in(Locale::Ja.catalog(), 2), "ディスプレイ 2 台");
    }
}
