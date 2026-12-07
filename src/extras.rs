//! Ilk oturum acilisinda kurulan ekler: CarlUI - Performance guc plani ve ISLC.

use crate::config::BuildConfig;
use crate::lang::t;
use crate::latest;
use crate::util;
use anyhow::{anyhow, Context, Result};
use std::path::Path;

const SCRIPT: &str = include_str!("first-logon.ps1");
/// Wagnardsoft'un degistirilmemis kurulum dosyasi. Ozet, winget kaydindakiyle ayni.
/// Surum degisirse ikisi birlikte guncellenmeli.
const ISLC_URL: &str = "https://download.wagnardsoft.com/ISLC/ISLC%20v1.0.4.8_setup.exe";
const ISLC_SHA256: &str = "6292D1C55F671AEF93C4E8E2DF554753E7457B361771844FE92A812801956E3C";
const ISLC_SETUP: &str = "ISLC-setup.exe";
pub const LICENSES_URL: &str =
    "https://github.com/Carl00-mpeek/carl-windows-builder/blob/main/THIRD-PARTY.md";

/// Ilk acilista calisacak komut; ek secilmediyse `None`.
pub fn first_logon_command(cfg: &BuildConfig) -> Option<String> {
    let mut args = String::new();
    if cfg.power_plan {
        args.push_str(" -PowerPlan");
    }
    if cfg.islc {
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
            "power_plan ve islc icin unattend.enabled acik olmali.",
            "power_plan and islc need unattend.enabled to be on."
        )));
    }
    Ok(())
}

/// ISLC kurulum dosyasini indirir ve dogrular. Saglam bir kopya varsa yeniden indirmez.
pub fn download_islc(dir: &Path) -> Result<()> {
    let path = dir.join(ISLC_SETUP);
    if path.exists() && islc_is_intact(&path)? {
        return Ok(());
    }
    util::step(t(
        "ISLC indiriliyor (wagnardsoft.com)",
        "Downloading ISLC (wagnardsoft.com)",
    ));
    let file = path.display().to_string();
    let mut args = latest::CURL_ARGS.to_vec();
    args.extend(["--max-time", "300", "--retry", "3", "-o", &file, ISLC_URL]);
    util::run(&latest::curl_exe(), &args).context(t(
        "ISLC indirilemedi. Internet baglantisini kontrol edin ya da ISLC secenegini kapatin",
        "Could not download ISLC. Check the internet connection or turn off the ISLC option",
    ))?;
    if !islc_is_intact(&path)? {
        let _ = std::fs::remove_file(&path);
        return Err(anyhow!(t(
            "Inen ISLC dosyasi beklenen ozetle uyusmuyor, silindi. ISLC secenegini kapatip devam edebilirsiniz.",
            "The downloaded ISLC file does not match the expected hash and was deleted. You can continue with the ISLC option off."
        )));
    }
    Ok(())
}

fn islc_is_intact(path: &Path) -> Result<bool> {
    let hash = util::powershell(&format!(
        "$ErrorActionPreference='Stop'; $s=[IO.File]::OpenRead('{}'); try {{ [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($s)).Replace('-','') }} finally {{ $s.Dispose() }}",
        util::ps_escape(path)
    ))?;
    Ok(hash.trim() == ISLC_SHA256)
}

/// Betigi ve `download_islc` ile inen kurulum dosyasini mount edilmis imaja kopyalar.
pub fn stage(cfg: &BuildConfig, mnt: &Path) -> Result<()> {
    let files = mnt.join(r"Windows\Setup\Files");
    util::ensure_dir(&files)?;
    std::fs::write(files.join("cwb-first-logon.ps1"), SCRIPT)?;
    if cfg.islc {
        std::fs::copy(cfg.work_dir.join(ISLC_SETUP), files.join(ISLC_SETUP))
            .context(t("ISLC kopyalanamadi", "Could not copy ISLC"))?;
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
        cfg.islc = true;
        let cmd = first_logon_command(&cfg).unwrap();
        assert!(cmd.ends_with(" -PowerPlan -Islc"));
        cfg.unattend.enabled = false;
        assert!(check(&cfg).is_err());
    }

    #[test]
    fn script_is_ascii() {
        assert!(SCRIPT.is_ascii());
    }
}
