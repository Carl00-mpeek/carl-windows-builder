# Finds and installs missing drivers, then removes its own task. Runs as SYSTEM after the first
# sign-in and, if it could not finish, again after the next starts of Windows.
# NVIDIA cards get the driver from nvidia.com, everything else comes from the Microsoft Update Catalog.
# Windows Update itself stays off. Nothing runs in the background once the drivers are in place.
# Keep this file ASCII: Windows PowerShell reads files without a BOM as ANSI.
param([switch]$DeliveryOff, [string]$TaskName = 'cwb-drivers')

$root = Join-Path $PSScriptRoot 'drivers'
$countFile = Join-Path $PSScriptRoot 'cwb-drivers.count'
$curl = "$env:SystemRoot\System32\curl.exe"
$catalog = 'https://www.catalog.update.microsoft.com'
$build = [Environment]::OSVersion.Version.Build
$maxRuns = 3
# Minutes to wait before each further round when something failed.
$waits = 5, 10, 15
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = 'Tls12'

function Write-Log($text) {
    Add-Content (Join-Path $PSScriptRoot 'cwb-drivers.log') ('{0:yyyy-MM-dd HH:mm:ss}  {1}' -f (Get-Date), $text)
}

# Something failed that can work a few minutes later, so another round is worth it.
function Write-Problem($text) {
    $script:trouble = $true
    Write-Log "error: $text"
}

