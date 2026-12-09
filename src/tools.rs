//! CarlUI Tools: kurulu Windows'un ayarlari (HVCI, oyun, sistem, guc plani)
//! ve Store olmadan Store uygulamasi arayip kurma.
//!
//! Ayri bir program degildir: cwb.exe, adi "CarlUI Tools" ise ya da `tools`
//! komutuyla acilinca bu pencereyi gosterir.

use crate::extras;
use crate::gui;
use crate::lang::{self, t};
use crate::look::{self, icon};
use crate::tr;
use crate::util;
use anyhow::{anyhow, bail, Context as _, Result};
use eframe::egui::{self, RichText};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};

/// Pencerenin ve masaustundeki dosyanin adi.
pub const NAME: &str = "CarlUI Tools";
pub const STORE_SCRIPT: &str = include_str!("store-app.ps1");

/// first-logon.ps1'deki plan.
const PLAN: &str = "c4a71f3e-5b0d-4e86-9a52-7d1e6f08b3c9";
const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";

/// Exe'nin adi masaustune konan kopyanin adi mi? Kopyalama sonuna " (1)" gibi
/// bir ek koymus olabilir.
pub fn is_tools_exe() -> bool {
    std::env::current_exe().is_ok_and(|p| {
        p.file_stem().is_some_and(|s| {
            s.to_string_lossy()
                .to_lowercase()
                .starts_with(&NAME.to_lowercase())
        })
    })
}

/// `user`: yonetici olarak yeniden acilirken ilk acan kullanicinin SID'i.
/// Baska bir yoneticinin parolasi girilse de ayarlar o kullaniciya yazilir.
pub fn run(user: Option<String>) -> Result<()> {
    util::detach_own_console();
    let ready = match &user {
        Some(sid) if !is_sid(sid) => Err(anyhow!("SID: {sid}")),
        _ if util::is_elevated() => Ok(true),
        // Yeniden acilista da izin yoksa donguye girme.
        Some(_) => Err(anyhow!(t(
            "Yönetici izni alınamadı.",
            "Administrator rights are missing."
        ))),
        None => util::relaunch_elevated(&format!(
            "'tools --lang {} --user ' + [Security.Principal.WindowsIdentity]::GetCurrent().User.Value",
            lang::current().code()
        ))
        .map(|()| false),
    };
    match ready {
        Ok(true) => gui::open_window(NAME, [980.0, 700.0], move |ctx| Tools::new(user, ctx)),
        Ok(false) => Ok(()),
        Err(e) => {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title(NAME)
                .set_description(format!("{e:#}"))
                .show();
            Err(e)
        }
    }
}

fn is_sid(s: &str) -> bool {
    s.strip_prefix("S-1-")
        .is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit() || c == '-'))
}

// ---- Kayit defteri ----

#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(
        root: isize,
        key: *const u16,
        name: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> u32;
    fn RegSetKeyValueW(
        root: isize,
        key: *const u16,
        name: *const u16,
        kind: u32,
        data: *const c_void,
        size: u32,
    ) -> u32;
    fn RegDeleteKeyValueW(root: isize, key: *const u16, name: *const u16) -> u32;
}

#[link(name = "user32")]
extern "system" {
    fn SystemParametersInfoW(action: u32, number: u32, data: *mut c_void, flags: u32) -> i32;
}

// Windows bu sabitleri 32 bitten isaretli genisletir.
const HKCU: isize = 0x8000_0001_u32 as i32 as isize;
const HKLM: isize = 0x8000_0002_u32 as i32 as isize;
const HKU: isize = 0x8000_0003_u32 as i32 as isize;
const REG_SZ: u32 = 1;
const REG_DWORD: u32 = 4;
/// Dosya (deger) ve yol (anahtar) bulunamadi.
const NOT_FOUND: [u32; 2] = [2, 3];

#[derive(Clone, Copy)]
enum Root {
    Machine,
    User,
}

#[derive(Clone, Copy)]
enum Data {
    Number(u32),
    Text(&'static str),
    /// Deger yok.
    Absent,
}

struct Value {
    root: Root,
    key: &'static str,
    name: &'static str,
    on: Data,
    off: Data,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Ayarlari degisecek kullanici; `None` ise programi acan.
struct Registry {
    user: Option<String>,
}

impl Registry {
    fn place(&self, root: Root, key: &str) -> (isize, Vec<u16>) {
        match (root, &self.user) {
            (Root::Machine, _) => (HKLM, wide(key)),
            (Root::User, None) => (HKCU, wide(key)),
            (Root::User, Some(sid)) => (HKU, wide(&format!("{sid}\\{key}"))),
        }
    }

    fn number(&self, root: Root, key: &str, name: &str) -> Option<u32> {
        const ONLY_DWORD: u32 = 0x10;
        let (root, key) = self.place(root, key);
        let name = wide(name);
        let (mut data, mut size) = (0u32, 4u32);
        // SAFETY: metinler sifirla biter, tampon `size` bayttir.
        let code = unsafe {
            RegGetValueW(
                root,
                key.as_ptr(),
                name.as_ptr(),
                ONLY_DWORD,
                std::ptr::null_mut(),
                (&raw mut data).cast(),
                &mut size,
            )
        };
        (code == 0).then_some(data)
    }

    fn text(&self, root: Root, key: &str, name: &str) -> Option<String> {
        const ONLY_SZ: u32 = 0x2;
        let (root, key) = self.place(root, key);
        let name = wide(name);
        let mut data = [0u16; 64];
        let mut size = std::mem::size_of_val(&data) as u32;
        // SAFETY: metinler sifirla biter, tampon `size` bayttir.
        let code = unsafe {
            RegGetValueW(
                root,
                key.as_ptr(),
                name.as_ptr(),
                ONLY_SZ,
                std::ptr::null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            )
        };
        let end = data.iter().position(|c| *c == 0)?;
        (code == 0).then(|| String::from_utf16_lossy(&data[..end]))
    }

    fn write(&self, root: Root, key: &str, name: &str, data: Data) -> Result<()> {
        let (place, path) = self.place(root, key);
        let wide_name = wide(name);
        let set = |kind, data: *const c_void, size: usize| {
            // SAFETY: metinler sifirla biter, `data` en az `size` bayttir.
            unsafe {
                RegSetKeyValueW(
                    place,
                    path.as_ptr(),
                    wide_name.as_ptr(),
                    kind,
                    data,
                    size as u32,
                )
            }
        };
        let code = match data {
            Data::Number(n) => set(REG_DWORD, (&raw const n).cast(), 4),
            Data::Text(s) => {
                let s = wide(s);
                set(REG_SZ, s.as_ptr().cast(), s.len() * 2)
            }
            Data::Absent => {
                // SAFETY: metinler sifirla biter.
                let code = unsafe { RegDeleteKeyValueW(place, path.as_ptr(), wide_name.as_ptr()) };
                if NOT_FOUND.contains(&code) {
                    0
                } else {
                    code
                }
            }
        };
        if code != 0 {
            let e = std::io::Error::from_raw_os_error(code as i32);
            bail!(tr!("{name} yazılamadı: {e}", "Could not write {name}: {e}"));
        }
        Ok(())
    }

