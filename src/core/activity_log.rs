//! Registro local do salvamento automático, para descobrir depois por que uma cópia foi ou não foi feita.
//! Fica só neste computador, na pasta de ajustes.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Passando disso, o arquivo vira o antigo e outro começa.
const LIMITE: u64 = 256 << 10;

pub fn arquivo() -> PathBuf {
    crate::config::arquivo_padrao().with_file_name("registro.txt")
}

pub fn anotar(arquivo: &Path, texto: &str) {
    if let Some(pasta) = arquivo.parent() {
        let _ = fs::create_dir_all(pasta);
    }
    if fs::metadata(arquivo).is_ok_and(|m| m.len() > LIMITE) {
        let _ = fs::rename(arquivo, arquivo.with_extension("antigo.txt"));
    }
    // Sem registro o app continua funcionando, então uma falha aqui não interessa a ninguém.
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(arquivo) {
        let _ = writeln!(f, "{} {texto}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}
