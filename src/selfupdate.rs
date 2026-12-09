//! cwb'nin kendi guncellemesi. Arayuz acilinca GitHub'daki son surume bir kez bakilir
//! (kimliksiz API saatte 60 istege izin verir, acilis basina bir istek yeterince az).
//! Guncelle'ye basilinca dosya indirilir, GitHub'daki SHA-256 ozetiyle dogrulanir ve
//! kurulur: kurulu kopyada kurucu sessiz calisir, tasinabilir kopyada exe degistirilir.

use crate::extras;
use crate::lang::t;
use crate::latest;
use crate::util;
use anyhow::{anyhow, Context, Result};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const LATEST: &str =
    "https://api.github.com/repos/Carl00-mpeek/carl-windows-builder/releases/latest";
const FILES: &str = "https://github.com/Carl00-mpeek/carl-windows-builder/releases/download/";
const NOTES: &str = "https://github.com/Carl00-mpeek/carl-windows-builder/releases/tag/v";
const SETUP: &str = "cwb-setup-x64.exe";
const PORTABLE_EXE: &str = "cwb-portable-x64.exe";
const PORTABLE_ZIP: &str = "cwb-portable-x64.zip";
/// Inno Setup'in kurulum klasorune biraktigi kaldirici; kurulu kopyayi bundan taniriz.
const UNINSTALLER: &str = "unins000.exe";
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Bu kopyanin nasil guncellenecegi.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// Kurucuyla kuruldu: yeni kurucu sessiz calisir.
    Installed,
    /// Yaninda `catalogs` klasoru olan tasinabilir zip: zip acilir, dosyalar degisir.
    PortableZip,
    /// Tek basina exe: yalnizca exe degisir.
    PortableExe,
}

impl Kind {
    fn asset(self) -> &'static str {
        match self {
            Kind::Installed => SETUP,
            Kind::PortableZip => PORTABLE_ZIP,
            Kind::PortableExe => PORTABLE_EXE,
        }
    }
}

/// GitHub'daki daha yeni surum ve bu kopyaya uygun dosyasi.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    url: String,
    sha256: String,
    kind: Kind,
}

impl Release {
    /// GitHub'daki surum notlari sayfasi.
    pub fn notes_url(&self) -> String {
        format!("{NOTES}{}", self.version)
    }
}

fn exe() -> Result<PathBuf> {
    Ok(std::env::current_exe()?)
}

fn kind_of(exe: &Path) -> Kind {
    let dir = exe.parent().unwrap_or(Path::new("."));
    if dir.join(UNINSTALLER).exists() {
        Kind::Installed
    } else if dir.join("catalogs").is_dir() {
        Kind::PortableZip
    } else {
        Kind::PortableExe
    }
}

