# Sign-in

People sign in to the app through the browser. The files are `src/login.js` and `migrations/0002_login.sql`.

## Create the keys

Only the owner of the accounts can do this. Replace `ADDRESS` with your server's address, like `https://saveplus-nuvem.YOUR-NAME.workers.dev`. The secrets never go to GitHub or inside the app.

1. **Discord:** at https://discord.com/developers/applications, create an application. In OAuth2, add the redirect `ADDRESS/v1/login/discord/volta` and copy the Client ID and the Client Secret.
2. **GitHub:** at https://github.com/settings/developers, create an OAuth App. The homepage is `ADDRESS/ligar` and the callback is `ADDRESS/v1/login/github/volta`. Generate a Client Secret.
3. **Google:** at https://console.developers.google.com/auth/clients, create a client of the Web application type, with the redirect `ADDRESS/v1/login/google/volta`. In Branding, use `ADDRESS/ligar` as the homepage and `ADDRESS/privacidade` as the privacy policy. In Audience, publish the app, or only test accounts can sign in.
4. **Steam:** needs nothing.

In the `cloudflare` folder, store each value. The command asks for the value and sends it straight to Cloudflare:

```sh
npx wrangler secret put DISCORD_ID
npx wrangler secret put DISCORD_SEGREDO
```

Repeat with `GITHUB_ID`, `GITHUB_SEGREDO`, `GOOGLE_ID` and `GOOGLE_SEGREDO`. A service without both values doesn't show up on the page, so you can start with just Discord and Steam.

## Settings

| Name | What it does | Default |
| --- | --- | --- |
| `IDADE_MINIMA_DIAS` | refuses Discord and GitHub accounts newer than this, in days | 30 |
| `CONTAS_POR_DIA` | limit of new accounts a day, for all services together | 200 |
| `LOGIN_POR_IP` | limit of sign-in requests from each address (`ratelimits`, suggestion: 10 a minute) | off |

Google and Steam don't tell the age of the account. For them, the daily and per-address limits apply.

To block someone, use `UPDATE contas SET bloqueada = 1 WHERE id = '...'`. Their keys and sessions stop working right away, and the saves stay.

## How the app signs in

Both requests are POST with `content-type: application/json` and `content-length`.

1. `POST /v1/login/pedir` with `{"nome":"MacBook"}` returns `{"codigo","mostrar","endereco","expira_em","intervalo"}`. The app keeps `codigo` only in memory, shows `mostrar` (ABCD-EFGH) and opens `endereco` in the browser.
2. `POST /v1/login/chave` with `{"codigo"}` every `intervalo` seconds:
   - 202: the person hasn't confirmed yet.
   - 200 with `{"chave","nome"}`: signed in. It comes only once. `nome` can be empty.
   - 404: expired, already used, or the account was blocked. Start again.
   - 429: wait a minute.

To open the page in the language chosen in the app, add `&lingua=xx` to `endereco`, with pt, en, es, fr, de or it. Without it, the browser's language is used, or English. The texts are in `src/languages.js`.

`GET /v1/login/servicos` answers `{"servicos":["discord","steam","github"]}`, only with the ones that have keys, so the app doesn't show a button that doesn't work. It needs no key.

To go straight to a service, add `&servico=discord` (or `google`, `github`, `steam`). Confirming the code is still required. If the service is off, the code has expired or signing in fails, the page with all the options appears.

Errors come as `{"erro":"sentence in Portuguese","motivo":"fixed code"}`:

| `motivo` | Status | When |
| --- | --- | --- |
| `vencido` | 404 | the request expired, was already used, or the account was blocked |
| `muitos_pedidos` | 429 | over the limit for the address |
| `grande` | 413 | body larger than 2 KB or without `content-length` |
| `rota` | 404 | address or method that doesn't exist |
| `interno` | 500 | server failure |

`origem` (403) and `servico_desligado` (404) only show up for the browser.

## Tests

`npm ci && node --test tests/login.test.js` runs on Cloudflare's engine, with fake services. Signing in with the real services can only be tested after creating the keys.
