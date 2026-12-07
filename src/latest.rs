//! Imaja uygun en son toplu guncellemeyi Microsoft Update Catalog'da bulur,
//! dogrudan Microsoft'tan indirir ve SHA ozetiyle dogrular.
//!
//! Sinirlar: yalnizca install.wim guncellenir. boot.wim ve \sources altindaki
//! setup dosyalari birbiriyle ayni surumde kalmalidir; ikisine de dokunulmaz.
//! Windows surumu (10 -> 11, 23H2 -> 24H2) bu yolla yukseltilmez.

use crate::dism;
use crate::lang::t;
use crate::tr;
use crate::util;
use crate::winver::WinVersion;
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const CATALOG: &str = "https://www.catalog.update.microsoft.com";

/// Windows 10'un herkese acik son guncellemesi (14 Ekim 2025). Sonrakiler ESU
/// aboneligi ister, bu yuzden katalogda daha yenisi olsa da bunda durulur.
/// Son uc guncelleme, getirdikleri UBR ile.
const WIN10: [(&str, u32); 3] = [
    ("KB5066791", 6456),
    ("KB5065429", 6332),
    ("KB5063709", 6216),
];

/// Arayuzde listelenen guncelleme sayisi.
const MAX_OFFERS: usize = 3;

/// 24H2 ve sonrasi .msu dosyalarini yalnizca bu surumden itibaren DISM acar.
const CHECKPOINT_BUILD: u32 = 26100;

#[derive(Debug, Clone, PartialEq)]
struct UpdateFile {
    url: String,
    name: String,
    /// base64; eski kayitlarda sha256 bos, yalnizca sha1 vardir.
    sha1: String,
    sha256: String,
}

#[derive(Debug, Clone, PartialEq)]
struct Row {
    id: String,
    title: String,
    /// (yil, ay, gun)
    date: (u32, u32, u32),
}

/// Listede gosterilen guncelleme.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Offer {
    pub kb: String,
    /// (yil, ay, gun)
    pub date: (u32, u32, u32),
    pub size_mb: u64,
}

/// `cwb updates --json` ciktisi.
#[derive(Serialize, Deserialize)]
pub struct UpdateList {
    /// "Windows 10 22H2 (19045.3803)"
    pub version: String,
    /// En yenisi basta. Bos: imaj guncel.
    pub offers: Vec<Offer>,
}

#[derive(Debug)]
pub struct Latest {
    pub title: String,
    kb: String,
    arch: &'static str,
    /// Hedef paket ve varsa ondan once gereken checkpoint paketleri.
    files: Vec<(UpdateFile, u64)>,
}

impl Latest {
    pub fn size_mb(&self) -> u64 {
        self.files.iter().map(|(_, size)| size).sum::<u64>() / (1024 * 1024)
    }
}

/// Imaja eklenebilecek guncellemeler.
pub fn list(ver: &WinVersion, arch: &'static str) -> Result<UpdateList> {
    let offers = candidates(ver, arch)?
        .into_iter()
        .take(MAX_OFFERS)
        .map(|row| {
            let date = row.date;
            let found = resolve(row, arch)?;
            Ok(Offer {
                size_mb: found.size_mb(),
                kb: found.kb,
                date,
            })
        })
        .collect::<Result<_>>()?;
    Ok(UpdateList {
        version: format!(
            "{} {} ({})",
            ver.family(),
            ver.display_version,
            ver.build_ubr()
        ),
        offers,
    })
}

/// Imaja eklenecek guncellemeyi bulur: `kb` verilmisse onu, yoksa en yenisini.
/// `None`: imaj zaten guncel.
pub fn find(ver: &WinVersion, mnt: &Path, kb: Option<&str>) -> Result<Option<Latest>> {
    let arch = image_arch(mnt)?;
    let mut rows = candidates(ver, arch)?.into_iter();
    let row = match kb {
        None => rows.next(),
        Some(kb) => Some(
            rows.find(|r| title_kb(&r.title).as_deref() == Some(kb))
                .ok_or_else(|| {
                    anyhow!(tr!(
                        "{kb} bu imaj icin bulunamadi ya da imajdan eski: {}",
                        "{kb} was not found for this image or is older than it: {}",
                        ver.summary()
                    ))
                })?,
        ),
    };
    row.map(|row| resolve(row, arch)).transpose()
}

