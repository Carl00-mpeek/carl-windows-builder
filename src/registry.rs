//! Offline registry hive yukleme/duzenleme (reg.exe cikis koduyla).
//!
//! Mount edilmis imajin hive dosyalari `reg load` ile gecici adlar altina
//! yuklenir; islem bittikten sonra `reg unload` yapilir. Unmount/Commit'ten
//! ONCE tum hive'lar unload edilmelidir, aksi halde commit basarisiz olur.

use crate::tr;
use crate::util;
use anyhow::{anyhow, Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Katalogda gecen hive adlari.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hive {
    Software,
    System,
    /// Yeni kullanicilarin sablonu (Users\Default\NTUSER.DAT) -> HKCU karsiligi.
    DefaultUser,
    /// LocalSystem profili (config\DEFAULT).
    SystemDefault,
}

impl Hive {
    pub fn parse(s: &str) -> Option<Hive> {
        match s.to_ascii_uppercase().as_str() {
            "SOFTWARE" => Some(Hive::Software),
            "SYSTEM" => Some(Hive::System),
            "NTUSER" | "NTUSER.DAT" | "DEFAULTUSER" => Some(Hive::DefaultUser),
            "DEFAULT" => Some(Hive::SystemDefault),
            _ => None,
        }
    }

    fn mount_name(self) -> &'static str {
        match self {
            Hive::Software => "CWB_SOFTWARE",
            Hive::System => "CWB_SYSTEM",
            Hive::DefaultUser => "CWB_NTUSER",
            Hive::SystemDefault => "CWB_DEFAULT",
        }
    }

    fn file_path(self, mnt: &Path) -> PathBuf {
        match self {
            Hive::Software => mnt.join(r"Windows\System32\config\SOFTWARE"),
            Hive::System => mnt.join(r"Windows\System32\config\SYSTEM"),
            Hive::DefaultUser => mnt.join(r"Users\Default\NTUSER.DAT"),
            Hive::SystemDefault => mnt.join(r"Windows\System32\config\DEFAULT"),
        }
    }

    /// `HKLM\CWB_xxx` on eki.
    fn root(self) -> String {
        format!(r"HKLM\{}", self.mount_name())
    }
}

/// Yuklu hive kumesini yonetir; Drop'ta unload dener.
pub struct OfflineHives {
    mnt: PathBuf,
    loaded: Vec<Hive>,
}

impl OfflineHives {
    pub fn new(mnt: &Path) -> Self {
        OfflineHives {
            mnt: mnt.to_path_buf(),
            loaded: Vec::new(),
        }
    }

    /// Bir hive'i yukler (zaten yukluyse atlar).
    pub fn load(&mut self, hive: Hive) -> Result<()> {
        if self.loaded.contains(&hive) {
            return Ok(());
        }
        let file = hive.file_path(&self.mnt);
        if !file.exists() {
            return Err(anyhow!(tr!(
                "Hive dosyasi yok: {}",
                "Hive file is missing: {}",
                file.display()
            )));
        }
        util::run("reg", &["load", &hive.root(), &file.to_string_lossy()])
            .with_context(|| tr!("reg load basarisiz: {:?}", "reg load failed: {:?}", hive))?;
        self.loaded.push(hive);
        Ok(())
    }

    /// Tum temel hive'lari yukler.
    pub fn load_all(&mut self) -> Result<()> {
        self.load(Hive::Software)?;
        self.load(Hive::System)?;
        self.load(Hive::DefaultUser)?;
        self.load(Hive::SystemDefault)?;
        Ok(())
    }

    /// Belirli bir hive icin tam offline anahtar yolu olusturur.
    fn full_key(&self, hive: Hive, subkey: &str) -> String {
        let sub = subkey.trim_start_matches('\\');
        if sub.is_empty() {
            hive.root()
        } else {
            format!(r"{}\{}", hive.root(), sub)
        }
    }

