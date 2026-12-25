# Mods

The Mods tab lists what is installed in a build, with a switch for each.

## What it recognises

| Kind | Files | Loaded by |
|---|---|---|
| Mod loader | VISE (`xinput1_4.dll` with `vise_core.dll`) | the game, at start |
| VISE plugin | `.dll`, `.asi` in `plugins` | VISE |
| VISE script | `.luau` files in `scripts` | VISE |
| Native mod | `.dll`, `.asi` in `mods` | the build itself, if it has a mod loader |
| Asset pack | folders in `mods\stream` | VISE |

Settings files that share a mod's name belong to it and travel with it.

## On and off

Switching a mod off moves it to `mods-disabled` in the build's folder; switching it on moves it back. Switching VISE off stops everything it loads. Changes apply at the next start.

**While a game runs the tab is locked**, also when you started that game outside the launcher. Changing loaded files mid-game crashes it or corrupts files.

## Adding mods

**Add files…** or **Add folder…** with an unpacked mod. Archives have to be unpacked first. Files that would be replaced are copied to `mods-backup` with a date.

Mods are programs that run on your PC. Only add ones you trust. The launcher never downloads or enables a mod by itself.

## Copying mods to another build

**Copy to another build…**, pick the target, and each mod shows whether it fits:

- **Ready**: that build has a loader for it. The files go where that loader looks, which differs between builds.
- **VISE is copied along**: the mod needs VISE and the target has none, so it is added.
- **Not possible**, with the reason. For example, the target can't load `.dll` mods, or already uses another `xinput1_4.dll`.

The mods stay in the first build too. If the target already has settings for a mod, its own are kept.

"Ready" means the build can *load* the mod. Many mods depend on one game or build version, and only their authors know which. If the game crashes after a copy, switch the mods off and turn them on one at a time.

## Discord status

The [GTA VI Rich Presence](https://github.com/michaelpopi1/GTA-VI-Rich-Presence) mod shows what you are playing on your Discord profile. It needs two things:

1. `discord_rpc.luau` in the `scripts` folder of every build that should show it. The build needs VISE.
2. Its helper, once for all builds: unpack `gta6_rpc.exe`, `config.json` and `places.json` into `data\discord-rpc` beside `MistLauncher.exe`. With Python installed, `gta6_rpc.py` works instead of the exe. A helper installed by the mod's own `install.cmd` is found too.

**Play** then starts the helper, and it ends with the game. Switch the script off in the Mods tab to play that build without it. What is shown is set in the game: F4 > Extensions > Discord Rich Presence.

## Undo

Everything replaced is in `mods-backup\<date>` in the build's folder, in the same layout. Close the game and copy it back.
