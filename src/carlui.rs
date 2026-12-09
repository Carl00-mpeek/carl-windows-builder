//! CarlUI kurulumunu ISO'ya ekleme ve autounattend.xml uretimi.

use crate::tr;
use crate::util;
use anyhow::{Context, Result};
use std::path::Path;

/// CarlUI kurucusunu imaja kopyalar: <mnt>\Windows\Setup\Files\CarlUI-Setup.exe
pub fn stage_carlui(mnt: &Path, setup_exe: &Path) -> Result<()> {
    let dest_dir = mnt.join("Windows").join("Setup").join("Files");
    util::ensure_dir(&dest_dir)?;
    let dest = dest_dir.join("CarlUI-Setup.exe");
    std::fs::copy(setup_exe, &dest).with_context(|| {
        tr!(
            "CarlUI kurucusu kopyalanamadi: {}",
            "Could not copy the CarlUI installer: {}",
            setup_exe.display()
        )
    })?;
    Ok(())
}

/// autounattend.xml secenekleri.
pub struct AutounattendOptions {
    /// Kurulacak edition index'i (ImageInstall).
    pub image_index: u32,
    /// CarlUI'yi ilk oturum acilisinda sessiz kur.
    pub install_carlui: bool,
    /// CarlUI duvar kagidini da uygula.
    pub carlui_wallpaper: bool,
    /// CarlUI'den once calisacak ek komut (guc plani, ISLC).
    pub extra_command: Option<String>,
    /// CarlUI kurulduktan sonra varsayilan uygulamalari ayarlayan komut.
    pub defaults_command: Option<String>,
    /// Win11 donanim kontrolu bypass (TPM/SecureBoot/RAM/CPU).
    pub bypass_hw: bool,
    /// Microsoft hesabi zorunlulugunu atla (yerel hesapla devam).
    pub bypass_nro: bool,
    /// Yerel hesap (ad, parola). Parola bos olabilir.
    pub local_account: Option<(String, String)>,
    /// Arayuz dili (ornegin "tr-TR"); imajda bulunmali.
    pub locale: String,
    /// Klavye ve bolge bicimi.
    pub region: String,
}

