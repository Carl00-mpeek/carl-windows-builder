//! Pencereli arayuz. Program argumansiz (ornegin cift tiklama ile) acilinca calisir.
//!
//! Arayuz agir isleri kendisi yapmaz: ayni exe'yi `editions` / `build` komutuyla
//! gizli bir alt surec olarak baslatir ve ciktisini gunluk olarak gosterir.

use crate::catalog::{self, Catalog, Item, Risk};
use crate::config::{BuildConfig, LocalAccountCfg, UnattendCfg};
use crate::dism::ImageEntry;
use crate::extras;
use crate::lang::{self, t, Lang};
use crate::latest::{Offer, UpdateList};
use crate::locales;
use crate::look::{self, icon};
use crate::selfupdate;
use crate::tr;
use crate::usb;
use crate::util;
use anyhow::{anyhow, Context as _, Result};
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};

const MAX_LOG_LINES: usize = 5000;

/// `handover`: yonetici olarak yeniden acilirken onceki pencerenin secimleri.
pub fn run(handover: Option<PathBuf>) -> Result<()> {
    util::detach_own_console();
    selfupdate::clean_up();
    let mut app = App::new()?;
    open_window("Carl Windows Builder", [1040.0, 740.0], move |ctx| {
        app.check_self_update(ctx);
        if let Some(path) = handover {
            app.take_over(&path, ctx);
        }
        app
    })
}

/// Bir arayuz penceresi acar ve kapanana kadar bekler.
/// Once OpenGL denenir; olmazsa (surucusuz ekran karti, VM) DirectX ile acilir.
pub fn open_window<A: eframe::App + 'static>(
    title: &str,
    size: [f32; 2],
    create: impl FnOnce(&egui::Context) -> A + 'static,
) -> Result<()> {
    let create = std::rc::Rc::new(std::cell::RefCell::new(Some(create)));
    let mut result = Ok(());
    for renderer in [eframe::Renderer::Glow, eframe::Renderer::Wgpu] {
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size(size)
                .with_min_inner_size([820.0, 540.0])
                // Baslik cubugunu look::window_bar cizer.
                .with_decorations(false)
                .with_icon(look::window_icon()),
            renderer,
            ..Default::default()
        };
        let slot = create.clone();
        result = eframe::run_native(
            title,
            options,
            Box::new(move |cc| {
                look::install(&cc.egui_ctx);
                let f = slot.borrow_mut().take().expect("arayuz bir kez kurulur");
                Ok(Box::new(f(&cc.egui_ctx)))
            }),
        );
        // Uygulama kurulduysa pencere acilmistir; hata olsa da tekrar denenmez.
        if result.is_ok() || create.borrow().is_none() {
            break;
        }
    }
    if let Err(e) = result {
        // Konsol kapali oldugu icin hatayi pencere olarak goster.
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(title)
            .set_description(tr!(
                "Arayüz açılamadı. Ekran kartı sürücüsü kurulu değilse önce onu kurun.

{e}",
                "Could not open the window. If the graphics driver is not installed, install it first.

{e}"
            ))
            .show();
        return Err(anyhow!(tr!(
            "Arayuz acilamadi: {e}",
            "Could not open the window: {e}"
        )));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Source,
    Apps,
    System,
    Setup,
    Build,
    Usb,
}

/// Arka plandaki alt surecten gelen olaylar.
enum Event {
    Editions(Result<Vec<ImageEntry>, String>),
    Updates(Result<UpdateList, String>),
    Log(String),
    Finished(bool),
    /// GitHub'daki daha yeni cwb surumu.
    NewVersion(selfupdate::Release),
    /// Guncelleme indirilip kuruldu (`Ok`: program kapanmali).
    SelfUpdated(Result<(), String>),
    /// Takili USB bellekler.
    /// (tum diskler mi, sonuc)
    Disks(bool, Result<Vec<usb::Disk>, String>),
}

/// cwb'nin kendi guncellemesinin durumu.
#[derive(PartialEq)]
enum SelfUpdate {
    None,
    Offer(selfupdate::Release),
    Installing(selfupdate::Release),
    /// Kullanici bu oturum icin kapatti.
    Dismissed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Idle,
    ReadingIso,
    FindingUpdates,
    Building,
    /// ISO USB bellege yaziliyor.
    WritingUsb,
}

/// Arayuzde duzenlenen ayarlar (metin kutulari String ister).
struct Form {
    iso_in: String,
    out_iso: String,
    work_dir: String,
    edition_index: Option<u32>,
    /// Imajdan KALDIRILACAK uygulamalar (arayuzde anahtar kapali).
    removed: BTreeSet<String>,
    /// Kapatilacak sistem ve gizlilik ogeleri (arayuzde anahtar kapali).
    privacy: BTreeSet<String>,
    /// Bunlardan kapatmakla kalmayip silinecek olanlar.
    purge: BTreeSet<String>,
    updates_dir: String,
    /// CarlUI'yi ekle; `carlui_setup` bossa son surum indirilir.
    carlui: bool,
    carlui_setup: String,
    carlui_wallpaper: bool,
    power_plan: bool,
    islc: bool,
    startup_cleanup: bool,
    powershell7: bool,
    runtimes: bool,
    drivers: bool,
    tools: bool,
    cleanup: bool,
    recompress: bool,
    unattend: bool,
    bypass_hw: bool,
    bypass_msa: bool,
    user: String,
    password: String,
    locale: String,
    /// Klavye ve bolge; yoksa Windows diliyle ayni.
    region: Option<String>,
    label: String,
}

impl Form {
    fn new(apps: &Catalog, privacy: &Catalog) -> Self {
        Form {
            iso_in: String::new(),
            out_iso: String::new(),
            work_dir: r"C:\cwb-work".into(),
            edition_index: None,
            removed: preset(apps, "recommended"),
            privacy: preset(privacy, "recommended"),
            purge: BTreeSet::new(),
            updates_dir: String::new(),
            carlui: true,
            carlui_setup: String::new(),
            carlui_wallpaper: false,
            power_plan: false,
            islc: false,
            startup_cleanup: false,
            powershell7: false,
            runtimes: false,
            drivers: false,
            tools: false,
            cleanup: true,
            recompress: true,
            // CarlUI otomatik kurulumla kurulur.
            unattend: true,
            bypass_hw: false,
            bypass_msa: false,
            user: String::new(),
            password: String::new(),
            // ISO okununca onun dili yazilir.
            locale: match Lang::of_windows() {
                Lang::Tr => "tr-TR",
                Lang::En => "en-US",
            }
            .into(),
            region: None,
            label: "CARL_WIN".into(),
        }
    }

    /// CarlUI Recommend ya da CarlUI Performance seceneginin tamamini uygular.
    fn use_carlui(&mut self, apps: &Catalog, privacy: &Catalog, performance: bool) {
        let id = carlui_id(performance);
        self.removed = preset(apps, id);
        self.privacy = preset(privacy, id);
        self.purge = preset_remove(privacy, id);
        self.power_plan = performance;
        self.islc = performance;
        self.startup_cleanup = performance;
        self.powershell7 = performance;
        self.runtimes = performance;
        self.drivers = performance;
        self.carlui = true;
        self.unattend = true;
    }

    /// Ilk acilista kurulan, bu yuzden otomatik kurulum isteyen secenekler.
    fn first_logon(&self) -> [bool; 7] {
        [
            self.carlui,
            self.power_plan,
            self.islc,
            self.startup_cleanup,
            self.powershell7,
            self.runtimes,
            self.drivers,
        ]
    }

    fn needs_unattend(&self) -> Option<&'static str> {
        (!self.unattend && self.first_logon().contains(&true)).then(|| {
            t(
                "CarlUI, performans seçenekleri, programlar ve sürücüler otomatik kurulum ayarlarıyla kurulur. Kurulum sayfasında bu ayarları açın ya da o seçeneklerin hepsini kapatın.",
                "CarlUI, the performance options, programs and drivers are installed through the automatic setup options. On the Setup page, turn those on or turn all of these options off.",
            )
        })
    }

    fn edition<'a>(&self, editions: &'a [ImageEntry]) -> Option<&'a ImageEntry> {
        editions
            .iter()
            .find(|e| Some(e.index) == self.edition_index)
    }

    /// Otomatik kurulumun dili secili surumde bulunmali. Yazili olan varsa kalir.
    fn use_language(&mut self, editions: &[ImageEntry]) {
        let Some(entry) = self.edition(editions) else {
            return;
        };
        if entry.languages().contains(&self.locale) {
            return;
        }
        if let Some(l) = &entry.language {
            self.locale = l.clone();
        }
    }

    fn is_carlui(&self, apps: &Catalog, privacy: &Catalog, performance: bool) -> bool {
        let id = carlui_id(performance);
        self.removed == preset(apps, id)
            && self.privacy == preset(privacy, id)
            && self.purge == preset_remove(privacy, id)
            && self.unattend
            // CarlUI ikisinde de var, kalanlar yalnizca Performance'ta.
            && self.carlui
            && (!performance || !self.first_logon().contains(&false))
    }

    fn to_config(&self) -> BuildConfig {
        let user = self.user.trim();
        BuildConfig {
            iso_in: self.iso_in.trim().into(),
            out_iso: self.out_iso.trim().into(),
            work_dir: self.work_dir.trim().into(),
            edition_index: self.edition_index.unwrap_or(1),
            // Yeniden sikistirma ve autounattend tek edition varsayar.
            keep_single_edition: true,
            remove_apps: self.removed.iter().cloned().collect(),
            apps_preset: None,
            telemetry: self.privacy.iter().cloned().collect(),
            telemetry_preset: None,
            purge: self.purge.iter().cloned().collect(),
            // Arayuz guncellemeyi Kaynak sayfasinda ayri bir adimda ekler.
            latest_update: false,
            update_kb: None,
            updates_dir: opt_path(&self.updates_dir),
            carlui: self.carlui,
            carlui_setup: opt_path(&self.carlui_setup).filter(|_| self.carlui),
            carlui_wallpaper: self.carlui_wallpaper,
            power_plan: self.power_plan,
            islc: self.islc,
            startup_cleanup: self.startup_cleanup,
            powershell7: self.powershell7,
            runtimes: self.runtimes,
            drivers: self.drivers,
            tools: self.tools,
            cleanup_resetbase: self.cleanup,
            recompress: self.recompress.then(|| "max".to_string()),
            label: self.label.trim().to_string(),
            unattend: UnattendCfg {
                enabled: self.unattend,
                bypass_hw_check: self.bypass_hw,
                bypass_microsoft_account: self.bypass_msa,
                local_account: (!user.is_empty()).then(|| LocalAccountCfg {
                    name: user.to_string(),
                    password: self.password.clone(),
                }),
                locale: self.locale.trim().to_string(),
                region: self.region.clone(),
            },
        }
    }

    fn from_config(cfg: BuildConfig, apps: &Catalog, privacy: &Catalog) -> Self {
        let show = |p: Option<PathBuf>| p.map(|p| p.display().to_string()).unwrap_or_default();
        let (user, password) = cfg
            .unattend
            .local_account
            .map(|a| (a.name, a.password))
            .unwrap_or_default();
        Form {
            iso_in: cfg.iso_in.display().to_string(),
            out_iso: cfg.out_iso.display().to_string(),
            work_dir: cfg.work_dir.display().to_string(),
            edition_index: Some(cfg.edition_index),
            removed: crate::resolve_ids(apps, &cfg.remove_apps, &cfg.apps_preset)
                .into_iter()
                .collect(),
            privacy: crate::resolve_ids(privacy, &cfg.telemetry, &cfg.telemetry_preset)
                .into_iter()
                .chain(cfg.purge.iter().cloned())
                .collect(),
            purge: crate::preset_remove(privacy, &cfg.telemetry_preset)
                .into_iter()
                .chain(cfg.purge)
                .collect(),
            updates_dir: show(cfg.updates_dir),
            carlui: cfg.carlui || cfg.carlui_setup.is_some(),
            carlui_setup: show(cfg.carlui_setup),
            carlui_wallpaper: cfg.carlui_wallpaper,
            power_plan: cfg.power_plan,
            islc: cfg.islc,
            startup_cleanup: cfg.startup_cleanup,
            powershell7: cfg.powershell7,
            runtimes: cfg.runtimes,
            drivers: cfg.drivers,
            tools: cfg.tools,
            cleanup: cfg.cleanup_resetbase,
            recompress: cfg.recompress.is_some(),
            unattend: cfg.unattend.enabled,
            bypass_hw: cfg.unattend.bypass_hw_check,
            bypass_msa: cfg.unattend.bypass_microsoft_account,
            user,
            password,
            locale: cfg.unattend.locale,
            region: cfg.unattend.region,
            label: cfg.label,
        }
    }

    /// Derlemeye engel olan ilk eksigi dondurur.
    fn problem(&self) -> Option<&'static str> {
        if self.iso_in.trim().is_empty() {
            Some(t(
                "Önce Kaynak sekmesinden bir Windows ISO'su seçin.",
                "First choose a Windows ISO on the Source tab.",
            ))
        } else if self.edition_index.is_none() {
            Some(t(
                "Kaynak sekmesinden ISO'yu okutup bir sürüm (Home, Pro...) seçin.",
                "On the Source tab, read the ISO and pick an edition (Home, Pro...).",
            ))
        } else if self.out_iso.trim().is_empty() {
            Some(t(
                "Kaynak sekmesinden yeni ISO'nun kaydedileceği yeri seçin.",
                "On the Source tab, choose where to save the new ISO.",
            ))
        } else if self.work_dir.trim().is_empty() {
            Some(t(
                "Kaynak sekmesinden bir çalışma klasörü seçin.",
                "On the Source tab, choose a working folder.",
            ))
        } else {
            self.needs_unattend()
        }
    }
}

/// Baslamadan once onay bekleyen is.
enum Pending {
    Build,
    Update(Offer),
    /// Bu bellek silinip ISO yazilacak.
    Usb(usb::Disk),
}

