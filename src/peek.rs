//! Imaji mount etmeden icindeki Windows surumunu okur: gereken iki dosya
//! wimgapi.dll ile install.wim/esd'den cikarilir, SOFTWARE hive'i dogrudan
//! ayristirilir. `reg load` ve DISM mount gerekmez.

use crate::lang::t;
use crate::tr;
use crate::util;
use crate::winver::WinVersion;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::ffi::{c_void, CStr};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

const FILES: [&str; 2] = [
    r"Windows\System32\config\SOFTWARE",
    r"Windows\System32\ntdll.dll",
];

/// Imajin surumu ve mimarisi ("x64").
pub fn version(wim: &Path, index: u32) -> Result<(WinVersion, &'static str)> {
    let dir = TempDir(std::env::temp_dir().join(format!("cwb-peek-{}", std::process::id())));
    for file in FILES {
        if let Some(parent) = dir.0.join(file).parent() {
            util::ensure_dir(parent)?;
        }
    }
    extract(wim, index, &dir.0, &FILES).context(t(
        "ISO'daki Windows surumu okunamadi",
        "Could not read the Windows version in the ISO",
    ))?;

    let hive = std::fs::read(dir.0.join(FILES[0]))?;
    let values = key_values(&hive, &["Microsoft", "Windows NT", "CurrentVersion"]).context(t(
        "Windows surum kaydi cozulemedi",
        "Could not parse the Windows version key",
    ))?;
    let text = |name: &str| values.get(name).cloned().unwrap_or_default();
    let number = |name: &str| text(name).parse().unwrap_or(0);
    let version = WinVersion {
        product_name: text("ProductName"),
        edition_id: text("EditionID"),
        display_version: text("DisplayVersion"),
        installation_type: text("InstallationType"),
        current_build: number("CurrentBuildNumber"),
        ubr: number("UBR"),
    };
    Ok((version, crate::latest::image_arch(&dir.0)?))
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---- wimgapi.dll ----

type Handle = *mut c_void;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: Handle, flags: u32) -> Handle;
    fn GetProcAddress(module: Handle, name: *const i8) -> *mut c_void;
}

#[link(name = "ntdll")]
extern "system" {
    fn RtlAdjustPrivilege(privilege: u32, enable: u8, thread: u8, was: *mut u8) -> i32;
}

/// wimgapi dosya cikarmak icin ister: SeSecurity, SeBackup, SeRestore. Yonetici
/// isleminde bulunurlar ama kapali gelirler.
const PRIVILEGES: [u32; 3] = [8, 17, 18];

type CreateFile = unsafe extern "system" fn(*const u16, u32, u32, u32, u32, *mut u32) -> Handle;
type SetTemporaryPath = unsafe extern "system" fn(Handle, *const u16) -> i32;
type LoadImage = unsafe extern "system" fn(Handle, u32) -> Handle;
type ExtractImagePath = unsafe extern "system" fn(Handle, *const u16, *const u16, u32) -> i32;
type CloseHandle = unsafe extern "system" fn(Handle) -> i32;

const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
const WIM_GENERIC_READ: u32 = 0x8000_0000;
const WIM_OPEN_EXISTING: u32 = 3;
/// install.esd'nin kati (solid) sikistirmasi icin gerekir; .wim'de etkisizdir.
const WIM_FLAG_CHUNKED: u32 = 0x2000_0000;

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn check(ok: bool) -> std::io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn proc(module: Handle, name: &CStr) -> Result<*mut c_void> {
    // SAFETY: modul yuklu, ad NUL ile biter.
    let p = unsafe { GetProcAddress(module, name.as_ptr().cast()) };
    check(!p.is_null()).context("wimgapi.dll")?;
    Ok(p)
}