    /// Servis `Start` degeri icin yol (SYSTEM\ControlSet001\Services\<ad>).
    pub fn service_key(&self, service: &str) -> String {
        self.full_key(Hive::System, &format!(r"ControlSet001\Services\{service}"))
    }

    /// DWORD degeri yazar.
    pub fn set_dword(&mut self, hive: Hive, subkey: &str, name: &str, value: u32) -> Result<()> {
        self.load(hive)?;
        let key = self.full_key(hive, subkey);
        util::run(
            "reg",
            &[
                "add",
                &key,
                "/v",
                name,
                "/t",
                "REG_DWORD",
                "/d",
                &value.to_string(),
                "/f",
            ],
        )?;
        Ok(())
    }

    /// String (REG_SZ) degeri yazar.
    pub fn set_sz(&mut self, hive: Hive, subkey: &str, name: &str, value: &str) -> Result<()> {
        self.add(hive, subkey, name, "REG_SZ", value)
    }

    /// Ortam degiskeni acilan metin (REG_EXPAND_SZ) degeri yazar.
    pub fn set_expand_sz(
        &mut self,
        hive: Hive,
        subkey: &str,
        name: &str,
        value: &str,
    ) -> Result<()> {
        self.add(hive, subkey, name, "REG_EXPAND_SZ", value)
    }

    /// Bos ad anahtarin varsayilan degeridir.
    fn add(&mut self, hive: Hive, subkey: &str, name: &str, kind: &str, value: &str) -> Result<()> {
        self.load(hive)?;
        let key = self.full_key(hive, subkey);
        let mut args = vec!["add", &key];
        if name.is_empty() {
            args.push("/ve");
        } else {
            args.extend(["/v", name]);
        }
        args.extend(["/t", kind, "/d", value, "/f"]);
        util::run("reg", &args)?;
        Ok(())
    }

    /// Bir degeri siler (yoksa hata yutar).
    pub fn delete_value(&mut self, hive: Hive, subkey: &str, name: &str) -> Result<()> {
        self.load(hive)?;
        let key = self.full_key(hive, subkey);
        let _ = util::capture("reg", &["delete", &key, "/v", name, "/f"]);
        Ok(())
    }

    /// Bir anahtari (ve alt agacini) siler. Yoksa sorun degil; izin yetmedigi
    /// icin duruyorsa hata verir.
    pub fn delete_key(&mut self, hive: Hive, subkey: &str) -> Result<()> {
        self.load(hive)?;
        let key = self.full_key(hive, subkey);
        let delete = || {
            let _ = util::capture("reg", &["delete", &key, "/f"]);
            key_exists(&key)
        };
        // Zamanlanmis gorev anahtarlari gibi bazilari yoneticiye de kapalidir.
        if delete() {
            if let Some(path) = key.strip_prefix(r"HKLM\") {
                access::take(access::HKLM, path);
            }
        }
        if key_exists(&key) && delete() {
            return Err(anyhow!(tr!(
                "Kayit anahtari silinemedi: {subkey}",
                "Could not delete the registry key: {subkey}"
            )));
        }
        Ok(())
    }

