# Changelog

The section for a tagged version becomes that release's notes, shown in the app's update prompt.

## [Unreleased]

## [0.7.8] - 2026-12-31

### Added
- **Send a profile to a friend as a file.** Actions > Export profile saves the mod list at once.
  Actions > Import profile adds it on the other PC with the same order and script extender
  settings, subscribes to the Workshop mods that are missing, and downloads Three Kingdoms For
  All's DLL when the list uses it. It asks once before doing any of that.

## [0.7.7] - 2026-12-31

### Fixed
- **Three Kingdoms For All: say when its pack is not installed.** With only the original edition
  installed, the DLLs tab said the DLL was missing even right after downloading it.

## [0.7.6] - 2026-12-31

### Added
- **Download Three Kingdoms For All's DLL here.** The DLLs tab downloads it, checks it against its
  published hash and keeps it in the manager's own folder. Nothing goes into the game folder, and
  the Workshop item only needs the pack. Every player should have the newest DLL.

## [0.7.5] - 2026-12-31

### Added
- **Three Kingdoms For All in the DLLs tab.** The simultaneous-turns mod has its own entry: whether
  its DLL is there, its version, and a switch for the profile that puts its pack first in the mod
  list. The manager warns before a launch in which it could not work, and when a different copy in
  the game's data folder would load in place of a Workshop mod your friends use.

## [0.7.4] - 2026-12-22

### Fixed
- **Catch Workshop rollbacks on unlisted mods.** Steam's public API says nothing about unlisted
  Workshop items, and Steam can install an older version of an item and rewrite all of its own
  records to match it. Such a mod looked up to date even after Force Update. The manager now
  reads the size and update time of unlisted items from their Workshop page, and compares the
  size of the files on disk with the published version for every Workshop mod. A mismatch shows
  as an update pending and is updated before launch.
- **Force Update fixes rollbacks.** When Steam finishes but the files on disk are still not the
  published version, the manager unsubscribes and subscribes to the item again so Steam
  downloads it from scratch, then checks again. If Steam still installs the old version, it
  says so instead of reporting success.

## [0.7.3] - 2026-12-20

### Fixed
- **Detect Workshop rollbacks.** Steam can download an older version of a mod and give the
  file today's date. The mod list and diagnostic report now flag an update whenever the
  installed and latest Steam manifest IDs differ, even if Steam says the item is current.
- **Check again before playing.** The manager checks for changes made while it was open.
  If you skip automatic updates, it warns you before starting with mismatched versions.
- **Verify Force Update.** After Steam finishes, the manager checks the installed manifest
  against the requested version. If it cannot confirm the update, it warns you before
  continuing a pending launch.

## [0.7.2] - 2026-12-20

### Fixed
- **Workshop update warnings.** The mod list and report now check the pack date and Steam
  manifest IDs before recommending an update. Conflicting records are marked for verification.
  Damaged and unfinished downloads still take priority.

### Added
- **More detail in mod reports.** Reports show exact pack sizes, modification dates, installed
  and latest manifest IDs, and cached SHA-256 hashes when available. The report asks Steam
  which items need an update or are queued or downloading. This can briefly show the game as
  running. If the game is already open or Steam is unavailable, the report uses local evidence
  and labels inferred updates as likely.

## [0.7.1] - 2026-11-29

### Fixed
- **Half-downloaded Workshop mods are caught and repaired.** Steam can leave a pack partly
  written (say 1.5 GB of 4.0 GB) while its records still name the old version, and the game
  crashes loading it. Such a mod looked up to date, because its file had a new date. The manager
  now checks each Workshop pack against its own index and each item folder against Steam's
  record, shows **Damaged download: Partial download: 1.5 GB of 4.0 GB is on disk**, and never
  starts the game with a cut-off pack. **Repair download** asks Steam to download it again, then
  resubscribes, and as a last resort (after asking) closes Steam, clears only that item's broken
  download, keeps a backup of Steam's Workshop record and waits for the full download. It checks
  the drive has room first. The mod report lists damaged downloads at the top.

## [0.7.0] - 2026-11-11

