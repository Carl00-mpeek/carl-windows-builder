//! Carl Windows Builder (cwb) - stok Windows 10/11 ISO'sundan ozellestirilmis
//! ISO ureten komut satiri araci.
//!
//! Kapsam: debloat (uygulama/capability/feature kaldirma), gizlilik/telemetri
//! politikalari, istege bagli Update/Defender/OneDrive kapatma ya da kaldirma,
//! guncelleme entegrasyonu, CarlUI ekleme, autounattend ve ISO uretimi. Sistemi
//! bozacak islemler guard.rs tarafindan engellenir.

mod apply;
mod carlui;
mod catalog;
mod config;
mod dism;
mod extras;
mod guard;
mod gui;
mod image;
mod iso;
mod lang;
mod latest;
mod locales;
mod look;
mod peek;
mod plan;
mod registry;
mod selfupdate;
mod tools;
mod updates;
mod usb;
mod util;
mod winver;

use crate::lang::t;
use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};

pub fn now_string() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

#[derive(Parser)]
#[command(
    name = "cwb",
    version,
    about = "Carl Windows Builder - Windows ISO ozellestirici"
)]
struct Cli {
    /// Cikti dili / output language.
    #[arg(long, global = true, value_enum)]
    lang: Option<lang::Lang>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Arayuzu ac (argumansiz calistirmakla ayni).
    Gui {
        /// Bu profili yukle ve dosyayi sil (yonetici olarak yeniden acilista).
        #[arg(long, hide = true)]
        handover: Option<PathBuf>,
    },
    /// Open CarlUI Tools: memory integrity, performance settings, Store apps
    Tools {
        /// Ayarlari degisecek kullanicinin SID'i (yonetici olarak yeniden acilista).
        #[arg(long, hide = true)]
        user: Option<String>,
        /// Kurulu kopyayi kaldir (Ayarlar > Uygulamalar bunu calistirir).
        #[arg(long, hide = true)]
        uninstall: bool,
    },
    /// ISO/WIM icindeki edition listesini goster.
    Editions {
        #[arg(long)]
        iso: Option<PathBuf>,
        #[arg(long)]
        wim: Option<PathBuf>,
        /// Listeyi JSON olarak yaz.
        #[arg(long)]
        json: bool,
    },
    /// Secili index icin surum bilgisi.
    Inspect {
        #[arg(long)]
        iso: Option<PathBuf>,
        #[arg(long)]
        wim: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        index: u32,
    },
    /// Find Windows updates for an ISO at Microsoft
    Updates {
        #[arg(long)]
        iso: Option<PathBuf>,
        #[arg(long)]
        wim: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        index: u32,
        #[arg(long)]
        json: bool,
    },
    /// Uygulama/ozellik katalogunu listele.
    Apps,
    /// Telemetri/gizlilik katalogunu listele.
    Telemetry,
    /// Ornek build yapilandirmasi yaz.
    SampleConfig {
        #[arg(long, default_value = "build.json")]
        out: PathBuf,
    },
    /// Tam pipeline: ISO -> ozellestirilmis ISO.
    Build {
        #[arg(long)]
        config: PathBuf,
        /// Hicbir degisiklik yapma; yalnizca plani uret.
        #[arg(long)]
        dry_run: bool,
        /// Accept the license terms of the third-party software used (see THIRD-PARTY.md)
        #[arg(long)]
        accept_licenses: bool,
    },
    /// List USB drives a Windows ISO can be written to
    UsbList {
        /// USB sabit diskleri de goster.
        #[arg(long)]
        all: bool,
    },
    /// Write a Windows ISO to a USB drive (ERASES the drive)
    UsbWrite {
        /// Disk numarasi (usb-list).
        #[arg(long)]
        disk: u32,
        /// Diskin bayt olarak boyutu (usb-list); bellek degistirildiyse durur.
        #[arg(long)]
        size: u64,
        #[arg(long)]
        iso: PathBuf,
        /// GPT (yalnizca UEFI); yoksa MBR (BIOS + UEFI).
        #[arg(long)]
        gpt: bool,
        /// NTFS; yoksa FAT32.
        #[arg(long)]
        ntfs: bool,
        #[arg(long, default_value = "CARL_WIN")]
        label: String,
        /// Hizli degil tam bicimlendir.
        #[arg(long)]
        full_format: bool,
        /// Diskteki her seyin silinecegini onayla.
        #[arg(long)]
        yes: bool,
    },
    /// Kesinti sonrasi yarim kalan mount noktalarini temizle.
    Cleanup {
        /// Yarida kalan islemin calisma klasoru.
        #[arg(long, default_value = r"C:\cwb-work")]
        work_dir: PathBuf,
    },
}

