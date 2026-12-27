//! Cria, lista, importa e restaura as cópias. Cada cópia é um `.zip` comum.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::SystemTime;

use chrono::{DateTime, Local, NaiveDateTime};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::paths::{Ambiente, depois_de};
use crate::windows_registry::{self, SnapshotRegistro};
use crate::t;

/// Não muda com o nome do app, para as cópias antigas e as do site continuarem abrindo.
const FICHA: &str = "_meus-saves.json";
const FICHA_REGISTRO: &str = "_registro.json";
const FICHA_JOGO: &str = "jogo.json";
const FORMATO_DATA: &str = "%Y-%m-%d_%H-%M-%S";
pub const TAMANHO_DATA: usize = 19;

pub type Resultado<T> = Result<T, String>;

/// Cópias automáticas que ficam por jogo, se a pessoa não escolher outro número.
pub const MANTER: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origem {
    Normal,
    AntesDeRestaurar,
    Importada,
    /// Feita sozinha, com o jogo aberto.
    Automatica,
    /// Feita sozinha, depois que o jogo fechou.
    AoFechar,
    /// Feita sozinha, com um save que parece corrompido. Nunca conta como cópia boa.
    Suspeita,
    /// Como a anterior, mas foi a pessoa que pediu a cópia.
    SuspeitaDaPessoa,
}

impl Origem {
    fn sufixo(self) -> &'static str {
        match self {
            Self::Normal => "",
            Self::AntesDeRestaurar => "_antes-de-restaurar",
            Self::Importada => "_importada",
            Self::Automatica => "_automatica",
            Self::AoFechar => "_ao-fechar",
            Self::Suspeita => "_suspeita",
            Self::SuspeitaDaPessoa => "_manual-suspeita",
        }
    }

    /// Quantas cópias deste tipo ficam. As que a pessoa fez nunca são apagadas sozinhas.
    fn limite(self, manter: usize) -> Option<usize> {
        match self {
            Self::Automatica | Self::Suspeita => Some(manter),
            Self::AoFechar => Some(manter * 3),
            Self::Normal | Self::AntesDeRestaurar | Self::Importada | Self::SuspeitaDaPessoa => None,
        }
    }

    pub fn suspeita(self) -> bool {
        matches!(self, Self::Suspeita | Self::SuspeitaDaPessoa)
    }

    /// Veio do save deste jogo, em uso normal, e não parecia corrompida.
    pub fn boa(self) -> bool {
        matches!(self, Self::Normal | Self::Automatica | Self::AoFechar)
    }

    pub fn sozinha(self) -> bool {
        self.limite(MANTER).is_some()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Copia {
    pub arquivo: PathBuf,
    pub quando: NaiveDateTime,
    pub tamanho: u64,
    pub origem: Origem,
    /// Qual dos saves do jogo é este. Vazio é o principal.
    pub perfil: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Ficha {
    pub versao: u32,
    pub jogo: String,
    pub steam: Option<u32>,
    /// Pasta original de cada grupo de arquivos (`0/`, `1/`...). Vazia quando não se sabe.
    pub raizes: Vec<String>,
    /// Sistema em que a cópia foi feita, como `windows`. Vazio nas cópias antigas.
    #[serde(default)]
    pub sistema: String,
}

#[derive(Serialize, Deserialize)]
struct FichaJogo {
    nome: String,
    steam: Option<u32>,
}

#[derive(Debug, PartialEq)]
pub enum Guardado {
    Novo(PathBuf),
    SemMudanca,
    /// Guardado à parte, porque o save parece corrompido perto da última cópia boa.
    Suspeito(PathBuf),
    /// O jogo mexeu no save durante a cópia, então ela foi descartada. Só nas automáticas.
    Mudando,
}

/// Um arquivo do save, para saber se ele mudou sem ler o conteúdo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Traco {
    caminho: PathBuf,
    pub tamanho: u64,
    mexido: Option<SystemTime>,
}

pub type Retrato = Vec<Traco>;

/// Só uma cópia ou restauração por vez, venha da tela ou do salvamento automático.
static VEZ: Mutex<()> = Mutex::new(());

fn esperar_a_vez() -> MutexGuard<'static, ()> {
    VEZ.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Dados do jogo que vão junto com a cópia.
pub struct Alvo<'a> {
    pub nome: &'a str,
    pub steam: Option<u32>,
    pub pasta: Option<&'a Path>,
    /// O save em uso, quando a pessoa tem mais de um neste jogo. Vazio é o principal.
    pub perfil: &'a str,
    /// Subpastas ou extensões ignoradas neste jogo.
    pub ignorados: &'a [String],
}

/// Uma pasta de origem e os arquivos dela que entram na cópia.
struct Grupo {
    raiz: String,
    arquivos: Vec<(PathBuf, String)>,
}

/// Explica o que falhou e em qual arquivo.
macro_rules! erro {
    ($texto:literal, $caminho:expr) => {
        |e| t!($texto, $caminho.display(), e)
    };
}