/// "USB'ye yaz" sayfasinin durumu.
#[derive(Default)]
struct UsbForm {
    iso: String,
    /// Takili bellekler; `None`: henuz okunmadi.
    disks: Option<Result<Vec<usb::Disk>, String>>,
    loading: bool,
    /// Secili diskin numarasi.
    pick: Option<u32>,
    opt: usb::Options,
    /// USB sabit diskleri de listele.
    all: bool,
    /// Ayarlar acik.
    settings: bool,
    /// Gunlukteki satirlar USB yazimina ait.
    owns_log: bool,
}

struct App {
    apps: Catalog,
    privacy: Catalog,
    form: Form,
    editions: Vec<ImageEntry>,
    /// ISO'ya uygun guncellemeler; `None`: henuz aranmadi.
    updates: Option<Result<UpdateList, String>>,
    /// Listede secili guncelleme.
    update_pick: usize,
    /// Eklenmekte olan guncelleme ve olusacak ISO; bitince kaynak bu olur.
    updating: Option<(Offer, PathBuf)>,
    /// Su anki kaynak ISO'ya bu oturumda eklenen guncelleme.
    updated: Option<Offer>,
    tab: Tab,
    search: String,
    elevated: bool,
    job: Job,
    log: Vec<String>,
    /// (basarili mi, mesaj)
    status: Option<(bool, String)>,
    /// Son uygulanan hazir secenek: `Some(true)` Performance, `Some(false)` Recommend.
    carlui: Option<bool>,
    /// Olustur sayfasinda ozet yerine gunluk gorunsun.
    show_log: bool,
    confirm: Option<Pending>,
    /// Onay penceresindeki lisans kutusu; pencere her acildiginda bos baslar.
    accepted: bool,
    self_update: SelfUpdate,
    usb: UsbForm,
    tx: Sender<Event>,
    rx: Receiver<Event>,
}

impl App {
    fn new() -> Result<Self> {
        let (apps, privacy) = load_catalogs()?;
        let (tx, rx) = channel();
        Ok(App {
            form: Form::new(&apps, &privacy),
            apps,
            privacy,
            editions: Vec::new(),
            updates: None,
            update_pick: 0,
            updating: None,
            updated: None,
            tab: Tab::Source,
            search: String::new(),
            elevated: util::is_elevated(),
            job: Job::Idle,
            log: Vec::new(),
            status: None,
            carlui: None,
            show_log: false,
            confirm: None,
            accepted: false,
            self_update: SelfUpdate::None,
            usb: UsbForm::default(),
            tx,
            rx,
        })
    }