fn main() {
    lang::init();
    if let Err(e) = real_main() {
        util::warn(&tr!("HATA: {e:#}", "ERROR: {e:#}"));
        std::process::exit(1);
    }
}

fn real_main() -> Result<()> {
    // Argumansiz (cift tiklama): yardim yazip aninda kapanmak yerine arayuzu ac.
    if std::env::args_os().len() <= 1 {
        // Yeni Windows'ta kurulu kopya.
        if tools::is_tools_exe() {
            return tools::run(None);
        }
        return gui::run(None);
    }
    let cli = Cli::parse();
    if let Some(l) = cli.lang {
        lang::set(l);
    }
    execute(cli.cmd)
}

fn execute(cmd: Cmd) -> Result<()> {
    match cmd {
        Cmd::Gui { handover } => gui::run(handover),
        Cmd::Tools { uninstall, .. } if uninstall => tools::uninstall(),
        Cmd::Tools { user, .. } => tools::run(user),
        Cmd::Editions { iso, wim, json } => cmd_editions(iso, wim, json),
        Cmd::Inspect { iso, wim, index } => cmd_inspect(iso, wim, index),
        Cmd::Updates {
            iso,
            wim,
            index,
            json,
        } => cmd_updates(iso, wim, index, json),
        Cmd::Apps => cmd_print_catalog("apps.json", catalog::BUILTIN_APPS),
        Cmd::Telemetry => cmd_print_catalog("telemetry.json", catalog::BUILTIN_TELEMETRY),
        Cmd::SampleConfig { out } => {
            config::BuildConfig::write_sample(&out)?;
            util::ok(&tr!(
                "Ornek yapilandirma yazildi: {}",
                "Sample configuration written: {}",
                out.display()
            ));
            Ok(())
        }
        Cmd::Build {
            config,
            dry_run,
            accept_licenses,
        } => {
            if !dry_run && !accept_licenses {
                return Err(anyhow!(tr!(
                    "ISO olusturmak icin ucuncu taraf yazilimlarin lisans kosullarini kabul etmelisiniz. Kosullar: {}\nKabul ediyorsaniz komuta --accept-licenses ekleyin.",
                    "To build an ISO you must accept the license terms of the third-party software. Terms: {}\nIf you accept them, add --accept-licenses to the command.",
                    extras::LICENSES_URL
                )));
            }
            run_build(&config, dry_run)
        }
        Cmd::UsbList { all } => {
            for d in usb::list(all)? {
                println!("{:>3}  {}", d.number, d.label());
            }
            Ok(())
        }
        Cmd::UsbWrite {
            disk,
            size,
            iso,
            gpt,
            ntfs,
            label,
            full_format,
            yes,
        } => {
            require_admin()?;
            if !yes {
                return Err(anyhow!(tr!(
                    "Diskteki her sey silinecek. Onayliyorsaniz komuta --yes ekleyin.",
                    "Everything on the disk will be erased. If you agree, add --yes to the command."
                )));
            }
            let opt = usb::Options {
                gpt,
                ntfs,
                label,
                full_format,
            };
            usb::write(disk, size, &iso, &opt)
        }
        Cmd::Cleanup { work_dir } => {
            require_admin()?;
            if work_dir.is_dir() {
                let _lock = image::WorkDirs::lock(&work_dir)?;
                dism::discard_leftover(&work_dir.join("mnt"))?;
            }
            dism::cleanup_mountpoints()?;
            util::ok(t("Mount noktalari temizlendi.", "Mount points cleaned up."));
            Ok(())
        }
    }
}

fn base_dir() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// --iso verilmisse mount edip install.wim yolunu (ve dismount gerekip gerekmedigini) dondurur.
fn resolve_wim(iso: Option<PathBuf>, wim: Option<PathBuf>) -> Result<(PathBuf, Option<PathBuf>)> {
    if let Some(w) = wim {
        return Ok((w, None));
    }
    if let Some(iso) = iso {
        let drive = image::mount_iso(&iso)?;
        let w = PathBuf::from(format!("{drive}\\sources\\install.wim"));
        let w = if w.exists() {
            w
        } else {
            PathBuf::from(format!("{drive}\\sources\\install.esd"))
        };
        return Ok((w, Some(iso)));
    }
    Err(anyhow!(tr!(
        "--iso veya --wim belirtilmeli",
        "Specify --iso or --wim"
    )))
}