    fn matches(&self, v: &Value, data: Data) -> bool {
        match data {
            Data::Number(n) => self.number(v.root, v.key, v.name) == Some(n),
            Data::Text(s) => self.text(v.root, v.key, v.name).as_deref() == Some(s),
            Data::Absent => false,
        }
    }

    /// Ilk deger belirler; Windows'un bilmedigimiz bir degeri varsayilan sayilir.
    fn is_on(&self, s: &Setting) -> bool {
        let v = &s.values[0];
        if self.matches(v, v.off) {
            return false;
        }
        self.matches(v, v.on) || s.default.unwrap_or(false)
    }

    fn apply(&self, s: &Setting, on: bool) -> Result<()> {
        for v in s.values {
            self.write(v.root, v.key, v.name, if on { v.on } else { v.off })?;
        }
        if s.id == MOUSE {
            set_mouse_now(on);
        }
        Ok(())
    }
}

/// Fare ayarini oturumu kapatmadan uygular. Olmazsa sonraki oturumda gecerli olur.
fn set_mouse_now(on: bool) {
    const SPI_SETMOUSE: u32 = 4;
    let mut v: [i32; 3] = if on { [6, 10, 1] } else { [0, 0, 0] };
    // SAFETY: SPI_SETMOUSE uc tam sayi okur.
    unsafe { SystemParametersInfoW(SPI_SETMOUSE, 0, v.as_mut_ptr().cast(), 0) };
}

// ---- Performans ayarlari ----

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum When {
    Now,
    SignIn,
    Restart,
}

/// Ayarlar sayfasinda hangi bolumde durdugu.
#[derive(Clone, Copy, PartialEq)]
enum Group {
    Game,
    System,
}

struct Setting {
    id: &'static str,
    name: (&'static str, &'static str),
    info: (&'static str, &'static str),
    /// Windows'un varsayilani; `None` ise bilgisayara gore degisir.
    default: Option<bool>,
    /// Oyun icin onerilen; `None` ise oneri yok.
    game: Option<bool>,
    when: When,
    group: Group,
    values: &'static [Value],
}

const MOUSE: &str = "mouse";
const MOUSE_KEY: &str = r"Control Panel\Mouse";

const SETTINGS: &[Setting] = &[
    Setting {
        id: "game-mode",
        name: ("Oyun Modu", "Game Mode"),
        info: (
            "Oyun açıkken Windows oyuna öncelik verir ve arka plan işlerini azaltır.",
            "While a game is running, Windows gives it priority and does less in the background.",
        ),
        default: Some(true),
        game: Some(true),
        when: When::Now,
        group: Group::Game,
        values: &[Value {
            root: Root::User,
            key: r"Software\Microsoft\GameBar",
            name: "AutoGameModeEnabled",
            on: Data::Number(1),
            off: Data::Number(0),
        }],
    },
    Setting {
        id: "game-dvr",
        name: ("Oyun kaydı (Game DVR)", "Game recording (Game DVR)"),
        info: (
            "Xbox Game Bar'ın oyun kaydı. Kapatınca arka planda kayıt yapılmaz; Game Bar ile ekran kaydı da alınamaz.",
            "Game recording by the Xbox Game Bar. When it is off, nothing is recorded in the background and the Game Bar cannot record the screen.",
        ),
        default: Some(true),
        game: Some(false),
        when: When::SignIn,
        group: Group::Game,
        values: &[
            Value {
                root: Root::User,
                key: r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
                name: "AppCaptureEnabled",
                on: Data::Number(1),
                off: Data::Number(0),
            },
            Value {
                root: Root::User,
                key: r"System\GameConfigStore",
                name: "GameDVR_Enabled",
                on: Data::Number(1),
                off: Data::Number(0),
            },
        ],
    },
    Setting {
        id: "gpu-scheduling",
        name: (
            "Donanım hızlandırmalı GPU zamanlaması",
            "Hardware-accelerated GPU scheduling",
        ),
        info: (
            "Ekran kartı kendi iş sırasını yönetir. Gecikmeyi azaltabilir, DLSS kare üretimi için gereklidir. Ekran kartı ve sürücüsü desteklemiyorsa etkisi olmaz. Takılma görürseniz kapatın. Varsayılanı bilgisayara göre değiştiği için \"Windows varsayılanı\" düğmesi buna dokunmaz.",
            "The graphics card manages its own work queue. It can lower latency and is needed for DLSS frame generation. It has no effect if the card and its driver do not support it. Turn it off if you see stutter. Its default depends on the PC, so the \"Windows defaults\" button leaves it alone.",
        ),
        default: None,
        game: Some(true),
        when: When::Restart,
        group: Group::Game,
        values: &[Value {
            root: Root::Machine,
            key: r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers",
            name: "HwSchMode",
            on: Data::Number(2),
            off: Data::Number(1),
        }],
    },
    Setting {
        id: MOUSE,
        name: ("Fare ivmesi", "Mouse acceleration"),
        info: (
            "Windows'taki adı \"İşaretçi hassasiyetini artır\". Kapatınca imleç, fareyi ne kadar hızlı oynattığınıza bakmadan aynı mesafeyi gider.",
            "Windows calls it \"Enhance pointer precision\". When it is off, the pointer moves the same distance no matter how fast you move the mouse.",
        ),
        default: Some(true),
        game: Some(false),
        when: When::Now,
        group: Group::Game,
        values: &[
            Value {
                root: Root::User,
                key: MOUSE_KEY,
                name: "MouseSpeed",
                on: Data::Text("1"),
                off: Data::Text("0"),
            },
            Value {
                root: Root::User,
                key: MOUSE_KEY,
                name: "MouseThreshold1",
                on: Data::Text("6"),
                off: Data::Text("0"),
            },
            Value {
                root: Root::User,
                key: MOUSE_KEY,
                name: "MouseThreshold2",
                on: Data::Text("10"),
                off: Data::Text("0"),
            },
        ],
    },
    Setting {
        id: "transparency",
        name: ("Saydamlık efektleri", "Transparency effects"),
        info: (
            "Görev çubuğu ve pencerelerdeki saydamlık. Kapatmak zayıf ekran kartlarında biraz yük azaltır.",
            "Transparency of the taskbar and windows. Turning it off takes a little load off weak graphics cards.",
        ),
        default: Some(true),
        game: Some(false),
        when: When::SignIn,
        group: Group::System,
        values: &[Value {
            root: Root::User,
            key: r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            name: "EnableTransparency",
            on: Data::Number(1),
            off: Data::Number(0),
        }],
    },
    Setting {
        id: "background-apps",
        name: (
            "Store uygulamaları arka planda çalışsın",
            "Let Store apps run in the background",
        ),
        info: (
            "Kapatınca Store uygulamaları yalnızca açıkken çalışır; bildirimleri gelmeyebilir. Masaüstü programlarını etkilemez.",
            "When it is off, Store apps run only while they are open, and their notifications may not arrive. It does not affect desktop programs.",
        ),
        default: Some(true),
        game: None,
        when: When::Restart,
        group: Group::System,
        values: &[
            Value {
                root: Root::Machine,
                key: r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy",
                name: "LetAppsRunInBackground",
                on: Data::Absent,
                off: Data::Number(2),
            },
            Value {
                root: Root::User,
                key: r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications",
                name: "GlobalUserDisabled",
                on: Data::Absent,
                off: Data::Number(1),
            },
        ],
    },
    Setting {
        id: "fast-startup",
        name: ("Hızlı başlatma", "Fast startup"),
        info: (
            "Bilgisayar kapanırken Windows'un bir kısmı diske kaydedilir ve açılış hızlanır. Kapatınca her açılış temiz olur ama daha uzun sürer.",
            "Part of Windows is saved to disk at shutdown, so the PC starts faster. When it is off, every start is clean but takes longer.",
        ),
        default: Some(true),
        game: None,
        when: When::Now,
        group: Group::System,
        values: &[Value {
            root: Root::Machine,
            key: r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
            name: "HiberbootEnabled",
            on: Data::Number(1),
            off: Data::Number(0),
        }],
    },
    Setting {
        id: "fullscreen-optimizations",
        name: ("Tam ekran iyileştirmeleri", "Fullscreen optimizations"),
        info: (
            "Tam ekran oyunlar pencereli gibi çalışır; Alt+Tab hızlı olur ve bildirimler üstte görünür. Kapatınca oyunlar gerçek tam ekrana geçer; bazı eski oyunlarda gecikme azalabilir.",
            "Fullscreen games run much like windowed ones, so Alt+Tab is fast and notifications show on top. When it is off, games use real exclusive fullscreen, which can lower latency in some older games.",
        ),
        default: Some(true),
        game: None,
        when: When::SignIn,
        group: Group::Game,
        values: &[
            Value {
                root: Root::User,
                key: r"System\GameConfigStore",
                name: "GameDVR_HonorUserFSEBehaviorMode",
                on: Data::Number(0),
                off: Data::Number(1),
            },
            Value {
                root: Root::User,
                key: r"System\GameConfigStore",
                name: "GameDVR_DXGIHonorFSEWindowsCompatible",
                on: Data::Number(0),
                off: Data::Number(1),
            },
            Value {
                root: Root::User,
                key: r"System\GameConfigStore",
                name: "GameDVR_FSEBehaviorMode",
                on: Data::Number(2),
                off: Data::Number(2),
            },
            Value {
                root: Root::User,
                key: r"System\GameConfigStore",
                name: "GameDVR_FSEBehavior",
                on: Data::Absent,
                off: Data::Number(2),
            },
        ],
    },
    Setting {
        id: "mpo",
        name: ("Çok düzlemli kaplama (MPO)", "Multiplane overlay (MPO)"),
        info: (
            "Ekran kartının pencereleri ayrı katmanlarda göstermesi. Bazı sürücülerde ekranda titreme ya da takılmaya yol açar; böyle bir sorun görürseniz kapatın.",
            "Lets the graphics card show windows on separate layers. With some drivers it causes flicker or stutter; turn it off if you see that.",
        ),
        default: Some(true),
        game: None,
        when: When::Restart,
        group: Group::Game,
        values: &[Value {
            root: Root::Machine,
            key: r"SOFTWARE\Microsoft\Windows\Dwm",
            name: "OverlayTestMode",
            on: Data::Absent,
            off: Data::Number(5),
        }],
    },
    Setting {
        id: "sysmain",
        name: ("SysMain (Superfetch)", "SysMain (Superfetch)"),
        info: (
            "Sık açtığınız programları önceden belleğe yükler. SSD'de faydası azdır; kapatınca boştaki bellek kullanımı ve disk etkinliği azalır.",
            "Loads programs you open often into memory in advance. It helps little on an SSD; turning it off lowers idle memory use and disk activity.",
        ),
        default: Some(true),
        game: None,
        when: When::Restart,
        group: Group::System,
        values: &[Value {
            root: Root::Machine,
            key: r"SYSTEM\CurrentControlSet\Services\SysMain",
            name: "Start",
            on: Data::Number(2),
            off: Data::Number(4),
        }],
    },
    Setting {
        id: "svchost-group",
        name: (
            "Hizmetleri grupla (daha az bellek)",
            "Group services (less memory)",
        ),
        info: (
            "Windows hizmetleri ayrı ayrı yerine birkaç ortak süreçte çalışır; boştaki bellek kullanımı azalır. Bir hizmet çökerse aynı süreçteki diğerleri de durur.",
            "Windows services run together in a few shared processes instead of one each, so idle memory use goes down. If one service crashes, the others in its process stop too.",
        ),
        default: Some(false),
        game: None,
        when: When::Restart,
        group: Group::System,
        values: &[Value {
            root: Root::Machine,
            key: r"SYSTEM\CurrentControlSet\Control",
            name: "SvcHostSplitThresholdInKB",
            on: Data::Number(0xFFFF_FFFF),
            off: Data::Number(0x0038_0000),
        }],
    },
    Setting {
        id: "short-names",
        name: ("8.3 kısa dosya adları", "8.3 short file names"),
        info: (
            "Her dosyaya eski DOS programları için PROGRA~1 gibi ikinci bir ad verilir. Kapatınca dosya oluşturmak biraz hızlanır; çok eski programlar etkilenebilir. Var olan adlar silinmez.",
            "Every file gets a second name such as PROGRA~1 for old DOS programs. Turning it off makes creating files a little faster; very old programs may be affected. Existing names are kept.",
        ),
        default: Some(true),
        game: None,
        when: When::Now,
        group: Group::System,
        values: &[Value {
            root: Root::Machine,
            key: r"SYSTEM\CurrentControlSet\Control\FileSystem",
            name: "NtfsDisable8dot3NameCreation",
            on: Data::Number(2),
            off: Data::Number(1),
        }],
    },
    Setting {
        id: "ntfs-memory",
        name: ("NTFS'e daha çok bellek", "More memory for NTFS"),
        info: (
            "Dosya sistemi önbelleği için daha çok bellek ayrılır. Çok dosyayla çalışırken hızlanabilir; 8 GB'den az bellekte açmayın.",
            "More memory is set aside for the file system cache. It can be faster when working with many files; do not turn it on with less than 8 GB of memory.",
        ),
        default: Some(false),
        game: None,
        when: When::Restart,
        group: Group::System,
        values: &[Value {
            root: Root::Machine,
            key: r"SYSTEM\CurrentControlSet\Control\FileSystem",
            name: "NtfsMemoryUsage",
            on: Data::Number(2),
            off: Data::Absent,
        }],
    },
];

fn plan_active() -> Result<bool> {
    Ok(util::run("powercfg.exe", &["/getactivescheme"])?
        .to_lowercase()
        .contains(PLAN))
}

fn set_plan(on: bool) -> Result<bool> {
    if on {
        start_script(extras::SCRIPT, "-PowerPlan", Stdio::null())?.wait()?;
    } else {
        util::run("powercfg.exe", &["/setactive", BALANCED])?;
    }
    if plan_active()? != on {
        bail!(t(
            "Güç planı değiştirilemedi.",
            "Could not change the power plan."
        ));
    }
    Ok(on)
}

/// Gomulu bir betigi dosyaya yazmadan calistirir.
fn start_script(script: &str, args: &str, stdout: Stdio) -> Result<Child> {
    let command = format!("& ([scriptblock]::Create([Console]::In.ReadToEnd())) {args}");
    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"])
        .arg(command)
        .stdin(Stdio::piped())
        .stdout(stdout)
        .stderr(Stdio::null())
        .creation_flags(util::CREATE_NO_WINDOW)
        .spawn()
        .context("powershell.exe")?;
    // `take`: boru kapansin ki betik sonunu gorsun.
    let mut stdin = child.stdin.take().context("stdin")?;
    stdin.write_all(script.as_bytes())?;
    Ok(child)
}

// ---- Bellek butunlugu ----

const GUARD: &str = r"SYSTEM\CurrentControlSet\Control\DeviceGuard";
const HVCI: &str =
    r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity";

/// Windows'un bildirdigi durum; kayit defterindeki ayardan farkli olabilir.
#[derive(serde::Deserialize)]
struct Security {
    running: bool,
    tpm: String,
    virtualization: bool,
}

fn read_security() -> Result<Security> {
    let json = util::powershell(
        r"$ErrorActionPreference = 'SilentlyContinue'
$guard = Get-CimInstance -Namespace root\Microsoft\Windows\DeviceGuard -ClassName Win32_DeviceGuard
$tpm = Get-CimInstance -Namespace root\cimv2\Security\MicrosoftTpm -ClassName Win32_Tpm
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$pc = Get-CimInstance Win32_ComputerSystem
@{
    running = [bool]($guard.SecurityServicesRunning -contains 2)
    tpm = ([string]$tpm.SpecVersion -split ',')[0]
    virtualization = [bool]($cpu.VirtualizationFirmwareEnabled -or $pc.HypervisorPresent)
} | ConvertTo-Json",
    )?;
    Ok(serde_json::from_str(&json)?)
}

/// Microsoft'un belgeledigi degerler. UEFI kilidi konmaz, hep geri alinabilir.
fn set_hvci(reg: &Registry, on: bool) -> Result<()> {
    let values: &[(&str, &str, u32)] = if on {
        &[
            (GUARD, "EnableVirtualizationBasedSecurity", 1),
            (GUARD, "RequirePlatformSecurityFeatures", 1),
            (GUARD, "Locked", 0),
            (HVCI, "Enabled", 1),
            (HVCI, "Locked", 0),
            (HVCI, "WasEnabledBy", 2),
        ]
    } else {
        &[(HVCI, "Enabled", 0)]
    };
    for (key, name, n) in values {
        reg.write(Root::Machine, key, name, Data::Number(*n))?;
    }
    Ok(())
}

// ---- Store uygulamalari ----

/// Store kimligi, Turkce ve Ingilizce ad.
type StoreApp = (&'static str, &'static str, &'static str);

const STORE_APPS: &[(&str, &str, &[StoreApp])] = &[
    (
        "Store ve Xbox",
        "Store and Xbox",
        &[
            ("9WZDNCRFJBMP", "Microsoft Store", "Microsoft Store"),
            (
                "9NBLGGH4NNS1",
                "Uygulama Yükleyicisi (winget)",
                "App Installer (winget)",
            ),
            ("9MV0B5HZVK9Z", "Xbox", "Xbox"),
            ("9MWPM2CQNLHN", "Oyun Hizmetleri", "Gaming Services"),
            ("9NZKPSTSNW4P", "Xbox Game Bar", "Xbox Game Bar"),
            ("9WZDNCRD1HKW", "Xbox oturum açma", "Xbox Identity Provider"),
        ],
    ),
    (
        "Windows uygulamaları",
        "Windows apps",
        &[
            ("9WZDNCRFHVN5", "Hesap Makinesi", "Calculator"),
            ("9WZDNCRFJBH4", "Fotoğraflar", "Photos"),
            ("9PCFS5B6T72H", "Paint", "Paint"),
            ("9MSMLRH6LZF3", "Not Defteri", "Notepad"),
            ("9MZ95KL8MR0L", "Ekran Alıntısı Aracı", "Snipping Tool"),
            ("9N0DX20HK701", "Windows Terminal", "Windows Terminal"),
            ("9WZDNCRFJ3PT", "Medya Oynatıcı", "Media Player"),
            ("9WZDNCRFJBBG", "Kamera", "Camera"),
            ("9WZDNCRFJ3PR", "Saat", "Clock"),
            ("9NBLGGH4QGHW", "Yapışkan Notlar", "Sticky Notes"),
            ("9NMPJ99VJBWV", "Telefon Bağlantısı", "Phone Link"),
        ],
    ),
    (
        "Diğer uygulamalar",
        "Other apps",
        &[
            ("9NKSQGP7F2NH", "WhatsApp", "WhatsApp"),
            ("9NCBCSZSJRSB", "Spotify", "Spotify"),
            ("9PGW18NPBZV5", "Minecraft Launcher", "Minecraft Launcher"),
            ("9WZDNCRFJ3TJ", "Netflix", "Netflix"),
            ("9PKTQ5699M62", "iCloud", "iCloud"),
        ],
    ),
    (
        "Video ve resim biçimleri",
        "Video and image formats",
        &[
            ("9PMMSR1CGPWG", "HEIF resimleri", "HEIF images"),
            ("9N4D0MSMP0PT", "VP9 videoları", "VP9 videos"),
            ("9MVZQVXJBQ9V", "AV1 videoları", "AV1 videos"),
            ("9N95Q1ZZPMH4", "MPEG-2 videoları", "MPEG-2 videos"),
        ],
    ),
];

fn listed_name(id: &str) -> Option<&'static str> {
    let app = STORE_APPS.iter().flat_map(|g| g.2).find(|a| a.0 == id)?;
    Some(t(app.1, app.2))
}

/// Store aramasinda bulunan uygulama.
#[derive(serde::Deserialize, Clone)]
struct Found {
    id: String,
    name: String,
    #[serde(default)]
    publisher: String,
}

/// Microsoft Store uygulamasinin kendi kullandigi arama. Winget'in arama
/// hizmeti Spotify, Discord gibi bircok uygulamayi bulmuyor.
/// Yalnizca ucretsiz Store paketleri dondurulur; XP ile baslayan masaustu
/// programlari AppInstallManager ile kurulamaz.
fn search_store(query: &str) -> Result<Vec<Found>> {
    // Aranan metin kacis gerektirmesin diye ortam degiskeniyle verilir.
    const SCRIPT: &str = r"$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$market = [Globalization.RegionInfo]::CurrentRegion.TwoLetterISORegionName
$q = [uri]::EscapeDataString($env:CWB_QUERY)
$r = Invoke-RestMethod -UseBasicParsing -Uri ('https://storeedgefd.dsx.mp.microsoft.com/v9.0/search?market={0}&locale={1}&deviceFamily=Windows.Desktop&query={2}' -f $market, $env:CWB_LOCALE, $q)
ConvertTo-Json -Compress -InputObject @($r.Payload.SearchResults | Where-Object { $_.Price -eq 0 } | ForEach-Object { @{ id = [string]$_.ProductId; name = [string]$_.Title; publisher = [string]$_.PublisherName } })";
    let locale = match lang::current().code() {
        "tr" => "tr-TR",
        _ => "en-US",
    };
    let out = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            SCRIPT,
        ])
        .env("CWB_QUERY", query)
        .env("CWB_LOCALE", locale)
        .stdin(Stdio::null())
        .creation_flags(util::CREATE_NO_WINDOW)
        .output()
        .context("powershell.exe")?;
    if !out.status.success() {
        let e = String::from_utf8_lossy(&out.stderr);
        let first = e
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim();
        bail!(tr!(
            "Store'da aranamadı. İnternet bağlantısını denetleyin. {first}",
            "Could not search the Store. Check the internet connection. {first}"
        ));
    }
    let found: Vec<Found> = serde_json::from_slice(&out.stdout).context("Store")?;
    Ok(tidy_found(found))
}

