//! Onyuklenebilir ISO uretimi. Oncelik: ADK oscdimg. Yoksa: Windows yerlesik
//! IMAPI2 (PowerShell). Ikisi de BIOS ve UEFI ile acilan ISO uretir.

use crate::lang::t;
use crate::tr;
use crate::util;
use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};

/// oscdimg.exe yolunu bulur (ADK veya PATH).
pub fn find_oscdimg() -> Option<PathBuf> {
    if let Some(adk) = crate::dism::adk_tool(r"Oscdimg\oscdimg.exe") {
        return Some(adk);
    }
    // PATH'te var mi?
    if let Ok(out) = util::capture("where", &["oscdimg.exe"]) {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = s.lines().next() {
                let p = PathBuf::from(line.trim());
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// ISO olusturur. oscdimg varsa onu, yoksa IMAPI2 fallback'i dener.
pub fn build_iso(iso_root: &Path, out_iso: &Path, label: &str, scratch: &Path) -> Result<()> {
    if let Some(oscdimg) = find_oscdimg() {
        util::step(&tr!(
            "oscdimg kullaniliyor: {}",
            "Using oscdimg: {}",
            oscdimg.display()
        ));
        // oscdimg yollari OEM kod sayfasiyla cevirir: "Masaüstü" -> "Masa³st³", Error 3.
        // ASCII olmayan hedefe once ASCII bir gecici yola yaz, sonra tasi.
        let staged = staging_path(out_iso, scratch);
        let target = staged.as_deref().unwrap_or(out_iso);
        build_with_oscdimg(&oscdimg, iso_root, target, label)?;
        if let Some(tmp) = &staged {
            move_file(tmp, out_iso)?;
        }
        Ok(())
    } else {
        util::step(t(
            "ISO, Windows'un kendi araciyla (IMAPI2) yaziliyor.",
            "Writing the ISO with the tool built into Windows (IMAPI2).",
        ));
        build_with_imapi2(iso_root, out_iso, label, scratch)
    }
}

/// Hedef yol ASCII degilse oscdimg icin ASCII bir gecici yol (calisma klasorunde) dondurur.
fn staging_path(out_iso: &Path, scratch: &Path) -> Option<PathBuf> {
    let ascii = |p: &Path| p.to_string_lossy().is_ascii();
    if ascii(out_iso) || !ascii(scratch) {
        return None;
    }
    Some(scratch.join("cwb-output.iso"))
}

/// Dosyayi tasir; farkli suruculerde kopyalayip siler.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    let _ = std::fs::remove_file(to);
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    util::info(&tr!(
        "ISO hedef klasore kopyalaniyor: {}",
        "Copying the ISO to the target folder: {}",
        to.display()
    ));
    let copied = std::fs::copy(from, to);
    let _ = std::fs::remove_file(from);
    copied.map_err(|e| {
        anyhow!(tr!(
            "ISO hedefe tasinamadi ({}): {e}",
            "Could not move the ISO to its target ({}): {e}",
            to.display()
        ))
    })?;
    Ok(())
}

fn build_with_oscdimg(oscdimg: &Path, iso_root: &Path, out_iso: &Path, label: &str) -> Result<()> {
    let bios = iso_root.join("boot").join("etfsboot.com");
    let uefi = iso_root
        .join("efi")
        .join("microsoft")
        .join("boot")
        .join("efisys.bin");

    let root_s = iso_root.to_string_lossy().to_string();
    let out_s = out_iso.to_string_lossy().to_string();
    let label_arg = format!("-l{label}");

    let bootdata;
    let mut args: Vec<&str> = vec!["-m", "-o", "-u2", "-udfver102", &label_arg];

    if bios.exists() && uefi.exists() {
        bootdata = format!(
            "-bootdata:2#p0,e,b{}#pEF,e,b{}",
            bios.display(),
            uefi.display()
        );
        args.push(&bootdata);
    } else if uefi.exists() {
        bootdata = format!("-pEF -e -b{}", uefi.display());
        // Bu bicimde ayri argumanlar gerekir; basitlik icin tek -b kullan.
        args.push("-bootdata:1#pEF,e,b");
        // Not: UEFI-only oscdimg sozdizimi icin asagidaki daha guvenli:
        args.pop();
        args.push(&bootdata);
    } else {
        return Err(anyhow!(tr!(
            "Onyukleme dosyalari bulunamadi (etfsboot.com / efisys.bin). ISO onyuklenemez olurdu.",
            "Boot files not found (etfsboot.com / efisys.bin). The ISO would not boot."
        )));
    }

    args.push(&root_s);
    args.push(&out_s);

    let oscdimg_s = oscdimg.to_string_lossy().to_string();
    util::info(&format!("oscdimg {}", args.join(" ")));
    let code = util::run_streaming(&oscdimg_s, &args)?;
    if code != 0 {
        return Err(anyhow!(tr!(
            "oscdimg hata kodu {code}",
            "oscdimg failed with code {code}"
        )));
    }
    Ok(())
}

/// IMAPI2 (PowerShell) ile BIOS ve UEFI onyuklemeli ISO olusturur (fallback).
fn build_with_imapi2(iso_root: &Path, out_iso: &Path, label: &str, scratch: &Path) -> Result<()> {
    let uefi = iso_root
        .join("efi")
        .join("microsoft")
        .join("boot")
        .join("efisys.bin");
    if !uefi.exists() {
        return Err(anyhow!(tr!(
            "efisys.bin yok; IMAPI2 ile onyuklenebilir ISO uretilemez. ADK oscdimg kullanin.",
            "efisys.bin is missing; IMAPI2 cannot create a bootable ISO. Use oscdimg from the ADK."
        )));
    }

    let bios = iso_root.join("boot").join("etfsboot.com");
    if !bios.exists() {
        util::warn(t(
            "etfsboot.com yok; ISO yalnizca UEFI ile acilir.",
            "etfsboot.com is missing; the ISO will boot on UEFI only.",
        ));
    }

    // Kanitlanmis "New-ISOFile" deseni: IMAPI2FS + gomulu C# ISOFile yardimcisi
    // IStream'i dosyaya yazar. Windows PowerShell 5.1 (powershell.exe) ile calisir.
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$root = '{root}'
$out  = '{out}'
$bios = '{bios}'
$uefi = '{uefi}'
$label = '{label}'

$typeDef = @'
public class ISOFile {{
  public unsafe static void Create(string Path, object Stream, int BlockSize, int TotalBlocks) {{
    int bytes = 0;
    byte[] buf = new byte[BlockSize];
    var ptr = (System.IntPtr)(&bytes);
    var o = System.IO.File.Create(Path);
    var i = Stream as System.Runtime.InteropServices.ComTypes.IStream;
    if (o != null) {{
      while (TotalBlocks-- > 0) {{ i.Read(buf, BlockSize, ptr); o.Write(buf, 0, bytes); }}
      o.Flush(); o.Close();
    }}
  }}
}}
'@
$cp = New-Object System.CodeDom.Compiler.CompilerParameters
$cp.CompilerOptions = '/unsafe'
Add-Type -CompilerParameters $cp -TypeDefinition $typeDef

$fsi = New-Object -ComObject IMAPI2FS.MsftFileSystemImage
$fsi.FreeMediaBlocks = 0      # varsayilan CD siniri (650 MB) kalksin
$fsi.FileSystemsToCreate = 4   # UDF
$fsi.UDFRevision = 0x102
$fsi.VolumeName = $label

function New-BootEntry($file, $platform) {{
  $stream = New-Object -ComObject ADODB.Stream
  $stream.Open()
  $stream.Type = 1
  $stream.LoadFromFile($file)
  $entry = New-Object -ComObject IMAPI2FS.BootOptions
  $entry.AssignBootImage($stream)
  $entry.Emulation = 0         # none
  $entry.PlatformId = $platform
  $entry
}}
# BIOS girdisi once gelmeli: eski BIOS yalnizca ilk girdiye bakar.
$entries = @()
if (Test-Path -LiteralPath $bios) {{ $entries += (New-BootEntry $bios 0).PSObject.BaseObject }}
$entries += (New-BootEntry $uefi 0xEF).PSObject.BaseObject
$fsi.BootImageOptionsArray = [object[]]$entries

$fsi.Root.AddTree($root, $false)
$result = $fsi.CreateResultImage()
[ISOFile]::Create($out, $result.ImageStream, $result.BlockSize, $result.TotalBlocks)
Write-Output 'IMAPI2-OK'
"#,
        root = util::ps_escape(iso_root),
        out = util::ps_escape(out_iso),
        bios = util::ps_escape(&bios),
        uefi = util::ps_escape(&uefi),
        label = label.replace('\'', "''"),
    );

    let script_path = scratch.join("make_iso_imapi2.ps1");
    // BOM: PowerShell 5.1 BOM'suz dosyayi UTF-8 saymaz, Turkce yollar bozulur.
    std::fs::write(&script_path, format!("\u{feff}{script}"))?;
    let out = util::powershell(&format!("& '{}'", util::ps_escape(&script_path)))?;
    if !out.contains("IMAPI2-OK") {
        return Err(anyhow!(tr!(
            "IMAPI2 ISO uretimi dogrulanamadi:\n{out}",
            "Could not confirm that IMAPI2 created the ISO:\n{out}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El Torito katalogundaki onyukleme girdilerinin platformlari (0 BIOS, 0xEF UEFI).
    fn boot_platforms(iso: &Path) -> Vec<u8> {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(iso).unwrap();
        let mut sector = |n: u64| {
            let mut buf = vec![0u8; 2048];
            file.seek(SeekFrom::Start(n * 2048)).unwrap();
            file.read_exact(&mut buf).unwrap();
            buf
        };
        let record = sector(17);
        assert_eq!(&record[7..30], b"EL TORITO SPECIFICATION");
        let lba = u32::from_le_bytes(record[0x47..0x4b].try_into().unwrap());
        let catalog = sector(lba.into());
        assert_eq!(catalog[32], 0x88);
        let mut found = vec![catalog[1]];
        // Her bolum: 32 baytlik baslik (0x90, sonuncuda 0x91), ardindan girdiler.
        let mut at = 64;
        while matches!(catalog[at], 0x90 | 0x91) {
            let last = catalog[at] == 0x91;
            found.push(catalog[at + 1]);
            at += 32 * (1 + usize::from(catalog[at + 2]));
            if last {
                break;
            }
        }
        found
    }

    #[test]
    fn non_ascii_target_is_staged_in_scratch() {
        let scratch = Path::new(r"C:\cwb-work\scratch");
        let tr_out = Path::new(r"C:\Users\x\OneDrive\Masaüstü\a.iso");
        assert_eq!(
            staging_path(tr_out, scratch),
            Some(scratch.join("cwb-output.iso"))
        );
        assert_eq!(staging_path(Path::new(r"C:\ISO\a.iso"), scratch), None);
        assert_eq!(staging_path(tr_out, Path::new(r"C:\iş\scratch")), None);
    }

    #[test]
    fn move_file_replaces_target() {
        let dir = std::env::temp_dir().join(format!("cwb mv ü {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.iso"), dir.join("Masaüstü.iso"));
        std::fs::write(&a, b"new").unwrap();
        std::fs::write(&b, b"old").unwrap();
        move_file(&a, &b).unwrap();
        let got = std::fs::read(&b).unwrap();
        let a_gone = !a.exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got, b"new");
        assert!(a_gone);
    }

    /// Gercek Windows dosyalarindan ISO. CWB_TEST_ISO_ROOT: acilmis ISO klasoru,
    /// CWB_TEST_ISO_OUT: yazilacak dosya. Sanal makinede acilisi denemek icin.
    #[test]
    #[ignore]
    fn imapi2_writes_iso_from_real_files() {
        let root = PathBuf::from(std::env::var("CWB_TEST_ISO_ROOT").unwrap());
        let out = PathBuf::from(std::env::var("CWB_TEST_ISO_OUT").unwrap());
        build_with_imapi2(&root, &out, "CWB_TEST", &std::env::temp_dir()).unwrap();
        assert_eq!(boot_platforms(&out), [0, 0xEF]);
    }

    /// CD sinirindan (650 MB) buyuk ISO uretilebilmeli, BIOS ve UEFI ile acilmali. ~1,6 GB disk kullanir:
    /// `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn imapi2_writes_iso_larger_than_cd() {
        let dir = std::env::temp_dir().join(format!("cwb ışık's {}", std::process::id()));
        let root = dir.join("root");
        let boot = root.join("efi").join("microsoft").join("boot");
        std::fs::create_dir_all(&boot).unwrap();
        std::fs::write(boot.join("efisys.bin"), vec![0u8; 1_474_560]).unwrap();
        std::fs::create_dir_all(root.join("boot")).unwrap();
        std::fs::write(root.join("boot").join("etfsboot.com"), vec![0u8; 4096]).unwrap();
        let size = 800 * 1024 * 1024;
        let big = std::fs::File::create(root.join("big.bin")).unwrap();
        big.set_len(size).unwrap();
        drop(big);

        let out = dir.join("out.iso");
        let result = build_with_imapi2(&root, &out, "CWB_TEST", &dir);
        let written = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        let platforms = result.is_ok().then(|| boot_platforms(&out));
        let _ = std::fs::remove_dir_all(&dir);
        result.unwrap();
        assert_eq!(platforms.unwrap(), [0, 0xEF]);
        assert!(written > size, "ISO cok kucuk: {written}");
    }
}