/// Nome de pasta aceito pelo Windows. Nomes que mudaram ganham um código para não se misturar.
pub fn nome_de_pasta(nome: &str) -> String {
    let limpo: String =
        nome.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let limpo = limpo.split_whitespace().collect::<Vec<_>>().join(" ");
    let limpo: String = limpo.trim_end_matches(['.', ' ']).chars().take(80).collect();
    let raiz = limpo.split('.').next().unwrap_or("").to_uppercase();
    let reservado = matches!(raiz.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (raiz.len() == 4 && (raiz.starts_with("COM") || raiz.starts_with("LPT")));
    if limpo == nome && !limpo.is_empty() && !reservado {
        return limpo;
    }
    let codigo = nome.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    format!("{} ({codigo:08x})", if limpo.is_empty() || reservado { "Jogo" } else { limpo.trim_end() })
}

/// Separa, no nome do arquivo, o save a que a cópia pertence.
const MARCA_DO_PERFIL: char = '~';

/// Deixa só o que pode ir no nome de um arquivo, em qualquer sistema. `None` se não sobrar nada.
pub fn nome_de_perfil(texto: &str) -> Option<String> {
    let limpo: String =
        texto.chars().map(|c| if c.is_control() || r#"<>:"/\|?*~"#.contains(c) { ' ' } else { c }).collect();
    let limpo: String = limpo.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    let limpo = limpo.trim_matches(['.', ' ']);
    (!limpo.is_empty()).then(|| limpo.to_string())
}

fn marca_do_perfil(perfil: &str) -> String {
    nome_de_perfil(perfil).map(|p| format!("{MARCA_DO_PERFIL}{p}")).unwrap_or_default()
}

/// O save a que uma cópia com este nome pertence.
pub fn perfil_do_nome(nome: &str) -> String {
    let marcado = nome.strip_suffix(".zip").and_then(|n| n.split_once(MARCA_DO_PERFIL));
    marcado.and_then(|(_, p)| nome_de_perfil(p)).unwrap_or_default()
}

/// Separa, no nome do arquivo, o computador que fez a cópia. Vem antes do save.
const MARCA_DO_COMPUTADOR: char = '@';

static ESTE_COMPUTADOR: OnceLock<String> = OnceLock::new();

/// O código deste computador, que entra no nome das cópias feitas em uma nuvem da pessoa.
pub fn usar_computador(codigo: &str) {
    let _ = ESTE_COMPUTADOR.set(codigo.into());
}

/// O computador que fez a cópia com este nome. Vazio nas de pastas que só um computador usa.
pub fn computador_do_nome(nome: &str) -> &str {
    let antes = nome.strip_suffix(".zip").unwrap_or(nome).split(MARCA_DO_PERFIL).next().unwrap_or_default();
    antes.split_once(MARCA_DO_COMPUTADOR).map_or("", |(_, codigo)| codigo)
}

fn computador_da_copia(copia: &Copia) -> &str {
    copia.arquivo.file_name().and_then(|n| n.to_str()).map_or("", computador_do_nome)
}

fn este_computador() -> &'static str {
    ESTE_COMPUTADOR.get().map_or("", String::as_str)
}

/// Está em uma nuvem da pessoa e foi feita por outro computador, que pode ter fixado ou ainda precisar dela.
fn de_outro_computador(copia: &Copia) -> bool {
    let dele = computador_da_copia(copia);
    !dele.is_empty() && dele != este_computador() && crate::config::nuvem_da_pasta(&copia.arquivo).is_some()
}

pub fn pasta_do_jogo(destino: &Path, nome: &str) -> PathBuf {
    destino.join(nome_de_pasta(nome))
}

/// Pastas que os jogos deixam junto do save e refazem ou baixam de novo sozinhos.
const PASTAS_SEM_SAVE: [&str; 15] = [
    "analytics",
    "cache",
    "caches",
    "code cache",
    "crash reports",
    "crashes",
    "crashpad",
    "crashreportclient",
    "gpucache",
    "log",
    "logs",
    "mods",
    "shadercache",
    "webcache",
    "workshop",
];

/// Normaliza uma regra digitada pela pessoa (`*.mp4` -> `.mp4`, `screenshots/` -> `screenshots`).
pub fn normalizar_regra(texto: &str) -> Option<String> {
    let limpo = texto.trim().trim_start_matches('*').trim_matches(['/', '\\']).trim().to_lowercase();
    (!limpo.is_empty() && limpo != ".").then_some(limpo)
}

/// Este item da pasta do save não faz parte do progresso do jogo.
fn sem_save(nome: &str, pasta: bool, regras: &[String]) -> bool {
    let nome = nome.to_lowercase();
    if regras.iter().any(|r| {
        if r.starts_with('.') {
            !pasta && nome.ends_with(r.as_str())
        } else {
            nome == *r
        }
    }) {
        return true;
    }
    if pasta {
        return PASTAS_SEM_SAVE.contains(&nome.as_str());
    }
    nome == "output_log.txt" || matches!(nome.rsplit_once('.'), Some((_, "log" | "dmp")))
}

/// O mesmo para um caminho relativo inteiro, com as partes separadas por `/`.
fn caminho_sem_save(relativo: &str, regras: &[String]) -> bool {
    let (pastas, arquivo) = relativo.rsplit_once('/').unwrap_or(("", relativo));
    sem_save(arquivo, false, regras) || pastas.split('/').any(|p| sem_save(p, true, regras))
}

/// Os arquivos de uma pasta de save. Se só houver do que se costuma deixar de fora, ele é tudo o que se sabe, e fica.
/// Regras escolhidas pela pessoa são sempre respeitadas. Com uma parte sem permissão, vem o que deu para ler e o erro.
fn arquivos_do_save(pasta: &Path, ignorar: &Path, regras: &[String]) -> (Vec<(PathBuf, String)>, io::Result<()>) {
    let mut todos = Vec::new();
    let mut feito = percorrer(pasta, "", ignorar, &|nome, e_pasta| !sem_save(nome, e_pasta, regras), &mut todos);
    if todos.is_empty() && feito.is_ok() && regras.is_empty() {
        feito = percorrer(pasta, "", ignorar, &|_, _| true, &mut todos);
    }
    (todos, feito)
}

/// O que der para ler. Uma pasta sem permissão aparece como erro na hora de guardar.
pub fn tudo_dos_saves(saves: &[PathBuf]) -> Vec<PathBuf> {
    tudo_dos_saves_com(saves, &[])
}

/// Como `tudo_dos_saves`, mas deixando de fora subpastas ou extensões escolhidas pela pessoa.
pub fn tudo_dos_saves_com(saves: &[PathBuf], regras: &[String]) -> Vec<PathBuf> {
    let de = |save: &PathBuf| {
        if !save.is_dir() {
            return vec![save.clone()];
        }
        arquivos_do_save(save, Path::new("\0"), regras).0.into_iter().map(|(p, _)| p).collect()
    };
    saves.iter().flat_map(de).collect()
}

type Entra<'a> = &'a dyn Fn(&str, bool) -> bool;

fn percorrer(
    pasta: &Path,
    prefixo: &str,
    ignorar: &Path,
    entra: Entra,
    saida: &mut Vec<(PathBuf, String)>,
) -> io::Result<()> {
    let mut itens = fs::read_dir(pasta)?.collect::<io::Result<Vec<_>>>()?;
    itens.sort_by_key(|i| i.file_name());
    for item in itens {
        let tipo = item.file_type()?;
        let caminho = item.path();
        // Atalhos de pasta (links) podem apontar para qualquer lugar, então ficam de fora.
        if tipo.is_symlink() || depois_de(&caminho, ignorar).is_some() {
            continue;
        }
        if !entra(&item.file_name().to_string_lossy(), tipo.is_dir()) {
            continue;
        }
        let nome = format!("{prefixo}{}", item.file_name().to_string_lossy());
        if tipo.is_dir() {
            percorrer(&caminho, &format!("{nome}/"), ignorar, entra, saida)?;
        } else {
            saida.push((caminho, nome));
        }
    }
    Ok(())
}

/// Acima disto, o app só faz backup depois que a pessoa concorda.
pub const PEDE_LICENCA: u64 = 300 << 20;

/// Tamanho e data de cada arquivo do save.
pub fn retratar(saves: &[PathBuf]) -> Retrato {
    retratar_com(saves, &[])
}

pub fn retratar_com(saves: &[PathBuf], regras: &[String]) -> Retrato {
    tudo_dos_saves_com(saves, regras)
        .into_iter()
        .filter_map(|caminho| {
            let dados = fs::metadata(&caminho).ok()?;
            Some(Traco { caminho, tamanho: dados.len(), mexido: dados.modified().ok() })
        })
        .collect()
}

/// Espaço ocupado pelos saves e a última vez que o jogo mexeu neles.
pub fn medir(saves: &[PathBuf]) -> (u64, Option<NaiveDateTime>) {
    medir_com(saves, &[])
}

pub fn medir_com(saves: &[PathBuf], regras: &[String]) -> (u64, Option<NaiveDateTime>) {
    let dados: Vec<fs::Metadata> =
        tudo_dos_saves_com(saves, regras).iter().filter_map(|p| fs::metadata(p).ok()).collect();
    let mexido = dados.iter().filter_map(|m| m.modified().ok()).max();
    (dados.iter().map(fs::Metadata::len).sum(), mexido.map(|m| DateTime::<Local>::from(m).naive_local()))
}

fn agrupar(
    saves: &[PathBuf],
    amb: &Ambiente,
    pasta: Option<&Path>,
    destino: &Path,
    regras: &[String],
) -> Resultado<Vec<Grupo>> {
    let mut grupos: BTreeMap<PathBuf, Vec<(PathBuf, String)>> = BTreeMap::new();
    for save in saves {
        if save.is_dir() {
            let (arquivos, leu) = arquivos_do_save(save, destino, regras);
            leu.map_err(erro!("Não consegui ler {0}: {1}", save))?;
            grupos.entry(save.clone()).or_default().extend(arquivos);
        } else if save.is_file()
            && let (Some(mae), Some(nome)) = (save.parent(), save.file_name())
        {
            let item = (save.clone(), nome.to_string_lossy().into_owned());
            grupos.entry(mae.to_path_buf()).or_default().push(item);
        }
    }
    Ok(grupos
        .into_iter()
        .filter(|(_, a)| !a.is_empty())
        .map(|(raiz, arquivos)| Grupo { raiz: amb.generalizar(&raiz, pasta), arquivos })
        .collect())
}

/// Guarda os saves em uma cópia nova. Se nada mudou desde a última, não cria outra.
pub fn guardar(destino: &Path, alvo: &Alvo, saves: &[PathBuf], amb: &Ambiente, origem: Origem) -> Resultado<Guardado> {
    let _vez = esperar_a_vez();
    guardar_na_vez(destino, alvo, saves, amb, origem)
}

/// Apaga as cópias automáticas mais velhas, até ficarem só as que a pessoa quer manter.
pub fn aparar(destino: &Path, nome: &str, perfil: &str, manter: usize) {
    aparar_com(destino, nome, perfil, manter, &BTreeSet::new());
}

/// Como `aparar`, mas nunca apaga backups cujos nomes de arquivo estão em `fixadas`.
pub fn aparar_com(destino: &Path, nome: &str, perfil: &str, manter: usize, fixadas: &BTreeSet<String>) {
    let _vez = esperar_a_vez();
    let mut copias = do_perfil(destino, nome, perfil);
    // As cópias de outro computador que usa a mesma nuvem não contam aqui, nem saem por causa das daqui. Uma sem marca
    // foi levada de uma pasta comum, e não dá para saber de qual deles.
    let na_nuvem = crate::config::nuvem_da_pasta(destino).is_some();
    copias.retain(|c| {
        let dele = computador_da_copia(c);
        dele == este_computador() || (dele.is_empty() && !na_nuvem)
    });
    // Cada tipo tem a sua conta, então uma cópia suspeita nunca toma o lugar de uma boa.
    for origem in [Origem::Automatica, Origem::AoFechar, Origem::Suspeita] {
        let limite = origem.limite(manter).unwrap_or(usize::MAX);
        for velha in copias
            .iter()
            .filter(|c| c.origem == origem)
            .filter(|c| {
                c.arquivo
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_none_or(|nome_arq| !fixadas.contains(nome_arq))
            })
            .skip(limite)
        {
            // Se não der agora, a próxima cópia tenta de novo.
            let _ = fs::remove_file(&velha.arquivo);
        }
    }
}

/// O último backup deste save que veio do uso normal do jogo e não parecia corrompido. `copias` vem de `listar`, da
/// mais nova para a mais velha.
fn ultimo_bom<'a>(copias: &[&'a Copia], perfil: &str) -> Option<&'a Copia> {
    copias.iter().copied().find(|c| c.perfil == perfil && c.origem.boa())
}

fn do_mesmo_computador<'a>(copias: &[&'a Copia], copia: &Copia) -> Vec<&'a Copia> {
    copias.iter().copied().filter(|o| computador_da_copia(o) == computador_da_copia(copia)).collect()
}

/// Os backups automáticos que dá para apagar sem ficar sem um bom. Ficam sempre o mais recente e o último bom de
/// cada save, os que a pessoa fez ou importou, os fixados e os de outro computador. Sem nenhum bom, ficam todos.
pub fn limpaveis<'a>(copias: impl IntoIterator<Item = &'a Copia>, fixadas: &BTreeSet<String>) -> Vec<&'a Copia> {
    let copias: Vec<&Copia> = copias.into_iter().collect();
    let fixada = |c: &Copia| c.arquivo.file_name().and_then(|n| n.to_str()).is_some_and(|n| fixadas.contains(n));
    let sai = |c: &&Copia| {
        let dele = do_mesmo_computador(&copias, c);
        let mais_nova = dele.iter().find(|o| o.perfil == c.perfil);
        c.origem.sozinha()
            && !fixada(c)
            && !de_outro_computador(c)
            && mais_nova.is_some_and(|m| m.arquivo != c.arquivo)
            && ultimo_bom(&dele, &c.perfil).is_some_and(|bom| bom.arquivo != c.arquivo)
    };
    copias.iter().copied().filter(sai).collect()
}

/// Apaga os backups de `limpaveis` para liberar espaço. Se o último bom de um save não abrir, não apaga nada dele.
/// Devolve `(backups_removidos, bytes_liberados)`.
pub fn enxugar_antigos(destino: &Path, nome: &str, fixadas: &BTreeSet<String>) -> (usize, u64) {
    let _vez = esperar_a_vez();
    let copias = listar(destino, nome);
    let todas: Vec<&Copia> = copias.iter().collect();
    let mut abre: BTreeMap<(&str, &str), bool> = BTreeMap::new();
    let (mut removidos, mut bytes) = (0, 0);
    for velha in limpaveis(&copias, fixadas) {
        let pode = *abre.entry((computador_da_copia(velha), &velha.perfil)).or_insert_with(|| {
            let dele = do_mesmo_computador(&todas, velha);
            ultimo_bom(&dele, &velha.perfil).is_some_and(|bom| conferir(&bom.arquivo).is_ok())
        });
        if pode && fs::remove_file(&velha.arquivo).is_ok() {
            removidos += 1;
            bytes += velha.tamanho;
        }
    }
    (removidos, bytes)
}

/// Lista todos os arquivos salvos dentro de um backup `.zip`, com o tamanho descomprimido de cada um.
pub fn listar_arquivos(arquivo: &Path) -> Resultado<Vec<(String, u64)>> {
    let mut zip = abrir(arquivo)?;
    let com_ficha = ler_ficha(&mut zip)?.is_some();
    let mut saida = Vec::new();
    for i in 0..zip.len() {
        let e = zip.by_index_raw(i).map_err(|e| e.to_string())?;
        if e.is_dir() {
            continue;
        }
        let nome = e.name().map_err(|e| e.to_string())?.into_owned();
        if nome == FICHA {
            continue;
        }
        if nome == FICHA_REGISTRO {
            saida.push((t!("Registro do Windows").into(), e.size()));
            continue;
        }
        let limpo = if com_ficha {
            nome.split_once('/').map_or(nome.as_str(), |(_, resto)| resto).to_string()
        } else {
            nome
        };
        saida.push((limpo, e.size()));
    }
    saida.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    Ok(saida)
}