fn cmd_editions(iso: Option<PathBuf>, wim: Option<PathBuf>, json: bool) -> Result<()> {
    let (w, iso_to_dismount) = resolve_wim(iso, wim)?;
    let res = dism::get_editions(&w);
    if let Some(iso) = iso_to_dismount {
        let _ = image::dismount_iso(&iso);
    }
    let editions = res?;
    if json {
        println!("{}", serde_json::to_string(&editions)?);
        return Ok(());
    }
    println!("{}", tr!("Index  Ad", "Index  Name"));
    println!("-----  --");
    for e in editions {
        println!(
            "{:>5}  {}",
            e.index,
            e.name.or(e.description).unwrap_or_default()
        );
    }
    Ok(())
}

fn cmd_inspect(iso: Option<PathBuf>, wim: Option<PathBuf>, index: u32) -> Result<()> {
    let (w, iso_to_dismount) = resolve_wim(iso, wim)?;
    let res = dism::get_image_detail(&w, index);
    if let Some(iso) = iso_to_dismount {
        let _ = image::dismount_iso(&iso);
    }
    let d = res?;
    println!(
        "{}",
        tr!(
            "Ad            : {}",
            "Name          : {}",
            d.name.unwrap_or_default()
        )
    );
    println!(
        "{}",
        tr!(
            "Surum         : {}",
            "Version       : {}",
            d.version.unwrap_or_default()
        )
    );
    println!("Build         : {}", jval(&d.build));
    println!("SpBuild (UBR) : {}", jval(&d.sp_build));
    println!("EditionId     : {}", d.edition_id.unwrap_or_default());
    println!(
        "{}",
        tr!(
            "Tur           : {}",
            "Type          : {}",
            d.installation_type.unwrap_or_default()
        )
    );
    println!(
        "{}",
        tr!(
            "Urun          : {}",
            "Product       : {}",
            d.product_name.unwrap_or_default()
        )
    );
    println!("{}", tr!("\nNot: DisplayVersion ve kesin UBR icin imaj mount edilip offline registry okunur ('build' sirasinda yapilir).", "\nNote: DisplayVersion and the exact UBR are read from the mounted image's registry (done during 'build')."));
    Ok(())
}

fn cmd_updates(iso: Option<PathBuf>, wim: Option<PathBuf>, index: u32, json: bool) -> Result<()> {
    require_admin()?;
    let (w, iso_to_dismount) = resolve_wim(iso, wim)?;
    let res = peek::version(&w, index);
    if let Some(iso) = iso_to_dismount {
        let _ = image::dismount_iso(&iso);
    }
    let (ver, arch) = res?;
    let list = latest::list(&ver, arch)?;
    if json {
        println!("{}", serde_json::to_string(&list)?);
        return Ok(());
    }
    println!("{}", list.version);
    if list.offers.is_empty() {
        util::ok(t(
            "Imaj zaten guncel, eklenecek guncelleme yok.",
            "The image is already up to date, nothing to add.",
        ));
    }
    for o in &list.offers {
        let (y, m, d) = o.date;
        println!("{}  {y}-{m:02}-{d:02}  {} MB", o.kb, o.size_mb);
    }
    Ok(())
}

fn jval(v: &Option<serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::Number(n)) => n.to_string(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => "-".to_string(),
    }
}

fn cmd_print_catalog(name: &str, builtin: &str) -> Result<()> {
    let cat = catalog::load_catalog(name, builtin, &base_dir())?;
    println!(
        "{}",
        tr!(
            "{} ({} oge)\n",
            "{} ({} items)\n",
            cat.title,
            cat.items.len()
        )
    );
    println!(
        "{}",
        tr!(
            "{:<26} {:<8} {:<4} ad",
            "{:<26} {:<8} {:<4} name",
            "id",
            "risk",
            "var"
        )
    );
    for it in &cat.items {
        println!(
            "{:<26} {:<8} {:<4} {}",
            it.id,
            it.risk.label(),
            if it.default_selected { "[x]" } else { "[ ]" },
            it.name
        );
    }
    if !cat.presets.is_empty() {
        println!("{}", tr!("\nOn ayarlar:", "\nPresets:"));
        for p in &cat.presets {
            println!(
                "{}",
                tr!(
                    "  {} ({}): {} oge",
                    "  {} ({}): {} items",
                    p.id,
                    p.name,
                    p.select.len()
                )
            );
        }
    }
    Ok(())
}

