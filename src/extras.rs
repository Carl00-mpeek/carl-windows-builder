//! Yeni Windows'a konan ekler: ilk acilista kurulan CarlUI, CarlUI - Performance guc
//! plani ve ISLC, masaustundeki dosyalar.

use crate::config::BuildConfig;
use crate::lang::t;
use crate::latest;
use crate::registry::{Hive, OfflineHives};
use crate::tools;
use crate::tr;
use crate::util;
use anyhow::{anyhow, Context, Result};
use std::path::{Path, PathBuf};

pub const SCRIPT: &str = include_str!("first-logon.ps1");
const BROWSER_SCRIPT: &str = include_str!("browser.ps1");
const TURN_ON_SCRIPT: &str = include_str!("turn-on.ps1");
const DEFAULTS_SCRIPT: &str = include_str!("defaults.ps1");
const CLEANUP_SCRIPT: &str = include_str!("cleanup.ps1");
const DRIVERS_SCRIPT: &str = include_str!("drivers.ps1");
const REFRESH_SCRIPT: &str = include_str!("refresh.ps1");
/// Microsoft Store'un uygulama katalogundaki kimligi.
pub const STORE: &str = "appx.store";
/// Betiklerin imajdaki klasoru. Yalnizca yoneticiler yazabilir.
const FILES: &str = r"Windows\Setup\Files";
/// Wagnardsoft'un degistirilmemis kurulum dosyasi. Ozet, winget kaydindakiyle ayni.
/// Surum degisirse ikisi birlikte guncellenmeli.
const ISLC_URL: &str = "https://download.wagnardsoft.com/ISLC/ISLC%20v1.0.4.8_setup.exe";
const ISLC_SHA256: &str = "6292D1C55F671AEF93C4E8E2DF554753E7457B361771844FE92A812801956E3C";
const ISLC_SETUP: &str = "ISLC-setup.exe";
pub const CARLUI_URL: &str = "https://github.com/Carl00-mpeek/CarlUI";
const CARLUI_LATEST: &str = "https://api.github.com/repos/Carl00-mpeek/CarlUI/releases/latest";
const CARLUI_FILES: &str = "https://github.com/Carl00-mpeek/CarlUI/releases/download/";
const CARLUI_SETUP: &str = "CarlUI-Setup.exe";
const PWSH_LATEST: &str = "https://api.github.com/repos/PowerShell/PowerShell/releases/latest";
const PWSH_FILES: &str = "https://github.com/PowerShell/PowerShell/releases/download/";
const PWSH_ZIP: &str = "PowerShell-7.zip";
const RUNTIMES_DIR: &str = "runtimes";
/// Microsoft'un calisma kitapliklari. Adlar `first-logon.ps1` ile ayni olmali.
/// 2022 surekli yenilendigi icin ozet yerine Microsoft imzasi denetlenir.
const RUNTIMES: &[(&str, &str)] = &[
    ("vc2005_x64.exe", "https://download.microsoft.com/download/8/B/4/8B42259F-5D70-43F4-AC2E-4B208FD8D66A/vcredist_x64.EXE"),
    ("vc2005_x86.exe", "https://download.microsoft.com/download/8/B/4/8B42259F-5D70-43F4-AC2E-4B208FD8D66A/vcredist_x86.EXE"),
    ("vc2008_x64.exe", "https://download.microsoft.com/download/5/D/8/5D8C65CB-C849-4025-8E95-C3966CAFD8AE/vcredist_x64.exe"),
    ("vc2008_x86.exe", "https://download.microsoft.com/download/5/D/8/5D8C65CB-C849-4025-8E95-C3966CAFD8AE/vcredist_x86.exe"),
    ("vc2010_x64.exe", "https://download.microsoft.com/download/1/6/5/165255E7-1014-4D0A-B094-B6A430A6BFFC/vcredist_x64.exe"),
    ("vc2010_x86.exe", "https://download.microsoft.com/download/1/6/5/165255E7-1014-4D0A-B094-B6A430A6BFFC/vcredist_x86.exe"),
    ("vc2012_x64.exe", "https://download.microsoft.com/download/1/6/B/16B06F60-3B20-4FF2-B699-5E9B7962F9AE/VSU_4/vcredist_x64.exe"),
    ("vc2012_x86.exe", "https://download.microsoft.com/download/1/6/B/16B06F60-3B20-4FF2-B699-5E9B7962F9AE/VSU_4/vcredist_x86.exe"),
    ("vc2013_x64.exe", "https://aka.ms/highdpimfc2013x64enu"),
    ("vc2013_x86.exe", "https://aka.ms/highdpimfc2013x86enu"),
    ("vc2022_x64.exe", "https://aka.ms/vs/17/release/vc_redist.x64.exe"),
    ("vc2022_x86.exe", "https://aka.ms/vs/17/release/vc_redist.x86.exe"),
    ("directx.exe", "https://download.microsoft.com/download/8/4/A/84A35BF1-DAFE-4AE8-82AF-AD2AE20B6B14/directx_Jun2010_redist.exe"),
];
pub const LICENSES_URL: &str =
    "https://github.com/Carl00-mpeek/carl-windows-builder/blob/main/THIRD-PARTY.md";

