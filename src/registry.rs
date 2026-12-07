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
        self.load(hive)?;
        let key = self.full_key(hive, subkey);
        util::run(
            "reg",
            &["add", &key, "/v", name, "/t", "REG_SZ", "/d", value, "/f"],
        )?;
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
        let _ = util::capture("reg", &["delete", &key, "/f"]);
        if key_exists(&key) {
            return Err(anyhow!(tr!(
                "Kayit anahtari silinemedi: {subkey}",
                "Could not delete the registry key: {subkey}"
            )));
        }
        Ok(())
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
        self.load(Hive::System)?;
        let key = self.service_key(service);
        util::run(
            "reg",
            &[
                "add",
                &key,
                "/v",
                "Start",
                "/t",
                "REG_DWORD",
                "/d",
                &start.to_string(),
                "/f",
            ],
        )?;
        Ok(())
    }

    /// Bir degeri okur (ham veri metni). Yoksa None.
    pub fn read_value(&self, hive: Hive, subkey: &str, name: &str) -> Option<String> {
        let key = self.full_key(hive, subkey);
        let out = util::capture("reg", &["query", &key, "/v", name]).ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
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
