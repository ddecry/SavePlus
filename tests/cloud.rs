//! A chave no cofre, e a conversa com uma nuvem de verdade quando `NUVEM_DE_TESTE` diz onde ela está.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use saveplus_core::paths::Ambiente;
use saveplus_core::uploads::{self, Novidade, Pedido};
use saveplus_core::backups::{self, Alvo, Origem};
use saveplus_core::{vault, cloud};

#[test]
fn cofre_guarda_troca_e_apaga() {
    let nome = "SavePlus teste do cofre";
    vault::apagar(nome).unwrap();
    assert_eq!(vault::ler(nome).unwrap(), None);
    vault::guardar(nome, &"a".repeat(64)).unwrap();
    vault::guardar(nome, &"b".repeat(64)).unwrap();
    assert_eq!(vault::ler(nome).unwrap(), Some("b".repeat(64)));
    vault::apagar(nome).unwrap();
    vault::apagar(nome).unwrap();
    assert_eq!(vault::ler(nome).unwrap(), None);
}

#[test]
fn copia_da_nuvem_fica_com_a_data_e_nunca_vira_caminho() {
    let casa = tempfile::tempdir().unwrap();
    let (daqui, outro) = (casa.path().join("daqui"), casa.path().join("outro"));
    let alvo = Alvo { nome: "Jogo", steam: None, pasta: None, perfil: "", ignorados: &[] };
    let arquivo = guardar(casa.path(), &daqui, &alvo, "um");
    let nova = backups::receber(&outro, &alvo, &arquivo, "2026-01-02_03-04-05_ao-fechar_7.zip").unwrap();
    assert_eq!(nova, outro.join("Jogo/2026-01-02_03-04-05_ao-fechar.zip"));
    assert_eq!(backups::listar(&outro, "Jogo")[0].origem, Origem::AoFechar);
    for ruim in ["2026-01-02_03-04-05_ao-fechar.zip", "../fora.zip", "2026-01-02.zip", "é026-01-02_03-04-05.zip", ""] {
        assert!(backups::receber(&outro, &alvo, &arquivo, ruim).is_err(), "{ruim}");
    }
    let nova = backups::receber(&outro, &alvo, &arquivo, "2026-01-02_03-04-06/../../fora.zip").unwrap();
    assert_eq!(nova, outro.join("Jogo/2026-01-02_03-04-06.zip"));
}

fn guardar(casa: &Path, destino: &Path, alvo: &Alvo, conteudo: &str) -> std::path::PathBuf {
    let save = casa.join("save");
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("a.sav"), conteudo).unwrap();
    match backups::guardar(destino, alvo, &[save], &Ambiente::deste_pc(), Origem::Normal).unwrap() {
        backups::Guardado::Novo(p) => p,
        outro => panic!("{outro:?}"),
    }
}

fn proxima(novidades: &Receiver<Novidade>) -> Novidade {
    novidades.recv_timeout(Duration::from_secs(30)).expect("a nuvem de teste respondeu a tempo")
}

/// `NUVEM_CONFIRMAR` é um programa que recebe o código curto e confirma, no lugar do navegador.
#[test]
fn entra_envia_e_baixa_em_outro_computador() {
    let (Some(endereco), Ok(confirmar)) = (cloud::endereco(), std::env::var("NUVEM_CONFIRMAR")) else {
        eprintln!("sem nuvem de teste, pulei");
        return;
    };
    let nome = "SavePlus teste do carteiro";
    let casa = tempfile::tempdir().unwrap();
    let alvo = Alvo { nome: "Jogo de Teste", steam: Some(1), pasta: None, perfil: "", ignorados: &[] };
    let (envio, novidades) = channel();
    let carteiro = uploads::contratar(&endereco, nome, move |n| drop(envio.send(n)));

    carteiro.send(Pedido::Entrar("discord", Default::default())).unwrap();
    let Novidade::Codigo { mostrar, endereco: pagina } = proxima(&novidades) else { panic!("faltou o código") };
    assert!(pagina.starts_with(&endereco) && pagina.contains(&mostrar));
    assert!(std::process::Command::new(confirmar).arg(&mostrar).status().unwrap().success());
    let Novidade::Entrou(conta) = proxima(&novidades) else { panic!("não entrou") };
    assert_eq!(conta, "ana");
    let Novidade::EmDia { copias, primeira: true, .. } = proxima(&novidades) else { panic!("faltou a lista") };
    assert!(copias.is_empty());

    let arquivo = guardar(casa.path(), &casa.path().join("daqui"), &alvo, "progresso");
    let enviar = |ja| Pedido::Enviar { jogo: alvo.nome.into(), arquivo: arquivo.clone(), ja };
    carteiro.send(enviar(true)).unwrap();
    let Novidade::EmDia { copias, conta, primeira: false } = proxima(&novidades) else { panic!("não enviou") };
    assert_eq!((copias.len(), copias[0].jogo.as_str()), (1, alvo.nome));
    assert_eq!(conta.usado, arquivo.metadata().unwrap().len());

    // De novo, a mesma não sobe. Uma nova, com o jogo aberto, espera a vez dela.
    carteiro.send(enviar(true)).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    let nova = guardar(casa.path(), &casa.path().join("daqui"), &alvo, "mais progresso");
    carteiro.send(Pedido::Enviar { jogo: alvo.nome.into(), arquivo: nova, ja: false }).unwrap();
    assert!(novidades.recv_timeout(Duration::from_secs(3)).is_err());

    let outro = casa.path().join("outro");
    let baixar = Pedido::Baixar {
        chave: "x".into(),
        jogo: alvo.nome.into(),
        steam: Some(1),
        copia: copias[0].clone(),
        destino: outro.clone(),
    };
    carteiro.send(baixar).unwrap();
    let Novidade::Baixada { copias: aqui, texto, .. } = proxima(&novidades) else { panic!("não baixou") };
    texto.unwrap();
    assert_eq!(aqui.len(), 1);
    assert!(uploads::mesma_copia(&aqui[0].arquivo.file_name().unwrap().to_string_lossy(), &copias[0].nome));
    let plano = backups::planejar(&aqui[0].arquivo, &Ambiente::deste_pc(), None, &[], |_| true).unwrap();
    assert_eq!(plano.total(), 1);

    carteiro.send(Pedido::Sair).unwrap();
    let Novidade::Desligou(motivo) = proxima(&novidades) else { panic!("não saiu") };
    assert!(motivo.is_empty());
    assert_eq!(vault::ler(nome).unwrap(), None);
}

