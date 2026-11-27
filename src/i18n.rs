use std::sync::OnceLock;

pub const ENV: &str = "LIGHTSHOW_LANG";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    French,
}

impl Language {
    pub fn parse(value: &str) -> Option<Self> {
        match value.split(['-', '_']).next()?.to_ascii_lowercase().as_str() {
            "en" => Some(Self::English),
            "fr" => Some(Self::French),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        self.select("en", "fr")
    }

    pub fn select<T>(self, english: T, french: T) -> T {
        match self {
            Self::English => english,
            Self::French => french,
        }
    }
}

static LANGUAGE: OnceLock<Language> = OnceLock::new();

pub fn initialize(requested: Option<Language>) {
    LANGUAGE.get_or_init(|| {
        requested
            .or_else(|| std::env::var(ENV).ok().and_then(|value| Language::parse(&value)))
            .unwrap_or_default()
    });
}

pub fn language() -> Language {
    LANGUAGE.get().copied().unwrap_or_default()
}

macro_rules! tr {
    ($english:literal, $french:literal) => {
        crate::i18n::language().select($english, $french)
    };
}

macro_rules! tr_format {
    ($english:literal, $french:literal $(, $args:expr)* $(,)?) => {
        match crate::i18n::language() {
            crate::i18n::Language::English => format!($english $(, $args)*),
            crate::i18n::Language::French => format!($french $(, $args)*),
        }
    };
}
