//! Windows ISO'sunu USB bellege yazar; Rufus'a gerek kalmaz.
//!
//! Onerilen yol Microsoft'un Medya Olusturma Araci gibidir: MBR + FAT32, ISO
//! dosyalari kopyalanir, 4 GB'tan buyuk install.wim DISM ile parcalanir
//! (install.swm), BIOS icin ISO'daki bootsect.exe calistirilir. Boylece bellek
//! hem BIOS hem UEFI (Secure Boot dahil) bilgisayarlarda acilir.

use crate::image;
use crate::tr;
use crate::util;
use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// FAT32'nin alabildigi en buyuk dosya (4 GiB - 1).
const FAT32_FILE_MAX: u64 = 4 * 1024 * 1024 * 1024 - 1;
/// Windows FAT32'yi en cok 32 GB bicimlendirir; daha buyuk bellekte bolum bu kadar olur.
const FAT32_PART_MB: u64 = 32_000;
/// install.swm parcalarinin boyutu (MB).
const SWM_MB: u32 = 3800;

/// Takili bir USB disk.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct Disk {
    pub number: u32,
    pub name: String,
    pub size: u64,
    /// Bellek (Windows "cikarilabilir medya" diyor); degilse USB sabit disk.
    pub removable: bool,
    /// Uzerindeki surucu harfleri ("E: F:").
    #[serde(default)]
    pub letters: String,
}

impl Disk {
    /// "SanDisk Ultra (E:) · 28,6 GB"
    pub fn label(&self) -> String {
        let letters = if self.letters.is_empty() {
            String::new()
        } else {
            format!(" ({})", self.letters)
        };
        format!("{}{letters}  ·  {}", self.name.trim(), size_text(self.size))
    }
}

pub fn size_text(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 10.0 {
        format!("{gb:.0} GB")
    } else {
        format!("{gb:.1} GB")
    }
}

/// USB'ye bagli diskler. Bilgisayarin acildigi ve Windows'un kurulu oldugu disk
/// hicbir zaman listede olmaz. `all`: USB sabit diskleri de goster.
pub fn list(all: bool) -> Result<Vec<Disk>> {
    let script = r#"
$ErrorActionPreference = 'Stop'
$media = @{}
Get-CimInstance Win32_DiskDrive | ForEach-Object { $media[[int]$_.Index] = [string]$_.MediaType }
$disks = @(Get-Disk | Where-Object {
    $_.BusType -in 'USB', 'SD', 'MMC' -and -not $_.IsBoot -and -not $_.IsSystem -and $_.Size -gt 0
} | ForEach-Object {
    $n = [int]$_.Number
    $letters = @(Get-Partition -DiskNumber $n -ErrorAction SilentlyContinue |
        Where-Object { $_.DriveLetter } | ForEach-Object { "$($_.DriveLetter):" }) -join ' '
    [pscustomobject]@{
        Number = $n
        Name = [string]$_.FriendlyName
        Size = [uint64]$_.Size
        Removable = $media[$n] -like 'Removable*'
        Letters = $letters
    }
})
ConvertTo-Json -InputObject $disks -Compress
"#;
    let out = util::powershell(script)?;
    let out = out.trim();
    let mut disks: Vec<Disk> = if out.is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(out).with_context(|| {
            tr!(
                "USB disk listesi okunamadı",
                "Could not read the list of USB disks"
            )
        })?
    };
    if !all {
        disks.retain(|d| d.removable);
    }
    disks.sort_by_key(|d| d.number);
    Ok(disks)
}

/// Bellegin nasil hazirlanacagi. Varsayilan: onerilen ayarlar.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// GPT: yalnizca UEFI. MBR: BIOS ve UEFI.
    pub gpt: bool,
    /// NTFS: 4 GB'tan buyuk dosyalar bolunmez ama cogu UEFI bilgisayar acamaz.
    pub ntfs: bool,
    pub label: String,
    /// Tam bicimlendirme: butun bellek sifirlanir, cok uzun surer.
    pub full_format: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            gpt: false,
            ntfs: false,
            label: "CARL_WIN".into(),
            full_format: false,
        }
    }
}

