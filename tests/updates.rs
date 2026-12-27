//! Atualização do app com releases de mentira, servidas neste computador.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Cursor, Write};
use std::net::TcpListener;
use std::path::Path;

use minisign::{KeyAlgorithm, KeyPair};
use saveplus_core::NOME;
use saveplus_core::updates::{self, Achado, Fonte, Nova};
use tempfile::TempDir;

const SISTEMA: &str = if cfg!(windows) {
    "windows"
} else if cfg!(target_os = "macos") {
    "mac"
} else {
    "linux"
};

/// Um servidor que entrega sempre os mesmos arquivos. Devolve o endereço dele.
fn servir(montar: impl FnOnce(&str) -> HashMap<String, Vec<u8>>) -> String {
    let porta = TcpListener::bind("127.0.0.1:0").unwrap();
    let casa = format!("http://{}", porta.local_addr().unwrap());
    let arquivos = montar(&casa);
    std::thread::spawn(move || {
        for conexao in porta.incoming() {
            let mut conexao = conexao.unwrap();
            let mut linhas = BufReader::new(conexao.try_clone().unwrap()).lines().map_while(Result::ok);
            let pedido = linhas.next().unwrap_or_default();
            linhas.take_while(|l| !l.is_empty()).for_each(drop);
            let achado = pedido.split(' ').nth(1).and_then(|c| arquivos.get(c));
            let (codigo, dados) = achado.map_or(("404 Not Found", &[][..]), |d| ("200 OK", d.as_slice()));
            let topo = format!("HTTP/1.1 {codigo}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", dados.len());
            let _ = conexao.write_all(topo.as_bytes()).and_then(|()| conexao.write_all(dados));
        }
    });
    casa
}

