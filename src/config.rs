//! Build yapilandirmasi (JSON ile). `cwb sample-config` ornek uretir.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalAccountCfg {
    pub name: String,
    #[serde(default)]
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UnattendCfg {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub bypass_hw_check: bool,
    #[serde(default)]
    pub bypass_microsoft_account: bool,
    #[serde(default)]
    pub local_account: Option<LocalAccountCfg>,
    #[serde(default = "locale_default")]
    pub locale: String,
    /// Klavye ve bolge bicimi; verilmezse `locale` ile ayni.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

impl UnattendCfg {
    pub fn region(&self) -> &str {
        self.region.as_deref().unwrap_or(&self.locale)
    }
}

fn locale_default() -> String {
    "tr-TR".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildConfig {
    /// Girdi ISO yolu.
    pub iso_in: PathBuf,
    /// Cikti ISO yolu.
    pub out_iso: PathBuf,
    /// Calisma klasoru (buyuk, SSD onerilir).
    pub work_dir: PathBuf,
    /// Kurulacak/islenecek edition index'i.
    #[serde(default = "one_u32")]
    pub edition_index: u32,
    /// Yalnizca secili edition'i birak (diger index'leri at).
    #[serde(default)]
    pub keep_single_edition: bool,

    /// Kaldirilacak uygulama/ozellik id'leri (apps katalogu).
    #[serde(default)]
    pub remove_apps: Vec<String>,
    /// Uygulama on ayari kullan ("recommended").
    #[serde(default)]
    pub apps_preset: Option<String>,

    /// Uygulanacak telemetri/gizlilik id'leri (telemetry katalogu).
    #[serde(default)]
    pub telemetry: Vec<String>,
    /// Telemetri on ayari kullan ("recommended").
    #[serde(default)]
    pub telemetry_preset: Option<String>,

    /// Kapatmakla kalmayip imajdan da silinecek oge id'leri (telemetry katalogu).
    #[serde(default)]
    pub purge: Vec<String>,

    /// Son toplu guncellemeyi Microsoft'tan indirip ekle. Sokumden ONCE.
    #[serde(default)]
    pub latest_update: bool,
    /// `latest_update` en yenisi yerine bu guncellemeyi eklesin ("KB5066791").
    #[serde(default)]
    pub update_kb: Option<String>,
    /// Guncelleme paketleri klasoru (.msu/.cab). Sokumden ONCE eklenir.
    #[serde(default)]
    pub updates_dir: Option<PathBuf>,

    /// CarlUI'nin son surumunu indirip imaja ekle; ilk acilista kurulur.
    #[serde(default)]
    pub carlui: bool,
    /// Indirmek yerine kullanilacak CarlUI-Setup.exe.
    #[serde(default)]
    pub carlui_setup: Option<PathBuf>,
    #[serde(default)]
    pub carlui_wallpaper: bool,

    /// Ilk acilista CarlUI - Performance guc planini kur ve etkinlestir.
    #[serde(default)]
    pub power_plan: bool,
    /// ISLC'yi indirip imaja ekle; ilk acilista kurulur ve RAM'e gore ayarlanir.
    #[serde(default)]
    pub islc: bool,
    /// Her acilista 30 saniye sonra eski gecici dosyalari silen gorev.
    #[serde(default)]
    pub startup_cleanup: bool,
    /// PowerShell 7'nin son surumunu indirip imaja ekle; ilk acilista kurulur.
    #[serde(default)]
    pub powershell7: bool,
    /// Visual C++ 2005-2022 ve DirectX (2010) calisma kitapliklarini ekle.
    #[serde(default)]
    pub runtimes: bool,
    /// Eksik suruculeri (ve NVIDIA Denetim Masasi'ni) yeni Windows'ta indirip kur.
    #[serde(default)]
    pub drivers: bool,
    /// CarlUI Tools'u masaustune koy. Store kaldirilinca bu kapaliyken de konur.
    #[serde(default)]
    pub tools: bool,

    /// WinSxS temizligi + ResetBase (yalnizca guncelleme sonrasi).
    #[serde(default)]
    pub cleanup_resetbase: bool,
    /// Yeniden sikistirma: "max" | "recovery" | null.
    #[serde(default)]
    pub recompress: Option<String>,

    /// ISO birim etiketi.
    #[serde(default = "label_default")]
    pub label: String,

    /// autounattend.xml.
    #[serde(default)]
    pub unattend: UnattendCfg,
}

fn one_u32() -> u32 {
    1
}
fn label_default() -> String {
    "CWB_WIN".to_string()
}

impl BuildConfig {
    pub fn from_file(path: &Path) -> Result<Self> {
        let s = std::fs::read_to_string(path)
            .with_context(|| format!("Yapilandirma okunamadi: {}", path.display()))?;
        serde_json::from_str(&s).context("Yapilandirma JSON cozulemedi")
    }

    pub fn sample() -> Self {
        BuildConfig {
            iso_in: PathBuf::from(r"C:\ISO\Win11_24H2.iso"),
            out_iso: PathBuf::from(r"C:\ISO\CarlWindows.iso"),
            work_dir: PathBuf::from(r"C:\cwb-work"),
            edition_index: 6,
            keep_single_edition: true,
            remove_apps: vec![],
            apps_preset: Some("recommended".to_string()),
            telemetry: vec![],
            telemetry_preset: Some("recommended".to_string()),
            purge: vec![],
            latest_update: false,
            update_kb: None,
            updates_dir: None,
            carlui: true,
            carlui_setup: None,
            carlui_wallpaper: false,
            power_plan: false,
            islc: false,
            startup_cleanup: false,
            powershell7: false,
            runtimes: false,
            drivers: false,
            tools: false,
            cleanup_resetbase: true,
            recompress: Some("max".to_string()),
            label: "CARL_WIN11".to_string(),
            unattend: UnattendCfg {
                enabled: true,
                bypass_hw_check: false,
                bypass_microsoft_account: true,
                local_account: None,
                locale: "tr-TR".to_string(),
                region: None,
            },
        }
    }

    pub fn wants_carlui(&self) -> bool {
        self.carlui || self.carlui_setup.is_some()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let s = serde_json::to_string_pretty(self)?;
        std::fs::write(path, s)
            .with_context(|| format!("Yapilandirma yazilamadi: {}", path.display()))
    }

    pub fn write_sample(path: &Path) -> Result<()> {
        Self::sample().save(path)
    }
}