    /// Bir anahtarin dogrudan alt anahtarlarinin adlari. Anahtar yoksa bos.
    pub fn subkeys(&mut self, hive: Hive, subkey: &str) -> Result<Vec<String>> {
        self.load(hive)?;
        let key = self.full_key(hive, subkey);
        Ok(key
            .strip_prefix(r"HKLM\")
            .map(|path| access::subkeys(access::HKLM, path))
            .unwrap_or_default())
    }

    pub fn service_exists(&mut self, service: &str) -> bool {
        self.load(Hive::System).is_ok() && key_exists(&self.service_key(service))
    }

    /// Servisin kaydini tamamen siler.
    pub fn delete_service(&mut self, service: &str) -> Result<()> {
        self.delete_key(Hive::System, &format!(r"ControlSet001\Services\{service}"))
    }

    /// Servis Start tipini ayarlar (0 Boot,1 System,2 Auto,3 Manual,4 Disabled).
    pub fn set_service_start(&mut self, service: &str, start: u32) -> Result<()> {
        let key = format!(r"ControlSet001\Services\{service}");
        let Err(e) = self.set_dword(Hive::System, &key, "Start", start) else {
            return Ok(());
        };
        // DPS ve TrkWks gibi bazi servisler yoneticiye salt okunurdur.
        let path = format!(r"{}\{key}", Hive::System.mount_name());
        if access::set_dword(access::HKLM, &path, "Start", start) {
            Ok(())
        } else {
            Err(e)
        }
    }

    /// Bir degeri okur (ham veri metni). Yoksa None.
    pub fn read_value(&self, hive: Hive, subkey: &str, name: &str) -> Option<String> {
        let key = self.full_key(hive, subkey);
        let out = util::capture("reg", &["query", &key, "/v", name]).ok()?;
        if !out.status.success() {
            return None;
        }
        let text = util::decode(&out.stdout);
        parse_reg_query_value(&text, name)
    }

    /// DWORD degeri okur.
    pub fn read_dword(&self, hive: Hive, subkey: &str, name: &str) -> Option<u32> {
        let raw = self.read_value(hive, subkey, name)?;
        let raw = raw.trim();
        if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            raw.parse::<u32>().ok()
        }
    }

    /// Bir degerin var olup olmadigini dondurur (yedek/geri alma kaydi icin).
    #[allow(dead_code)]
    pub fn value_exists(&self, hive: Hive, subkey: &str, name: &str) -> bool {
        self.read_value(hive, subkey, name).is_some()
    }

    /// Tum yuklu hive'lari unload eder (birkac deneme). Commit'ten ONCE cagir.
    pub fn unload_all(&mut self) -> Result<()> {
        // Olasi handle'lari birak.
        let loaded: Vec<Hive> = std::mem::take(&mut self.loaded);
        let mut last_err = None;
        for hive in loaded.into_iter().rev() {
            let mut done = false;
            for attempt in 0..5 {
                let out = util::capture("reg", &["unload", &hive.root()]);
                match out {
                    Ok(o) if o.status.success() => {
                        done = true;
                        break;
                    }
                    _ => {
                        std::thread::sleep(std::time::Duration::from_millis(400 * (attempt + 1)));
                    }
                }
            }
            if !done {
                last_err = Some(anyhow!(tr!(
                    "Hive unload edilemedi: {}",
                    "Could not unload the hive: {}",
                    hive.root()
                )));
            }
        }
        match last_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

impl Drop for OfflineHives {
    fn drop(&mut self) {
        if !self.loaded.is_empty() {
            let _ = self.unload_all();
        }
    }
}

/// Yarida kesilen islemden yuklu kalan hive'lari birakir (acikken discard olmaz).
/// Yalnizca dosyasi verilen mount klasorunde olanlara dokunur.
pub fn unload_leftovers(mnt: &Path) {
    let full = std::path::absolute(mnt).unwrap_or_else(|_| mnt.to_path_buf());
    for hive in [
        Hive::Software,
        Hive::System,
        Hive::DefaultUser,
        Hive::SystemDefault,
    ] {
        let name = format!(r"\REGISTRY\MACHINE\{}", hive.mount_name());
        let list = r"HKLM\SYSTEM\CurrentControlSet\Control\hivelist";
        let Ok(out) = util::capture("reg", &["query", list, "/v", &name]) else {
            continue;
        };
        // Kayitta surucu harfi yerine \Device\HarddiskVolumeN yazar.
        let file = hive.file_path(&full).to_string_lossy().to_lowercase();
        let tail = file.split_once(':').map_or(file.as_str(), |(_, t)| t);
        if util::decode(&out.stdout)
            .lines()
            .any(|l| l.trim_end().to_lowercase().ends_with(tail))
        {
            let _ = util::capture("reg", &["unload", &hive.root()]);
        }
    }
}

fn key_exists(key: &str) -> bool {
    util::capture("reg", &["query", key]).is_ok_and(|o| o.status.success())
}

/// `reg query ... /v NAME` ciktisindan degeri ayiklar.
fn parse_reg_query_value(text: &str, name: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Satir: "<Ad>    REG_TYPE    <veri>"
        if let Some(pos) = trimmed.find(name) {
            // Ad tam esleme olsun (sonrasinda bosluk gelsin).
            let after = &trimmed[pos + name.len()..];
            if after.starts_with(char::is_whitespace) {
                // REG_ turunu bul.
                if let Some(tpos) = after.find("REG_") {
                    let rest = &after[tpos..];
                    // Tip ve veri bosluklarla ayrilir.
                    let mut parts = rest.splitn(2, char::is_whitespace);
                    let _ty = parts.next();
                    if let Some(data) = parts.next() {
                        return Some(data.trim().to_string());
                    }
                    return Some(String::new());
                }
            }
        }
    }
    None
}

/// Katalog hive adi -> Hive. Bilinmeyen ise hata.
pub fn hive_from_str(s: &str) -> Result<Hive> {
    Hive::parse(s).ok_or_else(|| anyhow!(tr!("Bilinmeyen hive adi: {s}", "Unknown hive name: {s}")))
}

#[allow(dead_code)]
pub fn describe(hive: Hive) -> &'static str {
    match hive {
        Hive::Software => "HKLM\\SOFTWARE",
        Hive::System => "HKLM\\SYSTEM",
        Hive::DefaultUser => "Users\\Default\\NTUSER.DAT",
        Hive::SystemDefault => "HKLM\\DEFAULT",
    }
}