    /// Acilista GitHub'daki son surume bir kez bakar.
    fn check_self_update(&self, ctx: &egui::Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(release) = selfupdate::check() {
                let _ = tx.send(Event::NewVersion(release));
                ctx.request_repaint();
            }
        });
    }

    fn start_self_update(&mut self, ctx: &egui::Context) {
        let SelfUpdate::Offer(release) = std::mem::replace(&mut self.self_update, SelfUpdate::None)
        else {
            return;
        };
        self.status = None;
        self.self_update = SelfUpdate::Installing(release.clone());
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = selfupdate::install(&release).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::SelfUpdated(result));
            ctx.request_repaint();
        });
    }

    /// Ustteki "yeni surum var" bildirimi.
    fn self_update_bar(&mut self, ctx: &egui::Context) {
        let (release, busy) = match &self.self_update {
            SelfUpdate::Offer(r) => (r, false),
            SelfUpdate::Installing(r) => (r, true),
            _ => return,
        };
        let version = release.version.clone();
        let notes = release.notes_url();
        let idle = self.job == Job::Idle;
        let (mut update, mut close) = (false, false);
        egui::TopBottomPanel::top("self-update")
            .show_separator_line(false)
            .frame(page_frame(8))
            .show(ctx, |ui| {
                ui.set_max_width(look::WIDTH_MAX);
                let text = if busy {
                    tr!(
                        "cwb {version} indiriliyor ve kuruluyor…",
                        "Downloading and installing cwb {version}…"
                    )
                } else {
                    tr!(
                        "Yeni sürüm hazır: cwb {version}",
                        "A new version is ready: cwb {version}"
                    )
                };
                look::notice(ui, icon::DOWNLOAD, look::ACCENT, &text, |ui| {
                    if busy {
                        ui.spinner();
                        return;
                    }
                    close = ui
                        .add(look::button(icon::CLOSE, t("Sonra", "Later")))
                        .clicked();
                    update = ui
                        .add_enabled(
                            idle,
                            look::button(icon::DOWNLOAD, t("Güncelle", "Update")),
                        )
                        .on_disabled_hover_text(t(
                            "İşlem bitince güncelleyebilirsiniz.",
                            "You can update when the process finishes.",
                        ))
                        .clicked();
                    look::info(
                        ui,
                        t("Güncelleme", "Update"),
                        t(
                            "Güncelle'ye basınca yeni sürüm GitHub'dan indirilir ve GitHub'daki SHA-256 özetiyle doğrulanır. \
                             Kurulu cwb'de kurucu sessizce çalışır, Windows yönetici izni sorar. \
                             Taşınabilir cwb'de exe ve kataloglar yerinde değişir. \
                             cwb kapanır ve yeni sürüm kendiliğinden açılır. Seçimleriniz taşınmaz, \
                             gerekiyorsa önce profili kaydedin. \
                             cwb güncellemeye her açılışta bir kez bakar.",
                            "When you press Update, the new version is downloaded from GitHub and checked against the SHA-256 hash on GitHub. \
                             An installed cwb runs its installer silently, and Windows asks for administrator permission. \
                             A portable cwb replaces its exe and catalogs in place. \
                             cwb closes and the new version opens by itself. Your choices are not carried over, \
                             so save a profile first if you need them. \
                             cwb looks for updates once each time it opens.",
                        ),
                    );
                    ui.hyperlink_to(t("Neler yeni?", "What's new?"), &notes);
                });
            });
        if update {
            self.start_self_update(ctx);
        } else if close {
            self.self_update = SelfUpdate::Dismissed;
        }
    }

    fn switch_language(&mut self, lang: Lang) {
        lang::choose(lang);
        // Eski dildeki mesaj kalmasin; katalog metinleri yuklenirken secilir.
        self.status = None;
        match load_catalogs() {
            Ok((apps, privacy)) => {
                self.apps = apps;
                self.privacy = privacy;
                self.search.clear();
                if matches!(self.updates, Some(Err(_))) {
                    self.updates = None;
                }
            }
            Err(e) => self.status = Some((false, format!("{e:#}"))),
        }
    }

    fn set_result(&mut self, result: Result<String>) {
        self.status = Some(match result {
            Ok(m) => (true, m),
            Err(e) => (false, format!("{e:#}")),
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::NewVersion(release) => {
                    if self.self_update == SelfUpdate::None {
                        self.self_update = SelfUpdate::Offer(release);
                    }
                }
                Event::SelfUpdated(Ok(())) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Event::SelfUpdated(Err(e)) => {
                    if let SelfUpdate::Installing(r) =
                        std::mem::replace(&mut self.self_update, SelfUpdate::None)
                    {
                        self.self_update = SelfUpdate::Offer(r);
                    }
                    self.status = Some((false, e));
                }
                Event::Editions(Ok(list)) => {
                    self.job = Job::Idle;
                    let keep = self
                        .form
                        .edition_index
                        .filter(|i| list.iter().any(|e| e.index == *i));
                    self.form.edition_index = keep.or(list.first().map(|e| e.index));
                    self.form.use_language(&list);
                    let message = match &self.updated {
                        Some(o) => tr!(
                            "{} eklendi ve yeni ISO okundu. Diğer sayfalara geçebilirsiniz.",
                            "{} was added and the new ISO was read. You can go on to the other pages.",
                            o.kb
                        ),
                        None => tr!(
                            "ISO okundu: {} sürüm var.",
                            "ISO read. Editions found: {}.",
                            list.len()
                        ),
                    };
                    self.status = Some((true, message));
                    self.editions = list;
                    self.find_updates(ctx);
                }
                Event::Updates(mut result) => {
                    self.job = Job::Idle;
                    self.update_pick = 0;
                    // Windows 11 23H2 ve oncesinde katalog surumu yazmaz; az once
                    // eklenen guncelleme yeniden onerilmesin.
                    if let (Ok(list), Some(done)) = (&mut result, &self.updated) {
                        list.offers.retain(|o| o.date > done.date);
                    }
                    self.updates = Some(result);
                }
                Event::Editions(Err(e)) => {
                    self.job = Job::Idle;
                    self.status = Some((
                        false,
                        tr!("ISO okunamadı: {e}", "Could not read the ISO: {e}"),
                    ));
                }
                Event::Log(line) => {
                    if self.log.len() >= MAX_LOG_LINES {
                        self.log.drain(..MAX_LOG_LINES / 5);
                    }
                    self.log.push(line);
                }
                Event::Disks(all, result) => {
                    self.usb.loading = false;
                    if all != self.usb.all {
                        // Liste yuklenirken "tum diskler" degisti; eskisini atla.
                        self.load_disks(ctx);
                        continue;
                    }
                    if let Ok(list) = &result {
                        let still = |n: u32| list.iter().any(|d| d.number == n);
                        self.usb.pick = self.usb.pick.filter(|n| still(*n));
                        if list.len() == 1 && self.usb.pick.is_none() {
                            self.usb.pick = Some(list[0].number);
                        }
                    }
                    self.usb.disks = Some(result);
                }
                Event::Finished(ok) => {
                    let was = std::mem::replace(&mut self.job, Job::Idle);
                    if was == Job::WritingUsb {
                        // Surucu harfi ve etiketi degisti.
                        self.load_disks(ctx);
                    } else if ok && self.updating.is_none() {
                        let out = self.form.out_iso.trim();
                        if Path::new(out).is_file() {
                            self.usb.iso = out.to_string();
                        }
                    }
                    if let Some((offer, iso)) = self.updating.take().filter(|_| ok) {
                        self.form.iso_in = iso.display().to_string();
                        // Guncellenen ISO'da tek surum var.
                        self.form.edition_index = Some(1);
                        self.tab = Tab::Source;
                        self.updated = Some(offer);
                        self.read_iso(ctx);
                        continue;
                    }
                    self.status = Some(if ok {
                        (
                            true,
                            t(
                                "İşlem bitti. Özet günlüğün sonunda.",
                                "Finished. The summary is at the end of the log.",
                            )
                            .into(),
                        )
                    } else {
                        (
                            false,
                            t(
                                "İşlem başarısız oldu. Nedeni günlüğün sonunda.",
                                "The process failed. The reason is at the end of the log.",
                            )
                            .into(),
                        )
                    });
                }
            }
        }
    }

    fn read_iso(&mut self, ctx: &egui::Context) {
        self.job = Job::ReadingIso;
        self.status = None;
        self.editions.clear();
        self.updates = None;
        let iso = self.form.iso_in.trim().to_string();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = read_editions(&iso).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::Editions(result));
            ctx.request_repaint();
        });
    }

    /// Kaynak ISO degisti: eskisinden okunanlari siler.
    fn forget_iso(&mut self) {
        self.editions.clear();
        self.updates = None;
        self.updated = None;
    }

    fn find_updates(&mut self, ctx: &egui::Context) {
        self.job = Job::FindingUpdates;
        self.updates = None;
        let iso = self.form.iso_in.trim().to_string();
        let index = self.form.edition_index.unwrap_or(1);
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = read_updates(&iso, index).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::Updates(result));
            ctx.request_repaint();
        });
    }

    /// Yalnizca guncellemeyi ekleyip yeni bir ISO uretir. Secilen kaldirmalar
    /// bu ISO okunduktan sonra, asil olusturmada uygulanir.
    fn start_update(&mut self, ctx: &egui::Context, offer: Offer) {
        let out = updated_iso_path(Path::new(self.form.iso_in.trim()), &offer.kb);
        let cfg = update_config(&self.form, &offer.kb, &out);
        self.run_config(ctx, &cfg, false);
        if self.job == Job::Building {
            self.updating = Some((offer, out));
            // Ilerleme gunlukte gorunur.
            self.tab = Tab::Build;
        }
    }

    fn start_build(&mut self, ctx: &egui::Context, dry_run: bool) {
        self.run_config(ctx, &self.form.to_config(), dry_run);
    }

    fn load_disks(&mut self, ctx: &egui::Context) {
        if self.usb.loading {
            return;
        }
        self.usb.loading = true;
        let all = self.usb.all;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = usb::list(all).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::Disks(all, result));
            ctx.request_repaint();
        });
    }

    fn start_usb(&mut self, ctx: &egui::Context, disk: usb::Disk) {
        self.log.clear();
        self.status = None;
        self.usb.owns_log = true;
        let opt = &self.usb.opt;
        let result = self_command().and_then(|mut cmd| {
            cmd.arg("usb-write")
                .args(["--disk", &disk.number.to_string()])
                .args(["--size", &disk.size.to_string()])
                .arg("--iso")
                .arg(self.usb.iso.trim())
                .args(["--label", &opt.clean_label(), "--yes"]);
            for (on, flag) in [
                (opt.gpt, "--gpt"),
                (opt.ntfs, "--ntfs"),
                (opt.full_format, "--full-format"),
            ] {
                if on {
                    cmd.arg(flag);
                }
            }
            self.watch(ctx, cmd, None)
        });
        match result {
            Ok(()) => self.job = Job::WritingUsb,
            Err(e) => self.status = Some((false, format!("{e:#}"))),
        }
    }

    fn run_config(&mut self, ctx: &egui::Context, cfg: &BuildConfig, dry_run: bool) {
        self.log.clear();
        self.usb.owns_log = false;
        self.show_log = true;
        self.status = None;
        match self.spawn_build(ctx, cfg, dry_run) {
            Ok(()) => self.job = Job::Building,
            Err(e) => self.status = Some((false, format!("{e:#}"))),
        }
    }

    fn spawn_build(&self, ctx: &egui::Context, cfg: &BuildConfig, dry_run: bool) -> Result<()> {
        util::ensure_dir(&cfg.work_dir)?;
        let cfg_path = cfg.work_dir.join("cwb-arayuz.json");
        cfg.save(&cfg_path)?;

        let mut cmd = self_command()?;
        cmd.arg("build").arg("--config").arg(&cfg_path);
        // Arayuz gercek islemi yalnizca onay penceresinden baslatir.
        cmd.arg(if dry_run {
            "--dry-run"
        } else {
            "--accept-licenses"
        });
        // Dosyada yerel hesap parolasi olabilir; geride birakma.
        self.watch(ctx, cmd, Some(cfg_path))
    }

    /// Alt sureci baslatir, ciktisini gunluge aktarir, bitince `Finished` gonderir.
    /// `cleanup`: is bitince (ya da baslayamazsa) silinecek dosya.
    fn watch(&self, ctx: &egui::Context, mut cmd: Command, cleanup: Option<PathBuf>) -> Result<()> {
        let spawned = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
        let remove = move || {
            if let Some(p) = &cleanup {
                let _ = std::fs::remove_file(p);
            }
        };
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                remove();
                return Err(e).context(t("İşlem başlatılamadı", "Could not start the process"));
            }
        };
        let out = child.stdout.take().map(|s| self.forward(s, ctx));
        let err = child.stderr.take().map(|s| self.forward(s, ctx));
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let ok = child.wait().map(|s| s.success()).unwrap_or(false);
            for reader in [out, err].into_iter().flatten() {
                let _ = reader.join();
            }
            remove();
            let _ = tx.send(Event::Finished(ok));
            ctx.request_repaint();
        });
        Ok(())
    }

    /// Alt surecin bir ciktisini satir satir gunluge aktarir.
    fn forward(
        &self,
        stream: impl Read + Send + 'static,
        ctx: &egui::Context,
    ) -> std::thread::JoinHandle<()> {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stream);
            let mut buf = Vec::new();
            while matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
                // DISM ilerleme cubugunu '\r' ile yeniler; son halini al.
                let text = crate::util::decode(&buf);
                let line = text
                    .trim_end()
                    .rsplit('\r')
                    .next()
                    .unwrap_or("")
                    .to_string();
                buf.clear();
                if !line.trim().is_empty() {
                    let _ = tx.send(Event::Log(line));
                    ctx.request_repaint();
                }
            }
        })
    }

    fn save_profile(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(t("Profil", "Profile"), &["json"])
            .set_file_name(t("carl-profil.json", "carl-profile.json"))
            .save_file()
        else {
            return;
        };
        let result = self
            .form
            .to_config()
            .save(&path)
            .map(|_| tr!("Profil kaydedildi: {}", "Profile saved: {}", path.display()));
        self.set_result(result);
    }

    fn load_profile(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(t("Profil", "Profile"), &["json"])
            .pick_file()
        else {
            return;
        };
        let result = BuildConfig::from_file(&path).map(|cfg| {
            self.form = Form::from_config(cfg, &self.apps, &self.privacy);
            self.carlui = None;
            self.forget_iso();
            tr!("Profil yüklendi: {}", "Profile loaded: {}", path.display())
        });
        self.set_result(result);
    }

    // ---- Yonetici ----

    /// Yonetici olarak yeniden acar; o ana kadarki secimler yeni pencereye gecer.
    fn elevate(&mut self, ctx: &egui::Context) {
        let path = std::env::temp_dir().join(format!("cwb-{}.json", std::process::id()));
        let result = self.form.to_config().save(&path).and_then(|()| {
            util::relaunch_elevated(&format!(
                "gui --lang {} --handover \"{}\"",
                lang::current().code(),
                path.display()
            ))
        });
        match result {
            // Dosyayi yeni pencere okuyup siler.
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                self.status = Some((false, format!("{e:#}")));
            }
        }
    }

    fn take_over(&mut self, path: &Path, ctx: &egui::Context) {
        let cfg = BuildConfig::from_file(path);
        let _ = std::fs::remove_file(path);
        match cfg {
            Ok(cfg) => {
                self.form = Form::from_config(cfg, &self.apps, &self.privacy);
                if self.form.iso_in.is_empty() {
                    self.form.edition_index = None;
                } else if self.elevated {
                    self.read_iso(ctx);
                }
            }
            Err(e) => {
                self.status = Some((
                    false,
                    tr!(
                        "Seçimler taşınamadı: {e:#}",
                        "Could not carry over your choices: {e:#}"
                    ),
                ))
            }
        }
    }

    fn admin_notice(&mut self, ui: &mut egui::Ui) {
        if self.elevated {
            return;
        }
        let mut clicked = false;
        look::notice(
            ui,
            icon::SHIELD,
            look::ORANGE,
            t(
                "ISO okumak, oluşturmak ve USB'ye yazmak için yönetici izni gerekir.",
                "Reading, building and writing an ISO to USB requires administrator rights.",
            ),
            |ui| {
                clicked = ui
                    .button(t("Yönetici olarak aç", "Reopen as administrator"))
                    .clicked()
            },
        );
        ui.add_space(4.0);
        if clicked {
            self.elevate(ui.ctx());
        }
    }

    // ---- Sekmeler ----

    fn source_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            t("Kaynak", "Source"),
            t(
                "Microsoft'tan indirdiğiniz ISO'yu seçin. Orijinal dosya değiştirilmez.",
                "Choose the ISO you downloaded from Microsoft. The original file is not changed.",
            ),
        );
        self.admin_notice(ui);

        look::section(ui, t("Windows ISO'su", "Windows ISO"));
        let mut read = false;
        look::card(ui, |ui| {
            let before = self.form.iso_in.clone();
            let picked = path_row(
                ui,
                &mut self.form.iso_in,
                t("Örnek: D:\\Win11.iso", "Example: D:\\Win11.iso"),
                || {
                    rfd::FileDialog::new()
                        .add_filter("ISO", &["iso"])
                        .pick_file()
                },
            );
            if picked || self.form.iso_in != before {
                self.forget_iso();
                self.form.edition_index = None;
            }
            if picked {
                if self.form.out_iso.trim().is_empty() {
                    let out = Path::new(&self.form.iso_in).with_file_name("CarlWindows.iso");
                    self.form.out_iso = out.display().to_string();
                }
                read = self.elevated;
            }
        });

        look::section_info(
            ui,
            t("Windows sürümü", "Windows edition"),
            t(
                "Yeni ISO'da yalnızca seçtiğiniz sürüm bulunur.",
                "The new ISO contains only the edition you pick.",
            ),
        );
        if self.editions.is_empty() {
            look::card(ui, |ui| {
                ui.horizontal(|ui| {
                    if self.job == Job::ReadingIso {
                        ui.spinner();
                        ui.label(t("ISO okunuyor...", "Reading the ISO..."));
                        return;
                    }
                    let can_read = self.elevated && !self.form.iso_in.trim().is_empty();
                    read |= ui
                        .add_enabled(
                            can_read,
                            look::button(icon::REFRESH, t("ISO'yu oku", "Read ISO")),
                        )
                        .on_disabled_hover_text(t(
                            "ISO seçili olmalı ve program yönetici olarak açılmalı.",
                            "Choose an ISO and run the program as administrator.",
                        ))
                        .clicked();
                    match self.form.edition_index {
                        Some(i) => look::dim(
                            ui,
                            &tr!(
                                "Profildeki sürüm: {i} numara.",
                                "Edition in the profile: number {i}."
                            ),
                        ),
                        None => look::dim(
                            ui,
                            t(
                                "Sürümler (Home, Pro...) burada listelenir.",
                                "Editions (Home, Pro...) are listed here.",
                            ),
                        ),
                    }
                });
            });
        } else {
            // Surumleri ayri dillerde olan ISO'da dil de adin yaninda yazar.
            let first = &self.editions[0].language;
            let mixed = self.editions.iter().any(|e| e.language != *first);
            let list: Vec<_> = self
                .editions
                .iter()
                .map(|e| {
                    let name = e.name.as_deref().or(e.description.as_deref());
                    let name = name.unwrap_or(t("(adsız)", "(unnamed)"));
                    let name = match &e.language {
                        Some(l) if mixed => format!("{name} - {}", locales::name(l)),
                        _ => name.to_string(),
                    };
                    let on = self.form.edition_index == Some(e.index);
                    look::Tile {
                        radio: true,
                        ..look::Tile::switch(&name, "", on)
                    }
                })
                .collect();
            if let Some(i) = look::tiles(ui, &list) {
                self.form.edition_index = Some(self.editions[i].index);
                self.form.use_language(&self.editions);
            }
        }
        if read {
            self.read_iso(ui.ctx());
        }
        if !self.editions.is_empty() {
            self.update_section(ui);
        }

        look::section(
            ui,
            t(
                "Yeni ISO nereye kaydedilsin?",
                "Where should the new ISO be saved?",
            ),
        );
        look::card(ui, |ui| {
            path_row(
                ui,
                &mut self.form.out_iso,
                t("Örnek: D:\\CarlWindows.iso", "Example: D:\\CarlWindows.iso"),
                || {
                    rfd::FileDialog::new()
                        .add_filter("ISO", &["iso"])
                        .set_file_name("CarlWindows.iso")
                        .save_file()
                },
            );
        });

        look::section_info(
            ui,
            t("Çalışma klasörü", "Working folder"),
            t(
                "Geçici dosyalar için 30-40 GB boş alan gerekir.",
                "Temporary files need 30-40 GB of free space.",
            ),
        );
        look::card(ui, |ui| {
            path_row(ui, &mut self.form.work_dir, "", || {
                // Secilen klasorun icine ayri bir klasor: kullanicinin dosyalarina karismasin.
                rfd::FileDialog::new()
                    .pick_folder()
                    .map(|p| p.join("cwb-work"))
            });
        });
    }

    fn update_section(&mut self, ui: &mut egui::Ui) {
        look::section_info(
            ui,
            t("Windows güncellemesi", "Windows update"),
            t(
                "İsteğe bağlıdır. En yeni güncelleme öncekileri de içerir. Güncel ISO, orijinalin yanına ayrı bir dosya olarak kaydedilir ve otomatik okunur; uygulama ve telemetri seçimleriniz ondan sonra uygulanır. ISO'yu güncelleyecekseniz önce güncellemeyi ekleyin, diğer değişiklikleri güncellenmiş ISO üzerinde yapın; sonuç daha temiz olur.",
                "Optional. The newest update includes the earlier ones. The updated ISO is saved as a separate file next to the original and read automatically; your app and telemetry choices are applied after that. If you want to update the ISO, add the update first and make your other changes on the updated ISO; this gives a cleaner result.",
            ),
        );
        if self.job == Job::FindingUpdates {
            look::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t(
                        "Bu ISO'ya uygun güncellemeler aranıyor...",
                        "Looking for updates for this ISO...",
                    ));
                });
            });
            return;
        }
        let mut search = false;
        let mut add = None;
        match &self.updates {
            None => {
                let find = look::button(icon::SEARCH, t("Güncellemeleri ara", "Find updates"));
                search = look::card(ui, |ui| ui.add(find).clicked());
            }
            Some(Err(e)) => {
                let text = tr!("Güncelleme bulunamadı. {e}", "No update found. {e}");
                look::notice(ui, icon::WARNING, look::ORANGE, &text, |ui| {
                    let again = look::button(icon::REFRESH, t("Yeniden dene", "Try again"));
                    search = ui.add(again).clicked();
                });
            }
            Some(Ok(list)) if list.offers.is_empty() => {
                let text = tr!(
                    "Bu ISO güncel: {}",
                    "This ISO is up to date: {}",
                    list.version
                );
                look::notice(ui, icon::CHECK, look::GREEN, &text, |_| {});
            }
            Some(Ok(list)) => {
                look::dim(
                    ui,
                    &tr!("ISO'daki sürüm: {}", "Version in the ISO: {}", list.version),
                );
                let tiles: Vec<_> = list
                    .offers
                    .iter()
                    .enumerate()
                    .map(|(i, o)| look::Tile {
                        radio: true,
                        ..look::Tile::switch(&offer_name(o), "", i == self.update_pick)
                    })
                    .collect();
                if let Some(i) = look::tiles(ui, &tiles) {
                    self.update_pick = i;
                }
                let text = t("İndir ve ISO'ya ekle", "Download and add to ISO");
                let ready = !self.form.work_dir.trim().is_empty();
                if ui
                    .add_enabled(ready, look::primary(icon::DOWNLOAD, text))
                    .on_disabled_hover_text(t(
                        "Önce aşağıdan bir çalışma klasörü seçin.",
                        "First choose a working folder below.",
                    ))
                    .clicked()
                {
                    add = list.offers.get(self.update_pick).cloned();
                }
            }
        }
        if search {
            self.find_updates(ui.ctx());
        }
        if let Some(offer) = add {
            self.ask(Pending::Update(offer));
        }
    }

    /// Uygulamalar ve Sistem sayfalarini birlikte dolduran iki hazir secenek.
    fn carlui_presets(&mut self, ui: &mut egui::Ui) {
        look::section_info(
            ui,
            t("Hazır seçenekler", "Presets"),
            t(
                "Recommend: listedeki bütün uygulamalar kaldırılır, Windows Update ve telemetrinin tamamı kapatılır, Defender açık kalır.
Performance: listedeki uygulamalar kaldırılır; WordPad, Paint, Windows Media Player ve PowerShell ISE kalır. Windows Update, Defender, Güvenlik Merkezi, OneDrive ve telemetri kapatılır; Update'i başlatan servislerle görevler, OneDrive'ın kurulum dosyası ve telemetri programları silinir. Ayrıca Windows Update kilitlenir; SmartScreen, bellek bütünlüğü, hazırda bekletme, arama dizini, konum, Xbox ve az kullanılan servisler kapatılır, gereksiz servisler geri alınamayacak şekilde silinir, kalan servisler daha az bellek için gruplanır, GPU zamanlaması açılır, oyun ve klavye ayarları uygulanır. CarlUI - Performance güç planı, ISLC, açılış temizliği, PowerShell 7, Visual C++ ve DirectX, eksik sürücülerin kurulumu eklenir.
İkisinde de Edge ve Microsoft Store kaldırılır ve CarlUI'nin son sürümü kurulur. Klasik Not Defteri ve Windows Fotoğraf Görüntüleyicisi kalır; resim, video, PDF ve Office dosyaları CarlUI uygulamalarıyla açılır. Yeni Windows'un masaüstüne CarlUI Tools, tarayıcı indirme dosyası ve Update ile Defender'ı geri açma dosyası konur.
Seçtikten sonra her şeyi bu sayfadan ve Sistem, Kurulum sayfalarından değiştirebilirsiniz.",
                "Recommend: all apps in the list are removed, Windows Update and all telemetry are turned off, Defender stays on.
Performance: the apps in the list are removed; WordPad, Paint, Windows Media Player and PowerShell ISE stay. Windows Update, Defender, Security Center, OneDrive and telemetry are turned off; the services and tasks that start updates, the OneDrive setup file and the telemetry programs are deleted. Windows Update is also locked; SmartScreen, memory integrity, hibernation, the search index, location, Xbox and rarely used services are turned off, unneeded services are deleted for good, the remaining ones are grouped to use less memory, GPU scheduling is turned on, and game and keyboard settings are applied. The CarlUI - Performance power plan, ISLC, startup cleanup, PowerShell 7, Visual C++ and DirectX, and installation of missing drivers are added.
Both remove Edge and the Microsoft Store and install the latest CarlUI. The classic Notepad and Windows Photo Viewer stay; images, videos, PDF and Office files open in the CarlUI apps. The desktop of the new Windows gets CarlUI Tools, a file for downloading a browser and one for turning Update and Defender back on.
After choosing one, you can change anything on this page and on the System and Setup pages.",
            ),
        );
        let exact = [false, true]
            .into_iter()
            .find(|p| self.form.is_carlui(&self.apps, &self.privacy, *p));
        // Sonradan degistirilen secenek de isaretli kalir.
        let now = exact.or(self.carlui);
        look::card(ui, |ui| {
            let names = ["CarlUI Recommend", "CarlUI Performance"];
            if let Some(i) = look::segments(ui, &names, now.map(usize::from), 170.0) {
                self.form.use_carlui(&self.apps, &self.privacy, i == 1);
                self.carlui = Some(i == 1);
            }
            if let (None, Some(p)) = (exact, now) {
                look::dim(
                    ui,
                    &tr!(
                        "{} uygulandı, sonra özelleştirildi. Yeniden tıklarsanız ilk haline döner.",
                        "{} was applied and then customized. Click it again to go back to the original.",
                        names[usize::from(p)]
                    ),
                );
            }
        });
    }

    /// Windows Update kapaliyken FACEIT oynayanlari uyarir.
    fn faceit_notice(&mut self, ui: &mut egui::Ui) {
        const UPDATE: &str = "sys.windowsupdate";
        if !self.form.privacy.contains(UPDATE) {
            return;
        }
        let mut keep = false;
        look::notice(
            ui,
            icon::INFO,
            look::ORANGE,
            t(
                "FACEIT ve benzeri, güncel bir işletim sistemi isteyen programlar için Update'in açık tutulması önerilir.",
                "For FACEIT and similar programs that need an up-to-date operating system, keeping Update on is recommended.",
            ),
            |ui| {
                keep = ui
                    .button(t("Update açık kalsın", "Leave Update on"))
                    .clicked();
                look::info(
                    ui,
                    "FACEIT",
                    t(
                        "Bu tür programlar güncel olmayan bir işletim sisteminde çalışmayabilir. Ancak güncellemeler, kapattığınız telemetriyi ve kaldırdığınız uygulamaları geri getirebilir.",
                        "Such programs may not run on an out-of-date operating system. Updates can, however, bring back telemetry you turned off and apps you removed.",
                    ),
                );
            },
        );
        if keep {
            self.form.privacy.remove(UPDATE);
            self.form.purge.remove(UPDATE);
        }
    }

    /// Secili (yoksa ilk) surumun adindan Windows 11 mi; ISO okunmadiysa `None`.
    fn target_win11(&self) -> Option<bool> {
        let e = self
            .form
            .edition(&self.editions)
            .or(self.editions.first())?;
        let name = e.name.as_deref().unwrap_or_default();
        if name.contains("Windows 11") {
            Some(true)
        } else if name.contains("Windows 10") {
            Some(false)
        } else {
            None
        }
    }

    fn apps_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            t("Uygulamalar", "Apps"),
            t(
                "Açık olanlar ISO'da kalır, kapattıklarınız kaldırılır.",
                "Apps that are on stay in the ISO. Apps you turn off are removed.",
            ),
        );
        self.carlui_presets(ui);
        self.faceit_notice(ui);
        look::section(ui, t("Tek tek seç", "Choose one by one"));
        let sets = [
            preset(&self.apps, "recommended"),
            BTreeSet::new(),
            selectable(&self.apps),
        ];
        let names = [
            t("Önerilen", "Recommended"),
            t("Hepsi kalsın", "Keep all"),
            t("Hepsini kaldır", "Remove all"),
        ];
        let now = sets.iter().position(|s| *s == self.form.removed);
        if let Some(i) = list_bar(ui, &names, now, &mut self.search) {
            self.form.removed = sets[i].clone();
        }
        let os = self.target_win11();
        count_line(
            ui,
            &self.apps,
            os,
            &self.form.removed,
            t("kaldırılacak", "to be removed"),
        );
        blocked_notice(ui, &self.apps);
        item_list(
            ui,
            &self.apps,
            os,
            &self.search,
            &mut self.form.removed,
            None,
        );
    }

    fn system_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            t("Sistem ve gizlilik", "System and privacy"),
            t("Bir Windows özelliğini kapatırsanız çalışmaz, Kaldır dosyalarını veya servisini de siler. \
             \"Açınca uygulanır\" yazanlar cwb'nin ek ayarlarıdır: kapalıyken Windows değişmez.", "A Windows feature you turn off stops running, Remove also deletes its files or service. Items marked \"Applied when on\" are extra settings from cwb: while they are off, Windows stays as it is."),
        );
        // "Tüm gizlilik" Update, Defender ve OneDrive'a dokunmaz.
        let private = self
            .privacy
            .items
            .iter()
            .filter(|i| i.risk.rank() < Risk::Medium.rank())
            .map(|i| i.id.clone())
            .collect();
        let sets = [
            preset(&self.privacy, "recommended"),
            BTreeSet::new(),
            private,
        ];
        let names = [
            t("Önerilen", "Recommended"),
            t("Windows'taki gibi", "As in Windows"),
            t("Tüm gizlilik", "Full privacy"),
        ];
        let now = sets
            .iter()
            .position(|s| *s == self.form.privacy && self.form.purge.is_empty());
        if let Some(i) = list_bar(ui, &names, now, &mut self.search) {
            self.form.privacy = sets[i].clone();
            self.form.purge.clear();
        }
        self.faceit_notice(ui);
        let os = self.target_win11();
        count_line(
            ui,
            &self.privacy,
            os,
            &self.form.privacy,
            t("değişecek", "to change"),
        );
        blocked_notice(ui, &self.privacy);
        let f = &mut self.form;
        item_list(
            ui,
            &self.privacy,
            os,
            &self.search,
            &mut f.privacy,
            Some(&mut f.purge),
        );
    }

    fn setup_tab(&mut self, ui: &mut egui::Ui) {
        let languages = self.form.edition(&self.editions).map(ImageEntry::languages);
        let languages = languages.unwrap_or_default();
        let f = &mut self.form;
        let before = f.first_logon();
        look::title(
            ui,
            t("Kurulum", "Setup"),
            t(
                "Windows kurulurken ve ilk açılışta yapılacaklar.",
                "What happens during Windows setup and at first sign-in.",
            ),
        );
        look::section_info(
            ui,
            t("Otomatik kurulum", "Automatic setup"),
            t(
                "Windows dili yalnızca ISO'nun içindeki dillerden seçilebilir. Klavye ve bölge için istediğinizi seçin.",
                "The Windows language can only be one that the ISO contains. Keyboard and region can be any of them.",
            ),
        );
        look::switch(
            ui,
            &mut f.unattend,
            t("Otomatik kurulum ayarları", "Automatic setup options"),
            t("ISO'ya autounattend.xml ekler. Dili ve Windows sürümünü kurulumda önceden seçer. \
             Disk seçimi yine size sorulur. CarlUI, performans seçenekleri, programlar ve sürücüler bununla kurulur.", "Adds autounattend.xml to the ISO. The language and Windows edition are chosen for you during setup. You still pick the disk yourself. CarlUI, the performance options, programs and drivers are installed through it."),
        );
        if let Some(text) = f.needs_unattend() {
            look::notice(ui, icon::WARNING, look::ORANGE, text, |_| {});
        }
        ui.add_enabled_ui(f.unattend, |ui| {
            look::switch(
                ui,
                &mut f.bypass_msa,
                t("Microsoft hesabı zorunluluğunu atla", "Skip the Microsoft account requirement"),
                t("Yerel hesapla kurulum yapılabilir. Yeni Windows 11 sürümlerinde etkisiz kalabilir.", "Lets you set up with a local account. It may not work on newer Windows 11 versions."),
            );
            look::switch(
                ui,
                &mut f.bypass_hw,
                t("Windows 11 donanım kontrolünü atla", "Skip the Windows 11 hardware check"),
                t("TPM, Secure Boot, işlemci ve RAM kontrolleri atlanır. Desteklenmeyen \
                 bilgisayarlar içindir.", "Skips the TPM, Secure Boot, processor and RAM checks. Meant for unsupported computers."),
            );
            look::card(ui, |ui| {
                // Dili okunamayan ISO'da butun diller secilebilir.
                let codes = if languages.is_empty() { locales::codes() } else { languages.clone() };
                let options: Vec<_> = codes.iter().map(|c| locales::name(c)).collect();
                let now = locales::name(&f.locale);
                if let Some(i) = pick(ui, t("Windows dili", "Windows language"), &now, &options) {
                    f.locale = codes[i].clone();
                }
                let same = tr!("Windows diliyle aynı ({})", "Same as Windows ({})", locales::name(&f.locale));
                let codes = locales::codes();
                let options: Vec<_> = std::iter::once(same.clone())
                    .chain(codes.iter().map(|c| locales::name(c)))
                    .collect();
                let now = f.region.as_deref().map_or(same, locales::name);
                if let Some(i) = pick(ui, t("Klavye ve bölge", "Keyboard and region"), &now, &options) {
                    f.region = i.checked_sub(1).map(|i| codes[i].clone());
                }
                field(ui, t("Yerel kullanıcı adı", "Local user name"), t("İsteğe bağlı", "Optional"), &mut f.user, false);
                field(ui, t("Parola", "Password"), t("İsteğe bağlı", "Optional"), &mut f.password, true);
            });
            if !f.password.is_empty() {
                look::notice(
                    ui,
                    icon::WARNING,
                    look::ORANGE,
                    t("Parola, ISO'nun içine ve kaydettiğiniz profile düz metin olarak yazılır.", "The password is written as plain text into the ISO and into any profile you save."),
                    |_| {},
                );
            }
        });

        look::section_info(
            ui,
            "CarlUI",
            t(
                "Elinizde bir CarlUI-Setup.exe varsa aşağıda seçin; indirmek yerine o kullanılır.",
                "If you already have a CarlUI-Setup.exe, choose it below and it is used instead of downloading.",
            ),
        );
        look::switch(
            ui,
            &mut f.carlui,
            t("CarlUI'yi indir ve kur", "Download and install CarlUI"),
            t("ISO oluşturulurken CarlUI'nin son sürümü GitHub'dan indirilir ve yeni Windows'ta ilk açılışta kurulur. Oluştururken internet gerekir.", "The latest CarlUI release is downloaded from GitHub while the ISO is built and installed at first sign-in to the new Windows. Building needs an internet connection."),
        );
        ui.add_enabled_ui(f.carlui, |ui| {
            look::switch(
                ui,
                &mut f.carlui_wallpaper,
                t(
                    "CarlUI duvar kağıdını da uygula",
                    "Also apply the CarlUI wallpaper",
                ),
                "",
            );
        });
        look::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(t("CarlUI'yi inceleyin:", "Take a look at CarlUI:"));
                ui.hyperlink_to("github.com/Carl00-mpeek/CarlUI", extras::CARLUI_URL);
            });
            ui.add_enabled_ui(f.carlui, |ui| {
                path_row(
                    ui,
                    &mut f.carlui_setup,
                    t("İsteğe bağlı", "Optional"),
                    || {
                        rfd::FileDialog::new()
                            .add_filter(t("Kurucu", "Installer"), &["exe"])
                            .pick_file()
                    },
                );
            });
        });

        look::section_info(
            ui,
            t("Kendi güncellemeleriniz", "Your own updates"),
            t(
                "Klasördeki .msu ve .cab dosyaları ISO'ya eklenir.",
                "The .msu and .cab files in the folder are added to the ISO.",
            ),
        );
        look::card(ui, |ui| {
            path_row(
                ui,
                &mut f.updates_dir,
                t("İsteğe bağlı", "Optional"),
                || rfd::FileDialog::new().pick_folder(),
            );
        });

        look::section(ui, t("Performans", "Performance"));
        look::switch(
            ui,
            &mut f.power_plan,
            t("CarlUI - Performance güç planı", "CarlUI - Performance power plan"),
            t("İlk açılışta eklenir ve etkinleştirilir. Fişe takılıyken işlemci, disk ve USB güç tasarrufu yapmaz, ekran kapanmaz; daha çok elektrik harcar. Pilde Dengeli plan gibi çalışır.", "Added and turned on at first sign-in. While plugged in, the processor, disk and USB do not save power and the screen stays on, which uses more electricity. On battery it works like Balanced."),
        );
        look::switch(
            ui,
            &mut f.islc,
            t("ISLC'yi indir, kur ve başlangıçta çalıştır", "Download and install ISLC and run it at startup"),
            t("Bekleme listesindeki belleği temizler. ISO oluşturulurken ISLC 1.0.4.8 Wagnardsoft'un sitesinden indirilir, yeni Windows'ta ilk açılışta kurulur ve o bilgisayarın RAM'ine göre ayarlanır.", "Clears memory held in the standby list. ISLC 1.0.4.8 is downloaded from Wagnardsoft while the ISO is built, installed at first sign-in to the new Windows and set up for the RAM of that PC."),
        );
        if f.islc {
            look::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(t(
                        "Önerilen ISLC ayarı otomatik yapılır",
                        "Recommended ISLC settings are set automatically",
                    ));
                    look::info(
                        ui,
                        "ISLC",
                        t(
                            "Bekleme listesi sınırı: 1024 MB
Boş bellek sınırı: RAM'in yarısı (8 GB için yaklaşık 4096, 16 GB için 8192, 32 GB için 16384 MB)
Zamanlayıcı: 0,5 ms, denetleme aralığı: 1000 ms

Takılma sürerse ya da oyunlar yavaş yüklenirse boş bellek sınırını ISLC penceresinden düşürün, örneğin 1024 MB yapın.",
                            "Standby list limit: 1024 MB
Free memory limit: half of the RAM (about 4096 for 8 GB, 8192 for 16 GB, 16384 MB for 32 GB)
Timer: 0.5 ms, polling rate: 1000 ms

If you see stutter or games load slowly, lower the free memory limit in the ISLC window, for example to 1024 MB.",
                        ),
                    );
                });
                ui.hyperlink_to("wagnardsoft.com", "https://www.wagnardsoft.com");
            });
        }

        look::switch(
            ui,
            &mut f.startup_cleanup,
            t("Açılışta geçici dosyaları temizle", "Clean temporary files at startup"),
            t("Windows açıldıktan 30 saniye sonra en düşük öncelikle bir kez çalışır, bir günden eski geçici dosyaları siler ve kapanır. Arka planda program kalmaz.", "Runs once, 30 seconds after Windows starts, at the lowest priority. It deletes temporary files older than a day and exits. Nothing stays in the background."),
        );

        look::section(ui, t("Programlar ve sürücüler", "Programs and drivers"));
        look::switch(
            ui,
            &mut f.drivers,
            t("Eksik sürücüleri indir ve kur", "Download and install missing drivers"),
            t("Yeni Windows'ta, internete bağlanınca sürücüsü olmayan aygıtlar için sürücü indirir: NVIDIA ekran kartına nvidia.com'dan (yaklaşık 1 GB), diğerlerine Microsoft Update Kataloğu'ndan. NVIDIA kartı varsa NVIDIA Denetim Masası da kurulur. Sonra ekranlar bir kez en yüksek hızına (Hz) alınır ve size sorulur; yanıt yoksa eski hıza dönülür. İşi bitince kendini kaldırır. Windows ağ kartınızı tanımıyorsa internet olmaz; önce ağ sürücüsünü kendiniz kurun.", "Once the new Windows is online, it downloads drivers for devices that have none: from nvidia.com for an NVIDIA graphics card (about 1 GB), from the Microsoft Update Catalog for the rest. With an NVIDIA card, the NVIDIA Control Panel is installed too. Then the screens are set once to their highest refresh rate (Hz) and you are asked to confirm; without an answer the old rate returns. It removes itself when done. If Windows does not know your network card there is no internet; install the network driver yourself first."),
        );
        look::switch(
            ui,
            &mut f.runtimes,
            t("Visual C++ ve DirectX kitaplıkları", "Visual C++ and DirectX runtimes"),
            t("Oyunların ve programların istediği Visual C++ 2005-2022 (x64 ve x86) ile DirectX Haziran 2010. ISO oluşturulurken Microsoft'tan indirilir, ilk açılışta sessizce kurulur. ISO yaklaşık 200 MB büyür.", "Visual C++ 2005-2022 (x64 and x86) and DirectX June 2010, which games and programs ask for. Downloaded from Microsoft while the ISO is built and installed silently at first sign-in. The ISO grows by about 200 MB."),
        );
        look::switch(
            ui,
            &mut f.powershell7,
            t("PowerShell 7", "PowerShell 7"),
            t("Son sürümü ISO oluşturulurken GitHub'dan indirilir ve ilk açılışta kurulur. Windows PowerShell 5.1 de kalır. ISO yaklaşık 110 MB büyür.", "The latest release is downloaded from GitHub while the ISO is built and installed at first sign-in. Windows PowerShell 5.1 stays too. The ISO grows by about 110 MB."),
        );

        look::section(ui, "CarlUI Tools");
        let forced = f.removed.contains(extras::STORE);
        let tile = look::Tile {
            enabled: !forced,
            tag: if forced {
                t(
                    "Microsoft Store kaldırıldığı için eklenmesi zorunlu",
                    "Required because the Microsoft Store is removed",
                )
                .into()
            } else {
                String::new()
            },
            ..look::Tile::switch(
                t("CarlUI Tools'u kur", "Install CarlUI Tools"),
                t("Yeni Windows'a kurulu gelir; kısayolu masaüstünde ve Başlat menüsündedir, Ayarlar > Uygulamalar'dan kaldırılabilir. Bellek bütünlüğünü (HVCI) açıp kapatır, oyun, performans ve dosya uzantısı ayarlarını değiştirir, Microsoft Store uygulamalarını Store olmadan kurar. Ayrıca bir şey indirilmez, ISO yaklaşık 6 MB büyür.", "It comes installed in the new Windows, with a shortcut on the desktop and in the Start menu, and can be removed in Settings > Apps. It turns memory integrity (HVCI) on and off, changes gaming, performance and file extension settings, and installs Microsoft Store apps without the Store. Nothing extra is downloaded; the ISO grows by about 6 MB."),
                f.tools || forced,
            )
        };
        if look::tiles(ui, &[tile]).is_some() {
            f.tools = !f.tools;
        }
        if ui
            .add(look::button(
                icon::OPEN,
                t("Bu bilgisayarda aç", "Open on this PC"),
            ))
            .clicked()
        {
            let opened = self_command().and_then(|mut c| Ok(c.arg("tools").spawn()?));
            if let Err(e) = opened {
                self.status = Some((false, format!("{e:#}")));
            }
        }

        look::section(ui, t("ISO boyutu", "ISO size"));
        look::switch(
            ui,
            &mut f.cleanup,
            t("Bileşen deposunu temizle", "Clean up the component store"),
            t(
                "ISO küçülür. Eklenmiş güncellemeler sonradan kaldırılamaz.",
                "Makes the ISO smaller. Updates already included cannot be uninstalled later.",
            ),
        );
        look::switch(
            ui,
            &mut f.recompress,
            t("Yeniden sıkıştır", "Recompress"),
            t(
                "ISO küçülür, oluşturma işlemi uzar.",
                "Makes the ISO smaller, but the build takes longer.",
            ),
        );
        // Yeni acilan secenek otomatik kurulumla calisir.
        if f.first_logon()
            .iter()
            .zip(before)
            .any(|(now, was)| *now && !was)
        {
            f.unattend = true;
        }
    }

    fn build_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            t("Oluştur", "Build"),
            t(
                "Deneme, neyin değişeceğini yeni ISO üretmeden raporlar.",
                "A dry run reports what would change without creating a new ISO.",
            ),
        );
        self.admin_notice(ui);
        let f = &self.form;
        let edition = self
            .editions
            .iter()
            .find(|e| Some(e.index) == f.edition_index)
            .and_then(|e| e.name.clone())
            .or(f
                .edition_index
                .map(|i| tr!("{i} numaralı sürüm", "Edition number {i}")))
            .unwrap_or_else(|| t("Seçilmedi", "Not chosen").into());
        ui.columns(3, |c| {
            look::stat(&mut c[0], t("Sürüm", "Edition"), &edition);
            look::stat(
                &mut c[1],
                t("Kaldırılacak uygulama", "Apps to remove"),
                &f.removed.len().to_string(),
            );
            let system = match f.purge.len() {
                0 => f.privacy.len().to_string(),
                n => tr!(
                    "{} ({n} kaldırılacak)",
                    "{} ({n} to remove)",
                    f.privacy.len()
                ),
            };
            look::stat(
                &mut c[2],
                t("Değişecek sistem ayarı", "System settings to change"),
                &system,
            );
        });

        let problem = f.problem();
        if let Some(p) = problem.filter(|_| self.elevated) {
            look::notice(ui, icon::WARNING, look::ORANGE, p, |_| {});
        }
        let ready = self.elevated && problem.is_none() && self.job == Job::Idle;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    ready,
                    look::primary(icon::PLAY, t("ISO oluştur", "Build ISO")),
                )
                .clicked()
            {
                self.ask(Pending::Build);
            }
            let test =
                look::button(icon::TEST, t("Deneme yap", "Dry run")).min_size([120.0, 36.0].into());
            if ui.add_enabled(ready, test).clicked() {
                self.start_build(ui.ctx(), true);
            }
            if self.job == Job::Building {
                ui.spinner();
                ui.label(t(
                    "Çalışıyor. Uzun sürebilir, pencereyi kapatmayın.",
                    "Working. This can take a while, keep the window open.",
                ));
            } else if !self.log.is_empty()
                && ui
                    .add(look::button(icon::COPY, t("Günlüğü kopyala", "Copy log")))
                    .clicked()
            {
                ui.ctx().copy_text(self.log.join("\n"));
            }
        });

        ui.add_space(6.0);
        let views = [t("Özet", "Summary"), t("Günlük", "Log")];
        if let Some(i) = look::segments(ui, &views, Some(usize::from(self.show_log)), 110.0) {
            self.show_log = i == 1;
        }
        look::card(ui, |ui| {
            if !self.show_log {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.summary(ui));
                return;
            }
            if self.log.is_empty() {
                look::dim(
                    ui,
                    t(
                        "İşlem başlayınca adımlar burada görünür.",
                        "The steps appear here once the process starts.",
                    ),
                );
                ui.allocate_space(ui.available_size());
                return;
            }
            log_lines(ui, &self.log);
        });
    }

    /// ISO'da yapilacak her seyin listesi.
    fn summary(&self, ui: &mut egui::Ui) {
        let names = |cat: &Catalog, keep: &dyn Fn(&str) -> bool| -> Vec<String> {
            let items = cat.items.iter().filter(|i| keep(&i.id));
            items.map(|i| i.name.clone()).collect()
        };
        let f = &self.form;
        let cfg = f.to_config();
        let mut extra: Vec<String> = Vec::new();
        for (on, name) in [
            (f.carlui, "CarlUI"),
            (
                f.power_plan,
                t(
                    "CarlUI - Performance güç planı",
                    "CarlUI - Performance power plan",
                ),
            ),
            (f.islc, "ISLC"),
            (f.startup_cleanup, t("Açılış temizliği", "Startup cleanup")),
            (f.drivers, t("Eksik sürücüler", "Missing drivers")),
            (f.runtimes, "Visual C++, DirectX"),
            (f.powershell7, "PowerShell 7"),
            (
                cfg.updates_dir.is_some(),
                t("Kendi güncellemeleriniz", "Your own updates"),
            ),
        ] {
            if on {
                extra.push(name.into());
            }
        }
        let mut setup: Vec<String> = Vec::new();
        if f.unattend {
            setup.push(tr!(
                "Dil: {}",
                "Language: {}",
                locales::name(&cfg.unattend.locale)
            ));
            if let Some(r) = &cfg.unattend.region {
                setup.push(tr!(
                    "Klavye ve bölge: {}",
                    "Keyboard and region: {}",
                    locales::name(r)
                ));
            }
            if let Some(a) = &cfg.unattend.local_account {
                setup.push(tr!("Yerel hesap: {}", "Local account: {}", a.name));
            }
            if f.bypass_msa {
                setup.push(
                    t(
                        "Microsoft hesabı zorunluluğu atlanır",
                        "The Microsoft account requirement is skipped",
                    )
                    .into(),
                );
            }
            if f.bypass_hw {
                setup.push(
                    t(
                        "Windows 11 donanım kontrolü atlanır",
                        "The Windows 11 hardware check is skipped",
                    )
                    .into(),
                );
            }
        }
        let adds = |id: &str| self.privacy.find(id).is_some_and(|i| i.adds);
        let desktop = extras::shortcuts(&cfg, &cfg.remove_apps, &cfg.telemetry)
            .iter()
            .map(|s| s.file_name())
            .collect();
        for (title, list) in [
            (
                t("Kaldırılacak uygulamalar", "Apps to remove"),
                names(&self.apps, &|id| f.removed.contains(id)),
            ),
            (
                t("Kapatılacaklar", "To be turned off"),
                names(&self.privacy, &|id| {
                    f.privacy.contains(id) && !f.purge.contains(id) && !adds(id)
                }),
            ),
            (
                t("Uygulanacak ek ayarlar", "Extra settings to apply"),
                names(&self.privacy, &|id| f.privacy.contains(id) && adds(id)),
            ),
            (
                t("Tamamen silinecekler", "To be removed completely"),
                names(&self.privacy, &|id| f.purge.contains(id)),
            ),
            (t("Eklenecekler", "To be added"), extra),
            (
                t(
                    "Yeni masaüstüne konacak dosyalar",
                    "Files for the new desktop",
                ),
                desktop,
            ),
            (t("Otomatik kurulum", "Automatic setup"), setup),
        ] {
            look::section(ui, &format!("{title} ({})", list.len()));
            if list.is_empty() {
                look::dim(ui, t("Yok", "None"));
            } else {
                ui.add(egui::Label::new(list.join(", ")).wrap());
            }
        }
    }

    fn usb_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            t("USB'ye yaz", "Write to USB"),
            t(
                "Hazır ISO'yu kurulum belleğine yazar. Başka bir programa gerek yok.",
                "Writes a finished ISO to a setup USB drive. No other program is needed.",
            ),
        );
        if self.usb.disks.is_none() {
            self.load_disks(ui.ctx());
        }
        if self.usb.iso.trim().is_empty() {
            let out = self.form.out_iso.trim();
            if Path::new(out).is_file() {
                self.usb.iso = out.to_string();
            }
        }
        self.admin_notice(ui);
        let idle = self.job == Job::Idle;
        ui.add_enabled_ui(idle, |ui| {
            look::section(ui, "ISO");
            look::card(ui, |ui| {
                path_row(
                    ui,
                    &mut self.usb.iso,
                    t("Örnek: D:\\CarlWindows.iso", "Example: D:\\CarlWindows.iso"),
                    || {
                        rfd::FileDialog::new()
                            .add_filter("ISO", &["iso"])
                            .pick_file()
                    },
                );
            });
            self.usb_drives(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let open = self.usb.settings;
                let name = if open {
                    t("Ayarları gizle", "Hide settings")
                } else {
                    t("Ayarlar", "Settings")
                };
                if ui.add(look::button(icon::GEAR, name)).clicked() {
                    self.usb.settings = !open;
                }
                let mut text = usb_summary(&self.usb.opt);
                if self.usb.opt == usb::Options::default() {
                    text = tr!("Önerilen: {text}", "Recommended: {text}");
                }
                look::dim(ui, &text);
            });
            if self.usb.settings {
                self.usb_settings(ui);
            }
        });

        let disk = self.picked_disk();
        let iso_ok = Path::new(self.usb.iso.trim()).is_file();
        let missing = if !iso_ok {
            Some(t("Yazılacak ISO'yu seçin.", "Choose the ISO to write."))
        } else if disk.is_none() {
            Some(t("Bir USB bellek seçin.", "Choose a USB drive."))
        } else {
            None
        };
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let ready = self.elevated && idle && missing.is_none();
            let write = look::primary(icon::USB, t("USB'ye yaz", "Write to USB"));
            if ui.add_enabled(ready, write).clicked() {
                if let Some(d) = disk {
                    self.ask(Pending::Usb(d));
                }
            }
            if self.job == Job::WritingUsb {
                ui.spinner();
                ui.label(t(
                    "Yazılıyor. Belleği çıkarmayın, pencereyi kapatmayın.",
                    "Writing. Do not remove the drive or close the window.",
                ));
            } else if let Some(m) = missing.filter(|_| idle) {
                look::dim(ui, m);
            }
        });
        if self.usb.owns_log && !self.log.is_empty() {
            ui.add_space(8.0);
            look::card(ui, |ui| {
                let size = egui::vec2(ui.available_width(), 240.0);
                ui.allocate_ui(size, |ui| log_lines(ui, &self.log));
            });
        }
    }

    fn picked_disk(&self) -> Option<usb::Disk> {
        let Some(Ok(list)) = &self.usb.disks else {
            return None;
        };
        list.iter()
            .find(|d| Some(d.number) == self.usb.pick)
            .cloned()
    }

    /// Takili belleklerin secim listesi.
    fn usb_drives(&mut self, ui: &mut egui::Ui) {
        look::section_info(
            ui,
            t("USB bellek", "USB drive"),
            t(
                "Yalnızca USB'ye takılı bellekler listelenir. Windows'un kurulu olduğu disk hiçbir zaman listede olmaz.",
                "Only drives plugged into USB are listed. The disk Windows is installed on is never listed.",
            ),
        );
        match &self.usb.disks {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    look::dim(ui, t("Bellekler aranıyor…", "Looking for drives…"));
                });
            }
            Some(Err(e)) => {
                look::notice(ui, icon::WARNING, look::RED, e, |_| {});
            }
            Some(Ok(list)) if list.is_empty() => {
                look::dim(
                    ui,
                    t(
                        "Takılı USB bellek yok. Belleği takıp Yenile'ye basın.",
                        "No USB drive is plugged in. Plug one in and press Refresh.",
                    ),
                );
            }
            Some(Ok(list)) => {
                let list = list.clone();
                let tiles: Vec<_> = list
                    .iter()
                    .map(|d| look::Tile {
                        name: d.label(),
                        info: String::new(),
                        tag: if d.removable {
                            String::new()
                        } else {
                            t("USB sabit disk", "USB hard disk").into()
                        },
                        on: self.usb.pick == Some(d.number),
                        enabled: true,
                        radio: true,
                    })
                    .collect();
                if let Some(i) = look::tiles(ui, &tiles) {
                    self.usb.pick = Some(list[i].number);
                }
            }
        }
        ui.add_space(4.0);
        let refresh = look::button(icon::REFRESH, t("Yenile", "Refresh"));
        if ui.add_enabled(!self.usb.loading, refresh).clicked() {
            self.usb.disks = None;
            self.load_disks(ui.ctx());
        }
    }

    /// Rufus'taki gibi bicimlendirme secenekleri.
    fn usb_settings(&mut self, ui: &mut egui::Ui) {
        let opt = &mut self.usb.opt;
        look::section(ui, t("Biçimlendirme", "Format"));
        let scheme = look::Tile::switch(
            t("Bölüm şeması", "Partition scheme"),
            t(
                "MBR: eski (BIOS) ve yeni (UEFI) bilgisayarlarda açılır. GPT: yalnızca UEFI bilgisayarlarda açılır. Emin değilseniz MBR seçin.",
                "MBR starts on both older (BIOS) and newer (UEFI) computers. GPT starts only on UEFI computers. If you are not sure, choose MBR.",
            ),
            true,
        );
        if let Some(i) = look::choice(ui, &scheme, &["MBR", "GPT"], usize::from(opt.gpt)) {
            opt.gpt = i == 1;
            // UEFI NTFS bellekten acilamaz.
            if opt.gpt {
                opt.ntfs = false;
            }
        }
        let fs = look::Tile::switch(
            t("Dosya sistemi", "File system"),
            t(
                "FAT32 her bilgisayarda açılır. 4 GB'tan büyük install.wim parçalara bölünür, Windows kurulumu bunu kendisi tanır. \
                 NTFS'te dosya bölünmez ama UEFI bilgisayarların çoğu NTFS bellekten açılamaz; yalnızca eski (BIOS) bilgisayarlar için seçin.",
                "FAT32 starts on every computer. An install.wim larger than 4 GB is split into parts, and Windows setup handles that by itself. \
                 NTFS does not split files, but most UEFI computers cannot start from an NTFS drive; choose it only for older (BIOS) computers.",
            ),
            true,
        );
        if let Some(i) = look::choice(ui, &fs, &["FAT32", "NTFS"], usize::from(opt.ntfs)) {
            opt.ntfs = i == 1;
            if opt.ntfs {
                opt.gpt = false;
            }
        }
        ui.add_space(4.0);
        field(
            ui,
            t("Birim etiketi", "Volume label"),
            "CARL_WIN",
            &mut opt.label,
            false,
        );
        let clean = opt.clean_label();
        if clean != opt.label.trim() {
            look::dim(
                ui,
                &tr!(
                    "Bellekte \"{clean}\" olarak görünür (FAT32: en çok 11 harf, Türkçe harf ve işaret olmadan).",
                    "Shows up as \"{clean}\" (FAT32: at most 11 letters, no special characters)."
                ),
            );
        }
        ui.add_space(4.0);
        let mut quick = !opt.full_format;
        look::switch(
            ui,
            &mut quick,
            t("Hızlı biçimlendirme", "Quick format"),
            t(
                "Kapatırsanız bellek baştan sona yazılır ve bozuk alanlar aranır. Belleğin boyutuna göre çok uzun sürer.",
                "If you turn it off, the whole drive is written and checked for bad areas. Depending on its size this takes a long time.",
            ),
        );
        opt.full_format = !quick;
        let before = self.usb.all;
        look::switch(
            ui,
            &mut self.usb.all,
            t("USB sabit diskleri de listele", "Also list USB hard disks"),
            t(
                "Harici USB diskler de listeye girer. Seçtiğiniz diskteki her şey silinir; doğru diski seçtiğinizden emin olun.",
                "External USB disks are listed too. Everything on the disk you choose is erased, so make sure it is the right one.",
            ),
        );
        if self.usb.all != before {
            self.usb.disks = None;
            self.usb.loading = false;
            self.load_disks(ui.ctx());
        }
        if self.usb.opt != usb::Options::default() || self.usb.all {
            ui.add_space(4.0);
            if ui
                .add(look::button(
                    icon::REFRESH,
                    t("Önerilen ayarlara dön", "Back to recommended settings"),
                ))
                .clicked()
            {
                self.usb.opt = usb::Options::default();
                if self.usb.all {
                    self.usb.all = false;
                    self.usb.disks = None;
                    self.usb.loading = false;
                    self.load_disks(ui.ctx());
                }
            }
        }
    }

    fn usb_confirm(&mut self, ctx: &egui::Context, disk: usb::Disk) {
        let (mut start, mut cancel) = (false, false);
        let modal = egui::Modal::new("usb-confirm".into()).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(
                RichText::new(t("Bellek silinsin mi?", "Erase the drive?")).font(look::bold(18.0)),
            );
            ui.colored_label(
                look::RED,
                tr!(
                    "{} içindeki her şey kalıcı olarak silinecek.",
                    "Everything on {} will be permanently erased.",
                    disk.label()
                ),
            );
            ui.label(tr!(
                "Yazılacak ISO: {}",
                "ISO to write: {}",
                self.usb.iso.trim()
            ));
            look::dim(ui, &usb_summary(&self.usb.opt));
            ui.add_space(6.0);
            ui.checkbox(
                &mut self.accepted,
                t(
                    "Bu bellekteki her şeyin silineceğini anladım.",
                    "I understand that everything on this drive will be erased.",
                ),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                start = ui
                    .add_enabled(
                        self.accepted,
                        look::primary(icon::USB, t("Sil ve yaz", "Erase and write")),
                    )
                    .clicked();
                let button =
                    egui::Button::new(t("Vazgeç", "Cancel")).min_size([100.0, 36.0].into());
                cancel = ui.add(button).clicked();
            });
        });
        if start {
            self.start_usb(ctx, disk);
        } else if !cancel && !modal.should_close() {
            self.confirm = Some(Pending::Usb(disk));
        }
    }

    fn ask(&mut self, what: Pending) {
        self.accepted = false;
        self.confirm = Some(what);
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.confirm.take() else {
            return;
        };
        let (out, build) = match &pending {
            Pending::Build => (PathBuf::from(self.form.out_iso.trim()), true),
            Pending::Update(o) => (
                updated_iso_path(Path::new(self.form.iso_in.trim()), &o.kb),
                false,
            ),
            Pending::Usb(disk) => {
                let disk = disk.clone();
                return self.usb_confirm(ctx, disk);
            }
        };
        let mut software = vec![t("Windows (Microsoft)", "Windows (Microsoft)")];
        if !build || !self.form.updates_dir.trim().is_empty() {
            software.push(t(
                "Windows güncellemeleri (Microsoft)",
                "Windows updates (Microsoft)",
            ));
        }
        if build && self.form.carlui {
            software.push("CarlUI (MIT)");
        }
        if build && self.form.islc {
            software.push("ISLC (Wagnardsoft)");
        }
        if build && self.form.powershell7 {
            software.push("PowerShell 7 (MIT)");
        }
        if build && self.form.runtimes {
            software.push("Visual C++, DirectX (Microsoft)");
        }
        if build && self.form.drivers {
            software.push(t(
                "Sürücüler (NVIDIA ve diğer üreticiler)",
                "Drivers (NVIDIA and other makers)",
            ));
        }
        let (mut start, mut cancel) = (false, false);
        let modal = egui::Modal::new("confirm".into()).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(
                RichText::new(if build {
                    t("ISO oluşturulsun mu?", "Build the ISO?")
                } else {
                    t("Güncelleme eklensin mi?", "Add the update?")
                })
                .font(look::bold(18.0)),
            );
            ui.label(tr!("Kaydedilecek yer: {}", "Save to: {}", out.display()));
            if out.exists() {
                ui.colored_label(
                    look::RED,
                    t(
                        "Bu dosya zaten var ve üzerine yazılacak.",
                        "This file already exists and will be overwritten.",
                    ),
                );
            }
            for item in &self.privacy.items {
                if build && item.risk == Risk::High && self.form.privacy.contains(&item.id) {
                    let how = if self.form.purge.contains(&item.id) {
                        t("kaldırılacak", "will be removed")
                    } else if item.adds {
                        t("uygulanacak", "will be applied")
                    } else {
                        t("kapatılacak", "will be turned off")
                    };
                    ui.colored_label(look::ORANGE, format!("{}: {how}.", item.name));
                }
            }
            look::dim(
                ui,
                t(
                    "İşlem uzun sürebilir. Yeni ISO'yu önce sanal makinede deneyin.",
                    "This can take a while. Try the new ISO in a virtual machine first.",
                ),
            );
            look::section_info(
                ui,
                t("Üçüncü taraf lisansları", "Third-party licenses"),
                t(
                    "Oluşan ISO kendi kullanımınız içindir; başkalarına dağıtmayın.",
                    "The new ISO is for your own use. Do not distribute it to others.",
                ),
            );
            ui.label(tr!(
                "Bu işlemde kullanılanlar: {}. Her biri kendi lisans koşullarına tabidir.",
                "Used in this build: {}. Each has its own license terms.",
                software.join(", ")
            ));
            ui.hyperlink_to(
                t("Lisansları aç", "Open the licenses"),
                extras::LICENSES_URL,
            );
            ui.checkbox(
                &mut self.accepted,
                t(
                    "Lisans koşullarını okudum ve kabul ediyorum.",
                    "I have read and accept the license terms.",
                ),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                start = ui
                    .add_enabled(
                        self.accepted,
                        look::primary(icon::PLAY, t("Kabul et ve başlat", "Accept and start")),
                    )
                    .clicked();
                let button =
                    egui::Button::new(t("Vazgeç", "Cancel")).min_size([100.0, 36.0].into());
                cancel = ui.add(button).clicked();
            });
        });
        if start {
            match pending {
                Pending::Build => self.start_build(ctx, false),
                Pending::Update(offer) => self.start_update(ctx, offer),
                Pending::Usb(disk) => self.start_usb(ctx, disk),
            }
        } else if !cancel && !modal.should_close() {
            self.confirm = Some(pending);
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        sidebar_head(ui, "Carl Windows Builder");
        let count = |n: usize| if n == 0 { String::new() } else { n.to_string() };
        let os = self.target_win11();
        for (tab, g, name, badge) in [
            (
                Tab::Source,
                icon::DISC,
                t("Kaynak", "Source"),
                String::new(),
            ),
            (
                Tab::Apps,
                icon::APPS,
                t("Uygulamalar", "Apps"),
                count(shown(&self.apps, os)),
            ),
            (
                Tab::System,
                icon::LOCK,
                t("Sistem", "System"),
                count(shown(&self.privacy, os)),
            ),
            (Tab::Setup, icon::GEAR, t("Kurulum", "Setup"), String::new()),
            (Tab::Build, icon::PLAY, t("Oluştur", "Build"), String::new()),
            (
                Tab::Usb,
                icon::USB,
                t("USB'ye yaz", "Write to USB"),
                String::new(),
            ),
        ] {
            if look::nav(ui, g, name, &badge, self.tab == tab) {
                self.tab = tab;
                self.search.clear();
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_enabled_ui(self.job == Job::Idle, |ui| {
                // Alttan yukari dizilir.
                if let Some(l) = sidebar_foot(ui) {
                    self.switch_language(l);
                }
                ui.add_space(6.0);
                if look::nav(
                    ui,
                    icon::SAVE,
                    t("Profili kaydet", "Save profile"),
                    "",
                    false,
                ) {
                    self.save_profile();
                }
                if look::nav(ui, icon::OPEN, t("Profil yükle", "Load profile"), "", false) {
                    self.load_profile();
                }
            });
        });
    }
}