impl Options {
    /// Dosya sisteminin kabul ettigi etiket: FAT32 11, NTFS 32 karakter.
    pub fn clean_label(&self) -> String {
        let max = if self.ntfs { 32 } else { 11 };
        let kept: String = self
            .label
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' '))
            .take(max)
            .collect();
        let kept = kept.trim().to_string();
        let kept = if self.ntfs {
            kept
        } else {
            kept.to_ascii_uppercase()
        };
        if kept.is_empty() {
            "CARL_WIN".into()
        } else {
            kept
        }
    }

    /// Hangi bilgisayarlarda acilir.
    pub fn target(&self) -> &'static str {
        match (self.gpt, self.ntfs) {
            (true, _) => "UEFI",
            (false, false) => "BIOS + UEFI",
            (false, true) => "BIOS",
        }
    }

    /// Calismayacak bir birlesim varsa nedeni.
    pub fn problem(&self) -> Option<String> {
        (self.gpt && self.ntfs).then(|| {
            tr!(
                "GPT ile NTFS birlikte seçilemez: UEFI bilgisayarlar NTFS bellekten açılamaz.",
                "GPT and NTFS cannot be used together: UEFI computers cannot start from an NTFS drive."
            )
        })
    }
}

/// ISO'yu belleke yazar. Diskteki her sey silinir.
/// `size`: secim sirasinda okunan disk boyutu; bellek degistirildiyse durur.
pub fn write(disk: u32, size: u64, iso: &Path, opt: &Options) -> Result<()> {
    if let Some(p) = opt.problem() {
        bail!(p);
    }
    let target = list(true)?
        .into_iter()
        .find(|d| d.number == disk)
        .ok_or_else(|| {
            anyhow!(tr!(
                "{disk} numaralı USB disk bulunamadı. Bellek çıkarılmış olabilir.",
                "USB disk number {disk} was not found. The drive may have been removed."
            ))
        })?;
    if target.size != size {
        bail!(tr!(
            "{disk} numaralı diskin boyutu değişti; bellek değiştirilmiş olabilir. Listeyi yenileyip yeniden seçin.",
            "The size of disk number {disk} changed; the drive may have been swapped. Refresh the list and choose again."
        ));
    }
    for (what, path) in [
        ("ISO", iso.to_path_buf()),
        ("cwb", std::env::current_exe()?),
    ] {
        if disk_of(&path) == Some(disk) {
            bail!(tr!(
                "{what} bu belleğin üzerinde: {}. Önce başka bir diske taşıyın.",
                "{what} is on this drive: {}. Move it to another disk first.",
                path.display()
            ));
        }
    }
    util::step(&tr!(
        "Hedef: {} — içindeki her şey silinecek.",
        "Target: {} — everything on it will be erased.",
        target.label()
    ));

    util::step(&tr!("ISO bağlanıyor", "Mounting the ISO"));
    let src = image::mount_iso(iso)?;
    let _mounted = Mounted(iso.to_path_buf());
    let src = PathBuf::from(format!("{src}\\"));
    let wim = src.join(r"sources\install.wim");
    let esd = src.join(r"sources\install.esd");
    let image_size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    let split = match (image_size(&wim), image_size(&esd)) {
        (Some(n), _) if !opt.ntfs && n > FAT32_FILE_MAX => true,
        (None, Some(n)) if !opt.ntfs && n > FAT32_FILE_MAX => bail!(tr!(
            "install.esd 4 GB'tan büyük ve bölünemiyor. Ayarlardan NTFS seçin.",
            "install.esd is larger than 4 GB and cannot be split. Choose NTFS in the settings."
        )),
        (None, None) => bail!(tr!(
            "Bu bir Windows kurulum ISO'su değil (sources\\install.wim yok).",
            "This is not a Windows setup ISO (no sources\\install.wim)."
        )),
        _ => false,
    };
    let need = dir_size(&src)?;
    let room = if opt.ntfs {
        size
    } else {
        size.min(FAT32_PART_MB * 1_000_000)
    };
    // Dosya sistemi ve parcalama icin pay.
    if need + need / 20 > room {
        bail!(tr!(
            "Bellek küçük: {} gerekiyor, {} var.",
            "The drive is too small: {} needed, {} available.",
            size_text(need),
            size_text(room)
        ));
    }

    let letter = prepare(disk, size, opt)?;
    let dst = PathBuf::from(format!("{letter}:\\"));

    // Bolunecek install.wim ikinci adimda yazilir; ilk adimin toplami onu icermez.
    let later = split.then(|| image_size(&wim)).flatten();
    util::info(&plan_text(need, later));
    util::step(&if split {
        tr!(
            "Adım 1/2: Kurulum dosyaları kopyalanıyor",
            "Step 1/2: Copying the setup files"
        )
    } else {
        tr!("Dosyalar kopyalanıyor", "Copying the files")
    });
    let skip = split.then(|| PathBuf::from(r"sources\install.wim"));
    let total = need - later.unwrap_or(0);
    let mut progress = Progress::new(total);
    let mut copy = Copy {
        dst: dst.clone(),
        skip,
        done: std::collections::HashSet::new(),
    };
    let mut src = src;
    let mut wim = wim;
    let mut attempt = 0;
    loop {
        match copy.tree(&src, Path::new(""), &mut progress) {
            Ok(()) => break,
            // Rufus SSS: "aygit hazir degil" (21) cogu zaman bellegin baglantisinin
            // bir an kopmasidir (USB 3, uzatma kablosu). Yarim kalan dosya bastan
            // yazilir; bitmis dosyalar atlanir.
            Err(e) if attempt < RETRIES && side_of(&e).is_some() => {
                attempt += 1;
                util::warn(&format!("{e:#}"));
                if side_of(&e) == Some(true) {
                    util::info(&tr!(
                        "ISO'ya erişilemiyor; yeniden bağlanıp kaldığı yerden devam ediliyor ({attempt}/{RETRIES}).",
                        "The ISO cannot be read; mounting it again and continuing where it stopped ({attempt}/{RETRIES})."
                    ));
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    let _ = image::dismount_iso(iso);
                    let letter = image::mount_iso(iso)?;
                    src = PathBuf::from(format!("{letter}\\"));
                    wim = src.join(r"sources\install.wim");
                } else {
                    util::info(&tr!(
                        "Bellek bir an yanıt vermedi (bağlantı kopmuş olabilir); bekleyip kaldığı yerden devam ediliyor ({attempt}/{RETRIES}).",
                        "The drive stopped responding for a moment (the connection may have dropped); waiting and continuing where it stopped ({attempt}/{RETRIES})."
                    ));
                    wait_for(&dst);
                }
            }
            Err(e) => return Err(e),
        }
    }

    if split {
        util::step(&tr!(
            "Adım 2/2: install.wim 4 GB'tan büyük, FAT32 için parçalanıyor (DISM)",
            "Step 2/2: install.wim is larger than 4 GB, splitting it for FAT32 (DISM)"
        ));
        split_wim(&wim, &dst.join("sources"), image_size(&wim).unwrap_or(0))?;
    }

    if !opt.gpt {
        bios_boot(&src, &letter)?;
    }
    util::step(&tr!(
        "Önbellek belleğe yazılıyor",
        "Flushing the cache to the drive"
    ));
    let _ = util::powershell(&format!("Write-VolumeCache -DriveLetter {letter}"));
    util::ok(&tr!(
        "Bellek hazır ({}, {}, {}). Güvenle çıkarıp kurulacak bilgisayara takabilirsiniz.",
        "The drive is ready ({}, {}, {}). You can safely remove it and plug it into the computer to install.",
        if opt.gpt { "GPT" } else { "MBR" },
        if opt.ntfs { "NTFS" } else { "FAT32" },
        opt.target()
    ));
    Ok(())
}

