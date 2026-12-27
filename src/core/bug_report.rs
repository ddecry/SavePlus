//! Leva a pessoa às issues do GitHub com a versão e o sistema já preenchidos.
//!
//! As issues são públicas, então nada daqui pode ter nome, pasta, conta, jogo ou registro da pessoa. O app também não
//! envia nada: ele só abre a página, e quem publica é ela.

use crate::updates::REPOSITORIO;
use crate::covers::codificar_url_sgdb as codificar;
use crate::config::{Config, nuvem_da_pasta};
use crate::translations;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assunto {
    Bug,
    Ideia,
    /// Uma falha de segurança vai para um aviso que só quem cuida do projeto vê.
    Seguranca,
}

/// A página do GitHub para este assunto.
pub fn endereco(assunto: Assunto) -> String {
    let base = format!("https://github.com/{REPOSITORIO}");
    let modelo = match assunto {
        Assunto::Bug => "bug.yml",
        Assunto::Ideia => "idea.yml",
        Assunto::Seguranca => return format!("{base}/security/advisories/new"),
    };
    let campos = [("version", env!("CARGO_PKG_VERSION").into()), ("system", sistema()), ("language", idioma())];
    let campos: String = campos.iter().map(|(nome, valor)| format!("&{nome}={}", codificar(valor))).collect();
    format!("{base}/issues/new?template={modelo}{campos}")
}

/// O que ajuda a achar um problema, para a pessoa colar se quiser. Em inglês, como os modelos.
pub fn detalhes(config: &Config) -> String {
    let sim = |ligado: bool| if ligado { "on" } else { "off" };
    let lugar = match nuvem_da_pasta(&config.destino) {
        Some(nuvem) => nuvem,
        None if config.destino == crate::config::destino_padrao() => "this computer",
        None => "another folder",
    };
    let linhas = [
        format!("SavePlus {}", env!("CARGO_PKG_VERSION")),
        format!("System: {}", sistema()),
        format!("Language: {}", idioma()),
        format!("Backups in: {lugar}"),
        format!("Automatic backup: {}, every {} min", sim(config.automatico), config.intervalo),
        format!("Theme: {:?}", config.tema),
        format!("Interface size: {}", config.tamanho.map_or("automatic".into(), |t| format!("{t}%"))),
        format!("Effects: {}", sim(config.animacoes)),
        format!("Light mode while playing: {}", sim(config.modo_leve)),
    ];
    linhas.join("\n")
}

fn idioma() -> String {
    translations::atual().codigo().into()
}

/// Nome, versão e tipo de processador do sistema, como `macOS 15.2 (aarch64)`.
pub fn sistema() -> String {
    format!("{} ({})", nome_do_sistema(), std::env::consts::ARCH)
}

#[cfg(windows)]
fn nome_do_sistema() -> String {
    let chave = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    let compilacao = chave
        .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .and_then(|c| c.get_value::<String, _>("CurrentBuildNumber"))
        .unwrap_or_default();
    // O próprio Windows 11 ainda se apresenta como 10 no Registro.
    let versao = if compilacao.parse::<u32>().is_ok_and(|n| n >= 22000) { 11 } else { 10 };
    format!("Windows {versao} {compilacao}").trim_end().into()
}

#[cfg(target_os = "macos")]
fn nome_do_sistema() -> String {
    let saida = std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion").output();
    let versao = saida.map(|s| String::from_utf8_lossy(&s.stdout).trim().to_string()).unwrap_or_default();
    format!("macOS {versao}").trim_end().into()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn nome_do_sistema() -> String {
    let texto = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let nome = texto.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="));
    nome.map_or("Linux".into(), |n| n.trim_matches('"').to_string())
}
