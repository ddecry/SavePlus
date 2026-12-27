//! Acha o save de um jogo cujo lugar ninguém sabe.
//!
//! Primeiro, pelas pastas que têm o número dele na Steam ou o nome. Depois, pelo que muda no disco com ele aberto.
//! Quando os dois sinais batem, a pasta é usada sem perguntar, porque fazer backup só lê. Na dúvida, a pessoa decide.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use walkdir::WalkDir;

use crate::database::{Base, Entrada, chave};
use crate::library::Jogo;
use crate::paths::{Ambiente, depois_de};
use crate::processes;

/// Quantas sugestões cabem na tela sem virar uma lista para decifrar.
const LIMITE: usize = 3;
const FUNDURA: usize = 6;
/// Arquivos e pastas olhados em cada pasta de programa.
const ITENS: usize = 5000;

/// Pastas que mudam o tempo todo e nunca são o save.
const RUIDO: [&str; 16] = [
    "cache",
    "caches",
    "logs",
    "log",
    "temp",
    "tmp",
    "crashes",
    "crashdumps",
    "crashpad",
    "gpucache",
    "shadercache",
    "webcache",
    "code cache",
    "analytics",
    "telemetry",
    "cef",
];
/// Donos que não são jogos.
const DE_OUTROS: [&str; 14] = [
    "microsoft",
    "packages",
    "google",
    "mozilla",
    "apple",
    "steam",
    "discord",
    "nvidia",
    "nvidia corporation",
    "amd",
    "meussaves",
    "epicgameslauncher",
    "crashreporter",
    "addressbook",
];
/// Conquistas, números e opções não são o progresso, então não fazem de uma pasta um save.
const NAO_E_SAVE: [&str; 8] =
    ["achiev", "conquista", "stats", "setting", "config", "option", "leaderboard", "playtime"];
const EXTENSOES_DE_TEXTO: [&str; 8] = ["", "json", "ini", "xml", "txt", "cfg", "conf", "vdf"];
const DE_SAVE: [&str; 7] = ["sav", "save", "slot", "profile", "savegame", "es3", "sl2"];

/// Arquivos que mudam com o jogo aberto e não são o save.
const EXTENSOES_DE_RUIDO: [&str; 14] =
    ["log", "tmp", "temp", "png", "jpg", "jpeg", "bmp", "webp", "mp4", "dmp", "mdmp", "etl", "lock", "pma"];
/// Limite de mudanças lembradas de cada partida.
const MUDANCAS: usize = 4000;
/// Mudanças seguidas dentro deste tempo contam como uma gravação só.
const MESMA_GRAVACAO: Duration = Duration::from_secs(10);

fn em(lista: &[&str], nome: &std::ffi::OsStr) -> bool {
    lista.contains(&nome.to_string_lossy().to_lowercase().as_str())
}

