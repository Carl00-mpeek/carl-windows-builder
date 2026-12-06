//! Katalog modeli: kaldirilabilir uygulamalar/ozellikler/bilesenler ve
//! gizlilik (telemetri) ogeleri. JSON ile tasinir; arayuzde secilebilir liste.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    Safe,
    Low,
    Medium,
    High,
    /// Secilemez; sistem icin gerekli.
    Never,
}

impl Risk {
    #[allow(dead_code)]
    pub fn rank(self) -> u8 {
        match self {
            Risk::Safe => 0,
            Risk::Low => 1,
            Risk::Medium => 2,
            Risk::High => 3,
            Risk::Never => 4,
        }
    }
    pub fn label_tr(self) -> &'static str {
        match self {
            Risk::Safe => "güvenli",
            Risk::Low => "düşük",
            Risk::Medium => "orta",
            Risk::High => "yüksek",
            Risk::Never => "KİLİTLİ",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliesTo {
    #[serde(default = "default_true")]
    pub win10: bool,
    #[serde(default = "default_true")]
    pub win11: bool,
    #[serde(default)]
    pub min_build: Option<u32>,
    #[serde(default)]
    pub max_build: Option<u32>,
}

// Elle yazildi: turetilen Default win10/win11'i false yapar ve appliesTo'su
// olmayan her oge sessizce atlanirdi.
impl Default for AppliesTo {
    fn default() -> Self {
        AppliesTo {
            win10: true,
            win11: true,
            min_build: None,
            max_build: None,
        }
    }
}

fn default_true() -> bool {
    true
}

impl AppliesTo {
    /// Hedef (win11 mi, build) bu ogeye uyuyor mu?
    pub fn matches(&self, is_win11: bool, build: u32) -> bool {
        let os_ok = if is_win11 { self.win11 } else { self.win10 };
        let min_ok = self.min_build.map(|m| build >= m).unwrap_or(true);
        let max_ok = self.max_build.map(|m| build <= m).unwrap_or(true);
        os_ok && min_ok && max_ok
    }
}

/// Registry veri tipi.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum RegKind {
    Dword,
    Sz,
    #[serde(rename = "EXPAND_SZ")]
    ExpandSz,
}

/// Bir ogeyi uygulamak icin yapilacak somut islem.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Action {
    /// Provisioned AppX kaldir (DisplayName onekiyle eslesen tum paketler).
    #[serde(rename = "appx_remove")]
    AppxRemove {
        #[serde(rename = "displayNamePrefix")]
        display_name_prefix: String,
    },
    /// Capability kaldir.
    #[serde(rename = "capability_remove")]
    CapabilityRemove { name: String },
    /// Optional feature devre disi birak.
    #[serde(rename = "feature_disable")]
    FeatureDisable {
        name: String,
        #[serde(default, rename = "removePayload")]
        remove_payload: bool,
    },
    /// Registry degeri yaz.
    #[serde(rename = "reg_set")]
    RegSet {
        hive: String,
        key: String,
        name: String,
        kind: RegKind,
        value: serde_json::Value,
    },
    /// Registry degeri sil.
    #[serde(rename = "reg_delete")]
    RegDelete {
        hive: String,
        key: String,
        name: String,
    },
    /// Registry anahtari (alt agac) sil.
    #[serde(rename = "reg_delete_key")]
    RegDeleteKey { hive: String, key: String },
    /// Servis Start tipini ayarla.
    #[serde(rename = "service_set")]
    ServiceSet { service: String, start: u32 },
    /// Servis kaydini tamamen sil (yalnizca guard.rs izin listesindekiler).
    #[serde(rename = "service_delete")]
    ServiceDelete { service: String },
    /// Zamanlanmis gorevi (XML dosyasi + TaskCache) sil.
    #[serde(rename = "task_delete")]
    TaskDelete { path: String },
    /// Dosya ya da klasoru (imaj icinde goreli yol) sil. takeown/icacls gerekebilir.
    #[serde(rename = "file_delete")]
    FileDelete { path: String },
    /// "Deprovisioned" anahtari ekle (feature update'te geri gelmesini engeller).
    #[serde(rename = "deprovision")]
    Deprovision {
        #[serde(rename = "packageFamilyName")]
        package_family_name: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: String,
    pub risk: Risk,
    #[serde(default, rename = "defaultSelected")]
    pub default_selected: bool,
    #[serde(default)]
    pub description: String,
    #[serde(default, rename = "appliesTo")]
    pub applies_to: AppliesTo,
    #[serde(default, rename = "breaksIfRemoved")]
    pub breaks_if_removed: Vec<String>,
    #[serde(default)]
    pub actions: Vec<Action>,
    /// Doluysa oge yalnizca kapatilmaz, "Kaldır" da secilebilir: once `actions`,
    /// sonra bunlar uygulanir.
    #[serde(default, rename = "removeActions")]
    pub remove_actions: Vec<Action>,
    #[serde(default = "default_true")]
    pub reversible: bool,
    #[serde(default, rename = "reverseNote")]
    pub reverse_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub select: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default = "one", rename = "schemaVersion")]
    pub schema_version: u32,
    #[serde(default)]
    pub title: String,
    pub items: Vec<Item>,
    #[serde(default)]
    pub presets: Vec<Preset>,
    /// Sistemi bozacagi icin guard.rs tarafindan cikarilan islemler.
    #[serde(skip)]
    pub blocked: Vec<String>,
}

fn one() -> u32 {
    1
}

impl Catalog {
    pub fn from_str(s: &str) -> Result<Catalog> {
        serde_json::from_str(s).context("Katalog JSON cozulemedi")
    }

    pub fn from_file(path: &Path) -> Result<Catalog> {
        let s = std::fs::read_to_string(path)
            .with_context(|| format!("Katalog okunamadi: {}", path.display()))?;
        Catalog::from_str(&s)
    }

    pub fn find(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Hedefe (win11/build) uyan ve verilen azami riske esit/altinda ogeler.
    #[allow(dead_code)]
    pub fn applicable(&self, is_win11: bool, build: u32) -> Vec<&Item> {
        self.items
            .iter()
            .filter(|i| i.risk != Risk::Never && i.applies_to.matches(is_win11, build))
            .collect()
    }
}

// Gomulu varsayilan kataloglar (binary tek dosya calissin).
pub const BUILTIN_APPS: &str = include_str!("../catalogs/apps.json");
pub const BUILTIN_TELEMETRY: &str = include_str!("../catalogs/telemetry.json");

/// Once `catalogs/<name>` dosyasini, yoksa gomulu surumu yukler.
pub fn load_catalog(name: &str, builtin: &str, base_dir: &Path) -> Result<Catalog> {
    let file = base_dir.join("catalogs").join(name);
    let mut cat = if file.exists() {
        Catalog::from_file(&file)?
    } else {
        Catalog::from_str(builtin)?
    };
    crate::guard::clean(&mut cat);
    Ok(cat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_without_applies_to_match_every_windows() {
        let cat = Catalog::from_str(BUILTIN_APPS).unwrap();
        let news = cat.find("appx.bingnews").unwrap();
        assert!(news.applies_to.matches(false, 19045));
        assert!(news.applies_to.matches(true, 26100));
    }

    #[test]
    fn min_build_is_read_from_json() {
        let cat = Catalog::from_str(BUILTIN_TELEMETRY).unwrap();
        let item = cat.find("tel.limitwin11").unwrap();
        assert_eq!(item.applies_to.min_build, Some(22000));
        assert!(!item.applies_to.matches(false, 19045));
    }
}
