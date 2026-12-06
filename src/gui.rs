//! Pencereli arayuz. Program argumansiz (ornegin cift tiklama ile) acilinca calisir.
//!
//! Arayuz agir isleri kendisi yapmaz: ayni exe'yi `editions` / `build` komutuyla
//! gizli bir alt surec olarak baslatir ve ciktisini gunluk olarak gosterir.

use crate::catalog::{self, Catalog, Item, Risk};
use crate::config::{BuildConfig, LocalAccountCfg, UnattendCfg};
use crate::dism::ImageEntry;
use crate::look::{self, icon};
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
            .set_description(format!("Arayüz açılamadı: {e}"))
            .show();
        return Err(anyhow!("Arayuz acilamadi: {e}"));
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
            locale: "tr-TR".into(),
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
            Some("Önce Kaynak sekmesinden bir Windows ISO'su seçin.")
        } else if self.edition_index.is_none() {
            Some("Kaynak sekmesinden ISO'yu okutup bir sürüm (Home, Pro...) seçin.")
        } else if self.out_iso.trim().is_empty() {
            Some("Kaynak sekmesinden yeni ISO'nun kaydedileceği yeri seçin.")
        } else if self.work_dir.trim().is_empty() {
            Some("Kaynak sekmesinden bir çalışma klasörü seçin.")
        } else if !self.carlui_setup.trim().is_empty() && !self.unattend {
            Some("CarlUI'nin kurulabilmesi için Kurulum sekmesinde otomatik kurulum ayarlarını açın.")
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
        // Kataloglar exe'nin yanindaysa onlar, degilse gomulu olanlar.
        let exe = std::env::current_exe()?;
        let base = exe.parent().unwrap_or(Path::new("."));
        let apps = catalog::load_catalog("apps.json", catalog::BUILTIN_APPS, base)?;
        let privacy = catalog::load_catalog("telemetry.json", catalog::BUILTIN_TELEMETRY, base)?;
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
                    self.status = Some((true, format!("ISO okundu: {} sürüm var.", list.len())));
                    self.editions = list;
                }
                Event::Editions(Err(e)) => {
                    self.job = Job::Idle;
                    self.status = Some((false, format!("ISO okunamadı: {e}")));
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
                        (true, "İşlem bitti. Özet günlüğün sonunda.".into())
                    } else {
                        (
                            false,
                            "İşlem başarısız oldu. Nedeni günlüğün sonunda.".into(),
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
                return Err(e).context("Derleme başlatılamadı");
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
            .add_filter("Profil", &["json"])
            .set_file_name("carl-profil.json")
            .save_file()
        else {
            return;
        };
        let result = self
            .form
            .to_config()
            .save(&path)
            .map(|_| format!("Profil kaydedildi: {}", path.display()));
        self.set_result(result);
    }

    fn load_profile(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Profil", &["json"])
            .pick_file()
        else {
            return;
        };
        let result = BuildConfig::from_file(&path).map(|cfg| {
            self.form = Form::from_config(cfg, &self.apps, &self.privacy);
            self.editions.clear();
            format!("Profil yüklendi: {}", path.display())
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
            Err(e) => self.status = Some((false, format!("Seçimler taşınamadı: {e:#}"))),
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
            "ISO okumak ve oluşturmak için yönetici izni gerekir.",
            |ui| clicked = ui.button("Yönetici olarak aç").clicked(),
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
            "Kaynak",
            "Microsoft'tan indirdiğiniz ISO'yu seçin. Orijinal dosya değiştirilmez.",
        );
        self.admin_notice(ui);

        look::section(ui, "Windows ISO'su");
        let mut read = false;
        look::card(ui, |ui| {
            let before = self.form.iso_in.clone();
            let picked = path_row(ui, &mut self.form.iso_in, "Örnek: D:\\Win11.iso", || {
                rfd::FileDialog::new()
                    .add_filter("ISO", &["iso"])
                    .pick_file()
            });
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

        look::section(ui, "Windows sürümü");
        if self.editions.is_empty() {
            look::card(ui, |ui| {
                ui.horizontal(|ui| {
                    if self.job == Job::ReadingIso {
                        ui.spinner();
                        ui.label("ISO okunuyor...");
                        return;
                    }
                    let can_read = self.elevated && !self.form.iso_in.trim().is_empty();
                    read |= ui
                        .add_enabled(can_read, look::button(icon::REFRESH, "ISO'yu oku"))
                        .on_disabled_hover_text(
                            "ISO seçili olmalı ve program yönetici olarak açılmalı.",
                        )
                        .clicked();
                    match self.form.edition_index {
                        Some(i) => look::dim(ui, &format!("Profildeki sürüm: {i} numara.")),
                        None => look::dim(ui, "Sürümler (Home, Pro...) burada listelenir."),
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
                        ..look::Tile::switch(name.unwrap_or("(adsız)"), "", on)
                    }
                })
                .collect();
            if let Some(i) = look::tiles(ui, &list) {
                self.form.edition_index = Some(self.editions[i].index);
            }
            look::dim(ui, "Yeni ISO'da yalnızca seçtiğiniz sürüm bulunur.");
        }
        if read {
            self.read_iso(ui.ctx());
        }

        look::section(ui, "Yeni ISO nereye kaydedilsin?");
        look::card(ui, |ui| {
            path_row(
                ui,
                &mut self.form.out_iso,
                "Örnek: D:\\CarlWindows.iso",
                || {
                    rfd::FileDialog::new()
                        .add_filter("ISO", &["iso"])
                        .set_file_name("CarlWindows.iso")
                        .save_file()
                },
            );
        });

        look::section(ui, "Çalışma klasörü");
        look::card(ui, |ui| {
            path_row(ui, &mut self.form.work_dir, "", || {
                // Secilen klasorun icine ayri bir klasor: kullanicinin dosyalarina karismasin.
                rfd::FileDialog::new()
                    .pick_folder()
                    .map(|p| p.join("cwb-work"))
            });
            look::dim(ui, "Geçici dosyalar için 30-40 GB boş alan gerekir.");
        });
    }

    fn apps_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            "Uygulamalar",
            "Açık olanlar ISO'da kalır, kapattıklarınız kaldırılır.",
        );
        let sets = [preset(&self.apps), BTreeSet::new(), selectable(&self.apps)];
        let names = ["Önerilen", "Hepsi kalsın", "Hepsini kaldır"];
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
            "Sistem ve gizlilik",
            "Açık olanlar Windows'ta olduğu gibi kalır. Kapat çalışmasını durdurur, \
             Kaldır dosyalarını veya servisini de siler.",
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
        let names = ["Önerilen", "Hepsi açık", "Tüm gizlilik"];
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
            "Kurulum",
            "Windows kurulurken ve ilk açılışta yapılacaklar.",
        );
        look::section(ui, "Otomatik kurulum");
        look::switch(
            ui,
            &mut f.unattend,
            "Otomatik kurulum ayarları",
            "ISO'ya autounattend.xml ekler. Dili ve Windows sürümünü kurulumda önceden seçer. \
             Disk seçimi yine size sorulur.",
        );
        ui.add_enabled_ui(f.unattend, |ui| {
            look::switch(
                ui,
                &mut f.bypass_msa,
                "Microsoft hesabı zorunluluğunu atla",
                "Yerel hesapla kurulum yapılabilir. Yeni Windows 11 sürümlerinde etkisiz kalabilir.",
            );
            look::switch(
                ui,
                &mut f.bypass_hw,
                "Windows 11 donanım kontrolünü atla",
                "TPM, Secure Boot, işlemci ve RAM kontrolleri atlanır. Desteklenmeyen \
                 bilgisayarlar içindir.",
            );
            look::card(ui, |ui| {
                field(ui, "Dil", "ISO'nun diliyle aynı olmalı", &mut f.locale, false);
                field(ui, "Yerel kullanıcı adı", "İsteğe bağlı", &mut f.user, false);
                field(ui, "Parola", "İsteğe bağlı", &mut f.password, true);
            });
            if !f.password.is_empty() {
                look::notice(
                    ui,
                    icon::WARNING,
                    look::ORANGE,
                    "Parola, ISO'nun içine ve kaydettiğiniz profile düz metin olarak yazılır.",
                    |_| {},
                );
            }
        });

        look::section(ui, "Güncelleme klasörü");
        look::card(ui, |ui| {
            path_row(ui, &mut f.updates_dir, "İsteğe bağlı", || {
                rfd::FileDialog::new().pick_folder()
            });
            look::dim(ui, "İçindeki .msu ve .cab dosyaları ISO'ya eklenir.");
        });

        look::section(ui, "CarlUI");
        look::card(ui, |ui| {
            path_row(ui, &mut f.carlui_setup, "İsteğe bağlı", || {
                rfd::FileDialog::new()
                    .add_filter("Kurucu", &["exe"])
                    .pick_file()
            });
            look::dim(ui, "CarlUI-Setup.exe dosyası. İlk açılışta kurulur.");
        });
        ui.add_enabled_ui(!f.carlui_setup.trim().is_empty(), |ui| {
            look::switch(
                ui,
                &mut f.carlui_wallpaper,
                "CarlUI duvar kağıdını da uygula",
                "",
            );
        });

        look::section(ui, "ISO boyutu");
        look::switch(
            ui,
            &mut f.cleanup,
            "Bileşen deposunu temizle",
            "ISO küçülür. Eklenmiş güncellemeler sonradan kaldırılamaz.",
        );
        look::switch(
            ui,
            &mut f.recompress,
            "Yeniden sıkıştır",
            "ISO küçülür, oluşturma işlemi uzar.",
        );
    }

    fn build_tab(&mut self, ui: &mut egui::Ui) {
        look::title(
            ui,
            "Oluştur",
            "Deneme, neyin değişeceğini yeni ISO üretmeden raporlar.",
        );
        self.admin_notice(ui);
        let f = &self.form;
        let edition = self
            .editions
            .iter()
            .find(|e| Some(e.index) == f.edition_index)
            .and_then(|e| e.name.clone())
            .or(f.edition_index.map(|i| format!("{i} numaralı sürüm")))
            .unwrap_or_else(|| "Seçilmedi".into());
        ui.columns(3, |c| {
            look::stat(&mut c[0], "Sürüm", &edition);
            look::stat(
                &mut c[1],
                "Kaldırılacak uygulama",
                &f.removed.len().to_string(),
            );
            let system = match f.purge.len() {
                0 => f.privacy.len().to_string(),
                n => format!("{} ({n} kaldırılacak)", f.privacy.len()),
            };
            look::stat(&mut c[2], "Kapatılacak sistem ayarı", &system);
        });

        let problem = f.problem();
        if let Some(p) = problem.filter(|_| self.elevated) {
            look::notice(ui, icon::WARNING, look::ORANGE, p, |_| {});
        }
        let ready = self.elevated && problem.is_none() && self.job == Job::Idle;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(ready, look::primary(icon::PLAY, "ISO oluştur"))
                .clicked()
            {
                self.confirm_build = true;
            }
            let test = look::button(icon::TEST, "Deneme yap").min_size([120.0, 36.0].into());
            if ui.add_enabled(ready, test).clicked() {
                self.start_build(ui.ctx(), true);
            }
            if self.job == Job::Building {
                ui.spinner();
                ui.label("Çalışıyor. Uzun sürebilir, pencereyi kapatmayın.");
            } else if !self.log.is_empty()
                && ui
                    .add(look::button(icon::COPY, "Günlüğü kopyala"))
                    .clicked()
            {
                ui.ctx().copy_text(self.log.join("\n"));
            }
        });

        look::section(ui, "Günlük");
        look::card(ui, |ui| {
            if self.log.is_empty() {
                look::dim(ui, "İşlem başlayınca adımlar burada görünür.");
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
            ui.label(RichText::new("ISO oluşturulsun mu?").font(look::bold(18.0)));
            ui.label(format!("Kaydedilecek yer: {}", out.display()));
            if out.exists() {
                ui.colored_label(look::RED, "Bu dosya zaten var ve üzerine yazılacak.");
            }
            for item in &self.privacy.items {
                if item.risk == Risk::High && self.form.privacy.contains(&item.id) {
                    let how = if self.form.purge.contains(&item.id) {
                        "kaldırılacak"
                    } else {
                        "kapatılacak"
                    };
                    ui.colored_label(look::ORANGE, format!("{} {how}.", item.name));
                }
            }
            look::dim(
                ui,
                "İşlem uzun sürebilir. Yeni ISO'yu önce sanal makinede deneyin.",
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(look::primary(icon::PLAY, "Başlat")).clicked() {
                    self.confirm_build = false;
                    self.start_build(ctx, false);
                }
                let cancel = egui::Button::new("Vazgeç").min_size([100.0, 36.0].into());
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
            (Tab::Source, icon::DISC, "Kaynak", String::new()),
            (
                Tab::Apps,
                icon::APPS,
                "Uygulamalar",
                count(self.form.removed.len()),
            ),
            (
                Tab::System,
                icon::LOCK,
                "Sistem",
                count(self.form.privacy.len()),
            ),
            (Tab::Setup, icon::GEAR, "Kurulum", String::new()),
            (Tab::Build, icon::PLAY, "Oluştur", String::new()),
        ] {
            if look::nav(ui, g, name, &badge, self.tab == tab) {
                self.tab = tab;
                self.search.clear();
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                look::dim(ui, concat!("Sürüm ", env!("CARGO_PKG_VERSION")));
            });
            ui.add_enabled_ui(self.job == Job::Idle, |ui| {
                // Alttan yukari dizilir.
                if look::nav(ui, icon::SAVE, "Profili kaydet", "", false) {
                    self.save_profile();
                }
                if look::nav(ui, icon::OPEN, "Profil yükle", "", false) {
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
                            close = ui.add(look::button(icon::CLOSE, "Kapat")).clicked();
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
            self.status = Some((false, "İşlem sürüyor, bitmeden pencere kapatılamaz.".into()));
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
        .creation_flags(util::CREATE_NO_WINDOW);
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
    serde_json::from_slice(&out.stdout).context("Sürüm listesi çözülemedi")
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
        let clicked = ui.add(look::button(icon::FOLDER, "Seç")).clicked();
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
    let text = format!(
        "Sistemi bozacağı için katalogdan çıkarılanlar:\n{}",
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
                let Some(pick) = look::choice(ui, &tile, &["Açık", "Kapat", "Kaldır"], now)
                else {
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
        look::dim(ui, "Aramaya uyan öğe yok.");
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
        info = format!("{info}\n\nArtık çalışmaz: {lost}.");
    }
    let mut tags = Vec::new();
    if !item.applies_to.win10 {
        tags.push("Yalnızca Windows 11".to_string());
    }
    if !item.applies_to.win11 {
        tags.push("Yalnızca Windows 10".to_string());
    }
    if matches!(item.risk, Risk::Medium | Risk::High) {
        tags.push(format!("Risk: {}", item.risk.label_tr()));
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
