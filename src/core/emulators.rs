//! Separa os saves de um emulador por jogo, para cada um ter o próprio card.
//!
//! Só entram emuladores que dizem de quem é cada pasta: pelo número do jogo ou por um arquivo com o nome dele.
//! Um cartão de memória com saves de vários jogos ganha um card só dele, porque não dá para separar.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::database::{Base, chave};
use crate::paths::Ambiente;
use crate::processes;

/// Jogos de Switch: número, nome, número na Steam e lugar da capa no GameTDB.
static SWITCH: &[u8] = include_bytes!("../../assets/data/switch.txt.gz");
/// Jogos de Wii: 4 caracteres do código de disco, nome e lugar da capa no GameTDB.
static WII: &[u8] = include_bytes!("../../assets/data/wii.txt.gz");

static NOMES: LazyLock<String> = LazyLock::new(|| {
    let mut texto = String::new();
    flate2::read::GzDecoder::new(SWITCH)
        .read_to_string(&mut texto)
        .expect("a lista embutida é gerada junto com o programa");
    texto
});

static NOMES_WII: LazyLock<String> = LazyLock::new(|| {
    let mut texto = String::new();
    flate2::read::GzDecoder::new(WII)
        .read_to_string(&mut texto)
        .expect("a lista embutida é gerada junto com o programa");
    texto
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Formato {
    /// Pastas numeradas pela ordem de criação. O número do jogo fica no arquivo `ExtraData0`.
    Ryujinx,
    /// Uma pasta por pessoa e, dentro dela, uma com o número de cada jogo.
    Yuzu,
    /// Pastas com o código do disco e um `PARAM.SFO` com o nome do jogo.
    Sony,
    /// Pastas de 8 hex em `mlc01/usr/save/00050000`, com `meta/meta.xml` dizendo nome e código.
    WiiU,
    /// Pastas de 8 hex em `Wii/title/0001000*`, que viram o código de 4 caracteres do disco.
    Wii,
    /// Pastas de 8 hex em `sdmc/Nintendo 3DS/*/*/title/00040000`, com o save em `data/00000001`.
    N3ds,
    /// Cartões em pasta do PCSX2 (`memcards/*.ps2/BASCUS-...` ou `memcards/BASCUS-...`), com `icon.sys`.
    Ps2,
    /// Arquivos `.gci` individuais do Dolphin em `GC/*/Card *`, com código de 6 caracteres no cabeçalho.
    GameCube,
    /// Cartões por jogo do DuckStation (`memcards/<Nome ou Serial>_1.mcd`).
    Ps1,
    /// Saves individuais por jogo do RetroArch (`saves/<core>/<Jogo>.srm` ou `saves/<Jogo>.srm`).
    RetroArch,
    /// Pastas de jogo `CUSAxxxxx` do shadPS4 (`user/savedata/*/<CUSAxxxxx>`), com `param.sfo`.
    Ps4,
    /// Pastas de 8 hex por título do Xenia (`content/<perfil>/<title_id>`).
    Xbox360,
    /// Saves individuais `.sav`/`.dsv`/`.srm` em pasta de emuladores portáteis (melonDS, mGBA).
    Portatil,
}

#[derive(Debug, PartialEq)]
pub struct Emulador {
    pub nome: &'static str,
    console: &'static str,
    formato: Formato,
    /// Onde ficam os saves, a partir de cada lugar em `lugares`.
    dentro: &'static str,
    lugares: &'static [&'static str],
}

const NAND: &str = "nand/user/save/0000000000000000";

const fn como_yuzu(nome: &'static str, lugares: &'static [&'static str]) -> Emulador {
    Emulador { nome, console: "Switch", formato: Formato::Yuzu, dentro: NAND, lugares }
}

const fn como_3ds(nome: &'static str, lugares: &'static [&'static str]) -> Emulador {
    Emulador { nome, console: "3DS", formato: Formato::N3ds, dentro: "sdmc/Nintendo 3DS/*/*/title/00040000", lugares }
}

const LUGARES_DOLPHIN: &[&str] = &[
    "<base>/User",
    "<winAppData>/Dolphin Emulator",
    "<winDocuments>/Dolphin Emulator",
    "<home>/Library/Application Support/Dolphin",
    "<home>/.local/share/dolphin-emu",
];

static TODOS: [Emulador; 25] = [
    Emulador {
        nome: "Ryujinx",
        console: "Switch",
        formato: Formato::Ryujinx,
        dentro: "bis/user/save",
        lugares: &["<base>/portable", "<winAppData>/Ryujinx", "<home>/Library/Application Support/Ryujinx"],
    },
    como_yuzu("Yuzu", &["<base>/user", "<winAppData>/yuzu"]),
    como_yuzu("Eden", &["<base>/user", "<winAppData>/eden"]),
    como_yuzu("Citron", &["<base>/user", "<winAppData>/citron"]),
    como_yuzu("Sudachi", &["<base>/user", "<winAppData>/sudachi"]),
    como_yuzu("Suyu", &["<base>/user", "<winAppData>/suyu"]),
    Emulador {
        nome: "Cemu",
        console: "Wii U",
        formato: Formato::WiiU,
        dentro: "mlc01/usr/save/00050000",
        lugares: &[
            "<base>",
            "<winAppData>/Cemu",
            "<home>/Library/Application Support/Cemu",
            "<home>/.local/share/Cemu",
        ],
    },
    Emulador {
        nome: "Dolphin",
        console: "Wii",
        formato: Formato::Wii,
        dentro: "Wii/title/0001000*",
        lugares: LUGARES_DOLPHIN,
    },
    Emulador {
        nome: "Dolphin",
        console: "GameCube",
        formato: Formato::GameCube,
        dentro: "GC/*/Card *",
        lugares: LUGARES_DOLPHIN,
    },
    como_3ds(
        "Azahar",
        &[
            "<base>/user",
            "<winAppData>/Azahar",
            "<home>/Library/Application Support/Azahar",
            "<home>/.local/share/azahar-emu",
        ],
    ),
    como_3ds(
        "Citra",
        &[
            "<base>/user",
            "<winAppData>/Citra",
            "<home>/Library/Application Support/Citra",
            "<home>/.local/share/citra-emu",
        ],
    ),
    como_3ds(
        "Lime3DS",
        &[
            "<base>/user",
            "<winAppData>/Lime3DS",
            "<home>/Library/Application Support/Lime3DS",
            "<home>/.local/share/lime3ds-emu",
        ],
    ),
    Emulador {
        nome: "RPCS3",
        console: "PS3",
        formato: Formato::Sony,
        dentro: "dev_hdd0/home/*/savedata",
        lugares: &["<base>", "<home>/Library/Application Support/rpcs3"],
    },
    Emulador {
        nome: "PCSX2",
        console: "PS2",
        formato: Formato::Ps2,
        dentro: "memcards",
        lugares: &[
            "<base>",
            "<winDocuments>/PCSX2",
            "<winAppData>/PCSX2",
            "<home>/Library/Application Support/PCSX2",
            "<home>/.config/PCSX2",
        ],
    },
    Emulador {
        nome: "DuckStation",
        console: "PS1",
        formato: Formato::Ps1,
        dentro: "memcards",
        lugares: &[
            "<base>",
            "<winLocalAppData>/DuckStation",
            "<winDocuments>/DuckStation",
            "<winAppData>/DuckStation",
            "<home>/Library/Application Support/DuckStation",
            "<home>/.local/share/duckstation",
        ],
    },
    Emulador {
        nome: "PPSSPP",
        console: "PSP",
        formato: Formato::Sony,
        dentro: "PSP/SAVEDATA",
        lugares: &["<base>/memstick", "<winDocuments>/PPSSPP", "<home>/.config/ppsspp"],
    },
    Emulador {
        nome: "RetroArch",
        console: "RetroArch",
        formato: Formato::RetroArch,
        dentro: "saves",
        lugares: &[
            "<base>",
            "<winAppData>/RetroArch",
            "<home>/Library/Application Support/RetroArch",
            "<home>/.config/retroarch",
        ],
    },
    Emulador {
        nome: "shadPS4",
        console: "PS4",
        formato: Formato::Ps4,
        dentro: "user/savedata/*",
        lugares: &[
            "<base>",
            "<winAppData>/shadPS4",
            "<home>/Library/Application Support/shadPS4",
            "<home>/.local/share/shadPS4",
        ],
    },
    Emulador {
        nome: "Xenia",
        console: "Xbox 360",
        formato: Formato::Xbox360,
        dentro: "content/*",
        lugares: &["<base>", "<winDocuments>/Xenia", "<winAppData>/Xenia"],
    },
    Emulador {
        nome: "melonDS",
        console: "DS",
        formato: Formato::Portatil,
        dentro: "saves",
        lugares: &[
            "<base>",
            "<winAppData>/melonDS",
            "<home>/Library/Application Support/melonDS",
            "<home>/.local/share/melonDS",
        ],
    },
    Emulador {
        nome: "mGBA",
        console: "GBA",
        formato: Formato::Portatil,
        dentro: "saves",
        lugares: &[
            "<base>",
            "<winAppData>/mGBA",
            "<home>/Library/Application Support/mGBA",
            "<home>/.config/mgba",
        ],
    },
    Emulador {
        nome: "Vita3K",
        console: "PS Vita",
        formato: Formato::Sony,
        dentro: "ux0/user/*/savedata",
        lugares: &[
            "<base>",
            "<winAppData>/Vita3K/Vita3K",
            "<home>/Library/Application Support/Vita3K/Vita3K",
            "<home>/.local/share/Vita3K/Vita3K",
        ],
    },
    Emulador {
        nome: "Snes9x",
        console: "SNES",
        formato: Formato::Portatil,
        dentro: "Saves",
        lugares: &[
            "<base>",
            "<winDocuments>/Snes9x",
            "<winAppData>/Snes9x",
            "<home>/Library/Application Support/Snes9x",
        ],
    },
    Emulador {
        nome: "DeSmuME",
        console: "DS",
        formato: Formato::Portatil,
        dentro: "Battery",
        lugares: &[
            "<base>",
            "<winDocuments>/DeSmuME",
            "<winAppData>/DeSmuME",
            "<home>/Library/Application Support/DeSmuME",
        ],
    },
    Emulador {
        nome: "Project64",
        console: "N64",
        formato: Formato::Portatil,
        dentro: "Save",
        lugares: &[
            "<base>",
            "<winDocuments>/Project64",
            "<winAppData>/Project64",
        ],
    },
];

/// Um jogo com save em um emulador.
#[derive(Debug, Clone, PartialEq)]
pub struct Emulado {
    pub nome: String,
    /// O mesmo jogo na Steam, só para a capa.
    pub capa_da_steam: Option<u32>,
    /// A capa do console no GameTDB: `switch/US/BLFGA`.
    pub capa_do_console: Option<String>,
    pub saves: Vec<PathBuf>,
    /// Um cartão de memória formatado e ainda sem nenhum save.
    pub vazio: bool,
}

const CARTAO: &str = " Memory Card (";

/// O emulador dono de um cartão de memória compartilhado, pelo nome do card. O nome vale em qualquer computador e na
/// nuvem, então não muda com o idioma.
pub fn cartao(nome: &str) -> Option<&'static Emulador> {
    let (emulador, _) = nome.strip_suffix(')')?.split_once(CARTAO)?;
    TODOS.iter().find(|e| e.nome == emulador && e.pasta_dos_cartoes().is_some())
}

pub fn todos() -> &'static [Emulador] {
    &TODOS
}

/// O emulador de um programa aberto: `Ryujinx.exe`, `rpcs3.exe`, `PPSSPPWindows64.exe`.
pub fn do_programa(programa: &Path) -> Option<&'static Emulador> {
    let nome = chave(&processes::nome(programa));
    TODOS.iter().find(|e| {
        let meu = chave(e.nome);
        nome == meu
            || nome.strip_prefix(&meu).is_some_and(|resto| {
                resto.starts_with("windows")
                    || resto.starts_with("qt")
                    || resto.starts_with("canary")
                    || matches!(resto, "sdl" | "emu" | "x64" | "64" | "gtk")
            })
    })
}

