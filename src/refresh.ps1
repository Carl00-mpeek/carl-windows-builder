# Sets every screen to its highest refresh rate once, then removes its task and itself.
# Runs in the session of the signed-in user: the driver task runs as SYSTEM and cannot change screens.
# Started by the driver task when that is done, and at sign-in if the PC had to restart first.
# Keep this file ASCII: Windows PowerShell reads files without a BOM as ANSI.
param([string]$TaskName = 'cwb-refresh')

$countFile = Join-Path $PSScriptRoot 'cwb-refresh.count'
$maxRuns = 3
$seconds = 20

function Write-Log($text) {
    Add-Content (Join-Path $PSScriptRoot 'cwb-refresh.log') ('{0:yyyy-MM-dd HH:mm:ss}  {1}' -f (Get-Date), $text)
}

function Complete-Work {
    Write-Log 'finished'
    Remove-Item $countFile, $PSCommandPath -Force -ErrorAction SilentlyContinue
    Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false -ErrorAction SilentlyContinue
}

# The driver task starts this one again when it is done.
if (Get-ScheduledTask -TaskName 'cwb-drivers' -ErrorAction SilentlyContinue) { exit }

$run = 1 + [int](Get-Content $countFile -ErrorAction SilentlyContinue | Select-Object -First 1)
Set-Content $countFile $run

function Stop-ForNow($text) {
    Write-Log "$text ($run of $maxRuns)"
    if ($run -ge $maxRuns) { Complete-Work }
    exit
}

# The plain Windows driver does not know the real refresh rates.
if (Get-CimInstance Win32_PnPEntity | Where-Object { $_.Service -eq 'BasicDisplay' -and $_.PNPDeviceID -like 'PCI\*' }) {
    Stop-ForNow 'the graphics driver is not in use yet'
}

Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
namespace Cwb {
    public static class Display {
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct Mode {
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string DeviceName;
            public short SpecVersion, DriverVersion, Size, DriverExtra;
            public int Fields, X, Y, Orientation, FixedOutput;
            public short Color, Duplex, YResolution, TTOption, Collate;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string FormName;
            public short LogPixels;
            public int Bits, Width, Height, Flags, Rate;
            public int IcmMethod, IcmIntent, MediaType, DitherType, Reserved1, Reserved2, PanningWidth, PanningHeight;
        }
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct Device {
            public int Size;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Name;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Text;
            public int State;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Id;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Key;
        }
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern bool EnumDisplayDevicesW(string name, int index, ref Device device, int flags);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern bool EnumDisplaySettingsW(string name, int index, ref Mode mode);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern int ChangeDisplaySettingsExW(string name, ref Mode mode, IntPtr window, int flags, IntPtr data);

        static bool Read(string name, int index, out Mode mode) {
            mode = new Mode();
            mode.Size = (short)Marshal.SizeOf(typeof(Mode));
            return EnumDisplaySettingsW(name, index, ref mode);
        }
        // Screens that are part of the desktop.
        public static string[] Screens() {
            var names = new List<string>();
            for (int i = 0; ; i++) {
                var device = new Device();
                device.Size = Marshal.SizeOf(typeof(Device));
                if (!EnumDisplayDevicesW(null, i, ref device, 0)) return names.ToArray();
                if ((device.State & 1) != 0) names.Add(device.Name);
            }
        }
        public static int Rate(string name) {
            Mode now;
            return Read(name, -1, out now) ? now.Rate : 0;
        }
        // Highest rate at the resolution in use, without interlaced modes.
        // Windows lists only what the screen reports.
        public static int Best(string name) {
            Mode now, mode;
            if (!Read(name, -1, out now)) return 0;
            int best = now.Rate;
            for (int i = 0; Read(name, i, out mode); i++)
                if (mode.Width == now.Width && mode.Height == now.Height && mode.Bits == now.Bits && (mode.Flags & 2) == 0)
                    best = Math.Max(best, mode.Rate);
            return best;
        }
        // Flags: 0 until the next restart, 1 also save, 2 only test. Result 0: done.
        public static int Set(string name, int rate, int flags) {
            Mode now;
            if (!Read(name, -1, out now)) return -1;
            now.Rate = rate;
            now.Fields |= 0x400000;
            return ChangeDisplaySettingsExW(name, ref now, IntPtr.Zero, flags, IntPtr.Zero);
        }
    }
}
'@

