use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    English,
    #[default]
    Russian,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::Russian];

    pub fn index(self) -> i32 {
        self as i32
    }

    pub fn locale(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Russian => "ru",
        }
    }

    pub fn russian(self) -> bool {
        self == Self::Russian
    }

    pub fn format_datetime(self, time: chrono::NaiveDateTime) -> String {
        let format = match self {
            Self::English => "%m/%d/%Y %I:%M:%S %p",
            Self::Russian => "%d.%m.%Y %H:%M:%S",
        };
        time.format(format).to_string()
    }

    /// Explicit-language lookup for text rendered in Rust, independent of the UI locale.
    pub fn text(self, source: &'static str) -> &'static str {
        match self {
            Self::English => source,
            Self::Russian => russian_translation(source),
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/translations.rs"));
