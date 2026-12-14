//! Sistem bilesenlerini koruyan denetim.
//!
//! Katalog yuklenirken her islem buradan gecer; Windows'u acilmaz, guncellenemez
//! ya da agsiz birakacak olanlar listeden cikarilir. Silme islemleri icin izin
//! listesi, kapatma islemleri icin yasak listesi kullanilir. `catalogs/`
//! klasorune elle konan kataloglar da ayni denetimden gecer.

use crate::catalog::{Action, Catalog};
use crate::tr;

/// Kaydi tamamen silinebilen servisler. Digerleri en fazla kapatilabilir:
/// orn. wuauserv silinirse Store ve istege bagli bilesenler bir daha kurulamaz.
/// dmwappushservice silinince sysprep calismayabilir; kurulum etkilenmez.
const DELETABLE_SERVICES: &[&str] = &[
    "AJRouter",
    "diagnosticshub.standardcollector.service",
    "diagsvc",
    "DiagTrack",
    "dmwappushservice",
    "edgeupdate",
    "edgeupdatem",
    "Fax",
    "MapsBroker",
    "MDCoreSvc",
    "MicrosoftEdgeElevationService",
    "PcaSvc",
    "SEMgrSvc",
    "Sense",
    "UsoSvc",
    "WaaSMedicSvc",
    "WdFilter",
    "WdNisDrv",
    "WdNisSvc",
    "WinDefend",
    "wisvc",
    "WpcMonSvc",
    "XblAuthManager",
    "XblGameSave",
];

/// Kapatilmasi bile acilisi, oturumu, agi, sesi ya da kurulumu bozan servisler.
const VITAL_SERVICES: &[&str] = &[
    "AppIDSvc",
    "AppXSvc",
    "AppInfo",
    "AudioEndpointBuilder",
    "Audiosrv",
    "BFE",
    "BITS",
    "BrokerInfrastructure",
    "CoreMessagingRegistrar",
    "ClipSVC",
    "CryptSvc",
    "DcomLaunch",
    "DeviceInstall",
    "Dhcp",
    "Dnscache",
    "EventLog",
    "EventSystem",
    "gpsvc",
    "KeyIso",
    "LanmanWorkstation",
    "LicenseManager",
    "LSM",
    "mpssvc",
    "msiserver",
    "netprofm",
    "NlaSvc",
    "nsi",
    "PlugPlay",
    "Power",
    "ProfSvc",
    "RpcEptMapper",
    "RpcSs",
    "SamSs",
    "Schedule",
    "sppsvc",
    "StateRepository",
    "SystemEventsBroker",
    "TextInputManagementService",
    "TimeBrokerSvc",
    "TokenBroker",
    "TrustedInstaller",
    "UserManager",
    "VaultSvc",
    "Wcmsvc",
    "WlanSvc",
    "Winmgmt",
];

/// Baska uygulamalarin ya da Windows'un kendisinin dayandigi paketler.
const VITAL_APPX: &[&str] = &[
    "Microsoft.DesktopAppInstaller",
    "Microsoft.HEIFImageExtension",
    "Microsoft.NET.Native",
    "Microsoft.SecHealthUI",
    "Microsoft.Services.Store.Engagement",
    "Microsoft.UI.Xaml",
    "Microsoft.VCLibs",
    "Microsoft.VP9VideoExtensions",
    "Microsoft.WebMediaExtensions",
    "Microsoft.WebpImageExtension",
    "Microsoft.WindowsAppRuntime",
    "Microsoft.Windows.ShellExperienceHost",
    "Microsoft.Windows.StartMenuExperienceHost",
    "MicrosoftWindows.Client.CBS",
    "MicrosoftWindows.Client.Core",
];

/// Kurulmasi engellenebilen sistem uygulamalari. Listede olmayan sunulmaz:
/// orn. UndockedDevKit, Client.Core ya da CloudExperienceHost yoksa Windows
/// kurulumu bitmez. AIFabric adina ragmen Dosya Gezgini ile "Birlikte ac"in
/// kullandigi ortak pakettir; AugLoop da ayni turdendir.
const REMOVABLE_SYSTEM_APPS: &[&str] = &[
    // Kitapliga klasor onerme penceresi; paketin adi yalnizca GUID.
    "F46D4000-FD22-4DB4-AC8E-4E1DDDE828FE",
    "Microsoft.BioEnrollment",
    "Microsoft.ECApp",
    "Microsoft.MicrosoftEdgeDevToolsClient",
    "Microsoft.Windows.AssignedAccessLockApp",
    "Microsoft.Windows.CallingShellApp",
    "Microsoft.Windows.ContentDeliveryManager",
    "Microsoft.Windows.NarratorQuickStart",
    "Microsoft.Windows.ParentalControls",
    "Microsoft.Windows.PeopleExperienceHost",
    "Microsoft.Windows.PinningConfirmationDialog",
    "Microsoft.Windows.SecureAssessmentBrowser",
    "Microsoft.Windows.XGpuEjectDialog",
    "Microsoft.XboxGameCallableUI",
    "MicrosoftWindows.Client.CoreAI",
    "Windows.CBSPreview",
];

