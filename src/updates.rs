//! Guncelleme (SSU/LCU/.NET CU) entegrasyonu. SOKUMDEN ONCE calistirilir.
//!
//! Not: Bu klasordeki paketleri kullanici saglar (indirme: latest.rs). SSU, LCU'dan
//! once uygulanmali; Win11 24H2+ checkpoint CU'larda hedef ve onceki
//! checkpoint .msu'lari ayni klasorde olmalidir.

use crate::dism;
use crate::tr;
use crate::util;
use anyhow::{Context, Result};
use std::path::Path;

/// Bir klasordeki .msu/.cab paketlerini sirali olarak ekler.
/// Siralama: ad icinde "ssu" gecenler once, sonra digerleri (alfabetik).
pub fn integrate_dir(mnt: &Path, updates_dir: &Path, scratch: &Path) -> Result<usize> {
    if !updates_dir.exists() {
        return Ok(0);
    }
    let mut packages: Vec<std::path::PathBuf> = std::fs::read_dir(updates_dir)
        .with_context(|| {
            tr!(
                "Guncelleme klasoru okunamadi: {}",
                "Could not read the updates folder: {}",
                updates_dir.display()
            )
        })?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            ext == "msu" || ext == "cab"
        })
        .collect();

    packages.sort_by_key(|p| {
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        // SSU (0) < digerleri (1), sonra ad.
        let prio = if name.contains("ssu") { 0 } else { 1 };
        (prio, name)
    });

    let mut count = 0;
    for pkg in &packages {
        util::step(&tr!(
            "Guncelleme ekleniyor: {}",
            "Adding update: {}",
            pkg.file_name().unwrap_or_default().to_string_lossy()
        ));
        dism::add_package(mnt, pkg, scratch)?;
        count += 1;
    }
    Ok(count)
}