/// Kenar cubugunun ustu: logo ve ad. Pencere buradan da tasinir.
pub fn sidebar_head(ui: &mut egui::Ui, name: &str) {
    let mut top = ui.max_rect().expand(10.0);
    top.set_height(look::BAR);
    look::window_drag(ui, top);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        look::logo(ui, 24.0);
        ui.label(RichText::new(name).font(look::bold(14.5)));
    });
    ui.add_space(12.0);
}

/// Kenar cubugunun alti, alttan yukari: surum ve dil. Secilen dili dondurur.
pub fn sidebar_foot(ui: &mut egui::Ui) -> Option<Lang> {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let version = env!("CARGO_PKG_VERSION");
        look::dim(ui, &tr!("Sürüm {version}", "Version {version}"));
    });
    let langs = [Lang::Tr, Lang::En];
    let now = langs.iter().position(|l| *l == lang::current());
    let width = ui.available_width() / 2.0;
    look::segments(ui, &["Türkçe", "English"], now, width).map(|i| langs[i])
}

/// Kenar cubugu ve pencere dugmeleri.
pub fn window_panels(ctx: &egui::Context, sidebar: impl FnOnce(&mut egui::Ui)) {
    egui::SidePanel::left("tabs")
        .resizable(false)
        .exact_width(212.0)
        .frame(
            egui::Frame::new()
                .fill(look::SIDEBAR)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ctx, sidebar);
    egui::TopBottomPanel::top("window-bar")
        .exact_height(look::BAR)
        .show_separator_line(false)
        .frame(egui::Frame::new().fill(look::BACKDROP))
        .show(ctx, look::window_bar);
}

