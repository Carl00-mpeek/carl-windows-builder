//! DISM sarmalayici.
//!
//! Tasarim karari: WIM bicimini / bilesen deposunu sifirdan yazmak yerine
//! isletim sisteminin KENDI DISM'ini surer. Iki yol kullanilir:
//!  - Yapisal veri okuma (edition listesi, provisioned AppX, capability, feature):
//!    PowerShell DISM cmdlet'leri `ConvertTo-Json` ile; cikti yerellestirilmemis,
//!    alan adlari sabit (Turkce Windows'ta bile parse edilebilir).
//!  - Islemler (mount/unmount/remove/add/cleanup/export): `dism.exe` cikis koduyla.
//!
//! DISM surum uyumu: host DISM'i imajdan eski olabilir. ADK "Deployment Tools"
//! DISM'i varsa oncelikli kullanilir (bkz. `dism_exe`).

use crate::lang::t;
use crate::tr;
use crate::util;
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// ADK "Deployment Tools" icindeki bir dosya; ADK baska klasore kurulmus olabilir.
pub fn adk_tool(file: &str) -> Option<PathBuf> {
    // ADK kurulu bilgisayarda ADK'siz yolu denemek icin.
    if std::env::var_os("CWB_NO_ADK").is_some() {
        return None;
    }
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| {
        util::powershell(
            r"[string](Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots' -ErrorAction SilentlyContinue).KitsRoot10",
        )
        .ok()
        .map(|s| PathBuf::from(s.trim()))
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10"))
    });
    let path = root
        .join(r"Assessment and Deployment Kit\Deployment Tools\amd64")
        .join(file);
    path.exists().then_some(path)
}

/// Kullanilacak dism.exe yolunu bulur. ADK varsa onu, yoksa sistemdekini.
pub fn dism_exe() -> String {
    adk_tool(r"DISM\dism.exe").map_or_else(
        || "dism.exe".to_string(),
        |p| p.to_string_lossy().into_owned(),
    )
}

fn dism_image_args(mnt: &Path, scratch: Option<&Path>) -> Vec<String> {
    let mut v = vec![
        format!("/Image:{}", mnt.display()),
        "/English".to_string(), // cikti dilini sabitle (operasyonlarda bile log tutarliligi)
    ];
    if let Some(s) = scratch {
        v.push(format!("/ScratchDir:{}", s.display()));
    }
    v
}

/// Bir WIM/ESD dosyasindaki edition/index listesini dondurur.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ImageEntry {
    #[serde(rename = "ImageIndex")]
    pub index: u32,
    #[serde(rename = "ImageName")]
    pub name: Option<String>,
    #[serde(rename = "ImageDescription")]
    pub description: Option<String>,
    /// Varsayilan arayuz dili ("tr-TR"); okunamadiysa yok.
    #[serde(rename = "Language", default)]
    pub language: Option<String>,
    /// Imajdaki butun arayuz dilleri, virgulle ayrilmis.
    #[serde(rename = "Languages", default)]
    pub languages: Option<String>,
}

impl ImageEntry {
    /// Secilebilecek arayuz dilleri; okunamadiysa bos.
    pub fn languages(&self) -> Vec<String> {
        let all = self.languages.as_deref().or(self.language.as_deref());
        all.unwrap_or_default()
            .split(',')
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }
}

/// Tek bir index icin ayrintili surum bilgisi.
#[allow(dead_code)]
#[derive(Debug, Deserialize, Clone)]
pub struct ImageDetail {
    #[serde(rename = "ImageName")]
    pub name: Option<String>,
    #[serde(rename = "Version")]
    pub version: Option<String>,
    #[serde(rename = "Build")]
    pub build: Option<serde_json::Value>,
    #[serde(rename = "SpBuild")]
    pub sp_build: Option<serde_json::Value>,
    #[serde(rename = "EditionId")]
    pub edition_id: Option<String>,
    #[serde(rename = "InstallationType")]
    pub installation_type: Option<String>,
    #[serde(rename = "ProductName")]
    pub product_name: Option<String>,
    #[serde(rename = "Architecture")]
    pub architecture: Option<serde_json::Value>,
}

