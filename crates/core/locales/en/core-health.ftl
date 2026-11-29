# Broken or unfinished Workshop downloads (a pack Steam only partly wrote).
# Sizes look like "1.5 GB".

status-broken = Damaged download
# $problem is one of the health-* lines below.
status-health-text = { $problem } Use "Repair download" to fix it.

health-truncated = Partial download: { $have } of { $need } is on disk.
# $reason is one of the health-reason-* lines.
health-not-a-pack = Damaged download: the file is not a valid pack ({ $reason }).
health-folder-small = Unfinished download: { $have } on disk, but Steam's record of this item is { $recorded }.
health-leftover = Unfinished download: Steam has { $size } of a newer version waiting in its download folder.

health-reason-empty = the file is empty
health-reason-zeroed = the file starts with zeros
health-reason-magic = it does not start like a pack
health-reason-index = its header is garbled

## "Repair download" (the steps TK Mod Manager takes; shown as the task line and in messages)

repair-stage-download = Repair (step 1 of 3): asking Steam to download { $count ->
    [one] the damaged item
   *[other] { $count } damaged items
} again…
repair-stage-resubscribe = Repair (step 2 of 3): subscribing again so Steam starts { $count ->
    [one] the download
   *[other] { $count } downloads
} from scratch…
repair-starting-steam = Repair: starting Steam…
repair-stage-close-steam = Repair (step 3 of 3): closing Steam…
repair-stage-delete = Repair (step 3 of 3): removing the damaged download…
repair-stage-start-steam = Repair (step 3 of 3): starting Steam…
repair-stage-redownload = Repair (step 3 of 3): Steam is downloading { $count ->
    [one] the item
   *[other] { $count } items
} again ({ $size })…
# $title is the mod's name; $step is one of the steam-step-* lines
repair-step-line = Repair: { $title }: { $step }
repair-still-broken = { $title }: { $reason }
repair-no-pack = Steam removed the pack and has not downloaded it again yet.
# $drive is like "D:"
repair-no-space = Not enough free space on { $drive } for Steam to download it again: { $free } free, about { $need } needed. Free up space on { $drive } and try again.
repair-odd-folder = The Workshop folder { $folder } is not laid out like Steam's, so TK Mod Manager will not delete anything in it.
repair-delete-failed = Could not remove { $path }: { $error }
repair-no-steam-exe = Steam's program file was not found (Steam may not be installed for this Windows user).
repair-close-steam-failed = Could not ask Steam to close: { $error }
repair-close-steam-timeout = Steam did not close within 90 seconds. Close it yourself (Steam menu > Exit) and try again.
repair-start-steam-failed = Could not start Steam: { $error }
repair-steam-not-back = Steam did not come back after the restart: { $error }. Start Steam and use "Repair download" again; Steam may already be downloading.