/// Ilk acilista calisacak komut; ek secilmediyse `None`.
pub fn first_logon_command(cfg: &BuildConfig, tel_ids: &[String]) -> Option<String> {
    let mut args = String::new();
    if cfg.power_plan {
        args.push_str(" -PowerPlan");
    }
    if cfg.islc {
        args.push_str(" -Islc");
    }
    for (on, arg) in [
        (cfg.startup_cleanup, " -Cleanup"),
        (cfg.powershell7, " -PowerShell7"),
        (cfg.runtimes, " -Runtimes"),
        (cfg.drivers, " -Drivers"),
        (delivery_later(cfg, tel_ids), " -DeliveryOff"),
    ] {
        if on {
            args.push_str(arg);
        }
    }
    // Windows kurulumu kapatilan Update servisini geri aciyor. Otomatik kurulum yoksa
    // bu betigi calistiracak bir sey de yok.
    if cfg.unattend.enabled && tel_ids.iter().any(|i| i == "sys.windowsupdate") {
        args.push_str(" -UpdateOff");
    }
    (!args.is_empty()).then(|| {
        format!(
            r"powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File C:\Windows\Setup\Files\cwb-first-logon.ps1{args}"
        )
    })
}

/// Update kilidi teslim servisini (DoSvc) kapatir, ama NVIDIA Denetim Masasi'ni Store'dan
/// kurmak icin o gerekir. Ikisi birlikteyse servisi imaj degil, isi bitince surucu betigi kapatir.
pub fn delivery_later(cfg: &BuildConfig, tel_ids: &[String]) -> bool {
    cfg.drivers && tel_ids.iter().any(|i| i == "sys.updatelock")
}

/// CarlUI kurulduktan sonra calisan, varsayilan uygulamalari ayarlayan komut.
pub fn defaults_command(cfg: &BuildConfig) -> Option<String> {
    cfg.unattend.enabled.then(|| {
        r"powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File C:\Windows\Setup\Files\cwb-defaults.ps1".to_string()
    })
}

/// Varsayilan uygulama betigini imaja koyar.
pub fn stage_defaults(mnt: &Path) -> Result<()> {
    let files = mnt.join(FILES);
    util::ensure_dir(&files)?;
    std::fs::write(files.join("cwb-defaults.ps1"), DEFAULTS_SCRIPT)?;
    Ok(())
}

