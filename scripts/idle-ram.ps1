# Shows how much memory Windows uses while idle and which programs use it. Changes nothing.
# Run it about one minute after startup, with nothing else open:
#   powershell -ExecutionPolicy Bypass -File scripts\idle-ram.ps1
# Keep this file ASCII: Windows PowerShell reads files without a BOM as ANSI.
$ErrorActionPreference = 'Stop'

$os = Get-CimInstance Win32_OperatingSystem
$up = (Get-Date) - $os.LastBootUpTime
$used = ($os.TotalVisibleMemorySize - $os.FreePhysicalMemory) / 1MB
$split = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control').SvcHostSplitThresholdInKB
# A DWORD above 0x7FFFFFFF is read as a negative number.
$grouped = $split -lt 0 -or $split -gt $os.TotalVisibleMemorySize
$all = Get-Process

'{0} {1}, up {2:n0} min' -f $os.Caption, $os.BuildNumber, $up.TotalMinutes
'In use          {0:n2} GB of {1:n1} GB' -f $used, ($os.TotalVisibleMemorySize / 1MB)
'Processes       {0} ({1} svchost, services grouped: {2})' -f $all.Count, @($all | Where-Object Name -eq 'svchost').Count, $grouped
''
'Largest programs (private memory):'
$all | Group-Object Name | ForEach-Object {
    [pscustomobject]@{
        Program = $_.Name
        Count   = $_.Count
        MB      = [math]::Round(($_.Group | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB)
    }
} | Sort-Object MB -Descending | Select-Object -First 20 | Format-Table -AutoSize
