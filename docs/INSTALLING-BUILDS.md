# Installing and updating builds

## A build you already have

**Add a build > Choose a build folder**, or **Scan a folder** to find every build inside one. You can also drop folders onto the window. The launcher finds the start scripts, log, saves and game folder, shows what it found, and adds nothing until you confirm. The folder stays where it is.

## A new build from a link

**Add a build > From a git link**, paste a GitHub repo or release page, press **Look up**.

### Download the release

The quick way; no tools needed. The launcher:

1. picks the zip for your graphics card (you can choose another),
2. checks it against the SHA-256 checksum GitHub lists for that file, and stops if it differs,
3. unpacks it into your builds folder,
4. fetches missing runtime files,
5. fills in the game folder if another build already has one,
6. copies your newest save over, if you left that on.

### Build from source

Needs Git, Rust, and Visual Studio Build Tools with C++ and a Windows SDK. The launcher clones the code to `<name>-src`, compiles it at low priority and packages it into `<name>`. Expect minutes of compiling and tens of GB of disk space.

- **larp and builds based on it** also need runtime files that are not in the source. They come from a larp build in your library or, if you have none, from the project's own release.
- **VODKA** is packaged like its release, then its own `get-runtimes.ps1` fetches the rest.
- **Darner** runs from its source folder; its own scripts fetch Direct3D 12 and the upscaler files.
- **Other Rust projects** are compiled with `cargo build --release` and added as they are.

You can close the window while it works; progress is in the console.

## Where builds go

Settings > **Folder for new builds**. Until you pick one, it is the folder next to your existing builds, or `builds` beside the launcher.

## Builds with their own launcher

VODKA and DILIH come with a launcher program. Mist Launcher starts the game part directly with the same options, so theirs never opens. Those options are in the Game settings tab. For VODKA 0.9.0 and later, Mist Launcher asks `vodka-launcher.exe` for its start plan without opening its window, so even options newer than Mist Launcher are passed to the game. Set `MIST_VODKA_OWN_RULES=1` to use Mist Launcher's own rules instead. VODKA builds also get a `series-s.cmd` and `series-x.cmd` in their folder that do the same by double-click.

Paid add-ons of the game are off by default. Turn them on only if you own them.

A build the launcher does not know is added as "Custom" and started through its own script or exe. To add proper support, see [AGENTS.md](../AGENTS.md#support-a-new-kind-of-build).

## Runtime files

The **Tune** tab lists files the launcher knows a build needs and can't find. **Get runtime files** downloads them from that build's own project or through its own script. They are not part of this repo, and files you already have are kept.

## Updating

The Update button appears when the project has something newer. You choose:

| | Update this build | Install as a new build |
|---|---|---|
| The old version | Replaced; **Roll back** (Overview > Updates) undoes it | Stays in the library at its version |
| Saves, settings, mods | Stay | Copied to the new build |
| Disk space | Little | As much as the build, plus the cache if you copy it |

The old build is then marked **Keep at this version** (pencil button > Properties), so update checks skip it. Switch that off to follow updates again.

Did the project move? **Edit address** (Overview > Updates) takes its new page, on GitHub or a site that runs Forgejo or Gitea. The launcher checks that it has a release first. Updates are programs that run on your PC, so only use an address you trust.

A build you added by hand can follow a project's releases too: **Add address** takes the project page, and the build counts as the release that matches its version. **Remove address** (under Edit address) stops all update checks for a build. Files kept by earlier updates stay in its `update-backup` folder.

If you have your own commits in a build's source, they are put back on top of the new code. If both changed the same lines, the update stops and nothing changes.

Roll back restores the program files that were replaced and moves the ones the update added to `update-backup`. Your saves are separate: an update in place backs them up first, and the backups are in the Saves tab.