const VITAL_CAPABILITIES: &[&str] = &[
    "DirectX.Configuration.Database",
    "Language.",
    "Microsoft.Windows.Ethernet",
    "Microsoft.Windows.Wifi",
    "Windows.Client.ShellComponents",
];

const VITAL_FEATURES: &[&str] = &[
    "MicrosoftWindowsPowerShell",
    "MicrosoftWindowsPowerShellRoot",
    "NetFx4",
    "NetFx4-AdvSrvs",
    "SearchEngine-Client-Package",
];

/// Telemetri degil, isletim sistemi bakimi yapan gorevler.
const VITAL_TASKS: &[&str] = &[
    r"Microsoft\Windows\Application Experience\PcaPatchDbTask",
    r"Microsoft\Windows\Application Experience\StartupAppTask",
    r"Microsoft\Windows\AppxDeploymentClient",
    r"Microsoft\Windows\Defrag",
    r"Microsoft\Windows\Plug and Play",
    r"Microsoft\Windows\Servicing",
    r"Microsoft\Windows\SoftwareProtectionPlatform",
    r"Microsoft\Windows\TaskScheduler",
    r"Microsoft\Windows\TextServicesFramework",
    r"Microsoft\Windows\Time Synchronization",
];

/// Imajdan silinebilen dosya ve klasorler.
const DELETABLE_FILES: &[&str] = &[
    r"Program Files\Windows Defender",
    r"Program Files (x86)\Windows Defender",
    // EdgeWebView, EdgeCore ve EdgeUpdate bilerek yok: WebView2 kullanan
    // programlar onlara dayanir.
    r"Program Files (x86)\Microsoft\Edge",
    r"ProgramData\Microsoft\Windows\Start Menu\Programs\Microsoft Edge.lnk",
    r"Users\Public\Desktop\Microsoft Edge.lnk",
    r"Windows\System32\CompatTelRunner.exe",
    r"Windows\System32\DeviceCensus.exe",
    r"Windows\System32\OneDriveSetup.exe",
    r"Windows\SysWOW64\OneDriveSetup.exe",
];

fn listed(list: &[&str], name: &str) -> bool {
    list.iter().any(|v| v.eq_ignore_ascii_case(name))
}

/// Iki onekten biri digerini kapsiyor mu? ("Microsoft." tum paketleri kapsar.)
fn overlaps(list: &[&str], name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    list.iter().any(|v| {
        let v = v.to_ascii_lowercase();
        v.starts_with(&name) || name.starts_with(&v)
    })
}