### Fixed
- **Questions no longer open behind the window.** A question asked after a wait, such as "Older
  copy in the data folder" after the Workshop check, could open behind the main window, so the
  app looked stuck on "Checking Workshop mods for updates…". Questions and messages now come up
  in front of the window, and the taskbar button flashes when another program is in front.
- **Saved mod reports say "UTC" in the file name**, since the time in it is UTC, not your clock.
- **Big crash dumps now reach the developers.** "Send report" used to drop a crash dump that
  zipped to more than 10 MB. It now packs the dump as 7z when that is smaller (about half the
  size) and, if it is still too big for one message, posts it in parts in the same thread (up to
  6). The report also carries a summary read from the dump on your PC (what crashed and where),
  so a crash can be looked at even without the dump.
- **"Send report" no longer sends an old crash dump as if it were the new crash.** The game does
  not write a dump for every crash (most battle crashes have none), and the report used to attach
  the newest dump on disk anyway. A dump is now sent only when it belongs to the latest crash
  (written next to the crash Windows recorded, or during the last launch); otherwise the post says
  the latest crash has no dump. The post also names where Windows saw the game crash, and the
  script extender's crash report (se_crash.txt) is attached when it was written since the last
  launch. Windows crash times in the report are now real UTC (they were local time marked "Z").
- **Plurals.** Counts such as "1 mods" or "1 versions published" now read correctly.
- **Restarting** (after an update or a language change) waits for the old copy to close
  instead of possibly handing over to it while it is still quitting.

### Added
- **First-time setup and a tour.** On its first start the manager walks you through finding the
  game, bringing in a mod list, installing the script extender and choosing update checks, then
  offers a one-minute tour of the window. The **?** button next to Settings runs either again.
  If you already use the manager, a bar at the top offers the tour once.
- **DLLs tab.** The script extender and Three Kingdoms Coop each get a card in a new tab, instead
  of boxes in Settings and a settings window. The script extender's card shows whether this
  profile uses it, its installed versions (install, update, pick a version) and all of its
  features grouped by what they affect: battles, campaign AI, characters and diplomacy, economy,
  multiplayer, stability (the rarely needed ones fold under "Show advanced features").
  Switching a feature on or off is saved at once and used at the next launch, for this profile
  or for every profile that follows the defaults. Features that change the campaign say so,
  because co-op partners need the same setting. The 15 features the script extender gained
  since 0.44 (battles on water fought on land, engine crash guards, AI siege assaults,
  campaign-AI nudges, mod audio and others) can now be switched here too.

### Changed
- **Conflicts in plain words.** The Conflicts tab now opens on one card per pair of mods
  ("B replaces 156 files from A"), marked "check" when game data or scripts are involved and
  "usually fine" for models, art and text, with what it means and how to swap the order. "Show
  files" lists that pair's files; "Show in mod list" selects both mods. The full file list is
  still under "All files".
- **Logs is now Troubleshooting.** It opens on what happened the last time the game ran (closed
  normally or crashed, script extender on or off, mods changed since the last clean run) with
  Send report right there. The raw log files fold away under "Log files (for modders)".
- **Settings in sections:** General, Game, Updates, Nexus Mods, Playing together and Advanced,
  each with a line on what it is for, instead of one long page.
- The right-hand column explains the page you are on when it is not the mod list.
- **Translations.** All text in the app can now be translated. Each language is one folder of
  plain-text files that anyone can edit (see TRANSLATING.md). When more than one language is
  available, the first start asks which to use, and Settings > General > Language changes it
  (after a restart). Text that a translation is missing shows in English. Translators can try
  their files in the installed app by putting them in `%APPDATA%\TKModManager\locales`.

## [0.6.8] - 2026-10-11

### Added
- **Co-op sync check shows the load order.** A new "Load order" column gives each pack's place on
  both sides ("you 3 / them 5"). When the order differs, only the packs that need to move are
  marked "moved", not every pack they skipped over.
- **Use their load order.** One click reorders the active profile to match your partner's export.
  Separators, disabled packs and packs only you have stay where they are.

## [0.6.7] - 2026-10-11