/// Alttaki sonuc bildirimi: basarili mi ve metni.
pub fn status_bar(ctx: &egui::Context, status: &mut Option<(bool, String)>) {
    let Some((ok, message)) = status else {
        return;
    };
    let (g, color) = if *ok {
        (icon::CHECK, look::GREEN)
    } else {
        (icon::WARNING, look::RED)
    };
    let mut close = false;
    egui::TopBottomPanel::bottom("status")
        .show_separator_line(false)
        .frame(page_frame(8))
        .show(ctx, |ui| {
            ui.set_max_width(look::WIDTH_MAX);
            egui::ScrollArea::vertical()
                .max_height(130.0)
                .show(ui, |ui| {
                    look::notice(ui, g, color, message, |ui| {
                        close = ui
                            .add(look::button(icon::CLOSE, t("Kapat", "Close")))
                            .clicked();
                    });
                });
        });
    if close {
        *status = None;
    }
}

pub fn page_frame(top: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(look::BACKDROP)
        .inner_margin(egui::Margin {
            left: 24,
            right: 16,
            top,
            bottom: 12,
        })
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);

        // Derleme surerken kapanirsa imaj yarim mount kalir.
        if matches!(self.job, Job::Building | Job::WritingUsb)
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status = Some((
                false,
                t(
                    "İşlem sürüyor, bitmeden pencere kapatılamaz.",
                    "The process is still running. The window cannot be closed until it finishes.",
                )
                .into(),
            ));
        }

        window_panels(ctx, |ui| self.sidebar(ui));
        self.self_update_bar(ctx);
        status_bar(ctx, &mut self.status);

        egui::CentralPanel::default()
            .frame(page_frame(2))
            .show(ctx, |ui| {
                if self.tab == Tab::Build {
                    ui.set_max_width(look::WIDTH_MAX);
                    self.build_tab(ui);
                    return;
                }
                if self.tab == Tab::Usb {
                    egui::ScrollArea::vertical()
                        .id_salt("usb")
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            let width = (ui.available_width() - 10.0).min(look::WIDTH_MAX);
                            ui.set_max_width(width);
                            self.usb_tab(ui);
                            ui.add_space(12.0);
                        });
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(self.tab as u8)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        // Kaydirma cubugu kartlarin ustune binmesin.
                        let width = (ui.available_width() - 10.0).min(look::WIDTH_MAX);
                        ui.set_max_width(width);
                        // Is surerken ayarlar degismesin. Guncelleme aramasi yalnizca
                        // Kaynak sayfasini kilitler.
                        let free = self.job == Job::Idle
                            || self.job == Job::FindingUpdates && self.tab != Tab::Source;
                        ui.add_enabled_ui(free, |ui| match self.tab {
                            Tab::Apps => self.apps_tab(ui),
                            Tab::System => self.system_tab(ui),
                            Tab::Setup => self.setup_tab(ui),
                            _ => self.source_tab(ui),
                        });
                        ui.add_space(12.0);
                    });
            });

        self.confirm_window(ctx);
        look::window_edges(ctx);
    }
}