/// Diferenças arquivo a arquivo entre dois backups `.zip` do mesmo jogo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiferencaBackups {
    pub adicionados: Vec<(String, u64)>,
    pub alterados: Vec<(String, u64, u64)>,
    pub removidos: Vec<(String, u64)>,
    pub iguais: usize,
}

impl DiferencaBackups {
    pub fn vazia(&self) -> bool {
        self.adicionados.is_empty() && self.alterados.is_empty() && self.removidos.is_empty()
    }
}

fn mapa_para_diff(arquivo: &Path) -> Resultado<BTreeMap<String, (u64, u32)>> {
    let mut zip = abrir(arquivo)?;
    let com_ficha = ler_ficha(&mut zip)?.is_some();
    let mut mapa = BTreeMap::new();
    for i in 0..zip.len() {
        let e = zip.by_index_raw(i).map_err(|e| e.to_string())?;
        if e.is_dir() {
            continue;
        }
        let nome = e.name().map_err(|e| e.to_string())?.into_owned();
        if nome == FICHA {
            continue;
        }
        let chave = if nome == FICHA_REGISTRO {
            t!("Registro do Windows").into()
        } else if com_ficha {
            nome.split_once('/').map_or(nome.as_str(), |(_, resto)| resto).to_string()
        } else {
            nome
        };
        mapa.insert(chave, (e.size(), e.crc32()));
    }
    Ok(mapa)
}

/// Compara dois backups (`anterior` -> `novo`) e retorna arquivos adicionados, alterados, removidos e iguais.
pub fn comparar_backups(novo: &Path, anterior: &Path) -> Resultado<DiferencaBackups> {
    let a = mapa_para_diff(anterior)?;
    let b = mapa_para_diff(novo)?;
    let mut diff = DiferencaBackups::default();
    for (nome, &(tam_b, crc_b)) in &b {
        match a.get(nome) {
            None => diff.adicionados.push((nome.clone(), tam_b)),
            Some(&(tam_a, crc_a)) if tam_a == tam_b && crc_a == crc_b => diff.iguais += 1,
            Some(&(tam_a, _)) => diff.alterados.push((nome.clone(), tam_a, tam_b)),
        }
    }
    for (nome, &(tam_a, _)) in &a {
        if !b.contains_key(nome) {
            diff.removidos.push((nome.clone(), tam_a));
        }
    }
    Ok(diff)
}

fn crc_arquivo(caminho: &Path) -> io::Result<(u64, u32)> {
    let mut arq = File::open(caminho)?;
    let mut crc = flate2::Crc::new();
    let mut buf = [0u8; 64 << 10];
    let mut total = 0u64;
    loop {
        let n = arq.read(&mut buf)?;
        if n == 0 {
            break;
        }
        crc.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, crc.sum()))
}

/// Compara um backup `.zip` (`anterior`) com o save atual no disco (`atual`), sem criar arquivos temporários.
pub fn comparar_com_atual(
    backup: &Path,
    alvo: &Alvo,
    saves: &[PathBuf],
    amb: &Ambiente,
    destino: &Path,
) -> Resultado<DiferencaBackups> {
    let a = mapa_para_diff(backup)?;
    let grupos = agrupar(saves, amb, alvo.pasta, destino, alvo.ignorados)?;
    let mut b: BTreeMap<String, (u64, u32)> = BTreeMap::new();
    for (arquivo, relativo) in grupos.iter().flat_map(|g| &g.arquivos) {
        if let Ok(info) = crc_arquivo(arquivo) {
            b.insert(relativo.clone(), info);
        }
    }
    if let Some(snap) = windows_registry::capturar(&windows_registry::chaves_do_jogo(alvo.nome))?
        && let Ok(bytes) = serde_json::to_vec_pretty(&snap)
    {
        let mut crc = flate2::Crc::new();
        crc.update(&bytes);
        b.insert(t!("Registro do Windows").into(), (bytes.len() as u64, crc.sum()));
    }
    let mut diff = DiferencaBackups::default();
    for (nome, &(tam_b, crc_b)) in &b {
        match a.get(nome) {
            None => diff.adicionados.push((nome.clone(), tam_b)),
            Some(&(tam_a, crc_a)) if tam_a == tam_b && crc_a == crc_b => diff.iguais += 1,
            Some(&(tam_a, _)) => diff.alterados.push((nome.clone(), tam_a, tam_b)),
        }
    }
    for (nome, &(tam_a, _)) in &a {
        if !b.contains_key(nome) {
            diff.removidos.push((nome.clone(), tam_a));
        }
    }
    Ok(diff)
}

/// Resultado da verificação de integridade de todos os backups `.zip` locais.
#[derive(Debug, Clone, Default)]
pub struct RelatorioIntegridade {
    pub verificados: usize,
    pub ok: usize,
    pub corrompidos: Vec<(String, PathBuf, String)>,
}

/// Lê e valida (CRC + descompressão) cada backup `.zip` na pasta de destino.
pub fn verificar_tudo(destino: &Path, mut progresso: impl FnMut(&str, usize, usize)) -> RelatorioIntegridade {
    let jogos = jogos_guardados(destino);
    let mut todos: Vec<(String, PathBuf)> = Vec::new();
    for (nome, _) in jogos {
        for c in listar(destino, &nome) {
            todos.push((nome.clone(), c.arquivo));
        }
    }
    let total = todos.len();
    let mut rel = RelatorioIntegridade::default();
    for (i, (jogo, arquivo)) in todos.into_iter().enumerate() {
        progresso(&jogo, i + 1, total);
        rel.verificados += 1;
        match conferir(&arquivo) {
            Ok(_) => rel.ok += 1,
            Err(e) => rel.corrompidos.push((jogo, arquivo, e)),
        }
    }
    rel
}

fn guardar_na_vez(
    destino: &Path,
    alvo: &Alvo,
    saves: &[PathBuf],
    amb: &Ambiente,
    origem: Origem,
) -> Resultado<Guardado> {
    let antes = retratar_com(saves, alvo.ignorados);
    let grupos = agrupar(saves, amb, alvo.pasta, destino, alvo.ignorados)?;
    let chaves_reg = windows_registry::chaves_do_jogo(alvo.nome);
    let reg = windows_registry::capturar(&chaves_reg)?;
    if grupos.is_empty() && reg.is_none() {
        return Err(t!("Não encontrei nenhum arquivo de save para fazer backup.").into());
    }
    let firme = || !origem.sozinha() || retratar_com(saves, alvo.ignorados) == antes;
    gravar(destino, alvo, &grupos, reg.as_ref(), origem, firme)
}

/// `firme` diz, no fim, se o save ficou parado durante a cópia.
fn gravar(
    destino: &Path,
    alvo: &Alvo,
    grupos: &[Grupo],
    reg: Option<&SnapshotRegistro>,
    origem: Origem,
    firme: impl Fn() -> bool,
) -> Resultado<Guardado> {
    // Com a nuvem fechada, criar a pasta faria uma comum, que nunca subiria.
    crate::config::nuvem_aberta(destino)?;
    let pasta = pasta_do_jogo(destino, alvo.nome);
    fs::create_dir_all(&pasta).map_err(erro!("Não consegui criar {0}: {1}", pasta))?;
    let ficha_jogo = pasta.join(FICHA_JOGO);
    let dados = serde_json::to_vec_pretty(&FichaJogo { nome: alvo.nome.into(), steam: alvo.steam })
        .map_err(|e| e.to_string())?;
    if fs::read(&ficha_jogo).ok().as_deref() != Some(&dados) {
        fs::write(&ficha_jogo, dados).map_err(erro!("Não consegui salvar {0}: {1}", ficha_jogo))?;
    }

    let computador = marca_do_computador(destino);
    let temporario = pasta.join(format!("_gravando{computador}.tmp"));
    let feito = escrever_zip(&temporario, alvo, grupos, reg).and_then(|()| conferir(&temporario));
    let resumo = match feito {
        Ok(r) => r,
        Err(e) => {
            let _ = fs::remove_file(&temporario);
            return if firme() { Err(e) } else { Ok(Guardado::Mudando) };
        }
    };
    if !firme() {
        fs::remove_file(&temporario).map_err(erro!("Não consegui apagar {0}: {1}", temporario))?;
        return Ok(Guardado::Mudando);
    }
    let copias = do_perfil(destino, alvo.nome, alvo.perfil);
    if origem.boa()
        && let Some(ultima) = copias.first()
        && resumir(&ultima.arquivo).is_ok_and(|r| r == resumo)
    {
        fs::remove_file(&temporario).map_err(erro!("Não consegui apagar {0}: {1}", temporario))?;
        if ultima.origem.suspeita() {
            return Ok(Guardado::Suspeito(ultima.arquivo.clone()));
        }
        promover(ultima, origem);
        return Ok(Guardado::SemMudanca);
    }
    let boa = copias.iter().find(|c| c.origem.boa()).filter(|_| origem.boa());
    let suspeito = boa.is_some_and(|b| parece_corrompido(&b.arquivo, &temporario, alvo.ignorados));
    let origem = match origem {
        Origem::Normal if suspeito => Origem::SuspeitaDaPessoa,
        _ if suspeito => Origem::Suspeita,
        _ => origem,
    };
    let final_ = nome_livre(&pasta, origem, &computador, alvo.perfil);
    fs::rename(&temporario, &final_).map_err(erro!("Não consegui salvar {0}: {1}", final_))?;
    Ok(if suspeito { Guardado::Suspeito(final_) } else { Guardado::Novo(final_) })
}

/// Saves menores que isto variam muito de tamanho sem ter nada de errado.
const PEQUENO: u64 = 2048;
/// Acima disto, não vale gastar tempo conferindo se um arquivo só tem zeros.
const GRANDE: u64 = 256 << 20;

