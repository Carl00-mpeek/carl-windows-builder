//! Katalog ogelerini mount edilmis imaja uygular.

use crate::catalog::{Action, Item, RegKind};
use crate::dism::{self, AppxEntry};
use crate::plan::{Report, Status};
use crate::registry::{hive_from_str, Hive, OfflineHives};
use crate::tr;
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

/// Windows 11 bazi uygulamalari (Copilot, Microsoft Start) provisioned listesinde
/// degil, burada kurulum dosyasi olarak tutar.
const INBOX_APPS: &str = r"Windows\InboxApps";

const APPX_STORE: &str = r"Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore";

/// `Ad_surum_mimari_kaynak_yayinci` -> `Ad_yayinci`; ad tutmuyorsa None.
fn family_if_named(full_name: &str, name: &str) -> Option<String> {
    let (found, rest) = full_name.split_once('_')?;
    let (_, publisher) = rest.rsplit_once('_')?;
    found
        .eq_ignore_ascii_case(name)
        .then(|| format!("{found}_{publisher}"))
}

/// Adi onekle (kucuk harf) baslayan InboxApps dosyalari.
fn inbox_files(mnt: &Path, prefix: &str) -> Vec<String> {
    std::fs::read_dir(mnt.join(INBOX_APPS))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.to_ascii_lowercase().starts_with(prefix))
        .collect()
}

/// Imaj icindeki yol. Imajin disina (bu bilgisayarin diskine) cikan yolu reddeder.
fn inside(mnt: &Path, rel: &str) -> Result<PathBuf> {
    let rel = Path::new(rel);
    let normal = |c| matches!(c, std::path::Component::Normal(_));
    if rel.as_os_str().is_empty() || !rel.components().all(normal) {
        return Err(anyhow!(tr!(
            "Yol imajin icinde degil: {}",
            "The path is not inside the image: {}",
            rel.display()
        )));
    }
    Ok(mnt.join(rel))
}