// ---- Yardimcilar ----

/// Kataloglar exe'nin yanindaysa onlar, degilse gomulu olanlar.
fn load_catalogs() -> Result<(Catalog, Catalog)> {
    let exe = std::env::current_exe()?;
    let base = exe.parent().unwrap_or(Path::new("."));
    Ok((
        catalog::load_catalog("apps.json", catalog::BUILTIN_APPS, base)?,
        catalog::load_catalog("telemetry.json", catalog::BUILTIN_TELEMETRY, base)?,
    ))
}

fn carlui_id(performance: bool) -> &'static str {
    if performance {
        "carlui-performance"
    } else {
        "carlui-recommend"
    }
}

fn preset(cat: &Catalog, id: &str) -> BTreeSet<String> {
    crate::resolve_ids(cat, &[], &Some(id.to_string()))
        .into_iter()
        .collect()
}

fn preset_remove(cat: &Catalog, id: &str) -> BTreeSet<String> {
    crate::preset_remove(cat, &Some(id.to_string()))
        .into_iter()
        .collect()
}

fn selectable(cat: &Catalog) -> BTreeSet<String> {
    cat.items
        .iter()
        .filter(|i| i.risk != Risk::Never)
        .map(|i| i.id.clone())
        .collect()
}

/// Oge hedef Windows'a uyuyor mu; hedef bilinmiyorsa hepsi uyar.
fn fits(item: &Item, os: Option<bool>) -> bool {
    match os {
        Some(true) => item.applies_to.win11,
        Some(false) => item.applies_to.win10,
        None => true,
    }
}