/// Provisioned AppX paketi.
#[allow(dead_code)]
#[derive(Debug, Deserialize, Clone)]
pub struct AppxEntry {
    #[serde(rename = "DisplayName")]
    pub display_name: Option<String>,
    #[serde(rename = "PackageName")]
    pub package_name: Option<String>,
    #[serde(rename = "Version")]
    pub version: Option<String>,
    #[serde(rename = "Architecture")]
    pub architecture: Option<serde_json::Value>,
}

/// JSON ciktisini diziye cevirir: tek nesne de olsa dizi yap.
fn json_array<T: for<'de> Deserialize<'de>>(raw: &str) -> Result<Vec<T>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let val: serde_json::Value = serde_json::from_str(raw).context(t(
        "DISM JSON ciktisi okunamadi",
        "Could not read the DISM JSON output",
    ))?;
    let items = match val {
        serde_json::Value::Array(a) => a,
        other => vec![other],
    };
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        out.push(serde_json::from_value(it).context(t(
            "DISM JSON ogesi cozulemedi",
            "Could not parse a DISM JSON item",
        ))?);
    }
    Ok(out)
}

/// WIM/ESD icindeki edition listesini okur.
pub fn get_editions(wim: &Path) -> Result<Vec<ImageEntry>> {
    let script = format!(
        "$p='{}'; @(Get-WindowsImage -ImagePath $p | ForEach-Object {{ $d = Get-WindowsImage -ImagePath $p -Index $_.ImageIndex -ErrorAction SilentlyContinue; $one = $all = $null; if ($d.Languages) {{ $one = [string]$d.Languages[[int]$d.DefaultLanguageIndex]; $all = $d.Languages -join ',' }}; [pscustomobject]@{{ ImageIndex=$_.ImageIndex; ImageName=$_.ImageName; ImageDescription=$_.ImageDescription; Language=$one; Languages=$all }} }}) | ConvertTo-Json -Depth 3 -Compress",
        util::ps_escape(wim)
    );
    json_array(&util::powershell(&script)?)
}

/// Belirli bir index icin ayrintili surum bilgisi.
pub fn get_image_detail(wim: &Path, index: u32) -> Result<ImageDetail> {
    let script = format!(
        "Get-WindowsImage -ImagePath '{}' -Index {} | Select-Object ImageName,Version,Build,SpBuild,EditionId,InstallationType,ProductName,Architecture | ConvertTo-Json -Depth 3 -Compress",
        util::ps_escape(wim),
        index
    );
    let raw = util::powershell(&script)?;
    serde_json::from_str(raw.trim()).context(t(
        "Imaj ayrinti JSON'u cozulemedi",
        "Could not parse the image details JSON",
    ))
}

/// Mount edilmis imajdaki provisioned AppX paketlerini listeler.
pub fn get_provisioned_appx(mnt: &Path) -> Result<Vec<AppxEntry>> {
    let script = format!(
        "@(Get-AppxProvisionedPackage -Path '{}' | Select-Object DisplayName,PackageName,Version,Architecture) | ConvertTo-Json -Depth 3 -Compress",
        util::ps_escape(mnt)
    );
    json_array(&util::powershell(&script)?)
}

/// Imajda kurulu capability adlari. -LimitAccess: Windows Update'e sorma.
pub fn installed_capabilities(mnt: &Path) -> Result<Vec<String>> {
    let script = format!(
        "@(Get-WindowsCapability -Path '{}' -LimitAccess | Where-Object {{ [string]$_.State -in 'Installed','InstallPending' }} | ForEach-Object {{ $_.Name }}) | ConvertTo-Json -Compress",
        util::ps_escape(mnt)
    );
    json_array(&util::powershell(&script)?)
}

