//! Katalog modeli: kaldirilabilir uygulamalar/ozellikler/bilesenler ve
//! gizlilik (telemetri) ogeleri. JSON ile tasinir; arayuzde secilebilir liste.

use crate::lang::{self, t};
use crate::tr;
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
    pub fn label(self) -> &'static str {
        match self {
            Risk::Safe => t("güvenli", "safe"),
            Risk::Low => t("düşük", "low"),
            Risk::Medium => t("orta", "medium"),
            Risk::High => t("yüksek", "high"),
            Risk::Never => t("KİLİTLİ", "LOCKED"),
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
    /// Sistem uygulamasinin kurulmasini engelle (paket adi, surumsuz).
    #[serde(rename = "system_app_remove")]
    SystemAppRemove { name: String },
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

/// Ogenin Ingilizce metinleri; bos birakilan alan Turkce gosterilir.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ItemText {
    pub name: String,
    pub category: String,
    pub description: String,
    pub breaks_if_removed: Vec<String>,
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
    /// Windows'un bir ozelligini kapatmaz, Windows'ta olmayan bir ayari uygular.
    /// Arayuzde anahtari acilinca secilir; otekiler anahtari kapatilinca secilir.
    #[serde(default)]
    pub adds: bool,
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
    #[serde(default)]
    pub en: ItemText,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    #[serde(default, rename = "nameEn")]
    pub name_en: String,
    #[serde(default)]
    pub select: Vec<String>,
    /// `select` icindekilerden kapatilmakla kalmayip kaldirilacak olanlar.
    #[serde(default)]
    pub remove: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default = "one", rename = "schemaVersion")]
    pub schema_version: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default, rename = "titleEn")]
    pub title_en: String,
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
        serde_json::from_str(s).context(t(
            "Katalog JSON cozulemedi",
            "Could not parse the catalog JSON",
        ))
    }

    pub fn from_file(path: &Path) -> Result<Catalog> {
        let s = std::fs::read_to_string(path).with_context(|| {
            tr!(
                "Katalog okunamadi: {}",
                "Could not read the catalog: {}",
                path.display()
            )
        })?;
        Catalog::from_str(&s)
    }

    /// Metinleri Ingilizceleriyle degistirir.
    fn use_english(&mut self) {
        fn swap(text: &mut String, en: &str) {
            if !en.is_empty() {
                *text = en.to_string();
            }
        }
        swap(&mut self.title, &self.title_en);
        for p in &mut self.presets {
            swap(&mut p.name, &p.name_en);
        }
        for i in &mut self.items {
            swap(&mut i.name, &i.en.name);
            swap(&mut i.category, &i.en.category);
            swap(&mut i.description, &i.en.description);
            if !i.en.breaks_if_removed.is_empty() {
                i.breaks_if_removed = i.en.breaks_if_removed.clone();
            }
        }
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

/// Once `catalogs/<name>` dosyasini, yoksa gomulu surumu secili dilde yukler.
pub fn load_catalog(name: &str, builtin: &str, base_dir: &Path) -> Result<Catalog> {
    let file = base_dir.join("catalogs").join(name);
    let mut cat = if file.exists() {
        Catalog::from_file(&file)?
    } else {
        Catalog::from_str(builtin)?
    };
    if lang::current() == lang::Lang::En {
        cat.use_english();
    }
    crate::guard::clean(&mut cat);
    Ok(cat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_item_has_english_text() {
        for json in [BUILTIN_APPS, BUILTIN_TELEMETRY] {
            let cat = Catalog::from_str(json).unwrap();
            assert!(!cat.title_en.is_empty());
            for i in &cat.items {
                assert!(!i.en.name.is_empty(), "{}", i.id);
                assert!(!i.en.category.is_empty(), "{}", i.id);
                assert!(!i.en.description.is_empty(), "{}", i.id);
                assert_eq!(
                    i.en.breaks_if_removed.len(),
                    i.breaks_if_removed.len(),
                    "{}",
                    i.id
                );
            }
        }
    }

    #[test]
    fn carlui_presets_select_what_they_promise() {
        let apps = Catalog::from_str(BUILTIN_APPS).unwrap();
        let tel = Catalog::from_str(BUILTIN_TELEMETRY).unwrap();
        let select = |cat: &Catalog, id: &str| {
            let p = cat.presets.iter().find(|p| p.id == id).unwrap();
            assert!(p.select.iter().all(|s| cat.find(s).is_some()));
            p.select.clone()
        };
        let all = |cat: &Catalog| cat.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        // Yuz ve parmak izi kurulumu dizustu bilgisayarlar icin kalir; klasik Not
        // Defteri de metin dosyalari acilabilsin diye.
        let mut wanted = all(&apps);
        wanted.retain(|i| i != "sysapp.hello" && i != "cap.notepad");
        assert_eq!(select(&apps, "carlui-recommend"), wanted);
        // Performance klasik Windows programlarina dokunmaz.
        wanted.retain(|i| {
            ![
                "appx.paint",
                "cap.wordpad",
                "cap.wmp",
                "cap.powershellise",
                "cap.mspaint",
                "feat.powershellv2",
            ]
            .contains(&i.as_str())
        });
        assert_eq!(select(&apps, "carlui-performance"), wanted);
        // Performance Edge'i kaldirir, ayarina gerek kalmaz.
        let mut performance = all(&tel);
        performance.retain(|i| i != "tel.edge");
        assert_eq!(select(&tel, "carlui-performance"), performance);
        // Kaldirilacaklar secili ve kaldirilabilir olmali. Defender yalnizca kapatilir.
        for p in apps.presets.iter().chain(&tel.presets) {
            assert!(p.remove.is_empty() || p.id == "carlui-performance");
            assert!(p.remove.iter().all(|id| p.select.contains(id)
                && id != "sys.defender"
                && !tel.find(id).unwrap().remove_actions.is_empty()));
        }
        let recommend = select(&tel, "carlui-recommend");
        assert!(recommend.iter().any(|i| i == "sys.windowsupdate"));
        assert!(!recommend.iter().any(|i| i == "sys.defender"));
        assert!(all(&tel)
            .iter()
            .filter(|i| i.starts_with("tel."))
            .all(|i| recommend.contains(i)));
    }

    /// Anahtarin yaninda "kapali" yazan bir ad, kapatinca ne olacagini belirsiz birakir.
    #[test]
    fn names_do_not_state_on_or_off() {
        for json in [BUILTIN_APPS, BUILTIN_TELEMETRY] {
            for i in Catalog::from_str(json).unwrap().items {
                let words = format!("{} {}", i.name, i.en.name).to_lowercase();
                let state = ["açık", "kapalı", "kapat", "off", "disable", "disabled"];
                assert!(
                    !words
                        .split(|c: char| !c.is_alphabetic())
                        .any(|w| state.contains(&w)),
                    "{}: {words}",
                    i.id
                );
                // Eklenen ayarin silinecek dosyasi olmaz; Kaldır secicisi ters calisirdi.
                assert!(!i.adds || i.remove_actions.is_empty(), "{}", i.id);
            }
        }
    }

    /// Update kapaliyken de Store uygulama kurabilmeli; bunlarin her biri Store'u bozar.
    #[test]
    fn update_and_defender_off_keep_the_store_working() {
        let tel = Catalog::from_str(BUILTIN_TELEMETRY).unwrap();
        let needed = ["wuauserv", "DoSvc", "BITS", "InstallService"];
        let blocking = [
            "DisableWindowsUpdateAccess",
            "DoNotConnectToWindowsUpdateInternetLocations",
            "RemoveWindowsStore",
        ];
        for item in &tel.items {
            for action in item.actions.iter().chain(&item.remove_actions) {
                let bad = match action {
                    Action::ServiceSet { service, start } => {
                        *start == 4 && needed.contains(&service.as_str())
                    }
                    Action::ServiceDelete { service } => needed.contains(&service.as_str()),
                    Action::RegSet { name, .. } => blocking.contains(&name.as_str()),
                    _ => false,
                };
                assert!(!bad, "{}: {action:?}", item.id);
            }
        }
        // Guncelleme aramasi yine de bos adrese gitmeli.
        for id in ["sys.windowsupdate", "sys.updatelock"] {
            assert!(tel.find(id).unwrap().actions.iter().any(
                |a| matches!(a, Action::RegSet { name, value, .. } if name == "UseWUServer" && value == 1)
            ));
        }
    }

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
