# Runs once, at the first sign-in to the new Windows. Started by autounattend.xml.
# The ISLC file on the desktop runs it again with -Islc to restore the ISLC settings.
# Keep this file ASCII: Windows PowerShell reads files without a BOM as ANSI.
param([switch]$PowerPlan, [switch]$Islc, [switch]$Cleanup, [switch]$PowerShell7, [switch]$Runtimes, [switch]$Drivers, [switch]$UpdateOff)

# CarlUI Tools runs this script without a file; there is no folder for the log then.
if ($PSScriptRoot) { Start-Transcript -Path (Join-Path $PSScriptRoot 'cwb-first-logon.log') -Force | Out-Null }

if ($PowerPlan) {
    $plan = 'c4a71f3e-5b0d-4e86-9a52-7d1e6f08b3c9'
    # Start from Balanced: unlike High performance, every PC has it.
    powercfg /duplicatescheme 381b4222-f694-41f0-9685-ff5bb260df2e $plan
    powercfg /changename $plan 'CarlUI - Performance' 'High performance while plugged in, balanced on battery.'

    # Subgroup, setting, value while plugged in. Settings a PC does not have are skipped by powercfg.
    $values = @'
fea3413e-7e05-4911-9a71-700331f1c294 245d8541-3943-4422-b025-13a784f679b7 1
0012ee47-9041-4b5d-9b77-535fba8b1442 0b2d69d7-a2a1-449c-9680-f91c70521c60 0
0012ee47-9041-4b5d-9b77-535fba8b1442 6738e2c4-e8a5-4a42-b16a-e040e769756e 0
0012ee47-9041-4b5d-9b77-535fba8b1442 dab60367-53fe-4fbc-825e-521d069d2456 0
0012ee47-9041-4b5d-9b77-535fba8b1442 dbc9e238-6de9-49e3-92cd-8c2b4946b472 0
0012ee47-9041-4b5d-9b77-535fba8b1442 fc95af4d-40e7-4b6d-835a-56d131dbc80e 0
238c9fa8-0aad-41ed-83f4-97be242c8f20 29f6c1db-86da-48c5-9fdb-f2b67b1f44da 0
238c9fa8-0aad-41ed-83f4-97be242c8f20 d4c1d4c8-d5cc-43d3-b83e-fc51215cb04d 0
2a737441-1930-4402-8d77-b2bebba308a3 d4e98f31-5ffe-4ce1-be31-1b38b384c009 0
501a4d13-42af-4429-9fd1-a8218c268e20 ee12f906-d277-404b-b6da-e5fa1a576df5 0
54533251-82be-4824-96c1-47b60b740d00 06cadf0e-64ed-448a-8927-ce7bf90eb35d 10
54533251-82be-4824-96c1-47b60b740d00 0cc5b647-c1df-4637-891a-dec35c318583 100
54533251-82be-4824-96c1-47b60b740d00 0cc5b647-c1df-4637-891a-dec35c318584 100
54533251-82be-4824-96c1-47b60b740d00 12a0ab44-fe28-4fa9-b3bd-4b64f44960a6 8
54533251-82be-4824-96c1-47b60b740d00 2ddd5a84-5a71-437e-912a-db0b8c788732 7
54533251-82be-4824-96c1-47b60b740d00 36687f9e-e3a5-4dbf-b1dc-15eb381c6863 0
54533251-82be-4824-96c1-47b60b740d00 36687f9e-e3a5-4dbf-b1dc-15eb381c6864 0
54533251-82be-4824-96c1-47b60b740d00 40fbefc7-2e9d-4d25-a185-0cfd8574bac6 1
54533251-82be-4824-96c1-47b60b740d00 45bcc044-d885-43e2-8605-ee0ec6e96b59 100
54533251-82be-4824-96c1-47b60b740d00 465e1f50-b610-473a-ab58-00d1077dc418 2
54533251-82be-4824-96c1-47b60b740d00 4d2b0152-7d5c-498b-88e2-34345392a2c5 15
54533251-82be-4824-96c1-47b60b740d00 893dee8e-2bef-41e0-89c6-b55d0929964c 100
54533251-82be-4824-96c1-47b60b740d00 893dee8e-2bef-41e0-89c6-b55d0929964d 100
54533251-82be-4824-96c1-47b60b740d00 943c8cb6-6f93-4227-ad87-e9a3feec08d1 60
54533251-82be-4824-96c1-47b60b740d00 dfd10d17-d5eb-45dd-877a-9a34ddd15c82 20
7516b95f-f776-4464-8c53-06167f40cc99 17aaa29b-8b43-4b94-aafe-35f64daaf1ee 885
7516b95f-f776-4464-8c53-06167f40cc99 3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e 0
'@
    foreach ($line in $values -split '\r?\n') {
        $sub, $setting, $value = $line -split ' '
        powercfg /setacvalueindex $plan $sub $setting $value
    }
    # The disk stays on while on battery too.
    powercfg /setdcvalueindex $plan 0012ee47-9041-4b5d-9b77-535fba8b1442 6738e2c4-e8a5-4a42-b16a-e040e769756e 0
    powercfg /setactive $plan
}

