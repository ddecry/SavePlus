//! Atualização do próprio app pelas releases do GitHub.
//!
//! O pacote baixado só é instalado com uma assinatura feita com a chave do autor, que não fica no GitHub. O comentário
//! assinado diz a versão e o sistema, para um pacote antigo não passar por novo. Sem a chave pública em
//! `assets/update-key.pub`, o app avisa da versão nova e não troca nada. Ver `scripts/sign.sh`.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::{NOME, t};

pub const REPOSITORIO: &str = "ddecry/SavePlus";
const CHAVE: &str = include_str!("../../assets/update-key.pub");
/// Mais que isso não é o app.
const MAIOR_PACOTE: u64 = 100 << 20;
const MAIOR_ASSINATURA: u64 = 64 << 10;

const SISTEMA: &str = if cfg!(windows) {
    "windows"
} else if cfg!(target_os = "macos") {
    "mac"
} else {
    "linux"
};

/// O pacote de cada sistema na release do GitHub: um único `.zip` por sistema, usado tanto para baixar quanto para
/// atualização automática.
pub const ARQUIVO: &str = if cfg!(windows) {
    "SavePlus-Windows.zip"
} else if cfg!(target_os = "macos") {
    "SavePlus-macOS.zip"
} else {
    "SavePlus-Linux.zip"
};

/// De onde vêm as versões e a chave que confere cada uma.
#[derive(Debug, Clone)]
pub struct Fonte {
    /// A lista de versões. Com `/latest` no fim, o GitHub responde só a última que não é de teste.
    pub api: String,
    /// Todo pacote precisa vir daqui.
    pub arquivos: String,
    /// A assinatura de cada pacote fica no repositório, em `signatures/`, e não na página da versão.
    pub assinaturas: String,
    pub chave: String,
}