/// Dosyalari imajda duran optional feature adlari (kapali olsa da).
pub fn present_features(mnt: &Path) -> Result<Vec<String>> {
    let script = format!(
        "@(Get-WindowsOptionalFeature -Path '{}' | Where-Object {{ [string]$_.State -ne 'DisabledWithPayloadRemoved' }} | ForEach-Object {{ $_.FeatureName }}) | ConvertTo-Json -Compress",
        util::ps_escape(mnt)
    );
    json_array(&util::powershell(&script)?)
}

// ---- Islemler (dism.exe cikis koduyla) ----

fn run_dism(args: &[String]) -> Result<()> {
    let dism = dism_exe();
    let argref: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    util::info(&format!("dism {}", argref.join(" ")));
    let code = util::run_streaming(&dism, &argref)?;
    if code != 0 {
        return Err(anyhow!(tr!(
            "DISM islemi 0x{code:08X} ({code}) kodu ile basarisiz",
            "DISM failed with code 0x{code:08X} ({code})"
        )));
    }
    Ok(())
}

/// WIM imajini mount eder.
pub fn mount(wim: &Path, index: u32, mnt: &Path, scratch: &Path) -> Result<()> {
    util::ensure_dir(mnt)?;
    util::ensure_dir(scratch)?;
    run_dism(&[
        "/Mount-Image".into(),
        format!("/ImageFile:{}", wim.display()),
        format!("/Index:{index}"),
        format!("/MountDir:{}", mnt.display()),
        format!("/ScratchDir:{}", scratch.display()),
    ])
}

/// Mount edilmis imaji kaydeder (commit) veya atar (discard) ve ayirir.
pub fn unmount(mnt: &Path, commit: bool) -> Result<()> {
    let mode = if commit { "/Commit" } else { "/Discard" };
    run_dism(&[
        "/Unmount-Image".into(),
        format!("/MountDir:{}", mnt.display()),
        mode.into(),
    ])
}

/// Provisioned AppX paketini kaldirir (tam PackageName gerekir).
pub fn remove_provisioned_appx(mnt: &Path, package_name: &str) -> Result<()> {
    let mut args = dism_image_args(mnt, None);
    args.push("/Remove-ProvisionedAppxPackage".into());
    args.push(format!("/PackageName:{package_name}"));
    run_dism(&args)
}

/// Capability kaldirir.
pub fn remove_capability(mnt: &Path, name: &str) -> Result<()> {
    let mut args = dism_image_args(mnt, None);
    args.push("/Remove-Capability".into());
    args.push(format!("/CapabilityName:{name}"));
    run_dism(&args)
}

/// Optional feature'i devre disi birakir; remove_payload=true ise payload'i da siler.
pub fn disable_feature(mnt: &Path, name: &str, remove_payload: bool) -> Result<()> {
    let mut args = dism_image_args(mnt, None);
    args.push("/Disable-Feature".into());
    args.push(format!("/FeatureName:{name}"));
    if remove_payload {
        args.push("/Remove".into());
    }
    run_dism(&args)
}

/// .msu/.cab paketi ekler (guncelleme entegrasyonu).
pub fn add_package(mnt: &Path, package: &Path, scratch: &Path) -> Result<()> {
    let mut args = dism_image_args(mnt, Some(scratch));
    args.push("/Add-Package".into());
    args.push(format!("/PackagePath:{}", package.display()));
    run_dism(&args)
}

/// WinSxS temizligi + ResetBase (yalnizca tum guncellemeler eklendikten SONRA).
pub fn cleanup_resetbase(mnt: &Path, scratch: &Path) -> Result<()> {
    let mut args = dism_image_args(mnt, Some(scratch));
    args.push("/Cleanup-Image".into());
    args.push("/StartComponentCleanup".into());
    args.push("/ResetBase".into());
    run_dism(&args)
}

