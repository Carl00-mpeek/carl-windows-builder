//! Arayuz dili: Turkce ya da Ingilizce. Metinler kullanildiklari yerde iki
//! dilde yan yana yazilir: `t("Türkçe", "English")` ya da `tr!(..)`.

use crate::util;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Lang {
    Tr,
    En,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Tr => "tr",
            Lang::En => "en",
        }
    }

    /// Windows'un gorunen dili Turkce ise Turkce, degilse Ingilizce.
    pub fn of_windows() -> Lang {
        const TURKISH: u16 = 0x1f;
        // SAFETY: parametresiz, yan etkisiz Win32 cagrisi.
        if unsafe { GetUserDefaultUILanguage() } & 0x3ff == TURKISH {
            Lang::Tr
        } else {
            Lang::En
        }
    }
}

pub fn current() -> Lang {
    if ENGLISH.load(Ordering::Relaxed) {
        Lang::En
    } else {
        Lang::Tr
    }
}

pub fn set(lang: Lang) {
    ENGLISH.store(lang == Lang::En, Ordering::Relaxed);
}

fn saved_path() -> Option<PathBuf> {
    let dir = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(dir)
            .join("CarlWindowsBuilder")
            .join("lang.txt"),
    )
}

/// Son secilen dil; hic secilmemisse Windows'un dili.
pub fn init() {
    let saved = saved_path().and_then(|p| std::fs::read_to_string(p).ok());
    set(match saved.as_deref().map(str::trim) {
        Some("tr") => Lang::Tr,
        Some("en") => Lang::En,
        _ => Lang::of_windows(),
    });
}

/// Dili degistirir ve sonraki acilislar icin hatirlar.
pub fn choose(lang: Lang) {
    set(lang);
    // Yazilamazsa secim yalnizca bu pencerede gecerli olur.
    if let Some(path) = saved_path() {
        if path.parent().is_some_and(|d| util::ensure_dir(d).is_ok()) {
            let _ = std::fs::write(&path, lang.code());
        }
    }
}

pub fn t(tr: &'static str, en: &'static str) -> &'static str {
    match current() {
        Lang::Tr => tr,
        Lang::En => en,
    }
}

/// `format!` gibi, ama iki dilde: `tr!("{n} paket", "{n} packages")`.
#[macro_export]
macro_rules! tr {
    ($tr:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        match $crate::lang::current() {
            $crate::lang::Lang::Tr => format!($tr $(, $arg)*),
            $crate::lang::Lang::En => format!($en $(, $arg)*),
        }
    };
}