if ($Islc) {
    $dir = Join-Path $env:ProgramFiles 'ISLC'
    $exe = Join-Path $dir 'Intelligent standby list cleaner ISLC.exe'
    if (-not (Test-Path $exe)) {
        # Original installer from Wagnardsoft, run silently. /D must come last and unquoted.
        # Not -Wait: that would also wait for ISLC itself if the installer starts it.
        $setup = Start-Process (Join-Path $PSScriptRoot 'ISLC-setup.exe') -ArgumentList "/S /D=$dir" -PassThru
        [void]$setup.WaitForExit(120000)
    }
    # ISLC reads its settings at startup, so it must not be running now.
    Get-Process 'Intelligent standby list cleaner ISLC' -ErrorAction SilentlyContinue | Stop-Process -Force
}

if ($Islc -and (Test-Path $exe)) {
    # Clear the standby list when free memory drops below half of this PC's RAM.
    $ram = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory
    $free = [int][math]::Floor($ram / 1MB / 2)
    $config = @"
{
  "StandbyListValue": "1024",
  "FreeMemoryValue": "$free",
  "StartMinimized": true,
  "MinimizeOnClose": true,
  "AlwaysOnTop": false,
  "CustomTimer": true,
  "WantedResolution": 0.5,
  "PollingRateSTR": "1000",
  "ExclusionList": [],
  "DarkMode": true,
  "HotkeyEnabled": false,
  "HotkeyModifiers": 3,
  "HotkeyVKey": 80
}
"@
    [IO.File]::WriteAllText((Join-Path $dir 'config.json'), $config)

    # ISLC needs administrator rights; a task starts it at sign-in without a prompt.
    $action = New-ScheduledTaskAction -Execute $exe -Argument '-minimized' -WorkingDirectory $dir
    $trigger = New-ScheduledTaskTrigger -AtLogOn
    $users = New-ScheduledTaskPrincipal -GroupId 'S-1-5-32-545' -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -Priority 4
    Register-ScheduledTask -TaskName 'ISLC' -Action $action -Trigger $trigger -Principal $users -Settings $settings -Force
    Start-ScheduledTask -TaskName 'ISLC'
}

# A task that runs a script from this folder as SYSTEM, 30 seconds after Windows starts.
function Add-StartupTask($name, $arguments, $priority, $limit) {
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' `
        -Argument "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$PSScriptRoot\$arguments"
    $trigger = New-ScheduledTaskTrigger -AtStartup
    $trigger.Delay = 'PT30S'
    $system = New-ScheduledTaskPrincipal -UserId 'S-1-5-18' -LogonType ServiceAccount -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -ExecutionTimeLimit $limit -MultipleInstances IgnoreNew -Priority $priority
    Register-ScheduledTask -TaskName $name -Action $action -Trigger $trigger -Principal $system -Settings $settings -Force
}

