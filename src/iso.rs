//! Onyuklenebilir ISO uretimi. Oncelik: ADK oscdimg. Yoksa: Windows yerlesik
//! IMAPI2 (PowerShell) ile UEFI onyuklemeli ISO (en iyi caba).

use crate::lang::t;
use crate::tr;
use crate::util;
use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};

/// oscdimg.exe yolunu bulur (ADK veya PATH).
pub fn find_oscdimg() -> Option<PathBuf> {
    let adk = PathBuf::from(
        r"C:\Program Files (x86)\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\amd64\Oscdimg\oscdimg.exe",
    );
    if adk.exists() {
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
        build_with_oscdimg(&oscdimg, iso_root, out_iso, label)
    } else {
        util::warn(t(
            "oscdimg (ADK) bulunamadi; IMAPI2 (UEFI) fallback deneniyor.",
            "oscdimg (ADK) not found; trying IMAPI2 (UEFI) instead.",
        ));
        util::warn(
            t("Daha saglam BIOS+UEFI ISO icin Windows ADK 'Deployment Tools' kurulmasi onerilir.", "For a more reliable BIOS+UEFI ISO, installing the Windows ADK 'Deployment Tools' is recommended."),
        );
        build_with_imapi2(iso_root, out_iso, label, scratch)
    }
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

/// IMAPI2 (PowerShell) ile UEFI onyuklemeli ISO olusturur (fallback).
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

    // Kanitlanmis "New-ISOFile" deseni: IMAPI2FS + gomulu C# ISOFile yardimcisi
    // IStream'i dosyaya yazar. Windows PowerShell 5.1 (powershell.exe) ile calisir.
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$root = '{root}'
$out  = '{out}'
$boot = '{boot}'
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

$bootStream = New-Object -ComObject ADODB.Stream
$bootStream.Open()
$bootStream.Type = 1
$bootStream.LoadFromFile($boot)
$bopt = New-Object -ComObject IMAPI2FS.BootOptions
$bopt.AssignBootImage($bootStream)
$bopt.Emulation = 0            # none
$bopt.PlatformId = 0xEF        # EFI
$fsi.BootImageOptions = $bopt

$fsi.Root.AddTree($root, $false)
$result = $fsi.CreateResultImage()
[ISOFile]::Create($out, $result.ImageStream, $result.BlockSize, $result.TotalBlocks)
Write-Output 'IMAPI2-OK'
"#,
        root = util::ps_escape(iso_root),
        out = util::ps_escape(out_iso),
        boot = util::ps_escape(&uefi),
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

    /// CD sinirindan (650 MB) buyuk ISO uretilebilmeli. ~1,6 GB disk kullanir:
    /// `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn imapi2_writes_iso_larger_than_cd() {
        let dir = std::env::temp_dir().join(format!("cwb ışık's {}", std::process::id()));
        let root = dir.join("root");
        let boot = root.join("efi").join("microsoft").join("boot");
        std::fs::create_dir_all(&boot).unwrap();
        std::fs::write(boot.join("efisys.bin"), vec![0u8; 1_474_560]).unwrap();
        let size = 800 * 1024 * 1024;
        let big = std::fs::File::create(root.join("big.bin")).unwrap();
        big.set_len(size).unwrap();
        drop(big);

        let out = dir.join("out.iso");
        let result = build_with_imapi2(&root, &out, "CWB_TEST", &dir);
        let written = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        let _ = std::fs::remove_dir_all(&dir);
        result.unwrap();
        assert!(written > size, "ISO cok kucuk: {written}");
    }
}
