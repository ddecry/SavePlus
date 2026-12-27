//! O que pode fazer alguém perder um save, ou deixar um backup de fora mexer no computador.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use saveplus_core::paths::Ambiente;
use saveplus_core::backups::{self, Alvo, Guardado, Origem};
use saveplus_core::windows_registry::{ChaveReg, SnapshotRegistro, ValorReg};
use tempfile::TempDir;

fn alvo(nome: &str) -> Alvo<'_> {
    Alvo { nome, steam: None, pasta: None, perfil: "", ignorados: &[] }
}

/// Um backup de verdade, repetido com cada um destes nomes na pasta do jogo.
fn com_estes_nomes(casa: &Path, jogo: &str, nomes: &[&str]) -> PathBuf {
    let (destino, save) = (casa.join("backups"), casa.join("save"));
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("a.sav"), "progresso").unwrap();
    let Guardado::Novo(real) =
        backups::guardar(&destino, &alvo(jogo), &[save], &Ambiente::deste_pc(), Origem::Normal).unwrap()
    else {
        panic!("esperava um backup novo");
    };
    let pasta = backups::pasta_do_jogo(&destino, jogo);
    for nome in nomes {
        fs::copy(&real, pasta.join(nome)).unwrap();
    }
    fs::remove_file(real).unwrap();
    destino
}

fn nomes(destino: &Path, jogo: &str) -> Vec<String> {
    let nome = |c: backups::Copia| c.arquivo.file_name().unwrap().to_string_lossy().into_owned();
    backups::listar(destino, jogo).into_iter().map(nome).collect()
}

const AO_FECHAR: &str = "2026-01-01_10-00-00_ao-fechar.zip";
const AUTOMATICA: &str = "2026-01-02_10-00-00_automatica.zip";
const SUSPEITA: &str = "2026-01-03_10-00-00_suspeita.zip";

#[test]
fn limpar_antigos_deixa_o_ultimo_backup_bom() {
    let casa = TempDir::new().unwrap();
    let destino = com_estes_nomes(casa.path(), "Jogo", &[AO_FECHAR, AUTOMATICA, SUSPEITA]);
    assert_eq!(backups::enxugar_antigos(&destino, "Jogo", &BTreeSet::new()).0, 1);
    assert_eq!(nomes(&destino, "Jogo"), [SUSPEITA, AUTOMATICA]);
}

#[test]
fn limpar_antigos_nao_apaga_nada_se_o_ultimo_bom_nao_abre() {
    let casa = TempDir::new().unwrap();
    let destino = com_estes_nomes(casa.path(), "Jogo", &[AO_FECHAR, AUTOMATICA]);
    fs::write(backups::pasta_do_jogo(&destino, "Jogo").join(AUTOMATICA), "estragado").unwrap();
    assert_eq!(backups::enxugar_antigos(&destino, "Jogo", &BTreeSet::new()).0, 0);
    assert_eq!(nomes(&destino, "Jogo"), [AUTOMATICA, AO_FECHAR]);
}

/// Um jogo da lista que guarda o save no Registro, e a chave dele.
const DO_REGISTRO: (&str, &str) = ("Absolute Drift", r"Software\Funselektor Labs Inc.\Absolute Drift");