/// Hazir secenegin kapatmakla kalmayip kaldirdigi ogeler.
fn preset_remove(cat: &catalog::Catalog, preset: &Option<String>) -> Vec<String> {
    let found = cat.presets.iter().find(|p| Some(&p.id) == preset.as_ref());
    let removable = |id: &&String| cat.find(id).is_some_and(|i| !i.remove_actions.is_empty());
    found.map_or_else(Vec::new, |p| {
        p.remove.iter().filter(removable).cloned().collect()
    })
}

/// id listesini preset ile birlestirir.
fn resolve_ids(
    cat: &catalog::Catalog,
    explicit: &[String],
    preset: &Option<String>,
) -> Vec<String> {
    let mut ids: Vec<String> = explicit.to_vec();
    if let Some(pid) = preset {
        if let Some(p) = cat.presets.iter().find(|p| &p.id == pid) {
            for s in &p.select {
                if !ids.contains(s) {
                    ids.push(s.clone());
                }
            }
        }
    }
    ids
}

fn require_admin() -> Result<()> {
    if !util::is_elevated() {
        return Err(anyhow!(tr!("Bu islem yonetici (Administrator) haklari gerektirir. cwb'yi yukseltilmis bir konsoldan calistirin.", "This requires administrator rights. Run cwb from an elevated console."
        )));
    }
    Ok(())
}

