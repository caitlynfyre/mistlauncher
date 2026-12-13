# Troubleshooting

Using an agent? Point it at [the troubleshooting skill](../skills/mist-troubleshooting/SKILL.md) and paste the report from **… > Troubleshoot > Copy report for agent**.

## Quick checks

1. Read the last lines of the console. A known error is named there with its `MIST-E` code; find it below.
2. **Tune** tab: are runtime files missing?
3. **Mods** tab: switch everything off and try again.
4. **Game settings > History**: go back to settings that worked.
5. Started after an update? **Overview > Updates > Roll back**.

| Problem | Try |
|---|---|
| Nothing happens after Play, for minutes | The first start compiles shaders. The console shows it moving. |
| The launcher has no window | Look for it in the tray. If it isn't there, install [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/). |
| "Another build is running" but none is | End the leftover game process in Task Manager. |
| Mods can't be changed | A game is running, or a build is updating. |
| A save is gone | Saves > Backups > Restore. Nothing is overwritten without a backup. |
| No Update button | Overview > Updates > Check now. The build may be kept at its version (Properties). |
| Windows warns about the exe | Releases are not code-signed. Compare the checksum, or build from source. |

## Where to ask

A crash in the game belongs to that build's project: the launcher only starts it. Please keep this repo's issues for **major bugs in the launcher**, and include the report.

Crash dumps can contain personal data. Don't attach one to a public issue.

## Known errors

The launcher matches these against the exit code, the log and the crash list. A match is a strong hint, not proof.

<!-- errors:start -->

### MIST-E001: GPU device removed (0x887A0005)

The graphics driver reset while the game was using it. On NVIDIA cards the usual cause is the driver's default 512 MB shader heap filling up.

Recognised by exit code `0x887A0005`, `0x887a0005` in the log.

1. NVIDIA, larp: run `bin\larp.exe nv-profile --mb 2048` once as administrator (use 1024 on 8 to 10 GB cards).
2. NVIDIA, Clancy: run its `nvidia-shader-heap.cmd` once as administrator.
3. Use Series S, and lower `stream_budget` in Game settings.
4. AMD: use the build's AMD release, and delete the build's `cache` folder after a driver update.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E002: GPU device hung (0x887A0006)

The graphics card stopped answering in time.

Recognised by exit code `0x887A0006`, `0x887a0006` in the log.

1. Use Series S and lower `stream_budget`.
2. Undo any GPU overclock and update the driver.
3. For a bug report, start once with `LARP_D3D12_DRED=1` so the log names the command that hung.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E003: AMD driver crash while compiling shaders

The access violation is inside `amdxc64.dll`, AMD's shader compiler.

Recognised by `amdxc64.dll` in the log.

1. Install the build's AMD release instead of the normal one.
2. Delete the whole `cache` folder of that build afterwards: old shaders would crash the driver again.
3. Start with Series S.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E004: Missing game file: ttdb_graphics.ttpf

The game stops a few seconds after the title screen because `data\ttdb\graphics\ttdb_graphics.ttpf` (34,411,776 bytes) is not in the game folder.

Recognised by `+0x3e42541` in crashes.log.

1. Check that the file exists in your game folder with that exact size.
2. Copy your game folder again from your own complete copy.
3. Check that the game folder in Settings points at the complete copy.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E005: Output resolution not supported by this build

The game's interface pool check failed right after a resolution change.

Recognised by `+0x247af2d` in crashes.log.

1. Set `resolution` back to `default` in Game settings.
2. Update the build: newer ones support more sizes.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E006: Series S cannot run native (DLAA) upscaling

`upscaler_mode = native` is not supported in Series S mode.

Recognised by `+0x2219650` in crashes.log.

1. Set `upscaler_mode` to `quality` or `performance`, or use Series X.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E007: Game package could not be opened

`appdata0.rpf` is missing, renamed or damaged, or `game_scarlett_master.exe` is not beside the .rpf files.

