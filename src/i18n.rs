//! The interface language is local to this installation. It never selects
//! a TeX language, changes a document, or configures an OS spell checker.
use chrono::{DateTime, Local, Utc};
use gpui::{App, Global, SharedString};
use gpui_component::select::SelectItem;
use icu_locale_core::Locale;
use icu_plurals::{PluralCategory, PluralRules};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{borrow::Cow, collections::HashMap};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    pub code: &'static str,
    name: &'static str,
    english: &'static str,
}
impl Global for Language {}

impl Language {
    const fn new(code: &'static str, name: &'static str, english: &'static str) -> Self {
        Self {
            code,
            name,
            english,
        }
    }

    pub const ALL: &[Self] = &[
        Self::new("en", "English", "English"),
        Self::new("cs", "Čeština", "Czech"),
        Self::new("da", "Dansk", "Danish"),
        Self::new("de", "Deutsch", "German"),
        Self::new("es", "Español", "Spanish"),
        Self::new("fr", "Français", "French"),
        Self::new("it", "Italiano", "Italian"),
        Self::new("nl", "Nederlands", "Dutch"),
        Self::new("no", "Norsk", "Norwegian"),
        Self::new("pl", "Polski", "Polish"),
        Self::new("pt", "Português", "Portuguese"),
        Self::new("fi", "Suomi", "Finnish"),
        Self::new("sv", "Svenska", "Swedish"),
        Self::new("vi", "Tiếng Việt", "Vietnamese"),
        Self::new("tr", "Türkçe", "Turkish"),
        Self::new("ru", "Русский", "Russian"),
        Self::new("zh-CN", "简体中文", "Simplified Chinese"),
        Self::new("ja", "日本語", "Japanese"),
        Self::new("ko", "한국어", "Korean"),
    ];

    pub fn init(self, cx: &mut App) {
        rust_i18n::extend!(gpui_component);
        gpui_component::set_locale(self.code);
        cx.set_global(self);
    }

    pub fn apply(self, cx: &mut App) {
        if cx.try_global::<Self>() == Some(&self) {
            return;
        }
        gpui_component::set_locale(self.code);
        crate::menus::refresh(cx);
        cx.set_global(self);
        cx.refresh_windows();
    }
}

impl Default for Language {
    fn default() -> Self {
        Self::ALL[0]
    }
}

impl Serialize for Language {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.code)
    }
}

impl<'de> Deserialize<'de> for Language {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // An unknown or malformed preference must not discard other settings.
        let code = serde_json::Value::deserialize(d)?;
        Ok(Self::ALL
            .iter()
            .copied()
            .find(|l| Some(l.code) == code.as_str())
            .unwrap_or_default())
    }
}

impl SelectItem for Language {
    type Value = Self;
    fn value(&self) -> &Self {
        self
    }
    fn title(&self) -> SharedString {
        self.name.into()
    }
    fn matches(&self, query: &str) -> bool {
        let q = search_key(query);
        search_key(self.name).contains(&q)
            || self.code.to_lowercase().contains(&q)
            || self.english.to_ascii_lowercase().contains(&q)
    }
}

/// Only fold search terms, never the text displayed or written by the editor.
pub fn search_key(text: &str) -> String {
    let mut latin = false;
    text.to_lowercase()
        .nfd()
        .filter_map(|ch| {
            if is_combining_mark(ch) {
                return (!latin).then_some(ch);
            }
            latin = ch.is_ascii_alphabetic() || ch == 'đ';
            Some(if ch == 'đ' { 'd' } else { ch })
        })
        .collect()
}