/// Islem sistemi bozacaksa nedenini dondurur.
pub fn danger(action: &Action) -> Option<String> {
    let bad = match action {
        Action::ServiceDelete { service } => !listed(DELETABLE_SERVICES, service),
        Action::ServiceSet { service, start } => *start == 4 && listed(VITAL_SERVICES, service),
        Action::AppxRemove {
            display_name_prefix,
        } => overlaps(VITAL_APPX, display_name_prefix),
        Action::SystemAppRemove { name } => !listed(REMOVABLE_SYSTEM_APPS, name),
        Action::CapabilityRemove { name } => overlaps(VITAL_CAPABILITIES, name),
        Action::FeatureDisable { name, .. } => listed(VITAL_FEATURES, name),
        Action::TaskDelete { path } => {
            let path = path.trim_matches('\\');
            // Klasor verilirse icindeki gorevlerin kayitlari ortada kalir.
            path.split('\\').count() < 4 || overlaps(VITAL_TASKS, path)
        }
        Action::FileDelete { path } => !listed(DELETABLE_FILES, &path.replace('/', "\\")),
        // Servis ayarlari service_set'ten gecmeli; digerleri serbest.
        Action::RegSet { hive, key, .. } | Action::RegDelete { hive, key, .. } => {
            hive.eq_ignore_ascii_case("SYSTEM") && key.to_ascii_lowercase().contains(r"\services\")
        }
        Action::RegDeleteKey { hive, key } => {
            hive.eq_ignore_ascii_case("SYSTEM") || key.trim_matches('\\').split('\\').count() < 4
        }
        Action::Deprovision { .. } => false,
    };
    bad.then(|| describe(action))
}

fn describe(action: &Action) -> String {
    match action {
        Action::ServiceDelete { service } => tr!(
            "{service} servisini silmek",
            "deleting the {service} service"
        ),
        Action::ServiceSet { service, .. } => tr!(
            "{service} servisini kapatmak",
            "turning off the {service} service"
        ),
        Action::AppxRemove {
            display_name_prefix: name,
        }
        | Action::SystemAppRemove { name }
        | Action::CapabilityRemove { name }
        | Action::FeatureDisable { name, .. } => tr!(
            "{name} bileşenini kaldırmak",
            "removing the {name} component"
        ),
        Action::TaskDelete { path } => tr!("{path} görevini silmek", "deleting the {path} task"),
        Action::FileDelete { path } => tr!("{path} yolunu silmek", "deleting {path}"),
        Action::RegSet { key, .. }
        | Action::RegDelete { key, .. }
        | Action::RegDeleteKey { key, .. } => tr!(
            "{key} kaydını değiştirmek",
            "changing the {key} registry key"
        ),
        Action::Deprovision {
            package_family_name,
        } => package_family_name.clone(),
    }
}

/// Tehlikeli islemleri katalogdan cikarir; cikarilanlari `cat.blocked`e yazar.
pub fn clean(cat: &mut Catalog) {
    let mut blocked = Vec::new();
    cat.items.retain_mut(|item| {
        let had_actions = !item.actions.is_empty();
        item.actions.retain(|a| match danger(a) {
            Some(why) => {
                blocked.push(format!("{}: {why}", item.name));
                false
            }
            None => true,
        });
        // Yarim kaldirma kapatmaktan kotudur: biri bile tehlikeliyse hic sunma.
        if let Some(why) = item.remove_actions.iter().find_map(danger) {
            blocked.push(format!("{}: {why}", item.name));
            item.remove_actions.clear();
        }
        !had_actions || !item.actions.is_empty()
    });
    cat.blocked = blocked;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{BUILTIN_APPS, BUILTIN_TELEMETRY};

    #[test]
    fn builtin_catalogs_break_nothing() {
        for json in [BUILTIN_APPS, BUILTIN_TELEMETRY] {
            let mut cat = Catalog::from_str(json).unwrap();
            clean(&mut cat);
            assert_eq!(cat.blocked, Vec::<String>::new());
        }
    }

    #[test]
    fn dangerous_actions_are_taken_out() {
        let mut cat = Catalog::from_str(
            r#"{"items":[
              {"id":"rpc","name":"Rpc","risk":"low","actions":[
                {"type":"service_set","service":"rpcss","start":4}]},
              {"id":"all","name":"Hepsi","risk":"low","actions":[
                {"type":"appx_remove","displayNamePrefix":"Microsoft."},
                {"type":"appx_remove","displayNamePrefix":"Microsoft.BingNews"}]},
              {"id":"wu","name":"Update","risk":"high","actions":[
                {"type":"service_set","service":"wuauserv","start":4}],
               "removeActions":[
                {"type":"service_delete","service":"UsoSvc"},
                {"type":"service_delete","service":"wuauserv"}]},
              {"id":"f","name":"Dosya","risk":"low","actions":[
                {"type":"file_delete","path":"Windows\\System32\\CompatTelRunner.exe\\..\\hal.dll"},
                {"type":"task_delete","path":"\\Microsoft\\Windows\\UpdateOrchestrator"},
                {"type":"reg_set","hive":"SYSTEM","key":"ControlSet001\\Services\\RpcSs","name":"Start","kind":"DWORD","value":4}]}
            ]}"#,
        )
        .unwrap();
        clean(&mut cat);
        assert!(cat.find("rpc").is_none());
        assert!(cat.find("f").is_none());
        assert_eq!(cat.find("all").unwrap().actions.len(), 1);
        let wu = cat.find("wu").unwrap();
        assert_eq!(wu.actions.len(), 1);
        assert!(wu.remove_actions.is_empty());
        assert_eq!(cat.blocked.len(), 6);
    }

    #[test]
    fn needed_system_apps_stay() {
        for (name, blocked) in [
            ("Microsoft.Windows.ParentalControls", false),
            ("MicrosoftWindows.UndockedDevKit", true),
            ("MicrosoftWindows.Client.Core", true),
            ("Microsoft.Windows.CloudExperienceHost", true),
            ("Microsoft.AIFabric.CBS.1.6", true),
            ("Microsoft.Windows.AugLoop.CBS", true),
            ("Microsoft.Windows.", true),
        ] {
            let name = name.to_string();
            assert_eq!(danger(&Action::SystemAppRemove { name }).is_some(), blocked);
        }
    }

    #[test]
    fn webview2_cannot_be_deleted() {
        for (dir, blocked) in [("Edge", false), ("EdgeWebView", true), ("EdgeUpdate", true)] {
            let path = format!(r"Program Files (x86)\Microsoft\{dir}");
            assert_eq!(danger(&Action::FileDelete { path }).is_some(), blocked);
        }
    }
}
