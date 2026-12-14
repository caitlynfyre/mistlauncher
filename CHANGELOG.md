# Changelog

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
