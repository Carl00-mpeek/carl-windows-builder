# Runs once, at the first sign-in to the new Windows, after CarlUI is installed. Started by autounattend.xml.
# When CarlUI is installed, its apps become the default for every file type they open.
# Image types whose default app was removed open in Windows Photo Viewer.
# Keep this file ASCII: Windows PowerShell reads files without a BOM as ANSI.

if ($PSScriptRoot) { Start-Transcript -Path (Join-Path $PSScriptRoot 'cwb-defaults.log') -Force | Out-Null }

# Windows only accepts a default app with the hash it would have written itself.
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;

public static class CwbDefaults
{
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode)]
    static extern int RegOpenKeyEx(UIntPtr hKey, string sub, int opt, int sam, out UIntPtr res);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode)]
    static extern int RegQueryInfoKey(UIntPtr hKey, IntPtr c, IntPtr cc, IntPtr r, IntPtr sk, IntPtr msk, IntPtr mc, IntPtr v, IntPtr mvn, IntPtr mvl, IntPtr sd, out long lastWrite);
    [DllImport("advapi32.dll")]
    static extern int RegCloseKey(UIntPtr hKey);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode)]
    static extern int RegDeleteKey(UIntPtr hKey, string sub);
    [DllImport("shell32.dll")]
    static extern void SHChangeNotify(int eventId, uint flags, IntPtr a, IntPtr b);

    // The key denies changing its values to its owner, but deleting it is allowed.
    public static void Delete(string sub) { RegDeleteKey(new UIntPtr(0x80000001u), sub); }

    public static void Changed() { SHChangeNotify(0x08000000, 0, IntPtr.Zero, IntPtr.Zero); }

    // The minute the key was last written, as Windows puts it into the hash.
    public static string Stamp(string sub)
    {
        UIntPtr h;
        if (RegOpenKeyEx(new UIntPtr(0x80000001u), sub, 0, 0x20019, out h) != 0) return "";
        long t;
        RegQueryInfoKey(h, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, out t);
        RegCloseKey(h);
        t -= t % 600000000L;
        return ((uint)(t >> 32)).ToString("x8") + ((uint)t).ToString("x8");
    }

    public static string Experience()
    {
        string path = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "shell32.dll");
        string s = Encoding.Unicode.GetString(File.ReadAllBytes(path));
        int a = s.IndexOf("User Choice set via Windows User Experience");
        return a < 0 ? "" : s.Substring(a, s.IndexOf('}', a) - a + 1);
    }

    static uint U(byte[] b, int i) { return BitConverter.ToUInt32(b, i); }

    public static string Hash(string info)
    {
        byte[] data = Encoding.Unicode.GetBytes(info.ToLowerInvariant() + "\0");
        byte[] md5 = MD5.Create().ComputeHash(data);
        int pairs = (data.Length >> 2) / 2;
        if (pairs < 1) return "";
        byte[] outp = new byte[16];
        unchecked
        {
            uint m1 = (U(md5, 0) | 1) + 0x69FB0000, m2 = (U(md5, 4) | 1) + 0x13DB0000, o1 = 0, o2 = 0, cache = 0;
            for (int i = 0, p = 0; i < pairs; i++, p += 8)
            {
                uint r0 = U(data, p) + o1;
                uint a = r0 * m1 - 0x10FA9605 * (r0 >> 16);
                uint b = 0x79F8A395 * a + 0x689B6B9F * (a >> 16);
                uint r3 = 0xEA970001 * b - 0x3C101569 * (b >> 16);
                uint r4 = r3 + U(data, p + 4);
                uint r5 = cache + r3;
                uint c = r4 * m2 - 0x3CE8EC25 * (r4 >> 16);
                uint d = 0x59C3AF2D * c - 0x2232E0F1 * (c >> 16);
                o1 = 0x1EC90001 * d + 0x35BD1EC9 * (d >> 16);
                o2 = r5 + o1;
                cache = o2;
            }
            BitConverter.GetBytes(o1).CopyTo(outp, 0);
            BitConverter.GetBytes(o2).CopyTo(outp, 4);

            m1 = U(md5, 0) | 1; m2 = U(md5, 4) | 1; o1 = 0; o2 = 0; cache = 0;
            for (int i = 0, p = 0; i < pairs; i++, p += 8)
            {
                uint r0 = U(data, p) + o1;
                uint a = r0 * m1;
                uint b = 0xB1110000 * a - 0x30674EEF * (a >> 16);
                uint c = 0x5B9F0000 * b - 0x78F7A461 * (b >> 16);
                uint d = 0x12CEB96D * (c >> 16) - 0x46930000 * c;
                uint r3 = 0x1D830000 * d + 0x257E1D83 * (d >> 16);
                uint e = m2 * (r3 + U(data, p + 4));
                uint f = 0x16F50000 * e - 0x5D8BE90B * (e >> 16);
                uint g = 0x96FF0000 * f - 0x2C7C6901 * (f >> 16);
                uint h = 0x2B890000 * g + 0x7C932B89 * (g >> 16);
                o1 = 0x9F690000 * h - 0x405B6097 * (h >> 16);
                o2 = o1 + cache + r3;
                cache = o2;
            }
            BitConverter.GetBytes(o1).CopyTo(outp, 8);
            BitConverter.GetBytes(o2).CopyTo(outp, 12);
        }
        byte[] res = new byte[8];
        BitConverter.GetBytes(U(outp, 8) ^ U(outp, 0)).CopyTo(res, 0);
        BitConverter.GetBytes(U(outp, 12) ^ U(outp, 4)).CopyTo(res, 4);
        return Convert.ToBase64String(res);
    }
}
'@