#[test]
fn sem_internet_avisa_e_continua() {
    let nome = "SavePlus teste sem internet";
    vault::guardar(nome, &"c".repeat(64)).unwrap();
    let (envio, novidades) = channel();
    let carteiro = uploads::contratar("http://127.0.0.1:9", nome, move |n| drop(envio.send(n)));
    carteiro.send(Pedido::Ligar).unwrap();
    assert!(matches!(proxima(&novidades), Novidade::Problema(_)));
    // Uma falha de rede não tira a pessoa da conta.
    assert!(vault::ler(nome).unwrap().is_some());
    carteiro.send(Pedido::Sair).unwrap();
    assert!(matches!(proxima(&novidades), Novidade::Desligou(_)));
}

/// Uma nuvem de mentira, vazia, que mostra cada envio que chega.
fn nuvem_de_mentira() -> (String, Receiver<Vec<u8>>) {
    let porta = TcpListener::bind("127.0.0.1:0").unwrap();
    let endereco = format!("http://{}", porta.local_addr().unwrap());
    let (envio, chegou) = channel();
    std::thread::spawn(move || {
        for conexao in porta.incoming() {
            let mut conexao = BufReader::new(conexao.unwrap());
            let mut linhas = Vec::new();
            loop {
                let mut linha = String::new();
                if conexao.read_line(&mut linha).unwrap_or(0) == 0 || linha.trim().is_empty() {
                    break;
                }
                linhas.push(linha.to_lowercase());
            }
            let Some(primeira) = linhas.first() else { continue };
            let resposta = if primeira.starts_with("put") {
                let tamanho = linhas.iter().find_map(|l| l.strip_prefix("content-length:")).unwrap().trim().parse();
                conexao.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap();
                let mut corpo = vec![0; tamanho.unwrap()];
                conexao.read_exact(&mut corpo).unwrap();
                envio.send(corpo).unwrap();
                r#"{"id":"1","jogo":"Jogo","nome":"2026-01-01_10-00-00.zip","tamanho":1,"sha256":"","criado":1}"#
            } else if primeira.contains("/v1/copias") {
                r#"{"copias":[]}"#
            } else {
                r#"{"usado":0,"limite":1000000,"limite_arquivo":1000000,"copias_por_jogo":5}"#
            };
            let tamanho = resposta.len();
            let inicio = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close";
            write!(conexao.get_mut(), "{inicio}\r\ncontent-length: {tamanho}\r\n\r\n{resposta}").unwrap();
        }
    });
    (endereco, chegou)
}

#[test]
fn o_backup_sobe_igual_ao_arquivo() {
    let nome = "SavePlus teste do envio";
    vault::guardar(nome, &"d".repeat(64)).unwrap();
    let casa = tempfile::tempdir().unwrap();
    let alvo = Alvo { nome: "Jogo", steam: None, pasta: None, perfil: "", ignorados: &[] };
    let arquivo = guardar(casa.path(), &casa.path().join("daqui"), &alvo, "progresso");
    let (endereco, chegou) = nuvem_de_mentira();
    let (envio, novidades) = channel();
    let carteiro = uploads::contratar(&endereco, nome, move |n| drop(envio.send(n)));
    carteiro.send(Pedido::Ligar).unwrap();
    carteiro.send(Pedido::Enviar { jogo: "Jogo".into(), arquivo: arquivo.clone(), ja: true }).unwrap();
    assert!(matches!(proxima(&novidades), Novidade::EmDia { .. }));
    assert_eq!(chegou.recv_timeout(Duration::from_secs(30)).unwrap(), fs::read(&arquivo).unwrap());
    vault::apagar(nome).unwrap();
}