/// HashMap tabanli basit anahtar varligi onbellegi (gereksiz, ileride kullanilabilir).
#[allow(dead_code)]
pub type ValueCache = HashMap<String, String>;

/// Yoneticiye kapali anahtarlara erisim.
mod access {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type Handle = *mut c_void;

    pub const HKLM: Handle = 0x8000_0002_u32 as i32 as isize as Handle;

    const OWNER: u32 = 1;
    const DACL: u32 = 4;
    const ENUMERATE: u32 = 0x8;
    const WRITE_DAC: u32 = 0x4_0000;
    const WRITE_OWNER: u32 = 0x8_0000;

    #[repr(C)]
    struct Privilege {
        count: u32,
        luid: [u32; 2],
        attributes: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
        fn LookupPrivilegeValueW(system: *const u16, name: *const u16, luid: *mut [u32; 2]) -> i32;
        fn AdjustTokenPrivileges(
            token: Handle,
            disable_all: i32,
            new: *const Privilege,
            len: u32,
            old: *mut c_void,
            old_len: *mut u32,
        ) -> i32;
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text: *const u16,
            revision: u32,
            descriptor: *mut *mut c_void,
            size: *mut u32,
        ) -> i32;
        fn RegOpenKeyExW(
            key: Handle,
            path: *const u16,
            options: u32,
            access: u32,
            out: *mut Handle,
        ) -> i32;
        fn RegCreateKeyExW(
            key: Handle,
            path: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            access: u32,
            security: *const c_void,
            out: *mut Handle,
            created: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            key: Handle,
            name: *const u16,
            reserved: u32,
            kind: u32,
            data: *const u8,
            len: u32,
        ) -> i32;
        fn RegSetKeySecurity(key: Handle, what: u32, descriptor: *const c_void) -> i32;
        fn RegEnumKeyExW(
            key: Handle,
            index: u32,
            name: *mut u16,
            len: *mut u32,
            reserved: *mut u32,
            class: *mut u16,
            class_len: *mut u32,
            time: *mut c_void,
        ) -> i32;
        fn RegCloseKey(key: Handle) -> i32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// Anahtari ve alt anahtarlarini Administrators grubuna acar. Hatalari
    /// bildirmez; cagiran, anahtarin silinip silinmedigine bakar.
    pub fn take(root: Handle, path: &str) {
        enable_privilege("SeTakeOwnershipPrivilege");
        open_tree(root, path);
    }