/// Imaji disa aktarir (yeniden sikistirma). compress: "max" | "fast" | "recovery".
pub fn export_image(src_wim: &Path, src_index: u32, dst_wim: &Path, compress: &str) -> Result<()> {
    run_dism(&[
        "/Export-Image".into(),
        format!("/SourceImageFile:{}", src_wim.display()),
        format!("/SourceIndex:{src_index}"),
        format!("/DestinationImageFile:{}", dst_wim.display()),
        format!("/Compress:{compress}"),
        "/CheckIntegrity".into(),
    ])
}

/// Yarim kalmis mount noktalarini temizler (kesinti sonrasi kurtarma).
pub fn cleanup_mountpoints() -> Result<()> {
    run_dism(&["/Cleanup-Mountpoints".into()])
}

/// Windows'un kaydettigi butun WIM mount klasorleri.
fn mounted_dirs() -> Result<Vec<PathBuf>> {
    let out = util::powershell(
        r"@(Get-ChildItem 'HKLM:\SOFTWARE\Microsoft\WIMMount\Mounted Images' -ErrorAction SilentlyContinue | ForEach-Object { $_.GetValue('Mount Path') }) -join [char]10",
    )?;
    Ok(out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect())
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| {
        let full = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        full.to_string_lossy().trim_end_matches('\\').to_lowercase()
    };
    key(a) == key(b)
}

/// Yarida kesilen bir islemden kalan mount'u atar; yalnizca verilen klasore dokunur.
/// Yapilmazsa yeni mount 0xC1420127 ile basarisiz olur. Donus: kalinti var miydi.
pub fn discard_leftover(mnt: &Path) -> Result<bool> {
    let mounted = || -> Result<bool> { Ok(mounted_dirs()?.iter().any(|d| same_dir(d, mnt))) };
    if !mounted()? {
        return Ok(false);
    }
    util::step(t(
        "Yarida kalan onceki islem temizleniyor",
        "Clearing an earlier build that was interrupted",
    ));
    crate::registry::unload_leftovers(mnt);
    // Kayit bozuksa discard basarisiz olur; onu Cleanup-Mountpoints siler.
    if unmount(mnt, false).is_err() || mounted()? {
        cleanup_mountpoints()?;
    }
    if mounted()? {
        return Err(anyhow!(tr!(
            "Onceki islemden kalan imaj ayrilamadi: {}\nBilgisayari yeniden baslatip tekrar deneyin ya da baska bir calisma klasoru secin.",
            "The image left by an earlier build could not be unmounted: {}\nRestart the PC and try again, or choose another working folder.",
            mnt.display()
        )));
    }
    Ok(true)
}

/// ESD'yi (veya tek index'i) WIM'e export eder; mount edilebilir hale getirir.
pub fn esd_to_wim(esd: &Path, index: u32, dst_wim: &Path) -> Result<()> {
    export_image(esd, index, dst_wim, "max")
}

/// ADK DISM bulundu mu bilgisini dondurur (uyari amacli).
pub fn using_adk_dism() -> bool {
    dism_exe().contains("Assessment and Deployment Kit")
}

#[allow(dead_code)]
pub fn as_pathbuf(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_dir_ignores_case_and_trailing_slash() {
        let a = Path::new(r"C:\cwb-work\mnt");
        assert!(same_dir(a, Path::new(r"c:\CWB-Work\mnt\")));
        assert!(same_dir(a, Path::new("C:/cwb-work/mnt")));
        assert!(!same_dir(a, Path::new(r"C:\cwb-work\mnt2")));
        assert!(!same_dir(a, Path::new(r"D:\cwb-work\mnt")));
    }

    #[test]
    fn mount_list_is_readable() {
        mounted_dirs().unwrap();
        let free = std::env::temp_dir().join("cwb-not-mounted");
        assert!(!discard_leftover(&free).unwrap());
    }
}