impl Emulador {
    /// Identidade do card do próprio emulador.
    pub fn chave(&self) -> String {
        chave(self.nome)
    }

    /// Os jogos com save neste emulador. `pasta` é a de instalação, quando se sabe.
    pub fn jogos(&self, base: &Base, amb: &Ambiente, pasta: Option<&Path>) -> Vec<Emulado> {
        let mut jogos: BTreeMap<String, Emulado> = BTreeMap::new();
        for lugar in self.lugares {
            for raiz in amb.expandir(&format!("{lugar}/{}", self.dentro), pasta) {
                for Achado { pasta, nome, steam, capa } in self.saves(&raiz) {
                    // O jogo de outro console não é o do computador: o save de um não serve no outro.
                    let nome = if base.por_nome(&nome).is_some() { format!("{nome} ({})", self.console) } else { nome };
                    let novo = || Emulado {
                        nome: nome.clone(),
                        capa_da_steam: steam,
                        capa_do_console: capa.clone(),
                        saves: Vec::new(),
                        vazio: false,
                    };
                    let jogo = jogos.entry(chave(&nome)).or_insert_with(novo);
                    if !jogo.saves.contains(&pasta) {
                        jogo.saves.push(pasta);
                    }
                }
            }
            let Some(cartoes) = self.pasta_dos_cartoes() else { continue };
            for raiz in amb.expandir(&format!("{lugar}/{cartoes}"), pasta) {
                for arquivo in arquivos(&raiz).into_iter().filter(|p| self.compartilhado(p)) {
                    let parte = arquivo.file_stem().unwrap_or_default().to_string_lossy();
                    let nome = format!("{}{CARTAO}{parte})", self.nome);
                    let vazio = cartao_vazio(&arquivo);
                    let jogo = jogos.entry(chave(&nome)).or_insert_with(|| Emulado {
                        nome,
                        capa_da_steam: None,
                        capa_do_console: None,
                        saves: Vec::new(),
                        vazio,
                    });
                    jogo.vazio &= vazio;
                    if !jogo.saves.contains(&arquivo) {
                        jogo.saves.push(arquivo);
                    }
                }
            }
        }
        jogos.into_values().collect()
    }