fn run_build(config_path: &Path, dry_run: bool) -> Result<()> {
    let mut cfg = config::BuildConfig::from_file(config_path)?;

    // --- On kontroller ---
    util::step(t("On kontroller", "Initial checks"));
    require_admin()?;
    if !cfg.iso_in.exists() {
        return Err(anyhow!(tr!(
            "Girdi ISO bulunamadi: {}",
            "Source ISO not found: {}",
            cfg.iso_in.display()
        )));
    }
    if let (Ok(a), Ok(b)) = (cfg.iso_in.canonicalize(), cfg.out_iso.canonicalize()) {
        if a == b {
            return Err(anyhow!(tr!(
                "Cikti ISO, orijinal ISO ile ayni dosya olamaz: {}",
                "The new ISO cannot be the same file as the original: {}",
                cfg.out_iso.display()
            )));
        }
    }
    extras::check(&cfg)?;
    if dism::using_adk_dism() {
        util::ok(t(
            "ADK DISM bulundu (surum uyumu icin iyi).",
            "ADK DISM found (good for version compatibility).",
        ));
    } else {
        util::warn(t("ADK DISM bulunamadi; sistem DISM'i kullanilacak. Win11 24H2+ imajlarda sorun cikarsa ADK Deployment Tools kurun.", "ADK DISM not found; using the system DISM. If Win11 24H2+ images cause trouble, install ADK Deployment Tools."));
    }

    let base = base_dir();
    let apps_cat = catalog::load_catalog("apps.json", catalog::BUILTIN_APPS, &base)?;
    let tel_cat = catalog::load_catalog("telemetry.json", catalog::BUILTIN_TELEMETRY, &base)?;
    let app_ids = resolve_ids(&apps_cat, &cfg.remove_apps, &cfg.apps_preset);
    let mut tel_ids = resolve_ids(&tel_cat, &cfg.telemetry, &cfg.telemetry_preset);
    cfg.purge
        .extend(preset_remove(&tel_cat, &cfg.telemetry_preset));
    for id in &cfg.purge {
        if !tel_ids.contains(id) {
            tel_ids.push(id.clone());
        }
    }
    for why in apps_cat.blocked.iter().chain(&tel_cat.blocked) {
        util::warn(&tr!(
            "Sistemi bozacagi icin katalogdan cikarildi: {why}",
            "Left out of the catalog because it would break the system: {why}"
        ));
    }

    // --- Calisma klasorleri ---
    let work = image::WorkDirs::create(&cfg.work_dir)?;
    let _lock = image::WorkDirs::lock(&work.root)?;
    if dism::discard_leftover(&work.mnt)? {
        util::ok(t(
            "Onceki islemin kalintisi temizlendi.",
            "The earlier build was cleared.",
        ));
    }
    // Indirilemiyorsa uzun islem baslamadan belli olsun.
    if cfg.islc && !dry_run {
        extras::download_islc(&cfg.work_dir)?;
    }
    if cfg.powershell7 && !dry_run {
        extras::download_powershell7(&cfg.work_dir)?;
    }
    if cfg.runtimes && !dry_run {
        extras::download_runtimes(&cfg.work_dir)?;
    }
    if cfg.carlui && cfg.carlui_setup.is_none() && !dry_run {
        cfg.carlui_setup = Some(extras::download_carlui(&cfg.work_dir)?);
    }

    // --- ISO mount + cikar ---
    util::step(t(
        "ISO mount ediliyor ve icerik calisma klasorune kopyalaniyor",
        "Mounting the ISO and copying its contents to the working folder",
    ));
    let drive = image::mount_iso(&cfg.iso_in)?;
    let extract_res = image::extract_iso(&drive, &work.iso_extract);
    let _ = image::dismount_iso(&cfg.iso_in);
    extract_res?;
    util::ok(&tr!(
        "ISO icerigi: {}",
        "ISO contents: {}",
        work.iso_extract.display()
    ));

    // --- install.wim hazirla ---
    let sources = work.sources();
    let (mut wim, mut mount_index) =
        image::prepare_install_wim(&sources, cfg.edition_index, &work.scratch)?;

    if cfg.keep_single_edition && mount_index != 1 {
        util::step(t(
            "Tek edition birakiliyor (digerleri cikariliyor)",
            "Keeping a single edition (dropping the others)",
        ));
        image::keep_single_edition(&wim, mount_index, &work.scratch)?;
        mount_index = 1;
        wim = sources.join("install.wim");
    }

    // --- WIM mount ---
    util::step(&tr!(
        "WIM mount ediliyor (index {mount_index})",
        "Mounting the WIM (index {mount_index})"
    ));
    dism::mount(&wim, mount_index, &work.mnt, &work.scratch)?;

    // Bu noktadan sonra hata olursa mount'u discard etmeye calis.
    let result = build_inner(
        &cfg,
        &work,
        &wim,
        mount_index,
        &apps_cat,
        &tel_cat,
        &app_ids,
        &tel_ids,
        dry_run,
    );

    if let Err(e) = &result {
        // Commit'ten sonraki hatalarda (ISO yazimi gibi) imaj zaten ayrilmistir;
        // /Discard o zaman "Error: 50" verir.
        if !work.mnt.join("Windows").exists() {
            return result;
        }
        util::warn(&tr!(
            "Hata olustu, mount discard ediliyor: {e:#}",
            "An error occurred, discarding the mount: {e:#}"
        ));
        let _ = dism::unmount(&work.mnt, false);
        return result.map(|_| ());
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn build_inner(
    cfg: &config::BuildConfig,
    work: &image::WorkDirs,
    wim: &Path,
    mount_index: u32,
    apps_cat: &catalog::Catalog,
    tel_cat: &catalog::Catalog,
    app_ids: &[String],
    tel_ids: &[String],
    dry_run: bool,
) -> Result<()> {
    // --- Surum tespiti ---
    let version_summary;
    let (is_win11, build);
    let version;
    {
        let mut hives = registry::OfflineHives::new(&work.mnt);
        let ver = winver::detect(&mut hives)?;
        version_summary = ver.summary();
        is_win11 = ver.is_win11();
        build = ver.current_build;
        util::ok(&tr!("Imaj: {}", "Image: {}", version_summary));
        let verdict = winver::check_outdated(&ver);
        util::info(&verdict.message);
        if verdict.outdated && cfg.updates_dir.is_none() && !cfg.latest_update {
            util::warn(t("Imaj guncel degil ve guncelleme klasoru verilmemis. Temizlemeden ONCE guncelleme entegre etmeniz onerilir.", "The image is out of date and no updates folder was given. Adding updates BEFORE cleanup is recommended."));
        }
        version = ver;
        // hive'lar burada drop olup unload edilir (guncelleme adimindan once).
    }

    let mut report = plan::Report::new(version_summary.clone(), dry_run);

    // --- Guncelleme entegrasyonu (SOKUMDEN ONCE) ---
    if cfg.latest_update {
        let kb = cfg.update_kb.as_deref();
        add_latest_update(&version, work, kb, dry_run, &mut report)?;
    }
    if let Some(updir) = &cfg.updates_dir {
        util::step(t(
            "Guncelleme entegrasyonu (sokumden once)",
            "Adding updates (before removals)",
        ));
        if dry_run {
            util::info(&tr!(
                "[dry-run] {} klasorundeki paketler eklenecekti.",
                "[dry-run] Packages in {} would be added.",
                updir.display()
            ));
            report.add(
                "updates",
                t("Guncelleme entegrasyonu", "Adding updates"),
                plan::Status::Planned,
                &updir.display().to_string(),
            );
        } else {
            let n = updates::integrate_dir(&work.mnt, updir, &work.scratch)?;
            util::ok(&tr!(
                "{n} guncelleme paketi eklendi.",
                "Update packages added: {n}."
            ));
            report.add(
                "updates",
                t("Guncelleme entegrasyonu", "Adding updates"),
                plan::Status::Done,
                &tr!("{n} paket", "{n} package(s)"),
            );
        }
    }

    // --- Provisioned AppX listesi ---
    util::step(t(
        "Imajdaki provisioned AppX paketleri okunuyor",
        "Reading the provisioned AppX packages in the image",
    ));
    let appx = dism::get_provisioned_appx(&work.mnt)?;
    util::info(&tr!(
        "{} provisioned paket bulundu.",
        "Provisioned packages found: {}.",
        appx.len()
    ));

    // --- Soküm + registry tweak uygula ---
    {
        let mut hives = registry::OfflineHives::new(&work.mnt);
        hives.load_all()?;
        let mut applier = apply::Applier::new(&work.mnt, &mut hives, appx, dry_run);

        util::step(t("Uygulama/ozellik kaldirma", "Removing apps and features"));
        apply_selected(
            &mut applier,
            apps_cat,
            app_ids,
            &[],
            is_win11,
            build,
            &mut report,
        );

        util::step(t(
            "Telemetri / gizlilik ayarlari",
            "Telemetry / privacy settings",
        ));
        apply_selected(
            &mut applier,
            tel_cat,
            tel_ids,
            &cfg.purge,
            is_win11,
            build,
            &mut report,
        );

        // Applier (ve &mut hives borrow'u) burada biter.
        drop(applier);

        if !dry_run && extras::delivery_later(cfg, tel_ids) && hives.service_exists("DoSvc") {
            hives.set_service_start("DoSvc", 2)?;
        }

        // --- CarlUI stage (mount hala acikken) ---
        if cfg.wants_carlui() {
            util::step(t(
                "CarlUI kurucusu imaja ekleniyor",
                "Adding the CarlUI installer to the image",
            ));
            let name = t("CarlUI ekleme", "Adding CarlUI");
            match &cfg.carlui_setup {
                Some(setup) if !dry_run => {
                    carlui::stage_carlui(&work.mnt, setup)?;
                    util::ok("CarlUI-Setup.exe -> Windows\\Setup\\Files");
                    report.add("carlui", name, plan::Status::Done, "");
                }
                setup => {
                    let source = match setup {
                        Some(p) => p.display().to_string(),
                        None => {
                            t("son surum indirilecek", "latest release, to be downloaded").into()
                        }
                    };
                    report.add("carlui", name, plan::Status::Planned, &source);
                }
            }
        }

        // --- Fotograf Goruntuleyicisi ve varsayilan uygulamalar ---
        if !dry_run {
            if let Err(e) = extras::enable_photo_viewer(&mut hives) {
                util::warn(&tr!(
                    "Fotograf Goruntuleyicisi acilamadi: {e}",
                    "Could not turn on Photo Viewer: {e}"
                ));
            }
            if cfg.unattend.enabled {
                extras::stage_defaults(&work.mnt)?;
            }
        }

        // --- Ilk acilis betigi: guc plani, ISLC, Update ---
        if extras::first_logon_command(cfg, tel_ids).is_some() {
            util::step(t(
                "Ilk acilis betigi imaja ekleniyor",
                "Adding the first sign-in script to the image",
            ));
            if !dry_run {
                extras::stage(cfg, &work.mnt)?;
            }
            let status = if dry_run {
                plan::Status::Planned
            } else {
                plan::Status::Done
            };
            if cfg.power_plan {
                let name = t(
                    "CarlUI - Performance guc plani",
                    "CarlUI - Performance power plan",
                );
                report.add("power_plan", name, status, "");
            }
            for (on, id, name) in [
                (cfg.islc, "islc", "ISLC"),
                (
                    cfg.startup_cleanup,
                    "startup_cleanup",
                    t("Acilis temizligi", "Startup cleanup"),
                ),
                (cfg.powershell7, "powershell7", "PowerShell 7"),
                (cfg.runtimes, "runtimes", "Visual C++, DirectX"),
                (
                    cfg.drivers,
                    "drivers",
                    t("Surucu kurulumu", "Driver installation"),
                ),
            ] {
                if on {
                    report.add(id, name, status, "");
                }
            }
        }

        // --- Masaustu dosyalari ---
        for s in extras::shortcuts(cfg, app_ids, tel_ids) {
            util::info(&tr!(
                "Masaustune konuyor: {}",
                "Adding to the desktop: {}",
                s.file_name()
            ));
            if !dry_run {
                extras::stage_shortcut(&s, &work.mnt)?;
                if s.id == "desktop.tools" {
                    extras::register_tools(&mut hives)?;
                }
            }
            let status = if dry_run {
                plan::Status::Planned
            } else {
                plan::Status::Done
            };
            report.add(s.id, &s.file_name(), status, "");
        }

        // --- Hive'lari unload et (unmount'tan ONCE) ---
        util::step(t(
            "Registry hive'lari unload ediliyor",
            "Unloading the registry hives",
        ));
        hives.unload_all()?;
    }

    // --- Temizlik (ResetBase) ---
    if cfg.cleanup_resetbase {
        util::step(t(
            "WinSxS temizligi + ResetBase",
            "WinSxS cleanup + ResetBase",
        ));
        if dry_run {
            report.add(
                "cleanup",
                "StartComponentCleanup /ResetBase",
                plan::Status::Planned,
                "",
            );
        } else {
            match dism::cleanup_resetbase(&work.mnt, &work.scratch) {
                Ok(_) => report.add(
                    "cleanup",
                    "StartComponentCleanup /ResetBase",
                    plan::Status::Done,
                    "",
                ),
                Err(e) => {
                    util::warn(&tr!(
                        "Temizlik basarisiz (atlandi): {e}",
                        "Cleanup failed (skipped): {e}"
                    ));
                    report.add(
                        "cleanup",
                        "StartComponentCleanup /ResetBase",
                        plan::Status::Skipped,
                        &e.to_string(),
                    );
                }
            }
        }
    }

    // --- Unmount ---
    util::step(if dry_run {
        t(
            "Mount discard ediliyor (dry-run)",
            "Discarding the mount (dry-run)",
        )
    } else {
        t("Mount commit ediliyor", "Committing the mount")
    });
    dism::unmount(&work.mnt, !dry_run)?;

    if dry_run {
        finish_report(&mut report, &work.out);
        util::ok(t(
            "Dry-run tamamlandi. Hicbir ISO uretilmedi.",
            "Dry run finished. No ISO was created.",
        ));
        return Ok(());
    }

    // --- Yeniden sikistirma ---
    if let Some(compress) = &cfg.recompress {
        util::step(&tr!(
            "install.wim yeniden sikistiriliyor ({compress})",
            "Recompressing install.wim ({compress})"
        ));
        // keep_single_edition sonrasi index 1; degilse mount_index.
        let _ = mount_index;
        image::recompress(wim, &work.scratch, compress)?;
    }

    // --- autounattend.xml ---
    if cfg.unattend.enabled {
        util::step(t(
            "autounattend.xml uretiliyor",
            "Generating autounattend.xml",
        ));
        let opts = carlui::AutounattendOptions {
            image_index: 1,
            install_carlui: cfg.wants_carlui(),
            carlui_wallpaper: cfg.carlui_wallpaper,
            extra_command: extras::first_logon_command(cfg, tel_ids),
            defaults_command: extras::defaults_command(cfg),
            bypass_hw: cfg.unattend.bypass_hw_check,
            bypass_nro: cfg.unattend.bypass_microsoft_account,
            local_account: cfg
                .unattend
                .local_account
                .as_ref()
                .map(|a| (a.name.clone(), a.password.clone())),
            locale: cfg.unattend.locale.clone(),
            region: cfg.unattend.region().to_string(),
        };
        let xml = carlui::generate_autounattend(&opts);
        carlui::write_autounattend(&work.iso_extract, &xml)?;
        util::ok(t(
            "autounattend.xml ISO kokune yazildi.",
            "autounattend.xml written to the ISO root.",
        ));
    }

    // --- ISO uret ---
    util::step(t(
        "Onyuklenebilir ISO olusturuluyor",
        "Creating the bootable ISO",
    ));
    iso::build_iso(&work.iso_extract, &cfg.out_iso, &cfg.label, &work.scratch)?;
    util::ok(&tr!(
        "ISO hazir: {}",
        "ISO ready: {}",
        cfg.out_iso.display()
    ));

    finish_report(&mut report, &work.out);
    Ok(())
}

/// Secilen (`kb`) ya da son toplu guncellemeyi bulur, indirir ve mount edilmis imaja ekler.
fn add_latest_update(
    before: &winver::WinVersion,
    work: &image::WorkDirs,
    kb: Option<&str>,
    dry_run: bool,
    report: &mut plan::Report,
) -> Result<()> {
    let title = t("Windows guncellemesi", "Windows update");
    util::step(t(
        "Guncelleme Microsoft Update Catalog'da araniyor",
        "Looking up the update in the Microsoft Update Catalog",
    ));
    let Some(latest) = latest::find(before, &work.mnt, kb)? else {
        util::ok(t(
            "Imaj zaten guncel, eklenecek guncelleme yok.",
            "The image is already up to date, nothing to add.",
        ));
        report.add(
            "latest-update",
            title,
            plan::Status::Skipped,
            t("zaten guncel", "already up to date"),
        );
        return Ok(());
    };
    util::ok(&format!("{} ({} MB)", latest.title, latest.size_mb()));
    if dry_run {
        util::info(t(
            "[dry-run] Bu guncelleme indirilip eklenecekti.",
            "[dry-run] This update would be downloaded and added.",
        ));
        report.add("latest-update", title, plan::Status::Planned, &latest.title);
        return Ok(());
    }

    latest::integrate(
        &latest,
        &work.mnt,
        &work.root.join("updates"),
        &work.scratch,
    )?;
    let after = winver::detect(&mut registry::OfflineHives::new(&work.mnt))?;
    let change = format!("{} -> {}", before.build_ubr(), after.build_ubr());
    if (after.current_build, after.ubr) <= (before.current_build, before.ubr) {
        return Err(anyhow!(tr!(
            "Guncelleme eklendi ama imajin surumu yukselmedi ({change}).",
            "The update was added but the image build did not go up ({change})."
        )));
    }
    util::ok(&tr!(
        "Imaj guncellendi: {change}",
        "Image updated: {change}"
    ));
    report.add("latest-update", title, plan::Status::Done, &change);
    Ok(())
}

fn apply_selected(
    applier: &mut apply::Applier,
    cat: &catalog::Catalog,
    ids: &[String],
    purge: &[String],
    is_win11: bool,
    build: u32,
    report: &mut plan::Report,
) {
    for id in ids {
        match cat.find(id) {
            None => {
                util::warn(&tr!(
                    "Katalogda yok, atlandi: {id}",
                    "Not in the catalog, skipped: {id}"
                ));
                report.add(
                    id,
                    t("(bilinmeyen)", "(unknown)"),
                    plan::Status::Skipped,
                    t("katalogda yok", "not in the catalog"),
                );
            }
            Some(item) => {
                if item.risk == catalog::Risk::Never {
                    report.add(
                        id,
                        &item.name,
                        plan::Status::Skipped,
                        t("KILITLI (never)", "LOCKED (never)"),
                    );
                    continue;
                }
                if !item.applies_to.matches(is_win11, build) {
                    util::info(&tr!(
                        "Uygulanmiyor (surum/build): {id}",
                        "Does not apply (version/build): {id}"
                    ));
                    report.add(
                        id,
                        &item.name,
                        plan::Status::Skipped,
                        t("bu surume uygulanmaz", "does not apply to this version"),
                    );
                    continue;
                }
                util::info(&format!("  - {} ({})", item.name, item.risk.label()));
                applier.apply_item(item, purge.contains(id), report);
            }
        }
    }
}

fn finish_report(report: &mut plan::Report, out_dir: &Path) {
    let path = out_dir.join("plan.json");
    if let Err(e) = report.save(&path) {
        util::warn(&tr!(
            "Plan kaydedilemedi: {e}",
            "Could not save the plan: {e}"
        ));
    } else {
        util::ok(&tr!("Plan/rapor: {}", "Plan/report: {}", path.display()));
    }
    for s in &report.steps {
        if s.status == plan::Status::Failed {
            util::warn(&tr!(
                "Basarisiz: {} - {}",
                "Failed: {} - {}",
                s.description,
                s.detail
            ));
        }
    }
    let (done, failed, skipped, planned) = report.counts();
    println!(
        "{}",
        tr!(
            "\nOzet: {done} yapildi, {failed} hata, {skipped} atlandi, {planned} planlandi.",
            "\nSummary: {done} done, {failed} failed, {skipped} skipped, {planned} planned."
        )
    );
}