/// TrustedInstaller'a ait dosya ya da klasoru sahipligini alip siler.
fn force_delete(path: &Path) -> std::io::Result<()> {
    // takeown, icinde "/" olan yolu bulamaz; dosya da silinemez.
    let path = PathBuf::from(path.to_string_lossy().replace('/', r"\"));
    let name = path.to_string_lossy();
    let mut own = vec!["/f", &name, "/a"];
    let mut grant = vec![&*name, "/grant", "*S-1-5-32-544:F", "/c"];
    if path.is_dir() {
        own.push("/r");
        grant.push("/t");
    }
    let _ = util::capture("takeown", &own);
    let _ = util::capture("icacls", &grant);
    if path.is_dir() {
        std::fs::remove_dir_all(&path)
    } else {
        std::fs::remove_file(&path)
    }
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
                    details.push(tr!("HATA: {e}", "ERROR: {e}"));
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
            Action::SystemAppRemove { name } => self.system_app_remove(name),
            Action::CapabilityRemove { name } => {
                let d = tr!("capability kaldir: {name}", "remove capability: {name}");
                self.hives.unload_all()?;
                if self.capabilities.is_none() {
                    self.capabilities = Some(dism::installed_capabilities(&self.mnt)?);
                }
                if !contains(&self.capabilities, name) {
                    return Ok(tr!(
                        "capability {name}: imajda yok (atlandi)",
                        "capability {name}: not in the image (skipped)"
                    ));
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
                let d = tr!(
                    "feature devre disi: {name} (payload sil={remove_payload})",
                    "disable feature: {name} (remove payload={remove_payload})"
                );
                self.hives.unload_all()?;
                if self.features.is_none() {
                    self.features = Some(dism::present_features(&self.mnt)?);
                }
                if !contains(&self.features, name) {
                    return Ok(tr!(
                        "feature {name}: imajda yok (atlandi)",
                        "feature {name}: not in the image (skipped)"
                    ));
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
                let d = tr!(
                    "reg sil: {hive}\\{key}\\{name}",
                    "delete reg: {hive}\\{key}\\{name}"
                );
                if !self.dry_run {
                    self.hives.delete_value(h, key, name)?;
                }
                Ok(d)
            }
            Action::RegDeleteKey { hive, key } => {
                let h = hive_from_str(hive)?;
                let d = tr!(
                    "reg anahtar sil: {hive}\\{key}",
                    "delete reg key: {hive}\\{key}"
                );
                if !self.dry_run {
                    self.hives.delete_key(h, key)?;
                }
                Ok(d)
            }
            Action::ServiceSet { service, start } => {
                let d = tr!(
                    "servis {service} Start={start}",
                    "service {service} Start={start}"
                );
                // Olmayan servis icin yazmak bozuk bir servis kaydi yaratirdi.
                if !self.hives.service_exists(service) {
                    return Ok(tr!(
                        "servis {service}: imajda yok (atlandi)",
                        "service {service}: not in the image (skipped)"
                    ));
                }
                if !self.dry_run {
                    self.hives.set_service_start(service, *start)?;
                }
                Ok(d)
            }
            Action::ServiceDelete { service } => {
                if !self.hives.service_exists(service) {
                    return Ok(tr!(
                        "servis {service}: imajda yok (atlandi)",
                        "service {service}: not in the image (skipped)"
                    ));
                }
                if !self.dry_run {
                    self.hives.delete_service(service)?;
                }
                Ok(tr!("servis sil: {service}", "delete service: {service}"))
            }
            Action::TaskDelete { path } => self.task_delete(path),
            Action::FileDelete { path } => self.file_delete(path),
            Action::Deprovision {
                package_family_name,
            } => {
                if !self.dry_run {
                    self.deprovision(package_family_name)?;
                }
                Ok(format!("deprovision: {package_family_name}"))
            }
        }
    }

    /// Bos Deprovisioned anahtari: Windows paketi sonradan geri kurmaz.
    fn deprovision(&mut self, family: &str) -> Result<()> {
        let key = format!(r"{APPX_STORE}\Deprovisioned\{family}");
        self.hives.set_dword(Hive::Software, &key, "CWB", 1)?;
        self.hives.delete_value(Hive::Software, &key, "CWB")
    }

    /// Windows kurulumu sistem uygulamalarini InboxApplications kayitlarindan
    /// kurar; kaydi olmayan kurulmaz. Dosyalar bilerek kalir: bilesen deposuna
    /// aittirler, silmek onu bozar ve guncellemeler hata verir.
    fn system_app_remove(&mut self, name: &str) -> Result<String> {
        let inbox = format!(r"{APPX_STORE}\InboxApplications");
        let found: Vec<(String, String)> = self
            .hives
            .subkeys(Hive::Software, &inbox)?
            .into_iter()
            .filter_map(|full| family_if_named(&full, name).map(|family| (full, family)))
            .collect();
        if found.is_empty() {
            return Ok(tr!(
                "sistem uygulamasi {name}: imajda yok (atlandi)",
                "system app {name}: not in the image (skipped)"
            ));
        }
        if !self.dry_run {
            for (full, family) in &found {
                self.hives
                    .delete_key(Hive::Software, &format!(r"{inbox}\{full}"))?;
                self.deprovision(family)?;
            }
        }
        Ok(tr!(
            "sistem uygulamasi kurulmayacak: {name}",
            "system app will not be installed: {name}"
        ))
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
        let d = tr!(
            "reg yaz: {hive}\\{key}\\{name} = {value}",
            "set reg: {hive}\\{key}\\{name} = {value}"
        );
        if self.dry_run {
            return Ok(d);
        }
        match kind {
            RegKind::Dword => {
                let v = value.as_u64().ok_or_else(|| {
                    anyhow!(tr!(
                        "DWORD degeri sayisal olmali: {value}",
                        "A DWORD value must be a number: {value}"
                    ))
                })? as u32;
                self.hives.set_dword(h, key, name, v)?;
            }
            RegKind::Sz | RegKind::ExpandSz => {
                let v = value.as_str().ok_or_else(|| {
                    anyhow!(tr!(
                        "SZ degeri metin olmali: {value}",
                        "An SZ value must be text: {value}"
                    ))
                })?;
                if matches!(kind, RegKind::ExpandSz) {
                    self.hives.set_expand_sz(h, key, name, v)?;
                } else {
                    self.hives.set_sz(h, key, name, v)?;
                }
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
        let inbox = inbox_files(&self.mnt, &pfx);

        if matches.is_empty() && inbox.is_empty() {
            return Ok(tr!(
                "appx {prefix}: imajda yok (atlandi)",
                "appx {prefix}: not in the image (skipped)"
            ));
        }
        let d = tr!(
            "appx kaldir: {prefix} -> {} paket",
            "remove appx: {prefix} -> {} package(s)",
            matches.len()
        );
        if !self.dry_run && !matches.is_empty() {
            self.hives.unload_all()?;
            for pkg in &matches {
                dism::remove_provisioned_appx(&self.mnt, pkg)?;
            }
        }
        let mut done = vec![d];
        for file in inbox {
            done.push(self.file_delete(&format!("{INBOX_APPS}\\{file}"))?);
        }
        Ok(done.join("; "))
    }

    /// Zamanlanmis gorevi offline siler: TaskCache Tree/Tasks anahtarlari + XML dosyasi.
    fn task_delete(&mut self, task_path: &str) -> Result<String> {
        let rel = task_path.trim_start_matches('\\');
        let tree_key =
            format!(r"Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree\{rel}");
        let d = tr!("gorev sil: {task_path}", "delete task: {task_path}");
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
            .join(rel);
        if xml.exists() {
            let _ = std::fs::remove_file(&xml);
        }
        Ok(d)
    }

    /// Imaj icindeki bir dosya ya da klasoru siler (takeown/icacls ile). GERI ALINAMAZ.
    fn file_delete(&mut self, rel_path: &str) -> Result<String> {
        let full = inside(&self.mnt, rel_path)?;
        let d = tr!("dosya sil: {rel_path}", "delete file: {rel_path}");
        if self.dry_run {
            return Ok(d);
        }
        if !full.exists() {
            return Ok(tr!("{d} (yok, atlandi)", "{d} (missing, skipped)"));
        }
        force_delete(&full).map_err(|e| {
            anyhow!(tr!(
                "Silinemedi ({rel_path}): {e}",
                "Could not delete ({rel_path}): {e}"
            ))
        })?;
        Ok(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_apps_are_matched_by_exact_name() {
        let full = "MicrosoftWindows.Client.CoreAI_1000.26100.9457.0_x64__cw5n1h2txyewy";
        assert_eq!(
            family_if_named(full, "microsoftwindows.client.coreai").as_deref(),
            Some("MicrosoftWindows.Client.CoreAI_cw5n1h2txyewy")
        );
        assert_eq!(family_if_named(full, "MicrosoftWindows.Client.Core"), None);
        let full = "Windows.CBSPreview_10.0.1_neutral_neutral_cw5n1h2txyewy";
        assert_eq!(
            family_if_named(full, "Windows.CBSPreview").as_deref(),
            Some("Windows.CBSPreview_cw5n1h2txyewy")
        );
    }

    #[test]
    fn paths_stay_inside_the_image() {
        let mnt = Path::new(r"C:\cwb-work\mnt");
        assert_eq!(
            inside(mnt, r"Program Files\Windows Defender").unwrap(),
            Path::new(r"C:\cwb-work\mnt\Program Files\Windows Defender")
        );
        for bad in [
            "",
            r"\Windows",
            "/Windows",
            r"C:\Windows",
            "C:Windows",
            r"a\..\..\b",
        ] {
            assert!(inside(mnt, bad).is_err(), "{bad}");
        }
    }

    /// Yonetici ister. CWB_TEST_MNT: atilacak, mount edilmis bir imaj.
    #[test]
    #[ignore]
    fn protected_files_can_be_deleted() {
        let mnt = PathBuf::from(std::env::var("CWB_TEST_MNT").unwrap());
        let catalogs = [
            crate::catalog::BUILTIN_APPS,
            crate::catalog::BUILTIN_TELEMETRY,
        ];
        let mut failed = Vec::new();
        for line in catalogs.iter().flat_map(|c| c.lines()) {
            let Some(rel) = line.trim().strip_prefix("\"path\": \"") else {
                continue;
            };
            let rel = rel.trim_end_matches(['"', ',']).replace(r"\\", r"\");
            // "\" ile baslayanlar dosya degil, zamanlanmis gorev.
            let Ok(full) = inside(&mnt, &rel) else {
                continue;
            };
            if !full.exists() {
                println!("yok: {rel}");
                continue;
            }
            // "/" ile verilen yol da calismali.
            let slashed = PathBuf::from(full.to_string_lossy().replace('\\', "/"));
            match force_delete(&slashed) {
                Ok(()) if !full.exists() => println!("silindi: {rel}"),
                other => failed.push(format!("{rel}: {other:?}")),
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }

    #[test]
    fn inbox_files_are_found_by_prefix() {
        let mnt = std::env::temp_dir().join(format!("cwb-inbox-{}", std::process::id()));
        let dir = mnt.join(INBOX_APPS);
        std::fs::create_dir_all(&dir).unwrap();
        for f in [
            "Microsoft.Copilot_x.msix",
            "Microsoft.Copilot_x.xml",
            "Other.msix",
        ] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let mut found = inbox_files(&mnt, "microsoft.copilot");
        found.sort();
        std::fs::remove_dir_all(&mnt).unwrap();
        assert_eq!(
            found,
            ["Microsoft.Copilot_x.msix", "Microsoft.Copilot_x.xml"]
        );
        assert!(inbox_files(&mnt, "microsoft.copilot").is_empty());
    }
}
