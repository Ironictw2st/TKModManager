# TK Mod Manager

A mod manager and launcher for **Total War: THREE KINGDOMS** that replaces the CA launcher:
profiles, real load-order control, movie packs, Workshop metadata, conflict detection, and
one-click injection of the [script extender](https://github.com/Ironictw2st/TK-ScriptExtender)
DLL. A native Windows app (Rust + Qt Widgets), portable and self-updating.

## Install

Download `TKModManager-x64.zip` from the latest
[release](https://github.com/Ironictw2st/TKModManager/releases/latest) or from
[Nexus Mods](https://www.nexusmods.com/totalwarthreekingdoms/mods/249), unpack it into any
folder and start `TKModManager.exe`. Updates install in place from the same zip.

## How it launches the game

The manager writes `tkmm_mods.txt` into the game folder and starts `Three_Kingdoms.exe`
directly with that file (Steam must be running). Workshop packs load from where Steam put them
via `add_working_directory`; nothing is copied into `data/`. Movie-type packs in `data/` that
you turn off are excluded with `exclude_pack_file`; files are never renamed or moved.

Script extender: enable it in the launch panel (right column). After the game reaches the main menu the DLL is
injected once; the DLL verifies the game build itself and the launch panel shows the result.
A DLL built for another game build is never injected. The injection itself is done by
`tkmm-inject.exe` next to the manager, which runs only for profiles that use the script extender.

### DLLs tab: script extender versions and features

The **DLLs** tab holds the script extender: whether the active profile uses it, its installed
versions (install, update, pin one) and its features, grouped by what they affect (battles,
campaign AI, characters and diplomacy, economy, multiplayer, stability, performance, interface
and sound, diagnostics, main-menu text). **Settings for** picks the active profile (its own
`script_extender.cfg`, or "Use the default settings") or the default for every profile without
its own. Changes are saved at once. **Edit as text…** shows the whole file, including keys from
a newer DLL that the manager doesn't know yet; those are kept. The file is written to
`%APPDATA%\TKModManager\dll\script_extender.cfg` before each launch. A `script_extender.cfg`
inside a DLL's own version folder overrides it, and the launch panel warns about that.

The multiplayer settings change the campaign, so they are part of the version lock in the
main-menu build text: players with different values can't see each other's lobbies. A profile
export carries them, **Verify against an export** lists any that differ, and **Import from text**
offers to use your partner's.

### Windows Security / antivirus

Loading a DLL into another program is also what malware does, so Windows Security may block
`tkmm-inject.exe` (for example as `Behavior:Win32/DefenseEvasion.A!ml`). This is a false positive.
The manager itself keeps working; only the script extender is not loaded, and the launch panel
says so. To allow it, open **Windows Security > Virus & threat protection > Protection history**,
pick the entry and choose **Allow on device** (or restore the file), or add the manager's folder
as an exclusion. False positives can be reported to Microsoft at
<https://www.microsoft.com/wdsi/filesubmission>.

## Three Kingdoms Coop (3-4 player campaigns)

[Three Kingdoms Coop](https://github.com/Thom-Ernst/ThreeKingdoms-Coop) by Thom-Ernst is a
separate mod for multiplayer campaigns with up to four players. It has two parts: a DLL that its
own Setup installs into the game folder (it replaces `amd_ags_x64.dll` with a forwarder and keeps
Steam's original as `amd_ags_x64_orig.dll`), and the `tw3k_coop` pack from the Workshop. The DLL
loads by itself every time the game starts, also when the manager starts it, and runs alongside
the script extender.

**Settings > Three Kingdoms Coop** shows whether it is installed and active. **Install…** /
**Update…** downloads Coop's official Setup from its GitHub release, checks it against the
release's `SHA256SUMS.txt`, asks you first, and then runs it (it asks for administrator rights).
The manager itself still writes nothing into the game folder except `tkmm_mods.txt`. Remove Coop
from Windows **Settings > Apps**. When Coop is installed, the manager checks for a newer Setup at
startup, after the app and DLL checks.

The launch panel warns when the `tw3k_coop` pack is enabled without the DLL, and when a Steam
update or file verification put the original `amd_ags_x64.dll` back (run Setup again). Coop only
works on the Steam version 1.7.2, so on Epic or Game Pass it stays inactive. Every player needs
the same Coop version: a profile export records it, and **Verify against an export** compares it.

Coop's Debug ("Developer Build") Setup hooks a function the script extender also uses. Script
extenders before the fix refuse to start with it; newer ones only turn off "one Delegate vote
counts for every human". Use the normal Setup to keep both.

## Mods from Nexus Mods

Paste your personal API key in **Settings > Nexus Mods** (the "Get my key…" button opens the
page), then click **Handle Mod Manager Download links**. The **Mod Manager Download** button on
a mod's Files tab then installs it in one click. A .zip, .7z or .rar you downloaded yourself
installs with **Actions > Install mod from archive…**.

Nexus mods are unpacked into `%APPDATA%\TKModManager\nexus` and load from there, just like
Workshop packs. Nothing is put into the game folder. Installing another file of the same mod keeps
both copies: right-click the mod and use **Version** to switch, and the load order stays the same.
The manager checks installed Nexus mods for newer files and marks them with the red dot.

## Forcing a Workshop update

Steam downloads Workshop updates whenever it gets round to it. Right-click a mod with a red dot
and pick **Force update from Steam**, or use **Actions > Force update pending Workshop mods**,
to download it now. This runs a short helper through Valve's `steam_api64.dll`, so for a few
seconds Steam shows you as playing Three Kingdoms.

Before each launch the manager checks the enabled Workshop mods against Steam and asks Steam
only for the ones with a newer version (setting: **Settings > Behaviour**). When nothing is out
of date, the game starts right away and Steam downloads nothing.

### Damaged or unfinished downloads

Steam sometimes leaves a Workshop pack half-written: 1.5 GB on disk for a 4 GB upload, while
its own records still name the old version. The game then crashes while loading the pack. The
manager checks every Workshop pack against its own index (a pack lists the size of every file
it holds, so a cut-off copy is plain to see) and each item folder against the size Steam
recorded. A cut-off pack gets a red **Damaged download** status ("Partial download: 1.5 GB of
4.0 GB is on disk."), and the manager will not start the game with it.

**Repair download** (in the details pane, the right-click menu, or offered when you press Play)
fixes it in steps, gentlest first:

1. It asks Steam to download the item again, at high priority, and follows the progress.
2. If the files are still not whole, it unsubscribes and subscribes again through Steam.
3. If that fails too, it shows exactly what it would do and asks first: close Steam, delete
   that item's folder and its partial download (nothing else), rename Steam's Workshop record
   (`appworkshop_779340.acf`, kept as a backup), start Steam again and wait for the full
   download.

Before any of this it checks the drive has room (about twice the item's size). The mod report
names damaged downloads at the top, with the sizes and what Steam says about the item.

## Mod status

Each mod has a status dot. Green means up to date. Amber means it was last updated before
the current game build, which is informational. Red means Steam (or Nexus Mods) has a newer
version than the installed one, or the download is damaged or unfinished. Grey means a local pack or no data. An **SE** chip marks mods that need the
script extender, and it turns red when the current launch would not provide it.

### Declaring that your mod needs the script extender

Ship this file inside your pack:

```
SE/script_extender.json
```

Its contents look like this:

```json
{
    "author": "Ironic",
    "minimum_version": 0.28,
    "maximum_version": 0.28,
    "notes": ""
}
```

A pack needs the script extender exactly when it contains this file. Every field is optional,
and a trailing comma is tolerated. Versions may be numbers or strings, such as `"0.28.1"`. They
compare as dotted versions, so `0.30` is newer than `0.28`. A maximum of `0.28` allows every
0.28.x release. The manager warns before launch when the installed DLL falls outside the range.
The game never loads the `SE/` folder, so the file is harmless.

## Translations

The app can be shown in other languages: pick one on first start or under Settings > Behaviour >
Language. Want to add or improve one? It's one folder of plain-text files; see
[TRANSLATING.md](TRANSLATING.md).

## Development

The workspace has two crates:

- `crates/core` (`tkmm_core`): everything except the window: pack scanning, profiles, groups,
  launch and injection, Workshop, updates. No GUI and no Qt needed; CI runs its tests.
- `crates/app` (`tkmm`): the Qt Widgets UI. It builds against Qt 6 (MSVC) from
  [KDE Craft](https://community.kde.org/Craft) in `C:\CraftRoot` and the ritual-generated Qt
  bindings from an RPFM checkout (the same setup RPFM uses), so it builds on a prepared Windows PC
  only.

```
cargo test -p tkmm_core                                                        # core tests
powershell -ExecutionPolicy Bypass -File scripts\build.ps1 [-Release] [-Run]   # the app
powershell -ExecutionPolicy Bypass -File scripts\release.ps1 [-Publish]        # release zip
```

To run a dev build, put `C:\CraftRoot\bin` on `PATH` and set
`QT_PLUGIN_PATH=C:\CraftRoot\plugins`.

Data lives in `%APPDATA%\TKModManager` (settings, profiles, tags/notes, Workshop cache,
DLL versions, generated options pack). See `RELEASING.md` for releases and the update channels.
