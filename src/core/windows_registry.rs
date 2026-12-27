//! Leitura, serialização e restauração segura de saves guardados no Registro do Windows (`HKCU`).
//!
//! As chaves conhecidas vêm de `assets/data/registry-keys.txt.gz` (gerado do manifesto do Ludusavi).
//! No macOS/Linux, a consulta da lista e o formato de snapshot continuam disponíveis para leitura e testes,
//! mas nada é lido nem gravado no sistema.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::database::chave;

static REGISTROS: &[u8] = include_bytes!("../../assets/data/registry-keys.txt.gz");

static MAPA: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(|| {
    let mut texto = String::new();
    flate2::read::GzDecoder::new(REGISTROS)
        .read_to_string(&mut texto)
        .expect("a lista embutida de registros é gerada junto com o programa");
    let mut mapa: HashMap<String, Vec<String>> = HashMap::new();
    for linha in texto.lines() {
        let mut partes = linha.split('|');
        let Some(nome) = partes.next() else { continue };
        let chaves: Vec<String> = partes.filter(|p| !p.is_empty()).map(String::from).collect();
        if !chaves.is_empty() {
            mapa.entry(chave(nome)).or_default().extend(chaves);
        }
    }
    mapa
});

/// Chaves conhecidas em `HKEY_CURRENT_USER` onde este jogo guarda o save no Windows.
pub fn chaves_do_jogo(nome: &str) -> Vec<String> {
    MAPA.get(&chave(nome)).cloned().unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValorReg {
    pub tipo: u32,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChaveReg {
    pub valores: BTreeMap<String, ValorReg>,
    pub subchaves: BTreeMap<String, ChaveReg>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotRegistro {
    pub versao: u32,
    pub chaves: BTreeMap<String, ChaveReg>,
}

impl SnapshotRegistro {
    pub fn total_valores(&self) -> usize {
        fn contar(c: &ChaveReg) -> usize {
            c.valores.len() + c.subchaves.values().map(contar).sum::<usize>()
        }
        self.chaves.values().map(contar).sum()
    }

    pub fn vazio(&self) -> bool {
        self.chaves.is_empty()
    }
}

/// Partes do Registro que mandam no Windows ou em outros programas, e nunca são save.
const PROIBIDAS: [&str; 8] = [
    r"software\microsoft\windows",
    r"software\microsoft\windows nt",
    r"software\microsoft\command processor",
    r"software\microsoft\powershell",
    r"software\microsoft\internet explorer",
    r"software\policies",
    r"software\classes",
    r"software\wow6432node",
];

/// Garante que uma chave do Registro fica dentro de `Software\<Estudio ou Jogo>` e nunca toca em áreas do sistema.
pub fn chave_segura(caminho: &str) -> bool {
    let limpo = caminho.replace('/', "\\").to_lowercase();
    let partes: Vec<&str> = limpo.split('\\').collect();
    let ruim = |p: &&str| p.trim().is_empty() || *p == "." || *p == ".." || p.contains('\0');
    partes.len() >= 2 && partes[0] == "software" && !partes.iter().any(ruim) && !PROIBIDAS.iter().any(|p| dentro(&limpo, p))
}

/// Se `caminho` é `mae` ou está dentro dela. Os dois já em minúsculas.
fn dentro(caminho: &str, mae: &str) -> bool {
    caminho.strip_prefix(mae).is_some_and(|resto| resto.is_empty() || resto.starts_with('\\'))
}

/// Recusa dados que não são do save deste jogo. Vale para tudo o que vem de um backup, que pode ter sido feito por
/// outra pessoa: só passam as chaves conhecidas do jogo, e cada subchave é conferida com o caminho inteiro.
pub fn conferir(snap: &SnapshotRegistro, jogo: &str) -> Result<(), String> {
    fn subchaves_seguras(caminho: &str, dados: &ChaveReg, prof: usize) -> bool {
        prof <= LIMITE_PROFUNDIDADE
            && dados.valores.values().all(|v| v.tipo != LINK)
            && dados.subchaves.iter().all(|(nome, filha)| {
                let inteiro = format!("{caminho}\\{nome}");
                !nome.contains(['\\', '/']) && chave_segura(&inteiro) && subchaves_seguras(&inteiro, filha, prof + 1)
            })
    }
    let minhas: Vec<String> = chaves_do_jogo(jogo).iter().map(|c| c.replace('/', "\\").to_lowercase()).collect();
    for (caminho, dados) in &snap.chaves {
        let limpo = caminho.replace('/', "\\").to_lowercase();
        if !chave_segura(caminho) || !subchaves_seguras(caminho, dados, 0) || !minhas.iter().any(|m| dentro(&limpo, m)) {
            return Err(crate::t!(
                "Este backup quer mudar uma parte do Registro do Windows que não é deste jogo, então não usei: {0}",
                caminho
            ));
        }
    }
    Ok(())
}

/// Um valor que aponta para outra chave. Nenhum save usa.
const LINK: u32 = 6;
const LIMITE_PROFUNDIDADE: usize = 16;
const LIMITE_VALORES: usize = 20_000;
const LIMITE_BYTES: usize = 10 << 20;
/// Quanto o arquivo com os dados pode ocupar. Cada byte guardado vira até uns 20 no texto.
pub const LIMITE_TEXTO: u64 = 512 << 20;

/// Soma o que já foi lido, para um backup do Registro nunca sair pela metade sem ninguém saber.
#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Lido {
    valores: usize,
    bytes: usize,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Lido {
    fn somar(&mut self, bytes: usize, prof: usize) -> Result<(), String> {
        self.valores += 1;
        self.bytes += bytes;
        if self.valores > LIMITE_VALORES || self.bytes > LIMITE_BYTES || prof > LIMITE_PROFUNDIDADE {
            return Err(crate::t!("O jogo tem dados demais no Registro do Windows, e o backup ficaria incompleto.").into());
        }
        Ok(())
    }
}

/// Verifica se alguma das chaves HKCU deste jogo existe agora neste Windows.
#[cfg(windows)]
pub fn existe(chaves: &[String]) -> bool {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    chaves.iter().filter(|c| chave_segura(c)).any(|c| hkcu.open_subkey(c).is_ok())
}

#[cfg(not(windows))]
pub fn existe(_chaves: &[String]) -> bool {
    false
}

/// Captura todas as chaves HKCU existentes deste jogo em um snapshot pronto para ir no `.zip`.
/// Se algo não puder ser lido, avisa em vez de guardar só uma parte.
#[cfg(windows)]
pub fn capturar(chaves: &[String]) -> Result<Option<SnapshotRegistro>, String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let mut snap = SnapshotRegistro { versao: 1, chaves: BTreeMap::new() };
    let mut lido = Lido::default();
    for caminho in chaves.iter().filter(|c| chave_segura(c)) {
        let sub = match hkcu.open_subkey(caminho) {
            Ok(sub) => sub,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(nao_li(caminho, e)),
        };
        snap.chaves.insert(caminho.clone(), ler_chave(&sub, caminho, 0, &mut lido)?);
    }
    Ok((!snap.vazio()).then_some(snap))
}

#[cfg(windows)]
fn nao_li(caminho: &str, e: std::io::Error) -> String {
    crate::t!("Não consegui ler o Registro do Windows ({0}): {1}", caminho, e)
}

#[cfg(windows)]
fn ler_chave(chave: &winreg::RegKey, caminho: &str, prof: usize, lido: &mut Lido) -> Result<ChaveReg, String> {
    let mut out = ChaveReg::default();
    for item in chave.enum_values() {
        let (nome, valor) = item.map_err(|e| nao_li(caminho, e))?;
        lido.somar(valor.bytes.len(), prof)?;
        out.valores.insert(nome, ValorReg { tipo: valor.vtype as u32, bytes: valor.bytes.into_owned() });
    }
    for nome in chave.enum_keys() {
        let nome = nome.map_err(|e| nao_li(caminho, e))?;
        lido.somar(0, prof + 1)?;
        let inteiro = format!("{caminho}\\{nome}");
        let filha = chave.open_subkey(&nome).map_err(|e| nao_li(&inteiro, e))?;
        out.subchaves.insert(nome, ler_chave(&filha, &inteiro, prof + 1, lido)?);
    }
    Ok(out)
}

#[cfg(not(windows))]
pub fn capturar(_chaves: &[String]) -> Result<Option<SnapshotRegistro>, String> {
    Ok(None)
}

/// Restaura as chaves do snapshot em `HKEY_CURRENT_USER`, se todas forem deste jogo.
#[cfg(windows)]
pub fn restaurar(snap: &SnapshotRegistro, jogo: &str) -> Result<usize, String> {
    conferir(snap, jogo)?;
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let mut restaurados = 0usize;
    for (caminho, dados) in &snap.chaves {
        let (sub, _) = hkcu
            .create_subkey(caminho)
            .map_err(|e| crate::t!("Não consegui gravar no Registro do Windows ({0}): {1}", caminho, e))?;
        restaurados += gravar_chave(&sub, dados)?;
    }
    Ok(restaurados)
}

#[cfg(windows)]
fn tipo_reg(codigo: u32) -> winreg::enums::RegType {
    use winreg::enums::RegType::*;
    match codigo {
        0 => REG_NONE,
        1 => REG_SZ,
        2 => REG_EXPAND_SZ,
        3 => REG_BINARY,
        4 => REG_DWORD,
        5 => REG_DWORD_BIG_ENDIAN,
        6 => REG_LINK,
        7 => REG_MULTI_SZ,
        11 => REG_QWORD,
        _ => REG_BINARY,
    }
}

#[cfg(windows)]
fn gravar_chave(destino: &winreg::RegKey, dados: &ChaveReg) -> Result<usize, String> {
    let mut n = 0usize;
    for (nome, val) in &dados.valores {
        let bruto = winreg::RegValue { bytes: std::borrow::Cow::Borrowed(&val.bytes), vtype: tipo_reg(val.tipo) };
        destino
            .set_raw_value(nome, &bruto)
            .map_err(|e| crate::t!("Não consegui gravar no Registro do Windows ({0}): {1}", nome, e))?;
        n += 1;
    }
    for (subnome, subdados) in &dados.subchaves {
        let (filha, _) = destino
            .create_subkey(subnome)
            .map_err(|e| crate::t!("Não consegui gravar no Registro do Windows ({0}): {1}", subnome, e))?;
        n += gravar_chave(&filha, subdados)?;
    }
    Ok(n)
}

#[cfg(not(windows))]
pub fn restaurar(_snap: &SnapshotRegistro, _jogo: &str) -> Result<usize, String> {
    Ok(0)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn carrega_chaves_embutidas_e_valida_seguranca() {
        assert!(!chaves_do_jogo("Absolute Drift").is_empty());
        assert!(chave_segura(r"Software\Funselektor Labs Inc.\Absolute Drift"));
        assert!(!chave_segura(r"Software"));
        assert!(!chave_segura(r"Software\Microsoft\Windows\CurrentVersion\Run"));
        assert!(!chave_segura(r"Software\..\System"));
        assert!(!chave_segura(r"System\CurrentControlSet"));
        assert!(!chave_segura(r"Software\Classes"));
        assert!(chave_segura(r"Software\Microsoft\Solitaire"));
    }

    #[test]
    fn a_protecao_nao_deixa_de_fora_nenhum_jogo_da_lista() {
        let de_software = |c: &&String| c.to_lowercase().starts_with(r"software\");
        let barradas: Vec<_> = MAPA.values().flatten().filter(de_software).filter(|c| !chave_segura(c)).collect();
        assert!(barradas.is_empty(), "{barradas:?}");
    }

    #[test]
    fn registro_grande_demais_avisa_em_vez_de_cortar() {
        let mut lido = Lido::default();
        assert!((0..LIMITE_VALORES).all(|_| lido.somar(1, 0).is_ok()));
        assert!(lido.somar(1, 0).is_err());
        assert!(Lido::default().somar(LIMITE_BYTES + 1, 0).is_err());
        assert!(Lido::default().somar(0, LIMITE_PROFUNDIDADE + 1).is_err());
    }

    #[test]
    fn snapshot_serializa_e_conta_valores() {
        let mut raiz = ChaveReg::default();
        raiz.valores.insert("Level".into(), ValorReg { tipo: 4, bytes: 7u32.to_le_bytes().to_vec() });
        let snap = SnapshotRegistro {
            versao: 1,
            chaves: [(r"Software\Estudio\Jogo".to_string(), raiz)].into_iter().collect(),
        };
        let json = serde_json::to_vec(&snap).unwrap();
        let lido: SnapshotRegistro = serde_json::from_slice(&json).unwrap();
        assert_eq!(lido, snap);
        assert_eq!(lido.total_valores(), 1);
    }
}