/// Store paketi mi? Degilse (XP...) masaustu programidir, gosterilir ama kurulamaz.
fn is_package(id: &str) -> bool {
    id.len() == 12 && id.starts_with('9')
}

/// Store paketleri once, masaustu programlari sonra; tekrarlar atilir.
fn tidy_found(found: Vec<Found>) -> Vec<Found> {
    let mut seen = BTreeSet::new();
    let (mut packages, programs): (Vec<Found>, Vec<Found>) = found
        .into_iter()
        .filter(|f| (is_package(&f.id) || f.id.starts_with("XP")) && seen.insert(f.id.clone()))
        .partition(|f| is_package(&f.id));
    packages.extend(programs);
    packages
}

/// Aranan metin bir Store baglantisi ya da kimligi mi?
fn is_link(text: &str) -> bool {
    let text = text.trim().to_ascii_lowercase();
    text.contains("microsoft.com")
        || text.starts_with("ms-windows-store:")
        || (!text.contains(' ') && text.len() == 12 && text.starts_with('9'))
        || (!text.contains(' ') && text.len() == 14 && text.starts_with("xp"))
}

/// Store baglantisindan ya da dogrudan yazilan metinden uygulama kimligi.
fn store_id(text: &str) -> Result<String> {
    let text = text.to_ascii_uppercase();
    let words: Vec<&str> = text.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    if let Some(id) = words.iter().find(|w| w.len() == 12 && w.starts_with('9')) {
        return Ok(id.to_string());
    }
    if words.iter().any(|w| w.len() == 14 && w.starts_with("XP")) {
        bail!(t(
            "Bu bir Store paketi değil, normal bir masaüstü programı. Yapımcısının sitesinden indirin.",
            "This is not a Store package but a regular desktop program. Download it from its maker's site.",
        ));
    }
    bail!(t(
        "Bağlantıda uygulama kimliği bulunamadı. Örnek: https://apps.microsoft.com/detail/9NKSQGP7F2NH",
        "No app ID found in the link. Example: https://apps.microsoft.com/detail/9NKSQGP7F2NH",
    ))
}

