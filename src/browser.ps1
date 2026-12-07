# Downloads the browser you choose from its maker and starts its installer.
# Started by the file on the desktop. Nothing is downloaded until you choose.
# Keep this file ASCII: Windows PowerShell reads files without a BOM as ANSI.
$ErrorActionPreference = 'Stop'
$tr = (Get-UICulture).TwoLetterISOLanguageName -eq 'tr'
function T($turkish, $english) { if ($tr) { $turkish } else { $english } }

$firefoxLang = T 'tr' 'en-US'
# Signer: the company that must have signed the file, otherwise it is not started.
$browsers = @(
    @{ Name = 'Mozilla Firefox'; Signer = 'Mozilla Corporation'
        Url = "https://download.mozilla.org/?product=firefox-latest-ssl&os=win64&lang=$firefoxLang"
        Terms = 'https://www.mozilla.org/about/legal/terms/firefox/' }
    @{ Name = 'Google Chrome'; Signer = 'Google LLC'
        Url = 'https://dl.google.com/chrome/install/ChromeStandaloneSetup64.exe'
        Terms = 'https://www.google.com/chrome/terms/' }
    @{ Name = 'Brave'; Signer = 'Brave Software'
        Url = 'https://laptop-updates.brave.com/latest/winx64'
        Terms = 'https://brave.com/terms-of-use/' }
    @{ Name = 'Opera'; Signer = 'Opera Norway'
        Url = 'https://net.geo.opera.com/opera/stable/windows'
        Terms = 'https://legal.opera.com/eula/computers/' }
    @{ Name = 'Opera GX'; Signer = 'Opera Norway'
        Url = 'https://net.geo.opera.com/opera_gx/stable/windows'
        Terms = 'https://legal.opera.com/eula/computers/' }
    # Vivaldi has no fixed address for the latest version, so it is read from this page.
    @{ Name = 'Vivaldi'; Signer = 'Vivaldi Technologies'
        Page = 'https://vivaldi.com/download/'
        Pattern = 'https://downloads\.vivaldi\.com/stable/Vivaldi\.([\d.]+)\.x64\.exe'
        Terms = 'https://vivaldi.com/privacy/vivaldi-end-user-license-agreement/' }
)

$curl = Join-Path $env:SystemRoot 'System32\curl.exe'
$curlArgs = '-fL', '--proto', '=https', '--proto-redir', '=https', '--connect-timeout', '20', '--retry', '2'

function Install-Browser($browser) {
    $url = $browser.Url
    if ($browser.Page) {
        $html = (& $curl @curlArgs -sS $browser.Page) -join "`n"
        $newest = [regex]::Matches($html, $browser.Pattern) |
            Sort-Object { [version]$_.Groups[1].Value } | Select-Object -Last 1
        if (-not $newest) { throw (T 'Indirme adresi bulunamadi.' 'Could not find the download address.') }
        $url = $newest.Value
    }
    $dir = Join-Path $env:TEMP ('cwb-browser-' + [guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory $dir)
    $file = Join-Path $dir 'setup.exe'
    Write-Host (T "$($browser.Name) indiriliyor..." "Downloading $($browser.Name)...")
    & $curl @curlArgs --progress-bar -o $file $url
    if ($LASTEXITCODE -ne 0) {
        throw (T 'Indirilemedi. Internet baglantisini kontrol edin.' 'Download failed. Check the internet connection.')
    }
    $signature = Get-AuthenticodeSignature $file
    $company = $signature.SignerCertificate.Subject
    if ($signature.Status -ne 'Valid' -or $company -notmatch ('O="?' + [regex]::Escape($browser.Signer))) {
        Remove-Item $file -Force
        throw (T 'Dosyanin imzasi beklenen uretici ile uyusmuyor. Silindi, calistirilmadi.' `
                'The file is not signed by the expected company. It was deleted and not started.')
    }
    Start-Process $file
    Write-Host (T 'Kurulum baslatildi.' 'The installer has started.') -ForegroundColor Green
}

while ($true) {
    Write-Host ''
    Write-Host (T 'Hangi tarayici indirilsin?' 'Which browser do you want to download?')
    Write-Host ''
    for ($i = 0; $i -lt $browsers.Count; $i++) {
        Write-Host ("  {0}  {1,-16} {2}" -f ($i + 1), $browsers[$i].Name, $browsers[$i].Terms)
    }
    Write-Host ''
    Write-Host (T 'Dosya ureticinin kendi sitesinden iner. Indirerek o tarayicinin yanindaki adreste yazan kosullarini kabul edersiniz.' `
            'The file comes from the maker''s own site. By downloading it you accept the terms at the address next to that browser.')
    $answer = (Read-Host (T 'Numara (cikmak icin Enter)' 'Number (Enter to quit)')).Trim()
    if (-not $answer) { break }
    $number = 0
    if (-not [int]::TryParse($answer, [ref]$number) -or $number -lt 1 -or $number -gt $browsers.Count) { continue }
    try { Install-Browser $browsers[$number - 1] }
    catch { Write-Host $_.Exception.Message -ForegroundColor Red }
}
