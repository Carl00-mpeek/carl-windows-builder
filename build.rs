//! Exe simgesini ve surum bilgisini gomer: assets/logo.ico -> .rc -> baglayici.
//! GNU hedefinde MinGW'nin windres'i, MSVC'de Windows SDK'nin rc.exe'si kullanilir.
//! Ikisi de yoksa derleme durmaz, exe simgesiz cikar ve uyari yazilir.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/logo.ico");
    let target = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let script = out.join("cwb.rc");
    std::fs::write(&script, resource(&root.join("assets").join("logo.ico"))).unwrap();

    let (mut tool, object) = match target.as_str() {
        "gnu" => {
            let object = out.join("cwb-res.o");
            let mut c = Command::new("windres");
            c.args(["-O", "coff", "-i"]).arg(&script);
            c.arg("-o").arg(&object);
            (c, object)
        }
        "msvc" => {
            let object = out.join("cwb.res");
            let mut c = Command::new(find_rc().unwrap_or_else(|| "rc.exe".into()));
            c.args(["/nologo", "/fo"]).arg(&object).arg(&script);
            (c, object)
        }
        _ => return,
    };
    if tool.status().is_ok_and(|s| s.success()) {
        println!("cargo:rustc-link-arg-bins={}", object.display());
    } else {
        println!("cargo:warning=windres/rc.exe calismadi; exe simgesiz derleniyor");
    }
}

fn find_rc() -> Option<PathBuf> {
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let found = std::fs::read_dir(kits).ok()?.flatten();
    found
        .map(|e| e.path().join(r"x64\rc.exe"))
        .filter(|p| p.exists())
        .max()
}

fn resource(ico: &Path) -> String {
    let ico = ico.display().to_string().replace('\\', "\\\\");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let part = |name: &str| std::env::var(format!("CARGO_PKG_VERSION_{name}")).unwrap();
    let nums = format!("{},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH"));
    format!(
        r#"1 ICON "{ico}"
1 VERSIONINFO
FILEVERSION {nums}
PRODUCTVERSION {nums}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Carl Windows Builder"
      VALUE "FileVersion", "{version}"
      VALUE "OriginalFilename", "cwb.exe"
      VALUE "ProductName", "Carl Windows Builder"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}
