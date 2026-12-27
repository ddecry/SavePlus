//! Mostra no Discord o jogo aberto. Conversa só com o programa do Discord neste computador, nunca com a internet.

use std::io::{self, Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use serde_json::{Value, json};

/// Código público do aplicativo SavePlus no Discord.
const APLICATIVO: &str = "1585506392410816524";
/// Nome da imagem do S+ enviada ao painel do aplicativo no Discord. Sem ela lá, o Discord só deixa de mostrá-la.
const MARCA: &str = "saveplus";
/// Sem novidade, de quanto em quanto tempo mandar de novo. Serve para voltar se o Discord foi reaberto.
const REPETIR: Duration = Duration::from_secs(60);
/// O Discord aceita poucas mudanças seguidas.
const FOLGA: Duration = Duration::from_secs(4);
/// O maior texto que o Discord aceita em cada linha.
const LETRAS: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub struct Atividade {
    /// Nome do jogo aberto, que aparece em destaque no lugar do nome do app.
    pub jogo: Option<String>,
    /// Até duas linhas embaixo do nome.
    pub linhas: Vec<String>,
    /// Endereço da capa do jogo.
    pub imagem: Option<String>,
    /// Segundos desde 1970 em que o jogo abriu.
    pub desde: Option<i64>,
}

impl Atividade {
    fn para_o_discord(&self) -> Value {
        // Com menos de duas letras, o Discord recusa a linha.
        let linha = |t: &str| {
            let t: String = t.trim().chars().take(LETRAS).collect();
            if t.chars().count() < 2 { format!("{t}\u{200b}\u{200b}") } else { t }
        };
        let mut v = json!({
            "type": 0,
            // Na lista de amigos aparece o nome, que é o do jogo quando há um aberto.
            "status_display_type": 0,
            "instance": false,
        });
        if let Some(jogo) = &self.jogo {
            v["name"] = linha(jogo).into();
        }
        for (campo, texto) in ["details", "state"].into_iter().zip(&self.linhas) {
            v[campo] = linha(texto).into();
        }
        if let Some(desde) = self.desde {
            v["timestamps"] = json!({ "start": desde });
        }
        // Com um jogo aberto, a capa dele fica grande e o S+ vai no canto. Sem capa, o S+ toma o lugar grande.
        v["assets"] = match &self.imagem {
            Some(capa) => json!({
                "large_image": capa,
                "large_text": linha(self.jogo.as_deref().unwrap_or(crate::NOME)),
                "small_image": MARCA,
                "small_text": crate::NOME,
            }),
            None => json!({ "large_image": MARCA, "large_text": crate::NOME }),
        };
        v
    }
}

/// Começa a trabalhar em segundo plano. `None` tira a atividade do perfil.
pub fn contratar() -> Sender<Option<Atividade>> {
    let (envio, pedidos) = channel();
    std::thread::spawn(move || trabalhar(&pedidos, conectar));
    envio
}

/// O Discord está aberto neste computador.
pub fn aberto() -> bool {
    lugares().iter().any(|l| std::fs::metadata(l).is_ok())
}

pub fn trabalhar<C: Read + Write>(pedidos: &Receiver<Option<Atividade>>, conectar: impl Fn() -> io::Result<C>) {
    let mut quero: Option<Atividade> = None;
    let mut canal: Option<C> = None;
    loop {
        // Sem atividade para mostrar, dorme até alguém pedir.
        let novo = match quero {
            Some(_) => pedidos.recv_timeout(REPETIR),
            None => pedidos.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match novo {
            Ok(a) => quero = a,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while let Ok(a) = pedidos.try_recv() {
            quero = a;
        }
        if quero.is_none() && canal.is_none() {
            continue;
        }
        let estava = canal.is_some();
        let mut feito = mostrar(&mut canal, &conectar, quero.as_ref());
        if feito.is_err() && estava {
            // O Discord pode ter sido fechado e aberto de novo.
            feito = mostrar(&mut canal, &conectar, quero.as_ref());
        }
        if feito.is_ok() {
            std::thread::sleep(FOLGA);
        }
        if quero.is_none() {
            canal = None;
        }
    }
}

fn mostrar<C: Read + Write>(
    canal: &mut Option<C>,
    conectar: impl Fn() -> io::Result<C>,
    atividade: Option<&Atividade>,
) -> io::Result<()> {
    let feito = (|| {
        if canal.is_none() {
            let mut novo = conectar()?;
            mandar(&mut novo, 0, &json!({ "v": 1, "client_id": APLICATIVO }))?;
            ouvir(&mut novo)?;
            *canal = Some(novo);
        }
        let Some(c) = canal.as_mut() else { return Ok(()) };
        let pedido = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": atividade.map(Atividade::para_o_discord) },
            "nonce": chrono::Utc::now().timestamp_micros().to_string(),
        });
        mandar(c, 1, &pedido)?;
        ouvir(c)
    })();
    if feito.is_err() {
        *canal = None;
    }
    feito
}

/// Cada mensagem leva o tipo e o tamanho antes do texto.
fn mandar(canal: &mut impl Write, tipo: u32, dados: &Value) -> io::Result<()> {
    let texto = dados.to_string();
    let mut tudo = Vec::with_capacity(texto.len() + 8);
    tudo.extend(tipo.to_le_bytes());
    tudo.extend((texto.len() as u32).to_le_bytes());
    tudo.extend(texto.as_bytes());
    canal.write_all(&tudo)?;
    canal.flush()
}

/// Espera a resposta e atende os sinais de vida do Discord.
fn ouvir(canal: &mut (impl Read + Write)) -> io::Result<()> {
    loop {
        let mut cabeca = [0; 8];
        canal.read_exact(&mut cabeca)?;
        let numero = |i: usize| u32::from_le_bytes([cabeca[i], cabeca[i + 1], cabeca[i + 2], cabeca[i + 3]]);
        let (tipo, tamanho) = (numero(0), numero(4));
        if tamanho > 1 << 20 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut texto = vec![0; tamanho as usize];
        canal.read_exact(&mut texto)?;
        match tipo {
            1 => return Ok(()),
            3 => mandar(canal, 4, &serde_json::from_slice(&texto).unwrap_or(Value::Null))?,
            _ => return Err(io::ErrorKind::ConnectionAborted.into()),
        }
    }
}

#[cfg(windows)]
fn lugares() -> Vec<std::path::PathBuf> {
    (0..10).map(|n| format!(r"\\.\pipe\discord-ipc-{n}").into()).collect()
}

#[cfg(not(windows))]
fn lugares() -> Vec<std::path::PathBuf> {
    let pasta = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().find_map(std::env::var_os);
    let pasta = std::path::PathBuf::from(pasta.unwrap_or_else(|| "/tmp".into()));
    (0..10).map(|n| pasta.join(format!("discord-ipc-{n}"))).collect()
}

#[cfg(windows)]
fn conectar() -> io::Result<std::fs::File> {
    let abrir = |l| std::fs::OpenOptions::new().read(true).write(true).open(l);
    lugares().into_iter().find_map(|l| abrir(l).ok()).ok_or(io::ErrorKind::NotFound.into())
}

#[cfg(not(windows))]
fn conectar() -> io::Result<std::os::unix::net::UnixStream> {
    let canal = lugares().into_iter().find_map(|l| std::os::unix::net::UnixStream::connect(l).ok());
    let canal = canal.ok_or(io::Error::from(io::ErrorKind::NotFound))?;
    canal.set_read_timeout(Some(Duration::from_secs(5)))?;
    canal.set_write_timeout(Some(Duration::from_secs(5)))?;
    Ok(canal)
}