fn texto(caminho: &Path) -> String {
    caminho.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Onde os jogos costumam gravar neste sistema.
fn raizes(amb: &Ambiente) -> Vec<PathBuf> {
    // No Mac, olhar Documentos faria o sistema pedir permissão.
    let mut raizes = if cfg!(target_os = "macos") {
        vec![amb.home.join("Library/Application Support")]
    } else {
        vec![
            amb.appdata.clone(),
            amb.local_appdata.clone(),
            amb.local_appdata.with_file_name("LocalLow"),
            amb.documentos.join("My Games"),
            amb.documentos.clone(),
            amb.home.join("Saved Games"),
            amb.programdata.clone(),
            amb.publico.join("Documents"),
        ]
    };
    // O que a Steam sincroniza de cada conta deste PC, uma pasta por jogo.
    raizes.extend(
        amb.steam.iter().flat_map(|s| {
            std::fs::read_dir(s.join("userdata")).into_iter().flatten().flatten().map(|conta| conta.path())
        }),
    );
    raizes.retain(|r| r.is_absolute());
    raizes
}

/// Pasta de um programa que não é jogo, ou que muda o tempo todo.
fn de_programa(nome: &std::ffi::OsStr) -> bool {
    let texto = nome.to_string_lossy();
    em(&DE_OUTROS, nome) || em(&RUIDO, nome) || texto.starts_with("com.apple.") || processes::comum(&texto)
}

/// Uma pasta que, dentro da instalação de um jogo, só pode ser a do save: `Saves`, `SaveData`, `SavesDir`.
fn pasta_de_save(nome: &str) -> bool {
    let nome = chave(nome);
    nome.contains("save") && !nome.contains("saver")
}

fn com_nome_de_save(texto: &str) -> bool {
    let texto = texto.to_lowercase();
    DE_SAVE.iter().any(|s| texto.contains(s))
}

fn arquivos(pasta: &Path) -> impl Iterator<Item = walkdir::DirEntry> {
    let itens = WalkDir::new(pasta).max_depth(FUNDURA).into_iter();
    let itens = itens.filter_entry(|i| i.depth() == 0 || !em(&RUIDO, i.file_name()));
    let itens = itens.flatten().take(ITENS).filter(|i| i.file_type().is_file() && !so_apoio(i.path()));
    itens.filter(|i| i.metadata().is_ok_and(|m| m.len() > 0))
}

/// Um arquivo que o jogo ou a loja grava ao lado do save, sem nada do progresso: conquistas, opções, registros, fotos.
fn so_apoio(arquivo: &Path) -> bool {
    let nome = arquivo.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let extensao = arquivo.extension().unwrap_or_default();
    em(&EXTENSOES_DE_RUIDO, extensao)
        || em(&EXTENSOES_DE_TEXTO, extensao) && NAO_E_SAVE.iter().any(|n| nome.contains(n))
}

fn tem_arquivo(pasta: &Path) -> bool {
    arquivos(pasta).next().is_some()
}

/// Há algo com nome de save na pasta ou dentro dela.
fn parece_save(pasta: &Path) -> bool {
    let mae = pasta.parent().unwrap_or(pasta);
    arquivos(pasta).any(|i| com_nome_de_save(&i.path().strip_prefix(mae).unwrap_or(i.path()).to_string_lossy()))
}

/// Se só uma das pastas de dentro tem nome de save, é ela. Senão, vale a pasta toda.
fn so_o_save(pasta: &Path) -> PathBuf {
    // Em uma pasta com o número da Steam, o que vale fica em `remote`.
    let remota = pasta.join("remote");
    if numero(&texto(pasta)).is_some() && tem_arquivo(&remota) {
        return remota;
    }
    let itens = std::fs::read_dir(pasta).into_iter().flatten().flatten().map(|i| i.path());
    let mut de_save = itens.filter(|p| texto(p).to_lowercase().contains("save") && p.is_dir() && tem_arquivo(p));
    match (de_save.next(), de_save.next()) {
        // Uma pasta que só se chama "Saved Games" não diz de quem é, e o resto do app não aceita.
        (Some(p), None) if texto(&p).to_lowercase() != "saved games" => p,
        _ => pasta.to_path_buf(),
    }
}

/// Uma pasta que pode ser o save. `forte` diz se dá para usar sem perguntar.
#[derive(Debug, Clone, PartialEq)]
pub struct Pista {
    pub pasta: PathBuf,
    pub forte: bool,
}

/// As pastas dos lugares comuns, pelo número na Steam e pelo nome. Lê só os nomes, sem abrir nada.
#[derive(Default)]
pub struct Indice {
    por_numero: BTreeMap<u32, Vec<PathBuf>>,
    por_nome: HashMap<String, Vec<PathBuf>>,
    /// Pastas que a base liga a um jogo só, por quem fez e pelo nome, mesmo que ele se chame de outro jeito.
    por_dono: BTreeMap<usize, Vec<PathBuf>>,
}

/// As duas primeiras pastas de um caminho da base, quase sempre quem fez e o jogo: "OtherTales" e "Tick Tock".
fn rastro(caminho: &str) -> Option<String> {
    let (marca, resto) = caminho.strip_prefix('<')?.split_once(">/")?;
    if matches!(marca, "base" | "root") {
        return None;
    }
    let mut partes = resto.split('/').peekable();
    for comum in [&["AppData", "Library"][..], &["Local", "LocalLow", "Roaming", "Application Support"], &["My Games"]]
    {
        partes.next_if(|p| comum.contains(p));
    }
    let (quem, nome) = (partes.next()?, partes.next()?);
    let inteiro = |p: &str| !p.contains(['<', '*', '(']) && !chave(p).is_empty();
    (inteiro(quem) && inteiro(nome)).then(|| format!("{}/{}", chave(quem), chave(nome)))
}

/// O jogo de cada rastro. Os que servem para mais de um jogo ficam de fora.
fn rastros(base: &Base) -> HashMap<String, usize> {
    let mut donos: HashMap<String, Option<usize>> = HashMap::new();
    for (i, jogo) in base.jogos.iter().enumerate() {
        for rastro in jogo.caminhos.iter().filter_map(|c| rastro(c)) {
            let dono = donos.entry(rastro).or_insert(Some(i));
            if *dono != Some(i) {
                *dono = None;
            }
        }
    }
    donos.into_iter().filter_map(|(r, dono)| Some((r, dono?))).collect()
}

impl Indice {
    pub fn novo(amb: &Ambiente, base: &Base) -> Self {
        let mut indice = Self::default();
        let rastros = rastros(base);
        let raizes = raizes(amb);
        for raiz in &raizes {
            // Em Documentos Públicos, o número costuma ficar mais fundo.
            let publica = !amb.publico.as_os_str().is_empty() && raiz.starts_with(&amb.publico);
            let mut itens = WalkDir::new(raiz).min_depth(1).max_depth(if publica { 3 } else { 2 }).into_iter();
            while let Some(item) = itens.next() {
                let Ok(item) = item else { continue };
                if !item.file_type().is_dir() {
                    continue;
                }
                if raizes.iter().any(|r| r == item.path()) || de_programa(item.file_name()) && !publica {
                    itens.skip_current_dir();
                    continue;
                }
                let nome = item.file_name().to_string_lossy();
                if let Some(numero) = numero(&nome) {
                    indice.por_numero.entry(numero).or_default().push(item.path().to_path_buf());
                    itens.skip_current_dir();
                } else {
                    let quem = item.path().parent().filter(|p| p != raiz).map(|p| chave(&texto(p)));
                    if let Some(dono) = quem.and_then(|q| rastros.get(&format!("{q}/{}", chave(&nome)))) {
                        indice.por_dono.entry(*dono).or_default().push(item.path().to_path_buf());
                    }
                    indice.por_nome.entry(chave(&nome)).or_default().push(item.path().to_path_buf());
                }
            }
        }
        indice
    }

    /// Os jogos da base com o número em alguma pasta, ou com o nome, quando ele não serve para outra coisa.
    pub fn jogos<'a>(&self, base: &'a Base) -> Vec<&'a Entrada> {
        let numeros = self.por_numero.keys().filter_map(|n| base.por_steam(*n));
        // A pasta que a base diz ser de um jogo não conta para outro que só tem o nome dela.
        let donas: Vec<&PathBuf> = self.por_dono.values().flatten().collect();
        let livres = self.por_nome.iter().filter(|(_, pastas)| pastas.iter().any(|p| !donas.contains(&p)));
        let nomes = livres.map(|(n, _)| n).filter(|n| n.chars().count() >= 6).filter_map(|n| base.por_nome(n));
        let donos = self.por_dono.keys().map(|i| &base.jogos[*i]);
        numeros.chain(donos).chain(nomes.filter(|e| e.steam.is_some())).collect()
    }

    /// O save de um jogo, da melhor pista para a pior. `aqui` diz que ele está instalado ou já foi visto aberto.
    pub fn pistas(
        &self,
        base: &Base,
        jogo: &str,
        steam: Option<u32>,
        instalado: Option<&Path>,
        aqui: bool,
    ) -> Vec<Pista> {
        let nomes = nomes(base, jogo);
        let mut pistas = Vec::new();
        let dono = base.por_nome(jogo).and_then(|e| base.jogos.iter().position(|j| std::ptr::eq(j, e)));
        for pasta in dono.and_then(|i| self.por_dono.get(&i)).into_iter().flatten().filter(|p| parece_save(p)) {
            pistas.push(Pista { pasta: so_o_save(pasta), forte: true });
        }
        for pasta in steam.and_then(|id| self.por_numero.get(&id)).into_iter().flatten() {
            if tem_arquivo(pasta) {
                // Um número curto pode ser qualquer coisa.
                let forte = texto(pasta).len() >= 4 && parece_save(pasta);
                pistas.push(Pista { pasta: so_o_save(pasta), forte });
            }
        }
        for pasta in nomes.iter().filter(|n| n.chars().count() >= 4).filter_map(|n| self.por_nome.get(n)).flatten() {
            if parece_save(pasta) {
                pistas.push(Pista { pasta: so_o_save(pasta), forte: aqui });
            }
        }
        if pistas.is_empty() && aqui {
            // Um nome parecido, como "Jogo_6" ou "Jogo Edição Final", só serve para perguntar.
            let parecidas = self.por_nome.iter().filter(|(p, _)| nomes.iter().any(|n| parecidos(n, p)));
            for pasta in parecidas.flat_map(|(_, pastas)| pastas).filter(|p| parece_save(p)) {
                pistas.push(Pista { pasta: so_o_save(pasta), forte: false });
            }
        }
        if let Some(instalado) = instalado {
            let dentro = WalkDir::new(instalado).min_depth(1).max_depth(3).into_iter().flatten().take(ITENS);
            let de_save =
                |i: &walkdir::DirEntry| i.file_type().is_dir() && pasta_de_save(&i.file_name().to_string_lossy());
            let mut achadas: Vec<PathBuf> =
                dentro.filter(de_save).map(|i| i.into_path()).filter(|p| tem_arquivo(p)).collect();
            achadas.dedup_by(|dentro, fora| dentro.starts_with(fora));
            let unica = achadas.len() == 1;
            pistas.extend(achadas.into_iter().map(|pasta| Pista { pasta, forte: unica }));
        }
        // Com mais de uma pasta igualmente boa, vale a que mudou por último.
        pistas.sort_by_cached_key(|p| {
            let mexido = arquivos(&p.pasta).filter_map(|i| i.metadata().ok()?.modified().ok()).max();
            std::cmp::Reverse((p.forte, mexido))
        });
        pistas
    }
}

