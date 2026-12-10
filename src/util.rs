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

/// Programi yonetici izni isteyerek yeniden baslatir. `args`: komut satiri.
/// PowerShell uzerinden degil dogrudan Windows'tan istenir; PowerShell'in
/// acilmasi yavas bilgisayarlarda saniyeler suruyordu.
pub fn relaunch_elevated(args: &str) -> Result<()> {
    let exe = wide_z(&std::env::current_exe()?.display().to_string());
    let (verb, args) = (wide_z("runas"), wide_z(args));
    const SW_SHOWNORMAL: i32 = 1;
    // SAFETY: tum metinler sifirla biten gecerli UTF-16; pencere ve klasor bos.
    let code = unsafe {
        CoInitializeEx(std::ptr::null(), 0x2 | 0x4);
        ShellExecuteW(
            0,
            verb.as_ptr(),
            exe.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // 32'den buyukse basarili; izin verilmeyince 5 (erisim engellendi) doner.
    if code <= 32 {
        return Err(anyhow!(tr!(
            "Yönetici olarak açılamadı (izin verilmedi).",
            "Could not reopen as administrator (permission was not given)."
        )));
    }
    Ok(())
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Bu islemi calistiran kullanicinin SID'i ("S-1-5-21-...").
pub fn current_user_sid() -> Result<String> {
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_USER: i32 = 1;
    // SAFETY: tanitici ve tamponlar bu islevde acilip kapatilir; TOKEN_USER'in
    // ilk alani SID isaretcisidir ve tampon yasadikca gecerlidir.
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(anyhow!("OpenProcessToken"));
        }
        let mut buf = [0usize; 64];
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TOKEN_USER,
            buf.as_mut_ptr().cast(),
            std::mem::size_of_val(&buf) as u32,
            &mut len,
        );
        CloseHandle(token);
        if ok == 0 {
            return Err(anyhow!("GetTokenInformation"));
        }
        let mut text: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(buf[0] as *const std::ffi::c_void, &mut text) == 0 {
            return Err(anyhow!("ConvertSidToStringSidW"));
        }
        let n = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text.cast());
        Ok(sid)
    }
}

#[link(name = "shell32")]
extern "system" {
    fn IsUserAnAdmin() -> i32;
    fn ShellExecuteW(
        window: isize,
        verb: *const u16,
        file: *const u16,
        args: *const u16,
        dir: *const u16,
        show: i32,
    ) -> isize;
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: *const std::ffi::c_void, flags: u32) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(
        process: *mut std::ffi::c_void,
        access: u32,
        token: *mut *mut std::ffi::c_void,
    ) -> i32;
    fn GetTokenInformation(
        token: *mut std::ffi::c_void,
        class: i32,
        info: *mut std::ffi::c_void,
        len: u32,
        needed: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *const std::ffi::c_void, text: *mut *mut u16) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    fn LocalFree(mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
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