### Added
- **Co-op sync check compares the game build.** Profile exports now record which build of the
  game you have (store, version and the exe's build fingerprint). "Verify against an export"
  shows "Game build differs" when your game and your partner's are not the same build, for
  example one of you is on a Steam beta branch or has not updated yet. Those keep you out of
  each other's lobby even when every mod matches. Both players need 0.6.7 for this check.

### Fixed
- **Co-op sync check after pasting an export into Discord.** Discord turns the export's tabs
  into spaces, so every pack was listed as "not installed" and again as "only on your side",
  and the script extender and Coop settings were not compared. Pasted exports are now read
  correctly, pack names with spaces included.

## [0.6.6] - 2026-10-09

### Added
- **Three Kingdoms Coop support** (3-4 player campaigns, a separate mod by Thom-Ernst).
  Settings > Three Kingdoms Coop shows whether it is installed and active, and can install or
  update it: the manager downloads Coop's official Setup from GitHub, checks its SHA256, asks
  first and runs it. The manager checks for Coop updates at startup when Coop is installed.
  The launch panel warns when the tw3k_coop pack is enabled without Coop's DLL, when Steam has
  put the original amd_ags_x64.dll back, and when Coop's Debug build would clash with the script
  extender. Profile exports record the Coop version, and the co-op sync check compares it. Mod
  reports include it.

## [0.6.5] - 2026-09-26

### Added
- **Script extender settings per profile.** Every setting in `script_extender.cfg` can now be
  changed in the app: **Settings…** next to "Script extender" in the launch panel sets them for
  one profile, and Settings > Script extender sets the default for the rest. The settings are
  grouped into the ones every multiplayer player must match, local ones, and the main-menu text.
  **Edit as text…** opens the whole file for anything else.
- **Multiplayer: compare script extender settings.** A profile export now includes the settings
  that change the campaign. "Verify against an export" lists any that differ (they keep players
  out of each other's lobby), and importing an export offers to use your partner's.

### Fixed
- Saving the script extender's main-menu text no longer deletes every other line of
  `script_extender.cfg`. Your existing file becomes the default settings, hand edits included.

## [0.6.4] - 2026-09-26

### Fixed
- **No more Workshop downloads at every Play.** Before a launch the manager used to ask Steam to
  download every enabled Workshop mod, and Steam fetched them all again each time. It now checks
  the mods against Steam first and only updates the ones that really have a newer version. When
  everything is current, the game starts right away.
- **Likely fix for the game sometimes starting without DLC.** When an update ran, the game
  started the moment the update helper closed, while Steam still counted the helper as the
  running game. The launch now waits until Steam has let go (a few seconds at most), and most
  launches no longer run the helper at all.

### Changed
- **The script extender is loaded by a separate `tkmm-inject.exe`.** Windows Security can flag
  DLL injection as `Behavior:Win32/DefenseEvasion.A!ml`. The manager no longer does it itself, so
  a block only stops the script extender, never the manager. When that happens, the launch panel
  says so and explains how to allow the file.

## [0.6.3] - 2026-09-25

### Fixed
- **Crash reports flag out-of-date mods first.** A Workshop mod whose installed copy is older
  than the newest version on Steam is now always listed as out of date, with both dates.
  Before, an unlisted item (such as a test build) was only reported as "not public", which
  hid the real problem: a stale copy that Steam had not updated yet.
- Unlisted Workshop items are no longer described as unavailable to other players; unlisted
  items still download and update for everyone subscribed.

## [0.6.2] - 2026-09-25

### Added
- **Send report to Discord.** When the game crashes, the new **Send report** button (also in the
  profile menu) posts a crash report to the 190 Expanded Discord. You can say what you were
  doing, and the mod team gets everything needed to find the cause:
  - every loaded mod in load order, with its Workshop or Nexus page, the installed version
    against the newest one, and the file on disk;
  - warnings about common causes: Workshop items that are gone from Steam, pending updates,
    required items that are missing, movie packs, and duplicate copies of a pack;
  - the game's latest crash dump, Windows' crash record and the ends of the game's logs.
- **Create mod report** saves the same report as a text file on your Desktop, to send by hand.

## [0.6.1] - 2026-09-24

### Added
- **Workshop mods update before each launch.** Steam and CA's launcher bring Workshop mods up
  to date before starting the game, and now the manager does too: Play asks Steam for any
  pending updates of the enabled mods first, then starts the game. Pressing **Play without
  waiting** starts it straight away. Turn it off in Settings with "Update enabled Workshop mods
  through Steam before each launch".

### Changed
- **One copy per pack name.** The game loads packs by file name, so two copies of the same pack
  (a Workshop item and a Nexus install, or an old copy in data/) competed and the older one
  often won. Only the newest enabled copy is loaded now, switching one copy on switches the
  others off, and a newly installed pack takes the old copy's place in the load order. The mod
  details list the other copies and warn about ones in data/.
- A second download of the same archive (`MyMod (1).zip`, or `MyMod_v2.zip` with the same packs)
  is added as a new version of the installed mod instead of a second mod.

### Fixed
- **No more false "Update pending".** When Steam's Workshop manifest goes out of sync (a Steam
  client update can do this), a mod you already have the newest version of could keep the red
  dot, and Force update could not clear it. A pack downloaded after the newest version came out
  now counts as up to date.

## [0.6.0] - 2026-09-22

### Added
- **Install mods from Nexus Mods.** Add your Nexus API key in Settings > Nexus Mods and let the
  manager handle "Mod Manager Download" links: one click on a mod's Files tab installs it. Free
  and Premium accounts both work. Archives you downloaded yourself (.zip, .7z, .rar) install
  with **Actions > Install mod from archive…**. Nexus mods live in the manager's own folder and
  load from there; the game folder is never touched. If an archive ships alternative versions
  of the same pack in different folders, you pick which one you want.
- **Switch between versions of a Nexus mod.** Installing another file of a mod keeps the old one.
  Right-click the mod > **Version** switches between them, and the load order and on/off state
  stay as they were. **Delete this version…** removes one.
- **Nexus update check.** Installed Nexus mods get the red dot when the author uploads a newer
  file. It runs at startup (with the same cache age as Workshop data), or on demand with
  **Actions > Check Nexus mods for updates**.
- **Force a Workshop update.** **Force update from Steam** (right-click a Workshop mod, or the
  button on a mod with a pending update) makes Steam download the newest version now. **Actions >
  Force update pending Workshop mods** does it for every mod with the red dot.
- **Crash log.** If the manager ever closes because of an internal error, it writes
  `crash.log` in its data folder and shows it at the next start.

## [0.5.1] - 2026-09-20

### Changed
- **Unsubscribed mods disappear from the list.** A mod you unsubscribe from (or delete) no longer
  sits in the list as a struck-through "missing" row. Its place in the load order is still kept,
  so re-subscribing puts the mod back exactly where it was, still enabled - but it is out of the
  way until then. **Show missing** in the list toolbar brings the rows back when you want to see
  them, and **Remove missing** clears them out for good, from every profile.
- The list now **rescans when the window comes back to the front**, so subscribing or
  unsubscribing in Steam and switching back is enough; there is also a **Rescan** button in the
  list toolbar, next to Sort A-Z. Newly subscribed mods pick up their Workshop title straight
  away instead of showing the raw file name until the next restart.
- "N enabled", the number beside each profile and the counts in the list no longer include packs
  that are not installed. Those are skipped at launch, so the counts now say what will load.

### Fixed
- **Profiles could be lost.** Saving removed the old file before renaming the new one into place,
  which left a moment where a crash or power cut lost it entirely - and a profiles file that
  failed to load was then overwritten with an empty one. The save now replaces the file in a
  single step, and nothing is ever written over a file that could not be read.
- **The app could close itself while fetching Workshop details.** Reading a mod's "Required items"
  cut the page at a fixed length, which crashed on any page with an em dash, or a Chinese,
  Japanese or Cyrillic title near that point. Required items are also read more accurately now:
  links further down the page are no longer listed as requirements.
- A **movie pack from the Workshop loaded even when you turned it off**, if another pack from the
  same mod was on. Data-folder movie packs were already handled; Workshop ones now are too.
- The **script extender's log is read from the point of injection**, not from the top. A line from
  a previous session could report "Script extender active" when nothing had loaded, or keep
  reporting a build mismatch after the right version was installed.
- An **interrupted script-extender download** left a folder behind that was listed as an installed
  version and could be injected, even though the file was incomplete and never checked.
- Right-clicking a mod that is not installed no longer offers Enable/Disable, which used to mark
  an entry as on although it could never load.

## [0.5.0] - 2026-09-19

### Added
- **Epic and Game Pass copies.** The manager finds every copy of the game on the PC (Steam
  libraries, the Epic launcher's installs, `XboxGames`) and you pick which one to manage: a
  **Copy** box next to Play and the full list in Settings. Each copy keeps its **own profiles**,
  so Steam Workshop packs no longer show up as "missing" under Epic.
- Packs in the game's own `mods\` folder (where the Epic and Game Pass builds keep them) are
  listed and loaded, shown as `mods/`. The Workshop row is Steam-only and becomes "Mods folder"
  for the other stores.
- **Launching the Epic copy.** Epic will not let anything but its own launcher start the game, and
  CA's launcher passes its own mod list, so the profile is written to the game's
  `user.script.txt`, which the game reads on every start. The manager opens Epic, you press Play
  in CA's launcher, and it then injects as usual. The file is removed when the game exits, and if
  the app was closed mid-launch. If CA's launcher has mods of its own ticked, the manager says so
  before launching. The Epic build ignores a save passed on the command line, so "Load save" is
  refused there.
- **Mod list row size**: Compact, Normal or Large, in the list toolbar and in Settings. Normal is
  the new default and is taller than the old rows. Double-clicking a row enables or disables it.
- **Every published script-extender version** is listed by "All versions…", with its date and the
  game build it was made for. Installing an older one **pins** it, so it is injected instead of
  the newest match until you choose "Always use newest" (rollback). The installed list has the
  same buttons.
- Startup **update offers**: the app checks for app and script-extender updates as before, but now
  asks before installing anything, with **Install**, **Skip this version** and **Not now**.
  A skipped version is never offered again.
- **Pre-release channel for the app.** Pre-releases are only offered when Settings →
  Behaviour → "Include pre-releases" is picked; the stable channel stays on full releases.
- A DLL release can support several game builds through a `builds` list in its `manifest.json`
  (script extender 0.36.1 uses it for the identical Steam and Epic 1.7.2.0 builds).

### Fixed
- "Open folder" and "Show file in Explorer" opened Documents when the path contained a space.
- Nothing downloads or installs without asking first, app or DLL.

## [0.4.0] - 2026-09-18

### Changed
- **Native Qt app.** The window is now built with Qt Widgets from Rust instead of an embedded web
  page (HTML/CSS). Same layout: header over the mod list, details and launch controls on the
  right. The look follows the Windows light/dark setting, with the Windows 11 style where it is
  available and a neutral Fusion style on Windows 10.
- Groups are real tree rows: fold them with the arrow, tick the header to turn the whole group
  on or off, and drag a group to move all of its mods.
- The app now ships as a zip (`TKModManager-x64.zip`: the exe plus its Qt files) and updates in
  place from it.

### Removed
- The per-mod manual script-extender override. A mod needs the script extender only when its
  pack has `SE/script_extender.json`.

### Upgrading from 0.3.x
- 0.3.x looks for a single exe in the release and will say there is no update. Download
  `TKModManager-x64.zip` once, unpack it into a folder and start `TKModManager.exe`. Settings,
  profiles, notes and downloaded DLLs are kept (they live in `%APPDATA%\TKModManager`).

## [0.3.1] - 2026-09-18

### Changed
- Script-extender mods are now declared by one file in the pack, `SE/script_extender.json`
  (`author`, `minimum_version`, `maximum_version`, `notes`). The v0.3.0 marker file and the Lua
  scan are gone. The manual override in the details pane stays.
- The launch panel warns when the installed DLL is newer than a mod's `maximum_version`, as well
  as when it is older than `minimum_version`. The details pane shows the author and notes.

## [0.3.0] - 2026-09-18

### Added
- **Mod status at a glance**: a status dot next to every mod. Green = up to date, amber = last
  updated before the current game build, red = update pending (Steam has a newer version than the
  one installed, read from Steam's own Workshop manifest, so it works offline), grey = local file
  or no data. Filter and sort by status; the details pane explains each state.
- **Script extender requirement**: an "SE" chip on mods that need the script extender. Detected
  from a marker file (`script/tkmm/requires_script_extender`, optional `min_version=`) or from
  Lua that calls the `se.*` API; override per mod in the details pane. The chip turns red when
  this launch would not provide it.
- **Launch warnings**: the launch panel lists enabled mods whose script-extender need is unmet
  (turned off, no DLL for this game build, or DLL older than required) with a one-click fix.
- Setting for the "older than game patch" date (defaults to the game exe's build date).

### Changed
- New layout: tabs, profile and a Settings button above the mod list; mod details and the launch
  controls (Play, Script extender, Skip intro, Load save) share the right-hand column.
- Profile actions moved into a compact "..." menu; the filter toolbar wraps instead of scrolling.

## [0.2.0] - 2026-09-18

### Added
- **Extra mod folders**: register any folder (for example RPFM MyMods) in Settings; its packs
  are listed and loaded in place, nothing is copied into data/.
- **Groups**: separators in the load order head a group you can name, fold, enable or disable
  as a whole, and drag as a block. Sort A-Z and Enabled-to-top now work inside each group.
- **Logs tab**: live view of the script extender log, lua_mod_log.txt and the newest script /
  ironic logs, with a line filter.
- **Crash helper**: launches are recorded with their exit code; after an abnormal exit a
  Details view shows what changed since the last clean launch plus the last log lines.
- **Co-op sync check**: profile exports carry size and sha256 per pack; paste a partner's
  export to see which packs are missing, different, disabled or out of order.
- **Update tracking**: "updated" badges and filter for enabled mods changed since the profile
  was last played; a note on mods last updated before the current game build; one-click
  "Enable all" for required items.
- **Workshop collections**: import a collection link as a profile; items you lack are listed.
- **Script extender**: editor for script_extender.cfg (main-menu build text), optional
  auto-inject when the game was started outside the manager, a pre-release channel, and a
  guard that never injects into a game that already has the DLL loaded.
- **Shortcuts and tray**: `--profile "Name" --launch` / `--minimized`, a Shortcut button that
  puts a per-profile launcher on the desktop, single-instance handling, and an optional tray
  icon with Play and a profile menu.

### Fixed
- Confirmations did nothing (Sort A-Z, delete profile, remove DLL): the webview's built-in
  confirm/prompt are unreliable under Tauri, so the app now uses its own dialogs.
- Drag-and-drop helper nodes no longer sit inside the table element.

## [0.1.1] - 2026-09-18

### Fixed
- No more command prompt windows flashing on every action: the Steam registry lookup now runs
  hidden, and the detected game paths are cached instead of being re-detected per command
  (which also makes every action faster).

## [0.1.0] - 2026-09-17

### Added
- Mod list of every Workshop and `data/` pack for Total War: THREE KINGDOMS, including MOVIE
  packs, with search, filters, column sorting, tags, notes and hidden packs.
- Profiles: ordered enable lists with drag-and-drop / Alt+Up/Down reordering, multi-select,
  "Sort A→Z" and "Enabled to top"; duplicate, rename, delete; import the CA launcher's
  `used_mods.txt`; export / import a profile as text.
- Launch without the CA launcher: writes `tkmm_mods.txt` in the game folder and starts the exe
  directly (Workshop packs load in place; data/ movie packs are toggled with
  `exclude_pack_file`, nothing is renamed or moved).
- Script extender: keeps DLL versions under `%APPDATA%\TKModManager\dll`, matches them to the
  installed game build by PE fingerprint, downloads releases from GitHub (sha256 verified),
  injects after the main menu and reports the DLL's verification result.
- Workshop metadata (titles, dates, required items) from Steam, seeded from the CA launcher
  cache when offline; conflict view of files shared between enabled packs.
- Skip-intro option (generated options pack). Portable exe with in-app self-update.
