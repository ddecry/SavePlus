# SavePlus server

An optional server that stores the backups of people who use the app. **The public app does not use one.** This folder is here for whoever wants to host their own.

There are two versions with the same API:

| Folder | What it is |
| --- | --- |
| [`cloudflare/`](cloudflare) | the main one: Workers, a D1 database and files in R2 |
| [`vm/`](vm) | an alternative in Rust, for a virtual machine; it has no sign-in of its own yet |
| [`client/`](client) | a small client, and the tests that apply to both |

See the [API](API.md), the [protections and limits](SECURITY.md) and [how sign-in works](cloudflare/LOGIN.md). Setting names, error codes and the names inside the code are in Portuguese.

## Deploy to Cloudflare

You need a Cloudflare account and [Node.js](https://nodejs.org). R2 has its own activation screen, even on the free plan, and may ask for a card.

1. In the Cloudflare dashboard, open **R2** and finish its activation.
2. In **Billing**, create a 1 dollar spending alert.
3. In a terminal, inside `cloudflare/`:

```sh
npm ci
npx wrangler login
npx wrangler r2 bucket create saveplus-saves
npx wrangler d1 create saveplus
```

4. Copy the `database_id` it shows into `wrangler.jsonc`.
5. Deploy it and create the administration secret, a long password that only you have:

```sh
npm run deploy
npx wrangler secret put SEGREDO
```

The address looks like `https://saveplus-nuvem.YOUR-NAME.workers.dev`. Open `/v1/saude` on it: if you see `{"ok":true}`, it is running. Then create the sign-in keys, following [LOGIN.md](cloudflare/LOGIN.md).

Don't make the R2 bucket public. Only the Worker needs access to it.

To build an app that uses your server, set `NUVEM_ENDERECO` to its address when you run `scripts/package.sh`.

## Settings

They are in `vars`, in `wrangler.jsonc`. On a virtual machine, they are environment variables with the same names.

| Setting | What it does | Cloudflare | VM |
| --- | --- | --- | --- |
| `TOTAL_MB` | space for everyone together; the free 10 GB count all the buckets of the account | 2000 | 50000 |
| `CONTA_MB` | space for each person | 250 | 200 |
| `ARQUIVO_MB` | size of one backup; Cloudflare doesn't accept more than 100 | 95 | 95 |
| `COPIAS_POR_JOGO` | backups per game; the oldest ones are removed automatically | 10 | 10 |
| `ENVIOS_POR_DIA` | uploads per day, for everyone together | 25000 | 25000 |
| `ENVIOS_POR_CONTA` | uploads per day, for each person | 300 | 300 |
| `CONTAS_POR_DIA` | new accounts per day, for all services together | 200 | no sign-in |
| `IDADE_MINIMA_DIAS` | minimum age, in days, of the Discord or GitHub account | 30 | no sign-in |

## When it starts to cost money

Cloudflare prices seen on 2026-12-24: [R2](https://developers.cloudflare.com/r2/pricing/) and [Workers](https://developers.cloudflare.com/workers/platform/pricing/).

| Use | Free up to | After that |
| --- | --- | --- |
| Files | 10 GB | US$ 0.0185 per GB a month (US$ 0.015 until the end of 2026) |
| Uploads | 1 million a month | US$ 4.50 per million |
| Requests | 100 thousand a day | US$ 5 a month plan, with 10 million requests |

Downloads are free. With 100 GB stored, R2 would cost about US$ 1.70 a month. To grow, raise `TOTAL_MB` and deploy again.

## Run on a virtual machine

```sh
cd vm
docker build -t saveplus-nuvem .
docker run -d --restart unless-stopped -p 127.0.0.1:8090:8090 -v saveplus-nuvem:/dados -e SEGREDO="a long password" saveplus-nuvem
```

Put [Caddy](https://caddyserver.com) in front of it for HTTPS, and back up the volume every day.

## Test

`./test.sh` starts both versions on this computer and really uses each one. It needs Rust and Node.js.