#[derive(Debug, PartialEq)]
enum Progress {
    Waiting,
    Percent(u32),
    Done,
    /// Windows kuracak bir sey bulmadi.
    Nothing,
    Failed {
        code: String,
        message: String,
    },
}

impl Progress {
    fn failed(message: &str) -> Self {
        Progress::Failed {
            code: String::new(),
            message: message.into(),
        }
    }

    fn show(&self) -> (char, egui::Color32, String) {
        match self {
            Progress::Waiting => (
                icon::DOWNLOAD,
                look::white(0.4),
                t("Sırada", "Waiting").into(),
            ),
            Progress::Percent(n) => (icon::DOWNLOAD, look::ACCENT, tr!("%{n}", "{n}%")),
            Progress::Done => (icon::CHECK, look::GREEN, t("Kuruldu", "Installed").into()),
            Progress::Nothing => (
                icon::INFO,
                look::ORANGE,
                t(
                    "Kurulacak bir şey bulunmadı. Zaten kurulu olabilir ya da bu Windows için yoktur.",
                    "There was nothing to install. It may already be installed or not be available for this Windows.",
                )
                .into(),
            ),
            Progress::Failed { code, message } => {
                let text = match code.as_str() {
                    "0x803F8001" => t(
                        "Lisans alınamadı. Uygulama ücretli olabilir.",
                        "Could not get a license. The app may not be free.",
                    ),
                    "0x80073D02" => t(
                        "Uygulama açık. Kapatıp yeniden deneyin.",
                        "The app is open. Close it and try again.",
                    ),
                    "0x80070422" => t(
                        "Gereken bir Windows hizmeti kapalı. Windows Update'i açıp yeniden deneyin.",
                        "A Windows service it needs is turned off. Turn on Windows Update and try again.",
                    ),
                    _ => message,
                };
                (icon::WARNING, look::RED, format!("{text} {code}"))
            }
        }
    }
}