# Windows' own call for one hardware ID. "pnputil /install" would also put the package on devices that
# already work; for the PCIe port of the graphics card that restarts the card and closes open programs.
Add-Type -Namespace Cwb -Name Setup -MemberDefinition @'
[DllImport("newdev.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern bool UpdateDriverForPlugAndPlayDevicesW(IntPtr window, string hardwareId, string inf, uint flags, out bool restart);
'@

# The catalog sometimes answers with an error page; $expected tells a real answer from that.
function Get-Page($url, $body, $expected = '.', $tries = 4) {
    $options = @{ Uri = $url; UseBasicParsing = $true; TimeoutSec = 60 }
    if ($body) { $options.Method = 'Post'; $options.Body = $body }
    for ($try = 1; $true; $try++) {
        try {
            $content = (Invoke-WebRequest @options).Content
            if ($content -match $expected) { return $content }
            throw "unexpected answer from $url"
        }
        catch {
            if ($try -ge $tries) { throw }
            Start-Sleep -Seconds (10 * $try)
        }
    }
}

function Save-File($url, $path) {
    & $curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --connect-timeout 30 `
        --speed-limit 1000 --speed-time 120 --retry 5 --output $path $url
    if ($LASTEXITCODE -ne 0) { throw "download failed ($LASTEXITCODE): $url" }
}

function Test-Signature($path, $owner) {
    $signature = Get-AuthenticodeSignature $path
    $signature.Status -eq 'Valid' -and $signature.SignerCertificate.Subject -match "O=$owner"
}

# Error 28: no driver is installed. A display adapter on BasicDisplay only has the plain Windows driver.
function Get-MissingDevice {
    Get-CimInstance Win32_PnPEntity | Where-Object {
        $_.HardwareID -and ($_.ConfigManagerErrorCode -eq 28 -or ($_.Service -eq 'BasicDisplay' -and $_.PNPDeviceID -like 'PCI\*'))
    }
}

function Get-NvidiaCard {
    Get-CimInstance Win32_PnPEntity | Where-Object {
        $_.PNPDeviceID -match '^PCI\\VEN_10DE&DEV_' -and $_.CompatibleID -match 'CC_03'
    }
}

# True: leave the card alone until Windows has restarted.
function Install-Nvidia($card) {
    $device = [regex]::Match($card.PNPDeviceID, 'DEV_([0-9A-F]{4})').Groups[1].Value
    # A notebook or desktop card is told apart by its device number.
    $query = @{
        dIDa = @($device); osC = '10.0'; osB = "$build"; is6 = '1'; lg = '1033'; iLp = '0'; prvMd = '0'
        gcV = '3.28.0.417'; gIsB = '0'; dch = '1'; upCRD = '0'; isCRD = '0'
    } | ConvertTo-Json -Compress
    $url = 'https://gfwsl.geforce.com/nvidia_web_services/controller.gfeclientcontent.NG.php/com.nvidia.services.GFEClientContent_NG.getDispDrvrByDevid/'
    $driver = (Get-Page ($url + [uri]::EscapeDataString($query)) | ConvertFrom-Json).DriverAttributes
    if ($driver.DownloadURLAdmin -notmatch '^https://[a-z0-9.-]+\.nvidia\.com/') { throw "no NVIDIA driver for device $device" }

    Write-Log "NVIDIA driver $($driver.Version) for device $device"
    $setup = Join-Path $root 'nvidia.exe'
    # A complete download from an earlier failed round is used again.
    if (-not (Test-Path $setup) -or -not (Test-Signature $setup 'NVIDIA Corporation')) {
        Save-File $driver.DownloadURLAdmin $setup
        if (-not (Test-Signature $setup 'NVIDIA Corporation')) { throw 'the NVIDIA installer is not signed by NVIDIA' }
    }
    $process = Start-Process $setup '-s -noreboot -noeula Display.Driver HDAudio.Driver PhysX' -PassThru
    # It may still be working, so do not start a second one next to it.
    if (-not $process.WaitForExit(1800000)) { Write-Log 'error: the NVIDIA installer did not finish in 30 minutes'; return $true }
    Remove-Item "$env:SystemDrive\NVIDIA\DisplayDriver" -Recurse -Force -ErrorAction SilentlyContinue
    # 1: installed, but Windows has to restart.
    if ($process.ExitCode -notin 0, 1) { throw "the NVIDIA installer failed with code $($process.ExitCode)" }
    Write-Log "NVIDIA installer finished with code $($process.ExitCode)"
    Remove-Item $setup -Force -ErrorAction SilentlyContinue
    $true
}

# Catalog rows for one hardware ID, best match first.
function Find-Driver($hardwareId, $tries) {
    $html = Get-Page "$catalog/Search.aspx?q=$([uri]::EscapeDataString($hardwareId))" $null '_R\d+"|did not find any results' $tries
    $rows = foreach ($row in [regex]::Matches($html, '(?s)<tr id="([0-9a-f\-]{36})_R\d+".*?</tr>')) {
        $cells = @([regex]::Matches($row.Value, '(?s)<td.*?</td>') | ForEach-Object {
                [Net.WebUtility]::HtmlDecode(($_.Value -replace '(?s)<[^>]+>', ' ')).Trim() -replace '\s+', ' '
            })
        $product = $cells[2]
        if ($product -notmatch 'Windows (10|11|- Client)') { continue }
        $own = if ($build -ge 22000) { 'Windows 11|Windows - Client' } else { 'Windows 10|Windows - Client' }
        $date = [datetime]::MinValue
        [void][datetime]::TryParse($cells[4], [Globalization.CultureInfo]::InvariantCulture, 'None', [ref]$date)
        $version = [version]'0.0'
        $text = [regex]::Match("$($cells[5]) $($cells[1])", '\d+(\.\d+){1,3}').Value
        [void][version]::TryParse($text, [ref]$version)
        [pscustomobject]@{ Id = $row.Groups[1].Value; Title = $cells[1]; Own = $product -match $own; Date = $date; Version = $version }
    }
    @($rows | Sort-Object Own, Version, Date -Descending)
}

function Install-Update($row) {
    $details = Get-Page "$catalog/ScopedViewInline.aspx?updateid=$($row.Id)" $null 'labelArchitecture_Separator'
    if ($details -notmatch '(?s)labelArchitecture_Separator.*?</span>\s*AMD64') { return $false }
    $body = @{ updateIDs = "[{`"size`":0,`"languages`":`"`",`"uidInfo`":`"$($row.Id)`",`"updateID`":`"$($row.Id)`"}]" }
    $links = @([regex]::Matches((Get-Page "$catalog/DownloadDialog.aspx" $body 'downloadInformation'), "https?://[^'`"]+\.cab") | ForEach-Object { $_.Value } |
            Where-Object { $_ -match '^https?://([a-z0-9-]+\.)*(windowsupdate|microsoft)\.com/' } | Select-Object -Unique)
    # Many rows lead to the same package.
    $links = @($links | Where-Object { $_ -notin $script:done })
    if (-not $links) { return $false }

    $folder = Join-Path $root $row.Id
    [void](New-Item $folder -ItemType Directory -Force)
    foreach ($link in $links) {
        $cab = Join-Path $folder 'driver.cab'
        Save-File ($link -replace '^http:', 'https:') $cab
        if (-not (Test-Signature $cab 'Microsoft Corporation')) { throw "not signed by Microsoft: $($row.Title)" }
        & "$env:SystemRoot\System32\expand.exe" -F:* $cab $folder | Out-Null
        Remove-Item $cab -Force
    }
    Write-Log "installing $($row.Title)"
    # Only adds the package to the driver store; no device changes yet.
    & "$env:SystemRoot\System32\pnputil.exe" /add-driver "$folder\*.inf" /subdirs | Out-Null
    # Only now: a package that could not be downloaded may be tried again.
    $script:done += $links
    $infs = @(Get-ChildItem $folder -Recurse -Filter *.inf)
    foreach ($device in Get-MissingDevice) {
        foreach ($inf in $infs) {
            $restart = $false
            if ([Cwb.Setup]::UpdateDriverForPlugAndPlayDevicesW([IntPtr]::Zero, @($device.HardwareID)[0], $inf.FullName, 0, [ref]$restart)) {
                Write-Log "installed $($inf.Name) on $($device.PNPDeviceID), restart needed: $restart"
                break
            }
        }
    }
    Remove-Item $folder -Recurse -Force -ErrorAction SilentlyContinue
    $true
}