    /// Onde ficam os cartões de memória que guardam saves de vários jogos, a partir de cada lugar em `lugares`.
    fn pasta_dos_cartoes(&self) -> Option<&'static str> {
        match self.formato {
            Formato::Ps1 | Formato::Ps2 => Some("memcards"),
            Formato::GameCube => Some("GC"),
            _ => None,
        }
    }

    /// Os nomes e as extensões vêm do código de cada emulador.
    fn compartilhado(&self, arquivo: &Path) -> bool {
        let nome = nome_da(arquivo).to_ascii_lowercase();
        let Some((parte, extensao)) = nome.rsplit_once('.') else { return false };
        match self.formato {
            Formato::Ps1 => matches!(extensao, "mcd" | "mcr") && cartao_de_varios_no_ps1(parte),
            Formato::Ps2 => matches!(extensao, "ps2" | "mcr" | "mcd" | "bin" | "mc2"),
            // `SRAM.raw` é a memória do console, e `NetPlayTemp`, um cartão de passagem do jogo pela internet.
            Formato::GameCube => extensao == "raw" && parte != "sram" && !parte.starts_with("netplaytemp"),
            _ => false,
        }
    }

    fn saves(&self, raiz: &Path) -> Vec<Achado> {
        let de_switch = |pasta: PathBuf, numero: u64, nome: Option<String>| {
            let (nome, steam, capa) = jogo_de_switch(numero, nome);
            Achado { pasta, nome, steam, capa }
        };
        match self.formato {
            Formato::Ryujinx => {
                let jogos = raiz.ancestors().nth(3).map(|p| p.join("games")).unwrap_or_default();
                let cheias = pastas(raiz).into_iter().filter(|p| ["0", "1"].iter().any(|n| tem_algo(&p.join(n))));
                cheias
                    .filter_map(|p| {
                        let numero = numero_no_ryujinx(&p)?;
                        let nome = nome_no_ryujinx(&jogos.join(format!("{numero:016x}")));
                        Some(de_switch(p, numero, nome))
                    })
                    .collect()
            }
            Formato::Yuzu => pastas(raiz)
                .iter()
                .flat_map(|pessoa| pastas(pessoa))
                .filter(|p| tem_algo(p))
                .filter_map(|p| Some((numero_de_switch(&nome_da(&p))?, p)))
                .map(|(numero, p)| de_switch(p, numero, None))
                .collect(),
            Formato::Sony => {
                let ux0 = (self.console == "PS Vita").then(|| raiz.ancestors().nth(3)).flatten();
                pastas(raiz)
                    .into_iter()
                    .filter(|p| tem_algo(p))
                    .filter_map(|p| {
                        let id = nome_da(&p);
                        let mut candidatos = vec![
                            p.join("PARAM.SFO"),
                            p.join("param.sfo"),
                            p.join("sce_sys/param.sfo"),
                        ];
                        if let Some(u) = ux0 {
                            candidatos.push(u.join("app").join(&id).join("sce_sys/param.sfo"));
                        }
                        let nome = candidatos
                            .into_iter()
                            .find_map(|c| std::fs::read(c).ok().and_then(|sfo| titulo_da_sony(&sfo)))
                            .or_else(|| (self.console == "PS Vita").then(|| format!("PS Vita {}", id.to_ascii_uppercase())))?;
                        let capa = (self.console == "PS3").then(|| capa_do_disco(&id)).flatten();
                        Some(Achado { pasta: p, nome, steam: None, capa })
                    })
                    .collect()
            }
            Formato::WiiU => {
                let usr = raiz.ancestors().nth(2);
                pastas(raiz)
                    .into_iter()
                    .filter(|p| hex_de_8(&nome_da(p)) && tem_algo(p))
                    .map(|p| {
                        let id = nome_da(&p).to_lowercase();
                        let (nome, capa) = jogo_de_wiiu(&p, usr, &id);
                        Achado { pasta: p, nome, steam: None, capa }
                    })
                    .collect()
            }
            Formato::Wii => pastas(raiz)
                .into_iter()
                .filter(|p| hex_de_8(&nome_da(p)) && tem_algo(&p.join("data")))
                .map(|p| {
                    let id = nome_da(&p);
                    let (nome, capa) = jogo_de_wii(&p, &id);
                    Achado { pasta: p, nome, steam: None, capa }
                })
                .collect(),
            Formato::N3ds => pastas(raiz)
                .into_iter()
                .filter(|p| hex_de_8(&nome_da(p)))
                .filter_map(|p| {
                    let save = p.join("data/00000001");
                    if !tem_algo(&save) {
                        return None;
                    }
                    let id = nome_da(&p);
                    let nome = titulo_de_3ds(&p).unwrap_or_else(|| format!("3DS {}", id.to_uppercase()));
                    Some(Achado { pasta: save, nome, steam: None, capa: None })
                })
                .collect(),
            Formato::Ps2 => saves_ps2(raiz),
            Formato::GameCube => saves_gamecube(raiz),
            Formato::Ps1 => saves_ps1(raiz),
            Formato::RetroArch => saves_retroarch(raiz),
            Formato::Ps4 => saves_ps4(raiz),
            Formato::Xbox360 => saves_xbox360(raiz),
            Formato::Portatil => saves_portatil(raiz),
        }
    }
}

