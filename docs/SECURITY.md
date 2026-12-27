# Security

## Reporting a problem

Please report vulnerabilities in private, through [Report a vulnerability](https://github.com/ddecry/saveplus/security/advisories/new), and not in a public issue. The app has a shortcut in *Settings → Help*. Say which version and system you used and how to reproduce it. Please don't attach real saves or personal data.

Only the latest version gets fixes. This is a small project, so there is no promised response time and no reward.

## What the app does

| Risk | Protection |
| --- | --- |
| A fake update | The app only installs updates signed with [minisign](https://jedisct1.github.io/minisign/). It has the public key inside and checks the signature, the version and the system first. A release without a signature is never installed by itself. It never goes back to an older version. The private key stays on the author's computer, not on GitHub. |
| An update that doesn't start | The previous version is kept until the new one opens, and comes back if it doesn't. |
| A backup that writes outside the save folder | Absolute paths, `..`, links and names reserved by Windows are refused. |
| An archive made to fill the disk | There are limits on the number of files, the total size and how much an archive may grow. The declared size must match the real one. |
| Programs hidden in a save | The app warns you before restoring a backup that contains executable files. |
| Registry changes from a backup | Only keys known to belong to that game, inside the current user's area, are accepted. |
| A restore that fails halfway | The current save is backed up first, and nothing is touched if that backup fails. If a restore stops halfway, the app says so and that backup is there to restore. If switching saves fails, the old one goes back in place. |
| Damaged backups | Each `.zip` is read again and checked after it is written. |
| Secrets on disk | The optional SteamGridDB key is kept in the macOS Keychain or the Windows Credential Manager. On Linux it is a file only your user can read. |

Connections use HTTPS. Dependencies are pinned in `Cargo.lock` and checked against known vulnerabilities on every change.

## What it does not do

- **Backups are not encrypted,** on your computer or in your cloud. Whoever can read the folder or the account can read them. Google, Microsoft and Dropbox apply their own terms to what is stored with them.
- **There is no antivirus.** Only restore backups you made or that come from someone you trust.
- **It can't protect an infected computer.** A malicious program running as you can read and change the same files as the app.
- **The packages have no Microsoft or Apple certificate.** Your system can't confirm who made them. You can compare every file with `SHA256SUMS.txt`. When a release has `.minisig` files, you can also check the `.zip` files with the project's key:

```sh
minisign -Vm SavePlus.zip -p assets/update-key.pub
```

## The optional server

The public packages contain no server address, and there is no public SavePlus server. The [`server/`](../server) folder has the code of one that you can host yourself. If you use a server, uploads go over HTTPS, but there is **no end-to-end encryption**: whoever runs the server can technically access the saves stored in it. Its protections and limits are in [its own page](../server/SECURITY.md).