/// Um nome começa com o outro, e a parte igual é grande o bastante para não ser acaso.
fn parecidos(a: &str, b: &str) -> bool {
    let (curto, longo) = if a.len() < b.len() { (a, b) } else { (b, a) };
    curto.chars().count() >= 7 && longo.starts_with(curto)
}

/// Número de um jogo na Steam, se o nome da pasta for só isso.
fn numero(nome: &str) -> Option<u32> {
    let ok = nome.len() >= 3 && nome.bytes().all(|b| b.is_ascii_digit());
    ok.then(|| nome.parse().ok()).flatten()
}

/// Os nomes de pasta que um jogo usa, já reduzidos para comparar.
pub fn nomes(base: &Base, nome: &str) -> Vec<String> {
    let pastas = base.por_nome(nome).map(|e| e.pastas.as_slice()).unwrap_or_default();
    let mut nomes: Vec<String> = std::iter::once(nome).chain(pastas.iter().map(|p| p.as_ref())).map(chave).collect();
    nomes.sort();
    nomes.dedup();
    nomes.retain(|n| !n.is_empty() && !processes::comum(n));
    nomes
}

struct Mudanca {
    vezes: u32,
    ultima: SystemTime,
}

type Mudancas = Arc<Mutex<HashMap<PathBuf, Mudanca>>>;

