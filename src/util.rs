//! Ortak yardimcilar: surec calistirma, yonetici kontrolu, gunlukleme.

use crate::tr;
use anyhow::{anyhow, Context, Result};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Alt surec icin konsol penceresi acma (arayuzde siyah pencere yanip sonmesin).
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Alt surecin ciktisini metne cevirir. reg gibi Windows araclari UTF-8 degil,
/// sistemin OEM kod sayfasiyla yazar (Turkce Windows'ta 857).
pub fn decode(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    const CP_OEMCP: u32 = 1;
    let len = bytes.len() as i32;
    // Her bayt en fazla bir UTF-16 birimi verir.
    let mut wide = vec![0u16; bytes.len()];
    // SAFETY: iki tampon da gecerli ve uzunluklari dogru.
    let n =
        unsafe { MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), len) };
    if n <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    String::from_utf16_lossy(&wide[..n as usize])
}

/// Bir komutu calistirir, cikisini (stdout) metin olarak dondurur.
/// Cikis kodu 0 degilse hata dondurur ve stderr'i ekler.
pub fn run(program: &str, args: &[&str]) -> Result<String> {
    let out = capture(program, args)?;
    if !out.status.success() {
        let code = out.status.code().unwrap_or(-1);
        let stderr = decode(&out.stderr);
        let stdout = decode(&out.stdout);
        return Err(anyhow!(tr!(
            "'{program}' hata ile bitti (kod {code}).\nstdout:\n{}\nstderr:\n{}",
            "'{program}' failed (code {code}).\nstdout:\n{}\nstderr:\n{}",
            stdout.trim(),
            stderr.trim()
        )));
    }
    Ok(decode(&out.stdout))
}

/// Komutu calistirir ama cikis kodunu kontrol ETMEZ; ham Output dondurur.
pub fn capture(program: &str, args: &[&str]) -> Result<Output> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .with_context(|| tr!("'{program}' baslatilamadi", "Could not start '{program}'"))
}

/// Komutu calistirir, cikisi dogrudan konsola aktarir (uzun DISM islemleri icin).
/// Cikis kodunu dondurur.
pub fn run_streaming(program: &str, args: &[&str]) -> Result<i32> {
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .status()
        .with_context(|| tr!("'{program}' baslatilamadi", "Could not start '{program}'"))?;
    Ok(status.code().unwrap_or(-1))
}

/// PowerShell komutu calistirir ve stdout dondurur. -NoProfile ile hizli baslar.
/// Cikti JSON ise UTF-8'dir (Out-String degil, dogrudan ConvertTo-Json kullanilmali).
pub fn powershell(script: &str) -> Result<String> {
    let script = format!("[Console]::OutputEncoding = [Text.Encoding]::UTF8; {script}");
    run(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ],
    )
}

/// Yolu tek tirnakli PowerShell metni icin kacislar.
pub fn ps_escape(path: &Path) -> String {
    path.display().to_string().replace('\'', "''")
}

/// Programi yonetici izni isteyerek yeniden baslatir. `args`: bagimsiz degiskenleri
/// veren PowerShell ifadesi.
pub fn relaunch_elevated(args: &str) -> Result<()> {
    let exe = ps_escape(&std::env::current_exe()?);
    powershell(&format!(
        "$ErrorActionPreference='Stop'; Start-Process -FilePath '{exe}' -Verb RunAs -ArgumentList ({args})"
    ))
    .map_err(|_| anyhow!(tr!("Yönetici olarak açılamadı (izin verilmedi).", "Could not reopen as administrator (permission was not given).")))?;
    Ok(())
}

#[link(name = "shell32")]
extern "system" {
    fn IsUserAnAdmin() -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    fn FreeConsole() -> i32;
    fn MultiByteToWideChar(
        page: u32,
        flags: u32,
        bytes: *const u8,
        len: i32,
        wide: *mut u16,
        wide_len: i32,
    ) -> i32;
}

/// Cift tiklamayla acilan konsol yalnizca bize aitse kapatir. Kullanicinin
/// kendi terminalinden baslatildiysa dokunmaz.
pub fn detach_own_console() {
    let mut pids = [0u32; 2];
    // SAFETY: tampon gecerli ve boyutu dogru; FreeConsole parametre almaz.
    unsafe {
        if GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) == 1 {
            FreeConsole();
        }
    }
}

/// Islemin yonetici (elevated) olup olmadigini kontrol eder.
pub fn is_elevated() -> bool {
    // SAFETY: parametresiz, yan etkisiz Win32 cagrisi.
    unsafe { IsUserAnAdmin() != 0 }
}

/// Belirtilen yolun var oldugundan emin olur; yoksa olusturur.
pub fn ensure_dir(path: &Path) -> Result<()> {
    if !path.exists() {
        std::fs::create_dir_all(path).with_context(|| {
            tr!(
                "Klasor olusturulamadi: {}",
                "Could not create the folder: {}",
                path.display()
            )
        })?;
    }
    Ok(())
}

/// Basit renkli/isaretli gunluk satirlari (ANSI'siz, konsol dostu).
pub fn step(msg: &str) {
    println!("[>] {msg}");
}
pub fn info(msg: &str) {
    println!("    {msg}");
}
pub fn ok(msg: &str) {
    println!("[+] {msg}");
}
pub fn warn(msg: &str) {
    eprintln!("[!] {msg}");
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn decodes_utf8_and_oem() {
        assert_eq!(decode("Dosya adı".as_bytes()), "Dosya adı");
        // UTF-8 olmayan bayt OEM sayfasindan okunur, kayip isareti cikmaz.
        let text = decode(&[0x87, b'o', b'k']);
        assert_eq!(text, "çok");
    }
}
