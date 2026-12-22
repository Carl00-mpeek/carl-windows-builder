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

/// Pencerenin, kurulu programin ve kisayollarinin adi.
pub const NAME: &str = "CarlUI Tools";
/// cwb'nin programi yeni Windows'ta kurdugu yer.
pub const EXE: &str = r"C:\Program Files\CarlUI Tools\CarlUI Tools.exe";
pub const START_MENU: &str = r"ProgramData\Microsoft\Windows\Start Menu\Programs";
pub const UNINSTALL_KEY: &str = r"Microsoft\Windows\CurrentVersion\Uninstall\CarlUI Tools";
pub const STORE_SCRIPT: &str = include_str!("store-app.ps1");

/// first-logon.ps1'deki plan.
const PLAN: &str = "c4a71f3e-5b0d-4e86-9a52-7d1e6f08b3c9";
const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";

/// Exe'nin adi yeni Windows'a kurulan kopyanin adi mi? Kopyalama sonuna " (1)" gibi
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
        None => util::current_user_sid()
            .and_then(|sid| {
                util::relaunch_elevated(&format!(
                    "tools --lang {} --user {sid}",
                    lang::current().code()
                ))
            })
            .map(|()| false),
    };
    match ready {
        Ok(true) => gui::open_window(NAME, [980.0, 700.0], move |ctx| Tools::new(user, ctx)),
        Ok(false) => Ok(()),
        Err(e) => {
            message(rfd::MessageLevel::Error, &format!("{e:#}")).show();
            Err(e)
        }
    }
}

fn message(level: rfd::MessageLevel, text: &str) -> rfd::MessageDialog {
    rfd::MessageDialog::new()
        .set_level(level)
        .set_title(NAME)
        .set_description(text)
}

/// cwb'nin kurdugu kopyayi, kisayollarini ve uygulama listesindeki kaydini siler.
pub fn uninstall() -> Result<()> {
    util::detach_own_console();
    let result = start_uninstall();
    if let Err(e) = &result {
        message(rfd::MessageLevel::Error, &format!("{e:#}")).show();
    }
    result
}