/// store-app.ps1'in bir satiri: uygulama (`None`: hepsi) ve yeni durumu.
fn parse_progress(line: &str) -> Option<(Option<String>, Progress)> {
    let (word, rest) = line.trim().split_once(' ')?;
    if word == "fail" {
        return Some((None, Progress::failed(rest)));
    }
    let (id, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    let progress = match word {
        "start" => Progress::Percent(0),
        "percent" => Progress::Percent(rest.parse().ok()?),
        "done" => Progress::Done,
        "none" => Progress::Nothing,
        "error" => {
            let (code, message) = rest.split_once(' ').unwrap_or((rest, ""));
            Progress::Failed {
                code: code.into(),
                message: message.into(),
            }
        }
        _ => return None,
    };
    Some((Some(id.into()), progress))
}

fn install_apps(ids: &[String], send: &dyn Fn(Msg)) -> Result<()> {
    // Kimlikler yalnizca harf ve rakamdir; kacis gerekmez.
    let args = format!("-Ids '{}'", ids.join("','"));
    let mut child = start_script(STORE_SCRIPT, &args, Stdio::piped())?;
    let out = child.stdout.take().context("stdout")?;
    for line in BufReader::new(out).lines() {
        if let Some((id, progress)) = parse_progress(&line?) {
            send(Msg::App(id, progress));
        }
    }
    child.wait()?;
    Ok(())
}

// ---- Pencere ----

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Settings,
    Store,
}

enum Msg {
    Security(Result<Security>),
    Plan(Result<bool>),
    Found(Result<Vec<Found>>),
    App(Option<String>, Progress),
    InstallEnded(Result<()>),
}

