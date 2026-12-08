//! ISO mount/cikarma, calisma kopyasi ve install.wim hazirligi.

use crate::dism;
use crate::lang::t;
use crate::tr;
use crate::util;
use anyhow::{anyhow, Context, Result};
use std::path::{Path, PathBuf};

/// Calisma klasorleri.
pub struct WorkDirs {
    pub root: PathBuf,
    pub iso_extract: PathBuf,
    pub mnt: PathBuf,
    pub scratch: PathBuf,
    pub out: PathBuf,
}

impl WorkDirs {
    pub fn create(root: &Path) -> Result<Self> {
        let w = WorkDirs {
            root: root.to_path_buf(),
            iso_extract: root.join("iso"),
            mnt: root.join("mnt"),
            scratch: root.join("scratch"),
            out: root.join("out"),
        };
        for d in [&w.root, &w.iso_extract, &w.mnt, &w.scratch, &w.out] {
            util::ensure_dir(d)?;
        }
        Ok(w)
    }

    /// Klasoru bu surece ayirir; donen dosya acik kaldikca ikinci bir islem baslayamaz.
    /// Surec kapanirsa kilidi Windows kaldirir.
    pub fn lock(root: &Path) -> Result<std::fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(root.join("cwb.lock"))
            .with_context(|| {
                tr!(
                    "Calisma klasoru kullanilamiyor, baska bir cwb islemi suruyor olabilir: {}",
                    "The working folder is not available, another cwb build may be using it: {}",
                    root.display()
                )
            })
    }

    pub fn sources(&self) -> PathBuf {
        self.iso_extract.join("sources")
    }
}

/// ISO'yu mount eder ve surucu harfini (ornegin "E:") dondurur.
pub fn mount_iso(iso: &Path) -> Result<String> {
    let script = format!(
        "$img = Mount-DiskImage -ImagePath '{}' -PassThru; ($img | Get-Volume).DriveLetter",
        util::ps_escape(iso)
    );
    let letter = util::powershell(&script)?;
    let letter = letter.trim();
    if letter.is_empty() {
        return Err(anyhow!(tr!(
            "ISO mount edildi ama surucu harfi okunamadi",
            "The ISO was mounted but its drive letter could not be read"
        )));
    }
    Ok(format!("{letter}:"))
}

/// ISO'yu ayirir.
pub fn dismount_iso(iso: &Path) -> Result<()> {
    let script = format!(
        "Dismount-DiskImage -ImagePath '{}' | Out-Null",
        util::ps_escape(iso)
    );
    util::powershell(&script)?;
    Ok(())
}

/// ISO icerigini calisma klasorune kopyalar (robocopy) ve salt-okunur bayragi kaldirir.
pub fn extract_iso(drive: &str, dest: &Path) -> Result<()> {
    util::ensure_dir(dest)?;
    // Onceki calismadan kalanlar yeni ISO'ya karismasin (ozellikle install.esd'li
    // ISO'larda eski install.wim kullanilirdi).
    for stale in [
        r"sources\install.wim",
        r"sources\install.esd",
        "autounattend.xml",
    ] {
        let p = dest.join(stale);
        if p.exists() {
            let _ = util::capture("attrib", &["-r", &p.to_string_lossy()]);
            std::fs::remove_file(&p).with_context(|| {
                tr!(
                    "Eski dosya silinemedi: {}",
                    "Could not delete the old file: {}",
                    p.display()
                )
            })?;
        }
    }
    let src = format!("{drive}\\");
    // robocopy cikis kodu 0-7 basari, >=8 hata.
    let out = util::capture(
        "robocopy",
        &[
            &src,
            &dest.to_string_lossy(),
            "/E",
            "/NFL",
            "/NDL",
            "/NJH",
            "/NJS",
            "/NP",
            "/R:1",
            "/W:1",
        ],
    )?;
    let code = out.status.code().unwrap_or(16);
    if code >= 8 {
        return Err(anyhow!(tr!(
            "robocopy ISO kopyalama hatasi (kod {code})",
            "robocopy failed to copy the ISO (code {code})"
        )));
    }
    // Salt-okunuru kaldir.
    let _ = util::capture(
        "attrib",
        &["-r", "/s", "/d", &format!("{}\\*", dest.display())],
    );
    Ok(())
}

/// sources klasorunde install.wim/esd bulur; esd ise secili index'i wim'e cevirir.
/// Donus: (mount edilecek wim yolu, mount index'i).
pub fn prepare_install_wim(sources: &Path, index: u32, scratch: &Path) -> Result<(PathBuf, u32)> {
    let wim = sources.join("install.wim");
    let esd = sources.join("install.esd");
    if wim.exists() {
        return Ok((wim, index));
    }
    if esd.exists() {
        util::step(t(
            "install.esd bulundu; secili edition WIM'e cevriliyor...",
            "Found install.esd; converting the chosen edition to WIM...",
        ));
        let new_wim = sources.join("install.wim");
        dism::esd_to_wim(&esd, index, &new_wim)?;
        // ESD'yi kaldir; artik WIM kullanilacak (tek index -> index 1).
        let _ = std::fs::remove_file(&esd);
        let _ = scratch; // ayni imzayi koru
        return Ok((new_wim, 1));
    }
    Err(anyhow!(tr!(
        "sources klasorunde install.wim veya install.esd bulunamadi: {}",
        "No install.wim or install.esd in the sources folder: {}",
        sources.display()
    )))
}

/// Tek edition birakmak icin: secili index'i yeni wim'e export edip orijinalin yerine koyar.
pub fn keep_single_edition(wim: &Path, index: u32, scratch: &Path) -> Result<()> {
    let tmp = scratch.join("install_single.wim");
    if tmp.exists() {
        let _ = std::fs::remove_file(&tmp);
    }
    dism::export_image(wim, index, &tmp, "max")?;
    std::fs::rename(&tmp, wim).with_context(|| {
        t(
            "Tek-edition WIM yerine konamadi",
            "Could not replace the WIM with the single-edition one",
        )
    })?;
    Ok(())
}

/// Build sonrasi install.wim'i export ile yeniden sikistirir (bitmis mount uzerinde).
pub fn recompress(wim: &Path, scratch: &Path, compress: &str) -> Result<()> {
    let tmp = scratch.join("install_final.wim");
    if tmp.exists() {
        let _ = std::fs::remove_file(&tmp);
    }
    // Tek index varsayimi (keep_single_edition sonrasi index 1).
    dism::export_image(wim, 1, &tmp, compress)?;
    std::fs::rename(&tmp, wim).with_context(|| {
        t(
            "Yeniden sikistirilan WIM yerine konamadi",
            "Could not replace the WIM with the recompressed one",
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_dir_lock_is_exclusive() {
        let dir = std::env::temp_dir().join(format!("cwb-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = WorkDirs::lock(&dir).unwrap();
        assert!(WorkDirs::lock(&dir).is_err());
        drop(first);
        assert!(WorkDirs::lock(&dir).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
