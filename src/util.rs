//! Ortak yardimcilar: surec calistirma, yonetici kontrolu, gunlukleme.

use anyhow::{anyhow, Context, Result};
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Bir komutu calistirir, cikisini (stdout) UTF-8 (kayipli) olarak dondurur.
/// Cikis kodu 0 degilse hata dondurur ve stderr'i ekler.
pub fn run(program: &str, args: &[&str]) -> Result<String> {
    let out = capture(program, args)?;
    if !out.status.success() {
        let code = out.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        return Err(anyhow!(
            "'{program}' hata ile bitti (kod {code}).\nstdout:\n{}\nstderr:\n{}",
            stdout.trim(),
            stderr.trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Komutu calistirir ama cikis kodunu kontrol ETMEZ; ham Output dondurur.
pub fn capture(program: &str, args: &[&str]) -> Result<Output> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("'{program}' baslatilamadi"))
}

/// Komutu calistirir, cikisi dogrudan konsola aktarir (uzun DISM islemleri icin).
/// Cikis kodunu dondurur.
pub fn run_streaming(program: &str, args: &[&str]) -> Result<i32> {
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .status()
        .with_context(|| format!("'{program}' baslatilamadi"))?;
    Ok(status.code().unwrap_or(-1))
}

/// PowerShell komutu calistirir ve stdout dondurur. -NoProfile ile hizli baslar.
/// Cikti JSON ise UTF-8'dir (Out-String degil, dogrudan ConvertTo-Json kullanilmali).
pub fn powershell(script: &str) -> Result<String> {
    run(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ],
    )
}

/// Islemin yonetici (elevated) olup olmadigini kontrol eder.
pub fn is_elevated() -> bool {
    // "net session" yalnizca yonetici olarak 0 doner.
    capture("net", &["session"])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Belirtilen yolun var oldugundan emin olur; yoksa olusturur.
pub fn ensure_dir(path: &Path) -> Result<()> {
    if !path.exists() {
        std::fs::create_dir_all(path)
            .with_context(|| format!("Klasor olusturulamadi: {}", path.display()))?;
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