struct Tools {
    reg: Registry,
    tab: Tab,
    /// `None`: okunuyor ya da okunamadi.
    security: Option<Security>,
    hvci: bool,
    hvci_locked: bool,
    secure_boot: bool,
    /// SETTINGS ile ayni sirada.
    settings: Vec<bool>,
    plan: bool,
    /// Guc plani okunuyor ya da degisiyor.
    plan_busy: bool,
    picked: BTreeSet<String>,
    /// Aramada ya da baglantiyla bulunup listede olmayanlarin adi ve yapimcisi.
    names: BTreeMap<String, (String, String)>,
    /// Secilip son arama sonuclarinda gorunmeyenler, eklenme sirasiyla.
    added: Vec<String>,
    query: String,
    searching: bool,
    /// `None`: henuz aranmadi.
    results: Option<Vec<String>>,
    installing: bool,
    installs: Vec<(String, Progress)>,
    status: Option<(bool, String)>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl Tools {
    fn new(user: Option<String>, ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        let mut app = Tools {
            reg: Registry { user },
            tab: Tab::Settings,
            security: None,
            hvci: false,
            hvci_locked: false,
            secure_boot: false,
            settings: Vec::new(),
            plan: false,
            plan_busy: true,
            picked: BTreeSet::new(),
            names: BTreeMap::new(),
            added: Vec::new(),
            query: String::new(),
            searching: false,
            results: None,
            installing: false,
            installs: Vec::new(),
            status: None,
            tx,
            rx,
        };
        app.read_registry();
        app.spawn(ctx, |send| send(Msg::Security(read_security())));
        app.spawn(ctx, |send| send(Msg::Plan(plan_active())));
        app
    }

    /// Isi arka planda yapar; her sonuc pencereyi yeniden cizdirir.
    fn spawn(&self, ctx: &egui::Context, work: impl FnOnce(&dyn Fn(Msg)) + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            work(&|msg| {
                let _ = tx.send(msg);
                ctx.request_repaint();
            });
        });
    }

    fn read_registry(&mut self) {
        let get = |key, name| self.reg.number(Root::Machine, key, name);
        let running = self.security.as_ref().is_some_and(|s| s.running);
        // Ayar hic yazilmadiysa calisip calismadigina bakilir.
        let hvci = get(HVCI, "Enabled").map_or(running, |n| n == 1);
        let locked = get(HVCI, "Locked") == Some(1) || get(GUARD, "Locked") == Some(1);
        let secure_boot = get(
            r"SYSTEM\CurrentControlSet\Control\SecureBoot\State",
            "UEFISecureBootEnabled",
        ) == Some(1);
        self.hvci = hvci;
        self.hvci_locked = locked;
        self.secure_boot = secure_boot;
        self.settings = SETTINGS.iter().map(|s| self.reg.is_on(s)).collect();
    }

    fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            let result = match msg {
                Msg::Security(result) => result.map(|s| {
                    self.security = Some(s);
                    self.read_registry();
                }),
                Msg::Plan(result) => {
                    self.plan_busy = false;
                    result.map(|on| self.plan = on)
                }
                Msg::Found(result) => {
                    self.searching = false;
                    result.map(|found| {
                        let ids = found.iter().map(|f| f.id.clone()).collect();
                        for f in found {
                            self.names.insert(f.id, (f.name, f.publisher));
                        }
                        self.results = Some(ids);
                    })
                }
                Msg::App(Some(id), progress) => {
                    if let Some(i) = self.installs.iter_mut().find(|i| i.0 == id) {
                        i.1 = progress;
                    }
                    Ok(())
                }
                Msg::App(None, progress) => Err(anyhow!(progress.show().2)),
                Msg::InstallEnded(result) => {
                    self.installing = false;
                    for (_, p) in &mut self.installs {
                        if matches!(p, Progress::Waiting | Progress::Percent(_)) {
                            *p = Progress::failed(t("Kurulum tamamlanmadı.", "Did not finish."));
                        }
                    }
                    result
                }
            };
            if let Err(e) = result {
                self.status = Some((false, format!("{e:#}")));
            }
        }
    }

    /// Istenen ayarlardan farkli olanlari yazar ve sonucu bildirir.
    fn change(&mut self, wanted: &[(usize, bool)]) {
        let mut when = When::Now;
        let mut result = Ok(());
        for &(i, on) in wanted {
            if self.settings[i] == on {
                continue;
            }
            let s = &SETTINGS[i];
            result = self.reg.apply(s, on);
            if result.is_err() {
                break;
            }
            if s.when > when {
                when = s.when;
            }
        }
        self.read_registry();
        self.report(
            result,
            match when {
                When::Now => t("Uygulandı.", "Applied."),
                When::SignIn => t(
                    "Uygulandı. Tam etkisi için oturumu kapatıp açın.",
                    "Applied. Sign out and in again for the full effect.",
                ),
                When::Restart => t(
                    "Uygulandı. Bilgisayarı yeniden başlatınca geçerli olur.",
                    "Applied. It takes effect after a restart.",
                ),
            },
        );
    }

    fn report(&mut self, result: Result<()>, success: &str) {
        self.status = Some(match result {
            Ok(()) => (true, success.into()),
            Err(e) => (false, format!("{e:#}")),
        });
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            t("Ayarlar", "Settings"),
            t(
                "Her ayar Windows'un kendi ayarıdır ve istediğiniz zaman geri alınabilir.",
                "These are all settings of Windows itself and can be changed back at any time.",
            ),
        );
        self.hvci_section(ui);

        look::section(ui, t("Oyun", "Gaming"));
        let all = |pick: fn(&Setting) -> Option<bool>| -> Vec<(usize, bool)> {
            let list = SETTINGS.iter().enumerate();
            list.filter_map(|(i, s)| Some((i, pick(s)?))).collect()
        };
        ui.horizontal(|ui| {
            let game = t("Oyun için önerilen", "Recommended for games");
            if ui.add(look::primary(icon::CHECK, game)).clicked() {
                self.change(&all(|s| s.game));
            }
            let default = t("Windows varsayılanı", "Windows defaults");
            if ui.add(look::button(icon::REFRESH, default)).clicked() {
                self.change(&all(|s| s.default));
            }
        });
        ui.add_space(6.0);
        self.setting_tiles(ui, Group::Game);

        look::section(ui, t("Sistem", "System"));
        self.setting_tiles(ui, Group::System);

        look::section(ui, t("Güç planı", "Power plan"));
        let mut tile = look::Tile::switch(
            "CarlUI - Performance",
            t(
                "Fişe takılıyken işlemciyi yüksek hızda tutar ve güç tasarrufunu azaltır; daha çok elektrik harcar. Pilde Dengeli gibi çalışır. Kapatınca Dengeli plana dönülür.",
                "Keeps the processor at high speed and saves less power while plugged in; it uses more electricity. On battery it works like Balanced. Turning it off goes back to Balanced.",
            ),
            self.plan,
        );
        tile.enabled = !self.plan_busy;
        if look::tiles(ui, &[tile]).is_some() {
            let on = !self.plan;
            self.plan_busy = true;
            self.spawn(ui.ctx(), move |send| send(Msg::Plan(set_plan(on))));
        }
    }

    fn setting_tiles(&mut self, ui: &mut egui::Ui, group: Group) {
        let indexes: Vec<usize> = (0..SETTINGS.len())
            .filter(|&i| SETTINGS[i].group == group)
            .collect();
        let tiles: Vec<look::Tile> = indexes
            .iter()
            .map(|&i| {
                let s = &SETTINGS[i];
                look::Tile::switch(
                    t(s.name.0, s.name.1),
                    t(s.info.0, s.info.1),
                    self.settings[i],
                )
            })
            .collect();
        if let Some(n) = look::tiles(ui, &tiles) {
            let i = indexes[n];
            self.change(&[(i, !self.settings[i])]);
        }
    }

    fn hvci_section(&mut self, ui: &mut egui::Ui) {
        const NAME: (&str, &str) = ("HVCI (Bellek Bütünlüğü)", "HVCI (Memory integrity)");
        look::section(ui, t(NAME.0, NAME.1));
        let on_off = |on| {
            if on {
                t("Açık", "On")
            } else {
                t("Kapalı", "Off")
            }
        };
        let found = self.security.as_ref();
        let running = found.map(|s| s.running);
        let stats = [
            (
                t("Şu an çalışıyor", "Running now"),
                match running {
                    None => "…",
                    Some(true) => t("Evet", "Yes"),
                    Some(false) => t("Hayır", "No"),
                },
            ),
            ("Secure Boot", on_off(self.secure_boot)),
            (
                "TPM",
                match found {
                    None => "…",
                    Some(s) if s.tpm.is_empty() => t("Yok", "None"),
                    Some(s) => &s.tpm,
                },
            ),
            (
                t("Sanallaştırma", "Virtualization"),
                found.map_or("…", |s| on_off(s.virtualization)),
            ),
        ];
        ui.columns(stats.len(), |columns| {
            for (ui, (name, value)) in columns.iter_mut().zip(stats) {
                look::stat(ui, name, value);
            }
        });
        ui.add_space(6.0);

        let mut tile = look::Tile::switch(
            t(NAME.0, NAME.1),
            t(
                "Windows Güvenliği > Cihaz güvenliği > Çekirdek yalıtımı altındaki ayarın aynısı. Sürücülerin doğruluğunu sanallaştırmayla korunan bir alanda denetler. Yeniden başlatınca geçerli olur.",
                "The same setting as Windows Security > Device security > Core isolation. It checks drivers in an area protected by virtualization. It takes effect after a restart.",
            ),
            self.hvci,
        );
        if self.hvci_locked {
            tile.enabled = false;
            tile.tag = t(
                "Kilitli: UEFI ya da kuruluşunuz ayarlamış, buradan değiştirilemez",
                "Locked by UEFI or your organization; it cannot be changed here",
            )
            .into();
        }
        if look::tiles(ui, &[tile]).is_some() {
            let result = set_hvci(&self.reg, !self.hvci);
            self.read_registry();
            self.report(
                result,
                t(
                    "Kaydedildi. Bilgisayarı yeniden başlatınca geçerli olur.",
                    "Saved. It takes effect after a restart.",
                ),
            );
        }
        if self.hvci && running == Some(false) {
            look::notice(
                ui,
                icon::INFO,
                look::ORANGE,
                t("Açık ama şu an çalışmıyor.", "Turned on but not running."),
                |ui| {
                    look::info(
                        ui,
                        "HVCI",
                        t(
                            "Yeniden başlattıktan sonra da böyleyse BIOS'ta sanallaştırmayı (VT-x ya da SVM) ve Secure Boot'u açın, uyumsuz eski sürücüleri kaldırın.",
                            "If this stays the same after a restart, turn on virtualization (VT-x or SVM) and Secure Boot in the BIOS and remove old, incompatible drivers.",
                        ),
                    )
                },
            );
        }
    }

    fn app_name(&self, id: &str) -> String {
        listed_name(id)
            .map(str::to_string)
            .or_else(|| self.names.get(id).map(|n| n.0.clone()))
            .unwrap_or_else(|| id.to_string())
    }

    fn store_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            "Store",
            t(
                "Microsoft Store'daki ücretsiz uygulamaları arayıp Microsoft'un sunucularından kurar. Microsoft Store'un kurulu olması gerekmez.",
                "Searches the Microsoft Store for free apps and installs them from Microsoft's servers. The Microsoft Store does not have to be installed.",
            ),
        );
        if !self.installs.is_empty() {
            look::card(ui, |ui| {
                for (id, progress) in &self.installs {
                    let (g, color, text) = progress.show();
                    ui.horizontal_wrapped(|ui| {
                        look::glyph(ui, g, 14.0, color);
                        ui.label(RichText::new(self.app_name(id)).font(look::bold(13.5)));
                        look::dim(ui, &text);
                    });
                }
            });
            ui.add_space(6.0);
        }
        ui.add_enabled_ui(!self.installing, |ui| self.store_choices(ui));
    }

    fn store_choices(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let edit = look::input(&mut self.query)
                .hint_text(t(
                    "Uygulama adı ya da Store bağlantısı",
                    "App name or Store link",
                ))
                .desired_width(ui.available_width() - 110.0);
            let left = ui.add(edit).lost_focus();
            let entered = left && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let label = if self.searching {
                "…"
            } else {
                t("Ara", "Search")
            };
            let search = look::button(icon::SEARCH, label);
            if ui.add_enabled(!self.searching, search).clicked() || entered {
                self.search(ui.ctx());
            }
        });
        ui.add_space(4.0);
        let count = self.picked.len();
        let label = tr!("Seçilenleri kur ({count})", "Install selected ({count})");
        let install = look::primary(icon::DOWNLOAD, &label);
        let clicked = ui
            .horizontal(|ui| {
                let clicked = ui.add_enabled(count > 0, install).clicked();
                look::info(
                    ui,
                    "Store",
                    t(
                        "Yalnızca ücretsiz Store uygulamaları kurulabilir. Kurduğunuz her uygulama kendi lisans koşullarına tabidir. Windows Update kapalıysa kurulum süresince açılır, sonra yeniden kapatılır.",
                        "Only free Store apps can be installed. Each app you install has its own license terms. If Windows Update is off, it is turned on during the installation and then off again.",
                    ),
                );
                clicked
            })
            .inner;
        if clicked {
            let ids: Vec<String> = std::mem::take(&mut self.picked).into_iter().collect();
            self.installs = ids.iter().map(|i| (i.clone(), Progress::Waiting)).collect();
            self.added.clear();
            self.installing = true;
            self.status = None;
            self.spawn(ui.ctx(), move |send| {
                send(Msg::InstallEnded(install_apps(&ids, send)));
            });
        }

        // Secilip artik ekranda olmayanlar kaybolmasin.
        let shown: BTreeSet<&String> = self.results.iter().flatten().collect();
        let added: Vec<String> = self
            .added
            .iter()
            .filter(|id| self.picked.contains(*id) && !shown.contains(id))
            .cloned()
            .collect();
        if !added.is_empty() {
            look::section(ui, t("Seçilenler", "Selected"));
            self.app_tiles(ui, &added);
        }
        if let Some(results) = self.results.clone() {
            look::section(ui, t("Arama sonuçları", "Search results"));
            if results.is_empty() {
                look::dim(
                    ui,
                    t(
                        "Kurulabilecek bir Store uygulaması bulunamadı.",
                        "No Store app that can be installed was found.",
                    ),
                );
            }
            self.app_tiles(ui, &results);
        }

        for (tr_title, en_title, apps) in STORE_APPS {
            look::section(ui, t(tr_title, en_title));
            let ids: Vec<String> = apps.iter().map(|a| a.0.to_string()).collect();
            self.app_tiles(ui, &ids);
        }
    }

    /// Baglanti ya da kimlik yazildiysa uygulamayi secer, yoksa Store'da arar.
    fn search(&mut self, ctx: &egui::Context) {
        let query = self.query.trim().to_string();
        if query.is_empty() {
            return;
        }
        self.status = None;
        if !is_link(&query) {
            self.searching = true;
            self.spawn(ctx, move |send| send(Msg::Found(search_store(&query))));
            return;
        }
        match store_id(&query) {
            Ok(id) => {
                if listed_name(&id).is_none() && !self.added.contains(&id) {
                    self.added.push(id.clone());
                }
                self.picked.insert(id);
                self.query.clear();
            }
            Err(e) => self.status = Some((false, e.to_string())),
        }
    }

    fn app_tiles(&mut self, ui: &mut egui::Ui, ids: &[String]) {
        let tiles: Vec<look::Tile> = ids
            .iter()
            .map(|id| {
                let publisher = self.names.get(id).map_or("", |n| n.1.as_str());
                let mut tile =
                    look::Tile::switch(&self.app_name(id), publisher, self.picked.contains(id));
                if !is_package(id) {
                    tile.enabled = false;
                    tile.tag = t(
                        "Masaüstü programı; yapımcısının sitesinden indirin",
                        "Desktop program; download it from its maker's site",
                    )
                    .into();
                }
                tile
            })
            .collect();
        if let Some(i) = look::tiles(ui, &tiles) {
            let id = &ids[i];
            if !self.picked.remove(id) {
                self.picked.insert(id.clone());
                if listed_name(id).is_none() && !self.added.contains(id) {
                    self.added.push(id.clone());
                }
            }
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        gui::sidebar_head(ui, NAME);
        for (tab, g, name) in [
            (Tab::Settings, icon::GEAR, t("Ayarlar", "Settings")),
            (Tab::Store, icon::APPS, "Store"),
        ] {
            if look::nav(ui, g, name, "", self.tab == tab) {
                self.tab = tab;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            if let Some(l) = gui::sidebar_foot(ui) {
                lang::choose(l);
                self.status = None;
            }
        });
    }
}

