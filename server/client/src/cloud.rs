//! Fala com a nuvem do SavePlus. Serve para a versão da Cloudflare e para a de VM.
//! Tudo aqui espera a rede, então rode fora da linha que desenha a tela.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::http::Response;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body, SendBody};

/// O que deu errado. O app traduz pelo `motivo`, um código fixo (lista em API.md).
/// `texto` vem em português, para quando não houver tradução.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aviso {
    pub motivo: String,
    pub texto: String,
}

fn aviso(motivo: &str, texto: impl Into<String>) -> Aviso {
    Aviso { motivo: motivo.into(), texto: texto.into() }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Falha {
    /// A chave foi cancelada: a pessoa precisa ligar a conta de novo.
    Desligado(Aviso),
    /// Sem internet ou nuvem fora do ar. Vale tentar mais tarde.
    SemRede(Aviso),
    /// Acabou o espaço, o da conta ou o da nuvem.
    SemEspaco(Aviso),
    Outra(Aviso),
}

impl Falha {
    pub fn aviso(&self) -> &Aviso {
        let (Self::Desligado(a) | Self::SemRede(a) | Self::SemEspaco(a) | Self::Outra(a)) = self;
        a
    }
}

impl std::fmt::Display for Falha {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.aviso().texto)
    }
}

