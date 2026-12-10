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

# The install service needs Windows Update. Where cwb turned it off, it runs only during the installation.
$enabled = @()
try {
    foreach ($name in 'wuauserv', 'UsoSvc') {
        $key = Get-ItemProperty "HKLM:\SYSTEM\CurrentControlSet\Services\$name" -ErrorAction SilentlyContinue
        if ($key -and $key.Start -eq 4) {
            $enabled += $name
            [void](sc.exe config $name start= demand)
        }
    }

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
            Send ('error {0} 0x{1:X8} {2}' -f $id, $cause.HResult, $cause.Message)
        }
    }
}
catch { Send "fail $((Get-Cause $_.Exception).Message)" }
finally {
    foreach ($name in $enabled) {
        [void](sc.exe config $name start= disabled)
        [void](sc.exe stop $name)
    }
}
