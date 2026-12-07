//! Pencereli arayuz. Program argumansiz (ornegin cift tiklama ile) acilinca calisir.
//!
//! Arayuz agir isleri kendisi yapmaz: ayni exe'yi `editions` / `build` komutuyla
//! gizli bir alt surec olarak baslatir ve ciktisini gunluk olarak gosterir.

use crate::catalog::{self, Catalog, Item, Risk};
use crate::config::{BuildConfig, LocalAccountCfg, UnattendCfg};
use crate::dism::ImageEntry;
use crate::lang::{self, t, Lang};
use crate::look::{self, icon};
use crate::tr;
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
    let mut app = App::new()?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1040.0, 740.0])
            .with_min_inner_size([820.0, 540.0])
            .with_icon(look::window_icon()),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Carl Windows Builder",
        options,
        Box::new(move |cc| {
            look::install(&cc.egui_ctx);
            if let Some(path) = handover {
                app.take_over(&path, &cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = result {
        // Konsol kapali oldugu icin hatayi pencere olarak goster.
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Carl Windows Builder")
            .set_description(tr!(
                "Arayüz açılamadı: {e}",
                "Could not open the window: {e}"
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
}

/// Arka plandaki alt surecten gelen olaylar.
enum Event {
    Editions(Result<Vec<ImageEntry>, String>),
    Log(String),
    Finished(bool),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Idle,
    ReadingIso,
    Building,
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
    latest_update: bool,
    updates_dir: String,
    carlui_setup: String,
    carlui_wallpaper: bool,
    cleanup: bool,
    recompress: bool,
    unattend: bool,
    bypass_hw: bool,
    bypass_msa: bool,
    user: String,
    password: String,
    locale: String,
    label: String,
}

impl Form {
    fn new(apps: &Catalog, privacy: &Catalog) -> Self {
        Form {
            iso_in: String::new(),
            out_iso: String::new(),
            work_dir: r"C:\cwb-work".into(),
            edition_index: None,
            removed: preset(apps),
            privacy: preset(privacy),
            purge: BTreeSet::new(),
            latest_update: false,
            updates_dir: String::new(),
            carlui_setup: String::new(),
            carlui_wallpaper: false,
            cleanup: true,
            recompress: true,
            unattend: false,
            bypass_hw: false,
            bypass_msa: false,
            user: String::new(),
            password: String::new(),
            // ISO cogunlukla kullanicinin Windows'uyla ayni dildedir.
            locale: match Lang::of_windows() {
                Lang::Tr => "tr-TR",
                Lang::En => "en-US",
            }
            .into(),
            label: "CARL_WIN".into(),
        }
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
            latest_update: self.latest_update,
            updates_dir: opt_path(&self.updates_dir),
            carlui_setup: opt_path(&self.carlui_setup),
            carlui_wallpaper: self.carlui_wallpaper,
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
            purge: cfg.purge.into_iter().collect(),
            latest_update: cfg.latest_update,
            updates_dir: show(cfg.updates_dir),
            carlui_setup: show(cfg.carlui_setup),
            carlui_wallpaper: cfg.carlui_wallpaper,
            cleanup: cfg.cleanup_resetbase,
            recompress: cfg.recompress.is_some(),
            unattend: cfg.unattend.enabled,
            bypass_hw: cfg.unattend.bypass_hw_check,
            bypass_msa: cfg.unattend.bypass_microsoft_account,
            user,
            password,
            locale: cfg.unattend.locale,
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
        } else if !self.carlui_setup.trim().is_empty() && !self.unattend {
            Some(t("CarlUI'nin kurulabilmesi için Kurulum sekmesinde otomatik kurulum ayarlarını açın.", "To install CarlUI, turn on the automatic setup options on the Setup tab."))
        } else {
            None
        }
    }
}

struct App {
    apps: Catalog,
    privacy: Catalog,
    form: Form,
    editions: Vec<ImageEntry>,
    tab: Tab,
    search: String,
    elevated: bool,
    job: Job,
    log: Vec<String>,
    /// (basarili mi, mesaj)
    status: Option<(bool, String)>,
    confirm_build: bool,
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
            tab: Tab::Source,
            search: String::new(),
            elevated: util::is_elevated(),
            job: Job::Idle,
            log: Vec::new(),
            status: None,
            confirm_build: false,
            tx,
            rx,
        })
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

    fn poll(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Editions(Ok(list)) => {
                    self.job = Job::Idle;
                    let keep = self
                        .form
                        .edition_index
                        .filter(|i| list.iter().any(|e| e.index == *i));
                    self.form.edition_index = keep.or(list.first().map(|e| e.index));
                    self.status = Some((
                        true,
                        tr!(
                            "ISO okundu: {} sürüm var.",
                            "ISO read. Editions found: {}.",
                            list.len()
                        ),
                    ));
                    self.editions = list;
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
                Event::Finished(ok) => {
                    self.job = Job::Idle;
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
        let iso = self.form.iso_in.trim().to_string();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = read_editions(&iso).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::Editions(result));
            ctx.request_repaint();
        });
    }

    fn start_build(&mut self, ctx: &egui::Context, dry_run: bool) {
        self.log.clear();
        self.status = None;
        match self.spawn_build(ctx, dry_run) {
            Ok(()) => self.job = Job::Building,
            Err(e) => self.status = Some((false, format!("{e:#}"))),
        }
    }

    fn spawn_build(&mut self, ctx: &egui::Context, dry_run: bool) -> Result<()> {
        let cfg = self.form.to_config();
        util::ensure_dir(&cfg.work_dir)?;
        let cfg_path = cfg.work_dir.join("cwb-arayuz.json");
        cfg.save(&cfg_path)?;

        let mut cmd = self_command()?;
        cmd.arg("build").arg("--config").arg(&cfg_path);
        if dry_run {
            cmd.arg("--dry-run");
        }
        let spawned = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                let _ = std::fs::remove_file(&cfg_path);
                return Err(e).context(t("Derleme başlatılamadı", "Could not start the build"));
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
            // Dosyada yerel hesap parolasi olabilir; geride birakma.
            let _ = std::fs::remove_file(&cfg_path);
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
                let text = String::from_utf8_lossy(&buf);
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
            self.editions.clear();
            tr!("Profil yüklendi: {}", "Profile loaded: {}", path.display())
        });
        self.set_result(result);
    }

    // ---- Yonetici ----

    /// Yonetici olarak yeniden acar; o ana kadarki secimler yeni pencereye gecer.
    fn elevate(&mut self, ctx: &egui::Context) {
        let path = std::env::temp_dir().join(format!("cwb-{}.json", std::process::id()));
        let result = self
            .form
            .to_config()
            .save(&path)
            .and_then(|()| util::relaunch_elevated(&path));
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
                "ISO okumak ve oluşturmak için yönetici izni gerekir.",
                "Reading and building an ISO requires administrator rights.",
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
                self.editions.clear();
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

        look::section(ui, t("Windows sürümü", "Windows edition"));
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
            let list: Vec<_> = self
                .editions
                .iter()
                .map(|e| {
                    let name = e.name.as_deref().or(e.description.as_deref());
                    let on = self.form.edition_index == Some(e.index);
                    look::Tile {
                        radio: true,
                        ..look::Tile::switch(name.unwrap_or(t("(adsız)", "(unnamed)")), "", on)
                    }
                })
                .collect();
            if let Some(i) = look::tiles(ui, &list) {
                self.form.edition_index = Some(self.editions[i].index);
            }
            look::dim(
                ui,
                t(
                    "Yeni ISO'da yalnızca seçtiğiniz sürüm bulunur.",
                    "The new ISO contains only the edition you pick.",
                ),
            );
        }
        if read {
            self.read_iso(ui.ctx());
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

        look::section(ui, t("Çalışma klasörü", "Working folder"));
        look::card(ui, |ui| {
            path_row(ui, &mut self.form.work_dir, "", || {
                // Secilen klasorun icine ayri bir klasor: kullanicinin dosyalarina karismasin.
                rfd::FileDialog::new()
                    .pick_folder()
                    .map(|p| p.join("cwb-work"))
            });
            look::dim(
                ui,
                t(
                    "Geçici dosyalar için 30-40 GB boş alan gerekir.",
                    "Temporary files need 30-40 GB of free space.",
                ),
            );
        });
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
        let sets = [preset(&self.apps), BTreeSet::new(), selectable(&self.apps)];
        let names = [
            t("Önerilen", "Recommended"),
            t("Hepsi kalsın", "Keep all"),
            t("Hepsini kaldır", "Remove all"),
        ];
        let now = sets.iter().position(|s| *s == self.form.removed);
        if let Some(i) = list_bar(ui, &names, now, &mut self.search) {
            self.form.removed = sets[i].clone();
        }
        blocked_notice(ui, &self.apps);
        item_list(ui, &self.apps, &self.search, &mut self.form.removed, None);
    }

    fn system_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            t("Sistem ve gizlilik", "System and privacy"),
            t("Açık olanlar Windows'ta olduğu gibi kalır. Kapat çalışmasını durdurur, \
             Kaldır dosyalarını veya servisini de siler.", "Items that are on stay as they are in Windows. Off stops them from running, Remove also deletes their files or service."),
        );
        // "Tüm gizlilik" Update, Defender ve OneDrive'a dokunmaz.
        let private = self
            .privacy
            .items
            .iter()
            .filter(|i| i.risk.rank() < Risk::Medium.rank())
            .map(|i| i.id.clone())
            .collect();
        let sets = [preset(&self.privacy), BTreeSet::new(), private];
        let names = [
            t("Önerilen", "Recommended"),
            t("Hepsi açık", "All on"),
            t("Tüm gizlilik", "Full privacy"),
        ];
        let now = sets
            .iter()
            .position(|s| *s == self.form.privacy && self.form.purge.is_empty());
        if let Some(i) = list_bar(ui, &names, now, &mut self.search) {
            self.form.privacy = sets[i].clone();
            self.form.purge.clear();
        }
        blocked_notice(ui, &self.privacy);
        let f = &mut self.form;
        item_list(
            ui,
            &self.privacy,
            &self.search,
            &mut f.privacy,
            Some(&mut f.purge),
        );
    }

    fn setup_tab(&mut self, ui: &mut egui::Ui) {
        let f = &mut self.form;
        look::title(
            ui,
            t("Kurulum", "Setup"),
            t(
                "Windows kurulurken ve ilk açılışta yapılacaklar.",
                "What happens during Windows setup and at first sign-in.",
            ),
        );
        look::section(ui, t("Otomatik kurulum", "Automatic setup"));
        look::switch(
            ui,
            &mut f.unattend,
            t("Otomatik kurulum ayarları", "Automatic setup options"),
            t("ISO'ya autounattend.xml ekler. Dili ve Windows sürümünü kurulumda önceden seçer. \
             Disk seçimi yine size sorulur.", "Adds autounattend.xml to the ISO. The language and Windows edition are chosen for you during setup. You still pick the disk yourself."),
        );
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
                field(ui, t("Dil", "Windows language"), t("ISO'nun diliyle aynı olmalı", "Must match the ISO language"), &mut f.locale, false);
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

        look::section(ui, t("Güncellemeler", "Updates"));
        look::switch(
            ui,
            &mut f.latest_update,
            t("Windows'u son güncellemeyle hazırla", "Include the latest Windows update"),
            t("ISO'nuza uygun son toplu güncelleme Microsoft'tan indirilip eklenir. İndirme Windows 10 için \
             yaklaşık 730 MB, yeni Windows 11 sürümleri için 5 GB'tan fazladır. Windows 10, ücretsiz son güncelleme olan \
             Ekim 2025'te kalır. Windows 10'u 11'e ya da 23H2'yi 24H2'ye çevirmez; bunun için yeni ISO gerekir.", "Downloads the latest cumulative update for your ISO from Microsoft and adds it. The download is about 730 MB for Windows 10 and over 5 GB for recent Windows 11 versions. Windows 10 stops at October 2025, its last free update. This does not turn Windows 10 into 11 or 23H2 into 24H2; that needs a newer ISO."),
        );
        look::card(ui, |ui| {
            path_row(
                ui,
                &mut f.updates_dir,
                t("İsteğe bağlı", "Optional"),
                || rfd::FileDialog::new().pick_folder(),
            );
            look::dim(
                ui,
                t(
                    "Kendi güncelleme klasörünüz. İçindeki .msu ve .cab dosyaları ISO'ya eklenir.",
                    "Your own updates folder. The .msu and .cab files in it are added to the ISO.",
                ),
            );
        });

        look::section(ui, "CarlUI");
        look::card(ui, |ui| {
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
            look::dim(
                ui,
                t(
                    "CarlUI-Setup.exe dosyası. İlk açılışta kurulur.",
                    "The CarlUI-Setup.exe file. It is installed at first sign-in.",
                ),
            );
        });
        ui.add_enabled_ui(!f.carlui_setup.trim().is_empty(), |ui| {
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
                t("Kapatılacak sistem ayarı", "System items to turn off"),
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
                self.confirm_build = true;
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

        look::section(ui, t("Günlük", "Log"));
        look::card(ui, |ui| {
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
            egui::ScrollArea::both()
                .auto_shrink(false)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for line in &self.log {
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
        });
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        if !self.confirm_build {
            return;
        }
        let out = Path::new(self.form.out_iso.trim()).to_path_buf();
        let modal = egui::Modal::new("confirm".into()).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(
                RichText::new(t("ISO oluşturulsun mu?", "Build the ISO?")).font(look::bold(18.0)),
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
                if item.risk == Risk::High && self.form.privacy.contains(&item.id) {
                    let how = if self.form.purge.contains(&item.id) {
                        t("kaldırılacak", "will be removed")
                    } else {
                        t("kapatılacak", "will be turned off")
                    };
                    ui.colored_label(look::ORANGE, format!("{} {how}.", item.name));
                }
            }
            look::dim(
                ui,
                t(
                    "İşlem uzun sürebilir. Yeni ISO'yu önce sanal makinede deneyin.",
                    "This can take a while. Try the new ISO in a virtual machine first.",
                ),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add(look::primary(icon::PLAY, t("Başlat", "Start")))
                    .clicked()
                {
                    self.confirm_build = false;
                    self.start_build(ctx, false);
                }
                let cancel =
                    egui::Button::new(t("Vazgeç", "Cancel")).min_size([100.0, 36.0].into());
                if ui.add(cancel).clicked() {
                    self.confirm_build = false;
                }
            });
        });
        if modal.should_close() {
            self.confirm_build = false;
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            look::logo(ui, 24.0);
            ui.label(RichText::new("Carl Windows Builder").font(look::bold(14.5)));
        });
        ui.add_space(12.0);
        let count = |n: usize| if n == 0 { String::new() } else { n.to_string() };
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
                count(self.form.removed.len()),
            ),
            (
                Tab::System,
                icon::LOCK,
                t("Sistem", "System"),
                count(self.form.privacy.len()),
            ),
            (Tab::Setup, icon::GEAR, t("Kurulum", "Setup"), String::new()),
            (Tab::Build, icon::PLAY, t("Oluştur", "Build"), String::new()),
        ] {
            if look::nav(ui, g, name, &badge, self.tab == tab) {
                self.tab = tab;
                self.search.clear();
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let version = env!("CARGO_PKG_VERSION");
                look::dim(ui, &tr!("Sürüm {version}", "Version {version}"));
            });
            ui.add_enabled_ui(self.job == Job::Idle, |ui| {
                // Alttan yukari dizilir.
                let langs = [Lang::Tr, Lang::En];
                let now = langs.iter().position(|l| *l == lang::current());
                let width = ui.available_width() / 2.0;
                if let Some(i) = look::segments(ui, &["Türkçe", "English"], now, width) {
                    self.switch_language(langs[i]);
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

    fn status_bar(&mut self, ctx: &egui::Context) {
        let Some((ok, message)) = &self.status else {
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
            self.status = None;
        }
    }
}

fn page_frame(top: i8) -> egui::Frame {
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
        self.poll();

        // Derleme surerken kapanirsa imaj yarim mount kalir.
        if self.job == Job::Building && ctx.input(|i| i.viewport().close_requested()) {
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

        egui::SidePanel::left("tabs")
            .resizable(false)
            .exact_width(212.0)
            .frame(
                egui::Frame::new()
                    .fill(look::SIDEBAR)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| self.sidebar(ui));
        self.status_bar(ctx);

        egui::CentralPanel::default()
            .frame(page_frame(18))
            .show(ctx, |ui| {
                if self.tab == Tab::Build {
                    ui.set_max_width(look::WIDTH_MAX);
                    self.build_tab(ui);
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(self.tab as u8)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        // Kaydirma cubugu kartlarin ustune binmesin.
                        let width = (ui.available_width() - 10.0).min(look::WIDTH_MAX);
                        ui.set_max_width(width);
                        // Is surerken ayarlar degismesin.
                        ui.add_enabled_ui(self.job == Job::Idle, |ui| match self.tab {
                            Tab::Apps => self.apps_tab(ui),
                            Tab::System => self.system_tab(ui),
                            Tab::Setup => self.setup_tab(ui),
                            _ => self.source_tab(ui),
                        });
                        ui.add_space(12.0);
                    });
            });

        self.confirm_window(ctx);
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

fn preset(cat: &Catalog) -> BTreeSet<String> {
    crate::resolve_ids(cat, &[], &Some("recommended".to_string()))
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

/// Katalog ogelerini kategoriye gore listeler. `off`: kapatilan/kaldirilan ogeler.
/// `purge` verilirse kaldirilabilen ogeler Açık/Kapat/Kaldır secicisiyle cizilir.
fn item_list(
    ui: &mut egui::Ui,
    cat: &Catalog,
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
            .map(|i| item_tile(i, !off.contains(&i.id)))
            .collect();
        if let Some(i) = look::tiles(ui, &tiles) {
            set_member(off, &switches[i].id, tiles[i].on);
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
        info = tr!(
            "{info}\n\nArtık çalışmaz: {lost}.",
            "{info}\n\nStops working: {lost}."
        );
    }
    let mut tags = Vec::new();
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

        let json = serde_json::to_string(&form.to_config()).unwrap();
        let back = Form::from_config(serde_json::from_str(&json).unwrap(), &apps, &privacy);

        // Acik birakilan uygulama on ayarla geri kaldirilmamali.
        assert!(!back.removed.contains("appx.bingnews"));
        assert_eq!(back.removed, form.removed);
        assert_eq!(back.privacy, form.privacy);
        assert_eq!(back.purge, form.purge);
        assert_eq!(back.edition_index, Some(6));
        assert_eq!(back.user, "carl");
    }
}