pub type Resultado<T> = Result<T, Falha>;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CopiaNaNuvem {
    pub id: String,
    pub jogo: String,
    /// Nome do arquivo da cópia, como `2026-12-24_01-30-00.zip`.
    pub nome: String,
    pub tamanho: u64,
    pub sha256: String,
    /// Quando chegou à nuvem, em segundos desde 1970.
    pub criado: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Conta {
    /// Apelido de quem entrou. Fica vazio se a pessoa só usa Steam ou Google.
    #[serde(default)]
    pub nome: String,
    /// Serviços ligados à conta, como `discord` e `steam`.
    #[serde(default)]
    pub entradas: Vec<String>,
    pub usado: u64,
    pub limite: u64,
    pub limite_arquivo: u64,
    pub copias_por_jogo: u32,
}

#[derive(Clone)]
pub struct Nuvem {
    agente: Agent,
    endereco: String,
    chave: String,
}

fn disco(e: io::Error) -> Falha {
    Falha::Outra(aviso("disco", format!("Não consegui ler ou gravar a cópia: {e}")))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Copia calculando a soma, sem pôr o arquivo inteiro na memória.
fn copiar(origem: &mut impl Read, destino: &mut impl Write) -> io::Result<String> {
    let mut soma = Sha256::new();
    let mut pedaco = vec![0; 64 * 1024];
    loop {
        let n = origem.read(&mut pedaco)?;
        if n == 0 {
            return Ok(hex(&soma.finalize()));
        }
        soma.update(&pedaco[..n]);
        destino.write_all(&pedaco[..n])?;
    }
}

fn conferir(resposta: Result<Response<Body>, ureq::Error>) -> Resultado<Response<Body>> {
    let mut r =
        resposta.map_err(|e| Falha::SemRede(aviso("sem_rede", format!("Não consegui falar com a nuvem: {e}"))))?;
    let status = r.status().as_u16();
    if status == 200 {
        return Ok(r);
    }
    #[derive(Deserialize)]
    struct Resposta {
        erro: String,
        motivo: String,
    }
    let texto = r.body_mut().read_to_string().ok();
    let lido = texto.and_then(|t| serde_json::from_str::<Resposta>(&t).ok()).map_or_else(
        || aviso("resposta_estranha", format!("A nuvem respondeu com o erro {status}.")),
        |a| aviso(&a.motivo, a.erro),
    );
    Err(match status {
        401 => Falha::Desligado(lido),
        507 => Falha::SemEspaco(lido),
        429 | 500.. => Falha::SemRede(lido),
        _ => Falha::Outra(lido),
    })
}

fn ler<T: serde::de::DeserializeOwned>(mut r: Response<Body>) -> Resultado<T> {
    let texto = r.body_mut().read_to_string().map_err(|e| Falha::SemRede(aviso("sem_rede", e.to_string())))?;
    serde_json::from_str(&texto)
        .map_err(|_| Falha::Outra(aviso("resposta_estranha", "A nuvem mandou uma resposta que não entendi.")))
}

impl Nuvem {
    /// `endereco` e `chave` chegam do site quando a pessoa liga o app à conta.
    pub fn nova(endereco: &str, chave: &str) -> Resultado<Self> {
        let endereco = endereco.trim_end_matches('/');
        let local = ["http://127.0.0.1:", "http://localhost:"].iter().any(|l| endereco.starts_with(l));
        if !endereco.starts_with("https://") && !local {
            return Err(Falha::Outra(aviso("endereco_invalido", "O endereço da nuvem precisa começar com https://.")));
        }
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let agente = Agent::config_builder()
            .http_status_as_error(false)
            // A chave não pode seguir para outro endereço.
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(15 * 60)))
            .tls_config(tls)
            .build()
            .into();
        Ok(Self { agente, endereco: endereco.into(), chave: format!("Bearer {chave}") })
    }

    fn em(&self, caminho: &str) -> String {
        format!("{}/v1/{caminho}", self.endereco)
    }

    pub fn conta(&self) -> Resultado<Conta> {
        ler(conferir(self.agente.get(self.em("conta")).header("authorization", &self.chave).call())?)
    }

    /// Tudo o que está na nuvem, do mais novo para o mais antigo.
    pub fn listar(&self) -> Resultado<Vec<CopiaNaNuvem>> {
        #[derive(Deserialize)]
        struct Lista {
            copias: Vec<CopiaNaNuvem>,
        }
        let r = conferir(self.agente.get(self.em("copias")).header("authorization", &self.chave).call())?;
        Ok(ler::<Lista>(r)?.copias)
    }

    /// Envia o `.zip` de uma cópia. Repetir o mesmo envio não gasta espaço nem dá erro.
    pub fn enviar(&self, jogo: &str, arquivo: &Path) -> Resultado<CopiaNaNuvem> {
        let nome = arquivo.file_name().and_then(|n| n.to_str());
        let nome = nome.ok_or_else(|| Falha::Outra(aviso("nome_invalido", "O nome da cópia não é válido.")))?;
        let mut origem = File::open(arquivo).map_err(disco)?;
        let tamanho = origem.metadata().map_err(disco)?.len();
        let sha256 = copiar(&mut origem, &mut io::sink()).map_err(disco)?;
        io::Seek::rewind(&mut origem).map_err(disco)?;
        let pedido = self
            .agente
            .put(self.em("copias"))
            .query("jogo", jogo)
            .query("nome", nome)
            .header("authorization", &self.chave)
            .header("content-type", "application/zip")
            // Espera o sinal da nuvem, para não mandar o arquivo inteiro à toa se ela for recusar.
            .header("expect", "100-continue")
            .header("content-length", tamanho.to_string())
            .header("x-sha256", sha256);
        ler(conferir(pedido.send(SendBody::from_reader(&mut origem)))?)
    }

    /// Baixa para `destino`. O arquivo só aparece lá depois de conferido.
    pub fn baixar(&self, copia: &CopiaNaNuvem, destino: &Path) -> Resultado<()> {
        let caminho = self.em(&format!("copias/{}", copia.id));
        let mut r = conferir(self.agente.get(caminho).header("authorization", &self.chave).call())?;
        let temporario = destino.with_extension("baixando.tmp");
        let feito = (|| {
            let mut saida = File::create(&temporario).map_err(disco)?;
            let mut corpo = r.body_mut().with_config().limit(copia.tamanho + 1).reader();
            let soma = copiar(&mut corpo, &mut saida)
                .map_err(|e| Falha::SemRede(aviso("download_parou", format!("O download parou no meio: {e}"))))?;
            if soma != copia.sha256 {
                return Err(Falha::SemRede(aviso("defeito", "A cópia chegou com defeito. Tente de novo.")));
            }
            saida.sync_all().map_err(disco)?;
            drop(saida);
            fs::rename(&temporario, destino).map_err(disco)
        })();
        if feito.is_err() {
            let _ = fs::remove_file(&temporario);
        }
        feito
    }

    /// Cancela só a chave deste computador. As cópias continuam na nuvem.
    pub fn sair(&self) -> Resultado<()> {
        conferir(self.agente.delete(self.em("chave")).header("authorization", &self.chave).call()).map(drop)
    }

    pub fn apagar(&self, copia: &CopiaNaNuvem) -> Resultado<()> {
        let caminho = self.em(&format!("copias/{}", copia.id));
        conferir(self.agente.delete(caminho).header("authorization", &self.chave).call()).map(drop)
    }
}
