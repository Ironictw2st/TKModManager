# The DLLs tab: the DLLs the manager injects into the game, and the script extender's features.

## Cards (left column)

dlls-se-name = Script extender
# Second line of the script extender's card. $version = the version that would be injected.
dlls-card-on = On · v{ $version }
dlls-card-off = Off for this profile · v{ $version }
dlls-card-not-installed = Not installed

## Script extender details

dlls-se-about = The all-in-one script extender for Three Kingdoms: engine crash fixes, AI improvements and tools that mods build on. Switch any of its features off below.
dlls-se-status-on = v{ $version } will be injected when this profile starts the game.
dlls-se-status-off = Off for this profile (v{ $version } is installed).
dlls-se-status-no-match = No installed version was made for your game build. Install the latest below.
dlls-se-status-none = Not installed yet. Install it below.
dlls-se-use = Use the script extender with this profile
dlls-se-versions = Versions
dlls-se-features = Features

## Features

dlls-se-target = Settings for
# $profile = name of the active profile
dlls-se-target-profile = This profile ({ $profile })
dlls-se-target-default = Every profile without its own settings
dlls-se-target-tip = A profile can have its own settings or follow the default ones.
dlls-se-use-default-tip = Untick to give this profile its own settings, starting from the default ones.
dlls-se-summary-uses-default = This profile follows the default settings. Untick "Use the default settings" to change them for this profile only.
dlls-se-summary-all-default = Everything is at the script extender's defaults. Changes are saved at once and used at the next launch.
# $keys = the names of the changed settings
dlls-se-summary-changed = Changed from the defaults: { $keys }. Changes are saved at once and used at the next launch.
# Added after the help text of settings that change the campaign itself.
dlls-se-must-match = In co-op both players need the same setting.
dlls-se-reset-question = Set every feature back to the script extender's defaults?
dlls-se-show-advanced = Show advanced features
dlls-se-show-advanced-tip = Performance tuning, sound, diagnostics and the main-menu text. Stays open while any of them is changed from its default.

## Cards: who made each DLL, and the second line of a card

dlls-se-author = By Ironic
dlls-coop-name = Three Kingdoms Coop
dlls-coop-author = By Thom-Ernst
dlls-coop-about = Play a campaign together with up to 4 players. Both of you need it, with the same version, and the same mods (Settings > Playing together checks that).
# Title of a DLL's install / update box.
dlls-install-updates = Install and updates
dlls-card-installed = Installed · v{ $version }
dlls-card-needs-repair = Needs a repair
dlls-card-steam-only = Steam only
# Second line of a card whose DLL would not work as this profile is set up.
dlls-card-needs-attention = Needs attention

## Three Kingdoms For All

dlls-tkfa-name = Three Kingdoms For All
dlls-tkfa-author = Based on Three Kingdoms Coop by Thom-Ernst
dlls-tkfa-about = All players take their campaign turn at the same time, for 2 to 4 players. Everyone needs the same files, the same mods in the same order and the same script extender version.
# $version = the DLL's version, $file = the pack's file name
dlls-tkfa-status-on = v{ $version } starts with this profile ({ $file }).
dlls-tkfa-status-off = Off for this profile. v{ $version } is installed ({ $file }).
dlls-tkfa-status-none = Its pack is not installed, so it cannot start. Subscribe to it on the Workshop and wait for Steam to download it.
dlls-tkfa-use = Use Three Kingdoms For All with this profile
dlls-tkfa-use-tip = Switches its pack on and moves it to the top of the mod list. The pack starts the DLL at the main menu.
dlls-tkfa-download = Download the DLL
dlls-tkfa-check = Check for a newer DLL
dlls-tkfa-downloaded = Downloaded. It is used the next time you press Play.
dlls-tkfa-newest = You already have the newest DLL.
dlls-tkfa-download-failed = The download did not finish.
err-tkfa-game-running = Close the game first: it is using the DLL.
err-tkfa-none = No download of the DLL was found on GitHub.
err-tkfa-sum = The downloaded DLL does not match its published hash. Nothing was changed; try again.
dlls-tkfa-folder = Show the DLL
dlls-tkfa-log = Show the start log
dlls-tkfa-log-tip = Written each time the game reaches the main menu. It says whether the DLL started.

## Three Kingdoms For All: why it would not work

tkfa-problem-dll-missing = Three Kingdoms For All's DLL is missing. Download it on the DLLs tab; without it turns are not simultaneous.
tkfa-problem-original = This is the original Three Kingdoms For All, which does not start from this manager. Use the Script Extender edition.
tkfa-problem-several = More than one edition of Three Kingdoms For All is on. Keep only one.
tkfa-problem-lobby-hidden = 190 Expanded's own lobby hides the one for 3 and 4 players. Use the 190 Expanded edition of Three Kingdoms For All and keep it above 190 Expanded in the mod list.
# $files = pack file names, comma separated
tkfa-problem-data-copies = The game's data folder has different copies of these Workshop mods, and the game loads those: { $files }. Move them out of the data folder, or you play with other files than your friends.
tkfa-problem-coop = Three Kingdoms Coop is on too. The two change the same parts of the game; use only one of them.