/// Katalogda imaja uyan, imajdan yeni guncellemeler; en yenisi basta.
fn candidates(ver: &WinVersion, arch: &str) -> Result<Vec<Row>> {
    if ver.installation_type != "Client" || ver.display_version.is_empty() {
        return Err(anyhow!(tr!(
            "Bu imaj icin otomatik guncelleme desteklenmiyor: {}",
            "Automatic updating is not supported for this image: {}",
            ver.summary()
        )));
    }
    check_dism(ver.current_build)?;
    let wanted = format!(
        "Cumulative Update for {} Version {} for {arch}-based Systems",
        ver.family(),
        ver.display_version
    );
    let queries: Vec<&str> = if ver.is_win11() {
        vec![&wanted]
    } else {
        let newer = WIN10.iter().filter(|(_, ubr)| *ubr > ver.ubr);
        newer.map(|(kb, _)| *kb).collect()
    };
    if queries.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows = Vec::new();
    for query in queries {
        // Windows 10'da aranan tek bir KB'dir, bulununca yeter.
        let enough = if ver.is_win11() { 3 } else { 1 };
        rows.extend(search(query, &wanted, enough)?);
    }
    let mut rows = matching(rows, &wanted);
    // 23H2 ve oncesinin basliginda surum yazmaz; onlar elenemez.
    rows.retain(|r| {
        !title_build(&r.title).is_some_and(|(b, ubr)| b == ver.current_build && ver.ubr >= ubr)
    });
    Ok(rows)
}

/// Katalog sunucularinin bazisi arada eksik liste dondurur. `enough` kez uygun
/// sonuc gelene kadar sorulur, gelenler birlestirilir.
fn search(query: &str, wanted: &str, enough: usize) -> Result<Vec<Row>> {
    let mut found: Vec<Row> = Vec::new();
    let mut good = 0;
    for _ in 0..6 {
        let html = curl(&[
            "-G",
            "--data-urlencode",
            &format!("q={query}"),
            &format!("{CATALOG}/Search.aspx"),
        ])?;
        let rows = matching(parse_rows(&html), wanted);
        good += usize::from(!rows.is_empty());
        for row in rows {
            if !found.iter().any(|f| f.id == row.id) {
                found.push(row);
            }
        }
        if good >= enough {
            break;
        }
    }
    if found.is_empty() {
        return Err(anyhow!(tr!(
            "Microsoft Update Catalog'da uygun guncelleme bulunamadi, biraz sonra yeniden deneyin: {query}",
            "No matching update in the Microsoft Update Catalog, try again in a while: {query}"
        )));
    }
    Ok(found)
}

/// Guncellemenin dosyalarini ve boyutlarini ogrenir.
fn resolve(row: Row, arch: &'static str) -> Result<Latest> {
    let kb = title_kb(&row.title).ok_or_else(|| {
        anyhow!(tr!(
            "Guncelleme numarasi okunamadi: {}",
            "Could not read the update number: {}",
            row.title
        ))
    })?;
    let ids = format!(
        r#"updateIDs=[{{"size":0,"languages":"","uidInfo":"{0}","updateID":"{0}"}}]"#,
        row.id
    );
    let dialog = curl(&[
        "--data-urlencode",
        &ids,
        &format!("{CATALOG}/DownloadDialog.aspx"),
    ])?;
    let files = parse_files(&dialog);
    if !files.iter().any(|f| is_target(f, &kb)) {
        return Err(anyhow!(tr!(
            "{kb} icin indirme adresi bulunamadi.",
            "No download address found for {kb}."
        )));
    }
    let mut sized = Vec::with_capacity(files.len());
    for f in files {
        check_file(&f)?;
        let size = remote_size(&f.url)?;
        sized.push((f, size));
    }
    Ok(Latest {
        title: row.title,
        kb,
        arch,
        files: sized,
    })
}