# 'keep', 'back' or, without an answer, 'timeout': the picture may be gone then.
function Read-Answer($rates) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $text = if ((Get-UICulture).TwoLetterISOLanguageName -eq 'tr') {
        'Ekran h\u0131z\u0131', 'Ekran\u0131n\u0131z en y\u00fcksek h\u0131z\u0131na al\u0131nd\u0131: {0}', 'G\u00f6r\u00fcnt\u00fc iyi mi? Yan\u0131t vermezseniz {0} saniye sonra eski h\u0131za d\u00f6n\u00fcl\u00fcr.', 'Bu h\u0131zda kals\u0131n', 'Eski h\u0131za d\u00f6n'
    }
    else {
        'Refresh rate', 'Your screen now runs at its highest refresh rate: {0}', 'Does the picture look right? Without an answer the old rate returns in {0} seconds.', 'Keep it', 'Go back'
    }
    $text = @($text | ForEach-Object { [regex]::Unescape($_) })

    $form = New-Object Windows.Forms.Form -Property @{
        Text = $text[0]; ClientSize = '440,150'; StartPosition = 'CenterScreen'; FormBorderStyle = 'FixedDialog'
        MaximizeBox = $false; MinimizeBox = $false; TopMost = $true; Font = New-Object Drawing.Font('Segoe UI', 10)
    }
    $label = New-Object Windows.Forms.Label -Property @{ Location = '16,14'; Size = '408,84' }
    $keep = New-Object Windows.Forms.Button -Property @{ Text = $text[3]; Location = '124,106'; Size = '146,32'; DialogResult = 'Yes'; TabStop = $false }
    $back = New-Object Windows.Forms.Button -Property @{ Text = $text[4]; Location = '278,106'; Size = '146,32'; DialogResult = 'No'; TabStop = $false }
    $form.Controls.AddRange(@($label, $keep, $back))
    $state = @{ Left = $seconds }
    $show = { $label.Text = ($text[1] -f ($rates -join ', ')) + "`r`n`r`n" + ($text[2] -f $state.Left) }
    & $show
    $timer = New-Object Windows.Forms.Timer -Property @{ Interval = 1000 }
    $timer.Add_Tick({ $state.Left--; if ($state.Left -le 0) { $form.DialogResult = 'Abort' } else { & $show } })
    # The buttons have no tab stop, so none is chosen in advance: a key pressed by chance must not count as an answer.
    $form.Add_Shown({ $form.Activate(); $timer.Start() })
    $result = $form.ShowDialog()
    $timer.Dispose()
    $form.Dispose()
    switch ($result) { 'Yes' { 'keep' } 'Abort' { 'timeout' } default { 'back' } }
}

$changed = @()
foreach ($name in [Cwb.Display]::Screens()) {
    $old = [Cwb.Display]::Rate($name)
    $best = [Cwb.Display]::Best($name)
    if ($best -le $old) { Write-Log "${name}: already at $old Hz"; continue }
    # Not saved yet: whatever happens now, a restart brings the old rate back.
    $code = [Cwb.Display]::Set($name, $best, 0)
    Write-Log "${name}: $old Hz to $best Hz, code $code"
    if ($code -eq 0) { $changed += [pscustomobject]@{ Name = $name; Old = $old; Best = $best } }
}
if (-not $changed) { Complete-Work; exit }

$answer = 'timeout'
try { $answer = Read-Answer @($changed | ForEach-Object { "$($_.Best) Hz" }) }
catch { Write-Log "error: $($_.Exception.Message)" }
foreach ($screen in $changed) {
    $code = if ($answer -eq 'keep') { [Cwb.Display]::Set($screen.Name, $screen.Best, 1) } else { [Cwb.Display]::Set($screen.Name, $screen.Old, 0) }
    Write-Log "$($screen.Name): $answer, code $code"
}
# Nobody was there to answer: ask again at the next sign-in.
if ($answer -eq 'timeout') { Stop-ForNow 'no answer, the old rate is back' }
Complete-Work
