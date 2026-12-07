//! Ilk oturum acilisinda kurulan ekler: CarlUI - Performance guc plani ve ISLC.

use crate::config::BuildConfig;
use crate::lang::t;
use crate::tr;
use crate::util;
use anyhow::{anyhow, Context, Result};
use std::path::Path;

const SCRIPT: &str = include_str!("first-logon.ps1");
const ISLC_EXE: &str = "Intelligent standby list cleaner ISLC.exe";
/// ISLC kurucusunun varsayilan klasoru.
pub const ISLC_DIR: &str = r"C:\Program Files\ISLC";

pub const LICENSES_URL: &str =
    "https://github.com/Carl00-mpeek/carl-windows-builder/blob/main/THIRD-PARTY.md";

pub fn is_islc_dir(dir: &Path) -> bool {
    dir.join(ISLC_EXE).is_file()
}

/// Ilk acilista calisacak komut; ek secilmediyse `None`.
pub fn first_logon_command(cfg: &BuildConfig) -> Option<String> {
    let mut args = String::new();
    if cfg.power_plan {
        args.push_str(" -PowerPlan");
    }
    if cfg.islc_dir.is_some() {
        args.push_str(" -Islc");
    }
    (!args.is_empty()).then(|| {
        format!(
            r"powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File C:\Windows\Setup\Files\cwb-first-logon.ps1{args}"
        )
    })
}

/// Uzun islem baslamadan eksikleri bildirir.
pub fn check(cfg: &BuildConfig) -> Result<()> {
    if first_logon_command(cfg).is_some() && !cfg.unattend.enabled {
        return Err(anyhow!(t(
            "power_plan ve islc_dir icin unattend.enabled acik olmali.",
            "power_plan and islc_dir need unattend.enabled to be on."
        )));
    }
    match &cfg.islc_dir {
        Some(dir) if !is_islc_dir(dir) => Err(anyhow!(tr!(
            "ISLC bu klasorde bulunamadi: {}",
            "ISLC not found in this folder: {}",
            dir.display()
        ))),
        _ => Ok(()),
    }
}

/// Betigi ve ISLC klasorunu mount edilmis imaja kopyalar.
pub fn stage(cfg: &BuildConfig, mnt: &Path) -> Result<()> {
    let files = mnt.join(r"Windows\Setup\Files");
    util::ensure_dir(&files)?;
    std::fs::write(files.join("cwb-first-logon.ps1"), SCRIPT)?;
    if let Some(dir) = &cfg.islc_dir {
        copy_dir(dir, &mnt.join(r"Program Files\ISLC"))
            .context(t("ISLC kopyalanamadi", "Could not copy ISLC"))?;
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else {
            std::fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_follows_choices() {
        let mut cfg = BuildConfig::sample();
        assert!(first_logon_command(&cfg).is_none());
        cfg.power_plan = true;
        assert!(first_logon_command(&cfg).unwrap().ends_with(" -PowerPlan"));
        assert!(check(&cfg).is_ok());
        cfg.islc_dir = Some(r"Z:\yok".into());
        let cmd = first_logon_command(&cfg).unwrap();
        assert!(cmd.ends_with(" -PowerPlan -Islc"));
        assert!(check(&cfg).is_err());
        cfg.islc_dir = None;
        cfg.unattend.enabled = false;
        assert!(check(&cfg).is_err());
    }

    #[test]
    fn script_is_ascii() {
        assert!(SCRIPT.is_ascii());
    }
}
