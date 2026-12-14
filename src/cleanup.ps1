# Deletes old temporary files once and exits. A task starts it 30 seconds after Windows starts.
# Keep this file ASCII: Windows PowerShell reads files without a BOM as ANSI.

# Only files that were neither changed nor created in the last day: an installer may still need newer ones.
$limit = (Get-Date).AddDays(-1)
$script:files = 0
$script:bytes = 0

function Clear-Old([IO.DirectoryInfo]$folder) {
    try { $entries = @($folder.EnumerateFileSystemInfos()) } catch { return }
    foreach ($entry in $entries) {
        # A link leads to files outside this folder.
        if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
        try {
            $old = $entry.LastWriteTime -lt $limit -and $entry.CreationTime -lt $limit
            if ($entry -is [IO.DirectoryInfo]) {
                Clear-Old $entry
                # Without "recursive" only an empty folder is deleted.
                if ($old) { $entry.Delete($false) }
            }
            elseif ($old) {
                $size = $entry.Length
                if ($entry.IsReadOnly) { $entry.IsReadOnly = $false }
                $entry.Delete()
                $script:files++
                $script:bytes += $size
            }
        }
        catch { } # In use, or not empty.
    }
}

$folders = @("$env:SystemRoot\Temp", "$env:ProgramData\Microsoft\Windows\WER\ReportArchive", "$env:ProgramData\Microsoft\Windows\WER\ReportQueue")
# Windows Update may be using its downloads while it runs.
if ((Get-Service wuauserv -ErrorAction SilentlyContinue).Status -ne 'Running') { $folders += "$env:SystemRoot\SoftwareDistribution\Download" }
foreach ($user in (New-Object IO.DirectoryInfo (Split-Path $env:PUBLIC)).EnumerateDirectories()) {
    if (-not ($user.Attributes -band [IO.FileAttributes]::ReparsePoint)) { $folders += "$($user.FullName)\AppData\Local\Temp" }
}
foreach ($path in $folders) {
    $folder = New-Object IO.DirectoryInfo $path
    if ($folder.Exists -and -not ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) { Clear-Old $folder }
}

# The last result only, so that the log does not grow.
"{0:yyyy-MM-dd HH:mm}  {1} files, {2:N0} MB" -f (Get-Date), $script:files, ($script:bytes / 1MB) |
    Set-Content (Join-Path $PSScriptRoot 'cwb-cleanup.log')