fn start_uninstall() -> Result<()> {
    let exe = std::env::current_exe()?;
    // Baska bir yerdeki kopya hicbir seyi silmemeli.
    if !exe.to_string_lossy().eq_ignore_ascii_case(EXE) {
        bail!(tr!(
            "Yalnızca kurulu kopya kaldırılabilir: {EXE}",
            "Only the installed copy can be removed: {EXE}"
        ));
    }
    if !util::is_elevated() {
        return util::relaunch_elevated(&format!(
            "tools --lang {} --uninstall",
            lang::current().code()
        ));
    }
    let question = t("CarlUI Tools kaldırılsın mı?", "Remove CarlUI Tools?");
    let answer = message(rfd::MessageLevel::Info, question)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if answer != rfd::MessageDialogResult::Yes {
        return Ok(());
    }
    // Calisan exe silinemez; betik bu surecin kapanmasini bekler.
    let script = format!(
        r"Wait-Process -Id {} -Timeout 30 -ErrorAction SilentlyContinue
Remove-Item -LiteralPath (Split-Path '{EXE}'), 'C:\{START_MENU}\{NAME}.lnk', 'C:\Users\Public\Desktop\{NAME}.lnk', 'HKLM:\SOFTWARE\{UNINSTALL_KEY}' -Recurse -Force -ErrorAction SilentlyContinue",
        std::process::id()
    );
    Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", &script])
        // Acik klasor silinemez.
        .current_dir(r"C:\Windows")
        .creation_flags(util::CREATE_NO_WINDOW)
        .spawn()
        .context("powershell.exe")?;
    Ok(())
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

#[link(name = "shell32")]
extern "system" {
    fn SHGetSetSettings(state: *mut u32, mask: u32, set: i32);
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
    /// Acikken hic bulunmayan bir deger (ilke gibi) varsa tek basina kapatmaya yeter.
    fn is_on(&self, s: &Setting) -> bool {
        let v = &s.values[0];
        let blocked = |v: &Value| matches!(v.on, Data::Absent) && self.matches(v, v.off);
        if self.matches(v, v.off) || s.values.iter().any(blocked) {
            return false;
        }
        self.matches(v, v.on) || s.default.unwrap_or(false)
    }

    fn apply(&self, s: &Setting, on: bool) -> Result<()> {
        // Kayit defterinden once: ayni degeri gorurse Gezgin'e haber vermez.
        if s.id == EXTENSIONS {
            show_extensions_now(on);
        }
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

/// Acik Dosya Gezgini pencerelerini de yeniler.
fn show_extensions_now(on: bool) {
    const SSF_SHOWEXTENSIONS: u32 = 2;
    // SHELLSTATE'ten buyuk; fShowExtensions ilk sayinin ikinci bitidir.
    let mut state = [0u32; 16];
    state[0] = u32::from(on) << 1;
    // SAFETY: yalnizca maskedeki alan okunur ve dizi yapidan buyuktur.
    unsafe { SHGetSetSettings(state.as_mut_ptr(), SSF_SHOWEXTENSIONS, 1) };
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
const EXTENSIONS: &str = "file-extensions";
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
            // cwb'nin katalogdaki ayari bu ilkeyi yazar.
            Value {
                root: Root::Machine,
                key: r"SOFTWARE\Policies\Microsoft\Windows\GameDVR",
                name: "AllowGameDVR",
                on: Data::Absent,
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
        id: EXTENSIONS,
        name: ("Dosya uzantılarını göster", "Show file extensions"),
        info: (
            "Dosya adlarının sonunda .exe, .txt ve .jpg gibi uzantılar görünür. Resim ya da belge gibi görünen zararlı bir .exe daha kolay fark edilir.",
            "File names end with their extension, such as .exe, .txt or .jpg. A harmful .exe that looks like a picture or document is easier to notice.",
        ),
        default: Some(false),
        game: None,
        when: When::Now,
        group: Group::System,
        values: &[Value {
            root: Root::User,
            key: r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            name: "HideFileExt",
            on: Data::Number(0),
            off: Data::Number(1),
        }],
    },
    Setting {
        id: "transparency",
        name: ("Saydamlık efektleri", "Transparency effects"),
        info: (
            "Görev çubuğu ve pencerelerdeki saydamlık. Kapatmak zayıf ekran kartlarında biraz yük azaltır.",
            "Transparency of the taskbar and windows. Turning it off takes a little load off weak graphics cards.",
        ),
        default: Some(true),
        game: None,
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
            "Bilgisayar kapanırken Windows'un bir kısmı diske kaydedilir ve açılış hızlanır. Kapatınca her açılış temiz olur ama daha uzun sürer. Hazırda bekletme kapalıysa etkisi olmaz.",
            "Part of Windows is saved to disk at shutdown, so the PC starts faster. When it is off, every start is clean but takes longer. It has no effect while hibernation is off.",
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
            "Servisleri grupla (daha az bellek)",
            "Group services (less memory)",
        ),
        info: (
            "Windows servisleri ayrı ayrı yerine birkaç ortak süreçte çalışır; boştaki bellek kullanımı azalır. Bir servis çökerse aynı süreçteki diğerleri de durur.",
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

/// Store'da bulunan uygulama.
#[derive(Clone, Debug, PartialEq)]
struct Found {
    id: String,
    name: String,
    publisher: String,
    /// Logo adresi; bos olabilir.
    logo: String,
    /// Logonun arka plan rengi (Store'daki gibi).
    color: Option<egui::Color32>,
}

/// Store'un "#1ed760" gibi rengi; "transparent" ya da bossa `None`.
fn parse_color(text: &str) -> Option<egui::Color32> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6)?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some(egui::Color32::from_rgb(
        (n >> 16) as u8,
        (n >> 8) as u8,
        n as u8,
    ))
}

/// Arama ya da urun yanitindaki bir uygulama. Ucretliler atlanir.
fn found_from(v: &serde_json::Value) -> Option<Found> {
    let id = v["ProductId"].as_str()?.to_ascii_uppercase();
    if v["Price"].as_f64().unwrap_or(0.0) != 0.0 {
        return None;
    }
    // 100 piksele en yakin logo; kartta 44 nokta olarak cizilir.
    let logo = v["Images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| i["ImageType"] == "logo" && i["Url"].is_string())
        .min_by_key(|i| (i["Width"].as_i64().unwrap_or(0) - 100).abs());
    Some(Found {
        id,
        name: v["Title"].as_str().unwrap_or_default().trim().to_string(),
        publisher: v["PublisherName"].as_str().unwrap_or_default().to_string(),
        logo: logo
            .map_or("", |i| i["Url"].as_str().unwrap_or(""))
            .to_string(),
        color: logo.and_then(|i| parse_color(i["BackgroundColor"].as_str()?)),
    })
}

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultGeoName(name: *mut u16, len: i32) -> i32;
}

/// Kullanicinin Windows'ta secili bolgesi ("TR"); fiyat ve sonuclar ona gore.
fn market() -> String {
    let mut buf = [0u16; 16];
    // SAFETY: tampon gecerli ve uzunlugu dogru.
    let n = unsafe { GetUserDefaultGeoName(buf.as_mut_ptr(), buf.len() as i32) };
    let geo = String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]);
    if geo.len() == 2 && geo.chars().all(|c| c.is_ascii_alphabetic()) {
        geo.to_ascii_uppercase()
    } else {
        "US".into()
    }
}

/// URL icin kacis; harf, rakam ve `-_.~` disindaki her bayt %XX olur.
fn url_escape(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// curl ile indirir; PowerShell acmaktan cok daha hizli.
fn fetch(url: &str, seconds: u32) -> Result<Vec<u8>> {
    let out = Command::new(crate::latest::curl_exe())
        .args(crate::latest::CURL_ARGS)
        .args(["--max-time", &seconds.to_string(), url])
        .stdin(Stdio::null())
        .creation_flags(util::CREATE_NO_WINDOW)
        .output()
        .context("curl.exe")?;
    if !out.status.success() {
        bail!(t(
            "Store'a ulaşılamadı. İnternet bağlantısını denetleyin.",
            "Could not reach the Store. Check the internet connection.",
        ));
    }
    Ok(out.stdout)
}

/// Microsoft Store uygulamasinin kendi kullandigi hizmet. Winget'in arama
/// hizmeti Spotify, Discord gibi bircok uygulamayi bulmuyor.
fn store_api(path: &str, extra: &str) -> Result<serde_json::Value> {
    let locale = match lang::current().code() {
        "tr" => "tr-TR",
        _ => "en-US",
    };
    let url = format!(
        "https://storeedgefd.dsx.mp.microsoft.com/v9.0/{path}?market={}&locale={locale}&deviceFamily=Windows.Desktop{extra}",
        market()
    );
    let body = fetch(&url, 30)?;
    serde_json::from_slice(&body).context("Store")
}

/// Yalnizca ucretsiz Store paketleri dondurulur; XP ile baslayan masaustu
/// programlari AppInstallManager ile kurulamaz, gosterilmez.
fn search_store(query: &str) -> Result<Vec<Found>> {
    let json = store_api("search", &format!("&query={}", url_escape(query)))?;
    let list = json["Payload"]["SearchResults"].as_array();
    Ok(tidy_found(
        list.into_iter().flatten().filter_map(found_from).collect(),
    ))
}

/// Baglantiyla ya da kimlikle verilen tek uygulama.
fn store_product(id: &str) -> Result<Vec<Found>> {
    let json = store_api(&format!("products/{id}"), "")?;
    let mut found = found_from(&json["Payload"]).into_iter().collect::<Vec<_>>();
    if found.is_empty() {
        bail!(t(
            "Bu uygulama Store'da bulunamadı ya da ücretli.",
            "This app was not found in the Store or is not free.",
        ));
    }
    found.retain(|f| f.id == id);
    Ok(found)
}

/// Kartta gosterilecek boyda PNG logo.
fn fetch_logo(url: &str) -> Option<Vec<u8>> {
    let url = match url.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    };
    let sep = if url.contains('?') { '&' } else { '?' };
    fetch(&format!("{url}{sep}w=88&h=88&format=png"), 20).ok()
}

/// Store paketi mi? Degilse (XP...) masaustu programidir, kurulamaz.
fn is_package(id: &str) -> bool {
    id.len() == 12 && id.starts_with('9')
}

/// Yalnizca kurulabilen Store paketleri; tekrarlar atilir.
fn tidy_found(found: Vec<Found>) -> Vec<Found> {
    let mut seen = BTreeSet::new();
    found
        .into_iter()
        .filter(|f| is_package(&f.id) && seen.insert(f.id.clone()))
        .collect()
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
                        "Gereken bir Windows servisi kapalı. Bilgisayarı yeniden başlatıp tekrar deneyin. Yine olmazsa Windows Update'i açın.",
                        "A Windows service it needs is turned off. Restart the PC and try again. If that does not help, turn on Windows Update.",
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
    Logo(String, Option<Vec<u8>>),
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
    query: String,
    searching: bool,
    /// `None`: henuz aranmadi.
    results: Option<Vec<Found>>,
    /// Indirilen logolar; `None`: iniyor ya da inemedi.
    logos: BTreeMap<String, Option<egui::TextureHandle>>,
    /// Kurulumu istenen uygulamalarin adi; sonuclar degisse de durum yazilabilsin.
    names: BTreeMap<String, String>,
    /// Sirasi gelmemis kurulumlar.
    queue: Vec<String>,
    /// Su an kurulanlar.
    running: Vec<String>,
    installs: BTreeMap<String, Progress>,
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
            query: String::new(),
            searching: false,
            results: None,
            logos: BTreeMap::new(),
            names: BTreeMap::new(),
            queue: Vec::new(),
            running: Vec::new(),
            installs: BTreeMap::new(),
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

    fn poll(&mut self, ctx: &egui::Context) {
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
                        for f in &found {
                            if f.logo.is_empty() || self.logos.contains_key(&f.id) {
                                continue;
                            }
                            self.logos.insert(f.id.clone(), None);
                            let (id, url) = (f.id.clone(), f.logo.clone());
                            self.spawn(ctx, move |send| send(Msg::Logo(id, fetch_logo(&url))));
                        }
                        self.results = Some(found);
                    })
                }
                Msg::Logo(id, png) => {
                    let image = png.and_then(|b| eframe::icon_data::from_png_bytes(&b).ok());
                    if let Some(icon) = image {
                        let side = [icon.width as usize, icon.height as usize];
                        let image = egui::ColorImage::from_rgba_unmultiplied(side, &icon.rgba);
                        let texture = ctx.load_texture(&id, image, egui::TextureOptions::LINEAR);
                        self.logos.insert(id, Some(texture));
                    }
                    Ok(())
                }
                Msg::App(Some(id), progress) => {
                    let failed = matches!(progress, Progress::Failed { .. });
                    let text = format!("{}: {}", self.app_name(&id), progress.show().2);
                    self.installs.insert(id, progress);
                    if failed {
                        Err(anyhow!(text))
                    } else {
                        Ok(())
                    }
                }
                Msg::App(None, progress) => Err(anyhow!(progress.show().2)),
                Msg::InstallEnded(result) => {
                    for id in std::mem::take(&mut self.running) {
                        if let Some(p @ (Progress::Waiting | Progress::Percent(_))) =
                            self.installs.get_mut(&id)
                        {
                            *p = Progress::failed(t("Kurulum tamamlanmadı.", "Did not finish."));
                        }
                    }
                    self.start_queue(ctx);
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
        self.names
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_string())
    }

    fn installing(&self) -> bool {
        !self.running.is_empty()
    }

    /// Kurulumu siraya koyar; o an kurulum yoksa hemen baslar.
    fn install(&mut self, ctx: &egui::Context, app: &Found) {
        self.names.insert(app.id.clone(), app.name.clone());
        self.installs.insert(app.id.clone(), Progress::Waiting);
        self.queue.push(app.id.clone());
        self.status = None;
        self.start_queue(ctx);
    }

    fn start_queue(&mut self, ctx: &egui::Context) {
        if self.installing() || self.queue.is_empty() {
            return;
        }
        let ids = std::mem::take(&mut self.queue);
        self.running = ids.clone();
        self.spawn(ctx, move |send| {
            send(Msg::InstallEnded(install_apps(&ids, send)));
        });
    }

    fn store_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            "Store",
            t(
                "Microsoft Store'daki ücretsiz uygulamaları arayıp Microsoft'un sunucularından kurar; Microsoft Store'un kurulu olması gerekmez. Uygulama adı ya da Store bağlantısı yazabilirsiniz. Kurduğunuz her uygulama kendi lisans koşullarına tabidir. Windows Update kapalıysa kurulum süresince açılır, sonra yeniden kapatılır.",
                "Searches the Microsoft Store for free apps and installs them from Microsoft's servers; the Microsoft Store does not have to be installed. You can type an app name or a Store link. Each app you install has its own license terms. If Windows Update is off, it is turned on during the installation and then off again.",
            ),
        );
        ui.horizontal(|ui| {
            let edit = look::input(&mut self.query)
                .hint_text(t(
                    "Uygulama adı ya da Store bağlantısı",
                    "App name or Store link",
                ))
                .desired_width(ui.available_width() - 110.0);
            let left = ui.add(edit).lost_focus();
            let entered = left && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let search = look::button(icon::SEARCH, t("Ara", "Search"));
            if ui.add_enabled(!self.searching, search).clicked() || entered {
                self.search(ui.ctx());
            }
        });
        ui.add_space(10.0);

        if self.searching {
            ui.horizontal(|ui| {
                ui.spinner();
                look::dim(ui, t("Aranıyor…", "Searching…"));
            });
            return;
        }
        let Some(results) = self.results.clone() else {
            return;
        };
        if results.is_empty() {
            look::dim(
                ui,
                t(
                    "Kurulabilecek bir uygulama bulunamadı.",
                    "No app that can be installed was found.",
                ),
            );
            return;
        }
        let columns = if ui.available_width() >= 560.0 { 2 } else { 1 };
        let mut wanted = None;
        for row in results.chunks(columns) {
            ui.columns(columns, |cols| {
                for (ui, app) in cols.iter_mut().zip(row) {
                    if self.app_card(ui, app) {
                        wanted = Some(app.clone());
                    }
                }
            });
            ui.add_space(2.0);
        }
        if let Some(app) = wanted {
            self.install(ui.ctx(), &app);
        }
    }

    /// Store'daki gibi kart: logo, ad, yapimci ve sagda Yukle ya da durum.
    /// Yukle'ye basildiysa `true`.
    fn app_card(&self, ui: &mut egui::Ui, app: &Found) -> bool {
        look::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(48.0);
                self.logo(ui, app, 44.0);
                ui.add_space(6.0);
                let layout = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(layout, |ui| {
                    let clicked = self.app_action(ui, &app.id);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        let name = RichText::new(&app.name).font(look::bold(13.5));
                        ui.add(egui::Label::new(name).truncate())
                            .on_hover_text(&app.name);
                        let publisher = RichText::new(&app.publisher)
                            .size(12.0)
                            .color(look::white(0.6));
                        ui.add(egui::Label::new(publisher).truncate());
                    });
                    clicked
                })
                .inner
            })
            .inner
        })
    }

    fn logo(&self, ui: &mut egui::Ui, app: &Found, size: f32) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
        let back = app.color.unwrap_or(look::white(0.08));
        ui.painter().rect_filled(rect, 6.0, back);
        match self.logos.get(&app.id) {
            Some(Some(texture)) => {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter()
                    .image(texture.id(), rect, uv, egui::Color32::WHITE);
            }
            _ => {
                let letter: String = app.name.chars().take(1).collect();
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    letter,
                    look::bold(18.0),
                    look::white(0.85),
                );
            }
        }
    }

    /// Kartin sagindaki dugme ya da kurulum durumu.
    fn app_action(&self, ui: &mut egui::Ui, id: &str) -> bool {
        let get = |ui: &mut egui::Ui| {
            let button =
                look::primary(icon::DOWNLOAD, t("Yükle", "Get")).min_size(egui::vec2(84.0, 32.0));
            ui.add(button).clicked()
        };
        match self.installs.get(id) {
            None => get(ui),
            Some(Progress::Waiting) => {
                look::dim(ui, t("Sırada", "Waiting"));
                false
            }
            Some(Progress::Percent(n)) => {
                let bar = egui::ProgressBar::new(*n as f32 / 100.0)
                    .desired_width(84.0)
                    .text(tr!("%{n}", "{n}%"));
                ui.add(bar);
                false
            }
            Some(Progress::Done) => {
                ui.label(RichText::new(t("Kuruldu", "Installed")).color(look::GREEN));
                look::glyph(ui, icon::CHECK, 14.0, look::GREEN);
                false
            }
            Some(p) => {
                // Kurulamadi: nedeni simgenin ustunde, yeniden denenebilir.
                let clicked = get(ui);
                let (g, color, text) = p.show();
                ui.label(RichText::new(g).font(look::icons(14.0)).color(color))
                    .on_hover_text(text);
                clicked
            }
        }
    }

    /// Baglanti ya da kimlik yazildiysa o uygulamayi, yoksa aramayi getirir.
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
                self.searching = true;
                self.spawn(ctx, move |send| send(Msg::Found(store_product(&id))));
            }
            Err(e) => self.status = Some((false, e.to_string())),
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
        self.poll(ctx);
        // Yarida kalirsa gecici acilan Windows Update hizmeti acik kalir.
        if self.installing() && ctx.input(|i| i.viewport().close_requested()) {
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
    fn only_store_packages_are_kept() {
        let f = |id: &str| Found {
            id: id.into(),
            name: id.into(),
            publisher: String::new(),
            logo: String::new(),
            color: None,
        };
        let kept = tidy_found(vec![
            f("XPDDT99J9GKB5C"),
            f("9NKSQGP7F2NH"),
            f("9NKSQGP7F2NH"),
            f("WRONG"),
        ]);
        let ids: Vec<_> = kept.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["9NKSQGP7F2NH"]);
    }

    #[test]
    fn search_result_gives_name_and_logo() {
        let v: serde_json::Value = serde_json::from_str(
            r##"{"ProductId":"9ncbcszsjrsb","Title":"Spotify ","PublisherName":"Spotify AB","Price":0.0,
            "Images":[{"ImageType":"tile","Url":"https://x/tile","Width":100},
                      {"ImageType":"logo","BackgroundColor":"#1ed760","Url":"https://x/big","Width":300},
                      {"ImageType":"logo","BackgroundColor":"#1ed760","Url":"https://x/logo","Width":100}]}"##,
        )
        .unwrap();
        let f = found_from(&v).unwrap();
        assert_eq!(f.id, "9NCBCSZSJRSB");
        assert_eq!(f.name, "Spotify");
        assert_eq!(f.logo, "https://x/logo");
        assert_eq!(f.color, Some(egui::Color32::from_rgb(0x1e, 0xd7, 0x60)));
        let paid = serde_json::json!({"ProductId": "9NCBCSZSJRSB", "Price": 4.99});
        assert!(found_from(&paid).is_none());
        assert_eq!(parse_color("transparent"), None);
    }

    #[test]
    fn query_is_escaped_for_the_url() {
        assert_eq!(url_escape("müzik & video"), "m%C3%BCzik%20%26%20video");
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