/// O que os lugares comuns ganham de novo enquanto um jogo está aberto.
///
/// No Windows, o sistema avisa cada mudança e nada é relido. Nos outros, `varrer` olha as datas de vez em quando.
pub struct Olheiro {
    nomes: Vec<String>,
    steam: Option<u32>,
    instalado: Option<PathBuf>,
    raizes: Vec<PathBuf>,
    desde: SystemTime,
    mudancas: Mudancas,
    #[cfg(windows)]
    _avisos: Option<notify::RecommendedWatcher>,
}

impl Olheiro {
    pub fn novo(amb: &Ambiente, base: &Base, jogo: &Jogo, desde: SystemTime) -> Self {
        let instalado = jogo.pasta.clone().filter(|p| !amb.ampla_demais(p));
        let mut raizes = raizes(amb);
        raizes.retain(|r| r.is_dir());
        raizes.extend(instalado.clone());
        let mudancas = Mudancas::default();
        Self {
            nomes: nomes(base, &jogo.nome),
            steam: jogo.steam,
            desde,
            #[cfg(windows)]
            _avisos: avisos_do_sistema(&raizes, instalado.as_ref(), &mudancas),
            instalado,
            raizes,
            mudancas,
        }
    }

    /// Anota uma mudança que o sistema contou ou que `varrer` achou.
    pub fn anotar(&self, arquivo: &Path, quando: SystemTime) {
        anotar(&self.raizes, self.instalado.as_ref(), &self.mudancas, arquivo, quando);
    }

    /// O sistema não está avisando as mudanças, então é preciso olhar as datas.
    pub fn precisa_varrer(&self) -> bool {
        #[cfg(windows)]
        return self._avisos.is_none();
        #[cfg(not(windows))]
        true
    }