/// Sayfada gorunen oge sayisi.
fn shown(cat: &Catalog, os: Option<bool>) -> usize {
    cat.items.iter().filter(|i| fits(i, os)).count()
}

/// "74 oge · 26 kaldirilacak" satiri.
fn count_line(
    ui: &mut egui::Ui,
    cat: &Catalog,
    os: Option<bool>,
    off: &BTreeSet<String>,
    what: &str,
) {
    let n = shown(cat, os);
    let picked = cat
        .items
        .iter()
        .filter(|i| fits(i, os) && off.contains(&i.id))
        .count();
    look::dim(
        ui,
        &tr!(
            "{n} öğe  ·  {picked} {what}",
            "{n} items  ·  {picked} {what}"
        ),
    );
}

fn opt_path(s: &str) -> Option<PathBuf> {
    let s = s.trim();
    (!s.is_empty()).then(|| PathBuf::from(s))
}

/// Bu exe'yi penceresiz calistiracak komut.
fn self_command() -> Result<Command> {
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.stdin(Stdio::null())
        .creation_flags(util::CREATE_NO_WINDOW)
        .args(["--lang", lang::current().code()]);
    // Alt surec katalogu calisma klasorunden okur; arayuzle ayni yere bakmali.
    if let Some(dir) = std::env::current_exe()?.parent() {
        cmd.current_dir(dir);
    }
    Ok(cmd)
}

fn read_editions(iso: &str) -> Result<Vec<ImageEntry>> {
    let out = self_command()?
        .args(["editions", "--json", "--iso", iso])
        .output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("{}", err.trim()));
    }
    serde_json::from_slice(&out.stdout).context(t(
        "Sürüm listesi çözülemedi",
        "Could not read the list of editions",
    ))
}

fn read_updates(iso: &str, index: u32) -> Result<UpdateList> {
    let out = self_command()?
        .args(["updates", "--json", "--iso", iso, "--index"])
        .arg(index.to_string())
        .output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("{}", err.trim()));
    }
    serde_json::from_slice(&out.stdout).context(t(
        "Güncelleme listesi çözülemedi",
        "Could not read the list of updates",
    ))
}

/// Kaynak ISO'nun yaninda, var olan bir dosyanin ustune yazmayan ad.
fn updated_iso_path(iso: &Path, kb: &str) -> PathBuf {
    let stem = iso.file_stem().unwrap_or_default().to_string_lossy();
    let mut path = iso.with_file_name(format!("{stem}-{kb}.iso"));
    let mut n = 2;
    while path.exists() {
        path = iso.with_file_name(format!("{stem}-{kb}-{n}.iso"));
        n += 1;
    }
    path
}

/// Formdan yalnizca yollari ve surumu alan, guncellemeden baska degisiklik
/// yapmayan yapilandirma.
fn update_config(form: &Form, kb: &str, out: &Path) -> BuildConfig {
    BuildConfig {
        out_iso: out.to_path_buf(),
        remove_apps: Vec::new(),
        telemetry: Vec::new(),
        purge: Vec::new(),
        latest_update: true,
        update_kb: Some(kb.to_string()),
        updates_dir: None,
        carlui: false,
        carlui_setup: None,
        carlui_wallpaper: false,
        power_plan: false,
        islc: false,
        startup_cleanup: false,
        powershell7: false,
        runtimes: false,
        drivers: false,
        tools: false,
        // Temizlik ve sikistirma asil olusturmada yapilir.
        cleanup_resetbase: false,
        recompress: None,
        unattend: UnattendCfg::default(),
        ..form.to_config()
    }
}

fn offer_name(o: &Offer) -> String {
    let (y, m, d) = o.date;
    let (kb, mb) = (&o.kb, o.size_mb);
    tr!(
        "{kb}  ·  {d:02}.{m:02}.{y}  ·  {mb} MB",
        "{kb}  ·  {y}-{m:02}-{d:02}  ·  {mb} MB"
    )
}

/// Yol kutusu ve "Seç" dugmesi; dugmeyle yol secildiyse true.
fn path_row(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    pick: impl FnOnce() -> Option<PathBuf>,
) -> bool {
    let size = egui::vec2(ui.available_width(), 32.0);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        let clicked = ui
            .add(look::button(icon::FOLDER, t("Seç", "Browse")))
            .clicked();
        let width = ui.available_width();
        ui.add(look::input(value).hint_text(hint).desired_width(width));
        if !clicked {
            return false;
        }
        match pick() {
            Some(p) => {
                *value = p.display().to_string();
                true
            }
            None => false,
        }
    })
    .inner
}

/// "MBR · FAT32 · BIOS + UEFI · CARL_WIN"
fn usb_summary(opt: &usb::Options) -> String {
    format!(
        "{}  ·  {}  ·  {}  ·  {}",
        if opt.gpt { "GPT" } else { "MBR" },
        if opt.ntfs { "NTFS" } else { "FAT32" },
        opt.target(),
        opt.clean_label()
    )
}

