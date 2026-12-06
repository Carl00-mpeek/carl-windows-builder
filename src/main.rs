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
mod guard;
mod gui;
mod image;
mod iso;
mod look;
mod plan;
mod registry;
mod updates;
mod util;
mod winver;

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
    },
    /// Kesinti sonrasi yarim kalan mount noktalarini temizle.
    Cleanup,
}

fn main() {
    if let Err(e) = real_main() {
        util::warn(&format!("HATA: {e:#}"));
        std::process::exit(1);
    }
}

fn real_main() -> Result<()> {
    // Argumansiz (cift tiklama): yardim yazip aninda kapanmak yerine arayuzu ac.
    if std::env::args_os().len() <= 1 {
        return gui::run(None);
    }
    execute(Cli::parse().cmd)
}

fn execute(cmd: Cmd) -> Result<()> {
    match cmd {
        Cmd::Gui { handover } => gui::run(handover),
        Cmd::Editions { iso, wim, json } => cmd_editions(iso, wim, json),
        Cmd::Inspect { iso, wim, index } => cmd_inspect(iso, wim, index),
        Cmd::Apps => cmd_print_catalog("apps.json", catalog::BUILTIN_APPS),
        Cmd::Telemetry => cmd_print_catalog("telemetry.json", catalog::BUILTIN_TELEMETRY),
        Cmd::SampleConfig { out } => {
            config::BuildConfig::write_sample(&out)?;
            util::ok(&format!("Ornek yapilandirma yazildi: {}", out.display()));
            Ok(())
        }
        Cmd::Build { config, dry_run } => run_build(&config, dry_run),
        Cmd::Cleanup => {
            dism::cleanup_mountpoints()?;
            util::ok("Mount noktalari temizlendi.");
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
    Err(anyhow!("--iso veya --wim belirtilmeli"))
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
    println!("Index  Ad");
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
    println!("Ad            : {}", d.name.unwrap_or_default());
    println!("Surum         : {}", d.version.unwrap_or_default());
    println!("Build         : {}", jval(&d.build));
    println!("SpBuild (UBR) : {}", jval(&d.sp_build));
    println!("EditionId     : {}", d.edition_id.unwrap_or_default());
    println!(
        "Tur           : {}",
        d.installation_type.unwrap_or_default()
    );
    println!("Urun          : {}", d.product_name.unwrap_or_default());
    println!("\nNot: DisplayVersion ve kesin UBR icin imaj mount edilip offline registry okunur ('build' sirasinda yapilir).");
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
    println!("{} ({} oge)\n", cat.title, cat.items.len());
    println!("{:<26} {:<8} {:<4} ad", "id", "risk", "var");
    for it in &cat.items {
        println!(
            "{:<26} {:<8} {:<4} {}",
            it.id,
            it.risk.label_tr(),
            if it.default_selected { "[x]" } else { "[ ]" },
            it.name
        );
    }
    if !cat.presets.is_empty() {
        println!("\nOn ayarlar:");
        for p in &cat.presets {
            println!("  {} ({}): {} oge", p.id, p.name, p.select.len());
        }
    }
    Ok(())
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

fn run_build(config_path: &Path, dry_run: bool) -> Result<()> {
    let cfg = config::BuildConfig::from_file(config_path)?;

    // --- On kontroller ---
    util::step("On kontroller");
    if !util::is_elevated() {
        return Err(anyhow!(
            "Bu islem yonetici (Administrator) haklari gerektirir. cwb'yi yukseltilmis bir konsoldan calistirin."
        ));
    }
    if !cfg.iso_in.exists() {
        return Err(anyhow!("Girdi ISO bulunamadi: {}", cfg.iso_in.display()));
    }
    if let (Ok(a), Ok(b)) = (cfg.iso_in.canonicalize(), cfg.out_iso.canonicalize()) {
        if a == b {
            return Err(anyhow!(
                "Cikti ISO, orijinal ISO ile ayni dosya olamaz: {}",
                cfg.out_iso.display()
            ));
        }
    }
    if dism::using_adk_dism() {
        util::ok("ADK DISM bulundu (surum uyumu icin iyi).");
    } else {
        util::warn("ADK DISM bulunamadi; sistem DISM'i kullanilacak. Win11 24H2+ imajlarda sorun cikarsa ADK Deployment Tools kurun.");
    }
    if iso::find_oscdimg().is_none() {
        util::warn("oscdimg (ADK) yok; ISO uretimi IMAPI2 (yalnizca UEFI) ile denenecek.");
    }

    let base = base_dir();
    let apps_cat = catalog::load_catalog("apps.json", catalog::BUILTIN_APPS, &base)?;
    let tel_cat = catalog::load_catalog("telemetry.json", catalog::BUILTIN_TELEMETRY, &base)?;
    let app_ids = resolve_ids(&apps_cat, &cfg.remove_apps, &cfg.apps_preset);
    let mut tel_ids = resolve_ids(&tel_cat, &cfg.telemetry, &cfg.telemetry_preset);
    for id in &cfg.purge {
        if !tel_ids.contains(id) {
            tel_ids.push(id.clone());
        }
    }
    for why in apps_cat.blocked.iter().chain(&tel_cat.blocked) {
        util::warn(&format!(
            "Sistemi bozacagi icin katalogdan cikarildi: {why}"
        ));
    }

    // --- Calisma klasorleri ---
    let work = image::WorkDirs::create(&cfg.work_dir)?;

    // --- ISO mount + cikar ---
    util::step("ISO mount ediliyor ve icerik calisma klasorune kopyalaniyor");
    let drive = image::mount_iso(&cfg.iso_in)?;
    let extract_res = image::extract_iso(&drive, &work.iso_extract);
    let _ = image::dismount_iso(&cfg.iso_in);
    extract_res?;
    util::ok(&format!("ISO icerigi: {}", work.iso_extract.display()));

    // --- install.wim hazirla ---
    let sources = work.sources();
    let (mut wim, mut mount_index) =
        image::prepare_install_wim(&sources, cfg.edition_index, &work.scratch)?;

    if cfg.keep_single_edition && mount_index != 1 {
        util::step("Tek edition birakiliyor (digerleri cikariliyor)");
        image::keep_single_edition(&wim, mount_index, &work.scratch)?;
        mount_index = 1;
        wim = sources.join("install.wim");
    }

    // --- WIM mount ---
    util::step(&format!("WIM mount ediliyor (index {mount_index})"));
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
        util::warn(&format!("Hata olustu, mount discard ediliyor: {e:#}"));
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
    {
        let mut hives = registry::OfflineHives::new(&work.mnt);
        let ver = winver::detect(&mut hives)?;
        version_summary = ver.summary();
        is_win11 = ver.is_win11();
        build = ver.current_build;
        util::ok(&format!("Imaj: {}", version_summary));
        let verdict = winver::check_outdated(&ver);
        util::info(&verdict.message);
        if verdict.outdated && cfg.updates_dir.is_none() {
            util::warn("Imaj guncel degil ve guncelleme klasoru verilmemis. Temizlemeden ONCE guncelleme entegre etmeniz onerilir.");
        }
        // hive'lar burada drop olup unload edilir (guncelleme adimindan once).
    }

    let mut report = plan::Report::new(version_summary.clone(), dry_run);

    // --- Guncelleme entegrasyonu (SOKUMDEN ONCE) ---
    if let Some(updir) = &cfg.updates_dir {
        util::step("Guncelleme entegrasyonu (sokumden once)");
        if dry_run {
            util::info(&format!(
                "[dry-run] {} klasorundeki paketler eklenecekti.",
                updir.display()
            ));
            report.add(
                "updates",
                "Guncelleme entegrasyonu",
                plan::Status::Planned,
                &updir.display().to_string(),
            );
        } else {
            let n = updates::integrate_dir(&work.mnt, updir, &work.scratch)?;
            util::ok(&format!("{n} guncelleme paketi eklendi."));
            report.add(
                "updates",
                "Guncelleme entegrasyonu",
                plan::Status::Done,
                &format!("{n} paket"),
            );
        }
    }

    // --- Provisioned AppX listesi ---
    util::step("Imajdaki provisioned AppX paketleri okunuyor");
    let appx = dism::get_provisioned_appx(&work.mnt)?;
    util::info(&format!("{} provisioned paket bulundu.", appx.len()));

    // --- Soküm + registry tweak uygula ---
    {
        let mut hives = registry::OfflineHives::new(&work.mnt);
        hives.load_all()?;
        let mut applier = apply::Applier::new(&work.mnt, &mut hives, appx, dry_run);

        util::step("Uygulama/ozellik kaldirma");
        apply_selected(
            &mut applier,
            apps_cat,
            app_ids,
            &[],
            is_win11,
            build,
            &mut report,
        );

        util::step("Telemetri / gizlilik ayarlari");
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

        // --- CarlUI stage (mount hala acikken) ---
        if let Some(setup) = &cfg.carlui_setup {
            util::step("CarlUI kurucusu imaja ekleniyor");
            if !setup.exists() {
                util::warn(&format!("CarlUI kurucusu bulunamadi: {}", setup.display()));
                report.add(
                    "carlui",
                    "CarlUI ekleme",
                    plan::Status::Failed,
                    "kurucu yok",
                );
            } else if dry_run {
                report.add(
                    "carlui",
                    "CarlUI ekleme",
                    plan::Status::Planned,
                    &setup.display().to_string(),
                );
            } else {
                carlui::stage_carlui(&work.mnt, setup)?;
                util::ok("CarlUI-Setup.exe -> Windows\\Setup\\Files");
                report.add("carlui", "CarlUI ekleme", plan::Status::Done, "");
            }
        }

        // --- Hive'lari unload et (unmount'tan ONCE) ---
        util::step("Registry hive'lari unload ediliyor");
        hives.unload_all()?;
    }

    // --- Temizlik (ResetBase) ---
    if cfg.cleanup_resetbase {
        util::step("WinSxS temizligi + ResetBase");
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
                    util::warn(&format!("Temizlik basarisiz (atlandi): {e}"));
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
        "Mount discard ediliyor (dry-run)"
    } else {
        "Mount commit ediliyor"
    });
    dism::unmount(&work.mnt, !dry_run)?;

    if dry_run {
        finish_report(&mut report, &work.out);
        util::ok("Dry-run tamamlandi. Hicbir ISO uretilmedi.");
        return Ok(());
    }

    // --- Yeniden sikistirma ---
    if let Some(compress) = &cfg.recompress {
        util::step(&format!("install.wim yeniden sikistiriliyor ({compress})"));
        // keep_single_edition sonrasi index 1; degilse mount_index.
        let _ = mount_index;
        image::recompress(wim, &work.scratch, compress)?;
    }

    // --- autounattend.xml ---
    if cfg.unattend.enabled {
        util::step("autounattend.xml uretiliyor");
        let opts = carlui::AutounattendOptions {
            image_index: 1,
            install_carlui: cfg.carlui_setup.is_some(),
            carlui_wallpaper: cfg.carlui_wallpaper,
            bypass_hw: cfg.unattend.bypass_hw_check,
            bypass_nro: cfg.unattend.bypass_microsoft_account,
            local_account: cfg
                .unattend
                .local_account
                .as_ref()
                .map(|a| (a.name.clone(), a.password.clone())),
            locale: cfg.unattend.locale.clone(),
        };
        let xml = carlui::generate_autounattend(&opts);
        carlui::write_autounattend(&work.iso_extract, &xml)?;
        util::ok("autounattend.xml ISO kokune yazildi.");
    }

    // --- ISO uret ---
    util::step("Onyuklenebilir ISO olusturuluyor");
    iso::build_iso(&work.iso_extract, &cfg.out_iso, &cfg.label, &work.scratch)?;
    util::ok(&format!("ISO hazir: {}", cfg.out_iso.display()));

    finish_report(&mut report, &work.out);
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
                util::warn(&format!("Katalogda yok, atlandi: {id}"));
                report.add(id, "(bilinmeyen)", plan::Status::Skipped, "katalogda yok");
            }
            Some(item) => {
                if item.risk == catalog::Risk::Never {
                    report.add(id, &item.name, plan::Status::Skipped, "KILITLI (never)");
                    continue;
                }
                if !item.applies_to.matches(is_win11, build) {
                    util::info(&format!("Uygulanmiyor (surum/build): {id}"));
                    report.add(
                        id,
                        &item.name,
                        plan::Status::Skipped,
                        "bu surume uygulanmaz",
                    );
                    continue;
                }
                util::info(&format!("  - {} ({})", item.name, item.risk.label_tr()));
                applier.apply_item(item, purge.contains(id), report);
            }
        }
    }
}

fn finish_report(report: &mut plan::Report, out_dir: &Path) {
    let path = out_dir.join("plan.json");
    if let Err(e) = report.save(&path) {
        util::warn(&format!("Plan kaydedilemedi: {e}"));
    } else {
        util::ok(&format!("Plan/rapor: {}", path.display()));
    }
    for s in &report.steps {
        if s.status == plan::Status::Failed {
            util::warn(&format!("Basarisiz: {} - {}", s.description, s.detail));
        }
    }
    let (done, failed, skipped, planned) = report.counts();
    println!("\nOzet: {done} yapildi, {failed} hata, {skipped} atlandi, {planned} planlandi.");
}