/// Bellege ne kadar yazilacagi. `later`: ikinci adimda yazilan install.wim boyutu.
fn plan_text(need: u64, later: Option<u64>) -> String {
    match later {
        Some(wim) => tr!(
            "Toplam {}, iki adımda: kurulum dosyaları {}, Windows imajı {}",
            "{} in total, in two steps: setup files {}, Windows image {}",
            size_text(need),
            size_text(need - wim),
            size_text(wim)
        ),
        None => tr!("Toplam {}", "{} in total", size_text(need)),
    }
}

/// Is bitince (hata olsa da) ISO'yu ayirir.
struct Mounted(PathBuf);

impl Drop for Mounted {
    fn drop(&mut self) {
        let _ = image::dismount_iso(&self.0);
    }
}

/// Yolun bulundugu fiziksel disk.
fn disk_of(path: &Path) -> Option<u32> {
    let text = path.to_string_lossy();
    let letter = text.chars().next().filter(|c| c.is_ascii_alphabetic())?;
    if text.chars().nth(1) != Some(':') {
        return None;
    }
    let out = util::powershell(&format!(
        "(Get-Partition -DriveLetter {letter} -ErrorAction Stop).DiskNumber"
    ))
    .ok()?;
    out.trim().parse().ok()
}

/// Diski siler, tek bolum acar, bicimlendirir. Yeni surucu harfini dondurur.
fn prepare(disk: u32, size: u64, opt: &Options) -> Result<char> {
    util::step(&tr!(
        "Bellek siliniyor ve bölümleniyor",
        "Erasing and partitioning the drive"
    ));
    let fs = if opt.ntfs { "ntfs" } else { "fat32" };
    let part = if !opt.ntfs && size > FAT32_PART_MB * 1_000_000 {
        format!(" size={FAT32_PART_MB}")
    } else {
        String::new()
    };
    let quick = if opt.full_format { "" } else { " quick" };
    let mut script = format!(
        "select disk {disk}\r\nclean\r\nconvert {}\r\ncreate partition primary{part}\r\nformat fs={fs} label=\"{}\"{quick}\r\n",
        if opt.gpt { "gpt" } else { "mbr" },
        opt.clean_label()
    );
    if !opt.gpt {
        script.push_str("active\r\n");
    }
    script.push_str("assign\r\nexit\r\n");
    if opt.full_format {
        util::info(&tr!(
            "Tam biçimlendirme seçildi; bellek boyutuna göre çok uzun sürebilir.",
            "Full format was chosen; depending on the drive size it can take a long time."
        ));
    }
    let file = std::env::temp_dir().join(format!("cwb-usb-{}.txt", std::process::id()));
    std::fs::write(&file, script)?;
    let result = util::run("diskpart.exe", &["/s", &file.to_string_lossy()]);
    let _ = std::fs::remove_file(&file);
    result.with_context(|| {
        tr!(
            "diskpart belleği hazırlayamadı. Bellekteki bir dosya açıksa kapatıp yeniden deneyin.",
            "diskpart could not prepare the drive. If a file on the drive is open, close it and try again."
        )
    })?;
    // Harf birkac saniye icinde gelir.
    for _ in 0..20 {
        let out = util::powershell(&format!(
            "Get-Partition -DiskNumber {disk} | Where-Object {{ $_.DriveLetter }} | Select-Object -First 1 -ExpandProperty DriveLetter"
        ))
        .unwrap_or_default();
        if let Some(c) = out
            .trim()
            .chars()
            .next()
            .filter(|c| c.is_ascii_alphabetic())
        {
            util::info(&tr!("Yeni bölüm: {c}:", "New partition: {c}:"));
            return Ok(c);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    bail!(tr!(
        "Bellek biçimlendirildi ama sürücü harfi alınamadı.",
        "The drive was formatted but did not get a drive letter."
    ))
}

/// BIOS bilgisayarlar icin MBR ve bolum basina Windows onyukleme kodu yazar.
fn bios_boot(src: &Path, letter: &char) -> Result<()> {
    let bootsect = src.join(r"boot\bootsect.exe");
    if !bootsect.exists() {
        util::warn(&tr!(
            "ISO'da boot\\bootsect.exe yok; bellek yalnızca UEFI bilgisayarlarda açılabilir.",
            "The ISO has no boot\\bootsect.exe; the drive may start only on UEFI computers."
        ));
        return Ok(());
    }
    util::step(&tr!(
        "BIOS için önyükleme kodu yazılıyor (bootsect)",
        "Writing boot code for BIOS (bootsect)"
    ));
    util::run(
        &bootsect.to_string_lossy(),
        &["/nt60", &format!("{letter}:"), "/force", "/mbr"],
    )
    .context(tr!(
        "bootsect çalışmadı; bellek yalnızca UEFI bilgisayarlarda açılabilir",
        "bootsect failed; the drive may start only on UEFI computers"
    ))?;
    Ok(())
}

/// install.wim'i FAT32'ye sigan install.swm parcalarina boler.
///
/// DISM bellege dogrudan yazinca cok yavaslar: Windows cikarilabilir bellekte
/// yazma onbellegini kapatir, DISM de kucuk parcalarla yazar. Bu yuzden once
/// bilgisayarin kendi diskindeki gecici klasore bolunur, parcalar sonra
/// buyuk ve onceden ayrilmis bloklarla bellege kopyalanir. Yer yoksa dogrudan.
fn split_wim(wim: &Path, dst_sources: &Path, wim_size: u64) -> Result<()> {
    let temp = std::env::temp_dir().join(format!("cwb-swm-{}", std::process::id()));
    let local = free_space(&std::env::temp_dir())
        .is_some_and(|free| free > wim_size + wim_size / 10 + (1 << 30));
    let out_dir = if local {
        std::fs::create_dir_all(&temp)?;
        temp.clone()
    } else {
        util::info(&tr!(
            "Geçici klasörde yer yok; parçalar doğrudan belleğe yazılıyor (daha yavaş).",
            "Not enough room in the temp folder; writing the parts straight to the drive (slower)."
        ));
        dst_sources.to_path_buf()
    };
    let result = (|| -> Result<()> {
        let image = format!("/ImageFile:{}", wim.display());
        let parts = format!("/SWMFile:{}", out_dir.join("install.swm").display());
        let code = util::run_streaming(
            "dism.exe",
            &[
                "/Split-Image",
                &image,
                &parts,
                &format!("/FileSize:{SWM_MB}"),
            ],
        )?;
        if code != 0 {
            bail!(tr!(
                "install.wim parçalanamadı (DISM kodu {code}).",
                "Could not split install.wim (DISM code {code})."
            ));
        }
        if local {
            util::step(&tr!(
                "Adım 2/2: Parçalar belleğe kopyalanıyor",
                "Step 2/2: Copying the parts to the drive"
            ));
            let total = dir_size(&temp)?;
            let mut copy = Copy {
                dst: dst_sources.to_path_buf(),
                skip: None,
                done: std::collections::HashSet::new(),
            };
            copy.tree(&temp, Path::new(""), &mut Progress::new(total))?;
        }
        Ok(())
    })();
    if local {
        let _ = std::fs::remove_dir_all(&temp);
    }
    result
}

/// Yolun bulundugu suruculerdeki bos yer.
fn free_space(path: &Path) -> Option<u64> {
    let out = util::powershell(&format!(
        "([IO.DriveInfo]'{}').AvailableFreeSpace",
        util::ps_escape(path)
    ))
    .ok()?;
    out.trim().parse().ok()
}

fn dir_size(dir: &Path) -> Result<u64> {
    let mut total = 0;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        total += if meta.is_dir() {
            dir_size(&entry.path())?
        } else {
            meta.len()
        };
    }
    Ok(total)
}

/// Kopyalama ilerlemesi; her %5'te bir satir yazar.
struct Progress {
    total: u64,
    done: u64,
    shown: u64,
}

impl Progress {
    fn new(total: u64) -> Self {
        Progress {
            total: total.max(1),
            done: 0,
            shown: 0,
        }
    }

    fn add(&mut self, n: u64) {
        self.done += n;
        let pct = self.done * 100 / self.total;
        if pct >= self.shown + 5 {
            self.shown = pct - pct % 5;
            util::info(&tr!(
                "%{} kopyalandı ({} / {})",
                "{}% copied ({} / {})",
                self.shown,
                size_text(self.done),
                size_text(self.total)
            ));
        }
    }
}

/// Kopyalama sirasinda hangi tarafin bozuldugu.
#[derive(Debug)]
enum Side {
    /// ISO'dan okunamadi (ISO ayrilmis olabilir; yeniden baglanip denenir).
    Source(std::io::Error),
    /// Bellege yazilamadi.
    Target(std::io::Error),
}

impl std::fmt::Display for Side {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Side::Source(e) => write!(
                f,
                "{} {e}",
                tr!("ISO'dan okunamadı:", "Could not read from the ISO:")
            ),
            Side::Target(e) => write!(
                f,
                "{} {e}",
                tr!("Belleğe yazılamadı:", "Could not write to the drive:")
            ),
        }
    }
}

