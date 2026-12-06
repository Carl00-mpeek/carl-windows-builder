//! Katalog ogelerini mount edilmis imaja uygular.

use crate::catalog::{Action, Item, RegKind};
use crate::dism::{self, AppxEntry};
use crate::plan::{Report, Status};
use crate::registry::{hive_from_str, OfflineHives};
use crate::util;
use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};

pub struct Applier<'a> {
    pub mnt: PathBuf,
    /// DISM ayni dosyalari acar: her DISM cagrisindan once birakilir, kayit
    /// islemleri gerektiginde yeniden yukler.
    pub hives: &'a mut OfflineHives,
    pub appx: Vec<AppxEntry>,
    pub dry_run: bool,
    /// Ilk gerektiginde imajdan okunur.
    capabilities: Option<Vec<String>>,
    features: Option<Vec<String>>,
}

fn contains(list: &Option<Vec<String>>, name: &str) -> bool {
    list.iter().flatten().any(|n| n.eq_ignore_ascii_case(name))
}

impl<'a> Applier<'a> {
    pub fn new(
        mnt: &Path,
        hives: &'a mut OfflineHives,
        appx: Vec<AppxEntry>,
        dry_run: bool,
    ) -> Self {
        Applier {
            mnt: mnt.to_path_buf(),
            hives,
            appx,
            dry_run,
            capabilities: None,
            features: None,
        }
    }

    /// Bir ogenin islemlerini uygular ve rapora yazar. `purge`: kapatmakla
    /// kalma, oge destekliyorsa imajdan da sil.
    pub fn apply_item(&mut self, item: &Item, purge: bool, report: &mut Report) {
        let mut details: Vec<String> = Vec::new();
        let mut failed = false;
        let extra: &[Action] = if purge { &item.remove_actions } else { &[] };
        for action in item.actions.iter().chain(extra) {
            match self.apply_action(action) {
                Ok(d) => details.push(d),
                Err(e) => {
                    failed = true;
                    details.push(format!("HATA: {e}"));
                }
            }
        }
        let status = if self.dry_run {
            Status::Planned
        } else if failed {
            Status::Failed
        } else {
            Status::Done
        };
        report.add(&item.id, &item.name, status, &details.join(" | "));
    }

    fn apply_action(&mut self, action: &Action) -> Result<String> {
        match action {
            Action::AppxRemove {
                display_name_prefix,
            } => self.appx_remove(display_name_prefix),
            Action::CapabilityRemove { name } => {
                let d = format!("capability kaldir: {name}");
                self.hives.unload_all()?;
                if self.capabilities.is_none() {
                    self.capabilities = Some(dism::installed_capabilities(&self.mnt)?);
                }
                if !contains(&self.capabilities, name) {
                    return Ok(format!("capability {name}: imajda yok (atlandi)"));
                }
                if !self.dry_run {
                    dism::remove_capability(&self.mnt, name)?;
                }
                Ok(d)
            }
            Action::FeatureDisable {
                name,
                remove_payload,
            } => {
                let d = format!("feature devre disi: {name} (payload sil={remove_payload})");
                self.hives.unload_all()?;
                if self.features.is_none() {
                    self.features = Some(dism::present_features(&self.mnt)?);
                }
                if !contains(&self.features, name) {
                    return Ok(format!("feature {name}: imajda yok (atlandi)"));
                }
                if !self.dry_run {
                    dism::disable_feature(&self.mnt, name, *remove_payload)?;
                }
                Ok(d)
            }
            Action::RegSet {
                hive,
                key,
                name,
                kind,
                value,
            } => self.reg_set(hive, key, name, *kind, value),
            Action::RegDelete { hive, key, name } => {
                let h = hive_from_str(hive)?;
                let d = format!("reg sil: {hive}\\{key}\\{name}");
                if !self.dry_run {
                    self.hives.delete_value(h, key, name)?;
                }
                Ok(d)
            }
            Action::RegDeleteKey { hive, key } => {
                let h = hive_from_str(hive)?;
                let d = format!("reg anahtar sil: {hive}\\{key}");
                if !self.dry_run {
                    self.hives.delete_key(h, key)?;
                }
                Ok(d)
            }
            Action::ServiceSet { service, start } => {
                let d = format!("servis {service} Start={start}");
                // Olmayan servis icin yazmak bozuk bir servis kaydi yaratirdi.
                if !self.hives.service_exists(service) {
                    return Ok(format!("servis {service}: imajda yok (atlandi)"));
                }
                if !self.dry_run {
                    self.hives.set_service_start(service, *start)?;
                }
                Ok(d)
            }
            Action::ServiceDelete { service } => {
                if !self.hives.service_exists(service) {
                    return Ok(format!("servis {service}: imajda yok (atlandi)"));
                }
                if !self.dry_run {
                    self.hives.delete_service(service)?;
                }
                Ok(format!("servis sil: {service}"))
            }
            Action::TaskDelete { path } => self.task_delete(path),
            Action::FileDelete { path } => self.file_delete(path),
            Action::Deprovision {
                package_family_name,
            } => {
                let key = format!(
                    r"Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore\Deprovisioned\{package_family_name}"
                );
                let d = format!("deprovision: {package_family_name}");
                if !self.dry_run {
                    // Bos anahtar olustur.
                    self.hives
                        .set_dword(crate::registry::Hive::Software, &key, "CWB", 1)?;
                    // CWB isaret degerini kaldir; anahtar kalsin.
                    self.hives
                        .delete_value(crate::registry::Hive::Software, &key, "CWB")?;
                }
                Ok(d)
            }
        }
    }