/// Windows Fotograf Goruntuleyicisi imajda duruyor ama yalnizca TIFF acmaya kayitli.
/// Fotograflar uygulamasi silinse de resimler acilabilsin diye diger turler de eklenir.
pub fn enable_photo_viewer(hives: &mut OfflineHives) -> Result<()> {
    const DLL: &str = r#""%ProgramFiles%\Windows Photo Viewer\PhotoViewer.dll""#;
    let open = format!(r"%SystemRoot%\System32\rundll32.exe {DLL}, ImageView_Fullscreen %1");
    let types: [(&str, &[&str], &str); 6] = [
        ("Bitmap", &[".bmp", ".dib"], "imageres.dll,-70"),
        ("JFIF", &[".jfif"], "imageres.dll,-72"),
        ("Jpeg", &[".jpg", ".jpeg", ".jpe"], "imageres.dll,-72"),
        ("Gif", &[".gif"], "imageres.dll,-83"),
        ("Png", &[".png"], "imageres.dll,-71"),
        ("Wdp", &[".wdp", ".jxr"], "wmphoto.dll,-400"),
    ];
    let caps = r"Microsoft\Windows Photo Viewer\Capabilities\FileAssociations";
    for (name, exts, icon) in types {
        let prog = format!("PhotoViewer.FileAssoc.{name}");
        let class = format!(r"Classes\{prog}");
        hives.set_dword(Hive::Software, &class, "ImageOptionFlags", 1)?;
        hives.set_expand_sz(
            Hive::Software,
            &class,
            "FriendlyTypeName",
            r"@%ProgramFiles%\Windows Photo Viewer\PhotoViewer.dll,-3056",
        )?;
        hives.set_expand_sz(
            Hive::Software,
            &format!(r"{class}\DefaultIcon"),
            "",
            &format!(r"%SystemRoot%\System32\{icon}"),
        )?;
        hives.set_expand_sz(
            Hive::Software,
            &format!(r"{class}\shell\open\command"),
            "",
            &open,
        )?;
        hives.set_sz(
            Hive::Software,
            &format!(r"{class}\shell\open\DropTarget"),
            "Clsid",
            "{FFE2A43C-56B9-4bf5-9A79-CC6D4285608A}",
        )?;
        for ext in exts {
            hives.set_sz(Hive::Software, caps, ext, &prog)?;
            hives.set_sz(
                Hive::Software,
                &format!(r"Classes\{ext}\OpenWithProgids"),
                &prog,
                "",
            )?;
        }
    }
    Ok(())
}

/// Uzun islem baslamadan eksikleri bildirir.
pub fn check(cfg: &BuildConfig) -> Result<()> {
    let first_logon = [
        cfg.wants_carlui(),
        cfg.power_plan,
        cfg.islc,
        cfg.startup_cleanup,
        cfg.powershell7,
        cfg.runtimes,
        cfg.drivers,
    ];
    if first_logon.contains(&true) && !cfg.unattend.enabled {
        return Err(anyhow!(t(
            "carlui, power_plan, islc, startup_cleanup, powershell7, runtimes ve drivers icin unattend.enabled acik olmali.",
            "carlui, power_plan, islc, startup_cleanup, powershell7, runtimes and drivers need unattend.enabled to be on."
        )));
    }
    if let Some(setup) = cfg.carlui_setup.as_ref().filter(|p| !p.is_file()) {
        return Err(anyhow!(tr!(
            "CarlUI kurucusu bulunamadi: {}",
            "CarlUI installer not found: {}",
            setup.display()
        )));
    }
    Ok(())
}

/// ISLC kurulum dosyasini indirir ve dogrular. Saglam bir kopya varsa yeniden indirmez.
pub fn download_islc(dir: &Path) -> Result<()> {
    let path = dir.join(ISLC_SETUP);
    if path.exists() && sha256(&path)? == ISLC_SHA256 {
        return Ok(());
    }
    util::step(t(
        "ISLC indiriliyor (wagnardsoft.com)",
        "Downloading ISLC (wagnardsoft.com)",
    ));
    download(ISLC_URL, &path).context(t(
        "ISLC indirilemedi. Internet baglantisini kontrol edin ya da ISLC secenegini kapatin",
        "Could not download ISLC. Check the internet connection or turn off the ISLC option",
    ))?;
    if sha256(&path)? != ISLC_SHA256 {
        let _ = std::fs::remove_file(&path);
        return Err(anyhow!(t(
            "Inen ISLC dosyasi beklenen ozetle uyusmuyor, silindi. ISLC secenegini kapatip devam edebilirsiniz.",
            "The downloaded ISLC file does not match the expected hash and was deleted. You can continue with the ISLC option off."
        )));
    }
    Ok(())
}

/// Bir deponun GitHub'daki son surumu.
#[derive(Debug, PartialEq)]
struct Release {
    version: String,
    url: String,
    sha256: String,
}