    /// Anahtarin izinlerini degistirmeden DWORD yazar: geri yukleme ayricaligi
    /// yazarken izinlere bakmaz. Anahtar var olmalidir.
    pub fn set_dword(root: Handle, path: &str, name: &str, value: u32) -> bool {
        const BACKUP_RESTORE: u32 = 4;
        const KEY_WRITE: u32 = 0x2_0006;
        const REG_DWORD: u32 = 4;
        enable_privilege("SeBackupPrivilege");
        enable_privilege("SeRestorePrivilege");
        let (path, name) = (wide(path), wide(name));
        let data = value.to_le_bytes();
        let mut key = null_mut();
        // SAFETY: metinler sifirla biter, tamponlar cagri boyunca gecerli, anahtar kapatilir.
        unsafe {
            if RegCreateKeyExW(
                root,
                path.as_ptr(),
                0,
                null(),
                BACKUP_RESTORE,
                KEY_WRITE,
                null(),
                &mut key,
                null_mut(),
            ) != 0
            {
                return false;
            }
            let code = RegSetValueExW(key, name.as_ptr(), 0, REG_DWORD, data.as_ptr(), 4);
            RegCloseKey(key);
            code == 0
        }
    }

    fn open_tree(root: Handle, path: &str) {
        secure(root, path, WRITE_OWNER, OWNER, "O:BA");
        secure(
            root,
            path,
            WRITE_DAC,
            DACL,
            "D:P(A;CI;KA;;;BA)(A;CI;KA;;;OW)",
        );
        for name in subkeys(root, path) {
            open_tree(root, &format!(r"{path}\{name}"));
        }
    }