/// Compara com a última cópia boa. É só uma suspeita: nenhuma conta serve para todos os jogos.
fn parece_corrompido(boa: &Path, nova: &Path, regras: &[String]) -> bool {
    let ler = |arquivo: &Path| {
        let raizes = abrir(arquivo).and_then(|mut z| ler_ficha(&mut z)).ok()??.raizes;
        let mut resumo = resumir(arquivo).ok()?;
        resumo.remove(FICHA);
        if resumo.len() > 1 {
            resumo.remove(FICHA_REGISTRO);
        }
        // As cópias antigas levavam também o que agora fica de fora, e a diferença não é um defeito.
        if resumo.keys().any(|nome| !caminho_sem_save(nome, regras)) {
            resumo.retain(|nome, _| !caminho_sem_save(nome, regras));
        }
        Some((raizes, resumo))
    };
    let (Some((pastas_antes, antes)), Some((pastas_agora, agora))) = (ler(boa), ler(nova)) else { return false };
    // Se a pessoa trocou a pasta do save, não há o que comparar.
    if pastas_antes != pastas_agora {
        return false;
    }
    let total = |r: &Resumo| r.values().map(|(tamanho, _)| tamanho).sum::<u64>();
    if total(&antes) >= PEQUENO && total(&agora) * 4 < total(&antes) {
        return true;
    }
    agora.iter().any(|(nome, &(tamanho, soma))| {
        let Some(&(tamanho_antes, soma_antes)) = antes.get(nome) else { return false };
        if tamanho_antes == 0 || (tamanho, soma) == (tamanho_antes, soma_antes) {
            return false;
        }
        // Uma queda de energia costuma deixar o arquivo vazio ou cheio de zeros.
        let so_zeros = |tamanho, soma| tamanho <= GRANDE && soma == soma_de_zeros(tamanho);
        tamanho == 0 || (so_zeros(tamanho, soma) && !so_zeros(tamanho_antes, soma_antes))
    })
}

fn soma_de_zeros(tamanho: u64) -> u32 {
    let zeros = [0; 64 << 10];
    let mut soma = flate2::Crc::new();
    let mut falta = tamanho;
    while falta > 0 {
        let parte = falta.min(zeros.len() as u64);
        soma.update(&zeros[..parte as usize]);
        falta -= parte;
    }
    soma.sum()
}

/// A pessoa disse que o save está certo. A cópia passa a valer como uma feita por ela.
pub fn confiar(copia: &Copia) -> Resultado<()> {
    let _vez = esperar_a_vez();
    let pasta = copia.arquivo.parent().unwrap_or(Path::new(""));
    let data = copia.quando.format(FORMATO_DATA);
    let marca = marca_do_perfil(&copia.perfil);
    let nome = |n: u32| pasta.join(if n > 1 { format!("{data}_{n}{marca}.zip") } else { format!("{data}{marca}.zip") });
    let novo = (1..).map(nome).find(|p| !p.exists()).expect("sempre sobra um número livre");
    fs::rename(&copia.arquivo, &novo).map_err(erro!("Não consegui salvar {0}: {1}", novo))
}

/// Uma cópia igual já existe. Se a nova valeria por mais tempo, a que existe passa a valer também.
fn promover(copia: &Copia, origem: Origem) {
    let duracao = |o: Origem| o.limite(MANTER).unwrap_or(usize::MAX);
    if duracao(origem) > duracao(copia.origem)
        && let Some(nome) = copia.arquivo.file_name().and_then(|n| n.to_str())
    {
        let novo = copia.arquivo.with_file_name(nome.replacen(copia.origem.sufixo(), origem.sufixo(), 1));
        if !novo.exists() {
            // Se falhar, a cópia continua boa com o nome antigo.
            let _ = fs::rename(&copia.arquivo, novo);
        }
    }
}

/// O código deste computador, só onde outro pode gravar também: nas nuvens da pessoa.
fn marca_do_computador(destino: &Path) -> String {
    let codigo = ESTE_COMPUTADOR.get().filter(|c| !c.is_empty() && crate::config::nuvem_da_pasta(destino).is_some());
    codigo.map(|c| format!("{MARCA_DO_COMPUTADOR}{c}")).unwrap_or_default()
}

fn nome_livre(pasta: &Path, origem: Origem, computador: &str, perfil: &str) -> PathBuf {
    let marca = format!("{computador}{}", marca_do_perfil(perfil));
    let data = Local::now().format(FORMATO_DATA).to_string();
    let nome = |n: u32| {
        let extra = if n > 1 { format!("_{n}") } else { String::new() };
        pasta.join(format!("{data}{}{extra}{marca}.zip", origem.sufixo()))
    };
    (1..).map(nome).find(|p| !p.exists()).expect("sempre sobra um número livre")
}

fn escrever_zip(arquivo: &Path, alvo: &Alvo, grupos: &[Grupo], reg: Option<&SnapshotRegistro>) -> Resultado<()> {
    let saida = File::create(arquivo).map_err(erro!("Não consegui criar {0}: {1}", arquivo))?;
    let mut zip = ZipWriter::new(BufWriter::new(saida));
    let opcoes = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).large_file(true);
    let ficha = Ficha {
        versao: 1,
        jogo: alvo.nome.into(),
        steam: alvo.steam,
        raizes: grupos.iter().map(|g| g.raiz.clone()).collect(),
        // De um save importado não dá para saber.
        sistema: if grupos.iter().all(|g| g.raiz.is_empty()) && reg.is_none() { "" } else { std::env::consts::OS }
            .into(),
    };
    let falha = |e: zip::result::ZipError| t!("Não consegui salvar o backup: {0}", e);
    zip.start_file(FICHA, opcoes).map_err(falha)?;
    let dados = serde_json::to_vec_pretty(&ficha).map_err(|e| e.to_string())?;
    zip.write_all(&dados).map_err(erro!("Não consegui salvar {0}: {1}", arquivo))?;
    if let Some(reg) = reg {
        zip.start_file(FICHA_REGISTRO, opcoes).map_err(falha)?;
        let dados_reg = serde_json::to_vec_pretty(reg).map_err(|e| e.to_string())?;
        zip.write_all(&dados_reg).map_err(erro!("Não consegui salvar {0}: {1}", arquivo))?;
    }
    for (i, grupo) in grupos.iter().enumerate() {
        for (origem, relativo) in &grupo.arquivos {
            let entrada = File::open(origem).map_err(erro!("Não consegui ler {0}: {1}", origem))?;
            zip.start_file(format!("{i}/{relativo}"), opcoes).map_err(falha)?;
            io::copy(&mut BufReader::new(entrada), &mut zip).map_err(erro!("Não consegui copiar {0}: {1}", origem))?;
        }
    }
    let mut saida = zip.finish().map_err(falha)?;
    saida.flush().map_err(erro!("Não consegui salvar {0}: {1}", arquivo))?;
    saida.get_ref().sync_all().map_err(erro!("Não consegui salvar {0}: {1}", arquivo))
}

/// Um save de fora com mais que isto não é um save.
const MAIS_ARQUIVOS: usize = 100_000;
const MAIS_BYTES: u64 = 50 << 30;
/// A partir deste tamanho, um arquivo que cresce demais ao abrir é tratado como armadilha.
const SUSPEITO_ACIMA_DE: u64 = 1 << 30;
const CRESCE_ATE: u64 = 200;
/// O que havia dentro dos backups criptografados das versões de teste, até a 0.16.8.
const CRIPTOGRAFADO: &str = "_cifrado.bin";

fn grande_demais(arquivos: usize, aberto: u64, fechado: u64) -> bool {
    arquivos > MAIS_ARQUIVOS
        || aberto > MAIS_BYTES
        || (aberto > SUSPEITO_ACIMA_DE && aberto / CRESCE_ATE > fechado)
}

fn recusar_grande(arquivo: &Path) -> String {
    t!("{0} ocupa espaço demais ao abrir para ser um save, então não usei.", arquivo.display())
}

type Resumo = BTreeMap<String, (u64, u32)>;

fn abrir(arquivo: &Path) -> Resultado<ZipArchive<BufReader<File>>> {
    let f = File::open(arquivo).map_err(erro!("Não consegui abrir {0}: {1}", arquivo))?;
    ZipArchive::new(BufReader::new(f)).map_err(|_| t!("{0} não é um arquivo .zip válido.", arquivo.display()))
}

fn resumir(arquivo: &Path) -> Resultado<Resumo> {
    let mut zip = abrir(arquivo)?;
    (0..zip.len())
        .map(|i| {
            let e = zip.by_index_raw(i).map_err(|e| e.to_string())?;
            let nome = e.name().map_err(|e| e.to_string())?.into_owned();
            Ok((nome, (e.size(), e.crc32())))
        })
        .collect()
}

/// Lê a cópia inteira de volta. O zip confere a soma de cada arquivo durante a leitura.
fn conferir(arquivo: &Path) -> Resultado<Resumo> {
    let mut zip = abrir(arquivo)?;
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).map_err(|e| e.to_string())?;
        io::copy(&mut e, &mut io::sink()).map_err(|e| t!("O backup saiu corrompido: {0}", e))?;
    }
    drop(zip);
    resumir(arquivo)
}

/// Como `conferir`, para o que veio de fora: não lê sem fim um arquivo feito para encher o disco ou a memória, e
/// recusa um tamanho escrito que não seja o de verdade.
fn conferir_de_fora(arquivo: &Path) -> Resultado<()> {
    let mut zip = abrir(arquivo)?;
    let fechado = arquivo.metadata().map_err(erro!("Não consegui ler {0}: {1}", arquivo))?.len();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let e = zip.by_index_raw(i).map_err(|e| e.to_string())?;
        if e.name().map_err(|e| e.to_string())? == CRIPTOGRAFADO {
            return Err(t!("Este backup foi criptografado por uma versão de teste antiga do app, e esta versão não consegue abrir. Ele não está corrompido.").into());
        }
        total = total.saturating_add(e.size());
        if grande_demais(i + 1, total, fechado) {
            return Err(recusar_grande(arquivo));
        }
    }
    for i in 0..zip.len() {
        let e = zip.by_index(i).map_err(|e| e.to_string())?;
        let tamanho = e.size();
        let lido = io::copy(&mut e.take(tamanho.saturating_add(1)), &mut io::sink())
            .map_err(|e| t!("O backup saiu corrompido: {0}", e))?;
        if lido != tamanho {
            return Err(t!("Os dados deste backup estão corrompidos.").into());
        }
    }
    Ok(())
}

/// Cópias de um dos saves do jogo, da mais nova para a mais antiga.
pub fn do_perfil(destino: &Path, nome: &str, perfil: &str) -> Vec<Copia> {
    let mut copias = listar(destino, nome);
    copias.retain(|c| c.perfil == perfil);
    copias
}

