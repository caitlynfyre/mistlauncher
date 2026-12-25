# Changelog

## 0.1.6

- **Edit address** (Overview > Updates): change where a build that came from a release download gets its updates, for a project that moved.
- **Add address** for a build with none, such as one added by hand: it then follows that project's release downloads. **Remove address** stops update checks for a build.
- Release downloads also work from sites that run Forgejo or Gitea. Their files are checked against the release's own `SHA256SUMS.txt`; without a checksum nothing is installed.
- Downloads show how far they are, continue after a broken connection, and aren't repeated when an update failed after downloading.

## 0.1.5

- **VODKA 0.9.0**: Play in Mist Launcher now starts VODKA exactly as its own Play does. When `vodka-launcher.exe` can give its start plan (0.9.0 and later), Mist Launcher uses it, so options that later VODKA versions add reach the game too. Otherwise it uses its own rules, now matched to 0.9.0: automatic recording threads, Rain Fix (on by default), no letterbox, automatic resolution from your display, and frame generation loaded only when your card needs it.
- **VODKA launch options** in the Game settings tab follow 0.9.0: all 24 resolutions, Rain Fix, No letterbox, PlayStation pad input, GPU crash diagnostics, turning off VODKA's mods folder, and 0 (Auto) recording threads. Options from a newer VODKA that Mist Launcher doesn't know yet are listed at the end, so you can still see and change them.
- **Game settings (settings.ini)** of a VODKA build list all 0.9.0 settings, also those an older VODKA never wrote into the file, such as Smooth frame pacing, 16x anisotropic filtering, Full-detail reflections and Texture sharpness. Picking a value adds the setting to the file with VODKA's own description.
- A VODKA build newer than Mist Launcher's lists gets a note saying so in the Game settings tab.

## 0.1.4

- **Discord status**: with the [GTA VI Rich Presence](https://github.com/michaelpopi1/GTA-VI-Rich-Presence) mod in a build, its helper now starts and ends with the game. See [docs/MODS.md](docs/MODS.md#discord-status).

## 0.1.3

- Fixed: after updating a build that came from a release download, the line under its name still showed the old version. Labels left wrong by earlier versions are corrected at the next start; a `BUILD.txt` you wrote yourself stays as it is.
- A build named after its version, like "Vodka 0.7.0", now follows updates and Roll back. Other names and all folder names stay.
- **Roll back** also takes out the files an update added, instead of leaving them among the old ones. They are kept in `update-backup`.
- Your save is backed up before an update in place. If that fails, nothing is updated.

## 0.1.2

- VODKA builds get their `series-s.cmd`, `series-x.cmd` and start script when they are installed or added, not at the first Play. Builds installed earlier get them at the next start of Mist Launcher. The files start the game without `vodka-launcher.exe`, also without Mist Launcher.
- Starting VODKA follows its 0.7.0 options: controller input, extra mods folder, native mods off, GPU crash details and TrueKeys support.
- Fixed: a newly installed build didn't get your newest save, neither at installation nor at its first Play, and started a new game instead.

## 0.1.1

- Adding or scanning builds now reads their old logs: play time, recent sessions and performance are filled in straight away. Libraries made with 0.1.0 get theirs at the next start.
- The console shows the end of a build's last log until you play.
- Settings > **Import play history** brings play time and sessions from another copy of the launcher.

To update from 0.1.0: Settings > **Launcher update** > **Check**.

## 0.1.0

First public release.

- Install builds from a GitHub release or compile them from source, with missing runtime files fetched from each build's own project.
- Start builds directly in Series S or Series X, including those with their own launcher (VODKA, DILIH).
- Update a build in place with a way back, or install the new version beside it.
- Newest save brought along automatically, with backups.
- Mods: on/off switches and copying between builds, locked while a game runs.
- Performance from the builds' own logs, Series S and Series X kept apart.
- Suggested settings and PC checks, known errors explained in the console, and reports for coding agents.

Unpack the zip to a folder you can write to and start `MistLauncher.exe`. No game files are included. The exe is not code-signed, so Windows may warn about it; compare the checksum or build it from source.