/// Uma pasta de save e o jogo dela.
struct Achado {
    pasta: PathBuf,
    nome: String,
    steam: Option<u32>,
    capa: Option<String>,
}

/// A pasta de save do PS3 começa pelo código do disco, como `BLUS30443`. A terceira letra diz a região.
fn capa_do_disco(pasta: &str) -> Option<String> {
    let codigo = pasta.get(..9)?;
    let (letras, numeros) = codigo.split_at(4);
    let certo = letras.bytes().all(|b| b.is_ascii_uppercase()) && numeros.bytes().all(|b| b.is_ascii_digit());
    let lingua = match letras.as_bytes()[2] {
        b'U' => "US",
        b'E' => "EN",
        b'J' => "JA",
        _ => return None,
    };
    certo.then(|| format!("ps3/{lingua}/{codigo}"))
}

fn pastas(em: &Path) -> Vec<PathBuf> {
    let itens = std::fs::read_dir(em).into_iter().flatten().flatten();
    let mut pastas: Vec<PathBuf> =
        itens.filter(|i| i.file_type().is_ok_and(|t| t.is_dir())).map(|i| i.path()).collect();
    pastas.sort();
    pastas
}

fn arquivos(em: &Path) -> Vec<PathBuf> {
    let itens = std::fs::read_dir(em).into_iter().flatten().flatten();
    let mut arquivos: Vec<PathBuf> = itens.map(|i| i.path()).filter(|p| p.is_file()).collect();
    arquivos.sort();
    arquivos
}

/// Os emuladores criam os cartões sozinhos, e um sem saves só encheria a biblioteca. Na dúvida, não está vazio.
fn cartao_vazio(arquivo: &Path) -> bool {
    const BLOCO: usize = 0x2000;
    let mut inicio = Vec::new();
    let lido = std::fs::File::open(arquivo).and_then(|a| a.take(3 * BLOCO as u64).read_to_end(&mut inicio));
    if lido.is_err() || inicio.len() < BLOCO {
        return false;
    }
    if inicio.starts_with(b"MC") {
        // PS1: 15 fichas de 128 bytes depois da primeira. 0x51 é o começo de um save.
        return (1..16).all(|ficha| inicio[ficha * 128] != 0x51);
    }
    if inicio.iter().all(|b| *b == 0xFF) {
        return true;
    }
    // GameCube: a lista de saves e a reserva dela, com 127 fichas de 64 bytes que começam pelo código do jogo.
    let de_gc = arquivo.extension().is_some_and(|e| e.eq_ignore_ascii_case("raw"));
    de_gc
        && inicio.len() == 3 * BLOCO
        && inicio[BLOCO..].chunks(BLOCO).all(|lista| lista.chunks(64).take(127).all(|f| f[..4] == [0xFF; 4]))
}

fn cartao_de_varios_no_ps1(nome: &str) -> bool {
    nome.starts_with("shared_card") || nome.starts_with("epsxe") || matches!(nome, "card1" | "card2" | "mcd001" | "mcd002")
}

fn tem_algo(pasta: &Path) -> bool {
    std::fs::read_dir(pasta).is_ok_and(|mut i| i.next().is_some())
}

fn nome_da(pasta: &Path) -> String {
    pasta.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Os números dos jogos de Switch têm 16 algarismos e começam por 01.
fn numero_de_switch(texto: &str) -> Option<u64> {
    let ok = texto.len() == 16 && texto.starts_with("01");
    ok.then(|| u64::from_str_radix(texto, 16).ok()).flatten()
}

/// Os 8 primeiros bytes são o número do jogo. O byte 32 diz o tipo: 1 é o save de uma pessoa, e 3, o do aparelho.
fn numero_no_ryujinx(pasta: &Path) -> Option<u64> {
    let dados = std::fs::read(pasta.join("ExtraData0")).or_else(|_| std::fs::read(pasta.join("ExtraData1"))).ok()?;
    let numero = u64::from_le_bytes(dados.get(..8)?.try_into().ok()?);
    (matches!(dados.get(32)?, 1 | 3) && numero >> 56 == 1).then_some(numero)
}

/// O Ryujinx anota o título de cada jogo que já abriu.
fn nome_no_ryujinx(jogo: &Path) -> Option<String> {
    let texto = std::fs::read(jogo.join("gui/metadata.json")).ok()?;
    let dados: serde_json::Value = serde_json::from_slice(&texto).ok()?;
    limpo(dados["title"].as_str()?)
}

/// Um jogo da lista embutida de Switch, para a busca de "Adicionar jogo".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JogoDeConsole {
    pub nome: String,
    pub steam: Option<u32>,
    /// Caminho no GameTDB, como `switch/US/AAACA`.
    pub capa: Option<String>,
}

fn linha_de_switch(linha: &str) -> Option<JogoDeConsole> {
    let mut partes = linha.split('|');
    let _numero = partes.next()?;
    let nome = partes.next()?;
    let steam = partes.next()?.parse().ok();
    let capa = partes.next().filter(|c| !c.is_empty()).map(|c| format!("switch/{c}"));
    Some(JogoDeConsole { nome: nome.to_string(), steam, capa })
}