# Tries the most specific hardware ID first and stops as soon as the device works.
function Install-FromCatalog($device) {
    # The catalog lists many chipset drivers only under the short ID, which Windows calls compatible.
    $ids = @($device.HardwareID | Where-Object { $_ -match 'DEV_|PID_|^ACPI\\|^HDAUDIO\\' }) +
        @($device.CompatibleID | Where-Object { $_ -match 'DEV_|PID_' }) | Select-Object -Unique -First 8
    $tried = @()
    $tries = 4
    foreach ($id in $ids) {
        # A failed search must not cost the device its other IDs, but only the first one is worth the long wait.
        try { $rows = @(Find-Driver $id $tries) }
        catch { Write-Problem $_.Exception.Message; $tries = 1; continue }
        foreach ($row in ($rows | Where-Object { $_.Id -notin $tried } | Select-Object -First 3)) {
            $tried += $row.Id
            try {
                if (-not (Install-Update $row)) { continue }
                Start-Sleep -Seconds 3
                if ($device.PNPDeviceID -notin @(Get-MissingDevice).PNPDeviceID) { return $true }
            }
            catch { Write-Problem $_.Exception.Message }
        }
        if ($tried.Count -ge 6) { break }
    }
    $false
}

# The driver does not contain the control panel; NVIDIA offers it only in the Microsoft Store.
function Test-PanelMissing {
    @(Get-NvidiaCard).Count -gt 0 -and -not (Get-AppxPackage -AllUsers -Name 'NVIDIACorp.NVIDIAControlPanel')
}

function Install-Panel {
    $store = Join-Path $PSScriptRoot 'cwb-store-app.ps1'
    $out = Join-Path $root 'panel.txt'
    $process = Start-Process powershell.exe "-NoProfile -ExecutionPolicy Bypass -File `"$store`" 9NF8H0H7WMLT" `
        -WindowStyle Hidden -RedirectStandardOutput $out -PassThru
    # The install service of Windows can hang; this task must still come to an end.
    if (-not $process.WaitForExit(900000)) { $process.Kill(); Write-Log 'the Store did not answer in 15 minutes' }
    Write-Log "NVIDIA Control Panel: $(Get-Content $out -ErrorAction SilentlyContinue | Select-Object -Last 1)"
}