/// Paketleri indirir ve imaja ekler. Yalnizca hedef paket DISM'e verilir;
/// checkpoint paketlerini DISM ayni klasorde kendisi bulur.
pub fn integrate(latest: &Latest, mnt: &Path, cache: &Path, scratch: &Path) -> Result<()> {
    let dir = cache.join(format!("{}-{}", latest.kb, latest.arch));
    util::ensure_dir(&dir)?;
    let mut target = None;
    for (file, size) in &latest.files {
        let path = download(file, *size, &dir)?;
        if is_target(file, &latest.kb) {
            target = Some(path);
        }
    }
    let target = target.context("target")?;
    util::step(&tr!(
        "Guncelleme imaja ekleniyor: {} (uzun surebilir)",
        "Adding the update to the image: {} (this can take a while)",
        latest.kb
    ));
    dism::add_package(mnt, &target, scratch)
}

/// Eski DISM yeni paketi acamaz; gigabaytlarca indirmeden once soyle.
fn check_dism(image_build: u32) -> Result<()> {
    let script = format!(
        "(Get-Item (Get-Command '{}').Source).VersionInfo.FileBuildPart",
        dism::dism_exe()
    );
    let host: u32 = util::powershell(&script)?.trim().parse().context(t(
        "DISM surumu okunamadi",
        "Could not read the DISM version",
    ))?;
    if image_build >= CHECKPOINT_BUILD && host < CHECKPOINT_BUILD {
        return Err(anyhow!(tr!(
            "Bu bilgisayardaki DISM ({host}) Windows 11 24H2 ve sonrasini guncelleyemez. Guncel Windows ADK'nin 'Deployment Tools' bolumunu kurun ya da guncellemeden devam edin.",
            "DISM on this computer ({host}) cannot update Windows 11 24H2 or later. Install 'Deployment Tools' from the current Windows ADK, or continue without updating."
        )));
    }
    if image_build >= 22000 && host < 22000 {
        util::warn(&tr!(
            "DISM ({host}) imajdan ({image_build}) eski; guncelleme basarisiz olursa guncel Windows ADK kurun.",
            "DISM ({host}) is older than the image ({image_build}); if the update fails, install the current Windows ADK."
        ));
    }
    Ok(())
}

/// Imajin mimarisi (ntdll.dll'in PE basligindan).
pub fn image_arch(mnt: &Path) -> Result<&'static str> {
    let read = || -> std::io::Result<u16> {
        let mut f = std::fs::File::open(mnt.join(r"Windows\System32\ntdll.dll"))?;
        let mut offset = [0u8; 4];
        f.seek(SeekFrom::Start(0x3c))?;
        f.read_exact(&mut offset)?;
        let mut machine = [0u8; 2];
        f.seek(SeekFrom::Start(u64::from(u32::from_le_bytes(offset)) + 4))?;
        f.read_exact(&mut machine)?;
        Ok(u16::from_le_bytes(machine))
    };
    match read().context(t(
        "Imajin mimarisi okunamadi",
        "Could not read the image architecture",
    ))? {
        0x8664 => Ok("x64"),
        0xaa64 => Ok("arm64"),
        0x014c => Ok("x86"),
        other => Err(anyhow!(tr!(
            "Bilinmeyen imaj mimarisi: 0x{other:04X}",
            "Unknown image architecture: 0x{other:04X}"
        ))),
    }
}

// ---- Katalog sayfalari ----

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = &s[s.find(start)? + start.len()..];
    Some(&rest[..rest.find(end)?])
}

fn parse_rows(html: &str) -> Vec<Row> {
    html.split("<tr id=\"")
        .skip(1)
        .filter_map(|part| {
            let id = part.split_once("_R")?.0;
            if id.len() != 36 || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
                return None;
            }
            let link = between(part, "<a ", "</a>")?;
            let title = link.rsplit_once('>')?.1.trim().to_string();
            let cell = part.split_once(&format!("{id}_C4_R"))?.1;
            let mut date = between(cell, ">", "<")?.trim().split('/');
            let mut next = || date.next()?.parse::<u32>().ok();
            let (month, day, year) = (next()?, next()?, next()?);
            Some(Row {
                id: id.to_string(),
                title,
                date: (year, month, day),
            })
        })
        .collect()
}