/// Busca jogos de Nintendo Switch na lista embutida: primeiro nomes iguais, depois começos, depois trechos.
pub fn buscar_switch(texto: &str, limite: usize) -> Vec<JogoDeConsole> {
    let alvo = chave(texto);
    if alvo.is_empty() {
        return Vec::new();
    }
    let mut achados: Vec<(u8, usize, JogoDeConsole)> = NOMES
        .lines()
        .filter_map(|l| {
            let jogo = linha_de_switch(l)?;
            let c = chave(&jogo.nome);
            let ordem = if c == alvo {
                0
            } else if c.starts_with(&alvo) {
                1
            } else if c.contains(&alvo) {
                2
            } else {
                return None;
            };
            Some((ordem, c.len(), jogo))
        })
        .collect();
    achados.sort_by_key(|(ordem, len, _)| (*ordem, *len));
    let mut vistos = std::collections::HashSet::new();
    achados
        .into_iter()
        .map(|(_, _, j)| j)
        .filter(|j| vistos.insert(chave(&j.nome)))
        .take(limite)
        .collect()
}

/// Procura um jogo de Nintendo Switch pelo nome exato ou normalizado.
pub fn switch_por_nome(nome: &str) -> Option<JogoDeConsole> {
    let alvo = chave(nome);
    if alvo.is_empty() {
        return None;
    }
    NOMES.lines().filter_map(linha_de_switch).find(|j| chave(&j.nome) == alvo)
}

fn linha_de_wii(linha: &str) -> Option<JogoDeConsole> {
    let mut partes = linha.split('|');
    let _codigo = partes.next()?;
    let nome = partes.next()?;
    let capa = partes.next().filter(|c| !c.is_empty()).map(|c| format!("wii/{c}"));
    Some(JogoDeConsole { nome: nome.to_string(), steam: None, capa })
}

/// Busca jogos de Nintendo Wii na lista embutida (GameTDB): primeiro nomes iguais, depois começos, depois trechos.
pub fn buscar_wii(texto: &str, limite: usize) -> Vec<JogoDeConsole> {
    let alvo = chave(texto);
    if alvo.is_empty() {
        return Vec::new();
    }
    let mut achados: Vec<(u8, usize, JogoDeConsole)> = NOMES_WII
        .lines()
        .filter_map(|l| {
            let jogo = linha_de_wii(l)?;
            let c = chave(&jogo.nome);
            let ordem = if c == alvo {
                0
            } else if c.starts_with(&alvo) {
                1
            } else if c.contains(&alvo) {
                2
            } else {
                return None;
            };
            Some((ordem, c.len(), jogo))
        })
        .collect();
    achados.sort_by_key(|(ordem, len, _)| (*ordem, *len));
    let mut vistos = std::collections::HashSet::new();
    achados
        .into_iter()
        .map(|(_, _, j)| j)
        .filter(|j| vistos.insert(chave(&j.nome)))
        .take(limite)
        .collect()
}

/// Procura um jogo de Nintendo Wii pelo nome exato ou normalizado.
pub fn wii_por_nome(nome: &str) -> Option<JogoDeConsole> {
    let alvo = chave(nome);
    if alvo.is_empty() {
        return None;
    }
    NOMES_WII.lines().filter_map(linha_de_wii).find(|j| chave(&j.nome) == alvo)
}

/// O nome da lista vem antes do que o emulador anotou, que muda com o idioma. Sem nenhum, vale o número.
fn jogo_de_switch(numero: u64, anotado: Option<String>) -> (String, Option<u32>, Option<String>) {
    let numero = format!("{numero:016x}");
    let linha = NOMES.lines().find_map(|l| l.strip_prefix(&numero)?.strip_prefix('|'));
    match linha.map(|l| l.split('|').collect::<Vec<_>>()).as_deref() {
        Some([nome, steam, capa]) => {
            (nome.to_string(), steam.parse().ok(), (!capa.is_empty()).then(|| format!("switch/{capa}")))
        }
        _ => (anotado.unwrap_or_else(|| format!("Switch {}", numero.to_uppercase())), None, None),
    }
}

/// Título em um `PARAM.SFO`: uma lista de campos, com os nomes em um lugar do arquivo e os valores em outro.
fn titulo_da_sony(sfo: &[u8]) -> Option<String> {
    let curto = |i: usize| Some(u16::from_le_bytes(sfo.get(i..i + 2)?.try_into().ok()?) as usize);
    let longo = |i: usize| Some(u32::from_le_bytes(sfo.get(i..i + 4)?.try_into().ok()?) as usize);
    if !sfo.starts_with(b"\0PSF") {
        return None;
    }
    let (nomes, valores) = (longo(8)?, longo(12)?);
    for i in 0..longo(16)?.min(64) {
        let campo = 20 + i * 16;
        let nome = sfo.get(nomes.checked_add(curto(campo)?)?..)?;
        if nome.starts_with(b"TITLE\0") {
            let inicio = valores.checked_add(longo(campo + 12)?)?;
            let valor = sfo.get(inicio..inicio.checked_add(longo(campo + 4)?)?)?;
            let fim = valor.iter().position(|b| *b == 0).unwrap_or(valor.len());
            return limpo(&String::from_utf8_lossy(&valor[..fim]));
        }
    }
    None
}

