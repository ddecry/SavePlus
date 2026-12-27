# Contributing

Bug reports, translations and code are welcome, in English or Portuguese.

## Before you start

- For a bug, open an [issue](https://github.com/ddecry/SavePlus/issues/new/choose) with your system, the app version and the steps. Never attach a save that has personal data.
- For a security problem, follow the [security policy](SECURITY.md).
- For a bigger change, open an issue first, so nobody works for nothing.

## Code

```sh
cargo run      # opens the app
cargo test     # must pass on every system
```

- Files, documentation and commit messages are in English. Names and comments inside the code are still in Portuguese, the language the project started in. New code can use either one.
- Texts shown to people go through `t!("...")`, written in Portuguese, and need a line in `assets/translations.txt` with one column for each language. A test points out what is missing or unused.
- Never write outside the backup folder or replace a save without copying it first. Changes to `src/core/backups.rs` need a test.
- Do not commit covers, logos or screenshots of games.
- New dependencies need a license compatible with the GPL-3.0.

By contributing, you agree that your work is licensed under the GPL-3.0.

## Where things are

### `src/core`: finds, backs up and restores, without the interface

| File | What it does |
| --- | --- |
| `database.rs`, `catalog.rs` | built-in databases: save locations and game names |
| `paths.rs` | turns the database locations into folders of this computer |
| `detection.rs`, `emulators.rs`, `library.rs` | find the games and build the list |
| `backups.rs`, `windows_registry.rs` | back up, import and restore |
| `watcher.rs`, `processes.rs` | automatic backups and open programs |
| `activity_log.rs` | local log of the automatic backups |
| `discovery.rs` | suggests the save folder of unknown games |
| `migration.rs` | brings saves from another computer |
| `launcher.rs` | opens a game |
| `updates.rs` | signed updates |
| `discord.rs`, `bug_report.rs` | Discord activity and links to report a problem |
| `cloud.rs`, `cloud_space.rs`, `uploads.rs`, `vault.rs` | server sync, off in the public packages, and the system vault |
| `covers.rs` | downloads and stores covers |
| `config.rs`, `translations.rs` | settings, cloud folders and languages |

### `src/app`: the interface

| File | What it does |
| --- | --- |
| `app.rs` | app state and what each button does |
| `*_page.rs` | home, library, game, settings and sign-in pages |
| `dialogs.rs`, `menus.rs`, `sidebar.rs`, `selection.rs`, `game_search.rs` | shared parts of the screens |
| `style.rs`, `glass.rs`, `motion.rs`, `logo.rs`, `logo_shapes.rs`, `cover_wall.rs` | look and animations |
| `title_bar.rs`, `windows_frame.rs`, `tray.rs`, `macos.rs`, `system.rs` | integration with each system |

The scripts in [`scripts/`](../scripts) rebuild the databases and the packages. Each one explains itself at the top.

## Releases

1. Change the version in `Cargo.toml` and in the links of both READMEs (a test checks them), describe it in `CHANGELOG.md`, and push the tag, such as `v0.0.2`.
2. Run the *Release* workflow by hand on that tag. It builds the packages and leaves a draft release. Nothing is published by itself.
3. The author downloads the three `.zip` files, signs them with `scripts/sign.sh`, pushes the new files in `signatures/` to `main` and publishes the draft. The release page only has the three packages.