/// Cópias de um jogo, de todos os saves dele, da mais nova para a mais antiga.
pub fn listar(destino: &Path, nome: &str) -> Vec<Copia> {
    let Ok(itens) = fs::read_dir(pasta_do_jogo(destino, nome)) else { return Vec::new() };
    let mut copias: Vec<Copia> = itens
        .flatten()
        .filter_map(|i| {
            let nome = i.file_name().to_string_lossy().into_owned();
            let (quando, origem) = ler_nome(&nome)?;
            let perfil = perfil_do_nome(&nome);
            Some(Copia { arquivo: i.path(), quando, tamanho: i.metadata().ok()?.len(), origem, perfil })
        })
        .collect();
    // Duas cópias do mesmo segundo: vale a que foi gravada depois.
    let gravada = |c: &Copia| fs::metadata(&c.arquivo).and_then(|m| m.modified()).ok();
    copias
        .sort_by(|a, b| b.quando.cmp(&a.quando).then_with(|| (gravada(b), &b.arquivo).cmp(&(gravada(a), &a.arquivo))));
    copias
}

/// Jogos que têm cópias na pasta de destino, mesmo que não estejam neste PC.
pub fn jogos_guardados(destino: &Path) -> Vec<(String, Option<u32>)> {
    let Ok(itens) = fs::read_dir(destino) else { return Vec::new() };
    itens
        .flatten()
        .filter_map(|i| {
            let f: FichaJogo = serde_json::from_slice(&fs::read(i.path().join(FICHA_JOGO)).ok()?).ok()?;
            Some((f.nome, f.steam))
        })
        .collect()
}

/// Data e origem escritas no nome de uma cópia.
fn ler_nome(nome: &str) -> Option<(NaiveDateTime, Origem)> {
    let nome = nome.strip_suffix(".zip")?;
    let quando = NaiveDateTime::parse_from_str(nome.get(..TAMANHO_DATA)?, FORMATO_DATA).ok()?;
    let resto = &nome[TAMANHO_DATA..];
    let conhecidas = [
        Origem::AntesDeRestaurar,
        Origem::Importada,
        Origem::Automatica,
        Origem::AoFechar,
        Origem::Suspeita,
        Origem::SuspeitaDaPessoa,
    ];
    let origem = conhecidas.into_iter().find(|o| resto.starts_with(o.sufixo())).unwrap_or(Origem::Normal);
    Some((quando, origem))
}

/// Quando a cópia com este nome foi feita.
pub fn data_do_nome(nome: &str) -> Option<NaiveDateTime> {
    ler_nome(nome).map(|(quando, _)| quando)
}

/// Põe no histórico uma cópia que veio da nuvem, com a data que ela tinha.
/// Passa pelas mesmas conferências de um save importado.
pub fn receber(destino: &Path, alvo: &Alvo, arquivo: &Path, nome: &str) -> Resultado<PathBuf> {
    let _vez = esperar_a_vez();
    let (quando, origem) = ler_nome(nome).ok_or(t!("Esse backup da nuvem tem um nome que não conheço."))?;
    let marca = marca_do_perfil(&perfil_do_nome(nome));
    let final_ = format!("{}{}{marca}.zip", quando.format(FORMATO_DATA), origem.sufixo());
    let final_ = pasta_do_jogo(destino, alvo.nome).join(final_);
    if final_.exists() {
        return Err(t!("Esse backup já está neste computador.").into());
    }
    trazer_zip(destino, alvo, arquivo, Some(final_))
}

/// Traz um save de fora para o histórico do jogo, sem mexer no save atual.
/// Aceita uma cópia feita por este app, um arquivo `.zip`, `.7z`, `.rar` ou uma pasta.
pub fn importar(destino: &Path, alvo: &Alvo, origem: &Path) -> Resultado<PathBuf> {
    let _vez = esperar_a_vez();
    if origem.is_dir() {
        return importar_pasta_na_vez(destino, alvo, origem);
    }
    let ext = origem.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("7z") => trazer_7z(destino, alvo, origem),
        Some("rar") => trazer_rar(destino, alvo, origem),
        _ => trazer_zip(destino, alvo, origem, None),
    }
}

fn importar_pasta_na_vez(destino: &Path, alvo: &Alvo, origem: &Path) -> Resultado<PathBuf> {
    let mut arquivos = Vec::new();
    percorrer(origem, "", destino, &|_, _| true, &mut arquivos)
        .map_err(erro!("Não consegui ler {0}: {1}", origem))?;
    if arquivos.is_empty() {
        return Err(t!("Essa pasta está vazia.").into());
    }
    let grupo = Grupo { raiz: String::new(), arquivos };
    match gravar(destino, alvo, &[grupo], None, Origem::Importada, || true)? {
        Guardado::Novo(p) => Ok(p),
        Guardado::SemMudanca | Guardado::Mudando | Guardado::Suspeito(_) => {
            Err(t!("Esse save já está no backup.").into())
        }
    }
}

/// Importa um arquivo `.7z`, conferindo cada caminho e reempacotando em um `.zip` seguro.
fn trazer_7z(destino: &Path, alvo: &Alvo, origem: &Path) -> Resultado<PathBuf> {
    crate::config::nuvem_aberta(destino)?;
    let mut leitor = sevenz_rust2::ArchiveReader::open(origem, sevenz_rust2::Password::empty())
        .map_err(|_| t!("{0} não é um arquivo .7z válido ou está protegido por senha.", origem.display()))?;
    let pasta = pasta_do_jogo(destino, alvo.nome);
    fs::create_dir_all(&pasta).map_err(erro!("Não consegui criar {0}: {1}", pasta))?;
    let temporario = pasta.join("_gravando.tmp");
    let feito = (|| {
        let saida = File::create(&temporario).map_err(erro!("Não consegui criar {0}: {1}", temporario))?;
        let mut novo = ZipWriter::new(BufWriter::new(saida));
        let opcoes = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).large_file(true);
        let falha = |e: zip::result::ZipError| t!("Não consegui importar: {0}", e);
        let ficha = Ficha {
            versao: 1,
            jogo: alvo.nome.into(),
            steam: alvo.steam,
            raizes: vec![String::new()],
            sistema: String::new(),
        };
        novo.start_file(FICHA, opcoes).map_err(falha)?;
        let dados = serde_json::to_vec_pretty(&ficha).map_err(|e| e.to_string())?;
        novo.write_all(&dados).map_err(erro!("Não consegui salvar {0}: {1}", temporario))?;

        let fechado = origem.metadata().map_err(erro!("Não consegui ler {0}: {1}", origem))?.len();
        let (mut total, mut aberto) = (0usize, 0u64);
        let mut erro_interno: Option<String> = None;
        let leu = leitor.for_each_entries(|entrada, dados_entrada| {
            if entrada.is_directory() {
                return Ok(true);
            }
            let nome = entrada.name();
            let Some(relativo) = relativo_seguro(nome) else {
                erro_interno = Some(t!("O backup tem um caminho que não é seguro: {0}", nome));
                return Ok(false);
            };
            if let Err(e) = novo.start_file(format!("0/{relativo}"), opcoes) {
                erro_interno = Some(falha(e));
                return Ok(false);
            }
            total += 1;
            // Em pedaços, para parar assim que passar do limite.
            loop {
                match io::copy(&mut (&mut *dados_entrada).take(64 << 20), &mut novo) {
                    Ok(0) => return Ok(true),
                    Ok(n) => aberto += n,
                    Err(e) => {
                        erro_interno = Some(t!("Não consegui importar: {0}", e));
                        return Ok(false);
                    }
                }
                if grande_demais(total, aberto, fechado) {
                    erro_interno = Some(recusar_grande(origem));
                    return Ok(false);
                }
            }
        });
        if let Some(erro) = erro_interno {
            return Err(erro);
        }
        leu.map_err(|_| t!("{0} não é um arquivo .7z válido ou está protegido por senha.", origem.display()))?;
        if total == 0 {
            return Err(t!("Esse arquivo compactado está vazio.").into());
        }
        novo.finish().map_err(falha)?.flush().map_err(erro!("Não consegui salvar {0}: {1}", temporario))?;
        conferir(&temporario)?;
        let dados = serde_json::to_vec_pretty(&FichaJogo { nome: alvo.nome.into(), steam: alvo.steam })
            .map_err(|e| e.to_string())?;
        let ficha_jogo = pasta.join(FICHA_JOGO);
        fs::write(&ficha_jogo, dados).map_err(erro!("Não consegui salvar {0}: {1}", ficha_jogo))?;
        let final_ = nome_livre(&pasta, Origem::Importada, &marca_do_computador(destino), alvo.perfil);
        fs::rename(&temporario, &final_).map_err(erro!("Não consegui salvar {0}: {1}", final_))?;
        Ok(final_)
    })();
    if feito.is_err() {
        let _ = fs::remove_file(&temporario);
    }
    feito
}