/// Sem marcas registradas, quebras de linha nem espaços repetidos.
fn limpo(nome: &str) -> Option<String> {
    let nome: String =
        nome.chars().filter(|c| !"™®©".contains(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let nome = nome.split_whitespace().collect::<Vec<_>>().join(" ");
    (!chave(&nome).is_empty()).then_some(nome)
}

fn hex_de_8(texto: &str) -> bool {
    texto.len() == 8 && texto.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Lê o título e o código GameTDB do `meta.xml` do Cemu (no save, no jogo ou na atualização).
fn jogo_de_wiiu(save: &Path, usr: Option<&Path>, id: &str) -> (String, Option<String>) {
    let mut candidatos = vec![save.join("meta/meta.xml")];
    if let Some(usr) = usr {
        candidatos.push(usr.join("title/00050000").join(id).join("meta/meta.xml"));
        candidatos.push(usr.join("title/0005000e").join(id).join("meta/meta.xml"));
    }
    for caminho in candidatos {
        let Ok(xml) = std::fs::read_to_string(caminho) else { continue };
        let nome = tag_xml(&xml, "longname_en")
            .or_else(|| tag_xml(&xml, "shortname_en"))
            .and_then(|t| limpo(&t));
        let capa = capa_do_wiiu(&xml);
        if let Some(nome) = nome {
            return (nome, capa);
        }
    }
    (format!("Wii U {}", id.to_uppercase()), None)
}

fn tag_xml(xml: &str, tag: &str) -> Option<String> {
    let abre = format!("<{tag}");
    let inicio = xml.find(&abre)?;
    let depois = &xml[inicio + abre.len()..];
    let fecha_abre = depois.find('>')?;
    let conteudo = &depois[fecha_abre + 1..];
    let fim = conteudo.find(&format!("</{tag}>"))?;
    let texto = conteudo[..fim]
        .replace("&amp;", "&")
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    (!texto.trim().is_empty()).then_some(texto)
}

/// Monta o código de 6 caracteres do GameTDB a partir de `<product_code>` (`WUP-P-ALZE`) e `<company_code>` (`0001`).
fn capa_do_wiiu(xml: &str) -> Option<String> {
    let produto = tag_xml(xml, "product_code")?;
    let jogo = produto.rsplit('-').next()?.trim();
    if jogo.len() != 4 || !jogo.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let empresa = tag_xml(xml, "company_code")?;
    let empresa = empresa.trim();
    let sufixo = empresa.get(empresa.len().checked_sub(2)?..)?;
    if !sufixo.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let lingua = match jogo.as_bytes()[3] {
        b'E' => "US",
        b'P' | b'D' | b'F' | b'I' | b'S' => "EN",
        b'J' => "JA",
        _ => "US",
    };
    Some(format!("wiiu/{lingua}/{}{}", jogo.to_uppercase(), sufixo.to_uppercase()))
}

/// Converte o diretório de 8 hex do Dolphin (`524d4745` -> `RMGE`) para o nome e a capa no GameTDB.
fn jogo_de_wii(save: &Path, id: &str) -> (String, Option<String>) {
    let prefixo = hex_para_ascii_4(id);
    if let Some(ref p) = prefixo {
        if let Some(linha) = NOMES_WII.lines().find_map(|l| l.strip_prefix(p.as_str())?.strip_prefix('|')) {
            if let Some((nome, capa)) = linha.split_once('|') {
                return (nome.to_string(), (!capa.is_empty()).then(|| format!("wii/{capa}")));
            }
        }
    }
    if let Ok(dados) = std::fs::read(save.join("data/banner.bin")) {
        if let Some(nome) = titulo_banner_wii(&dados) {
            return (nome, None);
        }
    }
    let rotulo = prefixo.unwrap_or_else(|| id.to_uppercase());
    (format!("Wii {rotulo}"), None)
}

fn hex_para_ascii_4(hex: &str) -> Option<String> {
    if !hex_de_8(hex) {
        return None;
    }
    let mut out = String::with_capacity(4);
    for i in (0..8).step_by(2) {
        let byte = u8::from_str_radix(&hex[i..i + 2], 16).ok()?;
        if !byte.is_ascii_alphanumeric() {
            return None;
        }
        out.push((byte as char).to_ascii_uppercase());
    }
    Some(out)
}

/// O `banner.bin` de um save de Wii começa por `WIBN` e guarda o título em UTF-16BE no deslocamento 0x20.
fn titulo_banner_wii(dados: &[u8]) -> Option<String> {
    if !dados.starts_with(b"WIBN") || dados.len() < 0x60 {
        return None;
    }
    let bruto = &dados[0x20..0x60];
    let unidades: Vec<u16> = bruto
        .chunks_exact(2)
        .map(|p| u16::from_be_bytes([p[0], p[1]]))
        .take_while(|&u| u != 0)
        .collect();
    limpo(&String::from_utf16_lossy(&unidades))
}

/// Procura um arquivo SMDH na pasta do jogo de 3DS e lê o título em inglês (UTF-16LE).
fn titulo_de_3ds(jogo: &Path) -> Option<String> {
    let pastas_busca = [jogo.to_path_buf(), jogo.join("content")];
    for pasta in pastas_busca {
        let Ok(itens) = std::fs::read_dir(pasta) else { continue };
        for item in itens.flatten() {
            let caminho = item.path();
            if !caminho.is_file() {
                continue;
            }
            // Nesta pasta fica também o jogo inteiro, que pode ter gigabytes. O título está logo no começo.
            let mut dados = Vec::new();
            let Ok(arquivo) = std::fs::File::open(&caminho) else { continue };
            if arquivo.take(SMDH_ATE_O_TITULO as u64).read_to_end(&mut dados).is_err() {
                continue;
            }
            if let Some(titulo) = titulo_smdh(&dados) {
                return Some(titulo);
            }
        }
    }
    None
}

/// Onde termina o título em inglês de um SMDH.
const SMDH_ATE_O_TITULO: usize = 0x388;

fn titulo_smdh(dados: &[u8]) -> Option<String> {
    // Em SMDH, o título em inglês fica no slot 1 (0x08 + 0x200 = 0x208): 128 bytes curtos + 256 bytes longos.
    if !dados.starts_with(b"SMDH") || dados.len() < SMDH_ATE_O_TITULO {
        return None;
    }
    let ler = |inicio: usize, fim: usize| {
        let unidades: Vec<u16> = dados[inicio..fim]
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .take_while(|&u| u != 0)
            .collect();
        limpo(&String::from_utf16_lossy(&unidades))
    };
    ler(0x288, SMDH_ATE_O_TITULO).or_else(|| ler(0x208, 0x288))
}

/// Extrai serial PS1/PS2 no formato `SLUS-20312`, `SCES-50366`, `SLPM-65001` etc.
fn serial_playstation(texto: &str) -> Option<(String, &'static str)> {
    let maiusc = texto.to_ascii_uppercase();
    for (i, _) in maiusc.char_indices() {
        let trecho = &maiusc[i..];
        let Some(p4) = trecho.get(..4) else { continue };
        if !matches!(p4, "SLUS" | "SCUS" | "SLES" | "SCES" | "SLPS" | "SLPM" | "SCPS" | "SLKA" | "PAPX" | "PCPX") {
            continue;
        }
        let resto = &trecho[4..];
        let digitos_inicio = resto.strip_prefix('-').or_else(|| resto.strip_prefix('_')).unwrap_or(resto);
        let digitos: String = digitos_inicio.chars().take_while(char::is_ascii_digit).collect();
        if digitos.len() == 5 {
            let lingua = match p4.as_bytes()[2] {
                b'U' => "US",
                b'E' => "EN",
                b'P' | b'K' => "JA",
                _ => "US",
            };
            return Some((format!("{p4}-{digitos}"), lingua));
        }
    }
    None
}

/// Lê o título ASCII/Shift-JIS gravado em `icon.sys` de um save de PS2 (cabeçalho `PS2D`, título em `0xC0..0x104`).
fn titulo_icon_sys(dados: &[u8]) -> Option<String> {
    if !dados.starts_with(b"PS2D") || dados.len() < 0x104 {
        return None;
    }
    let bruto = &dados[0xC0..0x104];
    let fim = bruto.iter().position(|&b| b == 0).unwrap_or(bruto.len());
    let mut texto = String::new();
    let mut i = 0;
    while i < fim {
        let b = bruto[i];
        if (0x20..0x7F).contains(&b) {
            texto.push(b as char);
            i += 1;
        } else if i + 1 < fim && b == 0x81 && bruto[i + 1] == 0x40 {
            texto.push(' ');
            i += 2;
        } else if i + 1 < fim && b == 0x82 && (0x4F..=0x58).contains(&bruto[i + 1]) {
            // Dígitos full-width Shift-JIS `０`..`９`.
            texto.push((b'0' + (bruto[i + 1] - 0x4F)) as char);
            i += 2;
        } else if i + 1 < fim && b == 0x82 && (0x60..=0x79).contains(&bruto[i + 1]) {
            // Letras maiúsculas full-width `Ａ`..`Ｚ`.
            texto.push((b'A' + (bruto[i + 1] - 0x60)) as char);
            i += 2;
        } else if i + 1 < fim && b == 0x82 && (0x81..=0x9A).contains(&bruto[i + 1]) {
            // Letras minúsculas full-width `ａ`..`ｚ`.
            texto.push((b'a' + (bruto[i + 1] - 0x81)) as char);
            i += 2;
        } else {
            i += 1;
        }
    }
    limpo(&texto)
}

/// Cartões de memória em pasta do PCSX2: `memcards/<Cartao>.ps2/BASLUS-20312...` ou direto em `memcards/BASLUS-...`.
fn saves_ps2(raiz: &Path) -> Vec<Achado> {
    let mut candidatos = Vec::new();
    for pasta in pastas(raiz) {
        if serial_playstation(&nome_da(&pasta)).is_some() {
            candidatos.push(pasta);
        } else {
            // Cartão em pasta (ex.: `Mcd001.ps2/`): olha as subpastas de jogo dentro dele.
            for sub in pastas(&pasta) {
                if serial_playstation(&nome_da(&sub)).is_some() {
                    candidatos.push(sub);
                }
            }
        }
    }
    candidatos
        .into_iter()
        .filter(|p| tem_algo(p))
        .filter_map(|p| {
            let (serial, lingua) = serial_playstation(&nome_da(&p))?;
            let nome = std::fs::read(p.join("icon.sys"))
                .ok()
                .and_then(|d| titulo_icon_sys(&d))
                .unwrap_or_else(|| format!("PS2 {serial}"));
            let capa = Some(format!("ps2/{lingua}/{serial}"));
            Some(Achado { pasta: p, nome, steam: None, capa })
        })
        .collect()
}

/// Saves `.gci` individuais do Dolphin GameCube em `GC/*/Card *`.
fn saves_gamecube(raiz: &Path) -> Vec<Achado> {
    let Ok(itens) = std::fs::read_dir(raiz) else { return Vec::new() };
    let mut arquivos: Vec<PathBuf> = itens
        .flatten()
        .map(|i| i.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gci")))
        .collect();
    arquivos.sort();
    arquivos
        .into_iter()
        .filter_map(|p| {
            let dados = std::fs::read(&p).ok()?;
            if dados.len() < 0x40 {
                return None;
            }
            let id4 = std::str::from_utf8(&dados[0..4]).ok()?;
            let maker = std::str::from_utf8(&dados[4..6]).ok()?;
            if !id4.bytes().all(|b| b.is_ascii_alphanumeric()) || !maker.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return None;
            }
            let id4_up = id4.to_ascii_uppercase();
            let id6 = format!("{id4_up}{}", maker.to_ascii_uppercase());
            let lingua = match id4_up.as_bytes()[3] {
                b'E' => "US",
                b'P' | b'D' | b'F' | b'I' | b'S' => "EN",
                b'J' => "JA",
                _ => "US",
            };
            let da_lista = NOMES_WII
                .lines()
                .find_map(|l| l.strip_prefix(id4_up.as_str())?.strip_prefix('|'))
                .and_then(|r| r.split_once('|'));
            let (nome, capa) = match da_lista {
                Some((n, c)) => (
                    n.to_string(),
                    if c.is_empty() { Some(format!("wii/{lingua}/{id6}")) } else { Some(format!("wii/{c}")) },
                ),
                None => {
                    // Nome interno no arquivo `.gci` ou no próprio nome do arquivo, limpo.
                    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
                    let limpo_stem = stem
                        .splitn(3, '-')
                        .nth(2)
                        .and_then(limpo)
                        .unwrap_or_else(|| format!("GameCube {id6}"));
                    (limpo_stem, Some(format!("wii/{lingua}/{id6}")))
                }
            };
            Some(Achado { pasta: p, nome, steam: None, capa })
        })
        .collect()
}

/// Remove tags de região/revisão como `(USA)`, `(Europe)`, `(Rev 1)`, `[!]` do nome de ROM/save.
fn limpar_nome_rom(texto: &str) -> Option<String> {
    let mut saida = String::with_capacity(texto.len());
    let mut prof_par = 0usize;
    let mut prof_col = 0usize;
    for c in texto.chars() {
        match c {
            '(' => prof_par += 1,
            ')' => prof_par = prof_par.saturating_sub(1),
            '[' => prof_col += 1,
            ']' => prof_col = prof_col.saturating_sub(1),
            _ if prof_par == 0 && prof_col == 0 => saida.push(c),
            _ => {}
        }
    }
    limpo(&saida)
}

/// Cartões de memória por jogo do DuckStation (`memcards/<Jogo ou Serial>_1.mcd`).
fn saves_ps1(raiz: &Path) -> Vec<Achado> {
    let Ok(itens) = std::fs::read_dir(raiz) else { return Vec::new() };
    let mut arquivos: Vec<PathBuf> = itens
        .flatten()
        .map(|i| i.path())
        .filter(|p| {
            p.is_file()
                && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mcd") || e.eq_ignore_ascii_case("mcr"))
        })
        .collect();
    arquivos.sort();
    arquivos
        .into_iter()
        .filter_map(|p| {
            let stem = p.file_stem()?.to_string_lossy().into_owned();
            let lower = stem.to_ascii_lowercase();
            // Os compartilhados juntam vários jogos no mesmo arquivo e têm um card próprio.
            if cartao_de_varios_no_ps1(&lower) {
                return None;
            }
            let base_nome = stem.strip_suffix("_1").or_else(|| stem.strip_suffix("_2")).unwrap_or(&stem);
            let serial_info = serial_playstation(base_nome);
            let capa = serial_info.as_ref().map(|(s, l)| format!("ps1/{l}/{s}"));
            let nome = match &serial_info {
                Some((serial, _)) => {
                    let sem_serial = base_nome.replace(serial, "");
                    limpar_nome_rom(&sem_serial)
                        .filter(|n| !chave(n).is_empty() && chave(n) != chave(serial))
                        .unwrap_or_else(|| format!("PS1 {serial}"))
                }
                None => limpar_nome_rom(base_nome)?,
            };
            Some(Achado { pasta: p, nome, steam: None, capa })
        })
        .collect()
}

const EXTENSOES_RETROARCH: [&str; 10] = ["srm", "sav", "rtc", "eep", "fla", "sra", "mpk", "mcr", "mcd", "dsv"];

/// Saves individuais do RetroArch em `saves/<core>/<Jogo>.srm` ou direto em `saves/<Jogo>.srm`.
fn saves_retroarch(raiz: &Path) -> Vec<Achado> {
    let mut arquivos = Vec::new();
    let coletar = |dir: &Path, saida: &mut Vec<PathBuf>| {
        let Ok(itens) = std::fs::read_dir(dir) else { return };
        for item in itens.flatten() {
            let p = item.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| EXTENSOES_RETROARCH.contains(&e.to_ascii_lowercase().as_str()))
            {
                saida.push(p);
            }
        }
    };
    coletar(raiz, &mut arquivos);
    for core in pastas(raiz) {
        coletar(&core, &mut arquivos);
    }
    arquivos.sort();
    arquivos
        .into_iter()
        .filter_map(|p| {
            let stem = p.file_stem()?.to_string_lossy();
            let nome = limpar_nome_rom(&stem)?;
            let capa = switch_por_nome(&nome).or_else(|| wii_por_nome(&nome)).and_then(|j| j.capa);
            Some(Achado { pasta: p, nome, steam: None, capa })
        })
        .collect()
}

/// Saves do shadPS4 em `user/savedata/<conta>/CUSAxxxxx`. Lê `param.sfo` (no save ou em `game_data`) para o título.
fn saves_ps4(raiz: &Path) -> Vec<Achado> {
    let eh_cusa = |s: &str| {
        s.len() == 9
            && s.get(..4).is_some_and(|c| c.eq_ignore_ascii_case("CUSA"))
            && s.bytes().skip(4).all(|b| b.is_ascii_digit())
    };
    let user_dir = raiz.ancestors().nth(2);
    pastas(raiz)
        .into_iter()
        .filter(|p| eh_cusa(&nome_da(p)) && tem_algo(p))
        .map(|p| {
            let id = nome_da(&p).to_ascii_uppercase();
            let mut candidatos = vec![
                p.join("param.sfo"),
                p.join("PARAM.SFO"),
                p.join("sce_sys/param.sfo"),
            ];
            for sub in pastas(&p) {
                candidatos.push(sub.join("param.sfo"));
                candidatos.push(sub.join("sce_sys/param.sfo"));
            }
            if let Some(u) = user_dir {
                candidatos.push(u.join("game_data").join(&id).join("sce_sys/param.sfo"));
            }
            let nome = candidatos
                .into_iter()
                .find_map(|c| std::fs::read(c).ok().and_then(|sfo| titulo_da_sony(&sfo)))
                .unwrap_or_else(|| format!("PS4 {id}"));
            Achado { pasta: p, nome, steam: None, capa: None }
        })
        .collect()
}

/// Saves do Xenia (Xbox 360) em `content/<perfil>/<jogo>/00000001`, ou `content/<jogo>/00000001` nas versões antigas.
/// As pastas ao lado têm outros tipos de conteúdo, como expansões e atualizações, que o jogo baixa de novo.
fn saves_xbox360(raiz: &Path) -> Vec<Achado> {
    const SAVE: &str = "00000001";
    let do_jogo = |p: PathBuf| {
        let id = nome_da(&p).to_ascii_uppercase();
        let save = p.join(SAVE);
        (hex_de_8(&id) && tem_algo(&save)).then(|| Achado {
            pasta: save,
            nome: format!("Xbox 360 {id}"),
            steam: None,
            capa: None,
        })
    };
    match do_jogo(raiz.to_path_buf()) {
        Some(antigo) => vec![antigo],
        None => pastas(raiz).into_iter().filter_map(do_jogo).collect(),
    }
}

const EXTENSOES_PORTATIL: [&str; 8] = ["sav", "dsv", "srm", "rtc", "eep", "sra", "fla", "mpk"];

/// Saves individuais de emuladores portáteis (melonDS, mGBA) em `saves/<Jogo>.sav`.
fn saves_portatil(raiz: &Path) -> Vec<Achado> {
    let Ok(itens) = std::fs::read_dir(raiz) else { return Vec::new() };
    let mut arquivos: Vec<PathBuf> = itens
        .flatten()
        .map(|i| i.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| EXTENSOES_PORTATIL.contains(&e.to_ascii_lowercase().as_str()))
        })
        .collect();
    arquivos.sort();
    arquivos
        .into_iter()
        .filter_map(|p| {
            let stem = p.file_stem()?.to_string_lossy();
            let nome = limpar_nome_rom(&stem)?;
            Some(Achado { pasta: p, nome, steam: None, capa: None })
        })
        .collect()
}