impl eframe::App for Tools {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        // Yarida kalirsa gecici acilan Windows Update hizmeti acik kalir.
        if self.installing && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status = Some((
                false,
                t(
                    "Kurulum sürüyor, bitmeden pencere kapatılamaz.",
                    "An installation is still running. The window cannot be closed until it finishes.",
                )
                .into(),
            ));
        }
        gui::window_panels(ctx, |ui| self.sidebar(ui));
        gui::status_bar(ctx, &mut self.status);
        egui::CentralPanel::default()
            .frame(gui::page_frame(2))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(self.tab as u8)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        // Kaydirma cubugu kartlarin ustune binmesin.
                        let width = (ui.available_width() - 10.0).min(look::WIDTH_MAX);
                        ui.set_max_width(width);
                        match self.tab {
                            Tab::Settings => self.settings_tab(ui),
                            Tab::Store => self.store_tab(ui),
                        }
                        ui.add_space(12.0);
                    });
            });
        look::window_edges(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_id_from_link_or_id() {
        for s in [
            "9NKSQGP7F2NH",
            " 9nksqgp7f2nh ",
            "https://apps.microsoft.com/detail/9nksqgp7f2nh?hl=tr-TR&gl=TR",
            "ms-windows-store://pdp/?ProductId=9NKSQGP7F2NH",
        ] {
            assert_eq!(store_id(s).unwrap(), "9NKSQGP7F2NH");
        }
        assert!(store_id("https://apps.microsoft.com/detail/XPDDT99J9GKB5C").is_err());
        assert!(store_id("whatsapp").is_err());
    }

    #[test]
    fn store_apps_have_valid_unique_ids() {
        let ids: Vec<_> = STORE_APPS.iter().flat_map(|g| g.2).map(|a| a.0).collect();
        assert!(ids.iter().all(|i| store_id(i).is_ok_and(|s| s == *i)));
        assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len());
    }

    #[test]
    fn progress_lines() {
        let id = || Some("9NKSQGP7F2NH".to_string());
        let p = |s| parse_progress(s).unwrap();
        assert_eq!(p("percent 9NKSQGP7F2NH 45"), (id(), Progress::Percent(45)));
        assert_eq!(p("done 9NKSQGP7F2NH"), (id(), Progress::Done));
        let failed = Progress::Failed {
            code: "0x803F8001".into(),
            message: "No license.".into(),
        };
        assert_eq!(
            p("error 9NKSQGP7F2NH 0x803F8001 No license."),
            (id(), failed)
        );
        assert_eq!(p("fail No service"), (None, Progress::failed("No service")));
        assert!(parse_progress("something else").is_none());
    }

    #[test]
    fn links_and_names_are_told_apart() {
        for s in [
            "9NKSQGP7F2NH",
            "https://apps.microsoft.com/detail/9nksqgp7f2nh",
            "ms-windows-store://pdp/?ProductId=9NKSQGP7F2NH",
            "XPDDT99J9GKB5C",
        ] {
            assert!(is_link(s), "{s}");
        }
        for s in ["whatsapp", "discord", "9gag app", "visual studio code"] {
            assert!(!is_link(s), "{s}");
        }
    }

    #[test]
    fn packages_come_before_programs() {
        let f = |id: &str| Found {
            id: id.into(),
            name: id.into(),
            publisher: String::new(),
        };
        let kept = tidy_found(vec![
            f("XPDDT99J9GKB5C"),
            f("9NKSQGP7F2NH"),
            f("9NKSQGP7F2NH"),
            f("WRONG"),
        ]);
        let ids: Vec<_> = kept.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["9NKSQGP7F2NH", "XPDDT99J9GKB5C"]);
    }

    #[test]
    fn settings_have_unique_ids_and_values() {
        let ids: BTreeSet<_> = SETTINGS.iter().map(|s| s.id).collect();
        assert_eq!(ids.len(), SETTINGS.len());
        // Ilk deger durumu belirler; acik ve kapali ayirt edilebilmeli.
        for s in SETTINGS {
            let v = &s.values[0];
            let absent = |d: Data| matches!(d, Data::Absent);
            assert!(!(absent(v.on) && absent(v.off)), "{}", s.id);
        }
    }

    #[test]
    fn sid_is_checked() {
        assert!(is_sid("S-1-5-21-1004336348-1177238915-682003330-1001"));
        assert!(!is_sid("S-1-"));
        assert!(!is_sid(r"S-1-5\Software"));
    }
}
