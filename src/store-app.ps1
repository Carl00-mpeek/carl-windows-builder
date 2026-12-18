# Installs free Microsoft Store apps through the install service of Windows; the Store app is not needed.
# CarlUI Tools passes this script on standard input and reads the lines it writes:
#   start ID | percent ID N | done ID | none ID | error ID CODE MESSAGE | fail MESSAGE
# Keep this file ASCII: Windows PowerShell reads files without a BOM as ANSI.
param([string[]]$Ids)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
function Send($line) { [Console]::Out.WriteLine(($line -replace '\s+', ' ')) }

# The innermost exception has the real error code.
function Get-Cause($exception) {
    while ($exception.InnerException) { $exception = $exception.InnerException }
    $exception
}

function Wait-Operation($operation, [type]$result, $seconds) {
    $task = $script:asTask.MakeGenericMethod($result).Invoke($null, @($operation))
    if (-not $task.Wait($seconds * 1000)) { throw (New-Object TimeoutException) }
    $task.Result
}

function Install-App($manager, $id) {
    # Adds the free license to this PC. Some apps do not need it, so a failure here is not final.
    try { [void](Wait-Operation $manager.GetFreeDeviceEntitlementAsync($id, '', '') $script:entitlement 60) } catch { }

    # A failed item stays in the queue, and starting the same app again would return its old error.
    foreach ($old in @($manager.AppInstallItems)) {
        if ($old.ProductId -eq $id -and [string]$old.GetCurrentStatus().InstallState -in 'Error', 'Canceled') { $manager.Cancel($id) }
    }

    $options = New-Object Windows.ApplicationModel.Store.Preview.InstallControl.AppInstallOptions
    if ($manager.CanInstallForAllUsers) { $options.InstallForAllUsers = $true }
    $options.InstallInProgressToastNotificationMode = 'NoToast'
    $options.CompletedInstallToastNotificationMode = 'NoToast'
    $operation = $manager.StartProductInstallAsync($id, '', 'CarlUITools', '', $options)
    $items = @(Wait-Operation $operation $script:itemList 180)
    if ($items.Count -eq 0) { Send "none $id"; return }

    $restarted = @{}
    $end = (Get-Date).AddMinutes(30)
    while ($true) {
        $sum = 0
        $open = 0
        foreach ($item in $items) {
            $status = $item.GetCurrentStatus()
            $state = [string]$status.InstallState
            if ($state -eq 'Completed') { $sum += 100; continue }
            if ($state -in 'Error', 'Canceled') {
                if ($status.ErrorCode) { throw $status.ErrorCode }
                throw $state
            }
            $open++
            $sum += $status.PercentComplete
            if (($state -like 'Paused*' -or $state -eq 'ReadyToDownload') -and -not $restarted[$item.ProductId]) {
                $restarted[$item.ProductId] = $true
                $manager.Restart($item.ProductId)
            }
        }
        if ($open -eq 0) { Send "done $id"; return }
        if ((Get-Date) -gt $end) { throw (New-Object TimeoutException) }
        Send "percent $id $([int][Math]::Floor($sum / $items.Count))"
        Start-Sleep -Seconds 2
    }
}

# The install service needs Windows Update. Where cwb turned it off or locked it, it works only during the installation.
$enabled = @()
$lifted = @()
# Store downloads can come through this service. Once disabled, it can only be started after a restart.
# An app was installed while it was not running, so try anyway; ask for a restart only if that fails.
$restartHint = ''
$delivery = 'HKLM:\SYSTEM\CurrentControlSet\Services\DoSvc'
if ((Get-ItemProperty $delivery -ErrorAction SilentlyContinue).Start -eq 4) {
    try {
        Set-ItemProperty $delivery Start 2 -Type DWord
        $restartHint = if ((Get-UICulture).TwoLetterISOLanguageName -eq 'tr') {
            ' Store indirme servisi kapaliydi, acildi. Bilgisayari yeniden baslatip tekrar deneyin.'
        }
        else { ' The Store download service was off and is now on. Restart the PC and try again.' }
    }
    catch { }
}
$lock = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate'
try {
    foreach ($value in @($lock, 'DisableWindowsUpdateAccess'), @($lock, 'DoNotConnectToWindowsUpdateInternetLocations'), @("$lock\AU", 'UseWUServer')) {
        if ((Get-ItemProperty $value[0] -ErrorAction SilentlyContinue).($value[1]) -eq 1) {
            Set-ItemProperty $value[0] $value[1] 0 -Type DWord
            $lifted += , $value
        }
    }
    foreach ($name in 'wuauserv', 'UsoSvc') {
        $key = Get-ItemProperty "HKLM:\SYSTEM\CurrentControlSet\Services\$name" -ErrorAction SilentlyContinue
        if ($key -and $key.Start -eq 4) {
            $enabled += $name
            [void](sc.exe config $name start= demand)
        }
    }

    # A running service still has the old policy in memory.
    if ($lifted) { Restart-Service wuauserv, InstallService -Force -ErrorAction SilentlyContinue }

    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    $script:asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
        $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and
        $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    } | Select-Object -First 1
    [void][Windows.ApplicationModel.Store.Preview.InstallControl.AppInstallManager, Windows.ApplicationModel.Store.Preview, ContentType = WindowsRuntime]
    [void][Windows.ApplicationModel.Store.Preview.InstallControl.AppInstallOptions, Windows.ApplicationModel.Store.Preview, ContentType = WindowsRuntime]
    $itemType = [Windows.ApplicationModel.Store.Preview.InstallControl.AppInstallItem, Windows.ApplicationModel.Store.Preview, ContentType = WindowsRuntime]
    $script:entitlement = [Windows.ApplicationModel.Store.Preview.InstallControl.GetEntitlementResult, Windows.ApplicationModel.Store.Preview, ContentType = WindowsRuntime]
    # A [type]'...' string cast fails here with "Derived classes must provide an implementation".
    $script:itemList = [System.Collections.Generic.IReadOnlyList`1].MakeGenericType(@($itemType))
    $manager = New-Object Windows.ApplicationModel.Store.Preview.InstallControl.AppInstallManager

    foreach ($id in $Ids) {
        Send "start $id"
        try { Install-App $manager $id }
        catch {
            $cause = Get-Cause $_.Exception
            Send ('error {0} 0x{1:X8} {2}{3}' -f $id, $cause.HResult, $cause.Message, $restartHint)
        }
    }
}
catch { Send "fail $((Get-Cause $_.Exception).Message)" }
finally {
    foreach ($value in $lifted) { Set-ItemProperty $value[0] $value[1] 1 -Type DWord }
    # sc.exe does not wait; Stop-Service can hang here while a download is ending.
    if ($lifted) { [void](sc.exe stop wuauserv) }
    foreach ($name in $enabled) {
        [void](sc.exe config $name start= disabled)
        [void](sc.exe stop $name)
    }
}
