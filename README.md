<img src="assets/logo.svg" width="96" alt="Carl Windows Builder logo">

# Carl Windows Builder (cwb)

**English** | [Türkçe](README.tr.md)

Builds a customized, bootable ISO from a stock Windows 10/11 ISO. Choose what stays
and what goes in a window, or use the command line. It is written in Rust, drives
the DISM tools that come with Windows, and does not change the original ISO.

![The Apps page, with a switch for each app](assets/screenshot-en.png)

## Download

Get the latest version from the
[Releases page](https://github.com/Carl00-mpeek/carl-windows-builder/releases/latest):

| File | Use |
|---|---|
| `cwb-setup-x64.exe` | Installer |
| `cwb-portable-x64.exe` | Single file, no installation |
| `cwb-portable-x64.zip` | Portable version with the catalogs, READMEs and license texts |

The files are not code-signed, so Windows SmartScreen may show a warning.

## What it does

- Removes apps and optional features you pick from a list
- Turns off telemetry, using the settings Microsoft documents
- Optionally turns off or removes Windows Update, Defender and OneDrive, and removes
  Edge. The recommended selection does not touch any of these
- Lists the Windows updates that fit the ISO, downloads the one you pick from Microsoft
  and adds it before anything else is changed
- Adds your own `.msu` / `.cab` updates from a folder
- Adds CarlUI and installs it at first sign-in
- Adds the **CarlUI - Performance** power plan and turns it on at first sign-in
- Downloads ISLC from Wagnardsoft, installs it at first sign-in, runs it at startup and sets it
  up for the RAM of the PC
- Writes `autounattend.xml`: edition, language, local account, and optional skipping
  of the Windows 11 hardware check and the Microsoft account requirement
- Cleans up and recompresses the image
- Dry run: reports what would change without creating an ISO

Every catalog entry is checked by `src/guard.rs`. Actions known to break Windows are
left out, also in catalogs you add to the `catalogs/` folder yourself.

## Requirements

- Windows 10/11 x64 and administrator rights
- 30-40 GB of free space, not in a synced folder such as OneDrive
- A Windows 10 or 11 ISO
- Recommended: "Deployment Tools" from the
  [Windows ADK](https://learn.microsoft.com/windows-hardware/get-started/adk-install).
  Without them the new ISO boots on UEFI only

Nothing else has to be installed. [THIRD-PARTY.md](THIRD-PARTY.md) lists what you may
download separately, where it comes from and its license, and the libraries in `cwb.exe`.

## Usage

1. Open `cwb.exe` and allow administrator rights when asked.
2. On **Source**, choose the ISO, press **Read ISO** and pick the edition.
3. Optional: pick one of the updates found for the ISO and press **Download and add to
   ISO**. The updated ISO is saved next to the original and read again automatically.
4. On **Apps**, **System** and **Setup**, turn items on and off.
5. On **Build**, press **Dry run** first, then **Build ISO**. The build starts after
   you accept the license terms of the third-party software it uses.

**Recommended order:** if you want to update the ISO, do step 3 first and make your other
changes on the updated ISO. This gives a cleaner result, because an update added later can
bring back apps and settings you removed.

The language (Türkçe / English) is at the bottom left.

On the command line:

```powershell
cwb editions --iso C:\ISO\Win11.iso
cwb updates --iso C:\ISO\Win11.iso --index 1
cwb apps
cwb telemetry
cwb sample-config --out build.json
cwb build --config build.json --dry-run
cwb build --config build.json --accept-licenses
cwb cleanup
```

`--accept-licenses` means that you have read and accept the license terms of the third-party
software used, see [THIRD-PARTY.md](THIRD-PARTY.md). Without it only a dry run is possible.

`cwb cleanup` clears mounts left behind by an interrupted build. Add `--lang en` or
`--lang tr` to choose the output language.

## Configuration

`cwb sample-config` writes a `build.json` you can edit:

| Field | Meaning |
|---|---|
| `iso_in`, `out_iso` | Source ISO and new ISO |
| `work_dir` | Folder for the large temporary files |
| `edition_index` | Edition to build, see `cwb editions` |
| `keep_single_edition` | Keep only that edition, for a smaller ISO |
| `apps_preset`, `remove_apps` | `"recommended"` and/or single ids from `cwb apps` |
| `telemetry_preset`, `telemetry` | The same for `cwb telemetry` |
| `purge` | Items to remove instead of only turning off, e.g. `"sys.defender"` |
| `latest_update` | Download and add the latest cumulative update |
| `update_kb` | With `latest_update`: add this update instead of the latest, e.g. `"KB5066791"` |
| `updates_dir` | Folder with your own `.msu` / `.cab` files |
| `carlui_setup` | Path to `CarlUI-Setup.exe` |
| `power_plan` | Add the CarlUI - Performance power plan. Needs `unattend` |
| `islc` | Download and add ISLC. Needs `unattend` |
| `cleanup_resetbase`, `recompress` | Image cleanup, and `"max"` or `"recovery"` compression |
| `unattend` | Options for `autounattend.xml` |

### Recommended ISLC settings

cwb sets these automatically. You can change them later in the ISLC window.

| Setting | Value |
|---|---|
| Standby list limit | 1024 MB |
| Free memory limit | Half of the RAM: about 4096 MB for 8 GB, 8192 MB for 16 GB, 16384 MB for 32 GB |
| Timer resolution | 0.5 ms |
| Polling rate | 1000 ms |

If you see stutter or games load slowly, lower the free memory limit, for example to 1024 MB.

## Limitations

- A full build with a real ISO has not been verified yet. Always try the new ISO in
  a virtual machine first.
- CarlUI - Performance uses more electricity while plugged in. On battery it works like Balanced.
- The update option stays on the same Windows version; it does not turn 10 into 11 or
  23H2 into 24H2. Windows 10 stops at KB5066791, its last update without an ESU
  subscription.
- Updating Windows 11 24H2 or later needs a current DISM, from Windows itself or the
  Windows ADK.

## Building from source

```powershell
cargo build --release
```