function Test-Online {
    & $curl --fail --silent --output NUL --max-time 15 "$catalog/Home.aspx"
    $LASTEXITCODE -eq 0
}

function Complete-Work {
    if ($DeliveryOff) {
        # The Store needed this service. Only its registry value can be changed; it counts after a restart.
        Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\DoSvc' Start 4 -Type DWord -ErrorAction SilentlyContinue
    }
    Remove-Item $root, $countFile -Recurse -Force -ErrorAction SilentlyContinue
    Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false -ErrorAction SilentlyContinue
    # If nobody is signed in, it starts at the next sign-in.
    Start-ScheduledTask -TaskName 'cwb-refresh' -ErrorAction SilentlyContinue
    Write-Log 'finished'
}

# Devices are still being found for a while after Windows starts.
Start-Sleep -Seconds 20
if (-not @(Get-MissingDevice) -and -not (Test-PanelMissing)) { Write-Log 'nothing is missing'; Complete-Work; exit }

# Wait up to 30 minutes for the internet; otherwise the task tries again at the next start.
for ($i = 0; -not (Test-Online); $i++) {
    if ($i -ge 60) { Write-Log 'no internet, will try again at the next start'; exit }
    Start-Sleep -Seconds 30
}

$run = 1 + [int](Get-Content $countFile -ErrorAction SilentlyContinue | Select-Object -First 1)
Set-Content $countFile $run
[void](New-Item $root -ItemType Directory -Force)

# Cards whose new driver is waiting for a restart.
$restart = @()
$done = @()
for ($round = 0; $true; $round++) {
    $trouble = $false
    $failed = @()
    # A new driver can reveal more devices, so look again after each pass.
    for ($pass = 1; $pass -le 3; $pass++) {
        $devices = @(Get-MissingDevice | Where-Object { $_.PNPDeviceID -notin ($failed + $restart) })
        if (-not $devices) { break }
        $cards = @($devices | Where-Object { $_.PNPDeviceID -in @(Get-NvidiaCard).PNPDeviceID })
        if ($cards) {
            $installed = $false
            try { $installed = Install-Nvidia $cards[0] } catch { Write-Problem $_.Exception.Message }
            Start-Sleep -Seconds 5
            if ($installed) {
                # The catalog is only for a failed installation.
                $restart += $cards.PNPDeviceID
                $devices = @($devices | Where-Object { $_.PNPDeviceID -notin $cards.PNPDeviceID })
            }
        }
        foreach ($device in $devices) {
            # An earlier package may have fixed this one too.
            if ($device.PNPDeviceID -notin @(Get-MissingDevice).PNPDeviceID) { continue }
            Write-Log "missing: $($device.Name) [$($device.PNPDeviceID)]"
            try { $fixed = Install-FromCatalog $device } catch { $fixed = $false; Write-Problem $_.Exception.Message }
            if (-not $fixed) { $failed += $device.PNPDeviceID }
        }
    }
    # Without an error the catalog simply has no driver, and asking again now would not help.
    $open = @(Get-MissingDevice | Where-Object { $_.PNPDeviceID -notin $restart })
    if (-not $open -or -not $trouble -or $round -ge $waits.Count) { break }
    Write-Log "$($open.Count) still missing after an error, next round in $($waits[$round]) minutes"
    Start-Sleep -Seconds (60 * $waits[$round])
}

if (Test-PanelMissing) { Install-Panel }

$left = @(Get-MissingDevice)
foreach ($device in $left) { Write-Log "still missing: $($device.Name) [$($device.PNPDeviceID)]" }
if ((-not $left -and -not (Test-PanelMissing)) -or $run -ge $maxRuns) { Complete-Work }
else { Write-Log "will try again at the next start ($run of $maxRuns)" }