fn pacote(programa: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opcoes = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
    if cfg!(target_os = "macos") {
        zip.start_file(format!("{NOME}.app/Contents/MacOS/saves-app"), opcoes).unwrap();
    } else {
        zip.start_file(format!("{NOME}/LEIA-ME.md"), opcoes).unwrap();
        zip.start_file(format!("{NOME}/{NOME}{}", std::env::consts::EXE_SUFFIX), opcoes).unwrap();
    }
    zip.write_all(programa.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

fn fonte_em(casa: &str) -> Fonte {
    Fonte {
        api: format!("{casa}/lista"),
        arquivos: format!("{casa}/"),
        assinaturas: format!("{casa}/signatures/"),
        chave: String::new(),
    }
}

struct Mesa {
    pasta: TempDir,
    chaves: KeyPair,
}

impl Mesa {
    fn nova() -> Self {
        let mesa = Self {
            pasta: TempDir::new().unwrap(),
            chaves: KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap(),
        };
        let bin = mesa.binario();
        if let Some(pai) = bin.parent() {
            fs::create_dir_all(pai).unwrap();
        }
        fs::write(bin, "velho").unwrap();
        mesa
    }

    fn programa(&self) -> std::path::PathBuf {
        if cfg!(target_os = "macos") {
            self.pasta.path().join(format!("{NOME}.app"))
        } else {
            self.pasta.path().join("app.exe")
        }
    }

    fn binario(&self) -> std::path::PathBuf {
        if cfg!(target_os = "macos") {
            self.programa().join("Contents/MacOS/saves-app")
        } else {
            self.programa()
        }
    }

    fn pronta(&self) -> std::path::PathBuf {
        self.pasta.path().join("atualizacao")
    }

    fn assinar(&self, pacote: &[u8], comentario: &str) -> Vec<u8> {
        let feita = minisign::sign(Some(&self.chaves.pk), &self.chaves.sk, pacote, Some(comentario), None);
        feita.unwrap().into_string().into_bytes()
    }

    /// A lista do GitHub vem fora de ordem, com rascunhos e nomes que não são versões.
    fn lista(&self, pronta: &serde_json::Value) -> String {
        let outra = |nome: &str, rascunho: bool| serde_json::json!({ "tag_name": nome, "assets": [], "draft": rascunho });
        let betas = [outra("v2.0.0-beta.9", false), outra("v9.0.0", true), outra("ola", false), pronta.clone()];
        serde_json::to_string(&betas).unwrap()
    }

    /// Uma release `v2.0.0` com este pacote e esta assinatura.
    fn release(&self, pacote: Vec<u8>, assinatura: Vec<u8>) -> Fonte {
        let casa = servir(|casa| {
            let nome = saveplus_core::updates::ARQUIVO;
            let item = |n: String| serde_json::json!({ "browser_download_url": format!("{casa}/{n}"), "name": n });
            let release = serde_json::json!({
                "tag_name": "v2.0.0",
                "assets": [item(nome.into())],
            });
            HashMap::from([
                ("/lista/latest".to_string(), release.to_string().into_bytes()),
                ("/lista?per_page=30".to_string(), self.lista(&release).into_bytes()),
                (format!("/{nome}"), pacote),
                (format!("/signatures/2.0.0/{nome}.minisig"), assinatura),
            ])
        });
        let chave = self.chaves.pk.to_box().unwrap().into_string();
        Fonte { chave, ..fonte_em(&casa) }
    }
}

fn achar(fonte: &Fonte, atual: &str) -> Nova {
    match fonte.procurar(atual).unwrap() {
        Achado::Nova(nova) => nova,
        outro => panic!("{outro:?}"),
    }
}

fn arquivos(pasta: &Path) -> Vec<String> {
    let itens = fs::read_dir(pasta).unwrap().map(|i| i.unwrap().file_name().into_string().unwrap());
    let mut nomes: Vec<_> = itens.collect();
    nomes.sort();
    nomes
}

#[test]
fn numeros_da_versao() {
    let n = updates::numeros;
    assert_eq!(n("v1.2.3"), Some([1, 2, 3, u32::MAX]));
    assert_eq!(n("1.0"), Some([1, 0, 0, u32::MAX]));
    assert!(n("0.12.0") > n("0.9.9"));
    assert_eq!(n("v0.17.0-beta.2"), Some([0, 17, 0, 2]));
    assert!(n("0.17.0-beta.10") > n("0.17.0-beta.9"));
    assert!(n("0.17.0") > n("0.17.0-beta.10") && n("0.17.0-beta.1") > n("0.16.8"));
    for ruim in ["", "1", "1.0.0-beta", "1.0.0-beta.x", "1.0.0-rc.1", "1.2.3.4", "ola"] {
        assert_eq!(n(ruim), None, "{ruim}");
    }
}

#[test]
fn baixa_confere_troca_e_volta() {
    let m = Mesa::nova();
    let novo = pacote("novo");
    let fonte = m.release(novo.clone(), m.assinar(&novo, &format!("{NOME} 2.0.0 {SISTEMA}")));
    assert_eq!(fonte.procurar("2.0.0"), Ok(Achado::EmDia));
    assert_eq!(fonte.procurar("2.1.0"), Ok(Achado::EmDia));
    // Quem testa recebe a versão pronta, e nunca um rascunho.
    assert_eq!(achar(&fonte, "2.0.0-beta.1").versao, "2.0.0");
    assert_eq!(fonte.procurar("2.1.0-beta.1"), Ok(Achado::EmDia));

    assert_eq!(fonte.instalar("1.0.0", &m.pronta(), &m.programa()), Ok(None), "nada pronto ainda");
    fonte.baixar(&achar(&fonte, "1.0.0"), "1.0.0", &m.pronta()).unwrap();
    assert_eq!(fs::read_to_string(m.binario()).unwrap(), "velho", "baixar não troca nada");
    assert_eq!(fonte.instalar("1.0.0", &m.pronta(), &m.programa()), Ok(Some("2.0.0".into())));
    assert_eq!(fs::read_to_string(m.binario()).unwrap(), "novo");
    assert!(arquivos(&m.pronta()).is_empty(), "a troca só acontece uma vez");

    updates::voltar(&m.programa()).unwrap();
    assert_eq!(fs::read_to_string(m.binario()).unwrap(), "velho");
    let esperado = if cfg!(target_os = "macos") { format!("{NOME}.app") } else { "app.exe".into() };
    assert_eq!(arquivos(m.pasta.path()), [esperado.as_str(), "atualizacao"]);
}

#[test]
fn volta_mesmo_se_a_nova_sumir() {
    let m = Mesa::nova();
    let novo = pacote("novo");
    let fonte = m.release(novo.clone(), m.assinar(&novo, &format!("{NOME} 2.0.0 {SISTEMA}")));
    fonte.baixar(&achar(&fonte, "1.0.0"), "1.0.0", &m.pronta()).unwrap();
    fonte.instalar("1.0.0", &m.pronta(), &m.programa()).unwrap();
    // O antivírus pode tirar o programa do lugar.
    if m.programa().is_dir() {
        fs::remove_dir_all(m.programa()).unwrap();
    } else {
        fs::remove_file(m.programa()).unwrap();
    }
    updates::voltar(&m.programa()).unwrap();
    assert_eq!(fs::read_to_string(m.binario()).unwrap(), "velho");
}

#[test]
fn so_aceita_o_pacote_do_autor() {
    let m = Mesa::nova();
    let certo = pacote("novo");
    let comentario = format!("{NOME} 2.0.0 {SISTEMA}");
    let outro = Mesa::nova();
    let casos = [
        ("mexido", pacote("mexido"), m.assinar(&certo, &comentario)),
        ("de outra chave", certo.clone(), outro.assinar(&certo, &comentario)),
        ("antigo com cara de novo", certo.clone(), m.assinar(&certo, &format!("{NOME} 1.5.0 {SISTEMA}"))),
        ("de outro sistema", certo.clone(), m.assinar(&certo, &format!("{NOME} 2.0.0 outro"))),
        ("sem assinatura", certo.clone(), Vec::new()),
    ];
    for (caso, pacote, assinatura) in casos {
        let fonte = m.release(pacote, assinatura);
        assert!(fonte.baixar(&achar(&fonte, "1.0.0"), "1.0.0", &m.pronta()).is_err(), "{caso}");
        assert_eq!(fonte.instalar("1.0.0", &m.pronta(), &m.programa()), Ok(None), "{caso}");
    }

    // Trocado depois de baixado, ele é conferido de novo e apagado.
    let fonte = m.release(certo.clone(), m.assinar(&certo, &comentario));
    fonte.baixar(&achar(&fonte, "1.0.0"), "1.0.0", &m.pronta()).unwrap();
    fs::write(m.pronta().join("pacote.zip"), pacote("trocado")).unwrap();
    assert_eq!(fonte.instalar("1.0.0", &m.pronta(), &m.programa()), Ok(None));
    assert!(arquivos(&m.pronta()).is_empty());
    assert_eq!(fs::read_to_string(m.binario()).unwrap(), "velho");
}

#[test]
fn sem_release_ou_sem_chave_nao_instala() {
    let m = Mesa::nova();
    let vazio = servir(|_| HashMap::new());
    let fonte = fonte_em(&vazio);
    assert_eq!(fonte.procurar("1.0.0"), Ok(Achado::NadaPublicado));

    let novo = pacote("novo");
    let comentario = format!("{NOME} 2.0.0 {SISTEMA}");
    let mut fonte = m.release(novo.clone(), m.assinar(&novo, &comentario));
    fonte.chave.clear();
    assert_eq!(achar(&fonte, "1.0.0").pacote, None, "só mostra a página");

    // Antes de o autor assinar, também só a página.
    let mut fonte = m.release(novo.clone(), m.assinar(&novo, &comentario));
    fonte.assinaturas.push_str("nada/");
    assert_eq!(achar(&fonte, "1.0.0").pacote, None);

    // Um pacote de outro lugar não é baixado.
    let mut fonte = m.release(novo.clone(), m.assinar(&novo, &comentario));
    fonte.arquivos = "https://github.com/ddecry/SavePlus/releases/".into();
    assert_eq!(achar(&fonte, "1.0.0").pacote, None);
}

#[test]
fn versao_recusada_nao_insiste() {
    let m = Mesa::nova();
    assert!(!updates::recusada(&m.pronta(), "2.0.0"));
    updates::recusar(&m.pronta(), "2.0.0");
    assert!(updates::recusada(&m.pronta(), "2.0.0"));
    assert!(!updates::recusada(&m.pronta(), "2.0.1"));
}

#[test]
fn chave_publica_embutida_e_valida() {
    let chave = Fonte::default().chave;
    assert!(!chave.trim().is_empty(), "assets/update-key.pub deve estar preenchida");
    minisign_verify::PublicKey::decode(chave.trim()).expect("chave pública minisign Ed25519 válida");
}
