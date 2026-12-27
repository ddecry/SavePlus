//! Base embutida com os locais de save conhecidos (vem do manifesto do Ludusavi).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::Read;

use serde::Deserialize;

/// Jogos com o progresso na conta do jogador, códigos da Microsoft Store e capas de console no GameTDB.
static NA_CONTA: &str = include_str!("../../assets/data/online-only.txt");
static LOJAS: &str = include_str!("../../assets/data/store-covers.txt");
static CONSOLES: &str = include_str!("../../assets/data/console-covers.txt");

static DADOS: &[u8] = include_bytes!("../../assets/data/saves.json.gz");

/// Nome, id da Steam, pastas de instalação, saves no Windows, uso do Registro, saves no Mac e lojas com o save na nuvem.
#[derive(Deserialize)]
struct Linha<'a>(
    #[serde(borrow)] Emprestado<'a>,
    u32,
    #[serde(borrow)] Vec<Emprestado<'a>>,
    #[serde(borrow)] Vec<Emprestado<'a>>,
    u8,
    #[serde(borrow)] Vec<Emprestado<'a>>,
    u8,
);

/// Texto da base. Quase todos apontam para o arquivo já aberto, sem uma cópia para cada um.
pub type Texto = Cow<'static, str>;

#[derive(Deserialize)]
struct Emprestado<'a>(#[serde(borrow)] Cow<'a, str>);

fn soltar(textos: Vec<Emprestado<'static>>) -> Vec<Texto> {
    textos.into_iter().map(|t| t.0).collect()
}

/// Um conjunto de lojas, com um bit para cada uma, como em `scripts/build_saves.py`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Lojas(pub u8);

impl Lojas {
    pub fn tem(self, loja: &str) -> bool {
        let bit = match loja {
            "Steam" => 1,
            "Epic" => 2,
            "GOG" => 4,
            _ => 0,
        };
        self.0 & bit != 0
    }
}

#[derive(Debug, Clone, Default)]
pub struct Entrada {
    pub nome: Texto,
    pub steam: Option<u32>,
    pub pastas: Vec<Texto>,
    pub caminhos: Vec<Texto>,
    pub registro: bool,
    /// O progresso fica na conta do jogador, e não no computador.
    pub na_conta: bool,
    /// Lojas que guardam o save deste jogo na nuvem delas.
    pub na_nuvem: Lojas,
    /// Código na Microsoft Store, de onde vem a capa de quem não está na Steam.
    pub microsoft: Option<Texto>,
    /// Lugar da capa no GameTDB (ex.: `wiiu/US/NANE`), para jogos fora da Steam e da Microsoft Store.
    pub console: Option<Texto>,
}

pub struct Base {
    pub jogos: Vec<Entrada>,
    /// As chaves de todos os jogos em um texto só, na ordem da lista, com o fim de cada uma ao lado.
    chaves: String,
    fins: Vec<u32>,
    por_chave: Indice,
    /// Nomes exatos, porque uns poucos jogos só diferem em espaços ou sinais, como "Counterspell" e "Counter Spell".
    por_escrito: Indice,
    /// Chave própria dos jogos que dividem as mesmas letras com outro que vem antes na base.
    separados: HashMap<Texto, String>,
    por_steam: Vec<(u32, u32)>,
    por_pasta: Indice,
}

/// Resumos de textos em ordem, com o lugar do jogo. Ocupa bem menos memória que guardar cada texto de novo.
#[derive(Default)]
struct Indice(Vec<(u64, u32)>);

impl Indice {
    fn novo(mut pares: Vec<(u64, u32)>) -> Self {
        // Entre iguais, vale o jogo que vem antes na base.
        pares.sort_unstable();
        pares.dedup_by_key(|p| p.0);
        pares.shrink_to_fit();
        Self(pares)
    }

    fn achar(&self, texto: &str) -> Option<usize> {
        let alvo = resumo(texto);
        self.0.binary_search_by_key(&alvo, |p| p.0).ok().map(|i| self.0[i].1 as usize)
    }
}

fn resumo(texto: &str) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    BuildHasherDefault::<DefaultHasher>::default().hash_one(texto)
}

