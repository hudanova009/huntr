//! The language HAVEN speaks: interface messages, AI output, reports and playbooks.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Id,
    En,
}

impl Lang {
    pub fn parse(code: &str) -> Option<Self> {
        match code {
            "id" => Some(Lang::Id),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Id => "id",
            Lang::En => "en",
        }
    }
}

#[cfg(not(test))]
mod store {
    use super::Lang;
    use std::sync::atomic::{AtomicU8, Ordering};

    static CURRENT: AtomicU8 = AtomicU8::new(Lang::Id as u8);

    pub fn get() -> Lang {
        if CURRENT.load(Ordering::Relaxed) == Lang::En as u8 { Lang::En } else { Lang::Id }
    }

    pub fn set(lang: Lang) {
        CURRENT.store(lang as u8, Ordering::Relaxed);
    }
}

/// Tests run side by side, so each one has its own language.
#[cfg(test)]
mod store {
    use super::Lang;
    use std::cell::Cell;

    thread_local!(static CURRENT: Cell<Lang> = const { Cell::new(Lang::Id) });

    pub fn get() -> Lang {
        CURRENT.get()
    }

    pub fn set(lang: Lang) {
        CURRENT.set(lang);
    }
}

pub use store::{get as current, set as set_current};

/// Text for the operator in the current language: `tr!("Indonesia {}", "English {}", value)`.
#[macro_export]
macro_rules! tr {
    ($id:literal, $en:literal $(, $($arg:tt)*)?) => {
        match $crate::i18n::current() {
            $crate::i18n::Lang::Id => format!($id $(, $($arg)*)?),
            $crate::i18n::Lang::En => format!($en $(, $($arg)*)?),
        }
    };
}