impl std::error::Error for Side {}

/// Kopyalama hatasi yeniden denenirken en fazla kac kez.
const RETRIES: u32 = 5;

/// Hata kopyalamadan geliyorsa: ISO tarafi `Some(true)`, bellek `Some(false)`.
fn side_of(e: &anyhow::Error) -> Option<bool> {
    e.chain().find_map(|c| match c.downcast_ref::<Side>()? {
        Side::Source(_) => Some(true),
        Side::Target(_) => Some(false),
    })
}

/// Bellek yeniden erisilebilir olana kadar (en cok 30 sn) bekler.
fn wait_for(dst: &Path) {
    std::thread::sleep(std::time::Duration::from_secs(3));
    for _ in 0..27 {
        if std::fs::read_dir(dst).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// Klasor agacini kopyalar. Biten dosyalar hatirlanir; ISO yeniden
/// baglaninca kopyalama kaldigi yerden surer.
struct Copy {
    dst: PathBuf,
    /// Kopyalanmayacak dosya (koke gore).
    skip: Option<PathBuf>,
    /// Bitmis dosyalar (koke gore).
    done: std::collections::HashSet<PathBuf>,
}

impl Copy {
    fn tree(&mut self, root: &Path, rel: &Path, progress: &mut Progress) -> Result<()> {
        let dir = root.join(rel);
        std::fs::create_dir_all(self.dst.join(rel)).map_err(Side::Target)?;
        for entry in std::fs::read_dir(&dir).map_err(Side::Source)? {
            let entry = entry.map_err(Side::Source)?;
            let rel = rel.join(entry.file_name());
            if entry.metadata().map_err(Side::Source)?.is_dir() {
                self.tree(root, &rel, progress)?;
            } else if self.skip.as_ref() != Some(&rel) && !self.done.contains(&rel) {
                let from = root.join(&rel);
                copy_file(&from, &self.dst.join(&rel), progress).with_context(|| {
                    tr!("Kopyalanamadı: {}", "Could not copy: {}", rel.display())
                })?;
                self.done.insert(rel);
            }
        }
        Ok(())
    }
}

/// Kopyalama blogu. Bellekte yazma onbellegi kapali oldugundan buyuk bloklar
/// cok daha hizlidir.
const CHUNK: usize = 8 << 20;

/// Bir dosyayi kopyalar. Hiz icin:
/// - Hedef dosyanin boyutu en bastan ayrilir; FAT32 her blokta tabloyu
///   (FAT) yeniden yazmaz, kumeler bir kerede ve art arda ayrilir.
/// - Buyuk dosyalarda okuma ayri bir is parcaciginda yapilir; ISO'dan okuma
///   ile bellege yazma ayni anda yurur.
///
/// Hata olursa ilerlemeden bu dosyanin sayilan kismi geri alinir.
fn copy_file(from: &Path, to: &Path, progress: &mut Progress) -> Result<()> {
    let mut counted = 0u64;
    let res = copy_file_counted(from, to, progress, &mut counted);
    if res.is_err() {
        progress.done = progress.done.saturating_sub(counted);
    }
    res
}

fn copy_file_counted(
    from: &Path,
    to: &Path,
    progress: &mut Progress,
    counted: &mut u64,
) -> Result<()> {
    let mut input = std::fs::File::open(from).map_err(Side::Source)?;
    let len = input.metadata().map_err(Side::Source)?.len();
    let mut output = std::fs::File::create(to).map_err(Side::Target)?;
    if len > 0 {
        output.set_len(len).map_err(Side::Target)?;
    }
    if len <= CHUNK as u64 {
        let mut buf = Vec::with_capacity(len as usize);
        input.read_to_end(&mut buf).map_err(Side::Source)?;
        output.write_all(&buf).map_err(Side::Target)?;
        progress.add(buf.len() as u64);
        *counted += buf.len() as u64;
    } else {
        let (tx, rx) = std::sync::mpsc::sync_channel::<std::io::Result<Vec<u8>>>(3);
        let reader = std::thread::spawn(move || loop {
            let mut buf = vec![0u8; CHUNK];
            let mut filled = 0;
            let res = loop {
                match input.read(&mut buf[filled..]) {
                    Ok(0) => break Ok(()),
                    Ok(n) => {
                        filled += n;
                        if filled == CHUNK {
                            break Ok(());
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => break Err(e),
                }
            };
            if let Err(e) = res {
                let _ = tx.send(Err(e));
                return;
            }
            if filled == 0 {
                return;
            }
            buf.truncate(filled);
            if tx.send(Ok(buf)).is_err() {
                return;
            }
        });
        let mut written = 0u64;
        for chunk in rx {
            let chunk = chunk.map_err(Side::Source)?;
            output.write_all(&chunk).map_err(Side::Target)?;
            written += chunk.len() as u64;
            progress.add(chunk.len() as u64);
            *counted += chunk.len() as u64;
        }
        let _ = reader.join();
        if written != len {
            return Err(Side::Source(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                tr!(
                    "dosya eksik okundu ({written} / {len} bayt)",
                    "the file was read incompletely ({written} / {len} bytes)"
                ),
            ))
            .into());
        }
    }
    output.flush().map_err(Side::Target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_fit_the_file_system() {
        let mut o = Options {
            label: "Carl Windows 11 Kurulum!".into(),
            ..Options::default()
        };
        assert_eq!(o.clean_label(), "CARL WINDOW");
        o.ntfs = true;
        assert_eq!(o.clean_label(), "Carl Windows 11 Kurulum");
        o.label = "!!!".into();
        assert_eq!(o.clean_label(), "CARL_WIN");
    }

    #[test]
    fn copy_errors_tell_which_side_failed() {
        let not_ready = || std::io::Error::from_raw_os_error(21);
        let e = anyhow::Error::from(Side::Target(not_ready())).context("Kopyalanamadı: x");
        assert_eq!(side_of(&e), Some(false));
        let e = anyhow::Error::from(Side::Source(not_ready())).context("Kopyalanamadı: x");
        assert_eq!(side_of(&e), Some(true));
        assert_eq!(side_of(&anyhow!("başka")), None);
    }

    #[test]
    fn plan_shows_the_total_and_both_steps() {
        let text = plan_text(5_578_141_562, Some(4_849_626_137));
        for part in ["5.6 GB", "0.7 GB", "4.8 GB"] {
            assert!(text.contains(part), "{text}");
        }
        assert!(plan_text(5_578_141_562, None).contains("5.6 GB"));
    }

    #[test]
    fn gpt_with_ntfs_is_refused() {
        let o = Options::default();
        assert!(o.problem().is_none());
        assert_eq!(o.target(), "BIOS + UEFI");
        let o = Options {
            gpt: true,
            ntfs: true,
            ..Options::default()
        };
        assert!(o.problem().is_some());
    }

    #[test]
    fn disk_list_reads_powershell_json() {
        let json = r#"[{"Number":2,"Name":"SanDisk Ultra","Size":30765219840,"Removable":true,"Letters":"E:"}]"#;
        let disks: Vec<Disk> = serde_json::from_str(json).unwrap();
        assert_eq!(disks[0].number, 2);
        assert_eq!(disks[0].label(), "SanDisk Ultra (E:)  ·  31 GB");
    }
}