impl Default for Fonte {
    fn default() -> Self {
        #[cfg(debug_assertions)]
        if let Ok(casa) = std::env::var("ATUALIZACAO_DE_TESTE") {
            let chave = std::env::var("ATUALIZACAO_CHAVE").unwrap_or_default();
            return Self { api: format!("{casa}/lista"), arquivos: format!("{casa}/"), assinaturas: format!("{casa}/signatures/"), chave };
        }
        Self {
            api: format!("https://api.github.com/repos/{REPOSITORIO}/releases"),
            arquivos: format!("https://github.com/{REPOSITORIO}/releases/"),
            assinaturas: format!("https://raw.githubusercontent.com/{REPOSITORIO}/main/signatures/"),
            chave: CHAVE.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nova {
    pub versao: String,
    /// Página da versão, para quando o app não puder trocar sozinho.
    pub pagina: String,
    /// O pacote deste sistema, quando ele já tem assinatura.
    pub pacote: Option<Pacote>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pacote {
    pub endereco: String,
    pub assinatura: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Achado {
    /// O autor ainda não publicou nenhuma versão.
    NadaPublicado,
    EmDia,
    Nova(Nova),
}

/// Os números de uma versão como `1.2.3` ou `v1.2.3`, em ordem de comparar. O último é o de uma versão de teste, como
/// `1.2.3-beta.1`, que vem antes da `1.2.3` pronta.
pub fn numeros(versao: &str) -> Option<[u32; 4]> {
    let versao = versao.trim();
    let versao = versao.strip_prefix('v').unwrap_or(versao);
    let (pronta, teste) = match versao.split_once("-beta.") {
        Some((pronta, n)) => (pronta, n.parse().ok().filter(|n| *n < u32::MAX)?),
        None => (versao, u32::MAX),
    };
    let mut partes = pronta.split('.').map(|p| p.parse().ok());
    let numeros = [partes.next()??, partes.next()??, partes.next().unwrap_or(Some(0))?, teste];
    partes.next().is_none().then_some(numeros)
}

/// Quem usa uma versão de teste também recebe as próximas. Os outros só recebem as prontas.
fn de_teste(versao: &str) -> bool {
    numeros(versao).is_some_and(|n| n[3] != u32::MAX)
}

fn mais_nova(versao: &str, atual: &str) -> bool {
    numeros(versao).zip(numeros(atual)).is_some_and(|(nova, atual)| nova > atual)
}

impl Fonte {
    fn agente(&self) -> ureq::Agent {
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .https_only(self.api.starts_with("https://"))
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(600)))
            .user_agent(NOME)
            .tls_config(tls)
            .build()
            .into()
    }

    fn buscar(&self, endereco: &str, limite: u64) -> Result<Vec<u8>, String> {
        let mut resposta = self.agente().get(endereco).call().map_err(sem_resposta)?;
        if resposta.status() != 200 {
            return Err(sem_resposta(resposta.status()));
        }
        resposta.body_mut().with_config().limit(limite).read_to_vec().map_err(sem_resposta)
    }

    /// Pergunta ao GitHub qual é a última versão.
    pub fn procurar(&self, atual: &str) -> Result<Achado, String> {
        #[derive(Deserialize)]
        struct Release {
            tag_name: String,
            assets: Vec<Arquivo>,
            #[serde(default)]
            draft: bool,
        }
        #[derive(Deserialize)]
        struct Arquivo {
            name: String,
            browser_download_url: String,
        }
        let testa = de_teste(atual);
        let endereco = if testa { format!("{}?per_page=30", self.api) } else { format!("{}/latest", self.api) };
        let pedido = self.agente().get(&endereco).header("accept", "application/vnd.github+json").call();
        let mut resposta = pedido.map_err(sem_resposta)?;
        match resposta.status().as_u16() {
            200 => {}
            404 => return Ok(Achado::NadaPublicado),
            outro => return Err(sem_resposta(outro)),
        }
        let texto = resposta.body_mut().read_to_string().map_err(sem_resposta)?;
        let release: Release = if testa {
            let todas: Vec<Release> = serde_json::from_str(&texto).map_err(sem_resposta)?;
            let publicadas = todas.into_iter().filter(|r| !r.draft && numeros(&r.tag_name).is_some());
            let Some(ultima) = publicadas.max_by_key(|r| numeros(&r.tag_name)) else {
                return Ok(Achado::NadaPublicado);
            };
            ultima
        } else {
            serde_json::from_str(&texto).map_err(sem_resposta)?
        };
        let versao = release.tag_name.trim_start_matches('v').to_string();
        if !mais_nova(&versao, atual) {
            return Ok(Achado::EmDia);
        }
        let endereco = || {
            let arquivo = release.assets.iter().find(|a| a.name == ARQUIVO)?;
            let mesmo_lugar = arquivo
                .browser_download_url
                .get(..self.arquivos.len())
                .is_some_and(|prefixo| prefixo.eq_ignore_ascii_case(&self.arquivos));
            mesmo_lugar.then(|| arquivo.browser_download_url.clone())
        };
        // Sem chave ou sem assinatura, não há o que instalar: o app só mostra a página.
        let pacote = endereco().filter(|_| !self.chave.trim().is_empty()).and_then(|endereco| {
            let assinatura = format!("{}{versao}/{ARQUIVO}.minisig", self.assinaturas);
            Some(Pacote { endereco, assinatura: self.buscar(&assinatura, MAIOR_ASSINATURA).ok()? })
        });
        let pagina = format!("{}tag/{}", self.arquivos, release.tag_name);
        Ok(Achado::Nova(Nova { versao, pagina, pacote }))
    }

    /// Baixa o pacote, confere e deixa pronto em `pasta`.
    pub fn baixar(&self, nova: &Nova, atual: &str, pasta: &Path) -> Result<(), String> {
        let Pacote { endereco, assinatura } = nova.pacote.as_ref().ok_or_else(reprovado)?;
        let pacote = self.buscar(endereco, MAIOR_PACOTE)?;
        if self.conferir(&pacote, assinatura, atual).as_ref() != Some(&nova.versao) {
            return Err(reprovado());
        }
        let gravar = || {
            fs::create_dir_all(pasta)?;
            // O pacote entra por último: sem ele, uma gravação pela metade não conta.
            let _ = fs::remove_file(pasta.join(PACOTE));
            fs::write(pasta.join(ASSINATURA), assinatura)?;
            fs::write(pasta.join("parte"), &pacote)?;
            fs::rename(pasta.join("parte"), pasta.join(PACOTE))
        };
        gravar().map_err(|e| t!("Não consegui gravar a atualização: {0}", e))
    }

    /// A versão de um pacote, se ele for do autor, deste sistema e mais novo que `atual`.
    fn conferir(&self, pacote: &[u8], assinatura: &[u8], atual: &str) -> Option<String> {
        let chave = PublicKey::decode(self.chave.trim()).ok()?;
        let assinatura = Signature::decode(std::str::from_utf8(assinatura).ok()?).ok()?;
        chave.verify(pacote, &assinatura, false).ok()?;
        let mut partes = assinatura.trusted_comment().split_whitespace();
        let (nome, versao, sistema) = (partes.next()?, partes.next()?, partes.next()?);
        (nome == NOME && sistema == SISTEMA && mais_nova(versao, atual)).then(|| versao.to_string())
    }

    /// O pacote pronto em `pasta`, conferido de novo. O que não serve mais é apagado.
    fn pronto(&self, atual: &str, pasta: &Path) -> Option<(String, Vec<u8>)> {
        let pacote = fs::read(pasta.join(PACOTE)).ok()?;
        let assinatura = fs::read(pasta.join(ASSINATURA)).unwrap_or_default();
        let versao = self.conferir(&pacote, &assinatura, atual);
        if versao.is_none() {
            descartar(pasta);
        }
        versao.map(|v| (v, pacote))
    }

    /// Troca o `programa` pelo que está pronto em `pasta` e devolve a versão nova. `None` se não há nada pronto.
    /// O de antes fica ao lado, para [`voltar`].
    pub fn instalar(&self, atual: &str, pasta: &Path, programa: &Path) -> Result<Option<String>, String> {
        let Some((versao, pacote)) = self.pronto(atual, pasta) else { return Ok(None) };
        // Sai antes da troca: se algo der errado, a próxima abertura não tenta de novo sem parar.
        descartar(pasta);
        let feito = trocar(&pacote, programa);
        if feito.is_err() {
            recusar(pasta, &versao);
        }
        feito.map(|()| Some(versao)).map_err(|e| t!("Não consegui trocar o app pela versão nova: {0}", e))
    }
}

fn sem_resposta(e: impl std::fmt::Display) -> String {
    t!("Não consegui buscar a atualização: {0}", e)
}

fn reprovado() -> String {
    t!("O arquivo da versão nova não passou na conferência. Nada foi instalado.").into()
}

const PACOTE: &str = "pacote.zip";
const ASSINATURA: &str = "pacote.zip.minisig";
const RECUSADA: &str = "recusada";

fn descartar(pasta: &Path) {
    for nome in [PACOTE, ASSINATURA] {
        let _ = fs::remove_file(pasta.join(nome));
    }
}

/// Onde a atualização espera a hora da troca.
pub fn pasta() -> PathBuf {
    crate::config::arquivo_padrao().with_file_name("atualizacao")
}

/// Anota que esta versão não deu certo aqui, para o app não insistir sozinho.
pub fn recusar(pasta: &Path, versao: &str) {
    let _ = fs::create_dir_all(pasta);
    let _ = fs::write(pasta.join(RECUSADA), versao);
}

pub fn recusada(pasta: &Path, versao: &str) -> bool {
    fs::read_to_string(pasta.join(RECUSADA)).is_ok_and(|v| v == versao)
}

/// O que a troca substitui: no Mac, a pasta `.app` inteira; nos outros, o arquivo do programa.
/// A resposta é a da primeira vez, porque depois da troca o Linux passa a dizer o nome novo do programa de antes.
pub fn programa() -> Option<PathBuf> {
    static PROGRAMA: OnceLock<Option<PathBuf>> = OnceLock::new();
    let achar = || {
        let programa = std::env::current_exe().ok()?;
        if cfg!(target_os = "macos") {
            return programa.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(PathBuf::from);
        }
        Some(programa)
    };
    PROGRAMA.get_or_init(achar).clone()
}

fn vizinho(programa: &Path, fim: &str) -> PathBuf {
    let mut nome = OsString::from(if cfg!(target_os = "macos") { "." } else { "" });
    nome.push(programa.file_name().unwrap_or_default());
    nome.push(fim);
    programa.with_file_name(nome)
}

/// Se o app consegue se trocar no lugar onde está.
pub fn pode_trocar(programa: &Path) -> bool {
    // O Mac abre um app recém-baixado de uma pasta provisória, só de leitura.
    if programa.to_string_lossy().contains("/AppTranslocation/") {
        return false;
    }
    let teste = vizinho(programa, ".teste");
    let pode = fs::write(&teste, "").is_ok();
    let _ = fs::remove_file(teste);
    pode
}

fn trocar(pacote: &[u8], programa: &Path) -> io::Result<()> {
    let novo = vizinho(programa, ".novo");
    apagar(&novo)?;
    let feito = extrair(pacote, &novo).and_then(|()| {
        let antigo = vizinho(programa, ".antigo");
        apagar(&antigo)?;
        // Um programa aberto não pode ser apagado no Windows, mas pode mudar de nome.
        fs::rename(programa, &antigo)?;
        fs::rename(&novo, programa).inspect_err(|_| {
            let _ = fs::rename(&antigo, programa);
        })
    });
    if feito.is_err() {
        let _ = apagar(&novo);
    }
    feito
}

fn apagar(caminho: &Path) -> io::Result<()> {
    let feito = if caminho.is_dir() { fs::remove_dir_all(caminho) } else { fs::remove_file(caminho) };
    feito.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

/// Tira do pacote só o programa e o põe em `novo`.
fn extrair(pacote: &[u8], novo: &Path) -> io::Result<()> {
    let raiz = match SISTEMA {
        "mac" => format!("{NOME}.app"),
        _ => format!("{NOME}/{NOME}{}", std::env::consts::EXE_SUFFIX),
    };
    let mut zip = zip::ZipArchive::new(io::Cursor::new(pacote))?;
    let mut achou = false;
    for i in 0..zip.len() {
        let mut item = zip.by_index(i)?;
        let Some(caminho) = item.enclosed_name() else { continue };
        let Ok(dentro) = caminho.strip_prefix(&raiz) else { continue };
        let destino = if dentro.as_os_str().is_empty() { novo.to_path_buf() } else { novo.join(dentro) };
        if item.is_dir() {
            fs::create_dir_all(destino)?;
            continue;
        }
        let mut dados = Vec::new();
        item.read_to_end(&mut dados)?;
        if let Some(pasta) = destino.parent() {
            fs::create_dir_all(pasta)?;
        }
        fs::write(&destino, dados)?;
        #[cfg(unix)]
        if let Some(modo) = item.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&destino, fs::Permissions::from_mode(modo & 0o777))?;
        }
        achou = true;
    }
    if achou { Ok(()) } else { Err(io::ErrorKind::InvalidData.into()) }
}

/// Põe de volta o programa de antes da troca.
pub fn voltar(programa: &Path) -> io::Result<()> {
    let antigo = vizinho(programa, ".antigo");
    if !antigo.exists() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let ruim = vizinho(programa, ".novo");
    apagar(&ruim)?;
    if programa.exists() {
        fs::rename(programa, &ruim)?;
    }
    fs::rename(antigo, programa)?;
    // No Windows o arquivo pode estar preso; ele sai na próxima troca.
    let _ = apagar(&ruim);
    Ok(())
}

/// Com a versão nova funcionando, a de antes não faz mais falta.
pub fn limpar(programa: &Path) {
    for fim in [".antigo", ".novo"] {
        let _ = apagar(&vizinho(programa, fim));
    }
}

/// Abre o programa com os mesmos argumentos de agora.
pub fn abrir(programa: &Path) -> io::Result<()> {
    let argumentos: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut comando;
    if cfg!(target_os = "macos") {
        comando = std::process::Command::new("/usr/bin/open");
        comando.arg("-n").arg(programa).arg("--args");
    } else {
        comando = std::process::Command::new(programa);
    }
    comando.args(argumentos).spawn().map(drop)
}