    /// Olha as datas dos arquivos nos lugares comuns, com um limite por programa.
    pub fn varrer(&self) {
        for raiz in &self.raizes {
            if Some(raiz) == self.instalado.as_ref() {
                self.varrer_pasta(raiz);
                continue;
            }
            for item in std::fs::read_dir(raiz).into_iter().flatten().flatten() {
                // `file_type` não segue atalhos, então eles ficam de fora.
                let olhar = item.file_type().is_ok_and(|t| t.is_dir()) && !de_programa(&item.file_name());
                if olhar && !self.raizes.contains(&item.path()) {
                    self.varrer_pasta(&item.path());
                }
            }
        }
    }

    fn varrer_pasta(&self, pasta: &Path) {
        for item in arquivos(pasta) {
            if let Some(quando) = item.metadata().ok().and_then(|m| m.modified().ok()).filter(|q| *q >= self.desde) {
                self.anotar(item.path(), quando);
            }
        }
    }

    /// O que as mudanças dizem até agora, da melhor pista para a pior.
    pub fn pistas(&self, amb: &Ambiente) -> Vec<Pista> {
        // Com o nome de quem é dono: a pasta do jogo, se houver, ou a do programa.
        let mut grupos: BTreeMap<PathBuf, (bool, Vec<(PathBuf, u32)>)> = BTreeMap::new();
        let mudancas: Vec<(PathBuf, u32)> = {
            let guarda = self.mudancas.lock().expect("anotar uma mudança não entra em pânico");
            guarda.iter().map(|(p, m)| (p.clone(), m.vezes)).collect()
        };
        for (arquivo, vezes) in mudancas.into_iter().filter(|(p, _)| p.metadata().is_ok_and(|m| m.len() > 0)) {
            let Some(raiz) = raiz_de(&self.raizes, &arquivo) else { continue };
            let entre: Vec<&Path> = arquivo.ancestors().skip(1).take_while(|p| *p != raiz).collect();
            let meu = |p: &&&Path| {
                let nome = texto(p);
                let reduzido = chave(&nome);
                self.nomes.iter().any(|n| *n == reduzido || parecidos(n, &reduzido))
                    || self.steam.is_some() && numero(&nome) == self.steam
            };
            // De fora para dentro: a primeira com o nome do jogo reúne tudo o que é dele.
            let do_jogo = entre.iter().rev().find(meu);
            let dono = do_jogo.or(entre.last()).map_or(raiz.as_path(), |p| *p);
            let grupo = grupos.entry(dono.to_path_buf()).or_default();
            grupo.0 = do_jogo.is_some();
            grupo.1.push((arquivo, vezes));
        }
        // Quase tudo o que está nestas pastas é de jogos.
        let so_de_jogos = |dono: &Path| {
            let nomes = ["locallow", "saved games", "my games"];
            raiz_de(&self.raizes, dono).is_some_and(|r| nomes.contains(&texto(r).to_lowercase().as_str()))
        };
        let mut achadas: Vec<(u32, Pista)> = Vec::new();
        for (dono, (do_jogo, arquivos)) in grupos {
            let instalado = self.instalado.as_ref().is_some_and(|i| dono.starts_with(i));
            if do_jogo && !instalado {
                let save = so_o_save(&dono);
                let pasta = if arquivos.iter().any(|(a, _)| a.starts_with(&save)) { save } else { dono };
                let nota = 8 + u32::from(arquivos.iter().any(|(a, _)| com_nome_de_save(&a.to_string_lossy())));
                achadas.push((nota, Pista { pasta, forte: true }));
                continue;
            }
            let mae = dono.parent().unwrap_or(&dono);
            let de_save = |a: &Path| com_nome_de_save(&a.strip_prefix(mae).unwrap_or(a).to_string_lossy());
            let vale_tudo = so_de_jogos(&dono) && !arquivos.iter().any(|(a, _)| de_save(a));
            let mut escolhidos = arquivos.iter().filter(|(a, _)| vale_tudo || de_save(a));
            let Some((primeiro, vezes)) = escolhidos.next() else { continue };
            let mut comum = primeiro.parent().unwrap_or(primeiro).to_path_buf();
            let mut repete = *vezes > 1;
            for (arquivo, vezes) in escolhidos {
                comum = em_comum(&comum, arquivo.parent().unwrap_or(arquivo));
                repete |= *vezes > 1;
            }
            let fim = comum.ancestors().filter(|p| p.starts_with(&dono)).filter(|p| pasta_de_save(&texto(p))).last();
            let com_nome = fim.filter(|p| instalado || *p != dono).map(Path::to_path_buf);
            let forte = instalado && com_nome.is_some();
            let mut pasta = com_nome.unwrap_or(comum);
            // Solto na pasta do jogo, o save é só o arquivo.
            if Some(&pasta) == self.instalado.as_ref() && arquivos.iter().filter(|(a, _)| de_save(a)).count() == 1 {
                pasta = primeiro.clone();
            }
            if Some(&pasta) != self.instalado.as_ref() {
                achadas.push((u32::from(forte) * 4 + u32::from(repete) * 2, Pista { pasta, forte }));
            }
        }
        achadas.retain(|(_, p)| !amb.ampla_demais(&p.pasta) && !self.raizes.contains(&p.pasta));
        achadas.sort_by_key(|(nota, _)| std::cmp::Reverse(*nota));
        // Se um deles é certo, os outros são coincidência de programas abertos ao mesmo tempo.
        if achadas.first().is_some_and(|(_, p)| p.forte) {
            achadas.truncate(1);
        }
        achadas.into_iter().map(|(_, p)| p).take(LIMITE).collect()
    }
}