    fn reg_set(
        &mut self,
        hive: &str,
        key: &str,
        name: &str,
        kind: RegKind,
        value: &serde_json::Value,
    ) -> Result<String> {
        let h = hive_from_str(hive)?;
        let d = format!("reg yaz: {hive}\\{key}\\{name} = {value}");
        if self.dry_run {
            return Ok(d);
        }
        match kind {
            RegKind::Dword => {
                let v = value
                    .as_u64()
                    .ok_or_else(|| anyhow!("DWORD degeri sayisal olmali: {value}"))?
                    as u32;
                self.hives.set_dword(h, key, name, v)?;
            }
            RegKind::Sz | RegKind::ExpandSz => {
                let v = value
                    .as_str()
                    .ok_or_else(|| anyhow!("SZ degeri metin olmali: {value}"))?;
                self.hives.set_sz(h, key, name, v)?;
            }
        }
        Ok(d)
    }

    /// DisplayName onekiyle eslesen provisioned AppX paketlerini kaldirir.
    fn appx_remove(&mut self, prefix: &str) -> Result<String> {
        let pfx = prefix.to_ascii_lowercase();
        let matches: Vec<String> = self
            .appx
            .iter()
            .filter(|p| {
                p.display_name
                    .as_deref()
                    .map(|d| d.to_ascii_lowercase().starts_with(&pfx))
                    .unwrap_or(false)
            })
            .filter_map(|p| p.package_name.clone())
            .collect();

        if matches.is_empty() {
            return Ok(format!("appx {prefix}: imajda yok (atlandi)"));
        }
        let d = format!("appx kaldir: {prefix} -> {} paket", matches.len());
        if !self.dry_run {
            self.hives.unload_all()?;
            for pkg in &matches {
                dism::remove_provisioned_appx(&self.mnt, pkg)?;
            }
        }
        Ok(d)
    }

    /// Zamanlanmis gorevi offline siler: TaskCache Tree/Tasks anahtarlari + XML dosyasi.
    fn task_delete(&mut self, task_path: &str) -> Result<String> {
        use crate::registry::Hive;
        let rel = task_path.trim_start_matches('\\');
        let tree_key =
            format!(r"Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree\{rel}");
        let d = format!("gorev sil: {task_path}");
        if self.dry_run {
            return Ok(d);
        }
        self.hives.load(Hive::Software)?;
        // GUID'i oku (varsa Tasks altindakini de sil).
        if let Some(id) = self.hives.read_value(Hive::Software, &tree_key, "Id") {
            let id = id.trim();
            if !id.is_empty() {
                for list in ["Tasks", "Boot", "Logon", "Maintenance", "Plain"] {
                    let key = format!(
                        r"Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\{list}\{id}"
                    );
                    self.hives.delete_key(Hive::Software, &key)?;
                }
            }
        }
        self.hives.delete_key(Hive::Software, &tree_key)?;
        // XML dosyasi.
        let xml = self
            .mnt
            .join("Windows")
            .join("System32")
            .join("Tasks")
            .join(rel.replace('\\', "/"));
        if xml.exists() {
            let _ = std::fs::remove_file(&xml);
        }
        Ok(d)
    }

    /// Imaj icindeki bir dosya ya da klasoru siler (takeown/icacls ile). GERI ALINAMAZ.
    fn file_delete(&mut self, rel_path: &str) -> Result<String> {
        let full = self.mnt.join(rel_path.replace('\\', "/"));
        let d = format!("dosya sil: {rel_path}");
        if self.dry_run {
            return Ok(d);
        }
        if !full.exists() {
            return Ok(format!("{d} (yok, atlandi)"));
        }
        let full_s = full.to_string_lossy().to_string();
        let mut own = vec!["/f", &full_s, "/a"];
        let mut grant = vec![&full_s, "/grant", "*S-1-5-32-544:F", "/c"];
        if full.is_dir() {
            own.push("/r");
            grant.push("/t");
        }
        let _ = util::capture("takeown", &own);
        let _ = util::capture("icacls", &grant);
        let removed = if full.is_dir() {
            std::fs::remove_dir_all(&full)
        } else {
            std::fs::remove_file(&full)
        };
        removed.map_err(|e| anyhow!("Silinemedi ({rel_path}): {e}"))?;
        Ok(d)
    }
}