Recognised by `+0x2237178` in crashes.log, `+0x2237320` in crashes.log.

1. Keep `game_scarlett_master.exe` in the same folder as `appdata0.rpf`.
2. Check for renamed copies such as `appdata0 (1).rpf`.
3. Point the game folder in Settings at that folder.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E008: Damaged game files

One or more .rpf files are cut short or filled with zeros, often after an interrupted copy.

Recognised by `+0x1ce6e13` in crashes.log, `+0x29defb1` in crashes.log.

1. Copy the .rpf files again from your own original backup and compare sizes.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E009: No usable audio output

The game could not set up the default playback device.

Recognised by `+0x4dcbc9d` in crashes.log.

1. Update the build: newer larp versions keep running without sound.
2. Windows Sound settings, your device, Spatial sound: choose Windows Sonic once, then Off.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E010: Game stopped itself after a 30 second freeze

The game's own watchdog ended it, usually during the first shader compile or a slow disk read.

Recognised by `+0x2215c35` in crashes.log, `+0x23cf683` in crashes.log.

1. Start it again: shaders compiled so far are kept.
2. Keep the build and the game on an SSD.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E011: Out of memory, or running on the wrong graphics card

The build stopped on purpose because it could not make a texture (`WaterTarget: no host copy`).

Recognised by exit code `0xC0000409`, `watertarget: no host copy` in the log.

1. Set Windows virtual memory (pagefile) to System managed, on an SSD with free space.
2. PCs with two graphics chips: use "Prefer the fast GPU" in the build's Tune tab.
3. On 8 GB cards use Series S with `stream_budget` 2000 to 2500.
4. Close browsers and wallpaper apps that use card memory.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E012: Graphics card not supported

The card has no DirectX ray tracing or no mesh shaders. GTX 10 and GTX 16 cards are in this group.

Recognised by exit code `78`, `host device: unsupported gpu` in the log, `mesh shader support mesh=false` in the log, `host gpu has no mesh shaders` in the log.

1. An RTX 20, RX 6000 or Arc card (or newer) is needed. No setting changes this.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E013: Replacement shaders missing

`shader-replace` is not beside the build's exe.

Recognised by `no replacement shaders` in the log.

1. Extract the whole release zip, not only the exe.
2. For a source build, update or build it again from Mist Launcher so the folder is copied.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E014: options.ini has a line this build does not accept

The launch script stopped on an unknown or invalid option.

Recognised by `options.ini: not an option` in the log.

1. Remove the line named in the message, or restore an earlier version from Game settings, History.
2. `frame_rate` accepts 30, 40 or 60 only.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E015: Windows refused the Direct3D 12 runtime

The exe asks for a D3D12 Agility SDK version that is not in its `D3D12` folder.

Recognised by `0x887e0003` in the log, `sdk version configuration of the host exe is invalid` in the log.

1. Use "Get runtime files" in the build's Tune tab.
2. Darner: update it, or run `Get-D3D12.cmd`.