/// A raiz mais funda que contém o arquivo.
fn raiz_de<'a>(raizes: &'a [PathBuf], arquivo: &Path) -> Option<&'a PathBuf> {
    let dentro = raizes.iter().filter(|r| depois_de(arquivo, r).is_some_and(|resto| !resto.is_empty()));
    dentro.max_by_key(|r| r.components().count())
}

fn interessa(raizes: &[PathBuf], instalado: Option<&PathBuf>, arquivo: &Path) -> bool {
    let Some(raiz) = raiz_de(raizes, arquivo) else { return false };
    let Some(dentro) = depois_de(arquivo, raiz) else { return false };
    let solto = Some(raiz) == instalado;
    let extensao = arquivo.extension().unwrap_or_default();
    // Um arquivo solto em uma pasta comum não diz de quem é. Na do jogo, diz.
    (dentro.len() > 1 || solto)
        && !em(&EXTENSOES_DE_RUIDO, extensao)
        && !de_programa(dentro[0].as_ref())
        && !dentro.iter().any(|p| em(&RUIDO, p.as_ref()))
}

fn anotar(raizes: &[PathBuf], instalado: Option<&PathBuf>, mudancas: &Mudancas, arquivo: &Path, quando: SystemTime) {
    if !interessa(raizes, instalado, arquivo) {
        return;
    }
    let mut mudancas = mudancas.lock().expect("anotar uma mudança não entra em pânico");
    let cheio = mudancas.len() >= MUDANCAS;
    match mudancas.get_mut(arquivo) {
        Some(m) => {
            if quando.duration_since(m.ultima).is_ok_and(|d| d >= MESMA_GRAVACAO) {
                m.vezes += 1;
                m.ultima = quando;
            }
        }
        None if cheio => {}
        None => {
            mudancas.insert(arquivo.to_path_buf(), Mudanca { vezes: 1, ultima: quando });
        }
    }
}

/// Pede ao Windows para contar o que muda nas raízes. `None` se ele não puder, e aí `varrer` cuida.
#[cfg(windows)]
fn avisos_do_sistema(
    raizes: &[PathBuf],
    instalado: Option<&PathBuf>,
    mudancas: &Mudancas,
) -> Option<notify::RecommendedWatcher> {
    use notify::{EventKind, RecursiveMode, Watcher};
    let (minhas, meu, onde) = (raizes.to_vec(), instalado.cloned(), mudancas.clone());
    let mut avisos = notify::recommended_watcher(move |evento: notify::Result<notify::Event>| {
        let Ok(evento) = evento else { return };
        if matches!(evento.kind, EventKind::Create(_) | EventKind::Modify(_)) {
            for arquivo in &evento.paths {
                anotar(&minhas, meu.as_ref(), &onde, arquivo, SystemTime::now());
            }
        }
    })
    .ok()?;
    for raiz in raizes {
        // Uma raiz dentro da outra já vem junto.
        if !raizes.iter().any(|r| r != raiz && raiz.starts_with(r)) {
            avisos.watch(raiz, RecursiveMode::Recursive).ok()?;
        }
    }
    Some(avisos)
}

fn em_comum(a: &Path, b: &Path) -> PathBuf {
    a.components().zip(b.components()).take_while(|(x, y)| x == y).map(|(x, _)| x).collect()
}