/// Um pacote do app com um só backup, que traz estes dados do Registro.
fn pacote(casa: &Path, jogo: &str, chave: &str, dentro: &[&str]) -> (PathBuf, PathBuf) {
    let mut folha = ChaveReg::default();
    folha.valores.insert("Nivel".into(), ValorReg { tipo: 4, bytes: vec![9, 0, 0, 0] });
    let dados = dentro.iter().rev().fold(folha, |filha, nome| {
        let mut mae = ChaveReg::default();
        mae.subchaves.insert(nome.to_string(), filha);
        mae
    });
    let snap = SnapshotRegistro { versao: 1, chaves: [(chave.to_string(), dados)].into() };
    let pasta = backups::pasta_do_jogo(&casa.join("pacote"), jogo);
    fs::create_dir_all(&pasta).unwrap();
    fs::write(pasta.join("jogo.json"), serde_json::json!({ "nome": jogo, "steam": null }).to_string()).unwrap();
    let zip = pasta.join("2026-01-01_10-00-00.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
    z.start_file("_registro.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(&serde_json::to_vec(&snap).unwrap()).unwrap();
    z.finish().unwrap();
    (casa.join("pacote"), zip)
}

/// Se cada caminho por onde um backup entra ou volta aceita este.
fn aceito(jogo: &str, chave: &str, dentro: &[&str]) -> [bool; 4] {
    let casa = TempDir::new().unwrap();
    let (tudo, zip) = pacote(casa.path(), jogo, chave, dentro);
    let (destino, amb) = (casa.path().join("backups"), Ambiente::deste_pc());
    let plano = backups::planejar(&zip, &amb, None, &[], |_| true).unwrap();
    [
        backups::importar(&destino.join("um"), &alvo(jogo), &zip).is_ok(),
        backups::importar_tudo(&tudo, &destino.join("todos")).unwrap().1 == 1,
        backups::restaurar(&destino, &alvo(jogo), &[], &amb, &plano).is_ok(),
        backups::trocar_de_save(&destino, &alvo(jogo), &[], &amb, Some(&plano)).is_ok(),
    ]
}

#[test]
fn registro_so_aceita_o_que_e_do_proprio_jogo() {
    let (jogo, chave) = DO_REGISTRO;
    assert_eq!(aceito(jogo, chave, &["Saves"]), [true; 4]);
    assert_eq!(aceito(jogo, &chave.to_uppercase(), &[]), [true; 4]);
    // Uma chave inocente com a de abrir junto com o Windows escondida dentro.
    assert_eq!(aceito(jogo, r"Software\Microsoft", &["Windows", "CurrentVersion", "Run"]), [false; 4]);
    assert_eq!(aceito(jogo, r"Software\Classes", &["exefile", "shell"]), [false; 4]);
    assert_eq!(aceito(jogo, r"Software\Outro Estudio\Outro Jogo", &[]), [false; 4]);
    assert_eq!(aceito("Jogo Sem Registro", chave, &[]), [false; 4]);
    // O nome de uma subchave não pode ser um caminho.
    assert_eq!(aceito(jogo, chave, &[r"a\b"]), [false; 4]);
    assert_eq!(aceito(jogo, chave, &[".."]), [false; 4]);
}

#[test]
fn registro_grande_continua_abrindo_depois_de_guardado() {
    let casa = TempDir::new().unwrap();
    let mut chave = ChaveReg::default();
    chave.valores.insert("Mundo".into(), ValorReg { tipo: 3, bytes: vec![200; 3 << 20] });
    let snap = SnapshotRegistro { versao: 1, chaves: [(DO_REGISTRO.1.to_string(), chave)].into() };
    let arquivo = casa.path().join("grande.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&arquivo).unwrap());
    z.start_file("_registro.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(&serde_json::to_vec_pretty(&snap).unwrap()).unwrap();
    z.finish().unwrap();
    assert!(backups::planejar(&arquivo, &Ambiente::deste_pc(), None, &[], |_| true).is_ok_and(|p| p.tem_registro));
}

#[cfg(unix)]
#[test]
fn troca_que_falha_no_meio_nao_apaga_o_save_de_agora() {
    use std::os::unix::fs::PermissionsExt;
    let casa = TempDir::new().unwrap();
    let (destino, save, amb) = (casa.path().join("backups"), casa.path().join("save"), Ambiente::deste_pc());
    let partes = ["a", "m", "z"].map(|p| save.join(p).join("x.sav"));
    let escrever = |texto: &str| {
        for p in &partes {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, texto).unwrap();
        }
    };
    escrever("outro save");
    let saves = [save.clone()];
    let Guardado::Novo(outro) = backups::guardar(&destino, &alvo("Jogo"), &saves, &amb, Origem::Normal).unwrap() else {
        panic!("esperava um backup novo");
    };
    escrever("o de agora");
    let plano = backups::planejar(&outro, &amb, None, &saves, |_| true).unwrap();
    // Nesta pasta não dá para mover nada, então a troca para no meio.
    let meio = partes[1].parent().unwrap();
    fs::set_permissions(meio, fs::Permissions::from_mode(0o555)).unwrap();
    let feito = backups::trocar_de_save(&destino, &alvo("Jogo"), &saves, &amb, Some(&plano));
    fs::set_permissions(meio, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(feito.is_err());
    for p in &partes {
        assert_eq!(fs::read_to_string(p).ok().as_deref(), Some("o de agora"), "{}", p.display());
    }
}

#[test]
fn exportar_leva_tambem_o_ultimo_backup_bom() {
    let casa = TempDir::new().unwrap();
    let destino = com_estes_nomes(casa.path(), "Jogo", &[AO_FECHAR, AUTOMATICA, SUSPEITA]);
    let saida = casa.path().join("pendrive");
    backups::exportar_tudo(&destino, &saida).unwrap();
    assert_eq!(nomes(&saida, "Jogo"), [SUSPEITA, AUTOMATICA]);
}
