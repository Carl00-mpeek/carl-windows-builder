# Turns Windows Update and Defender back on after cwb turned them off in the ISO.
# Started as administrator by the file on the desktop.
# Keep this file ASCII: Windows PowerShell reads files without a BOM as ANSI.
param([switch]$Update, [switch]$Defender)

$services = 'HKLM:\SYSTEM\CurrentControlSet\Services'
$policies = 'HKLM:\SOFTWARE\Policies\Microsoft'
# Start values of an unchanged Windows.
$updateStart = [ordered]@{ wuauserv = 3; UsoSvc = 2; WaaSMedicSvc = 3; DoSvc = 2 }
$defenderStart = [ordered]@{ WinDefend = 2; MDCoreSvc = 2; WdNisSvc = 3; WdNisDrv = 3; WdFilter = 0; Sense = 3; WdBoot = 0; SecurityHealthService = 3; wscsvc = 2 }

function Set-Start($values) {
    foreach ($name in $values.Keys) {
        # Not every Windows has every service.
        if (Test-Path "$services\$name") { Set-ItemProperty "$services\$name" Start $values[$name] -Type DWord }
    }
}

# Second run, as SYSTEM: administrators may not change some of these services.
if ($Update -or $Defender) {
    if ($Update) {
        Set-Start $updateStart
        Remove-ItemProperty "$policies\Windows\WindowsUpdate\AU" NoAutoUpdate, UseWUServer -ErrorAction SilentlyContinue
        Remove-ItemProperty "$policies\Windows\WindowsUpdate" DisableWindowsUpdateAccess, SetDisableUXWUAccess, DoNotConnectToWindowsUpdateInternetLocations, WUServer, WUStatusServer -ErrorAction SilentlyContinue
        Remove-ItemProperty "$policies\Windows\DriverSearching" SearchOrderConfig -ErrorAction SilentlyContinue
        Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\DriverSearching' SearchOrderConfig 1 -Type DWord
        Remove-ItemProperty "$policies\MRT" DontOfferThroughWUAU -ErrorAction SilentlyContinue
        Remove-ItemProperty "$policies\Windows Defender\Signature Updates" FallbackOrder -ErrorAction SilentlyContinue
    }
    if ($Defender) {
        Set-Start $defenderStart
        Remove-ItemProperty "$policies\Windows Defender" DisableAntiSpyware -ErrorAction SilentlyContinue
        Remove-ItemProperty "$policies\Windows Defender\Real-Time Protection" DisableRealtimeMonitoring -ErrorAction SilentlyContinue
        Remove-ItemProperty "$policies\Windows Defender\Spynet" SpynetReporting, SubmitSamplesConsent -ErrorAction SilentlyContinue
        Remove-ItemProperty "$policies\Windows\System" EnableSmartScreen -ErrorAction SilentlyContinue
    }
    exit
}

$tr = (Get-UICulture).TwoLetterISOLanguageName -eq 'tr'
function T($turkish, $english) { if ($tr) { $turkish } else { $english } }

Write-Host (T 'Hangisi acilsin?' 'Which one do you want to turn on?')
Write-Host ''
Write-Host '  1  Windows Update'
Write-Host '  2  Microsoft Defender'
Write-Host (T '  3  Ikisi de' '  3  Both')
Write-Host ''
$choice = switch ((Read-Host (T 'Numara (cikmak icin Enter)' 'Number (Enter to quit)')).Trim()) {
    '1' { '-Update' }
    '2' { '-Defender' }
    '3' { '-Update -Defender' }
}
if (-not $choice) { exit }

$task = 'cwb-turn-on'
try {
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' `
        -Argument "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" $choice"
    $system = New-ScheduledTaskPrincipal -UserId 'S-1-5-18' -LogonType ServiceAccount -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
    [void](Register-ScheduledTask -TaskName $task -Action $action -Principal $system -Settings $settings -Force -ErrorAction Stop)
    Start-ScheduledTask -TaskName $task -ErrorAction Stop
    # 267009: running, 267011: not started yet.
    for ($i = 0; $i -lt 60; $i++) {
        Start-Sleep -Milliseconds 500
        if ((Get-ScheduledTaskInfo -TaskName $task).LastTaskResult -notin 267009, 267011) { break }
    }
}
catch { Write-Host $_.Exception.Message -ForegroundColor Red }
finally { Unregister-ScheduledTask -TaskName $task -Confirm:$false -ErrorAction SilentlyContinue }

# Look at the result instead of trusting the task.
$main = @()
if ($choice -match 'Update') { $main += 'wuauserv' }
if ($choice -match 'Defender') { $main += 'WinDefend' }
$off = $main | Where-Object { (Get-ItemProperty "$services\$_" -ErrorAction SilentlyContinue).Start -notin 2, 3 }
# wuauserv alone proves nothing: cwb leaves it on demand for the Store.
if ($choice -match 'Update' -and (Get-ItemProperty "$policies\Windows\WindowsUpdate\AU" -ErrorAction SilentlyContinue).UseWUServer -eq 1) {
    $off = @($off) + 'Windows Update' | Where-Object { $_ }
}
if ($off) {
    Write-Host (T "Acilamadi: $($off -join ', ')" "Could not turn on: $($off -join ', ')") -ForegroundColor Red
}
else {
    Write-Host (T 'Acildi. Bilgisayari yeniden baslatin.' 'Turned on. Restart the PC.') -ForegroundColor Green
    if ($choice -match 'Update' -and -not (Test-Path "$services\UsoSvc")) {
        Write-Host (T "Bu ISO'da guncelleme arayan servis silinmis: Ayarlar guncelleme bulamaz, ama Store ve Windows bilesenleri kurulabilir." `
            'The service that looks for updates was deleted from this ISO: Settings finds no updates, but Store apps and Windows components can be installed.') -ForegroundColor Yellow
    }
}
[void](Read-Host (T 'Kapatmak icin Enter' 'Press Enter to close'))