/// Katalog ayni basligi "Windows 11 Version 23H2" ve "Windows 11, version 25H2"
/// diye iki bicimde yazar.
fn normalize(title: &str) -> String {
    title.to_ascii_lowercase().replace(',', "")
}

/// Onizleme ("Update Preview for") ve "Dynamic" paketler disindakiler, en yenisi basta.
fn matching(mut rows: Vec<Row>, wanted: &str) -> Vec<Row> {
    let wanted = normalize(wanted);
    rows.retain(|r| {
        let title = normalize(&r.title);
        title.contains(&wanted) && !title.contains("dynamic")
    });
    rows.sort_by_key(|r| std::cmp::Reverse(r.date));
    rows
}

fn title_kb(title: &str) -> Option<String> {
    let digits = between(title, "(KB", ")")?;
    (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
        .then(|| format!("KB{digits}"))
}

/// Basligin sonundaki "(26100.9974)".
fn title_build(title: &str) -> Option<(u32, u32)> {
    let last = title.trim_end().strip_suffix(')')?.rsplit_once('(')?.1;
    let (build, ubr) = last.split_once('.')?;
    Some((build.parse().ok()?, ubr.parse().ok()?))
}

fn parse_files(html: &str) -> Vec<UpdateFile> {
    let mut files: Vec<UpdateFile> = Vec::new();
    for line in html.lines().filter(|l| l.contains(".files[")) {
        let Some((key, value)) = line.split_once(" = '") else {
            continue;
        };
        let value = value
            .trim_end()
            .trim_end_matches(';')
            .trim_end_matches('\'');
        let key = key.rsplit('.').next().unwrap_or_default();
        if key == "url" {
            files.push(UpdateFile {
                url: value.to_string(),
                name: String::new(),
                sha1: String::new(),
                sha256: String::new(),
            });
        } else if let Some(f) = files.last_mut() {
            match key {
                "fileName" => f.name = value.to_string(),
                "digest" => f.sha1 = value.to_string(),
                "sha256" => f.sha256 = value.to_string(),
                _ => {}
            }
        }
    }
    files
}

fn is_target(file: &UpdateFile, kb: &str) -> bool {
    file.name
        .to_ascii_lowercase()
        .contains(&format!("{}-", kb.to_ascii_lowercase()))
}

/// Yalnizca Microsoft adresleri, duz dosya adlari ve ozeti olan dosyalar.
fn check_file(f: &UpdateFile) -> Result<()> {
    let host = f
        .url
        .strip_prefix("https://")
        .and_then(|r| r.split('/').next())
        .unwrap_or_default();
    let host_ok = host.ends_with(".microsoft.com") || host.ends_with(".windowsupdate.com");
    let name_ok = f.name.ends_with(".msu")
        && f.name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if host_ok && name_ok && !(f.sha1.is_empty() && f.sha256.is_empty()) {
        Ok(())
    } else {
        Err(anyhow!(tr!(
            "Beklenmeyen indirme kaydi, kullanilmadi: {} {}",
            "Unexpected download entry, not used: {} {}",
            f.name,
            f.url
        )))
    }
}

// ---- Indirme ----

pub fn curl_exe() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\System32\curl.exe")
}

pub const CURL_ARGS: [&str; 5] = ["-fsSL", "--proto", "=https", "--connect-timeout", "30"];

fn curl(args: &[&str]) -> Result<String> {
    let mut all = CURL_ARGS.to_vec();
    all.extend(["--max-time", "120"]);
    all.extend(args);
    util::run(&curl_exe(), &all).context(t(
        "Microsoft Update Catalog'a ulasilamadi (internet baglantisini kontrol edin)",
        "Could not reach the Microsoft Update Catalog (check the internet connection)",
    ))
}

fn remote_size(url: &str) -> Result<u64> {
    curl(&["-I", url])?
        .lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .filter_map(|(_, v)| v.trim().parse().ok())
        .next_back()
        .ok_or_else(|| {
            anyhow!(tr!(
                "Dosya boyutu okunamadi: {url}",
                "Could not read the file size: {url}"
            ))
        })
}