impl Default for AutounattendOptions {
    fn default() -> Self {
        AutounattendOptions {
            image_index: 1,
            install_carlui: true,
            carlui_wallpaper: false,
            extra_command: None,
            defaults_command: None,
            bypass_hw: false,
            bypass_nro: false,
            local_account: None,
            locale: "tr-TR".to_string(),
            region: "tr-TR".to_string(),
        }
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// autounattend.xml metnini uretir.
pub fn generate_autounattend(opts: &AutounattendOptions) -> String {
    // windowsPE: donanim bypass RunSynchronous komutlari.
    let mut pe_runsync = String::new();
    if opts.bypass_hw {
        let keys = [
            "BypassTPMCheck",
            "BypassSecureBootCheck",
            "BypassRAMCheck",
            "BypassCPUCheck",
            "BypassStorageCheck",
        ];
        for (i, k) in keys.into_iter().enumerate() {
            let order = i + 1;
            pe_runsync.push_str(&format!(
                r#"        <RunSynchronousCommand wcm:action="add">
          <Order>{order}</Order>
          <Path>reg add HKLM\SYSTEM\Setup\LabConfig /v {k} /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
"#
            ));
        }
    }
    let pe_runsync_block = if pe_runsync.is_empty() {
        String::new()
    } else {
        format!(
            r#"      <RunSynchronous>
{pe_runsync}      </RunSynchronous>
"#
        )
    };

    // specialize: BypassNRO.
    let specialize_runsync = if opts.bypass_nro {
        r#"      <RunSynchronous>
        <RunSynchronousCommand wcm:action="add">
          <Order>1</Order>
          <Path>reg add HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE /v BypassNRO /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
      </RunSynchronous>
"#.to_string()
    } else {
        String::new()
    };

    // oobeSystem: FirstLogonCommands (ekler, CarlUI).
    let mut commands = Vec::new();
    if let Some(cmd) = &opts.extra_command {
        commands.push((cmd.clone(), "Carl Windows Builder"));
    }
    if opts.install_carlui {
        let wp = if opts.carlui_wallpaper {
            " --wallpaper"
        } else {
            ""
        };
        commands.push((
            format!(r#""C:\Windows\Setup\Files\CarlUI-Setup.exe" --headless{wp}"#),
            "CarlUI sessiz kurulum",
        ));
    }
    // CarlUI'nin kaydettigi turler ancak kurulumdan sonra varsayilan yapilabilir.
    if let Some(cmd) = &opts.defaults_command {
        commands.push((cmd.clone(), "Varsayilan uygulamalar"));
    }
    if opts.install_carlui {
        // Kurulumun hemen açtığı CarlUI, ilk oturum animasyonunu ~10 dk
        // bekletiyor. Kapatıp animasyon bitince kendi göreviyle açıyoruz.
        commands.push((
            "taskkill /f /im carlui.exe".to_string(),
            "CarlUI kapat",
        ));
        commands.push((
            r#"cmd /c start "" powershell.exe -NoProfile -WindowStyle Hidden -Command "Wait-Process FirstLogonAnim -ErrorAction SilentlyContinue; Start-Sleep 3; schtasks /run /tn CarlUI""#.to_string(),
            "CarlUI baslat",
        ));
    }
    let mut first_logon = String::new();
    for (i, (command, about)) in commands.iter().enumerate() {
        let order = i + 1;
        let command = xml_escape(command);
        first_logon.push_str(&format!(
            r#"        <SynchronousCommand wcm:action="add">
          <Order>{order}</Order>
          <CommandLine>{command}</CommandLine>
          <Description>{about}</Description>
        </SynchronousCommand>
"#
        ));
    }
    if !first_logon.is_empty() {
        first_logon =
            format!("      <FirstLogonCommands>\n{first_logon}      </FirstLogonCommands>\n");
    }

    // oobeSystem: yerel hesap.
    let local_account = if let Some((user, pass)) = &opts.local_account {
        let user = xml_escape(user);
        let pass = xml_escape(pass);
        format!(
            r#"      <UserAccounts>
        <LocalAccounts>
          <LocalAccount wcm:action="add">
            <Name>{user}</Name>
            <Group>Administrators</Group>
            <Password>
              <Value>{pass}</Value>
              <PlainText>true</PlainText>
            </Password>
          </LocalAccount>
        </LocalAccounts>
      </UserAccounts>
"#
        )
    } else {
        String::new()
    };

    let locale = xml_escape(&opts.locale);
    let region = xml_escape(&opts.region);
    let index = opts.image_index;

    // Bos ProductKey gerekli: bolum hic olmazsa Windows 10 kurulumu
    // "<ProductKey> ayarini okuyamiyor" hatasiyla durur.
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
  <settings pass="windowsPE">
    <component name="Microsoft-Windows-International-Core-WinPE" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <SetupUILanguage>
        <UILanguage>{locale}</UILanguage>
      </SetupUILanguage>
      <InputLocale>{region}</InputLocale>
      <SystemLocale>{region}</SystemLocale>
      <UILanguage>{locale}</UILanguage>
      <UserLocale>{region}</UserLocale>
    </component>
    <component name="Microsoft-Windows-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
{pe_runsync_block}      <ImageInstall>
        <OSImage>
          <InstallFrom>
            <MetaData wcm:action="add">
              <Key>/IMAGE/INDEX</Key>
              <Value>{index}</Value>
            </MetaData>
          </InstallFrom>
        </OSImage>
      </ImageInstall>
      <UserData>
        <ProductKey>
          <Key></Key>
          <WillShowUI>OnError</WillShowUI>
        </ProductKey>
      </UserData>
    </component>
  </settings>
  <settings pass="specialize">
    <component name="Microsoft-Windows-Deployment" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
{specialize_runsync}    </component>
  </settings>
  <settings pass="oobeSystem">
    <component name="Microsoft-Windows-International-Core" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <InputLocale>{region}</InputLocale>
      <SystemLocale>{region}</SystemLocale>
      <UILanguage>{locale}</UILanguage>
      <UserLocale>{region}</UserLocale>
    </component>
    <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <OOBE>
        <HideEULAPage>true</HideEULAPage>
        <HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>
        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>
        <HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>
        <ProtectYourPC>3</ProtectYourPC>
      </OOBE>
{local_account}{first_logon}    </component>
  </settings>
</unattend>
"#
    )
}

/// autounattend.xml'i ISO kokune yazar.
pub fn write_autounattend(iso_root: &Path, xml: &str) -> Result<()> {
    let path = iso_root.join("autounattend.xml");
    std::fs::write(&path, xml).with_context(|| {
        tr!(
            "autounattend.xml yazilamadi: {}",
            "Could not write autounattend.xml: {}",
            path.display()
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_10_setup_finds_an_empty_product_key() {
        let xml = generate_autounattend(&AutounattendOptions::default());
        assert!(xml.contains("<Key></Key>") && xml.contains("<WillShowUI>OnError</WillShowUI>"));
    }

    #[test]
    fn defaults_are_set_after_carlui_registers_its_types() {
        let xml = generate_autounattend(&AutounattendOptions {
            defaults_command: Some("cwb-defaults.ps1".into()),
            ..Default::default()
        });
        let setup = xml.find("CarlUI-Setup.exe").unwrap();
        let defaults = xml.find("cwb-defaults.ps1").unwrap();
        let start = xml.find("schtasks /run /tn CarlUI").unwrap();
        assert!(setup < defaults && defaults < start);
    }

    #[test]
    fn keyboard_can_differ_from_the_windows_language() {
        let xml = generate_autounattend(&AutounattendOptions {
            locale: "en-US".into(),
            region: "tr-TR".into(),
            ..Default::default()
        });
        // Windows 11 kurulumu windowsPE'deki bolgeyi yeni Windows'a tasimiyor;
        // oobeSystem'de de olmali.
        assert_eq!(xml.matches("<UILanguage>en-US</UILanguage>").count(), 3);
        for tag in ["InputLocale", "SystemLocale", "UserLocale"] {
            assert_eq!(xml.matches(&format!("<{tag}>tr-TR</{tag}>")).count(), 2);
        }
    }
}