/// Reduz um nome ao que importa para comparar: letras e números, sem maiúsculas.
pub fn chave(nome: &str) -> String {
    nome.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

impl Base {
    pub fn embutida() -> Self {
        let mut texto = String::new();
        flate2::read::GzDecoder::new(DADOS)
            .read_to_string(&mut texto)
            .expect("a base embutida é gerada junto com o programa");
        // A base dura o tempo todo do app, então os textos dela podem apontar direto para este.
        let texto: &'static str = Box::leak(texto.into_boxed_str());
        let linhas_de = |t: &'static str| t.lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
        let na_conta: HashSet<&str> = linhas_de(NA_CONTA).collect();
        let lojas: HashMap<&str, &'static str> = linhas_de(LOJAS).filter_map(|l| l.split_once(" | ")).collect();
        let consoles: HashMap<&str, &'static str> = linhas_de(CONSOLES).filter_map(|l| l.split_once(" | ")).collect();
        let linhas: Vec<Linha> = serde_json::from_str(texto).expect("a base embutida é gerada junto com o programa");
        Self::nova(
            linhas
                .into_iter()
                .map(|Linha(nome, steam, pastas, windows, registro, mac, na_nuvem)| Entrada {
                    na_conta: na_conta.contains(&*nome.0),
                    microsoft: lojas.get(&*nome.0).map(|c| Texto::Borrowed(c)),
                    console: consoles.get(&*nome.0).map(|c| Texto::Borrowed(c)),
                    nome: nome.0,
                    steam: (steam != 0).then_some(steam),
                    pastas: soltar(pastas),
                    caminhos: soltar(if cfg!(target_os = "macos") { mac } else { windows }),
                    na_nuvem: Lojas(na_nuvem),
                    registro: registro != 0 && !cfg!(target_os = "macos"),
                })
                .collect(),
        )
    }

    pub fn nova(jogos: Vec<Entrada>) -> Self {
        let (mut chaves, mut fins) = (String::new(), Vec::with_capacity(jogos.len()));
        let (mut por_chave, mut por_escrito, mut por_pasta) = (Vec::new(), Vec::new(), Vec::new());
        let mut por_steam = Vec::new();
        for (i, jogo) in (0..).zip(&jogos) {
            let chave = chave(&jogo.nome);
            por_escrito.push((resumo(&jogo.nome), i));
            if !chave.is_empty() {
                por_chave.push((resumo(&chave), i));
            }
            por_steam.extend(jogo.steam.map(|id| (id, i)));
            por_pasta.extend(jogo.pastas.iter().map(|p| (resumo(&p.to_lowercase()), i)));
            chaves.push_str(&chave);
            fins.push(chaves.len() as u32);
        }
        por_steam.sort_unstable();
        por_steam.dedup_by_key(|p| p.0);
        por_steam.shrink_to_fit();
        chaves.shrink_to_fit();
        let mut base = Self {
            jogos,
            chaves,
            fins,
            por_chave: Indice::novo(por_chave),
            por_escrito: Indice::novo(por_escrito),
            separados: HashMap::new(),
            por_steam,
            por_pasta: Indice::novo(por_pasta),
        };
        base.separados = base.separar();
        base
    }

    fn chave_de(&self, i: usize) -> &str {
        let inicio = if i == 0 { 0 } else { self.fins[i - 1] as usize };
        &self.chaves[inicio..self.fins[i] as usize]
    }

    /// Dá uma chave própria aos jogos diferentes que têm as mesmas letras.
    fn separar(&self) -> HashMap<Texto, String> {
        let mut separados = HashMap::new();
        let mut identidades: HashMap<String, String> = HashMap::new();
        let primeiro = |i: usize| self.por_chave.achar(self.chave_de(i)).unwrap_or(i);
        // Só quem divide a chave com outro jogo precisa de conta.
        let repetidos: HashSet<usize> =
            (0..self.jogos.len()).map(|i| (i, primeiro(i))).filter(|(i, p)| i != p).map(|(_, p)| p).collect();
        for (i, jogo) in self.jogos.iter().enumerate() {
            let chave = self.chave_de(i);
            if chave.is_empty() || !repetidos.contains(&primeiro(i)) {
                continue;
            }
            // O mesmo número da Steam é o mesmo jogo. Nomes que só mudam em maiúsculas também ficam juntos, porque
            // no Windows e no Mac as cópias dos dois cairiam na mesma pasta.
            let minusculo = jogo.nome.to_lowercase();
            let identidade = identidades.entry(minusculo.clone()).or_insert_with(|| {
                if self.jogos[primeiro(i)].steam == jogo.steam {
                    return chave.to_string();
                }
                format!("{chave}~{}", jogo.steam.map_or(minusculo, |id| id.to_string()))
            });
            if identidade != chave {
                separados.insert(jogo.nome.clone(), identidade.clone());
            }
        }
        separados
    }

    /// Identidade do jogo no app. Igual a `library::chave_do_jogo`, menos para jogos diferentes de nome quase igual.
    pub fn chave_do_jogo(&self, nome: &str) -> String {
        self.separados.get(nome).cloned().unwrap_or_else(|| crate::library::chave_do_jogo(nome))
    }

    pub fn por_nome(&self, nome: &str) -> Option<&Entrada> {
        self.por_escrito.achar(nome).or_else(|| self.por_chave.achar(&chave(nome))).map(|i| &self.jogos[i])
    }

    pub fn por_steam(&self, id: u32) -> Option<&Entrada> {
        self.por_steam.binary_search_by_key(&id, |p| p.0).ok().map(|i| &self.jogos[self.por_steam[i].1 as usize])
    }

    /// Procura pelo nome da pasta de instalação e, se não achar, pelo nome do jogo.
    pub fn por_pasta(&self, pasta: &str) -> Option<&Entrada> {
        self.por_pasta.achar(&pasta.to_lowercase()).map(|i| &self.jogos[i]).or_else(|| self.por_nome(pasta))
    }

    /// Busca para o t!("Adicionar jogo"): primeiro nomes iguais, depois começos, depois trechos.
    pub fn buscar(&self, texto: &str, limite: usize) -> Vec<&Entrada> {
        let alvo = chave(texto);
        if alvo.is_empty() {
            return Vec::new();
        }
        let mut achados: Vec<(u8, usize, usize)> = self
            .jogos
            .iter()
            .enumerate()
            .filter_map(|(i, _)| {
                let c = self.chave_de(i);
                let ordem = if c == alvo {
                    0
                } else if c.starts_with(&alvo) {
                    1
                } else if c.contains(&alvo) {
                    2
                } else {
                    return None;
                };
                Some((ordem, c.len(), i))
            })
            .collect();
        achados.sort_unstable();
        achados.into_iter().take(limite).map(|(_, _, i)| &self.jogos[i]).collect()
    }
}