fn file_len(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn verify(path: &Path, f: &UpdateFile) -> Result<bool> {
    let (algorithm, expected) = if f.sha256.is_empty() {
        ("SHA1", &f.sha1)
    } else {
        ("SHA256", &f.sha256)
    };
    let hash = util::powershell(&format!(
        "$ErrorActionPreference='Stop'; $s=[IO.File]::OpenRead('{}'); try {{ [Convert]::ToBase64String([Security.Cryptography.{algorithm}]::Create().ComputeHash($s)) }} finally {{ $s.Dispose() }}",
        util::ps_escape(path)
    ))?;
    Ok(hash.trim() == expected)
}

/// Dosyayi indirir. Onceden inmis ve saglam olan yeniden indirilmez, yarim
/// kalan indirme kaldigi yerden surer.
fn download(f: &UpdateFile, size: u64, dir: &Path) -> Result<PathBuf> {
    let path = dir.join(&f.name);
    if file_len(&path) == size && verify(&path, f)? {
        util::ok(&tr!(
            "Zaten indirilmis: {}",
            "Already downloaded: {}",
            f.name
        ));
        return Ok(path);
    }
    let part = dir.join(format!("{}.part", f.name));
    if file_len(&part) > size {
        std::fs::remove_file(&part)?;
    }
    util::step(&tr!(
        "Microsoft'tan indiriliyor: {} ({} MB)",
        "Downloading from Microsoft: {} ({} MB)",
        f.name,
        size / (1024 * 1024)
    ));
    for attempt in 1..=5 {
        if file_len(&part) == size {
            break;
        }
        if attempt > 1 {
            util::warn(t(
                "Indirme kesildi, kaldigi yerden suruyor.",
                "The download was interrupted, resuming.",
            ));
            std::thread::sleep(Duration::from_secs(5));
        }
        fetch(&f.url, &part, size)?;
    }
    if file_len(&part) != size {
        return Err(anyhow!(tr!(
            "Indirme tamamlanamadi: {}. Yeniden denerseniz kaldigi yerden surer.",
            "The download did not finish: {}. Trying again resumes it.",
            f.name
        )));
    }
    util::info(t("Dosya dogrulaniyor...", "Verifying the file..."));
    if !verify(&part, f)? {
        let _ = std::fs::remove_file(&part);
        return Err(anyhow!(tr!(
            "Inen dosya Microsoft'un verdigi ozetle uyusmuyor, silindi: {}",
            "The downloaded file does not match Microsoft's hash and was deleted: {}",
            f.name
        )));
    }
    std::fs::rename(&part, &path)?;
    Ok(path)
}

/// Tek indirme denemesi; ilerlemeyi gunluge %10'luk adimlarla yazar.
fn fetch(url: &str, part: &Path, size: u64) -> Result<()> {
    let mut child = Command::new(curl_exe())
        .args(CURL_ARGS)
        // Bir dakika boyunca neredeyse hic veri gelmezse denemeyi birak.
        .args(["--speed-limit", "1024", "--speed-time", "60"])
        .args(["-C", "-", "-o"])
        .arg(part)
        .arg(url)
        .stdin(Stdio::null())
        .creation_flags(util::CREATE_NO_WINDOW)
        .spawn()
        .context(t("curl baslatilamadi", "Could not start curl"))?;
    let percent = || file_len(part) * 100 / size.max(1);
    let mut shown = percent() / 10;
    while child.try_wait()?.is_none() {
        std::thread::sleep(Duration::from_secs(1));
        let now = percent() / 10;
        if now > shown {
            shown = now;
            util::info(&format!("%{}", now * 10));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(title: &str, date: (u32, u32, u32)) -> Row {
        Row {
            id: String::new(),
            title: title.into(),
            date,
        }
    }

    #[test]
    fn reads_search_rows() {
        let id = "65f4045e-4767-4941-81b4-44280d8e54cc";
        let html = format!(
            "<tr id=\"headerRow\"><td>x</td></tr><tr id=\"{id}_R0\">\n<td id=\"{id}_C1_R0\">\n\
             <a id='{id}_link' href= \"javascript:void(0);\" onclick='goToDetails(\"{id}\");' class=\"c\">\n\
             2025-10 Cumulative Update (KB5066791)\n </a>\n</td><td class=\"b \" id=\"{id}_C4_R0\">\n 10/14/2025\n </td></tr>"
        );
        let rows = parse_rows(&html);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, id);
        assert_eq!(rows[0].title, "2025-10 Cumulative Update (KB5066791)");
        assert_eq!(rows[0].date, (2025, 10, 14));
    }

    #[test]
    fn lists_regular_updates_newest_first() {
        let wanted = "Cumulative Update for Windows 11 Version 25H2 for x64-based Systems";
        let best = "2026-11 Cumulative Update for Windows 11, version 25H2 for x64-based Systems (KB5132061) (26200.9974)";
        let rows = vec![
            row("2026-11 Cumulative Update Preview for Windows 11, version 25H2 for x64-based Systems (KB5132057) (26200.10075)", (2026, 11, 19)),
            row("2026-11 Safe OS Dynamic Update for Windows 11, version 25H2 for x64-based Systems (KB5133853)", (2026, 11, 19)),
            row("2026-11 Dynamic Cumulative Update for Windows 11, version 25H2 for x64-based Systems (KB1)", (2026, 11, 20)),
            row("2026-11 Cumulative Update for Windows 11, version 25H2 for arm64-based Systems (KB5132061) (26200.9974)", (2026, 11, 21)),
            row("2026-10 Cumulative Update for Windows 11, version 25H2 for x64-based Systems (KB5134133) (26200.9725)", (2026, 10, 26)),
            row(best, (2026, 11, 10)),
        ];
        let rows = matching(rows, wanted);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, best);
        assert_eq!(title_kb(best).unwrap(), "KB5132061");
        assert_eq!(title_build(best), Some((26200, 9974)));
        assert_eq!(title_build("Update (KB5131087)"), None);
    }

    #[test]
    fn reads_download_files() {
        let html = "downloadInformation[0].enTitle ='x';\n\
            downloadInformation[0].files[0] = new Object();\n\
            downloadInformation[0].files[0].url = 'https://a.dl.delivery.mp.microsoft.com/f/windows11.0-kb5043080-x64_95.msu';\r\n\
            downloadInformation[0].files[0].digest = 'lTRJ+g=';\r\n\
            downloadInformation[0].files[0].sha256 = '';\r\n\
            downloadInformation[0].files[0].fileName = 'windows11.0-kb5043080-x64_95.msu';\r\n\
            downloadInformation[0].files[1].url = 'https://evil.example/windows11.0-kb5132061-x64_ae.msu';\n\
            downloadInformation[0].files[1].sha256 = 'iWak=';\n\
            downloadInformation[0].files[1].fileName = 'windows11.0-kb5132061-x64_ae.msu';\n";
        let files = parse_files(html);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].sha1, "lTRJ+g=");
        assert!(files[0].sha256.is_empty());
        assert!(!is_target(&files[0], "KB5132061"));
        assert!(is_target(&files[1], "KB5132061"));
        assert!(check_file(&files[0]).is_ok());
        assert!(check_file(&files[1]).is_err());
    }

    /// Gercek kataloga baglanir: cargo test -- --ignored live_catalog --nocapture
    #[test]
    #[ignore]
    fn live_catalog() {
        let show = |build, ubr, display: &str| {
            let ver = WinVersion {
                product_name: String::new(),
                edition_id: "Professional".into(),
                display_version: display.into(),
                installation_type: "Client".into(),
                current_build: build,
                ubr,
            };
            let found = list(&ver, "x64").map(|l| l.offers);
            println!("{display} {build}.{ubr}: {found:#?}");
            found
        };
        let kbs: Vec<_> = show(19045, 3803, "22H2").unwrap();
        let kbs: Vec<_> = kbs.iter().map(|o| o.kb.as_str()).collect();
        assert_eq!(kbs, WIN10.map(|(kb, _)| kb));
        assert_eq!(show(19045, 6332, "22H2").unwrap().len(), 1);
        assert!(show(19045, 6456, "22H2").unwrap().is_empty());
        assert_eq!(show(22631, 2428, "23H2").unwrap().len(), MAX_OFFERS);
        // Eski DISM'li bilgisayarda hata beklenir.
        let _ = show(26200, 6584, "25H2");
    }
}