if ($Cleanup) {
    # Priority 9: the lowest processor and disk priority.
    Add-StartupTask 'cwb-cleanup' 'cwb-cleanup.ps1"' 9 (New-TimeSpan -Minutes 10)
}

if ($PowerShell7) {
    $dir = Join-Path $env:ProgramFiles 'PowerShell\7'
    $exe = Join-Path $dir 'pwsh.exe'
    $zip = Join-Path $PSScriptRoot 'PowerShell-7.zip'
    if (-not (Test-Path $exe)) {
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory($zip, $dir)
    }
    if (Test-Path $exe) {
        Remove-Item $zip -Force -ErrorAction SilentlyContinue
        # Read the path without replacing %SystemRoot% and the like in it.
        $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Environment', $true)
        $path = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
        if (($path -split ';') -notcontains $dir) { $key.SetValue('Path', "$($path.TrimEnd(';'));$dir", 'ExpandString') }
        $key.Close()
        # These two also tell running programs about the new path.
        [Environment]::SetEnvironmentVariable('POWERSHELL_UPDATECHECK', 'Off', 'Machine')
        [Environment]::SetEnvironmentVariable('POWERSHELL_TELEMETRY_OPTOUT', '1', 'Machine')
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut("$env:ProgramData\Microsoft\Windows\Start Menu\Programs\PowerShell 7.lnk")
        $link.TargetPath = $exe
        $link.WorkingDirectory = '%HOMEDRIVE%%HOMEPATH%'
        $link.Save()
    }
}

if ($Runtimes) {
    $dir = Join-Path $PSScriptRoot 'runtimes'
    foreach ($year in '2005', '2008', '2010', '2012', '2013', '2022') {
        $switches = switch ($year) {
            { $_ -in '2005', '2008' } { '/q' }
            '2010' { '/q /norestart' }
            default { '/install /quiet /norestart' }
        }
        foreach ($cpu in 'x64', 'x86') {
            $setup = Join-Path $dir "vc$($year)_$cpu.exe"
            if (-not (Test-Path $setup)) { continue }
            $process = Start-Process $setup $switches -PassThru
            $code = if ($process.WaitForExit(300000)) { $process.ExitCode } else { 'timeout' }
            # 3010: installed, restart later. 1638: a newer one is already there.
            "Visual C++ $year $cpu : $code"
        }
    }
    $setup = Join-Path $dir 'directx.exe'
    if (Test-Path $setup) {
        $files = Join-Path $dir 'directx'
        [void](Start-Process $setup "/Q /T:`"$files`"" -PassThru).WaitForExit(300000)
        if (Test-Path "$files\DXSETUP.exe") {
            $process = Start-Process "$files\DXSETUP.exe" '/silent' -PassThru
            $code = if ($process.WaitForExit(300000)) { $process.ExitCode } else { 'timeout' }
            "DirectX : $code"
        }
    }
    Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
}

if ($Drivers) {
    # Sets the screens to their highest refresh rate once the drivers are in place. Needs the session of this user.
    $user = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' `
        -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$PSScriptRoot\cwb-refresh.ps1`""
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
    $trigger.Delay = 'PT20S'
    $person = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -ExecutionTimeLimit (New-TimeSpan -Minutes 10) -MultipleInstances IgnoreNew
    Register-ScheduledTask -TaskName 'cwb-refresh' -Action $action -Trigger $trigger -Principal $person -Settings $settings -Force

    Add-StartupTask 'cwb-drivers' 'cwb-drivers.ps1"' 7 (New-TimeSpan -Hours 3)
    Start-ScheduledTask -TaskName 'cwb-drivers'
}

if ($UpdateOff) {
    # Windows setup turns services back on to look for drivers and updates.
    # The Store installs apps through wuauserv, so that one stays available on demand.
    sc.exe config wuauserv start= demand
    # This one starts the searches for updates. It may have been deleted from the image.
    if (Get-Service UsoSvc -ErrorAction SilentlyContinue) { sc.exe config UsoSvc start= disabled }
}

if ($PSScriptRoot) { Stop-Transcript | Out-Null }
