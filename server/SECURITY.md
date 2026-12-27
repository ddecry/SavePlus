# Server protections

## What is done and tested

| Risk | Protection |
| --- | --- |
| Getting someone else's save | Every search checks the account that owns the key. Other people's saves look like they don't exist. |
| Keys leaking from the database | The database only stores their SHA-256. Whoever copies the database can't sign in with it. |
| A bot making thousands of requests | Up to 200 requests a minute from each internet address, before the database is touched. |
| Filling the server or causing charges | Space and upload limits for each person, and a general limit before the free plan ends. |
| Injecting commands into the database | Texts always go in as values, apart from the command. |
| Uploading programs or videos | Only files that start like a `.zip` are accepted. The server never opens or runs what it receives. |
| A file cut or changed on the way | HTTPS and a SHA-256 checksum, verified on the server and in the app. |
| A zip that writes outside the save folder | The app refuses unsafe paths when restoring and warns about programs in the backup. |

## Signing in

| Risk | Protection |
| --- | --- |
| Stolen passwords | SavePlus has no passwords. People sign in with Discord, Google, GitHub or Steam. |
| Bots creating accounts | Up to 200 new accounts a day and 10 attempts a minute from each address. Discord and GitHub accounts less than 30 days old are refused. |
| A fake link to connect someone else's app | The app shows a code, and the person confirms that it is the same on the page. It lasts 10 minutes and works once. |
| Another website acting for the person | Requests that come from other websites are refused. |
| Code hidden in names and nicknames | Everything is shown as text, and the pages only run the JavaScript of the logo animation, allowed by a code that changes on every visit. |

## What this doesn't cover

- **New Google and Steam accounts.** They don't tell the age of the account, so only the daily and per-address limits apply.
- **Someone using up the space on purpose.** A few full accounts are enough to reach the general limit. It causes no charges, but nobody else can upload until the administrator deletes those accounts.
- **A large attack from many places.** Cloudflare stops a good part of it, but it can use up the free 100 thousand requests of the day. The server then stops until midnight UTC, without charges. The app keeps saving on the computer.
- **Viruses inside a zip.** There is no antivirus. Each person only downloads their own saves.
- **Whoever runs the server can see the saves.** Uploads use HTTPS, but there is no end-to-end encryption.
- **An infected computer.** A virus on the person's computer can use the app's key. Canceling the key solves it.
- **Losing the Cloudflare account.** Turn on two-factor authentication on it. The backups on the computer still exist.
