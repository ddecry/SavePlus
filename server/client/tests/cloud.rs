//! Usa uma nuvem de verdade, da Cloudflare ou de VM: NUVEM=http://... SEGREDO=... cargo test
//! Os limites esperados estão em testar.sh.

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use cliente_nuvem::cloud::{Falha, Nuvem};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const MB: usize = 1024 * 1024;

fn ajuste(nome: &str) -> String {
    std::env::var(nome).unwrap_or_else(|_| panic!("defina {nome}"))
}

fn resumo(texto: &str) -> String {
    Sha256::digest(texto.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Um código diferente a cada vez que os testes rodam, para poder repetir na mesma nuvem.
fn rodada() -> &'static str {
    static RODADA: OnceLock<String> = OnceLock::new();
    RODADA.get_or_init(|| SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos().to_string())
}

fn admin(metodo: &str, caminho: &str, corpo: &str, segredo: &str) -> u16 {
    let agente: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
    let pedido = ureq::http::Request::builder()
        .method(metodo)
        .uri(format!("{}/v1/admin/{caminho}", ajuste("NUVEM")))
        .header("authorization", format!("Bearer {segredo}"))
        .body(corpo.to_string())
        .unwrap();
    agente.run(pedido).unwrap().status().as_u16()
}

struct Pessoa {
    conta: String,
    chave: String,
    nuvem: Nuvem,
    pasta: TempDir,
}

fn pessoa(nome: &str) -> Pessoa {
    let conta = format!("{nome}-{}", rodada());
    let chave = resumo(&conta);
    let corpo = format!(r#"{{"conta":"{conta}"}}"#);
    assert_eq!(admin("PUT", &format!("chaves/{}", resumo(&chave)), &corpo, &ajuste("SEGREDO")), 200);
    let nuvem = Nuvem::nova(&ajuste("NUVEM"), &chave).unwrap();
    Pessoa { conta, chave, nuvem, pasta: tempfile::tempdir().unwrap() }
}

impl Pessoa {
    fn arquivo(&self, nome: &str, byte: u8, tamanho: usize) -> PathBuf {
        let p = self.pasta.path().join(nome);
        let mut dados = vec![byte; tamanho];
        dados[..4].copy_from_slice(b"PK\x03\x04");
        fs::write(&p, dados).unwrap();
        p
    }
}

#[test]
fn guarda_lista_baixa_e_apaga() {
    let p = pessoa("ciclo");
    let origem = p.arquivo("2026-12-24_01-00-00.zip", 7, 3 * MB + 5);
    let jogo = "Pokémon: Edição & Ação?";
    let c = p.nuvem.enviar(jogo, &origem).unwrap();
    assert_eq!(c.jogo, jogo);
    assert_eq!(p.nuvem.enviar(jogo, &origem).unwrap(), c, "repetir não cria outra");
    assert_eq!(p.nuvem.listar().unwrap(), [c.clone()]);
    assert_eq!(p.nuvem.conta().unwrap().usado, 3 * MB as u64 + 5);
    let volta = p.pasta.path().join("volta.zip");
    p.nuvem.baixar(&c, &volta).unwrap();
    assert!(fs::read(&volta).unwrap() == fs::read(&origem).unwrap());
    p.arquivo("2026-12-24_01-00-00.zip", 8, 10);
    assert!(
        matches!(p.nuvem.enviar(jogo, &origem), Err(Falha::Outra(a)) if a.motivo == "nome_usado"),
        "não troca o conteúdo de uma cópia"
    );
    p.nuvem.apagar(&c).unwrap();
    assert!(p.nuvem.listar().unwrap().is_empty());
    assert_eq!(p.nuvem.conta().unwrap().usado, 0);
    assert!(p.nuvem.baixar(&c, &volta).is_err());
}

#[test]
fn uma_pessoa_nao_alcanca_a_outra() {
    let (a, b) = (pessoa("ana"), pessoa("bia"));
    let c = a.nuvem.enviar("Jogo", &a.arquivo("a.zip", 1, 100)).unwrap();
    assert!(b.nuvem.listar().unwrap().is_empty());
    assert!(b.nuvem.baixar(&c, &b.pasta.path().join("x.zip")).is_err());
    assert!(b.nuvem.apagar(&c).is_err());
    assert_eq!(a.nuvem.listar().unwrap().len(), 1);
}

#[test]
fn chave_cancelada_e_conta_apagada_param_de_funcionar() {
    let p = pessoa("cancelada");
    p.nuvem.enviar("Jogo", &p.arquivo("a.zip", 1, 100)).unwrap();
    let segredo = ajuste("SEGREDO");
    let chave = format!("chaves/{}", resumo(&p.chave));
    assert_eq!(admin("DELETE", &chave, "", "errado"), 401);
    assert_eq!(admin("DELETE", &chave, "", &segredo), 200);
    assert!(matches!(p.nuvem.listar(), Err(Falha::Desligado(a)) if a.motivo == "desligado"));
    // Ligar de novo encontra as cópias; apagar a conta não deixa nada.
    let corpo = format!(r#"{{"conta":"{}"}}"#, p.conta);
    assert_eq!(admin("PUT", &chave, &corpo, &segredo), 200);
    assert_eq!(p.nuvem.listar().unwrap().len(), 1);
    assert_eq!(admin("DELETE", &format!("contas/{}", p.conta), "", &segredo), 200);
    assert!(matches!(p.nuvem.listar(), Err(Falha::Desligado(a)) if a.motivo == "desligado"));
    assert_eq!(admin("PUT", &chave, &corpo, &segredo), 200);
    assert!(p.nuvem.listar().unwrap().is_empty());
}

#[test]
fn sair_cancela_so_este_computador() {
    let p = pessoa("sai");
    let outra = resumo(&format!("{}-outro", p.conta));
    let corpo = format!(r#"{{"conta":"{}"}}"#, p.conta);
    assert_eq!(admin("PUT", &format!("chaves/{}", resumo(&outra)), &corpo, &ajuste("SEGREDO")), 200);
    let outra = Nuvem::nova(&ajuste("NUVEM"), &outra).unwrap();
    p.nuvem.enviar("Jogo", &p.arquivo("a.zip", 1, 100)).unwrap();
    p.nuvem.sair().unwrap();
    assert!(matches!(p.nuvem.listar(), Err(Falha::Desligado(_))));
    assert_eq!(outra.listar().unwrap().len(), 1);
}

#[test]
fn guarda_so_as_mais_novas_de_cada_jogo() {
    let p = pessoa("antigas");
    for i in 0..5 {
        p.nuvem.enviar("Um", &p.arquivo(&format!("{i}.zip"), i, 100)).unwrap();
    }
    p.nuvem.enviar("Outro", &p.arquivo("0.zip", 0, 100)).unwrap();
    let mut nomes: Vec<String> =
        p.nuvem.listar().unwrap().into_iter().filter(|c| c.jogo == "Um").map(|c| c.nome).collect();
    nomes.sort();
    assert_eq!(nomes, ["2.zip", "3.zip", "4.zip"]);
    assert_eq!(p.nuvem.conta().unwrap().usado, 400);
}

#[test]
fn envios_juntos_nao_passam_do_limite() {
    let p = pessoa("cheia");
    let arquivos: Vec<PathBuf> = (0..6).map(|i| p.arquivo(&format!("{i}.zip"), i, 4 * MB)).collect();
    let feitos: Vec<_> = thread::scope(|s| {
        let linhas: Vec<_> = arquivos
            .iter()
            .enumerate()
            .map(|(i, a)| (format!("Jogo {i}"), a))
            .map(|(jogo, a)| s.spawn(move || (jogo.clone(), p_enviar(&jogo, a))))
            .collect();
        linhas.into_iter().map(|l| l.join().unwrap().1).collect()
    });
    fn p_enviar(jogo: &str, a: &PathBuf) -> Result<(), Falha> {
        let chave = resumo(&format!("cheia-{}", rodada()));
        Nuvem::nova(&ajuste("NUVEM"), &chave).unwrap().enviar(jogo, a).map(drop)
    }
    assert_eq!(feitos.iter().filter(|f| f.is_ok()).count(), 2, "{feitos:?}");
    assert!(
        feitos
            .iter()
            .flat_map(|f| f.as_ref().err())
            .all(|e| matches!(e, Falha::SemEspaco(a) if a.motivo == "espaco_conta")),
        "{feitos:?}"
    );
    assert_eq!(p.nuvem.conta().unwrap().usado, 8 * MB as u64);
    let grande = p.arquivo("grande.zip", 1, 6 * MB);
    assert!(
        matches!(p.nuvem.enviar("Grande", &grande), Err(Falha::Outra(a)) if a.motivo == "grande" && a.texto.contains("5 MB"))
    );
}

#[test]
fn arquivo_errado_nao_fica() {
    let p = pessoa("errada");
    let agente: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
    let enviar = |chave: &str, corpo: &str, soma: &str| {
        agente
            .put(format!("{}/v1/copias?jogo=J&nome=a.zip", ajuste("NUVEM")))
            .header("authorization", format!("Bearer {chave}"))
            .header("x-sha256", soma)
            .send(corpo)
            .unwrap()
            .status()
            .as_u16()
    };
    let zip = "PK\x03\x04 conteúdo";
    assert_eq!(enviar(&p.chave, zip, &resumo("outro")), 400);
    assert_eq!(enviar(&p.chave, "MZ programa", &resumo("MZ programa")), 415);
    assert_eq!(p.nuvem.conta().unwrap().usado, 0);
    assert_eq!(enviar(&p.chave, zip, "nada"), 400);
    assert_eq!(enviar(&resumo("inventada"), zip, &resumo(zip)), 401);
    assert_eq!(enviar(&p.chave, zip, &resumo(zip)), 200);
}

#[test]
fn o_decimo_primeiro_computador_desliga_o_primeiro() {
    let p = pessoa("muitos");
    for i in 0..10 {
        thread::sleep(std::time::Duration::from_millis(if i == 0 { 1100 } else { 5 }));
        let corpo = format!(r#"{{"conta":"{}"}}"#, p.conta);
        let caminho = format!("chaves/{}", resumo(&format!("{}{i}", p.conta)));
        assert_eq!(admin("PUT", &caminho, &corpo, &ajuste("SEGREDO")), 200);
    }
    assert!(matches!(p.nuvem.listar(), Err(Falha::Desligado(a)) if a.motivo == "desligado"));
}