/// GitHub'in `releases/latest` yanitini cozer. Yalnizca `files` altindaki ve ozeti
/// bilinen dosya kabul edilir. `{v}` yerine surum numarasi konur.
fn parse_release(json: &str, name: &str, files: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let version = v["tag_name"].as_str().unwrap_or_default();
    let name = name.replace("{v}", version.trim_start_matches('v'));
    let asset = v["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == name.as_str())?;
    let url = asset["browser_download_url"].as_str()?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    url.starts_with(files).then(|| Release {
        version: version.to_string(),
        url: url.to_string(),
        sha256: sha256.to_uppercase(),
    })
}

/// CarlUI'nin son surumunu indirir, dogrular ve yolunu dondurur. Ayni surumun saglam
/// bir kopyasi varsa yeniden indirmez.
pub fn download_carlui(dir: &Path) -> Result<PathBuf> {
    let help = t(
        "CarlUI indirilemedi. Internet baglantisini kontrol edin ya da CarlUI secenegini kapatin",
        "Could not download CarlUI. Check the internet connection or turn off the CarlUI option",
    );
    util::step(t(
        "CarlUI'nin son surumu araniyor (github.com)",
        "Looking for the latest CarlUI release (github.com)",
    ));
    let release = latest_release(CARLUI_LATEST, CARLUI_SETUP, CARLUI_FILES).context(help)?;

    let path = dir.join(CARLUI_SETUP);
    if !path.exists() || sha256(&path)? != release.sha256 {
        download(&release.url, &path).context(help)?;
        if sha256(&path)? != release.sha256 {
            let _ = std::fs::remove_file(&path);
            return Err(anyhow!(t(
                "Inen CarlUI dosyasi GitHub'daki ozetle uyusmuyor, silindi. Yeniden deneyin ya da CarlUI secenegini kapatin.",
                "The downloaded CarlUI file does not match the hash on GitHub and was deleted. Try again or turn off the CarlUI option."
            )));
        }
    }
    util::ok(&format!("CarlUI {}", release.version));
    Ok(path)
}

fn latest_release(api: &str, name: &str, files: &str) -> Result<Release> {
    let mut args = latest::CURL_ARGS.to_vec();
    args.extend(["--max-time", "60", "--retry", "3", api]);
    let json = util::run(&latest::curl_exe(), &args)?;
    parse_release(&json, name, files).ok_or_else(|| {
        anyhow!(t(
            "GitHub yanitinda kurulum dosyasi yok",
            "The GitHub reply has no installer"
        ))
    })
}

/// PowerShell 7'nin son surumunu indirir ve GitHub'daki ozetle dogrular.
pub fn download_powershell7(dir: &Path) -> Result<()> {
    let help = t(
        "PowerShell 7 indirilemedi. Internet baglantisini kontrol edin ya da PowerShell 7 secenegini kapatin",
        "Could not download PowerShell 7. Check the internet connection or turn off the PowerShell 7 option",
    );
    util::step(t(
        "PowerShell 7 indiriliyor (github.com)",
        "Downloading PowerShell 7 (github.com)",
    ));
    let release =
        latest_release(PWSH_LATEST, "PowerShell-{v}-win-x64.zip", PWSH_FILES).context(help)?;
    let path = dir.join(PWSH_ZIP);
    if !path.exists() || sha256(&path)? != release.sha256 {
        download(&release.url, &path).context(help)?;
        if sha256(&path)? != release.sha256 {
            let _ = std::fs::remove_file(&path);
            return Err(anyhow!(t(
                "Inen PowerShell 7 dosyasi GitHub'daki ozetle uyusmuyor, silindi. Yeniden deneyin ya da PowerShell 7 secenegini kapatin.",
                "The downloaded PowerShell 7 file does not match the hash on GitHub and was deleted. Try again or turn off the PowerShell 7 option."
            )));
        }
    }
    util::ok(&format!("PowerShell {}", release.version));
    Ok(())
}

/// Visual C++ ve DirectX kurulum dosyalarini indirir, Microsoft imzasini denetler.
/// Saglam kopyalar yeniden inmez.
pub fn download_runtimes(dir: &Path) -> Result<()> {
    let dir = dir.join(RUNTIMES_DIR);
    util::ensure_dir(&dir)?;
    util::step(t(
        "Visual C++ ve DirectX indiriliyor (microsoft.com)",
        "Downloading Visual C++ and DirectX (microsoft.com)",
    ));
    for (name, url) in RUNTIMES {
        let path = dir.join(name);
        if path.exists() && signed_by_microsoft(&path)? {
            continue;
        }
        download(url, &path).with_context(|| {
            tr!(
                "{name} indirilemedi. Internet baglantisini kontrol edin ya da Visual C++ ve DirectX secenegini kapatin",
                "Could not download {name}. Check the internet connection or turn off the Visual C++ and DirectX option"
            )
        })?;
        if !signed_by_microsoft(&path)? {
            let _ = std::fs::remove_file(&path);
            return Err(anyhow!(tr!(
                "{name} dosyasinda gecerli bir Microsoft imzasi yok, silindi. Visual C++ ve DirectX secenegini kapatip devam edebilirsiniz.",
                "{name} has no valid Microsoft signature and was deleted. You can continue with the Visual C++ and DirectX option off."
            )));
        }
    }
    Ok(())
}

fn signed_by_microsoft(path: &Path) -> Result<bool> {
    let out = util::powershell(&format!(
        "$s=Get-AuthenticodeSignature -LiteralPath '{}'; $s.Status -eq 'Valid' -and $s.SignerCertificate.Subject -match 'O=Microsoft Corporation'",
        util::ps_escape(path)
    ))?;
    Ok(out.trim() == "True")
}

pub fn download(url: &str, path: &Path) -> Result<()> {
    let file = path.display().to_string();
    let mut args = latest::CURL_ARGS.to_vec();
    args.extend(["--max-time", "300", "--retry", "3", "-o", &file, url]);
    util::run(&latest::curl_exe(), &args).map(drop)
}

/// Dosyanin buyuk harfli SHA-256 ozeti.
pub fn sha256(path: &Path) -> Result<String> {
    let hash = util::powershell(&format!(
        "$ErrorActionPreference='Stop'; $s=[IO.File]::OpenRead('{}'); try {{ [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($s)).Replace('-','') }} finally {{ $s.Dispose() }}",
        util::ps_escape(path)
    ))?;
    Ok(hash.trim().to_string())
}

/// Betikleri ve `download_*` ile inen kurulum dosyalarini mount edilmis imaja kopyalar.
pub fn stage(cfg: &BuildConfig, mnt: &Path) -> Result<()> {
    let files = mnt.join(FILES);
    util::ensure_dir(&files)?;
    std::fs::write(files.join("cwb-first-logon.ps1"), SCRIPT)?;
    if cfg.islc {
        std::fs::copy(cfg.work_dir.join(ISLC_SETUP), files.join(ISLC_SETUP))
            .context(t("ISLC kopyalanamadi", "Could not copy ISLC"))?;
    }
    if cfg.startup_cleanup {
        std::fs::write(files.join("cwb-cleanup.ps1"), CLEANUP_SCRIPT)?;
    }
    if cfg.powershell7 {
        std::fs::copy(cfg.work_dir.join(PWSH_ZIP), files.join(PWSH_ZIP)).context(t(
            "PowerShell 7 kopyalanamadi",
            "Could not copy PowerShell 7",
        ))?;
    }
    if cfg.runtimes {
        let to = files.join(RUNTIMES_DIR);
        util::ensure_dir(&to)?;
        for (name, _) in RUNTIMES {
            std::fs::copy(cfg.work_dir.join(RUNTIMES_DIR).join(name), to.join(name))
                .with_context(|| tr!("{name} kopyalanamadi", "Could not copy {name}"))?;
        }
    }
    if cfg.drivers {
        std::fs::write(files.join("cwb-drivers.ps1"), DRIVERS_SCRIPT)?;
        std::fs::write(files.join("cwb-refresh.ps1"), REFRESH_SCRIPT)?;
        std::fs::write(files.join("cwb-store-app.ps1"), tools::STORE_SCRIPT)?;
    }
    Ok(())
}

/// Yeni Windows'un masaustune konan dosya.
pub struct Shortcut {
    pub id: &'static str,
    /// Uzantisiz ad.
    name: &'static str,
    content: Content,
}

enum Content {
    /// Bir .bat ve calistirdigi betigin adi ile icerigi.
    Script {
        bat: String,
        script: (&'static str, &'static str),
    },
    /// Program Files'a kurulan CarlUI Tools'un kisayolu. Program, bu exe'nin
    /// kopyasidir; dosya adindan CarlUI Tools olarak acilir.
    Tools,
}

impl Shortcut {
    pub fn file_name(&self) -> String {
        let ext = match self.content {
            Content::Script { .. } => "bat",
            Content::Tools => "lnk",
        };
        format!("{}.{ext}", self.name)
    }
}

/// CarlUI Tools konacak mi? Store silinince uygulama kurmanin baska yolu kalmaz.
fn needs_tools(cfg: &BuildConfig, app_ids: &[String]) -> bool {
    cfg.tools || app_ids.iter().any(|i| i == STORE)
}

/// Secimlere gore masaustune konacak dosyalar. Edge silinince tarayici indirmenin,
/// Update ya da Defender kapatilinca geri acmanin bir yolu kalmali.
pub fn shortcuts(cfg: &BuildConfig, app_ids: &[String], tel_ids: &[String]) -> Vec<Shortcut> {
    let has = |ids: &[String], id: &str| ids.iter().any(|i| i == id);
    let off = |id: &str| has(tel_ids, id) && !has(&cfg.purge, id);
    let mut list = Vec::new();
    if needs_tools(cfg, app_ids) {
        list.push(Shortcut {
            id: "desktop.tools",
            name: tools::NAME,
            content: Content::Tools,
        });
    }
    if has(app_ids, "sys.edge") {
        let script = ("cwb-browser.ps1", BROWSER_SCRIPT);
        list.push(Shortcut {
            id: "desktop.browser",
            name: t("Tarayıcı indir", "Download a browser"),
            content: Content::Script {
                bat: format!(
                    "@echo off\r\npowershell.exe -NoProfile -ExecutionPolicy Bypass -File \"%SystemRoot%\\Setup\\Files\\{}\"\r\n",
                    script.0
                ),
                script,
            },
        });
    }
    if [
        "sys.windowsupdate",
        "sys.updatelock",
        "sys.defender",
        "sys.securitycenter",
        "sys.smartscreen",
    ]
    .into_iter()
    .any(off)
    {
        let script = ("cwb-turn-on.ps1", TURN_ON_SCRIPT);
        list.push(Shortcut {
            id: "desktop.turnon",
            name: t("Update ve Defender'ı aç", "Turn on Update and Defender"),
            content: Content::Script {
                bat: admin_bat(script.0),
                script,
            },
        });
    }
    if cfg.islc {
        list.push(Shortcut {
            id: "desktop.islc",
            name: t("ISLC ayarlarını yap", "Set up ISLC"),
            content: Content::Script {
                bat: admin_bat("cwb-first-logon.ps1 -Islc"),
                script: ("cwb-first-logon.ps1", SCRIPT),
            },
        });
    }
    list
}

/// Betigi yonetici izni isteyerek calistiran bat.
fn admin_bat(script: &str) -> String {
    format!(
        "@echo off\r\npowershell.exe -NoProfile -Command \"Start-Process powershell.exe -Verb RunAs -ArgumentList '-NoProfile -ExecutionPolicy Bypass -File %SystemRoot%\\Setup\\Files\\{script}'\"\r\n"
    )
}

pub fn stage_shortcut(s: &Shortcut, mnt: &Path) -> Result<()> {
    let desktop = mnt.join(r"Users\Public\Desktop");
    util::ensure_dir(&desktop)?;
    let file = desktop.join(s.file_name());
    match &s.content {
        Content::Script { bat, script } => {
            let files = mnt.join(FILES);
            util::ensure_dir(&files)?;
            std::fs::write(files.join(script.0), script.1)?;
            std::fs::write(file, bat)?;
        }
        Content::Tools => {
            let dir = mnt.join("Program Files").join(tools::NAME);
            let start = mnt.join(tools::START_MENU);
            util::ensure_dir(&dir)?;
            util::ensure_dir(&start)?;
            std::fs::copy(
                std::env::current_exe()?,
                dir.join(format!("{}.exe", tools::NAME)),
            )
            .context(t(
                "CarlUI Tools kopyalanamadi",
                "Could not copy CarlUI Tools",
            ))?;
            let link = start.join(s.file_name());
            util::powershell(&format!(
                "$ErrorActionPreference='Stop'; $l=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $l.TargetPath='{}'; $l.Save()",
                util::ps_escape(&link),
                tools::EXE
            ))?;
            std::fs::copy(&link, file)?;
        }
    }
    Ok(())
}

/// CarlUI Tools'u yeni Windows'un yuklu uygulamalar listesine yazar.
pub fn register_tools(hives: &mut OfflineHives) -> Result<()> {
    let key = tools::UNINSTALL_KEY;
    for (name, value) in [
        ("DisplayName", tools::NAME),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("DisplayIcon", tools::EXE),
        ("Publisher", "Carl Windows Builder"),
        (
            "UninstallString",
            &format!("\"{}\" tools --uninstall", tools::EXE),
        ),
    ] {
        hives.set_sz(Hive::Software, key, name, value)?;
    }
    let size = std::env::current_exe()?.metadata()?.len() / 1024;
    hives.set_dword(Hive::Software, key, "EstimatedSize", size as u32)?;
    hives.set_dword(Hive::Software, key, "NoModify", 1)?;
    hives.set_dword(Hive::Software, key, "NoRepair", 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_follows_choices() {
        let mut cfg = BuildConfig::sample();
        let update = ["sys.windowsupdate".to_string()];
        let cmd = |cfg: &BuildConfig, tel: &[String]| first_logon_command(cfg, tel);
        assert!(cmd(&cfg, &[]).is_none());
        assert!(cmd(&cfg, &update).unwrap().ends_with("ps1 -UpdateOff"));
        cfg.power_plan = true;
        assert!(cmd(&cfg, &[]).unwrap().ends_with("ps1 -PowerPlan"));
        assert!(check(&cfg).is_ok());
        cfg.islc = true;
        let all = cmd(&cfg, &update).unwrap();
        assert!(all.ends_with("ps1 -PowerPlan -Islc -UpdateOff"));
        (cfg.startup_cleanup, cfg.powershell7) = (true, true);
        (cfg.runtimes, cfg.drivers) = (true, true);
        let all = cmd(&cfg, &update).unwrap();
        assert!(
            all.ends_with("-Islc -Cleanup -PowerShell7 -Runtimes -Drivers -UpdateOff"),
            "{all}"
        );
        // Teslim servisini yalnizca kilit varken surucu betigi kapatir.
        let locked = ["sys.updatelock".to_string()];
        assert!(cmd(&cfg, &locked)
            .unwrap()
            .ends_with(" -Drivers -DeliveryOff"));
        (cfg.startup_cleanup, cfg.powershell7) = (false, false);
        (cfg.runtimes, cfg.drivers) = (false, false);
        assert!(!cmd(&cfg, &locked).unwrap().contains("-DeliveryOff"));
        cfg.unattend.enabled = false;
        assert!(check(&cfg).is_err());
        // Update'i kapatmak otomatik kurulumu zorunlu kilmaz.
        (cfg.power_plan, cfg.islc, cfg.carlui) = (false, false, false);
        assert!(check(&cfg).is_ok());
        assert!(cmd(&cfg, &update).is_none());
    }

    #[test]
    fn carlui_needs_automatic_setup() {
        let mut cfg = BuildConfig::sample();
        assert!(cfg.carlui && check(&cfg).is_ok());
        cfg.unattend.enabled = false;
        assert!(check(&cfg).is_err());
        cfg.carlui = false;
        assert!(check(&cfg).is_ok());
    }

    #[test]
    fn release_is_read_only_from_the_carlui_repository() {
        let json = |url: &str, digest: &str| {
            format!(
                r#"{{"tag_name":"v1.5.7","assets":[{{"name":"notes.txt"}},{{"name":"CarlUI-Setup.exe","browser_download_url":"{url}","digest":{digest}}}]}}"#
            )
        };
        let carlui = |json: &str| parse_release(json, CARLUI_SETUP, CARLUI_FILES);
        let url = format!("{CARLUI_FILES}v1.5.7/CarlUI-Setup.exe");
        assert_eq!(
            carlui(&json(&url, r#""sha256:ab12""#)),
            Some(Release {
                version: "v1.5.7".into(),
                url: url.clone(),
                sha256: "AB12".into(),
            })
        );
        assert!(carlui(&json(&url, "null")).is_none());
        let other = "https://example.com/CarlUI-Setup.exe";
        assert!(carlui(&json(other, r#""sha256:ab12""#)).is_none());
        assert!(carlui(r#"{"message":"rate limit"}"#).is_none());
        // Dosya adindaki surum etiketten gelir.
        let url = format!("{PWSH_FILES}v7.7.1/PowerShell-7.7.1-win-x64.zip");
        let reply = format!(
            r#"{{"tag_name":"v7.7.1","assets":[{{"name":"PowerShell-7.7.1-win-x64.zip","browser_download_url":"{url}","digest":"sha256:cd34"}}]}}"#
        );
        let pwsh = parse_release(&reply, "PowerShell-{v}-win-x64.zip", PWSH_FILES);
        assert_eq!(pwsh.unwrap().sha256, "CD34");
    }

    /// Gercek indirme, yaklasik 300 MB: `cargo test -- --ignored live_programs`.
    #[test]
    #[ignore]
    fn live_programs() {
        let dir = std::env::temp_dir().join(format!("cwb-programs-{}", std::process::id()));
        util::ensure_dir(&dir).unwrap();
        download_powershell7(&dir).unwrap();
        download_runtimes(&dir).unwrap();
        assert!(dir.join(PWSH_ZIP).metadata().unwrap().len() > 50_000_000);
        // Betik, listedeki her dosyayi adiyla bulabilmeli.
        for (name, _) in RUNTIMES {
            let found = name
                .strip_prefix("vc")
                .and_then(|n| n.split_once('_'))
                .map_or(*name == "directx.exe", |(year, _)| {
                    SCRIPT.contains(&format!("'{year}'"))
                });
            assert!(
                found && dir.join(RUNTIMES_DIR).join(name).is_file(),
                "{name}"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Gercek indirme: `cargo test -- --ignored live_carlui`.
    #[test]
    #[ignore]
    fn live_carlui() {
        let dir = std::env::temp_dir().join(format!("cwb-carlui-{}", std::process::id()));
        util::ensure_dir(&dir).unwrap();
        let path = download_carlui(&dir).unwrap();
        let time = || path.metadata().unwrap().modified().unwrap();
        let first = time();
        // Bozulan dosya yeniden iner, saglam olan inmez.
        assert_eq!(download_carlui(&dir).unwrap(), path);
        assert_eq!(time(), first);
        std::fs::write(&path, "bozuk").unwrap();
        download_carlui(&dir).unwrap();
        assert!(path.metadata().unwrap().len() > 1_000_000);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn scripts_are_ascii() {
        for s in [
            SCRIPT,
            BROWSER_SCRIPT,
            TURN_ON_SCRIPT,
            CLEANUP_SCRIPT,
            DRIVERS_SCRIPT,
            REFRESH_SCRIPT,
            tools::STORE_SCRIPT,
        ] {
            assert!(s.is_ascii());
        }
    }

    #[test]
    fn shortcuts_follow_choices() {
        let mut cfg = BuildConfig::sample();
        let ids = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let names = |cfg: &BuildConfig, apps: &[&str], tel: &[&str]| {
            let list = shortcuts(cfg, &ids(apps), &ids(tel));
            assert!(list.iter().all(|s| match &s.content {
                Content::Script { bat, .. } => bat.is_ascii(),
                Content::Tools => s.file_name() == "CarlUI Tools.lnk",
            }));
            list.iter().map(|s| s.id).collect::<Vec<_>>()
        };
        assert!(names(&cfg, &["appx.bingnews"], &["tel.ceip"]).is_empty());
        // Store silinince Tools zorunlu, yoksa istege bagli.
        assert_eq!(names(&cfg, &[STORE], &[]), ["desktop.tools"]);
        cfg.tools = true;
        assert_eq!(names(&cfg, &[], &[]), ["desktop.tools"]);
        cfg.tools = false;
        assert_eq!(names(&cfg, &["sys.edge"], &[]), ["desktop.browser"]);
        for id in ["sys.defender", "sys.updatelock", "sys.smartscreen"] {
            assert_eq!(names(&cfg, &[], &[id]), ["desktop.turnon"]);
        }
        // Silinen servis geri acilamaz.
        cfg.purge = ids(&["sys.defender"]);
        assert!(names(&cfg, &[], &["sys.defender"]).is_empty());
        cfg.islc = true;
        assert_eq!(names(&cfg, &[], &[]), ["desktop.islc"]);
    }

    /// Tools, Program Files'a kurulur; iki kisayol yeni Windows'taki yolu gosterir.
    #[test]
    fn tools_are_installed_with_shortcuts() {
        let mnt = std::env::temp_dir().join(format!("cwb-tools-{}", std::process::id()));
        let mut cfg = BuildConfig::sample();
        cfg.tools = true;
        stage_shortcut(&shortcuts(&cfg, &[], &[])[0], &mnt).unwrap();
        assert!(mnt.join(tools::EXE.trim_start_matches(r"C:\")).is_file());
        for dir in [r"Users\Public\Desktop", tools::START_MENU] {
            let link = mnt.join(dir).join("CarlUI Tools.lnk");
            let target = util::powershell(&format!(
                "(New-Object -ComObject WScript.Shell).CreateShortcut('{}').TargetPath",
                util::ps_escape(&link)
            ));
            assert_eq!(target.unwrap().trim(), tools::EXE);
        }
        std::fs::remove_dir_all(&mnt).unwrap();
    }
}
