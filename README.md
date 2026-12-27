<div align="center">

<img src="assets/icons/icon.png" width="96" alt="">

# SavePlus

**Automatic backups for your PC game saves, on your computer or in your own cloud.**

Free and open source, for Windows, macOS and Linux.

[![Version](https://img.shields.io/github/v/release/ddecry/SavePlus?label=version&color=6f42c1)](https://github.com/ddecry/SavePlus/releases/latest)
[![Tests](https://img.shields.io/github/actions/workflow/status/ddecry/SavePlus/ci.yml?label=tests)](https://github.com/ddecry/SavePlus/actions/workflows/ci.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

**English** · [Português (Brasil)](docs/README.pt-BR.md)

[Download](#download) · [Features](#features) · [Security and privacy](#security-and-privacy) · [Contributing](docs/CONTRIBUTING.md)

</div>

https://github.com/user-attachments/assets/4ddacd2f-f610-48d0-83dc-3c6a18daad34

## Download

| System | File | How to open it |
| --- | --- | --- |
| **Windows** 10 or 11, 64-bit | [SavePlus-Windows.zip](https://github.com/ddecry/SavePlus/releases/download/v0.0.1/SavePlus-Windows.zip) | Unzip and open `SavePlus.exe` |
| **macOS** 11 or later, Apple silicon and Intel | [SavePlus-macOS.zip](https://github.com/ddecry/SavePlus/releases/download/v0.0.1/SavePlus-macOS.zip) | Unzip and drag `SavePlus.app` to Applications |
| **Linux** x86-64, glibc 2.35 or later, OpenSSL 3 | [SavePlus-Linux.zip](https://github.com/ddecry/SavePlus/releases/download/v0.0.1/SavePlus-Linux.zip) | Unzip and open `SavePlus` |

The app tells you when a new version is out and opens its page, where you download it. The [release page](https://github.com/ddecry/SavePlus/releases/tag/v0.0.1) shows the SHA-256 of each file, and the signatures are in [`signatures/`](signatures).

> [!NOTE]
> This is the first public version. Keep a copy of the saves you can't lose, and please [report what goes wrong](https://github.com/ddecry/SavePlus/issues/new/choose).

<details>
<summary><b>Your system or antivirus may warn you the first time</b></summary>

<br>

The app has no paid Microsoft or Apple code-signing certificate yet, so Windows SmartScreen, Windows Defender heuristic/machine-learning scanners (such as `Wacatac.B!ml`), or macOS Gatekeeper may flag a newly published build as unrecognized.

- **Official builds are compiled directly from this public repository on GitHub Actions** (native MSVC on `windows-latest`, universal ARM+Intel on `macos-latest`, Ubuntu on `ubuntu-22.04`) and have signatures and GitHub Build Provenance Attestations you can check.
- **Windows:** on the SmartScreen notice, choose *More info*, then *Run anyway*. Before that, check that the file's SHA-256 matches the one on the release page.
- **macOS:** try to open it once, then go to *System Settings → Privacy & Security* and choose *Open Anyway*.

Only download SavePlus from this official GitHub repository. If you prefer not to trust a prebuilt binary, [build it yourself](#build-from-source).

</details>

## Screenshots

![Home page, with the week's activity and the most played games](https://github.com/user-attachments/assets/f9324163-ffbb-48fa-809e-0bd2398b9ac6)

| Library | Every backup of a game |
| --- | --- |
| ![Library with the covers of the games](https://github.com/user-attachments/assets/eb73be1d-e544-4b0e-8166-f8cba82c9d04) | ![A game page, with its backups](https://github.com/user-attachments/assets/0b92db45-6b16-4ab3-a000-bdaea150f979) |
| **Your backups, your cloud** | **Seven themes, dark and light** |
| ![Settings, with Google Drive connected](https://github.com/user-attachments/assets/345fd619-2cc2-4050-9788-5ba0f101dedd) | ![A game page in the light theme](https://github.com/user-attachments/assets/75400730-449e-435b-9a54-f56182aa3abb) |

<sub>Taken from the app with a sample library. Game titles and artwork belong to their respective owners, who are not affiliated with this project.</sub>

## Features

- **Finds your games and their saves.** It looks at Steam, Epic, GOG and the folders you point to, and knows the save locations of thousands of games, even ones you already uninstalled.
- **Backs up while you play.** It notices the open game, makes a backup every 5 minutes if the save changed, and another one when you close it.
- **Restores safely.** Your current save is backed up before it is replaced, so you can always go back.
- **Notices damaged saves.** If a save suddenly becomes empty or much smaller, the app warns you, keeps that backup apart and offers the last good one.
- **Uses your own cloud.** Connect Google Drive, OneDrive or Dropbox with one click. On another computer with the same cloud, the app finds your backups and offers to restore them.
- **Keeps several saves per game.** Name them, like "100%" and "New run", and switch between them.
- **Handles emulators.** Ryujinx, Yuzu and its successors, RPCS3 and PPSSPP games get their own card. DuckStation, PCSX2 and Dolphin memory cards are backed up whole.
- **Learns unknown games.** If it doesn't know where a save is, it watches what changes while you play and suggests the folder. You confirm.
- **Skips what the store already does.** Games with Steam, Epic or GOG cloud saves stay out of automatic backups, unless you turn them on.
- **Stays out of the way.** While you play, it drops the visual effects and uses less memory.

Every backup is a plain `.zip`, in the folder you choose. You can open them without the app.

The app speaks English, Portuguese, Spanish, French, German and Italian.

## Your own cloud

Go to *Settings → Where to store* and choose Google Drive, OneDrive or Dropbox. SavePlus saves into the folder that the cloud's own app keeps on your computer, and that app does the upload. SavePlus never asks for your password or gets access to your account.

- The cloud's app must be installed and signed in. If it isn't, the button takes you to its website and SavePlus connects when you come back.
- You can disconnect or change it at any time. Nothing is deleted.
- Two computers can share the same cloud. Neither one deletes the automatic backups of the other when it makes room for new ones.

There is no SavePlus account and no SavePlus server.

## Security and privacy

- **No account, ads or tracking.** The app sends no usage data.
- **Updates are signed.** The app only installs a version signed with the project's key, and refuses older ones. You can turn updates off.
- **Imported files are not trusted.** Backups from outside are checked for unsafe paths, fake sizes and archives made to fill your disk. You are warned if a backup contains programs.
- **Backups are checked after they are written,** and nothing is replaced without a copy of what was there.
- **Backups are not encrypted.** Anyone who can read your folder or your cloud account can read them.

The app goes online to look for updates on GitHub and to download covers from Steam, the Microsoft Store and GameTDB. Those services see your IP address and which cover was requested. SteamGridDB is only used if you add a key. Covers can be turned off.

If Discord is open, your profile shows the game you are playing, your playtime and the last backup. SavePlus only talks to the Discord app on your computer. You can turn this off in *Settings → Discord activity*.

Details, limits and how to report a problem are in the [security policy](docs/SECURITY.md).

## Known limits

- **Automatic backups need the app open.** It can stay minimized and start with the computer.
- **Windows Registry saves are partly covered.** The app copies the keys it knows for each game. Those games aren't backed up automatically while you play, and switching saves or starting over doesn't clear the keys already there.
- **Xbox and Game Pass saves** have not been tested.
- **Linux** has been tested very little, and only on Ubuntu. It has no tray icon.

## Build from source

You need [Rust](https://rustup.rs). On Linux, also `libssl-dev` and `pkg-config`.

```sh
git clone https://github.com/ddecry/SavePlus
cd SavePlus
cargo run --release
```

`cargo test` runs the tests, and `scripts/package.sh` makes the same packages as the releases.

| Folder | What is in it |
| --- | --- |
| [`src/core`](src/core) | finds, backs up and restores saves, without depending on the interface |
| [`src/app`](src/app) | the interface |
| [`assets`](assets) | databases, translations, fonts and icons |
| [`scripts`](scripts) | rebuild the databases, make and sign the packages |
| [`tests`](tests) | tests |
| [`docs`](docs) | contribution guide, security policy and the Portuguese README |

## Credits and license

SavePlus is licensed under the [GPL-3.0](LICENSE). Each package includes the licenses of everything in it.

- Save locations: [Ludusavi Manifest](https://github.com/mtkennerly/ludusavi-manifest), MIT, made with data from [PCGamingWiki](https://www.pcgamingwiki.com).
- Game catalog: [steamdb](https://github.com/leinstay/steamdb) by leinstay, GPL-3.0.
- Typeface: [Inter](https://github.com/rsms/inter), SIL OFL 1.1.
- Icons: [Phosphor](https://phosphoricons.com), MIT. Logos: [Simple Icons](https://simpleicons.org), CC0.
- Look inspired by [Lichii](https://github.com/zortos293/lichii) and [XSEmu Launcher](https://github.com/zortos293/XSEmu), with none of their code or images.

Covers are downloaded when you use the app and belong to their studios. Nintendo, PlayStation, Discord, Steam, Epic Games, GOG, Google Drive, Dropbox and OneDrive are trademarks of their owners. This project is not affiliated with them.
