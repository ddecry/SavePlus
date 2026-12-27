//! Abrir um jogo pela loja dele ou direto pelo programa.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::library::Jogo;
use crate::processes;

#[derive(Debug, Clone, PartialEq)]
pub enum Jeito {
    /// Endereço que a loja sabe abrir, como `steam://rungameid/620`.
    Loja(String),
    Programa(PathBuf),
}

/// Endereço da Epic para um jogo. `dados` é o arquivo que ela guarda sobre a instalação.
pub fn endereco_da_epic(dados: &serde_json::Value) -> Option<String> {
    let parte = |campo: &str| {
        let texto = dados[campo].as_str()?;
        // Só o que a Epic usa nos códigos dela, para nada mais entrar no endereço.
        let ok = !texto.is_empty() && texto.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
        ok.then_some(texto)
    };
    let app = parte("AppName")?;
    let qual = match (parte("CatalogNamespace"), parte("CatalogItemId")) {
        (Some(loja), Some(item)) => format!("{loja}%3A{item}%3A{app}"),
        _ => app.to_string(),
    };
    Some(format!("com.epicgames.launcher://apps/{qual}?action=launch&silent=true"))
}

/// Como abrir este jogo. O que a pessoa escolheu vale mais; depois a loja, que cuida de atualizar e de entrar na conta.
pub fn jeito(jogo: &Jogo) -> Option<Jeito> {
    let existe = |p: &&PathBuf| p.exists();
    if let Some(p) = jogo.abrir.as_ref().filter(existe) {
        return Some(Jeito::Programa(p.clone()));
    }
    if let (Some("Steam"), Some(id)) = (jogo.loja, jogo.steam) {
        return Some(Jeito::Loja(format!("steam://rungameid/{id}")));
    }
    if let Some(jeito) = &jogo.da_loja {
        return Some(jeito.clone());
    }
    let app = jogo.pasta.as_ref().filter(existe).filter(|p| p.extension().is_some_and(|e| e == "app"));
    let achado = || jogo.pasta.as_deref().and_then(unico_programa);
    app.cloned()
        .or_else(|| jogo.programas.iter().chain(&jogo.visto).find(existe).cloned())
        .or_else(achado)
        .map(Jeito::Programa)
}

/// O programa da pasta do jogo, se só houver um. Com dois ou mais, quem sabe é a pessoa.
fn unico_programa(pasta: &Path) -> Option<PathBuf> {
    let extensao = match std::env::consts::OS {
        "windows" => "exe",
        "macos" => "app",
        _ => return None,
    };
    let programas = std::fs::read_dir(pasta).ok()?.flatten().map(|i| i.path());
    let mut programas = programas
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(extensao)) && !processes::ajudante(p));
    programas.next().filter(|_| programas.next().is_none())
}

pub fn abrir(jeito: &Jeito) -> std::io::Result<()> {
    let mut comando = match jeito {
        Jeito::Loja(endereco) => {
            let mut c = Command::new(match std::env::consts::OS {
                "windows" => "rundll32",
                "macos" => "open",
                _ => "xdg-open",
            });
            if cfg!(windows) {
                c.arg("url.dll,FileProtocolHandler");
            }
            c.arg(endereco);
            c
        }
        Jeito::Programa(p) => {
            // No Mac, o programa fica dentro do `.app`, e é o `.app` que se abre.
            let app = p.ancestors().find(|a| a.extension().is_some_and(|e| e == "app"));
            if let (Some(app), true) = (app, cfg!(target_os = "macos")) {
                let mut c = Command::new("open");
                c.arg(app);
                c
            } else {
                let mut c = Command::new(p);
                // Muitos jogos procuram os arquivos deles a partir da pasta em que foram abertos.
                c.current_dir(p.parent().unwrap_or(Path::new(".")));
                c
            }
        }
    };
    comando.spawn().map(drop)
}