/// Remove uma pasta temporária ao sair do escopo.
struct LimparPasta(PathBuf);
impl Drop for LimparPasta {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Importa um arquivo `.rar` extraindo com as ferramentas do sistema (`tar`/`bsdtar`/`7z`/`unrar`) para uma pasta temporária.
fn trazer_rar(destino: &Path, alvo: &Alvo, origem: &Path) -> Resultado<PathBuf> {
    let pasta = pasta_do_jogo(destino, alvo.nome);
    fs::create_dir_all(&pasta).map_err(erro!("Não consegui criar {0}: {1}", pasta))?;
    let codigo = Local::now().timestamp_nanos_opt().unwrap_or(0);
    let temp = pasta.join(format!("_rar_{codigo}"));
    fs::create_dir_all(&temp).map_err(erro!("Não consegui criar {0}: {1}", temp))?;
    let _limpar = LimparPasta(temp.clone());

    let extraido = extrair_rar_no_sistema(origem, &temp)?;
    if !extraido {
        return Err(t!(
            "Não consegui abrir esse .rar. Extraia o arquivo e use \"Importar pasta com o save\"."
        )
        .into());
    }
    importar_pasta_na_vez(destino, alvo, &temp)
}

/// Quantos arquivos há na pasta e quantos bytes eles ocupam.
fn ocupa(pasta: &Path) -> (usize, u64) {
    walkdir::WalkDir::new(pasta)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .fold((0, 0), |(n, bytes), e| (n + 1, bytes + e.metadata().map_or(0, |m| m.len())))
}

fn extrair_rar_no_sistema(origem: &Path, saida: &Path) -> Resultado<bool> {
    use std::process::{Command, Stdio};

    let fechado = origem.metadata().map_err(erro!("Não consegui ler {0}: {1}", origem))?.len();
    let exagerou = std::cell::Cell::new(false);
    let rodar = |programa: &str, args: &[String]| -> Option<bool> {
        let mut cmd = Command::new(programa);
        cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut filho = cmd.spawn().ok()?;
        // Um arquivo feito para encher o disco é parado no meio.
        loop {
            if let Ok(Some(status)) = filho.try_wait() {
                return Some(status.success());
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
            let (arquivos, aberto) = ocupa(saida);
            if grande_demais(arquivos, aberto, fechado) {
                let _ = filho.kill();
                let _ = filho.wait();
                exagerou.set(true);
                return None;
            }
        }
    };

    let src = origem.to_string_lossy().into_owned();
    let dst = saida.to_string_lossy().into_owned();
    let dst_7z = format!("-o{dst}");

    // No Windows, um nome sem caminho também é procurado na pasta do app, que costuma ser a de downloads. Com o caminho
    // inteiro, um programa falso deixado ali não roda.
    #[cfg(windows)]
    let tentativas: Vec<(String, Vec<String>)> = {
        let pasta = |variavel: &str, padrao: &str| std::env::var(variavel).unwrap_or_else(|_| padrao.into());
        let (windows, programas) = (pasta("SystemRoot", r"C:\Windows"), pasta("ProgramFiles", r"C:\Program Files"));
        vec![
            (format!(r"{windows}\System32\tar.exe"), vec!["-xf".into(), src.clone(), "-C".into(), dst.clone()]),
            (format!(r"{programas}\7-Zip\7z.exe"), vec!["x".into(), "-y".into(), "-p".into(), dst_7z, src.clone()]),
            (format!(r"{programas}\WinRAR\UnRAR.exe"), vec!["x".into(), "-o+".into(), "-p-".into(), src, dst]),
        ]
    };

    #[cfg(not(windows))]
    let tentativas: Vec<(String, Vec<String>)> = vec![
        ("bsdtar".into(), vec!["-xf".into(), src.clone(), "-C".into(), dst.clone()]),
        ("unrar".into(), vec!["x".into(), "-o+".into(), "-p-".into(), src.clone(), dst.clone()]),
        ("7z".into(), vec!["x".into(), "-y".into(), "-p".into(), dst_7z, src.clone()]),
        ("unar".into(), vec!["-f".into(), "-o".into(), dst, src]),
    ];

    for (prog, args) in tentativas {
        if let Some(true) = rodar(&prog, &args) {
            let (arquivos, aberto) = ocupa(saida);
            exagerou.set(grande_demais(arquivos, aberto, fechado));
            if !exagerou.get() {
                return Ok(true);
            }
        }
        if exagerou.get() {
            return Err(recusar_grande(origem));
        }
        // Limpa eventuais restos parciais antes de tentar o próximo extrator.
        if let Ok(itens) = fs::read_dir(saida) {
            for item in itens.flatten() {
                let p = item.path();
                if p.is_dir() {
                    let _ = fs::remove_dir_all(p);
                } else {
                    let _ = fs::remove_file(p);
                }
            }
        }
    }
    Ok(false)
}

/// Refaz o `.zip` só com o que é seguro. Sem `final_`, o nome leva a data de agora.
fn trazer_zip(destino: &Path, alvo: &Alvo, origem: &Path, final_: Option<PathBuf>) -> Resultado<PathBuf> {
    crate::config::nuvem_aberta(destino)?;
    conferir_de_fora(origem)?;
    let mut zip = abrir(origem)?;
    let ficha = ler_ficha(&mut zip)?;
    let reg = ler_ficha_registro(&mut zip)?;
    if let Some(ref snap) = reg {
        windows_registry::conferir(snap, alvo.nome)?;
    }
    let nomes = arquivos_do_zip(&mut zip, ficha.is_some())?;
    if nomes.is_empty() && reg.is_none() {
        return Err(t!("Esse .zip não tem nenhum arquivo.").into());
    }
    let pasta = pasta_do_jogo(destino, alvo.nome);
    fs::create_dir_all(&pasta).map_err(erro!("Não consegui criar {0}: {1}", pasta))?;
    let temporario = pasta.join("_gravando.tmp");
    let feito = (|| {
        let saida = File::create(&temporario).map_err(erro!("Não consegui criar {0}: {1}", temporario))?;
        let mut novo = ZipWriter::new(BufWriter::new(saida));
        let falha = |e: zip::result::ZipError| t!("Não consegui importar: {0}", e);
        let (raizes, sistema) = ficha.map_or_else(|| (vec![String::new()], String::new()), |f| (f.raizes, f.sistema));
        let ficha = Ficha { versao: 1, jogo: alvo.nome.into(), steam: alvo.steam, raizes, sistema };
        novo.start_file(FICHA, SimpleFileOptions::default()).map_err(falha)?;
        let dados = serde_json::to_vec_pretty(&ficha).map_err(|e| e.to_string())?;
        novo.write_all(&dados).map_err(erro!("Não consegui salvar {0}: {1}", temporario))?;
        if let Some(ref snap) = reg {
            novo.start_file(FICHA_REGISTRO, SimpleFileOptions::default()).map_err(falha)?;
            let dados_reg = serde_json::to_vec_pretty(snap).map_err(|e| e.to_string())?;
            novo.write_all(&dados_reg).map_err(erro!("Não consegui salvar {0}: {1}", temporario))?;
        }
        for item in &nomes {
            let e = zip.by_index_raw(item.indice).map_err(falha)?;
            novo.raw_copy_file_rename(e, format!("{}/{}", item.raiz, item.relativo)).map_err(falha)?;
        }
        novo.finish().map_err(falha)?.flush().map_err(erro!("Não consegui salvar {0}: {1}", temporario))?;
        let dados = serde_json::to_vec_pretty(&FichaJogo { nome: alvo.nome.into(), steam: alvo.steam })
            .map_err(|e| e.to_string())?;
        let ficha_jogo = pasta.join(FICHA_JOGO);
        fs::write(&ficha_jogo, dados).map_err(erro!("Não consegui salvar {0}: {1}", ficha_jogo))?;
        let final_ = final_.unwrap_or_else(|| nome_livre(&pasta, Origem::Importada, &marca_do_computador(destino), alvo.perfil));
        fs::rename(&temporario, &final_).map_err(erro!("Não consegui salvar {0}: {1}", final_))?;
        Ok(final_)
    })();
    if feito.is_err() {
        let _ = fs::remove_file(&temporario);
    }
    feito
}

struct Item {
    indice: usize,
    raiz: usize,
    relativo: String,
}

fn ler_ficha(zip: &mut ZipArchive<BufReader<File>>) -> Resultado<Option<Ficha>> {
    let Ok(f) = zip.by_name(FICHA) else { return Ok(None) };
    let mut texto = String::new();
    f.take(1 << 20).read_to_string(&mut texto).map_err(|e| e.to_string())?;
    serde_json::from_str(&texto).map(Some).map_err(|_| t!("Os dados deste backup estão corrompidos.").into())
}

/// Um caminho de dentro do zip só vale se ficar dentro da pasta para onde vai.
fn relativo_seguro(nome: &str) -> Option<String> {
    let nome = nome.replace('\\', "/");
    // O Windows ignora pontos e espaços no fim de um nome, então ".. " também sobe de pasta.
    fn firme(p: &str) -> &str {
        p.trim_end_matches(['.', ' '])
    }
    let ok = nome.split('/').all(|p| {
        !firme(p).is_empty()
            && !p.contains([':', '\0'])
            && (!cfg!(windows) || (firme(p) == p && !nome_reservado(p)))
    });
    ok.then_some(nome)
}

/// Nomes que no Windows são aparelhos, como `NUL` e `COM1`, mesmo com uma extensão.
fn nome_reservado(nome: &str) -> bool {
    let nome = nome.split('.').next().unwrap_or_default().trim_end().to_ascii_lowercase();
    let numerado = |p: &str| nome.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n != "0");
    matches!(nome.as_str(), "con" | "prn" | "aux" | "nul" | "conin$" | "conout$") || numerado("com") || numerado("lpt")
}

fn ler_ficha_registro(zip: &mut ZipArchive<BufReader<File>>) -> Resultado<Option<SnapshotRegistro>> {
    let Ok(f) = zip.by_name(FICHA_REGISTRO) else { return Ok(None) };
    let mut texto = String::new();
    f.take(windows_registry::LIMITE_TEXTO).read_to_string(&mut texto).map_err(|e| e.to_string())?;
    serde_json::from_str(&texto).map(Some).map_err(|_| t!("Os dados deste backup estão corrompidos.").into())
}

fn arquivos_do_zip(zip: &mut ZipArchive<BufReader<File>>, com_ficha: bool) -> Resultado<Vec<Item>> {
    let mut itens = Vec::new();
    for indice in 0..zip.len() {
        let e = zip.by_index_raw(indice).map_err(|e| e.to_string())?;
        let nome = e.name().map_err(|e| e.to_string())?.into_owned();
        if e.is_dir() || nome == FICHA || nome == FICHA_REGISTRO {
            continue;
        }
        let invalido = || t!("O backup tem um caminho que não é seguro: {0}", nome);
        if e.is_symlink() {
            return Err(invalido());
        }
        let nome = relativo_seguro(&nome).ok_or_else(invalido)?;
        let (raiz, relativo) = if com_ficha {
            let (n, resto) = nome.split_once('/').ok_or_else(invalido)?;
            (n.parse().map_err(|_| invalido())?, resto.to_string())
        } else {
            (0, nome)
        };
        itens.push(Item { indice, raiz, relativo });
    }
    Ok(itens)
}

/// Um grupo de arquivos da cópia e a pasta para onde ele vai.
#[derive(Debug, Clone)]
pub struct Passo {
    pub raiz: usize,
    pub original: String,
    pub arquivos: Vec<String>,
    /// `None` quando a pessoa precisa escolher a pasta.
    pub pasta: Option<PathBuf>,
    /// Um bom palpite, quando não há certeza. Só vale se a pessoa confirmar.
    pub palpite: Option<PathBuf>,
}

/// O que vai acontecer se a pessoa confirmar a restauração.
#[derive(Debug, Clone)]
pub struct Plano {
    pub arquivo: PathBuf,
    pub passos: Vec<Passo>,
    /// Arquivos que podem executar código. Um save quase nunca precisa deles.
    pub executaveis: Vec<String>,
    /// Sistema de onde a cópia veio, se for outro, como `Windows`.
    pub outro_sistema: Option<&'static str>,
    /// O save do jogo a que a cópia pertence.
    pub perfil: String,
    /// Este backup inclui dados do Registro do Windows (`_registro.json`).
    pub tem_registro: bool,
}

/// Sistema em que a cópia nasceu. As antigas não dizem, mas o caminho costuma entregar.
fn sistema_de_origem(ficha: &Ficha) -> Option<&'static str> {
    let tem = |marca: &str| ficha.raizes.iter().any(|r| r.starts_with(marca));
    match ficha.sistema.as_str() {
        "windows" => Some("Windows"),
        "macos" => Some("macOS"),
        "linux" => Some("Linux"),
        _ if tem("<win") || tem("<home>/AppData") => Some("Windows"),
        _ if tem("<home>/Library/") => Some("macOS"),
        _ => None,
    }
}

