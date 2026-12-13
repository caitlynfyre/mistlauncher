<p align="center"><img src="docs/images/icon.png" width="96" alt="Mist Launcher icon"></p>

<h1 align="center">Mist Launcher</h1>

<p align="center">An open source S t e a m inspired launcher that can automatically build, update and launch XBOX compatibility layers on Windows with agent compatible workflow (agent assisted launcher)</p>

<p align="center"><b>Windows 10 and 11</b> · <a href="https://github.com/caitlynfyre/mistlauncher/releases/latest"><b>Download the zip</b></a> · <a href="docs/TROUBLESHOOTING.md">Troubleshooting</a> · <a href="AGENTS.md">For agents</a></p>

> [!IMPORTANT]
> **Read this first.** Mist Launcher is open sourced and agent-prioritised: it is made so that you, with a coding agent such as Claude Code or Codex, can fix and change things yourself.
> Please do not send issues to the repo owner unless it is a major bug. Start with [Troubleshooting](docs/TROUBLESHOOTING.md), or point your agent at [AGENTS.md](AGENTS.md).
> Adjust it however you like and add your own flair.

![The library](docs/images/library.png)

## Contents

- [What it does](#what-it-does)
- [What you need](#what-you-need)
- [Install](#install)
- [First steps](#first-steps)
- [The tabs](#the-tabs)
- [When something breaks](#when-something-breaks)
- [Use it with an agent](#use-it-with-an-agent)
- [Build it from source](#build-it-from-source)
- [Make it yours](#make-it-yours)
- [Disclaimer](#disclaimer)

## What it does

A **build** is one version of a compatibility layer in its own folder. You may have several, each with its own scripts, settings, saves and logs. Mist Launcher puts them in one library.

| | |
|---|---|
| **Install** | Paste a GitHub link. It downloads the project's release, or clones and compiles the source. |
| **Runtime files** | Fetches what a build needs beside its exe (Direct3D 12, DLSS, frame generation, FSR and so on) from that build's own project. |
| **Play** | One button, Series S or Series X. Builds with their own launcher (VODKA, DILIH) start directly, without opening it. |
| **Update** | Update over the build with a way back, or install the new version beside the old one. |
| **Saves** | Brings your newest save to whichever build you start, with a backup before every overwrite. |
| **Mods** | On/off switches, and copying mods from one build to another. Locked while a game runs. |
| **Performance** | Frame rate, 1% lows and stutters from the builds' own logs, with Series S and Series X kept apart. |
| **Tune** | Settings the build's own project suggests for your graphics card, with a link to where they come from. |
| **Troubleshoot** | Names known errors in the console with their fix, and writes a report for your agent. |

It knows larp, VODKA, DILIH, Clancy, Gimzzy and Darner. Other folders with `.cmd`, `.bat` or `.exe` starters can be added too, with fewer features.

## What you need

- Windows 10 or 11, 64-bit. Development happens on Windows 10; reports from Windows 11 are welcome.
- [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), which most Windows 10 and 11 PCs already have.
- Your own game files. None are included, and nothing here helps you get them.
- Only to compile builds from source: [Git](https://git-scm.com), [Rust](https://rustup.rs), and Visual Studio Build Tools with "Desktop development with C++" and a Windows SDK.

## Install

No building needed:

1. Download `MistLauncher-…-win64.zip` from the [latest release](https://github.com/caitlynfyre/mistlauncher/releases/latest) (under Assets, not "Source code").
2. Unpack it to a folder you can write to, such as `D:\MistLauncher`. Avoid `Program Files`.
3. Start `MistLauncher.exe`.

The release is not code-signed, so Windows SmartScreen may warn about it. Each release lists a SHA-256 checksum you can compare, or you can [build it yourself](#build-it-from-source).

Everything the launcher stores is in the `data` folder beside the exe. To remove it, delete the folder; your builds are not touched.

**Updating the launcher:** Settings > Mist Launcher > Check. It only checks and installs when you press the button.

## First steps

1. Press **Add a build**.
   - **Choose a build folder** or **Scan a folder** for builds you already have.
   - **From a git link** for a new one. [Installing builds](docs/INSTALLING-BUILDS.md) explains the choices.
2. Set the game folder once: Settings > **Game folder for every build**. It is the folder that holds `game_scarlett_master.exe`.
3. Pick **Series S** (lighter) or **Series X** (full fidelity) and press **Play**.

Builds you have already played bring their play time and performance from their logs. Coming from another copy of the launcher? Settings > **Import play history** takes its sessions too.

The first start of a build compiles shaders and can take a long time. Later starts are much shorter.

![Adding a build from a link](docs/images/add-build.png)

> [!WARNING]
> Installing a build runs that project's program, and compiling it runs its build scripts, on your PC. Only add projects you trust.

## The tabs

**Overview.** The last run's frame rate against the run before it in the same mode, recent sessions, folders, and where updates come from.

**Game settings.** The build's own ini files as a form. Each save keeps the version before it under History.

![Game settings](docs/images/game-settings.png)

**Mods.** Switch mods on and off, add new ones, or copy them to another build. [How mods work](docs/MODS.md).

![Mods](docs/images/mods.png)

**Tune.** Suggested settings, missing runtime files and checks of your PC. Nothing changes until you press Apply.

![Tune](docs/images/tune.png)

**Saves** (in the sidebar). Every save folder, which is newest, and all backups. [How saves work](docs/SAVES.md).

![Saves](docs/images/saves.png)

**Performance** (in the sidebar). All builds compared, Series S on the left and Series X on the right. [How it is measured](docs/PERFORMANCE.md).

![Performance](docs/images/performance.png)

**Update** (beside Play, when there is one). Update this build, or install the new version as its own build.

![Update choices](docs/images/update.png)

The screenshots use made-up sample data.

## When something breaks

1. Read the console at the bottom of the window. Known errors are named there with a code such as `MIST-E001` and what to do.
2. Open the **…** menu > **Troubleshoot** for the same, with a source link.
3. Look the code up in [Troubleshooting](docs/TROUBLESHOOTING.md).
4. Still stuck? Press **Copy report for agent** and paste it to your coding agent.

A crash in the game itself belongs to that build's project, not to this repo.

## Use it with an agent

Open the Mist Launcher folder in your agent and describe the problem. [AGENTS.md](AGENTS.md) tells it where things are, and [the troubleshooting skill](skills/mist-troubleshooting/SKILL.md) how to work through an error. The exe also answers on the command line:

```powershell
.\MistLauncher.exe --doctor | Out-String
```

It is read-only: it never starts the game and never changes a build. `--help` lists the rest.

## Build it from source

Needs [Node.js](https://nodejs.org) 20.19 or newer, [Rust](https://rustup.rs), and Visual Studio Build Tools with C++.

```powershell
git clone https://github.com/caitlynfyre/mistlauncher
cd mistlauncher
npm ci
npm run tauri -- build --no-bundle
```

The exe is `src-tauri\target\release\mistlauncher.exe`. Copy it to its own folder as `MistLauncher.exe`. `npm run dev` shows the interface in a browser with sample data.

## Make it yours

Change it, rename it, restyle it. If you publish your version, point `repository` in `src-tauri/Cargo.toml` at your own repo, so its update button follows you. Colours are in `src/index.css`, known errors and suggested settings in `knowledge/`.

The code is licensed under [GPL-3.0-or-later](LICENSE): share your changed version and you share its source too. The builds it launches have their own licences and authors. Thanks to all of them.

## Disclaimer

Mist Launcher is an unofficial fan project. It is not affiliated with Rockstar Games, Take-Two, Microsoft, or the developers of the builds.

This is just a modified launcher that adds navigation and quality-of-life features. No game files are included; you provide your own. Mist Launcher is not responsible for how anyone uses it.

The software is open source and provided "as is". It is not promised to be bug-free or secure. If you would rather not download a release, you can always build the launcher from source as a safety precaution.

Mist Launcher is AI-assisted and AI-coded.