/// Alt surecin gunlugu; uyarilar turuncu, basarilar yesil.
fn log_lines(ui: &mut egui::Ui, log: &[String]) {
    egui::ScrollArea::both()
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for line in log {
                let color = if line.starts_with("[!]") {
                    look::ORANGE
                } else if line.starts_with("[+]") {
                    look::GREEN
                } else {
                    look::white(0.8)
                };
                let text = RichText::new(line).monospace().color(color);
                ui.add(egui::Label::new(text).selectable(true).extend());
            }
        });
}

/// Solda adi, sagda kutusu olan ayar satiri.
fn field(ui: &mut egui::Ui, name: &str, hint: &str, value: &mut String, password: bool) {
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(
                look::input(value)
                    .hint_text(hint)
                    .password(password)
                    .desired_width(260.0),
            );
        });
    });
}

/// Adi solda, acilir listesi sagda duran satir. Tiklanan secenegin sirasini dondurur.
fn pick(ui: &mut egui::Ui, name: &str, now: &str, options: &[String]) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt(name)
                .width(260.0)
                .height(320.0)
                .selected_text(now)
                .show_ui(ui, |ui| {
                    for (i, option) in options.iter().enumerate() {
                        if ui.selectable_label(option == now, option).clicked() {
                            clicked = Some(i);
                        }
                    }
                });
        });
    });
    clicked
}

/// Listenin ustundeki hazir secimler ve arama kutusu.
fn list_bar(
    ui: &mut egui::Ui,
    names: &[&str],
    now: Option<usize>,
    search: &mut String,
) -> Option<usize> {
    ui.horizontal(|ui| {
        let clicked = look::segments(ui, names, now, 112.0);
        look::search(ui, search);
        clicked
    })
    .inner
}

/// Elle konan katalogda sistemi bozacak islemler varsa soyler.
fn blocked_notice(ui: &mut egui::Ui, cat: &Catalog) {
    if cat.blocked.is_empty() {
        return;
    }
    let text = tr!(
        "Sistemi bozacağı için katalogdan çıkarılanlar:\n{}",
        "Left out of the catalog because they would break the system:\n{}",
        cat.blocked.join("\n")
    );
    look::notice(ui, icon::WARNING, look::ORANGE, &text, |_| {});
}

/// Katalog ogelerini kategoriye gore listeler. `off`: secilenler, yani kapatilan ya da
/// kaldirilan ogeler ve uygulanacak ek ayarlar (`Item::adds`).
/// `purge` verilirse kaldirilabilen ogeler Açık/Kapat/Kaldır secicisiyle cizilir.
fn item_list(
    ui: &mut egui::Ui,
    cat: &Catalog,
    os: Option<bool>,
    search: &str,
    off: &mut BTreeSet<String>,
    mut purge: Option<&mut BTreeSet<String>>,
) {
    let needle = search.trim().to_lowercase();
    let mut categories: Vec<&str> = Vec::new();
    for item in &cat.items {
        if !categories.contains(&item.category.as_str()) {
            categories.push(&item.category);
        }
    }
    let mut empty = true;
    for category in categories {
        let found = cat.items.iter().filter(|i| {
            i.category == category
                && fits(i, os)
                && (i.name.to_lowercase().contains(&needle)
                    || i.category.to_lowercase().contains(&needle))
        });
        let (choices, switches): (Vec<&Item>, Vec<&Item>) =
            found.partition(|i| purge.is_some() && !i.remove_actions.is_empty());
        if choices.is_empty() && switches.is_empty() {
            continue;
        }
        empty = false;
        look::section(ui, category);
        if let Some(purge) = purge.as_deref_mut() {
            for item in choices {
                let now = match (off.contains(&item.id), purge.contains(&item.id)) {
                    (false, _) => 0,
                    (true, false) => 1,
                    (true, true) => 2,
                };
                let tile = item_tile(item, now == 0);
                let Some(pick) = look::choice(
                    ui,
                    &tile,
                    &[t("Açık", "On"), t("Kapat", "Off"), t("Kaldır", "Remove")],
                    now,
                ) else {
                    continue;
                };
                set_member(off, &item.id, pick > 0);
                set_member(purge, &item.id, pick == 2);
            }
        }
        let tiles: Vec<_> = switches
            .iter()
            .map(|i| item_tile(i, switch_on(i, off)))
            .collect();
        if let Some(i) = look::tiles(ui, &tiles) {
            flip(switches[i], off);
        }
    }
    if empty {
        ui.add_space(12.0);
        look::dim(
            ui,
            t("Aramaya uyan öğe yok.", "Nothing matches your search."),
        );
    }
}

/// Ozellik secilince kapanir, ek ayar secilince acilir.
fn switch_on(item: &Item, picked: &BTreeSet<String>) -> bool {
    picked.contains(&item.id) == item.adds
}

/// Anahtara tiklaninca secimi cevirir.
fn flip(item: &Item, picked: &mut BTreeSet<String>) {
    let member = !picked.contains(&item.id);
    set_member(picked, &item.id, member);
}

fn set_member(set: &mut BTreeSet<String>, id: &str, member: bool) {
    if member {
        set.insert(id.to_string());
    } else {
        set.remove(id);
    }
}

fn item_tile(item: &Item, on: bool) -> look::Tile {
    let mut info = item.description.clone();
    if !item.breaks_if_removed.is_empty() {
        let lost = item.breaks_if_removed.join(", ");
        info = if item.adds {
            tr!(
                "{info}\n\nAçarsanız artık çalışmaz: {lost}.",
                "{info}\n\nStops working if you turn it on: {lost}."
            )
        } else {
            tr!(
                "{info}\n\nKapatırsanız artık çalışmaz: {lost}.",
                "{info}\n\nStops working if you turn it off: {lost}."
            )
        };
    }
    let mut tags = Vec::new();
    if item.adds {
        tags.push(t("Açınca uygulanır", "Applied when on").to_string());
    }
    if !item.applies_to.win10 {
        tags.push(t("Yalnızca Windows 11", "Windows 11 only").to_string());
    }
    if !item.applies_to.win11 {
        tags.push(t("Yalnızca Windows 10", "Windows 10 only").to_string());
    }
    if matches!(item.risk, Risk::Medium | Risk::High) {
        tags.push(format!("Risk: {}", item.risk.label()));
    }
    look::Tile {
        tag: tags.join("  ·  "),
        enabled: item.risk != Risk::Never,
        ..look::Tile::switch(&item.name, info.trim(), on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_round_trip_keeps_choices() {
        let apps = Catalog::from_str(catalog::BUILTIN_APPS).unwrap();
        let privacy = Catalog::from_str(catalog::BUILTIN_TELEMETRY).unwrap();
        let mut form = Form::new(&apps, &privacy);
        form.removed.remove("appx.bingnews");
        form.privacy.insert("sys.defender".into());
        form.purge.insert("sys.defender".into());
        form.edition_index = Some(6);
        form.user = "carl".into();
        form.power_plan = true;
        form.islc = true;
        (form.startup_cleanup, form.powershell7) = (true, true);
        (form.runtimes, form.drivers) = (true, true);
        form.tools = true;

        let json = serde_json::to_string(&form.to_config()).unwrap();
        let back = Form::from_config(serde_json::from_str(&json).unwrap(), &apps, &privacy);

        // Acik birakilan uygulama on ayarla geri kaldirilmamali.
        assert!(!back.removed.contains("appx.bingnews"));
        assert_eq!(back.removed, form.removed);
        assert_eq!(back.privacy, form.privacy);
        assert_eq!(back.purge, form.purge);
        assert_eq!(back.edition_index, Some(6));
        assert_eq!(back.user, "carl");
        assert!(back.tools && !back.first_logon().contains(&false));
    }

    #[test]
    fn switches_show_what_the_new_windows_will_do() {
        let cat = Catalog::from_str(catalog::BUILTIN_TELEMETRY).unwrap();
        let mouse = cat.find("perf.gaming").unwrap();
        let gpu = cat.find("perf.gpuscheduling").unwrap();
        let mut picked = BTreeSet::new();
        // Hicbir sey secilmediyse Windows'taki durum gorunur.
        assert!(switch_on(mouse, &picked) && !switch_on(gpu, &picked));
        flip(mouse, &mut picked);
        flip(gpu, &mut picked);
        assert!(!switch_on(mouse, &picked) && switch_on(gpu, &picked));
        assert_eq!(picked.len(), 2);
        flip(mouse, &mut picked);
        flip(gpu, &mut picked);
        assert!(picked.is_empty());
    }

    #[test]
    fn carlui_is_on_by_default_and_can_be_turned_off() {
        let apps = Catalog::from_str(catalog::BUILTIN_APPS).unwrap();
        let privacy = Catalog::from_str(catalog::BUILTIN_TELEMETRY).unwrap();
        let mut form = Form::new(&apps, &privacy);
        assert!(form.carlui && form.needs_unattend().is_none());
        form.unattend = false;
        assert!(form.needs_unattend().is_some());
        form.carlui = false;
        form.carlui_setup = r"C:\CarlUI-Setup.exe".into();
        assert!(form.needs_unattend().is_none());
        assert!(!form.to_config().wants_carlui());
        for performance in [false, true] {
            form.carlui = false;
            assert!(!form.is_carlui(&apps, &privacy, performance));
            form.use_carlui(&apps, &privacy, performance);
            assert!(form.carlui && form.unattend);
        }
    }

    #[test]
    fn language_follows_the_edition() {
        let apps = Catalog::from_str(catalog::BUILTIN_APPS).unwrap();
        let privacy = Catalog::from_str(catalog::BUILTIN_TELEMETRY).unwrap();
        let mut form = Form::new(&apps, &privacy);
        let list: Vec<ImageEntry> = serde_json::from_str(
            r#"[{"ImageIndex":1,"ImageName":"Home","ImageDescription":null,"Language":"de-DE"},
                {"ImageIndex":2,"ImageName":"Pro","ImageDescription":null}]"#,
        )
        .unwrap();
        form.edition_index = Some(1);
        form.use_language(&list);
        assert_eq!(form.locale, "de-DE");
        // Dili okunamayan surumde yazili olan kalir.
        form.edition_index = Some(2);
        form.use_language(&list);
        assert_eq!(form.locale, "de-DE");
        // Cok dilli surumde secilen dil korunur, bulunmayan dil varsayilana doner.
        let list: Vec<ImageEntry> = serde_json::from_str(
            r#"[{"ImageIndex":2,"ImageName":"Pro","ImageDescription":null,"Language":"en-US","Languages":"en-US,fr-FR"}]"#,
        )
        .unwrap();
        assert_eq!(list[0].languages(), ["en-US", "fr-FR"]);
        form.use_language(&list);
        assert_eq!(form.locale, "en-US");
        form.locale = "fr-FR".into();
        form.use_language(&list);
        assert_eq!(form.locale, "fr-FR");
    }

    #[test]
    fn carlui_performance_turns_on_every_extra() {
        let apps = Catalog::from_str(catalog::BUILTIN_APPS).unwrap();
        let privacy = Catalog::from_str(catalog::BUILTIN_TELEMETRY).unwrap();
        let mut form = Form::new(&apps, &privacy);
        form.use_carlui(&apps, &privacy, true);
        assert!(form.unattend && !form.first_logon().contains(&false));
        assert!(form.privacy.contains("sys.defender") && !form.purge.contains("sys.defender"));
        assert_eq!(form.purge.len(), 5);
        assert!(form.purge.is_subset(&form.privacy));
        assert!(form.is_carlui(&apps, &privacy, true));
        // Ayar dosyasindaki hazir secenek de ayni ogeleri kaldirir.
        let mut cfg = BuildConfig::sample();
        cfg.telemetry_preset = Some("carlui-performance".into());
        let loaded = Form::from_config(cfg, &apps, &privacy);
        assert_eq!(loaded.purge, form.purge);
        assert_eq!(loaded.privacy, form.privacy);
        form.purge.clear();
        assert!(!form.is_carlui(&apps, &privacy, true));
        form.use_carlui(&apps, &privacy, true);
        form.use_carlui(&apps, &privacy, false);
        assert!(form.purge.is_empty());
        assert_eq!(form.first_logon().iter().filter(|on| **on).count(), 1);
        assert!(!form.privacy.contains("sys.defender"));
        assert!(form.is_carlui(&apps, &privacy, false));
    }

    #[test]
    fn update_step_changes_nothing_else() {
        let apps = Catalog::from_str(catalog::BUILTIN_APPS).unwrap();
        let privacy = Catalog::from_str(catalog::BUILTIN_TELEMETRY).unwrap();
        let mut form = Form::new(&apps, &privacy);
        form.iso_in = r"Z:\yok\Windows.iso".into();
        form.edition_index = Some(4);
        form.purge.insert("sys.defender".into());
        form.unattend = true;
        form.power_plan = true;
        form.islc = true;
        (form.startup_cleanup, form.powershell7) = (true, true);
        (form.runtimes, form.drivers) = (true, true);
        form.user = "carl".into();

        let out = updated_iso_path(Path::new(&form.iso_in), "KB5066791");
        let cfg = update_config(&form, "KB5066791", &out);
        assert_eq!(cfg.out_iso, Path::new(r"Z:\yok\Windows-KB5066791.iso"));
        assert_eq!(cfg.edition_index, 4);
        assert!(cfg.latest_update && cfg.keep_single_edition);
        assert!(cfg.remove_apps.is_empty() && cfg.apps_preset.is_none());
        assert!(cfg.telemetry.is_empty() && cfg.telemetry_preset.is_none());
        assert!(cfg.purge.is_empty());
        assert!(!cfg.power_plan && !cfg.islc && !cfg.wants_carlui());
        assert!(!cfg.startup_cleanup && !cfg.powershell7 && !cfg.runtimes && !cfg.drivers);
        assert!(!cfg.unattend.enabled && cfg.unattend.local_account.is_none());
        // Asil olusturma guncellemeyi ikinci kez eklememeli.
        assert!(!form.to_config().latest_update);
    }
}