$sid = ([Security.Principal.WindowsIdentity]::GetCurrent()).User.Value
$experience = [CwbDefaults]::Experience()
$exts = 'Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts'

function Test-ProgId($prog) { $prog -and (Test-Path "Registry::HKEY_CLASSES_ROOT\$prog") }

function Set-Default($ext, $prog) {
    $sub = "$exts\$ext\UserChoice"
    foreach ($try in 1..3) {
        [CwbDefaults]::Delete($sub)
        try { $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($sub) } catch { break }
        $key.SetValue('ProgId', $prog)
        $stamp = [CwbDefaults]::Stamp($sub)
        $key.SetValue('Hash', [CwbDefaults]::Hash("$ext$sid$prog$stamp$experience"))
        $key.Close()
        # A new minute between the two writes changes the hash.
        if ($stamp -and [CwbDefaults]::Stamp($sub) -eq $stamp) { "$ext -> $prog"; return }
    }
    "$ext -> $prog failed"
}

$photos = '.jpg', '.jpeg', '.jpe', '.jfif', '.png', '.bmp', '.dib', '.gif', '.tif', '.tiff', '.ico', '.webp',
    '.heic', '.heif', '.avif', '.jxr', '.wdp', '.hdp', '.dds', '.jxl', '.mp4', '.m4v', '.mov', '.mkv', '.webm',
    '.avi', '.wmv', '.mpg', '.mpeg', '.ts', '.m2ts', '.mts', '.3gp', '.mp3', '.wav', '.flac', '.m4a', '.aac', '.wma'
$office = @{ '.xlsx' = 'CarlUI.Office.Sheet'; '.xls' = 'CarlUI.Office.Sheet'; '.csv' = 'CarlUI.Office.Csv'
    '.docx' = 'CarlUI.Office.Doc'; '.pptx' = 'CarlUI.Office.Slides'; '.pdf' = 'CarlUI.Office.Pdf' }
$viewer = @{ '.jpg' = 'Jpeg'; '.jpeg' = 'Jpeg'; '.jpe' = 'Jpeg'; '.jfif' = 'JFIF'; '.png' = 'Png'; '.bmp' = 'Bitmap'
    '.dib' = 'Bitmap'; '.gif' = 'Gif'; '.tif' = 'Tiff'; '.tiff' = 'Tiff'; '.wdp' = 'Wdp'; '.jxr' = 'Wdp' }

# CarlUI apps registered by its installer win over everything.
$carlui = @{}
# An older CarlUI Photos can't open songs: take only the types it registered.
$known = Get-ItemProperty 'HKCU:\Software\CarlUI\Photos\Capabilities\FileAssociations' -ErrorAction SilentlyContinue
if (Test-ProgId 'CarlUI.Photos.Image') {
    foreach ($e in $photos) { if (-not $known -or $known.PSObject.Properties[$e]) { $carlui[$e] = 'CarlUI.Photos.Image' } }
}
foreach ($e in $office.Keys) { if (Test-ProgId $office[$e]) { $carlui[$e] = $office[$e] } }
foreach ($e in $carlui.Keys) { Set-Default $e $carlui[$e] }
# Windows 11 asks again for .jpg and .png while Photo Viewer is also listed for them.
foreach ($e in $carlui.Keys) {
    $key = "HKLM:\SOFTWARE\Classes\$e\OpenWithProgids"
    $prog = "PhotoViewer.FileAssoc.$($viewer[$e])"
    if ($viewer[$e] -and (Get-ItemProperty $key -Name $prog -ErrorAction SilentlyContinue)) {
        try { Remove-ItemProperty $key -Name $prog -ErrorAction Stop; "$e : Photo Viewer left Open with" }
        catch { "$e : Photo Viewer kept ($($_.Exception.Message))" }
    }
}

# The rest of the image types keep their app, unless it was removed from the image.
foreach ($e in $viewer.Keys) {
    if ($carlui.ContainsKey($e)) { continue }
    $now = (Get-ItemProperty "HKCU:\$exts\$e\UserChoice" -ErrorAction SilentlyContinue).ProgId
    $prog = "PhotoViewer.FileAssoc.$($viewer[$e])"
    if (-not (Test-ProgId $now) -and (Test-ProgId $prog)) { Set-Default $e $prog }
}

[CwbDefaults]::Changed()
if ($PSScriptRoot) { Stop-Transcript | Out-Null }