/// "v1.2.3" ya da "1.2.3-beta" -> [1, 2, 3].
fn numbers(version: &str) -> Vec<u64> {
    let v = version.trim().trim_start_matches(['v', 'V']);
    let v = v.split(['-', '+']).next().unwrap_or_default();
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

fn is_newer(remote: &str, current: &str) -> bool {
    let (mut a, mut b) = (numbers(remote), numbers(current));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

/// `releases/latest` yanitindan bu kopyaya uygun, ozeti bilinen dosyayi bulur.
/// Surum yeni degilse ya da dosya yoksa `None`.
fn parse(json: &str, current: &str, kind: Kind) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let version = v["tag_name"].as_str()?.trim_start_matches(['v', 'V']);
    // Surum, notlar sayfasinin adresine de girer; yalnizca sayi ve nokta kabul edilir.
    if version.is_empty() || !version.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    if !is_newer(version, current) {
        return None;
    }
    let asset = v["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == kind.asset())?;
    let url = asset["browser_download_url"].as_str()?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    url.starts_with(FILES).then(|| Release {
        version: version.to_string(),
        url: url.to_string(),
        sha256: sha256.to_uppercase(),
        kind,
    })
}

/// GitHub'a bir kez sorar. Hata olursa (internet yok, depo gizli) `None`.
pub fn check() -> Option<Release> {
    let mut args = latest::CURL_ARGS.to_vec();
    args.extend([
        "--max-time",
        "20",
        "-H",
        "Accept: application/vnd.github+json",
        LATEST,
    ]);
    let json = util::run(&latest::curl_exe(), &args).ok()?;
    parse(&json, env!("CARGO_PKG_VERSION"), kind_of(&exe().ok()?))
}

/// Onceki guncellemeden kalan eski exe'yi siler.
pub fn clean_up() {
    let Ok(exe) = exe() else {
        return;
    };
    let old = old_path(&exe);
    if !old.exists() {
        return;
    }
    // Guncellemeden hemen sonra eski surum henuz kapaniyor olabilir; biraz beklenir.
    std::thread::spawn(move || {
        for _ in 0..20 {
            if std::fs::remove_file(&old).is_ok() || !old.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.old")
}

fn temp_dir() -> PathBuf {
    std::env::temp_dir().join("cwb-update")
}

/// Indirir, dogrular ve kurulumu baslatir. `Ok` donerse program kapanmalidir:
/// yeni surum (kurucu bittikten sonra) kendiliginden acilir.
pub fn install(release: &Release) -> Result<()> {
    let exe = exe()?;
    let dir = temp_dir();
    let _ = std::fs::remove_dir_all(&dir);
    util::ensure_dir(&dir)?;
    let file = dir.join(release.kind.asset());
    extras::download(&release.url, &file).context(t(
        "Güncelleme indirilemedi. İnternet bağlantısını kontrol edin.",
        "Could not download the update. Check the internet connection.",
    ))?;
    if extras::sha256(&file)? != release.sha256 {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(anyhow!(t(
            "İnen dosya GitHub'daki özetle uyuşmuyor, silindi. Yeniden deneyin.",
            "The downloaded file does not match the hash on GitHub and was deleted. Try again."
        )));
    }
    match release.kind {
        Kind::Installed => run_setup(&file, &exe),
        Kind::PortableExe => {
            swap_exe(&file, &exe)?;
            restart(&exe)
        }
        Kind::PortableZip => {
            let unpacked = dir.join("zip");
            util::powershell(&format!(
                "$ErrorActionPreference='Stop'; Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                util::ps_escape(&file),
                util::ps_escape(&unpacked)
            ))?;
            replace_files(&unpacked, &exe)?;
            restart(&exe)
        }
    }
}

/// Bu program kapandiktan sonra kurucuyu sessiz calistirir (yonetici izni ister),
/// sonra programi yeniden acar. Izin verilmezse eski surum yeniden acilir.
fn run_setup(setup: &Path, exe: &Path) -> Result<()> {
    let script = format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; \
         try {{ Start-Process -FilePath '{setup}' -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART' -Verb RunAs -Wait }} catch {{ }}; \
         Start-Process -FilePath '{exe}'",
        pid = std::process::id(),
        setup = util::ps_escape(setup),
        exe = util::ps_escape(exe),
    );
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(util::CREATE_NO_WINDOW)
        // Konsolu birakilmis bir islemin std tutamaclari gecersizdir; miras
        // birakilirsa CreateProcess "istek desteklenmiyor" (os error 50) der.
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context(t("Kurucu başlatılamadı.", "Could not start the installer."))?;
    Ok(())
}

/// Calisan exe silinemez ama yeniden adlandirilabilir: eskisi `.old` olur, yenisi
/// yerine gecer. `.old` bir sonraki acilista silinir.
fn swap_exe(new: &Path, exe: &Path) -> Result<()> {
    let staged = exe.with_extension("exe.new");
    let help = t(
        "Program klasörüne yazılamadı. cwb'yi yazılabilir bir klasöre taşıyın ya da yönetici olarak açın.",
        "Could not write to the program folder. Move cwb to a writable folder or open it as administrator.",
    );
    std::fs::copy(new, &staged).context(help)?;
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(exe, &old) {
        let _ = std::fs::remove_file(&staged);
        return Err(e).context(help);
    }
    if let Err(e) = std::fs::rename(&staged, exe) {
        // Eski exe yerine geri konur; program calismaya devam eder.
        let _ = std::fs::rename(&old, exe);
        return Err(e).context(help);
    }
    Ok(())
}

/// Acilmis zipteki dosyalari programin klasorune koyar; `cwb.exe` calisan exe'nin
/// yerine gecer, klasorler (catalogs) tamamen yenilenir.
fn replace_files(unpacked: &Path, exe: &Path) -> Result<()> {
    let target = exe.parent().unwrap_or(Path::new("."));
    let new_exe = unpacked.join("cwb.exe");
    if !new_exe.is_file() {
        return Err(anyhow!(t(
            "Zip dosyasında cwb.exe yok.",
            "The zip file has no cwb.exe."
        )));
    }
    swap_exe(&new_exe, exe)?;
    for entry in std::fs::read_dir(unpacked)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.eq_ignore_ascii_case("cwb.exe") {
            continue;
        }
        let dest = target.join(&name);
        if entry.file_type()?.is_dir() {
            let _ = std::fs::remove_dir_all(&dest);
            copy_dir(&entry.path(), &dest)?;
        } else {
            std::fs::copy(entry.path(), &dest)?;
        }
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    util::ensure_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else {
            std::fs::copy(entry.path(), &dest)?;
        }
    }
    Ok(())
}

/// Yeni exe'yi konsolsuz baslatir.
fn restart(exe: &Path) -> Result<()> {
    Command::new(exe)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .creation_flags(DETACHED_PROCESS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context(t(
            "Yeni sürüm açılamadı. cwb'yi yeniden açın.",
            "Could not open the new version. Open cwb again.",
        ))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(tag: &str, name: &str, url: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","draft":false,"prerelease":false,"assets":[
                {{"name":"{name}","browser_download_url":"{url}","digest":"sha256:abc123"}}]}}"#
        )
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("0.5.10", "0.5.9"));
        assert!(is_newer("v1.0", "0.9.9"));
        assert!(is_newer("0.5.6", "0.5.5"));
        assert!(!is_newer("0.5.5", "0.5.5"));
        assert!(!is_newer("0.5.4", "0.5.5"));
        assert!(!is_newer("0.5.5-beta", "0.5.5"));
    }

    #[test]
    fn newer_release_with_the_right_file_is_offered() {
        let url = format!("{FILES}v0.5.6/{SETUP}");
        let r = parse(&json("v0.5.6", SETUP, &url), "0.5.5", Kind::Installed).unwrap();
        assert_eq!(r.version, "0.5.6");
        assert_eq!(r.sha256, "ABC123");
        assert_eq!(r.url, url);
        assert_eq!(
            r.notes_url(),
            "https://github.com/Carl00-mpeek/carl-windows-builder/releases/tag/v0.5.6"
        );
    }

    #[test]
    fn odd_tag_names_are_ignored() {
        let url = format!("{FILES}v0.6.0/{SETUP}");
        for tag in ["v0.6.0?x=1", "v0.6.0/../a", "v", "latest"] {
            assert!(parse(&json(tag, SETUP, &url), "0.5.5", Kind::Installed).is_none());
        }
    }

    #[test]
    fn same_version_missing_file_or_foreign_url_is_ignored() {
        let url = format!("{FILES}v0.5.6/{SETUP}");
        assert!(parse(&json("v0.5.5", SETUP, &url), "0.5.5", Kind::Installed).is_none());
        // Kurucu henuz yuklenmemis: kurulu kopyaya teklif edilmez.
        let exe_url = format!("{FILES}v0.5.6/{PORTABLE_EXE}");
        let exe_json = json("v0.5.6", PORTABLE_EXE, &exe_url);
        assert!(parse(&exe_json, "0.5.5", Kind::Installed).is_none());
        assert!(parse(&exe_json, "0.5.5", Kind::PortableExe).is_some());
        let foreign = json("v0.5.6", SETUP, "https://example.com/cwb-setup-x64.exe");
        assert!(parse(&foreign, "0.5.5", Kind::Installed).is_none());
        assert!(parse("not json", "0.5.5", Kind::Installed).is_none());
    }

    #[test]
    fn swap_replaces_the_exe_and_keeps_the_old_one_aside() {
        let dir = std::env::temp_dir().join(format!("cwb-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("cwb.exe");
        let new = dir.join("download.exe");
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        swap_exe(&new, &exe).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(old_path(&exe)).unwrap(), "old");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