fn sistema_daqui() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        _ => "Linux",
    }
}

impl Plano {
    pub fn pronto(&self) -> bool {
        self.passos.iter().all(|p| p.pasta.is_some())
    }

    /// O lugar de cada arquivo da cópia.
    fn finais(&self) -> Resultado<Finais<'_>> {
        let mut finais = Finais::new();
        for passo in &self.passos {
            let pasta = passo.pasta.as_ref().ok_or(t!("Falta escolher uma pasta."))?;
            for a in &passo.arquivos {
                finais.insert((passo.raiz, a.as_str()), pasta.join(a));
            }
        }
        Ok(finais)
    }

    pub fn total(&self) -> usize {
        self.passos.iter().map(|p| p.arquivos.len()).sum()
    }
}

const EXECUTAVEIS: &[&str] = &[
    "exe", "dll", "bat", "cmd", "com", "ps1", "vbs", "js", "jse", "wsf", "scr", "msi", "lnk", "pif", "hta", "reg",
    "url", "cpl", "asi", "vbe", "wsh", "psm1", "msp", "msix", "appx", "scf", "jar", "sh", "command", "py", "scpt",
    "workflow", "pkg", "dylib", "so", "desktop", "appimage",
];

/// Lê a cópia e decide para onde cada grupo vai. A pasta escrita na cópia só é usada
/// quando `aceita` confirma que ela é um local de save do jogo.
pub fn planejar(
    arquivo: &Path,
    amb: &Ambiente,
    pasta: Option<&Path>,
    saves: &[PathBuf],
    aceita: impl Fn(&Path) -> bool,
) -> Resultado<Plano> {
    let mut zip = abrir(arquivo)?;
    let ficha = ler_ficha(&mut zip)?;
    let tem_registro = ler_ficha_registro(&mut zip)?.is_some();
    let itens = arquivos_do_zip(&mut zip, ficha.is_some())?;
    let outro_sistema = ficha.as_ref().and_then(sistema_de_origem).filter(|s| *s != sistema_daqui());
    let raizes = ficha.map_or_else(|| vec![String::new()], |f| f.raizes);
    let mut passos: Vec<Passo> = raizes
        .into_iter()
        .enumerate()
        .map(|(raiz, original)| Passo { raiz, original, arquivos: Vec::new(), pasta: None, palpite: None })
        .collect();
    let mut executaveis = Vec::new();
    for item in itens {
        let passo = passos.get_mut(item.raiz).ok_or(t!("Os dados deste backup estão incompletos."))?;
        let extensao = item.relativo.rsplit_once('.').map(|(_, e)| e.to_lowercase());
        if extensao.is_some_and(|e| EXECUTAVEIS.contains(&e.as_str())) {
            executaveis.push(item.relativo.clone());
        }
        passo.arquivos.push(item.relativo);
    }
    passos.retain(|p| !p.arquivos.is_empty());
    if passos.is_empty() && !tem_registro {
        return Err(t!("Esse backup está vazio.").into());
    }
    let sozinho = passos.len() == 1;
    for passo in &mut passos {
        let certa = amb.localizar(&passo.original, pasta).filter(|d| passo.arquivos.iter().all(|a| aceita(&d.join(a))));
        match certa {
            // O número de outra conta serve no modelo do jogo, mas o jogo daqui não leria essa pasta.
            Some(p) => match outra_conta(&p) {
                Some(daqui) => passo.palpite = daqui,
                None => passo.pasta = Some(p),
            },
            // Uma só pasta de save aqui e na cópia: é provável que uma vá na outra.
            None => {
                if let ([unica], true) = (saves, sozinho) {
                    let unica = if unica.is_dir() { Some(unica.as_path()) } else { unica.parent() };
                    passo.palpite = unica.filter(|p| !amb.ampla_demais(p)).map(Path::to_path_buf);
                }
            }
        }
    }
    let perfil = arquivo.file_name().map(|n| perfil_do_nome(&n.to_string_lossy())).unwrap_or_default();
    Ok(Plano { arquivo: arquivo.to_path_buf(), passos, executaveis, outro_sistema, perfil, tem_registro })
}

/// Muitos jogos têm uma pasta por conta, com um número no nome. Se a da cópia não existe aqui e há outra,
/// a pessoa está em outra conta. Devolve a pasta equivalente, se só houver uma.
fn outra_conta(pasta: &Path) -> Option<Option<PathBuf>> {
    let de_conta = |nome: &str| nome.len() >= 5 && nome.chars().all(|c| c.is_ascii_digit());
    let nome = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Na Steam, a conta é só a pasta logo depois de `userdata`. O número seguinte é do jogo.
    let da_steam = pasta.ancestors().find(|p| p.parent().is_some_and(|m| nome(m).eq_ignore_ascii_case("userdata")));
    let conta = match da_steam {
        Some(p) => Some(p).filter(|p| de_conta(&nome(p)))?,
        None => pasta.ancestors().filter(|p| de_conta(&nome(p))).last()?,
    };
    if conta.exists() {
        return None;
    }
    let mut daqui: Vec<PathBuf> = fs::read_dir(conta.parent()?)
        .ok()?
        .flatten()
        .map(|i| i.path())
        .filter(|p| p.is_dir() && de_conta(&nome(p)))
        .collect();
    let resto = pasta.strip_prefix(conta).ok()?;
    match daqui.len() {
        0 => None,
        1 => daqui.pop().map(|p| Some(if resto.as_os_str().is_empty() { p } else { p.join(resto) })),
        _ => Some(None),
    }
}

/// Os dados do Registro que vêm na cópia, já conferidos, para recusar antes de mexer em qualquer coisa.
fn registro_do_plano(plano: &Plano, jogo: &str) -> Resultado<Option<SnapshotRegistro>> {
    let snap = ler_ficha_registro(&mut abrir(&plano.arquivo)?)?;
    if let Some(snap) = &snap {
        windows_registry::conferir(snap, jogo)?;
    }
    Ok(snap)
}

/// Coloca os arquivos da cópia no lugar. Antes, guarda o que seria substituído.
/// Arquivos que não estão na cópia ficam como estão.
pub fn restaurar(destino: &Path, alvo: &Alvo, saves: &[PathBuf], amb: &Ambiente, plano: &Plano) -> Resultado<usize> {
    let _vez = esperar_a_vez();
    conferir(&plano.arquivo)?;
    let registro = registro_do_plano(plano, alvo.nome)?;
    let finais = plano.finais()?;
    let atuais = tudo_o_que_ha(saves, &finais, alvo.ignorados);
    let tem_reg_atual = windows_registry::existe(&windows_registry::chaves_do_jogo(alvo.nome));
    if !agrupar(&atuais, amb, alvo.pasta, destino, alvo.ignorados)?.is_empty() || tem_reg_atual {
        guardar_na_vez(destino, alvo, &atuais, amb, Origem::AntesDeRestaurar)
            .map_err(|e| t!("Não restaurei nada, porque não consegui fazer backup do save atual antes. {0}", e))?;
    }

    let mut total = if finais.is_empty() { 0 } else { colocar(plano, &finais)? };
    if let Some(snap) = registro {
        total += windows_registry::restaurar(&snap, alvo.nome)?;
    }
    Ok(total)
}

/// Copia o backup mais recente de cada perfil de todos os jogos para `saida` (ex.: pendrive ou HD externo).
/// Devolve `(jogos_exportados, total_bytes)`.
pub fn exportar_tudo(origem: &Path, saida: &Path) -> Resultado<(usize, u64)> {
    exportar_filtrados(origem, saida, None)
}

/// Copia o backup mais recente de cada perfil apenas dos jogos em `nomes` para `saida`.
pub fn exportar_selecionados(origem: &Path, saida: &Path, nomes: &[String]) -> Resultado<(usize, u64)> {
    let filtro: BTreeSet<String> = nomes.iter().map(|n| pasta_do_jogo(Path::new(""), n).to_string_lossy().into_owned()).collect();
    exportar_filtrados(origem, saida, Some(&filtro))
}

fn exportar_filtrados(origem: &Path, saida: &Path, filtro: Option<&BTreeSet<String>>) -> Resultado<(usize, u64)> {
    let _vez = esperar_a_vez();
    if depois_de(saida, origem).is_some() || depois_de(origem, saida).is_some() {
        return Err(t!("Escolha uma pasta fora da pasta dos backups.").into());
    }
    fs::create_dir_all(saida).map_err(erro!("Não consegui criar {0}: {1}", saida))?;
    let mut jogos = 0usize;
    let mut bytes = 0u64;
    for (nome, steam) in jogos_guardados(origem) {
        if let Some(permitidos) = filtro {
            let chave_pasta = pasta_do_jogo(Path::new(""), &nome).to_string_lossy().into_owned();
            if !permitidos.contains(&chave_pasta) {
                continue;
            }
        }
        let copias = listar(origem, &nome);
        let todas: Vec<&Copia> = copias.iter().collect();
        // Da mais nova para a mais velha. Se a mais nova parece corrompida, vai junto a última boa.
        let mut perfis = BTreeSet::new();
        let vao: Vec<&Copia> = todas
            .iter()
            .copied()
            .filter(|c| perfis.insert(&c.perfil) || ultimo_bom(&todas, &c.perfil).is_some_and(|b| b.arquivo == c.arquivo))
            .collect();
        if vao.is_empty() {
            continue;
        }
        let pasta_dest = pasta_do_jogo(saida, &nome);
        fs::create_dir_all(&pasta_dest).map_err(erro!("Não consegui criar {0}: {1}", pasta_dest))?;
        let ficha = serde_json::to_vec_pretty(&FichaJogo { nome: nome.clone(), steam }).map_err(|e| e.to_string())?;
        let ficha_dest = pasta_dest.join(FICHA_JOGO);
        fs::write(&ficha_dest, ficha).map_err(erro!("Não consegui salvar {0}: {1}", ficha_dest))?;
        for copia in vao {
            let Some(arq_nome) = copia.arquivo.file_name() else { continue };
            let dest_arq = pasta_dest.join(arq_nome);
            bytes += fs::copy(&copia.arquivo, &dest_arq).map_err(erro!("Não consegui copiar {0}: {1}", dest_arq))?;
        }
        jogos += 1;
    }
    Ok((jogos, bytes))
}