/// `files`'i imajdan `dir` altina cikarir; hedef klasorler var olmalidir.
pub fn extract(wim: &Path, index: u32, dir: &Path, files: &[&str]) -> Result<()> {
    let dll = wide(Path::new("wimgapi.dll"));
    // SAFETY: imzalar wimgapi.h ile ayni; metinler NUL ile biter ve cagri
    // boyunca yasar; acilan her tutamac bu blokta kapatilir.
    unsafe {
        for privilege in PRIVILEGES {
            // Acilamazsa cikarma asagida anlasilir bir hatayla durur.
            RtlAdjustPrivilege(privilege, 1, 0, &mut 0);
        }
        let module = LoadLibraryExW(
            dll.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        check(!module.is_null()).context("wimgapi.dll")?;
        let create: CreateFile = std::mem::transmute(proc(module, c"WIMCreateFile")?);
        let set_temp: SetTemporaryPath = std::mem::transmute(proc(module, c"WIMSetTemporaryPath")?);
        let load: LoadImage = std::mem::transmute(proc(module, c"WIMLoadImage")?);
        let extract_path: ExtractImagePath =
            std::mem::transmute(proc(module, c"WIMExtractImagePath")?);
        let close: CloseHandle = std::mem::transmute(proc(module, c"WIMCloseHandle")?);

        let file = create(
            wide(wim).as_ptr(),
            WIM_GENERIC_READ,
            WIM_OPEN_EXISTING,
            WIM_FLAG_CHUNKED,
            0,
            std::ptr::null_mut(),
        );
        check(!file.is_null()).with_context(|| wim.display().to_string())?;
        let work = || -> Result<()> {
            check(set_temp(file, wide(dir).as_ptr()) != 0)?;
            let image = load(file, index);
            check(!image.is_null()).with_context(|| tr!("{index}. surum", "Edition {index}"))?;
            let result = files.iter().try_for_each(|name| {
                let from = wide(Path::new(&format!(r"\{name}")));
                let to = wide(&dir.join(name));
                check(extract_path(image, from.as_ptr(), to.as_ptr(), 0) != 0)
                    .with_context(|| name.to_string())
            });
            close(image);
            result
        };
        let result = work();
        close(file);
        result
    }
}

// ---- Registry hive bicimi ("regf") ----

struct Hive<'a>(&'a [u8]);

impl<'a> Hive<'a> {
    fn bytes(&self, at: usize, len: usize) -> Option<&'a [u8]> {
        self.0.get(at..at.checked_add(len)?)
    }

    fn u16(&self, at: usize) -> Option<usize> {
        let b = self.bytes(at, 2)?;
        Some(u16::from_le_bytes([b[0], b[1]]).into())
    }

    fn u32(&self, at: usize) -> Option<usize> {
        let b = self.bytes(at, 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }

    /// `at`'ta yazan hucrenin verisinin dosyadaki yeri.
    fn cell(&self, at: usize) -> Option<usize> {
        self.u32(at)?.checked_add(0x1000 + 4)
    }

    fn name(&self, at: usize, len: usize, ascii: bool) -> Option<String> {
        let b = self.bytes(at, len)?;
        Some(if ascii {
            b.iter().map(|c| char::from(*c)).collect()
        } else {
            utf16(b)
        })
    }

    /// Alt anahtar listesindeki "nk" hucreleri.
    fn subkeys(&self, list: usize, depth: u32, out: &mut Vec<usize>) -> Option<()> {
        let kind = self.bytes(list, 2)?;
        let step = if matches!(kind, b"lf" | b"lh") { 8 } else { 4 };
        for i in 0..self.u16(list + 2)? {
            let cell = self.cell(list + 4 + i * step)?;
            if kind == b"ri" {
                self.subkeys(cell, depth.checked_sub(1)?, out)?;
            } else {
                out.push(cell);
            }
        }
        Some(())
    }
}

fn utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b
        .as_chunks()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|c| *c != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

/// Anahtarin metin (REG_SZ) ve sayi (REG_DWORD) degerleri.
fn key_values(data: &[u8], path: &[&str]) -> Option<HashMap<String, String>> {
    let h = Hive(data);
    if h.bytes(0, 4)? != b"regf" {
        return None;
    }
    let mut key = h.cell(0x24)?;
    for part in path {
        let mut keys = Vec::new();
        h.subkeys(h.cell(key + 28)?, 2, &mut keys)?;
        key = keys.into_iter().find(|k| {
            let name = || h.name(k + 76, h.u16(k + 72)?, h.u16(k + 2)? & 0x20 != 0);
            name().is_some_and(|n| n.eq_ignore_ascii_case(part))
        })?;
    }
    let list = h.cell(key + 40)?;
    let mut values = HashMap::new();
    for i in 0..h.u32(key + 36)? {
        let v = h.cell(list + i * 4)?;
        let name = h.name(v + 20, h.u16(v + 2)?, h.u16(v + 16)? & 1 != 0)?;
        let len = h.u32(v + 4)?;
        // En ust bit: veri 4 baytlik yerin icinde.
        let at = if len & 0x8000_0000 != 0 {
            v + 8
        } else {
            h.cell(v + 8)?
        };
        let value = match h.u32(v + 12)? {
            1 => h.bytes(at, len & 0x7fff_ffff).map(utf16),
            4 => h.u32(at).map(|n| n.to_string()),
            _ => None,
        };
        if let Some(value) = value {
            values.insert(name, value);
        }
    }
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_hive_is_refused() {
        assert!(key_values(b"", &["a"]).is_none());
        assert!(key_values(b"regf", &["a"]).is_none());
        let mut junk = vec![0xffu8; 0x3000];
        junk[..4].copy_from_slice(b"regf");
        assert!(key_values(&junk, &["a"]).is_none());
    }
}