    fn enable_privilege(name: &str) {
        const ADJUST_PRIVILEGES: u32 = 0x20;
        const ENABLED: u32 = 2;
        let mut privilege = Privilege {
            count: 1,
            luid: [0; 2],
            attributes: ENABLED,
        };
        let name = wide(name);
        let mut token = null_mut();
        // SAFETY: tamponlar cagri boyunca gecerli, token kapatilir.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), ADJUST_PRIVILEGES, &mut token) == 0 {
                return;
            }
            if LookupPrivilegeValueW(null(), name.as_ptr(), &mut privilege.luid) != 0 {
                AdjustTokenPrivileges(token, 0, &privilege, 0, null_mut(), null_mut());
            }
            CloseHandle(token);
        }
    }

    fn open(root: Handle, path: &str, access: u32) -> Option<Handle> {
        let path = wide(path);
        let mut key = null_mut();
        // SAFETY: yol sifirla biter, cikis isaretcisi gecerli.
        let code = unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, access, &mut key) };
        (code == 0).then_some(key)
    }

    /// Guvenlik tanimini (SDDL) anahtara yazar.
    pub fn secure(root: Handle, path: &str, access: u32, what: u32, sddl: &str) {
        let Some(key) = open(root, path, access) else {
            return;
        };
        let sddl = wide(sddl);
        let mut descriptor = null_mut();
        // SAFETY: tanimi Windows ayirir, LocalFree ile birakilir; anahtar kapatilir.
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut descriptor,
                null_mut(),
            ) != 0
            {
                RegSetKeySecurity(key, what, descriptor);
                LocalFree(descriptor);
            }
            RegCloseKey(key);
        }
    }

    pub fn subkeys(root: Handle, path: &str) -> Vec<String> {
        let mut names = Vec::new();
        let Some(key) = open(root, path, ENUMERATE) else {
            return names;
        };
        // Anahtar adi en fazla 255 karakterdir.
        let mut name = [0u16; 256];
        loop {
            let mut len = name.len() as u32;
            // SAFETY: tampon gecerli ve boyutu dogru.
            let code = unsafe {
                RegEnumKeyExW(
                    key,
                    names.len() as u32,
                    name.as_mut_ptr(),
                    &mut len,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if code != 0 {
                break;
            }
            names.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        // SAFETY: anahtar acik.
        unsafe { RegCloseKey(key) };
        names
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::util::capture;

        #[test]
        fn locked_keys_can_be_deleted_after_taking_them() {
            const HKCU: Handle = 0x8000_0001_u32 as i32 as isize as Handle;
            let path = format!(r"Software\cwb-test-{}", std::process::id());
            let key = format!(r"HKCU\{path}");
            let reg = |args: &[&str]| capture("reg", args).unwrap().status.success();
            assert!(reg(&["add", &format!(r"{key}\child"), "/f"]));
            // Yalnizca okunabilir: once alt anahtar, sonra ustu.
            for p in [format!(r"{path}\child"), path.clone()] {
                secure(HKCU, &p, WRITE_DAC, DACL, "D:P(A;;KR;;;WD)");
            }
            assert!(!reg(&["delete", &key, "/f"]));
            take(HKCU, &path);
            assert!(reg(&["delete", &key, "/f"]));
            assert!(!reg(&["query", &key]));
        }

        /// Katalogdaki butun servisler, gercek bir imajin SYSTEM kaydinda
        /// ayarlanabilmeli ve izinleri ayni kalmali. Yonetici ve CWB_TEST_WIM
        /// (install.wim yolu) ister: `cargo test -- --ignored live_locked_services`.
        #[test]
        #[ignore]
        fn live_locked_services() {
            use crate::registry::{Hive, OfflineHives};
            let wim = std::path::PathBuf::from(std::env::var("CWB_TEST_WIM").unwrap());
            let dir = std::env::var_os("CWB_TEST_DIR").map_or_else(std::env::temp_dir, Into::into);
            let mnt = dir.join(format!("cwb-hive-{}", std::process::id()));
            let file = Hive::System.file_path(&mnt);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let name = r"Windows\System32\config\SYSTEM";
            crate::peek::extract(&wim, 1, &mnt, &[name]).unwrap();
            let mut hives = OfflineHives::new(&mnt);
            hives.load(Hive::System).unwrap();
            let catalog: serde_json::Value =
                serde_json::from_str(include_str!("../catalogs/telemetry.json")).unwrap();
            let mut services = Vec::new();
            find_services(&catalog, &mut services);
            assert!(services.iter().any(|s| s == "DPS"));
            let mut locked = 0;
            for s in services {
                if !hives.service_exists(&s) {
                    continue;
                }
                let key = hives.service_key(&s);
                let full = key.replacen("HKLM", "HKEY_LOCAL_MACHINE", 1);
                let sddl = format!("(Get-Acl 'Registry::{full}').Sddl");
                let before = crate::util::powershell(&sddl).unwrap();
                let plain = ["add", &key, "/v", "cwb", "/d", "1", "/f"];
                if !capture("reg", &plain).unwrap().status.success() {
                    locked += 1;
                    println!("locked: {s}");
                }
                hives.set_service_start(&s, 3).unwrap();
                hives.set_service_start(&s, 4).unwrap();
                let sub = format!(r"ControlSet001\Services\{s}");
                let start = hives.read_dword(Hive::System, &sub, "Start");
                assert_eq!(start, Some(4), "{s}");
                assert_eq!(crate::util::powershell(&sddl).unwrap(), before, "{s}");
            }
            println!("locked services: {locked}");
            hives.unload_all().unwrap();
            std::fs::remove_dir_all(&mnt).unwrap();
        }

        fn find_services(value: &serde_json::Value, found: &mut Vec<String>) {
            use serde_json::Value;
            if let Some(name) = value["service"].as_str() {
                found.push(name.to_string());
            }
            match value {
                Value::Array(list) => list.iter().for_each(|v| find_services(v, found)),
                Value::Object(map) => map.values().for_each(|v| find_services(v, found)),
                _ => {}
            }
        }
    }
}