/// Importa um pacote gerado por `exportar_tudo` (ou outra pasta de backups do app) para `destino`.
/// Valida cada `.zip` antes de copiar e nunca sobrescreve backups já existentes com o mesmo nome.
/// Devolve `(jogos_importados, backups_importados, ignorados_ou_ja_existentes)`.
pub fn importar_tudo(origem_externa: &Path, destino: &Path) -> Resultado<(usize, usize, usize)> {
    let _vez = esperar_a_vez();
    if depois_de(origem_externa, destino).is_some() || depois_de(destino, origem_externa).is_some() {
        return Err(t!("Escolha uma pasta fora da pasta dos backups.").into());
    }
    crate::config::nuvem_aberta(destino)?;
    let entradas = fs::read_dir(origem_externa)
        .map_err(erro!("Não consegui abrir {0}: {1}", origem_externa))?;
    fs::create_dir_all(destino).map_err(erro!("Não consegui criar {0}: {1}", destino))?;

    let mut jogos = 0usize;
    let mut importados = 0usize;
    let mut ignorados = 0usize;
    for item in entradas.flatten() {
        let pasta = item.path();
        if !pasta.is_dir() {
            continue;
        }
        let Ok(ficha_bytes) = fs::read(pasta.join(FICHA_JOGO)) else { continue };
        let Ok(ficha) = serde_json::from_slice::<FichaJogo>(&ficha_bytes) else { continue };
        if ficha.nome.trim().is_empty() {
            continue;
        }
        let pasta_dest = pasta_do_jogo(destino, &ficha.nome);
        let mut importou_deste = false;
        let Ok(arqs) = fs::read_dir(&pasta) else { continue };
        for arq in arqs.flatten().map(|e| e.path()) {
            if !arq.is_file() || arq.extension().is_none_or(|e| !e.eq_ignore_ascii_case("zip")) {
                continue;
            }
            let Some(nome_arq) = arq.file_name() else { continue };
            // As mesmas conferências de um save importado: tamanho, caminhos e Registro.
            let serve = conferir_de_fora(&arq).and_then(|()| {
                let mut zip = abrir(&arq)?;
                let com_ficha = ler_ficha(&mut zip)?.is_some();
                arquivos_do_zip(&mut zip, com_ficha)?;
                ler_ficha_registro(&mut zip)?.map_or(Ok(()), |snap| windows_registry::conferir(&snap, &ficha.nome))
            });
            if serve.is_err() {
                ignorados += 1;
                continue;
            }
            fs::create_dir_all(&pasta_dest).map_err(erro!("Não consegui criar {0}: {1}", pasta_dest))?;
            let ficha_dest = pasta_dest.join(FICHA_JOGO);
            if !ficha_dest.exists() {
                let _ = fs::write(&ficha_dest, &ficha_bytes);
            }
            let final_dest = pasta_dest.join(nome_arq);
            if final_dest.exists() {
                ignorados += 1;
                continue;
            }
            let tmp = pasta_dest.join(format!("_imp_{}.tmp", nome_arq.to_string_lossy()));
            if fs::copy(&arq, &tmp).is_ok() && fs::rename(&tmp, &final_dest).is_ok() {
                importados += 1;
                importou_deste = true;
            } else {
                let _ = fs::remove_file(&tmp);
                ignorados += 1;
            }
        }
        if importou_deste {
            jogos += 1;
        }
    }
    Ok((jogos, importados, ignorados))
}

type Finais<'a> = BTreeMap<(usize, &'a str), PathBuf>;

/// Os saves de agora e os outros arquivos que a cópia substituiria.
fn tudo_o_que_ha(saves: &[PathBuf], finais: &Finais, regras: &[String]) -> Vec<PathBuf> {
    let mut atuais: Vec<PathBuf> = saves.iter().filter(|s| s.exists()).cloned().collect();
    for f in finais.values().filter(|f| f.is_file()) {
        // Uma cópia antiga pode trazer de volta o que as novas deixam de fora.
        let vai_junto = |s: &PathBuf| depois_de(f, s).is_some_and(|r| !caminho_sem_save(&r.join("/"), regras));
        if !atuais.iter().any(vai_junto) {
            atuais.push(f.clone());
        }
    }
    atuais
}

/// Troca o save em uso por outro do mesmo jogo, ou por nenhum, para começar do zero.
///
/// O de agora é copiado antes e sai inteiro do lugar, porque um arquivo que sobrasse se misturaria com o outro save.
/// Se algo falhar, ele volta para onde estava.
pub fn trocar_de_save(
    destino: &Path,
    alvo: &Alvo,
    saves: &[PathBuf],
    amb: &Ambiente,
    plano: Option<&Plano>,
) -> Resultado<usize> {
    let _vez = esperar_a_vez();
    let (finais, registro) = match plano {
        Some(p) => {
            conferir(&p.arquivo)?;
            (p.finais()?, registro_do_plano(p, alvo.nome)?)
        }
        None => (Finais::new(), None),
    };
    let atuais = tudo_o_que_ha(saves, &finais, alvo.ignorados);
    let antes = retratar_com(&atuais, alvo.ignorados);
    let grupos = agrupar(&atuais, amb, alvo.pasta, destino, alvo.ignorados)?;
    let tem_reg_atual = windows_registry::existe(&windows_registry::chaves_do_jogo(alvo.nome));
    if !grupos.is_empty() || tem_reg_atual {
        guardar_na_vez(destino, alvo, &atuais, amb, Origem::Normal)
            .map_err(|e| t!("Não troquei nada, porque não consegui fazer backup do save atual antes. {0}", e))?;
    }
    if retratar_com(&atuais, alvo.ignorados) != antes {
        return Err(t!("O save mudou durante a troca, então não troquei nada. Feche o jogo e tente de novo.").into());
    }

    let mut afastados: Vec<(PathBuf, PathBuf)> = Vec::new();
    // Até tudo sair do lugar, o que está nos destinos ainda é o save de agora.
    let mut colocando = false;
    let feito: Resultado<usize> = (|| {
        for (arquivo, _) in grupos.iter().flat_map(|g| &g.arquivos) {
            let mut nome = arquivo.file_name().unwrap_or_default().to_os_string();
            nome.push(".save-anterior.tmp");
            let lado = arquivo.with_file_name(nome);
            fs::rename(arquivo, &lado).map_err(erro!("Não consegui mover {0}: {1}", arquivo))?;
            afastados.push((arquivo.clone(), lado));
        }
        colocando = true;
        let mut total = match plano {
            Some(p) if !finais.is_empty() => colocar(p, &finais)?,
            _ => 0,
        };
        if let Some(snap) = &registro {
            total += windows_registry::restaurar(snap, alvo.nome)?;
        }
        Ok(total)
    })();
    match feito {
        Ok(n) => {
            for (_, lado) in &afastados {
                // O conteúdo já está na cópia. Se o sistema não deixar apagar, sobra só um arquivo sem uso.
                let _ = fs::remove_file(lado);
            }
            for save in atuais.iter().filter(|s| s.is_dir()) {
                tirar_pastas_vazias(save);
            }
            Ok(n)
        }
        Err(e) => {
            for novo in finais.values().filter(|_| colocando) {
                let _ = fs::remove_file(novo);
            }
            let presos = afastados.iter().filter(|(lugar, lado)| fs::rename(lado, lugar).is_err()).count();
            Err(if presos == 0 {
                t!("Não troquei nada, e o save de antes continua no lugar. {0}", e)
            } else {
                t!("A troca parou no meio. O save de antes está nos backups. {0}", e)
            })
        }
    }
}

/// Apaga as pastas vazias que ficaram dentro da pasta do save, mas não ela.
fn tirar_pastas_vazias(pasta: &Path) {
    for item in fs::read_dir(pasta).into_iter().flatten().flatten() {
        if item.file_type().is_ok_and(|t| t.is_dir()) {
            tirar_pastas_vazias(&item.path());
            // Só funciona se estiver mesmo vazia.
            let _ = fs::remove_dir(item.path());
        }
    }
}

/// Restaura uma cópia. Se ela for de outro save do jogo, troca um pelo outro em vez de misturar os dois.
pub fn aplicar(destino: &Path, alvo: &Alvo, saves: &[PathBuf], amb: &Ambiente, plano: &Plano) -> Resultado<usize> {
    if plano.perfil == alvo.perfil {
        restaurar(destino, alvo, saves, amb, plano)
    } else {
        trocar_de_save(destino, alvo, saves, amb, Some(plano))
    }
}

/// Escreve os arquivos da cópia nos lugares do plano.
fn colocar(plano: &Plano, finais: &Finais) -> Resultado<usize> {
    let mut zip = abrir(&plano.arquivo)?;
    let com_ficha = ler_ficha(&mut zip)?.is_some();
    let itens = arquivos_do_zip(&mut zip, com_ficha)?;
    let mut feitos = 0;
    for item in itens {
        let Some(final_) = finais.get(&(item.raiz, item.relativo.as_str())) else { continue };
        let parcial = |e: String| t!("Parei depois de {0} arquivos. {1} O save anterior está no histórico.", feitos, e);
        let mut e = zip.by_index(item.indice).map_err(|e| parcial(e.to_string()))?;
        trocar(&mut e, final_).map_err(erro!("Não consegui salvar {0}: {1}", final_)).map_err(parcial)?;
        feitos += 1;
    }
    Ok(feitos)
}

/// Grava ao lado e troca no fim, para nunca deixar um save pela metade.
fn trocar(entrada: &mut impl Read, final_: &Path) -> io::Result<()> {
    if let Some(mae) = final_.parent() {
        fs::create_dir_all(mae)?;
    }
    let mut nome = final_.file_name().unwrap_or_default().to_os_string();
    nome.push(".copia.tmp");
    let temporario = final_.with_file_name(nome);
    let feito = (|| {
        let mut saida = File::create(&temporario)?;
        io::copy(entrada, &mut saida)?;
        saida.sync_all()?;
        drop(saida);
        match fs::rename(&temporario, final_) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && final_.exists() => {
                // No Windows, `rename` falha se o save antigo estiver marcado como somente leitura.
                if let Ok(meta) = fs::metadata(final_) {
                    let mut perms = meta.permissions();
                    if perms.readonly() {
                        perms.set_readonly(false);
                        let _ = fs::set_permissions(final_, perms);
                        return fs::rename(&temporario, final_);
                    }
                }
                Err(e)
            }
            Err(e) => Err(e),
        }
    })();
    if feito.is_err() {
        let _ = fs::remove_file(&temporario);
    }
    feito
}