/// All entries in the bundled rust-i18n backend borrow static data. Keep
/// labels cheap to pass into GPUI callbacks without allocating or leaking.
pub fn text_in(locale: &str, key: &'static str) -> &'static str {
    let value: Cow<'static, str> = rust_i18n::t!(key, locale = locale);
    match value {
        Cow::Borrowed(value) => value,
        // Leave an unexpected missing label identifiable without crashing the UI.
        Cow::Owned(_) => key,
    }
}

pub fn text(key: &'static str) -> &'static str {
    text_in(&rust_i18n::locale(), key)
}

fn category(locale: &str, number: usize) -> &'static str {
    thread_local! {
        static RULES: HashMap<&'static str, PluralRules> = Language::ALL
            .iter()
            .map(|language| {
                let locale = language.code.parse::<Locale>().expect("bundled language code");
                let rules = PluralRules::try_new_cardinal(locale.into()).expect("bundled plural rules");
                (language.code, rules)
            })
            .collect();
    }
    match RULES.with(|rules| {
        rules
            .get(locale)
            .unwrap_or(&rules["en"])
            .category_for(number)
    }) {
        PluralCategory::One => "one",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        _ => "other",
    }
}

pub fn count_in(locale: &str, key: &str, number: usize) -> String {
    let backend = crate::_rust_i18n_backend();
    let form = category(locale, number);
    let pattern = backend
        .translate(locale, &format!("{key}.{form}"))
        .or_else(|| backend.translate(locale, &format!("{key}.other")))
        .or_else(|| backend.translate("en", &format!("{key}.{}", category("en", number))))
        .unwrap_or(Cow::Borrowed(key));
    rust_i18n::replace_patterns(&pattern, &["count"], &[number.to_string()])
}

pub fn count(key: &str, number: usize) -> String {
    count_in(&rust_i18n::locale(), key, number)
}

/// Formatting is for display only. Timestamps in SQLite and Git stay in UTC.
pub fn date(value: DateTime<Local>, year: bool) -> String {
    let (short, long) = match &*rust_i18n::locale() {
        "en" => ("%b %-d", "%b %-d, %Y"),
        "ja" | "zh-CN" => ("%-m月%-d日", "%Y年%-m月%-d日"),
        "ko" => ("%-m월 %-d일", "%Y년 %-m월 %-d일"),
        "sv" => ("%-d/%-m", "%Y-%m-%d"),
        "nl" | "da" => ("%d-%m", "%d-%m-%Y"),
        "fi" | "cs" => ("%-d.%-m.", "%-d.%-m.%Y"),
        "de" | "pl" | "no" | "ru" | "tr" => ("%d.%m.", "%d.%m.%Y"),
        _ => ("%d/%m", "%d/%m/%Y"),
    };
    value.format(if year { long } else { short }).to_string()
}

pub fn time(value: DateTime<Local>, seconds: bool) -> String {
    let pattern = match (&*rust_i18n::locale(), seconds) {
        ("en", true) => "%-I:%M:%S %p",
        ("en", false) => "%-I:%M %p",
        ("fi", true) => "%H.%M.%S",
        ("fi", false) => "%H.%M",
        (_, true) => "%H:%M:%S",
        (_, false) => "%H:%M",
    };
    value.format(pattern).to_string()
}

pub fn timestamp(value: DateTime<Local>, full: bool) -> String {
    format!("{} · {}", date(value, full), time(value, full))
}

pub fn ago(when: i64) -> String {
    let age = Utc::now().timestamp().saturating_sub(when);
    match age {
        ..60 => tr!("tools.now").into(),
        60..3600 => tr!("tools.minutes", count = age / 60),
        3600..86400 => tr!("tools.hours", count = age / 3600),
        86400..604800 => tr!("tools.days", count = age / 86400),
        _ => DateTime::from_timestamp(when, 0)
            .map(|d| date(d.with_timezone(&Local), false))
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{menus::Command, storage::Settings};
    use std::collections::HashSet;

    #[test]
    fn literal_translation_keys_exist_in_the_english_catalog() {
        // The catalog comparison below cannot catch a key omitted from
        // *every* language. Include platform and feature-gated UI as well.
        let literal = regex::Regex::new(r#"\btr!\s*\(\s*"([\w.-]+)""#).unwrap();
        let backend = crate::_rust_i18n_backend();
        let mut missing = std::collections::BTreeSet::new();
        for file in walkdir::WalkDir::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")) {
            let file = file.unwrap();
            if file.path().extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let source = std::fs::read_to_string(file.path()).unwrap();
            for hit in literal.captures_iter(&source) {
                if backend.translate("en", &hit[1]).is_none() {
                    missing.insert(format!("{} in {}", &hit[1], file.path().display()));
                }
            }
        }
        assert!(missing.is_empty(), "Missing English labels: {missing:#?}");
    }

    #[test]
    fn bundled_languages_cover_all_messages_and_placeholders() {
        let backend = crate::_rust_i18n_backend();
        let en = backend.messages_for_locale("en").unwrap();
        let pattern = regex::Regex::new(r"%\{\w+\}").unwrap();
        let slots = |message: &str| {
            let mut slots = pattern
                .find_iter(message)
                .map(|m| m.as_str().to_owned())
                .collect::<Vec<_>>();
            slots.sort_unstable();
            slots
        };
        assert_eq!(Language::ALL.len(), 19);
        let mut codes = HashSet::new();
        for language in Language::ALL {
            let code = language.code;
            assert!(codes.insert(code));
            for query in [code, language.name, language.english] {
                assert!(language.matches(query), "{code}: {query}");
            }
            let catalog: HashMap<_, _> = backend
                .messages_for_locale(code)
                .unwrap_or_else(|| panic!("Missing {code} catalog"))
                .into_iter()
                .collect();
            for (key, value) in &en {
                let message = catalog
                    .get(key)
                    .unwrap_or_else(|| panic!("{code} missing {key}"));
                assert!(!message.trim().is_empty(), "{code}: {key}");
                assert_eq!(slots(value), slots(message), "{code}: {key}");
                // Examples in the UI must remain valid when copied into
                // a preamble, a client configuration or the project.
                for literal in [
                    "TeX",
                    "LaTeX",
                    "BibTeX",
                    "SyncTeX",
                    "PDF",
                    "Markdown",
                    "graphicx",
                    "amsmath",
                    "amssymb",
                    "alignat",
                    "tabular",
                    "GitHub",
                    "Prism",
                    "ChatGPT",
                    "Zotero",
                    "MCP",
                    "Tectonic",
                    "Latin Modern",
                    r"\XeTeXinputnormalization=1",
                    r"\&",
                    r"\_",
                    r"\(",
                    r"\)",
                    "*.private.tex",
                    ".gitignore",
                    "list_sources",
                    "mcpServers",
                    "/mcp",
                    "mcp-config.json",
                    "github.com/login/device",
                    "HEAD",
                    "doi.org",
                    "DOI",
                    "Codex",
                    "Claude Desktop",
                    "VS Code",
                    "COPILOT_HOME",
                    "stdio",
                ] {
                    if value.contains(literal) {
                        assert!(message.contains(literal), "{code}: {key} lost {literal}");
                    }
                }
                if let Some(noun) = key.strip_suffix(".one") {
                    for number in [0, 1, 2, 5, 11, 21, 22] {
                        let form = format!("{noun}.{}", category(code, number));
                        let translated = catalog
                            .get(form.as_str())
                            .unwrap_or_else(|| panic!("{code} missing {form}"));
                        assert_eq!(slots(value), slots(translated), "{code}: {form}");
                        assert!(count_in(code, noun, number).contains(&number.to_string()));
                    }
                }
            }
            let mut labels = HashSet::new();
            for command in Command::ALL {
                let key = command.label_key();
                let label = text_in(code, key);
                assert_ne!(label, key);
                assert!(
                    labels.insert(search_key(label)),
                    "{code}: duplicate command {label}"
                );
            }
        }
    }

    #[test]
    fn language_preferences_are_stable_and_backwards_compatible() {
        for source in [
            r#"{"font_size":17}"#,
            r#"{"font_size":17,"language":"unknown"}"#,
            r#"{"font_size":17,"language":null}"#,
        ] {
            let settings: Settings = serde_json::from_str(source).unwrap();
            assert_eq!(settings.font_size, 17);
            assert_eq!(settings.language.code, "en");
        }
        let tmp = tempfile::tempdir().unwrap();
        let store = crate::storage::Store::at(tmp.path().to_owned()).unwrap();
        for &language in Language::ALL {
            let settings = Settings {
                language,
                ..Settings::default()
            };
            store.set("preferences", &settings).unwrap();
            assert_eq!(store.get::<Settings>("preferences").language, language);
            assert_eq!(serde_json::to_value(language).unwrap(), language.code);
        }
        assert_eq!(text_in("unknown", "command.compile"), "Recompile");
        assert_eq!(text_in("vi", "missing_label"), "missing_label");
        assert_eq!(count_in("unknown", "noun.files", 2), "2 files");
        assert_eq!(search_key("Đường dẫn"), "duong dan");
        assert_ne!(search_key("が"), search_key("か"));
        assert_ne!(search_key("й"), search_key("и"));
    }

    #[test]
    fn cardinal_rules_follow_the_language() {
        assert_eq!(category("vi", 2), "other");
        assert_eq!(category("en", 1), "one");
        assert_eq!(category("fr", 0), "one");
        assert_eq!(category("pl", 2), "few");
        assert_eq!(category("ru", 11), "many");
        assert_eq!(category("ru", 21), "one");
        assert_eq!(count_in("vi", "noun.files", 2), "2 tệp");
        assert_eq!(count_in("cs", "noun.files", 2), "2 soubory");
        assert_eq!(count_in("cs", "noun.files", 5), "5 souborů");
        assert_eq!(count_in("pl", "noun.files", 21), "21 plików");
        assert_eq!(count_in("ru", "noun.files", 21), "21 файл");
        assert_eq!(count_in("ru", "noun.files", 22), "22 файла");
        assert_eq!(count_in("ru", "noun.files", 25), "25 файлов");
        assert_eq!(count_in("ja", "noun.files", 2), "2 ファイル");
        assert_eq!(count_in("fi", "noun.files", 2), "2 tiedostoa");
    }
}
