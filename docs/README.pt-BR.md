<div align="center">

<img src="../assets/icons/icon.png" width="96" alt="">

# SavePlus

**Backup automático dos saves dos seus jogos de PC, no computador ou na sua própria nuvem.**

Grátis e de código aberto, para Windows, macOS e Linux.

[![Version](https://img.shields.io/github/v/release/ddecry/SavePlus?label=vers%C3%A3o&color=6f42c1)](https://github.com/ddecry/SavePlus/releases/latest)
[![Tests](https://img.shields.io/github/actions/workflow/status/ddecry/SavePlus/ci.yml?label=testes)](https://github.com/ddecry/SavePlus/actions/workflows/ci.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](../LICENSE)

[English](../README.md) · **Português (Brasil)**

[Baixar](#baixar) · [O que ele faz](#o-que-ele-faz) · [Segurança e privacidade](#segurança-e-privacidade) · [Contribuir](CONTRIBUTING.md)

</div>

https://github.com/user-attachments/assets/74bba4e1-bf98-4e93-8548-2788159cc097

## Baixar

| Sistema | Arquivo | Como abrir |
| --- | --- | --- |
| **Windows** 10 ou 11, 64 bits | [SavePlus-Windows.zip](https://github.com/ddecry/SavePlus/releases/download/v0.0.1/SavePlus-Windows.zip) | Extraia e abra o `SavePlus.exe` |
| **macOS** 11 ou mais novo, chip Apple e Intel | [SavePlus-macOS.zip](https://github.com/ddecry/SavePlus/releases/download/v0.0.1/SavePlus-macOS.zip) | Extraia e arraste `SavePlus.app` para Aplicativos |
| **Linux** x86-64, glibc 2.35 ou mais nova, OpenSSL 3 | [SavePlus-Linux.zip](https://github.com/ddecry/SavePlus/releases/download/v0.0.1/SavePlus-Linux.zip) | Extraia e abra o `SavePlus` |

O app avisa quando sai uma versão nova e abre a página dela, onde você baixa. A [página da versão](https://github.com/ddecry/SavePlus/releases/tag/v0.0.1) mostra o SHA-256 de cada arquivo, e as assinaturas ficam em [`signatures/`](../signatures).

> [!NOTE]
> Esta é a primeira versão pública. Guarde uma cópia dos saves que você não pode perder e, por favor, [conte o que der errado](https://github.com/ddecry/SavePlus/issues/new/choose).

<details>
<summary><b>O sistema ou antivírus pode avisar na primeira vez</b></summary>

<br>

O app ainda não tem um certificado pago da Microsoft nem da Apple, então o Windows SmartScreen, filtros heurísticos/de aprendizado de máquina do Windows Defender (como `Wacatac.B!ml`) ou o Gatekeeper do macOS podem sinalizar uma versão recém-publicada como desconhecida.

- **As builds oficiais são compiladas direto deste código público no GitHub Actions** (MSVC nativo no `windows-latest`, universal Apple Silicon + Intel no `macos-latest` e Ubuntu no `ubuntu-22.04`) com assinaturas e GitHub Build Provenance Attestations que você pode conferir.
- **Windows:** no aviso do SmartScreen, escolha *Mais informações* e *Executar assim mesmo*. Antes disso, confira se o SHA-256 do arquivo é igual ao da página da versão.
- **macOS:** tente abrir uma vez, vá em *Ajustes do Sistema → Privacidade e Segurança* e escolha *Abrir Mesmo Assim*.

Baixe o SavePlus apenas deste repositório oficial no GitHub. Se preferir não confiar em um arquivo pronto, [compile você mesmo](#como-compilar).

</details>

## Imagens

![Início, com a atividade da semana e os jogos mais jogados](https://github.com/user-attachments/assets/f9324163-ffbb-48fa-809e-0bd2398b9ac6)

| Biblioteca | Todos os backups de um jogo |
| --- | --- |
| ![Biblioteca com as capas dos jogos](https://github.com/user-attachments/assets/eb73be1d-e544-4b0e-8166-f8cba82c9d04) | ![Página de um jogo, com os backups](https://github.com/user-attachments/assets/0b92db45-6b16-4ab3-a000-bdaea150f979) |
| **Seus backups, na sua nuvem** | **Sete temas, escuros e claros** |
| ![Configurações, com o Google Drive conectado](https://github.com/user-attachments/assets/345fd619-2cc2-4050-9788-5ba0f101dedd) | ![Página de um jogo no tema claro](https://github.com/user-attachments/assets/75400730-449e-435b-9a54-f56182aa3abb) |

<sub>Tiradas do app com uma biblioteca de exemplo. Os nomes e as artes dos jogos pertencem aos seus donos, que não têm ligação com o projeto.</sub>

## O que ele faz

- **Acha seus jogos e saves.** Procura na Steam, na Epic, no GOG e nas pastas que você indicar, e conhece o lugar do save de milhares de jogos, até dos que você já desinstalou.
- **Faz backup enquanto você joga.** Percebe o jogo aberto, faz um backup a cada 5 minutos, se o save mudou, e outro quando você fecha.
- **Restaura com segurança.** O save atual ganha um backup antes de ser trocado, para você sempre poder voltar.
- **Percebe save corrompido.** Se um save ficar vazio ou muito menor de repente, o app avisa, separa esse backup e oferece o último bom.
- **Usa a sua nuvem.** Conecte o Google Drive, o OneDrive ou o Dropbox com um clique. Em outro computador com a mesma nuvem, o app acha seus backups e oferece restaurar.
- **Tem vários saves por jogo.** Dê nomes, como "100%" e "Nova campanha", e troque entre eles.
- **Cuida dos emuladores.** Os jogos de Ryujinx, Yuzu e sucessores, RPCS3 e PPSSPP ganham o próprio card. Os cartões de memória do DuckStation, PCSX2 e Dolphin são salvos inteiros.
- **Aprende jogos que não conhece.** Se não souber onde fica o save, vê o que muda enquanto você joga e sugere a pasta. Você confirma.
- **Não repete o que a loja já faz.** Jogos com save na nuvem da Steam, da Epic ou do GOG ficam fora do backup automático, a não ser que você ligue.
- **Não atrapalha.** Enquanto você joga, desliga os efeitos visuais e usa menos memória.

Cada backup é um `.zip` comum, na pasta que você escolher. Dá para abrir sem o app.

O app fala português, inglês, espanhol, francês, alemão e italiano.

## A sua nuvem

Em *Configurações → Onde salvar*, escolha Google Drive, OneDrive ou Dropbox. O SavePlus salva na pasta que o programa da própria nuvem mantém no seu computador, e esse programa faz o envio. O SavePlus nunca pede a sua senha nem tem acesso à sua conta.

- O programa da nuvem precisa estar instalado e com a sua conta. Se não estiver, o botão abre o site dele, e o SavePlus conecta quando você voltar.
- Dá para desconectar ou trocar a qualquer momento. Nada é apagado.
- Dois computadores podem usar a mesma nuvem. Nenhum apaga os backups automáticos do outro ao abrir espaço para novos.

Não há conta nem servidor do SavePlus.

## Segurança e privacidade

- **Sem conta, anúncios ou rastreamento.** O app não envia dados de uso.
- **As atualizações são assinadas.** O app só instala uma versão assinada com a chave do projeto e recusa as mais antigas. Dá para desligar as atualizações.
- **Arquivos de fora são conferidos.** O app procura caminhos perigosos, tamanhos falsos e arquivos feitos para encher o disco. Se um backup traz programas, você é avisado.
- **Os backups são conferidos depois de gravados,** e nada é trocado sem uma cópia do que estava lá.
- **Os backups não são criptografados.** Quem consegue ler a sua pasta ou a sua conta na nuvem consegue ler os backups.

O app usa a internet para buscar atualizações no GitHub e capas na Steam, na Microsoft Store e no GameTDB. Esses serviços veem o seu endereço IP e qual capa foi pedida. O SteamGridDB só é usado se você puser uma chave. Dá para desligar as capas.

Se o Discord estiver aberto, o seu perfil mostra o jogo aberto, as horas de jogo e o último backup. O SavePlus só conversa com o programa do Discord no seu computador. Dá para desligar em *Configurações → Atividade no Discord*.

Os detalhes, os limites e como avisar de um problema estão em [SECURITY.md](SECURITY.md) (em inglês).

## O que ainda não faz

- **O backup automático precisa do app aberto.** Ele pode ficar minimizado e abrir com o computador.
- **Saves no Registro do Windows são cobertos em parte.** O app copia as chaves que conhece de cada jogo. Esses jogos não têm backup automático enquanto você joga, e trocar de save ou começar do zero não limpa as chaves que já estão lá.
- **Saves do Xbox e do Game Pass** não foram testados.
- **O Linux** foi muito pouco testado, e só no Ubuntu. Lá não há ícone na bandeja.

## Como compilar

Precisa do [Rust](https://rustup.rs). No Linux, também de `libssl-dev` e `pkg-config`.

```sh
git clone https://github.com/ddecry/SavePlus
cd SavePlus
cargo run --release
```

`cargo test` roda os testes, e `scripts/package.sh` gera os mesmos pacotes das versões. O mapa do código está em [CONTRIBUTING.md](CONTRIBUTING.md).

## Créditos e licença

O SavePlus usa a licença [GPL-3.0](../LICENSE). Cada pacote leva as licenças de tudo o que está nele.

- Locais de save: [Ludusavi Manifest](https://github.com/mtkennerly/ludusavi-manifest), MIT, feito com dados do [PCGamingWiki](https://www.pcgamingwiki.com).
- Catálogo de jogos: [steamdb](https://github.com/leinstay/steamdb), de leinstay, GPL-3.0.
- Letra: [Inter](https://github.com/rsms/inter), SIL OFL 1.1.
- Ícones: [Phosphor](https://phosphoricons.com), MIT. Logos: [Simple Icons](https://simpleicons.org), CC0.
- Visual inspirado no [Lichii](https://github.com/zortos293/lichii) e no [XSEmu Launcher](https://github.com/zortos293/XSEmu), sem código nem imagens deles.

As capas são baixadas na hora do uso e pertencem aos estúdios. Nintendo, PlayStation, Discord, Steam, Epic Games, GOG, Google Drive, Dropbox e OneDrive são marcas dos seus donos, e o projeto não tem ligação com eles.
