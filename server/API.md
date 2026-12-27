# Server API

Everything goes over HTTPS. Errors come as `{"erro":"sentence in Portuguese","motivo":"code"}`. The app translates them by `motivo`, which never changes. The app sends `Authorization: Bearer KEY`, where the key has 64 hexadecimal characters.

| Request | What it does |
| --- | --- |
| `GET /v1/saude` | says whether the server is running; needs no key |
| `GET /v1/conta` | the account: `nome` (name, can be empty), `foto` and `foto_de` (address of the picture and its service), `foto_escolhida` (chosen service, empty means automatic), `entradas` (linked services, like `["discord","steam"]`), `servicos` (`servico`, `nome` and `foto` of each one; an empty `foto` has not been fetched yet), `usado`, `limite`, `limite_arquivo` (used space, limit and file limit, in bytes) and `copias_por_jogo` (backups per game) |
| `PUT /v1/conta/foto?servico=discord` | chooses which service the picture comes from and returns the account. Empty goes back to automatic |
| `PUT /v1/conta/nome` with `{"nome":"..."}` | changes the nickname, up to 32 characters, and returns the account. Empty goes back to the name from the first linked service |
| `DELETE /v1/chave` | signs out: cancels only the key of this computer |
| `GET /v1/copias` | the backups, `{"copias":[{id, jogo, nome, tamanho, sha256, criado}]}`, newest first |
| `PUT /v1/copias?jogo=GAME&nome=FILE.zip` | stores the `.zip` in the body; requires `Content-Length` and `X-Sha256` |
| `GET /v1/copias/ID` | downloads one |
| `DELETE /v1/copias/ID` | deletes one |
| `DELETE /v1/copias` | deletes all of the account |

The version for virtual machines has no sign-in yet, so it doesn't send `nome`, `foto` or `entradas`.

Repeating the same upload returns the backup that is already there. An upload with the same name and different content gives a 409: backups are never replaced.

| Status | `motivo` | Meaning |
| --- | --- | --- |
| 400 | `campo_invalido`, `sem_soma` | malformed request, or missing checksum |
| 400 | `incompleto` | the file didn't arrive complete; try again |
| 401 | `desligado` | canceled key; link the account again |
| 404 | `sumiu` | the backup is no longer on the server |
| 404 | `rota` | address that doesn't exist |
| 409 | `nome_usado` | there is another backup with this name |
| 409 | `enviando` | this backup is already being uploaded |
| 409 | `apagada` | the backup was deleted during the upload |
| 411 | `sem_tamanho` | missing `Content-Length` |
| 413 | `grande` | larger than `limite_arquivo` |
| 415 | `nao_zip` | not a `.zip` |
| 429 | `muitos_pedidos` | wait a minute |
| 429 | `envios_conta` | the person's upload limit for today |
| 503 | `envios_total` | the server's upload limit for today |
| 507 | `espaco_conta` | the person is out of space |
| 507 | `espaco_total` | the server is full |
| 500 | `interno` | server failure; try later |

The app (`src/core/cloud.rs`) creates a few more on its own: `sem_rede`, `disco`, `download_parou`, `defeito`, `resposta_estranha`, `nome_invalido` and `endereco_invalido`. The sign-in ones are in [LOGIN.md](cloudflare/LOGIN.md).

## Administration

With `Authorization: Bearer SEGREDO`. Its own errors: `segredo`, `resumo_invalido` and `conta_invalida`.

| Request | What it does |
| --- | --- |
| `GET /v1/admin/uso` | used space and number of accounts |
| `PUT /v1/admin/chaves/HASH` with `{"conta":"ID"}` | allows a key; HASH is the SHA-256 of its text |
| `DELETE /v1/admin/chaves/HASH` | cancels it |
| `DELETE /v1/admin/contas/ID` | deletes the keys and all the saves of the account |

Deleting something that doesn't exist also answers 200.
