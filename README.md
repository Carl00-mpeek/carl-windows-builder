<img src="assets/logo.svg" width="96" alt="Carl Windows Builder logo">

# Carl Windows Builder (cwb)

**English** | [Türkçe](README.tr.md)

Builds a customized, bootable ISO from a stock Windows 10/11 ISO. Choose what stays
and what goes in a window, or use the command line. It is written in Rust, drives
the DISM tools that come with Windows, and does not change the original ISO.

> [!WARNING]
> **Try it in a virtual machine first.** The tests so far went well: ISOs made with cwb installed
> and worked in Windows 10 and Windows 11 virtual machines. No ISO has been installed on a real PC
> yet. Always install a new ISO in a virtual machine (VirtualBox or Hyper-V, for example) and
> check it before you put it on a real computer.

![The Apps page: two presets, then a switch for each app](assets/screenshot-en.png)

## Download

Get the latest version from the
[Releases page](https://github.com/Carl00-mpeek/carl-windows-builder/releases/latest):

| File | Use |
|---|---|
| `cwb-portable-x64.exe` | Single file, no installation |
| `cwb-portable-x64.zip` | Portable version with the catalogs, READMEs and license texts |

The files are not code-signed, so Windows SmartScreen may show a warning.

**Updates:** each time cwb opens, it checks GitHub once for a newer version. If there is one,
a bar at the top says so. Press **Update**: cwb downloads the new version, checks its SHA-256 hash
against GitHub, replaces its own files and opens again.

## What it does

- Removes apps and optional features you pick from a list, including the Microsoft Store and Xbox
- Keeps system apps Windows does not need from being installed. Only those on a fixed list can be
  chosen; the ones Windows needs are not offered
- Two presets: **CarlUI Recommend** and **CarlUI Performance**, see [Presets](#presets)
- Turns off telemetry, using the settings Microsoft documents
- Turns off Windows ads and suggestions, and keeps promoted icons such as WhatsApp, Adobe Express
  and LinkedIn out of the Windows 11 Start menu
- Turns off Bing web results in Start menu search
- Optionally turns off or removes Windows Update, Defender and OneDrive, and removes
  Edge. The **Recommended** button does not touch any of these; the two presets do
- Lists the Windows updates that fit the ISO, downloads the one you pick from Microsoft
  and adds it before anything else is changed
- Adds your own `.msu` / `.cab` updates from a folder
- Downloads the latest [CarlUI](https://github.com/Carl00-mpeek/CarlUI) and installs it at first
  sign-in. On by default; you can turn it off on the **Setup** page
- Adds the **CarlUI - Performance** power plan and turns it on at first sign-in
- Downloads ISLC from Wagnardsoft, installs it at first sign-in, runs it at startup and sets it
  up for the RAM of the PC
- Cleans old temporary files 30 seconds after each start of the new Windows, then exits
- Adds PowerShell 7 and the Visual C++ 2005-2022 and DirectX June 2010 runtimes, installed at first sign-in
- Finds missing drivers in the new Windows, see [Missing drivers](#missing-drivers)
- Puts files on the new desktop when they are needed, see [Files on the new desktop](#files-on-the-new-desktop)
- Installs **CarlUI Tools**, a settings app for the new Windows, see [CarlUI Tools](#carlui-tools)
- Sets up Windows automatically (`autounattend.xml`): edition, language, keyboard and region,
  local account, and optional skipping of the Windows 11 hardware check and the Microsoft
  account requirement
- Cleans up and recompresses the image
- Dry run: reports what would change without creating an ISO

Every catalog entry is checked by `src/guard.rs`. Actions known to break Windows are
left out, also in catalogs you add to the `catalogs/` folder yourself.

## Requirements

- Windows 10/11 x64 and administrator rights
- 30-40 GB of free space, not in a synced folder such as OneDrive
- A Windows 10 or 11 ISO
- Optional: "Deployment Tools" from the
  [Windows ADK](https://learn.microsoft.com/windows-hardware/get-started/adk-install).
  Install them on this PC, downloading the setup files alone is not enough.
  Their newer DISM can update Windows 11 24H2 and later

Nothing else has to be installed. [THIRD-PARTY.md](THIRD-PARTY.md) lists what you may
download separately, where it comes from and its license, and the libraries in `cwb.exe`.

## Usage

1. Open `cwb.exe` and allow administrator rights when asked.
2. On **Source**, choose the ISO, press **Read ISO** and pick the edition.
3. Optional: pick one of the updates found for the ISO and press **Download and add to
   ISO**. The updated ISO is saved next to the original and read again automatically.
4. On **Apps**, choose a [preset](#presets) if you like. Then turn items on and off on **Apps**,
   **System** and **Setup**.
5. On **Build**, check the summary of your choices. Press **Dry run** first, then
   **Build ISO**. The build starts after you accept the license terms of the third-party software it uses.

**Recommended order:** if you want to update the ISO, do step 3 first and make your other
changes on the updated ISO. This gives a cleaner result, because an update added later can
bring back apps and settings you removed.

The language (Türkçe / English) is at the bottom left. **Save profile** keeps your choices for
next time.

The new ISO is for your own use. It contains Windows and other third-party software, so do not
distribute it.

![The Setup page: language, keyboard and region, and CarlUI](assets/setup-en.png)

## Presets

Both are at the top of the **Apps** page. A preset is only a starting point: apply it, then
turn any item on or off.

| | CarlUI Recommend | CarlUI Performance |
|---|---|---|
| Apps in the list, including Edge, the Store and Xbox | Removed | Removed, except WordPad, Paint, Windows Media Player and PowerShell ISE |
| System apps in the list | Not installed, except face and fingerprint setup | Not installed, except face and fingerprint setup |
| Windows Update | Off | Off; the services and tasks that start updates are deleted |
| Defender | On | Off, with the Security Center |
| OneDrive | On | Off; its setup file is deleted |
| Telemetry, ads and suggestions | All items off | Off, except the Edge item (Edge is removed); the DiagTrack service, `CompatTelRunner.exe` and `DeviceCensus.exe` are deleted |
| SmartScreen, memory integrity, hibernation, search index, location, Xbox and rarely used services | Unchanged | Off; Windows Update is locked |
| Unneeded services such as DiagTrack, Update Orchestrator, Edge Update, Fax and Maps | Unchanged | Deleted; this cannot be undone |
| File extensions such as .exe | Hidden, as in Windows | Shown |
| Game, keyboard, taskbar and extra privacy settings | Only mouse acceleration off and GPU scheduling on | Applied |
| Services grouped in fewer processes, for less idle memory | Unchanged | On |
| CarlUI, latest release | Added | Added |
| CarlUI - Performance power plan and ISLC | Not added | Added |
| Startup cleanup, PowerShell 7, Visual C++ and DirectX, missing drivers | Not added | Added |

CarlUI, the performance options, programs and drivers are installed through the automatic setup options
(`autounattend.xml`), so the presets turn those on. The Windows language is one
that the ISO contains; the keyboard and region can be chosen separately. The Wi-Fi
and online account pages of Windows setup are hidden.

Without Windows Update the new Windows gets no security updates, and without Defender it has no
virus protection. The file on the desktop can turn both back on, but Windows Update in Settings
does not work again after the Update Orchestrator service has been deleted.

## Missing drivers

With the `drivers` option, the new Windows looks for devices without a driver after the first
sign-in, once it is online. An NVIDIA graphics card gets the latest driver from nvidia.com (about
1 GB) and the NVIDIA Control Panel from the Microsoft Store. Every other device is looked up by its
hardware ID in the Microsoft Update Catalog. Only files signed by NVIDIA or Microsoft are
installed. Devices that already have a driver are not touched. Windows Update stays off.

If a search, a download or the NVIDIA installer fails, the missing devices are tried again after 5,
10 and 15 minutes without a restart. What is still missing then is tried at the next start. When
nothing is missing any more, or after three starts, the task removes itself. The log is
`C:\Windows\Setup\Files\cwb-drivers.log`. If Windows has no driver for the network card, there is
no internet and nothing can be downloaded: install that driver yourself, the rest follows at the
next start.

Once the drivers are done, every screen is set once to the highest refresh rate (Hz) of the resolution
in use, and you are asked whether the picture looks right. Without an answer in 20 seconds the old
rate returns and it is tried again at the next sign-in, up to three times. Then the task and the script
delete themselves. Only the log stays: `C:\Windows\Setup\Files\cwb-refresh.log`.

## Files on the new desktop

| File | Added when | What it does |
|---|---|---|
| `Download a browser.bat` | Edge is removed | Downloads Firefox, Chrome, Brave, Opera, Opera GX or Vivaldi from its maker, checks the signature and starts the installer |
| `Turn on Update and Defender.bat` | Windows Update or Defender is turned off | Turns them back on |
| `Set up ISLC.bat` | ISLC is added | Restores the recommended ISLC settings for the RAM of the PC |
| `CarlUI Tools` | The Microsoft Store is removed, or you turn it on | See [CarlUI Tools](#carlui-tools) |

They use only tools that come with Windows; winget is not needed. No browser is included in the ISO.

## CarlUI Tools

A copy of `cwb.exe` that opens as a settings app and needs administrator rights. In the new Windows
it is installed in `C:\Program Files\CarlUI Tools`, has a shortcut on the desktop and in the Start
menu, and can be removed in Settings > Apps.

| Page | What it does |
|---|---|
| Memory integrity | Turns memory integrity (HVCI) on and off. Riot Vanguard may ask for it. Also shows Secure Boot, TPM and virtualization. A restart is needed |
| Performance | Game Mode, game recording, GPU scheduling, mouse acceleration, file extensions, transparency, background apps, fast startup and the CarlUI - Performance power plan. One button for the values recommended for games, one for the Windows defaults |
| Store apps | Searches the Microsoft Store and installs free apps without the Store: type a name or paste a Store link, then press Get. The Store itself can be found the same way |

When cwb turns Windows Update off, the `wuauserv` service stays available on demand, because the Store
installs apps through it. The service that starts update searches is turned off or deleted, and the
update address points to nowhere. In ISOs from older versions of cwb this service is fully off:
CarlUI Tools turns it on during the installation.

## Recommended ISLC settings

cwb sets these automatically. You can change them later in the ISLC window.

| Setting | Value |
|---|---|
| Standby list limit | 1024 MB |
| Free memory limit | Half of the RAM: about 4096 MB for 8 GB, 8192 MB for 16 GB, 16384 MB for 32 GB |
| Timer resolution | 0.5 ms |
| Polling rate | 1000 ms |

If you see stutter or games load slowly, lower the free memory limit, for example to 1024 MB.

## Command line

```powershell
cwb editions --iso C:\ISO\Win11.iso
cwb updates --iso C:\ISO\Win11.iso --index 1
cwb apps
cwb telemetry
cwb sample-config --out build.json
cwb build --config build.json --dry-run
cwb build --config build.json --accept-licenses
cwb cleanup
cwb tools
```

`--accept-licenses` means that you have read and accept the license terms of the third-party
software used, see [THIRD-PARTY.md](THIRD-PARTY.md). Without it only a dry run is possible.

A new build clears what an interrupted build left mounted in its working folder. `cwb cleanup`
does only that; add `--work-dir` if the folder is not `C:\cwb-work`. `cwb tools` opens CarlUI Tools
on this PC. Add `--lang en` or `--lang tr` to choose the output language.

### Configuration

`cwb sample-config` writes a `build.json` you can edit:

| Field | Meaning |
|---|---|
| `iso_in`, `out_iso` | Source ISO and new ISO |
| `work_dir` | Folder for the large temporary files |
| `edition_index` | Edition to build, see `cwb editions` |
| `keep_single_edition` | Keep only that edition, for a smaller ISO |
| `apps_preset`, `remove_apps` | `"recommended"`, `"carlui-recommend"` or `"carlui-performance"`, and/or single ids from `cwb apps` |
| `telemetry_preset`, `telemetry` | The same for `cwb telemetry`. `"carlui-performance"` also removes the items listed under `remove` in `catalogs/telemetry.json` |
| `purge` | Items to remove instead of only turning off, e.g. `"sys.defender"` |
| `latest_update` | Download and add the latest cumulative update |
| `update_kb` | With `latest_update`: add this update instead of the latest, e.g. `"KB5066791"` |
| `updates_dir` | Folder with your own `.msu` / `.cab` files |
| `carlui` | Download and add the latest CarlUI. Needs `unattend` |
| `carlui_setup` | Path to your own `CarlUI-Setup.exe`, used instead of downloading. Needs `unattend` |
| `power_plan` | Add the CarlUI - Performance power plan. Needs `unattend` |
| `islc` | Download and add ISLC. Needs `unattend` |
| `startup_cleanup` | Delete old temporary files 30 seconds after each start. Needs `unattend` |
| `powershell7` | Download and add PowerShell 7. Needs `unattend` |
| `runtimes` | Download and add Visual C++ 2005-2022 and DirectX June 2010. Needs `unattend` |
| `drivers` | Find and install missing drivers in the new Windows, then set the screens to their highest refresh rate. Needs `unattend` |
| `tools` | Install CarlUI Tools in the new Windows. Always added when the Store is removed |
| `cleanup_resetbase`, `recompress` | Image cleanup, and `"max"` or `"recovery"` compression |
| `unattend` | Options for `autounattend.xml` |

In `build.json` the presets cover apps and system items only; set `carlui`, `power_plan`, `islc`,
`startup_cleanup`, `powershell7`, `runtimes`, `drivers` and `unattend` yourself, with `unattend.locale` matching the ISO.
`unattend.region` (optional, such as `tr-TR`) sets a different keyboard and region.

## Limitations

- Full builds were checked with a Windows 10 22H2 ISO and a Windows 11 26H2 ISO. Windows 11
  was also installed from the new ISO in a virtual machine, with CarlUI Performance. It has not been
  installed on a real PC, and Windows 10 has not been installed at all. Always try the new ISO in a
  virtual machine first.
- That installation showed an old-looking File Explorer and an "Open with" window that did not open.
  0.5.2 fixes the cause, but Windows has not been installed again from an ISO made with 0.5.2 or later.
- CarlUI 1.5.7 does not start on a new Windows, because `VCRUNTIME140.dll` is missing there. Install the
  [Visual C++ Redistributable (x64)](https://aka.ms/vs/17/release/vc_redist.x64.exe) first, then CarlUI.
- With Windows Update off, Windows setup can still install a few updates and drivers while the PC
  is online. cwb turns the service that looks for updates off again at the first sign-in, but only if automatic setup
  (`autounattend.xml`) is on.
- `sfc` reports the installer files of removed apps in `Windows\InboxApps` as missing. This is expected.
- The files of system apps stay in `Windows\SystemApps`, because deleting them can break Windows
  updates. This saves almost no space, and a later update may install the apps again.
- CarlUI - Performance uses more electricity while plugged in. On battery it works like Balanced.
- Installing Store apps with CarlUI Tools has not been tested yet on a Windows without the Store,
  so the Store may not come back once it is removed. It uses the install service of Windows, which
  Microsoft reserves for its own apps and may change. Paid apps and desktop programs listed in the
  Store are not supported.
- The cwb and CarlUI Tools windows need OpenGL 2.0. On a new Windows, or in a virtual machine
  without 3D acceleration, install the graphics driver first.
- If a driver is not compatible with memory integrity, the device may stop working or Windows may
  not start. CarlUI Tools shows the command that turns it off from the recovery environment.
- FACEIT: since 14 October 2026 it asks for Windows 10 22H2 with Extended Security Updates (ESU).
  KB5066791, the newest Windows 10 update cwb adds, is older than that. Enroll the PC in ESU and
  leave Windows Update on, or use Windows 11. Both presets turn Windows Update off, so turn it back
  on after applying one. Updates may bring back telemetry and removed apps. See the
  [FACEIT requirements](https://support.faceit.com/hc/en-us/articles/23117181142556-Windows-Security-Requirements-FAQ).
- The update option stays on the same Windows version; it does not turn 10 into 11 or
  23H2 into 24H2. Windows 10 stops at KB5066791, its last update without an ESU
  subscription.
- Updating Windows 11 24H2 or later needs a current DISM, from Windows itself or the
  Windows ADK.

## Building from source

```powershell
cargo build --release
```

## License

cwb is released under the [MIT License](LICENSE). Third-party software has its own terms, see
[THIRD-PARTY.md](THIRD-PARTY.md).
