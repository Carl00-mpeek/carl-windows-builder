//! Mount edilmis imajin surum/build tespiti (offline SOFTWARE hive'indan).

use crate::registry::{Hive, OfflineHives};
use crate::tr;
use anyhow::Result;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct WinVersion {
    #[allow(dead_code)]
    pub product_name: String,
    pub edition_id: String,
    pub display_version: String,
    pub installation_type: String,
    pub current_build: u32,
    pub ubr: u32,
}

impl WinVersion {
    pub fn is_win11(&self) -> bool {
        self.current_build >= 22000
    }

    pub fn family(&self) -> &'static str {
        if self.is_win11() {
            "Windows 11"
        } else {
            "Windows 10"
        }
    }

    /// "19045.5011" bicimi.
    pub fn build_ubr(&self) -> String {
        format!("{}.{}", self.current_build, self.ubr)
    }

    pub fn summary(&self) -> String {
        format!(
            "{} {} ({}), build {} [{}]",
            self.family(),
            self.edition_id,
            self.display_version,
            self.build_ubr(),
            self.installation_type
        )
    }
}

/// Mount edilmis imajin SOFTWARE hive'ini yukleyip surum okur.
/// Not: cagiran, `hives` icinde SOFTWARE'in yuklenmesine izin vermis olmali;
/// bu fonksiyon gerekli hive'i kendisi yukler.
pub fn detect(hives: &mut OfflineHives) -> Result<WinVersion> {
    hives.load(Hive::Software)?;
    const CV: &str = r"Microsoft\Windows NT\CurrentVersion";

    let read_sz = |n: &str| hives.read_value(Hive::Software, CV, n).unwrap_or_default();
    let current_build = hives
        .read_value(Hive::Software, CV, "CurrentBuildNumber")
        .or_else(|| hives.read_value(Hive::Software, CV, "CurrentBuild"))
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let ubr = hives.read_dword(Hive::Software, CV, "UBR").unwrap_or(0);

    Ok(WinVersion {
        product_name: read_sz("ProductName"),
        edition_id: read_sz("EditionID"),
        display_version: read_sz("DisplayVersion"),
        installation_type: read_sz("InstallationType"),
        current_build,
        ubr,
    })
}

/// Statik referans tablosu: bilinen (yaklasik) son UBR'ler.
/// UYARI: bu tablo derleme anindaki bilgidir, ESKIMIS olabilir. Kesin karar icin
/// https://learn.microsoft.com/windows/release-health sayfasi kontrol edilmeli.
struct KnownBuild {
    build: u32,
    latest_ubr: u32,
    note: &'static str,
}

const KNOWN: &[KnownBuild] = &[
    KnownBuild {
        build: 19045,
        latest_ubr: 6456,
        note: "Win10 22H2",
    },
    KnownBuild {
        build: 22621,
        latest_ubr: 4460,
        note: "Win11 22H2",
    },
    KnownBuild {
        build: 22631,
        latest_ubr: 4460,
        note: "Win11 23H2",
    },
    KnownBuild {
        build: 26100,
        latest_ubr: 2605,
        note: "Win11 24H2",
    },
];

pub struct OutdatedVerdict {
    pub outdated: bool,
    pub message: String,
}

/// Imajin guncel olup olmadigini statik tabloyla kiyaslar (referans, kesin degil).
pub fn check_outdated(v: &WinVersion) -> OutdatedVerdict {
    if let Some(k) = KNOWN.iter().find(|k| k.build == v.current_build) {
        if v.ubr < k.latest_ubr {
            return OutdatedVerdict {
                outdated: true,
                message: tr!("Imaj UBR {} < referans son UBR {} ({}). Guncelleme ONERILIR (temizlikten ONCE). [referans statik, dogrulanmadi]", "Image UBR {} < latest reference UBR {} ({}). Updating is RECOMMENDED (BEFORE cleanup). [static reference, not verified]",
                    v.ubr, k.latest_ubr, k.note
                ),
            };
        }
        return OutdatedVerdict {
            outdated: false,
            message: tr!("Imaj guncel gorunuyor (UBR {} >= referans {}) [referans statik, dogrulanmadi].", "The image looks up to date (UBR {} >= reference {}) [static reference, not verified].",
                v.ubr, k.latest_ubr
            ),
        };
    }
    OutdatedVerdict {
        outdated: false,
        message: tr!("Build {} referans tabloda yok; guncellik elle dogrulanmali (release-health sayfasi).", "Build {} is not in the reference table; check whether it is current by hand (release-health page).",
            v.current_build
        ),
    }
}

/// Guvenlik kontrolu: ISO yapisi beklenen mi (install.wim/esd var mi).
#[allow(dead_code)]
pub fn find_install_image(sources_dir: &Path) -> Option<std::path::PathBuf> {
    for name in ["install.wim", "install.esd"] {
        let p = sources_dir.join(name);
        if p.exists() {
            return Some(p);
        }
    }
    None
}