[Source](https://github.com/tyr0nsur/Darner/blob/main/README.md)

### MIST-E016: Windows 10 Direct3D is too old for these shaders

Windows 10's own Direct3D 12 stops at shader model 6.5 and the game needs 6.6.

Recognised by `+0xb5a5f8` in crashes.log.

1. Use "Get runtime files" in the build's Tune tab, or run Darner's `Get-D3D12.cmd`.

[Source](https://github.com/tyr0nsur/Darner/blob/main/README.md)

### MIST-E017: Game stopped on an internal check (0x80000003)

The game hit one of its own assertions. The exact `+0x` address in `crashes.log` tells which.

Recognised by exit code `0x80000003`.

1. Look the `+0x` address up in the larp crash guide.
2. Check the game folder is complete.
3. Set `resolution` back to `default`.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E018: Access violation (0xC0000005)

The game or a file loaded into it read memory it should not.

Recognised by exit code `0xC0000005`.

1. Turn mods off in the Mods tab and start again. If that helps, turn them on one by one.
2. Delete the build's `cache` folder after a driver or build update.
3. Check that `crashes.log` does not name `amdxc64.dll` (that is MIST-E003).

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E019: Windows ran out of memory

Windows could not give the game more memory.

Recognised by exit code `0xC0000017`, exit code `0xC000012D`, `out of memory` in the log, `not enough memory resources` in the log, `paging file is too small` in the log.

1. Set virtual memory (pagefile) to System managed.
2. Close other programs, and use Series S.

[Source](https://github.com/larpcity/larp/blob/main/docs/troubleshooting-and-crashes.md)

### MIST-E020: A needed DLL is missing (0xC0000135)

Windows could not find a DLL the exe needs.

Recognised by exit code `0xC0000135`.

1. Use "Get runtime files" in the build's Tune tab.
2. Install the Microsoft Visual C++ 2015-2022 x64 runtime from Microsoft.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E021: Stack overflow or heap corruption

Memory inside the game process was damaged. Mods are a common cause.

Recognised by exit code `0xC00000FD`, exit code `0xC0000374`.

1. Turn mods off in the Mods tab and start again.
2. Undo CPU and RAM overclocks.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E101: No game folder set

The build does not know where your copy of the game is.

Recognised by `no game folder set` in the log, `no game-dir.txt` in the log.

1. Settings, "Game folder for every build": choose the folder with `game_scarlett_master.exe`.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E102: Game not found in the chosen folder

There is no `game_scarlett_master.exe` in the folder the build points at.

Recognised by `no game_scarlett_master.exe in` in the log.

1. Choose the folder that directly holds `game_scarlett_master.exe`.
2. If the drive letter changed, choose the folder again.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E103: The build's exe is missing

The main exe is not where it should be. Antivirus may have moved it to quarantine.

Recognised by `larp.exe is missing` in the log, `vodka.exe is missing` in the log, `darner.exe is missing` in the log, `clancy.exe is missing` in the log.

1. Check your antivirus quarantine.
2. Extract the release again, or build it again.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E110: git is not installed

Mist Launcher uses git to download and update sources.

Recognised by `git: program not found` in the log, `'git' is not recognized` in the log.

1. Install Git for Windows from git-scm.com, then restart Mist Launcher.
2. Or add the build from its release download, which needs no git.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E111: Rust is not installed

Building from source needs Rust (cargo).

Recognised by `'cargo' is not recognized` in the log.

1. Install Rust from rustup.rs, then restart Mist Launcher.
2. Or use the release download instead of building from source.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E112: Visual Studio Build Tools are missing

Rust cannot link the exe without Microsoft's C++ tools.

Recognised by `linker `link.exe` not found` in the log, `could not find `dxc` in the log, `dxc.exe not found` in the log.

1. Install Visual Studio Build Tools with "Desktop development with C++" and a Windows SDK.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E113: The disk is full

There is no space left for the build.

Recognised by `os error 112` in the log, `no space left on device` in the log, `not enough space on the disk` in the log.

1. Free at least 30 GB on that drive: a source build plus its cache is large.
2. Delete the `target` folder of sources you no longer build.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E114: Your own commits clash with the new code

The update stopped and your source was put back as it was.

Recognised by `clash with the new` in the log.

1. Open the source folder and rebase by hand, or ask your agent to do it.
2. Or install the update as a new build from a clean download.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E115: The source has uncommitted changes

Mist Launcher does not update over edits that are not committed.

Recognised by `has uncommitted changes` in the log.

1. Commit or stash them in the source folder, then update again.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

### MIST-E116: A download did not match its checksum

The file is damaged or was changed on the way. It was deleted and not used.

Recognised by `checksum mismatch` in the log, `not kept` in the log.

1. Try again. If it happens again, check the release page before using the file.

[Source](https://github.com/caitlynfyre/mistlauncher/blob/main/docs/TROUBLESHOOTING.md)

<!-- errors:end -->
