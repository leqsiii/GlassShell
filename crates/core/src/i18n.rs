//! 25-language localization engine with OS auto-detection and RTL support.

use crate::i18n_catalog::translate;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiLang {
    Ar,
    Bg,
    ZhCn,
    Cs,
    Nl,
    En,
    Fr,
    De,
    El,
    Hu,
    It,
    Ja,
    Ko,
    Pl,
    PtBr,
    Pt,
    Ru,
    Sk,
    Es,
    Sv,
    Th,
    ZhTw,
    Tr,
    Uk,
    Vi,
}

impl UiLang {
    /// Exact 25-language list matching the Settings language selector.
    pub const ALL: &'static [UiLang] = &[
        Self::Ar,
        Self::Bg,
        Self::ZhCn,
        Self::Cs,
        Self::Nl,
        Self::En,
        Self::Fr,
        Self::De,
        Self::El,
        Self::Hu,
        Self::It,
        Self::Ja,
        Self::Ko,
        Self::Pl,
        Self::PtBr,
        Self::Pt,
        Self::Ru,
        Self::Sk,
        Self::Es,
        Self::Sv,
        Self::Th,
        Self::ZhTw,
        Self::Tr,
        Self::Uk,
        Self::Vi,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Ar => "ar",
            Self::Bg => "bg",
            Self::ZhCn => "zh-CN",
            Self::Cs => "cs",
            Self::Nl => "nl",
            Self::En => "en",
            Self::Fr => "fr",
            Self::De => "de",
            Self::El => "el",
            Self::Hu => "hu",
            Self::It => "it",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::Pl => "pl",
            Self::PtBr => "pt-BR",
            Self::Pt => "pt",
            Self::Ru => "ru",
            Self::Sk => "sk",
            Self::Es => "es",
            Self::Sv => "sv",
            Self::Th => "th",
            Self::ZhTw => "zh-TW",
            Self::Tr => "tr",
            Self::Uk => "uk",
            Self::Vi => "vi",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Self::Ar => "عربي",
            Self::Bg => "Български",
            Self::ZhCn => "简体中文",
            Self::Cs => "Čeština",
            Self::Nl => "Nederlands",
            Self::En => "English",
            Self::Fr => "Français",
            Self::De => "Deutsch",
            Self::El => "Ελληνικά",
            Self::Hu => "Magyar",
            Self::It => "Italiano",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::Pl => "Polski",
            Self::PtBr => "Português Brasil",
            Self::Pt => "Português",
            Self::Ru => "Русский",
            Self::Sk => "Slovenčina",
            Self::Es => "Español",
            Self::Sv => "Svenska",
            Self::Th => "ไทย",
            Self::ZhTw => "繁體中文",
            Self::Tr => "Türkçe",
            Self::Uk => "Українська",
            Self::Vi => "Tiếng Việt",
        }
    }

    pub fn is_rtl(self) -> bool {
        matches!(self, Self::Ar)
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "ar" => Some(Self::Ar),
            "bg" => Some(Self::Bg),
            "zh-cn" | "zh_cn" | "zh-hans" | "zh" => Some(Self::ZhCn),
            "cs" | "cz" => Some(Self::Cs),
            "nl" => Some(Self::Nl),
            "en" => Some(Self::En),
            "fr" => Some(Self::Fr),
            "de" => Some(Self::De),
            "el" => Some(Self::El),
            "hu" => Some(Self::Hu),
            "it" => Some(Self::It),
            "ja" | "jp" => Some(Self::Ja),
            "ko" | "kr" => Some(Self::Ko),
            "pl" => Some(Self::Pl),
            "pt-br" | "pt_br" => Some(Self::PtBr),
            "pt" | "pt-pt" => Some(Self::Pt),
            "ru" => Some(Self::Ru),
            "sk" => Some(Self::Sk),
            "es" => Some(Self::Es),
            "sv" => Some(Self::Sv),
            "th" => Some(Self::Th),
            "zh-tw" | "zh_tw" | "zh-hant" => Some(Self::ZhTw),
            "tr" => Some(Self::Tr),
            "uk" | "ua" => Some(Self::Uk),
            "vi" => Some(Self::Vi),
            _ => None,
        }
    }

    /// Resolves language from config string or full Windows `LANGID` (`GetUserDefaultUILanguage`).
    pub fn from_config_or_os_full(setting: &str, full_lang_id: u16) -> Self {
        if let Some(explicit) = Self::from_code(setting) {
            return explicit;
        }
        let primary = full_lang_id & 0x03FF;
        let sub = (full_lang_id >> 10) & 0x3F;
        match primary {
            0x01 => Self::Ar,
            0x02 => Self::Bg,
            0x04 => match sub {
                0x01 | 0x03 | 0x04 => Self::ZhTw,
                _ => Self::ZhCn,
            },
            0x05 => Self::Cs,
            0x13 => Self::Nl,
            0x0C => Self::Fr,
            0x07 => Self::De,
            0x08 => Self::El,
            0x0E => Self::Hu,
            0x10 => Self::It,
            0x11 => Self::Ja,
            0x12 => Self::Ko,
            0x15 => Self::Pl,
            0x16 => match sub {
                0x01 => Self::PtBr,
                _ => Self::Pt,
            },
            0x19 => Self::Ru,
            0x1B => Self::Sk,
            0x0A => Self::Es,
            0x1D => Self::Sv,
            0x1E => Self::Th,
            0x1F => Self::Tr,
            0x22 => Self::Uk,
            0x2A => Self::Vi,
            _ => Self::En,
        }
    }

    /// Backwards-compatible wrapper accepting Windows primary language ID.
    pub fn from_config_or_os(setting: &str, os_primary_lang_id: u16) -> Self {
        Self::from_config_or_os_full(setting, os_primary_lang_id)
    }

    /// Legacy 3-language inline helper kept compatible for Dock/TopBar call sites.
    pub fn tr<'a>(self, en: &'a str, ru: &'a str, uk: &'a str) -> &'a str {
        match self {
            Self::Ru => ru,
            Self::Uk => uk,
            _ => en,
        }
    }

    /// Translates a catalog key into any of the 25 supported UI languages, falling back to English.
    pub fn t(self, key: &'static str) -> &'static str {
        translate(self, key)
            .or_else(|| translate(Self::En, key))
            .unwrap_or(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_language_from_os_or_override() {
        assert_eq!(UiLang::from_config_or_os("auto", 0x19), UiLang::Ru);
        assert_eq!(UiLang::from_config_or_os("auto", 0x22), UiLang::Uk);
        assert_eq!(UiLang::from_config_or_os("auto", 0x09), UiLang::En);
        assert_eq!(UiLang::from_config_or_os("en", 0x19), UiLang::En);
        assert_eq!(UiLang::from_config_or_os_full("auto", 0x0804), UiLang::ZhCn);
        assert_eq!(UiLang::from_config_or_os_full("auto", 0x0404), UiLang::ZhTw);
        assert_eq!(UiLang::from_config_or_os_full("auto", 0x0416), UiLang::PtBr);
        assert_eq!(UiLang::Ru.tr("Settings", "Настройки", "Налаштування"), "Настройки");
    }

    #[test]
    fn supports_all_25_languages_with_unique_codes() {
        assert_eq!(UiLang::ALL.len(), 25);
        for &lang in UiLang::ALL {
            assert_eq!(UiLang::from_code(lang.code()), Some(lang));
            assert!(!lang.t("settings.title").is_empty());
            assert!(!lang.t("tab.updates").is_empty());
        }
        assert!(UiLang::Ar.is_rtl());
        assert!(!UiLang::Uk.is_rtl());
    }

    #[test]
    fn all_catalog_entries_have_valid_translations_for_25_languages() {
        let keys = crate::i18n_catalog::catalog_keys();
        assert!(!keys.is_empty());
        let mut seen_codes = std::collections::HashSet::new();
        for &lang in UiLang::ALL {
            assert!(
                seen_codes.insert(lang.code()),
                "Duplicate language code: {}",
                lang.code()
            );
            assert!(!lang.native_name().trim().is_empty());
            for &key in &keys {
                let val = lang.t(key);
                assert!(
                    !val.trim().is_empty(),
                    "Empty translation for key '{key}' in {:?}",
                    lang
                );
                assert!(
                    !val.contains('\u{FFFD}'),
                    "Corrupted encoding character in key '{key}' for {:?}",
                    lang
                );
                assert_ne!(
                    val, key,
                    "Missing translation for catalog key '{key}' in {:?}",
                    lang
                );
            }
        }
        assert_eq!(UiLang::Fr.t("nonexistent.fallback.key"), "nonexistent.fallback.key");
    }
}
