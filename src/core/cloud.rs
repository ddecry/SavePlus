//! Fala com a nuvem do SavePlus. Serve para a versão da Cloudflare e para a de VM.
//! Tudo aqui espera a rede, então rode fora da linha que desenha a tela.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::http::Response;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body, SendBody};

use crate::t;

/// Endereço da nuvem, dado na hora de compilar pela variável `NUVEM_ENDERECO`.
/// Sem ela, como nos pacotes públicos, o app só fala com a nuvem de quem já tinha uma conta nela.
const ENDERECO: Option<&str> = option_env!("NUVEM_ENDERECO");

/// Endereço que estava nos ajustes de quem já tem uma conta.
static DA_CONTA: OnceLock<String> = OnceLock::new();

/// Passa a valer o endereço anotado nos ajustes. Só aceita HTTPS, porque a chave da conta vai para ele.
pub fn usar_endereco_da_conta(endereco: &str) {
    if endereco.starts_with("https://") {
        let _ = DA_CONTA.set(endereco.into());
    }
}

/// Onde está a nuvem, se houver uma. A versão de testes aceita outra pela variável `NUVEM_DE_TESTE`.
pub fn endereco() -> Option<String> {
    let teste = std::env::var("NUVEM_DE_TESTE").ok().filter(|_| cfg!(debug_assertions));
    let compilado = ENDERECO.filter(|e| !e.is_empty()).map(String::from);
    teste.filter(|e| !e.is_empty()).or(compilado).or_else(|| DA_CONTA.get().cloned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aviso {
    pub motivo: String,
    pub texto: String,
}

pub fn aviso(motivo: &str, texto: impl Into<String>) -> Aviso {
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

/// A frase de cada motivo que a nuvem pode mandar, no idioma do app.
fn explicar(motivo: &str) -> Option<&'static str> {
    Some(match motivo {
        "campo_invalido" | "sem_soma" | "sem_tamanho" | "nao_zip" | "rota" | "nome_invalido" => {
            t!("A nuvem não entendeu o pedido. Atualize o app.")
        }
        "incompleto" => t!("O arquivo não chegou inteiro à nuvem."),
        "desligado" => t!("A ligação com a conta foi cancelada. Entre de novo."),
        "vencido" => t!("O código expirou. Entre de novo."),
        "nick_invalido" => t!("Esse nick não pode ser usado. Escreva outro, com até 32 letras."),
        "sem_foto" => t!("Essa conta não tem mais foto. Escolha outra."),
        "sumiu" => t!("Esse backup não está mais na nuvem."),
        "nome_usado" => t!("Já existe outro backup com esse nome na nuvem."),
        "enviando" => t!("Esse backup já está sendo enviado."),
        "apagada" => t!("O backup foi apagado durante o envio."),
        "grande" => t!("O backup é grande demais para a nuvem."),
        "muitos_pedidos" => t!("Muitas tentativas seguidas. Espere um minuto."),
        "envios_conta" => t!("Você chegou ao limite de envios de hoje."),
        "envios_total" => t!("A nuvem chegou ao limite de envios de hoje."),
        "espaco_conta" => t!("Acabou o seu espaço na nuvem."),
        "espaco_total" => t!("A nuvem está cheia no momento."),
        "interno" => t!("A nuvem teve um problema."),
        "disco" => t!("Não consegui ler ou salvar o backup neste computador."),
        "sem_rede" => t!("Não consegui falar com a nuvem."),
        "resposta_estranha" => t!("A nuvem mandou uma resposta que não entendi."),
        "download_parou" => t!("O download parou no meio."),
        "defeito" => t!("O backup chegou corrompido. Tente de novo."),
        _ => return None,
    })
}

impl std::fmt::Display for Falha {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(explicar(&self.aviso().motivo).unwrap_or(&self.aviso().texto))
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
    pub usado: u64,
    pub limite: u64,
    pub limite_arquivo: u64,
    pub copias_por_jogo: u32,
    #[serde(default)]
    pub nome: String,
    /// Serviços ligados à conta, como `discord` e `steam`.
    #[serde(default)]
    pub entradas: Vec<String>,
    /// Endereço da foto da pessoa, ou vazio.
    #[serde(default)]
    pub foto: String,
    /// O serviço dessa foto. Vazio em uma nuvem antiga, que ainda não deixa escolher.
    #[serde(default)]
    pub foto_de: String,
    /// O serviço que a pessoa escolheu para a foto. Vazio é o automático.
    #[serde(default)]
    pub foto_escolhida: String,
    /// O nick que a pessoa escreveu. Vazio é o automático, e `None` é uma nuvem antiga, que ainda não deixa escolher.
    #[serde(default)]
    pub nome_escolhido: Option<String>,
    /// Os mesmos serviços de `entradas`, com o nome que a pessoa usa em cada um.
    #[serde(default)]
    pub servicos: Vec<Servico>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Servico {
    pub servico: String,
    pub nome: String,
    pub foto: String,
}

/// Os serviços de entrada guardam as fotos só nestes lugares. O app não busca imagem em nenhum outro.
fn foto_oficial(endereco: &str) -> bool {
    let Some((servidor, _)) = endereco.strip_prefix("https://").and_then(|r| r.split_once('/')) else { return false };
    matches!(
        servidor,
        "cdn.discordapp.com" | "avatars.githubusercontent.com" | "avatars.steamstatic.com"
    ) || servidor
        .strip_prefix("lh")
        .and_then(|r| r.strip_suffix(".googleusercontent.com"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        || servidor
            .strip_prefix("avatars.")
            .and_then(|r| r.strip_suffix(".steamstatic.com"))
            .is_some_and(|meio| !meio.is_empty() && meio.chars().all(|c| c.is_ascii_lowercase()))
}

/// A Steam muda as fotos de servidor e manda quem pede no antigo para o novo. Cada desvio também precisa ser oficial.
fn baixar_foto(endereco: &str) -> Result<Vec<u8>, String> {
    const LIMITE: u64 = 2 << 20;
    let mut endereco = endereco.to_string();
    for _ in 0..4 {
        if !foto_oficial(&endereco) {
            return Err("o serviço mandou para um endereço desconhecido".into());
        }
        let mut r = agente(Duration::from_secs(20)).get(&endereco).call().map_err(|e| e.to_string())?;
        if r.status().is_success() {
            return r.body_mut().with_config().limit(LIMITE).read_to_vec().map_err(|e| e.to_string());
        }
        let desvio = r.headers().get("location").and_then(|l| l.to_str().ok()).filter(|_| r.status().is_redirection());
        endereco = desvio.ok_or_else(|| format!("resposta {}", r.status().as_u16()))?.to_string();
    }
    Err("desvios demais".into())
}

/// Abre uma foto local escolhida pela pessoa, já recortada em quadrado de alta nitidez.
pub fn foto_local(caminho: &Path) -> Option<image::RgbaImage> {
    let dados = std::fs::read(caminho).ok()?;
    Some(
        image::load_from_memory(&dados)
            .ok()?
            .resize_to_fill(144, 144, image::imageops::FilterType::Lanczos3)
            .to_rgba8(),
    )
}

/// A foto da pessoa, guardada em `pasta` para não ser baixada de novo. `None` se não der.
pub fn foto(endereco: &str, pasta: &Path) -> Option<image::RgbaImage> {
    if !foto_oficial(endereco) {
        return None;
    }
    let nome: String = Sha256::digest(endereco).iter().take(12).map(|b| format!("{b:02x}")).collect();
    let arquivo = pasta.join(format!("perfil_{nome}"));
    let abrir = |dados: &[u8]| {
        Some(
            image::load_from_memory(dados)
                .ok()?
                .resize_to_fill(144, 144, image::imageops::FilterType::Lanczos3)
                .to_rgba8(),
        )
    };
    if let Some(guardada) = std::fs::read(&arquivo).ok().and_then(|d| abrir(&d)) {
        return Some(guardada);
    }
    let dados = match baixar_foto(endereco) {
        Ok(dados) => dados,
        Err(motivo) => {
            crate::activity_log::anotar(&crate::activity_log::arquivo(), &format!("foto do perfil: {motivo}"));
            return None;
        }
    };
    let Some(imagem) = abrir(&dados) else {
        crate::activity_log::anotar(
            &crate::activity_log::arquivo(),
            "foto do perfil: o arquivo não é uma imagem que o app conhece",
        );
        return None;
    };
    // Sem espaço para guardar, ela só é baixada de novo na próxima vez.
    let _ = std::fs::create_dir_all(pasta).and_then(|()| std::fs::write(&arquivo, &dados));
    Some(imagem)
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
    if status == 200 || status == 202 {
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

/// O endereço sem a barra do fim, e só se a conversa for segura.
fn endereco_seguro(endereco: &str) -> Resultado<&str> {
    let endereco = endereco.trim_end_matches('/');
    let local = ["http://127.0.0.1:", "http://localhost:"].iter().any(|l| endereco.starts_with(l));
    if endereco.starts_with("https://") || local {
        return Ok(endereco);
    }
    Err(Falha::Outra(aviso("endereco_invalido", "O endereço da nuvem precisa começar com https://.")))
}

fn agente(limite: Duration) -> Agent {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    Agent::config_builder()
        .http_status_as_error(false)
        // A chave não pode seguir para outro endereço.
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(limite))
        .tls_config(tls)
        .build()
        .into()
}

fn mandar_json(endereco: &str, caminho: &str, dados: &serde_json::Value) -> Resultado<Response<Body>> {
    let url = format!("{}/v1/{caminho}", endereco_seguro(endereco)?);
    let pedido = agente(Duration::from_secs(30)).post(url).header("content-type", "application/json");
    conferir(pedido.send(dados.to_string()))
}

/// Os serviços que funcionam agora para entrar, como "discord".
pub fn servicos(endereco: &str) -> Resultado<Vec<String>> {
    #[derive(Deserialize)]
    struct Lista {
        servicos: Vec<String>,
    }
    let url = format!("{}/v1/login/servicos", endereco_seguro(endereco)?);
    Ok(ler::<Lista>(conferir(agente(Duration::from_secs(30)).get(url).call())?)?.servicos)
}

/// Um pedido para ligar este computador à conta, que a pessoa confirma no navegador.
#[derive(Deserialize)]
pub struct Entrada {
    codigo: String,
    /// Código curto, para comparar com o do navegador.
    pub mostrar: String,
    pub endereco: String,
    pub expira_em: u64,
    pub intervalo: u64,
}

#[derive(Deserialize)]
pub struct ChaveNova {
    pub chave: String,
    pub nome: String,
}

impl Entrada {
    pub fn pedir(endereco: &str, aparelho: &str) -> Resultado<Self> {
        let e: Self = ler(mandar_json(endereco, "login/pedir", &serde_json::json!({ "nome": aparelho }))?)?;
        // O app abre este endereço no navegador, então ele tem de ser da própria nuvem.
        let nosso = e.endereco.strip_prefix(endereco_seguro(endereco)?).is_some_and(|r| r.starts_with('/'));
        if nosso && e.endereco.chars().all(|c| c.is_ascii_graphic()) {
            Ok(e)
        } else {
            Err(Falha::Outra(aviso("resposta_estranha", "A nuvem mandou uma resposta que não entendi.")))
        }
    }

    /// `None` enquanto a pessoa não confirma.
    pub fn chave(&self, endereco: &str) -> Resultado<Option<ChaveNova>> {
        let r = mandar_json(endereco, "login/chave", &serde_json::json!({ "codigo": self.codigo }))?;
        if r.status().as_u16() == 202 {
            return Ok(None);
        }
        let nova: ChaveNova = ler(r)?;
        if nova.chave.len() != 64 || !nova.chave.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Falha::Outra(aviso("resposta_estranha", "A nuvem mandou uma chave que não vale.")));
        }
        Ok(Some(nova))
    }
}

impl Nuvem {
    /// `endereco` e `chave` chegam do site quando a pessoa liga o app à conta.
    pub fn nova(endereco: &str, chave: &str) -> Resultado<Self> {
        let endereco = endereco_seguro(endereco)?;
        let agente = agente(Duration::from_secs(15 * 60));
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
        self.enviar_como(jogo, nome, arquivo)
    }

    /// Envia `arquivo` registrando o nome `nome` na nuvem (útil quando o arquivo enviado é um envelope temporário).
    pub fn enviar_como(&self, jogo: &str, nome: &str, arquivo: &Path) -> Resultado<CopiaNaNuvem> {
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

    /// Troca a foto pela de outro serviço ligado. Vazio volta para o automático.
    pub fn escolher_foto(&self, servico: &str) -> Resultado<Conta> {
        let pedido = self.agente.put(self.em("conta/foto")).query("servico", servico);
        ler(conferir(pedido.header("authorization", &self.chave).send_empty())?)
    }

    /// Troca o nick da conta. Vazio volta para o do primeiro serviço ligado.
    pub fn escolher_nome(&self, nome: &str) -> Resultado<Conta> {
        let corpo = serde_json::json!({ "nome": nome }).to_string();
        let pedido = self.agente.put(self.em("conta/nome")).header("content-type", "application/json");
        ler(conferir(pedido.header("authorization", &self.chave).send(corpo))?)
    }

    /// Cancela na nuvem a chave deste computador.
    pub fn cancelar_chave(&self) -> Resultado<()> {
        conferir(self.agente.delete(self.em("chave")).header("authorization", &self.chave).call()).map(drop)
    }

    pub fn apagar(&self, copia: &CopiaNaNuvem) -> Resultado<()> {
        let caminho = self.em(&format!("copias/{}", copia.id));
        conferir(self.agente.delete(caminho).header("authorization", &self.chave).call()).map(drop)
    }
}

#[cfg(test)]
mod testes {
    use super::{Conta, foto_oficial};

    #[test]
    fn nuvem_antiga_nao_deixa_escolher_o_nick() {
        let ler = |fim: &str| {
            let texto = format!(r#"{{"usado":0,"limite":1,"limite_arquivo":1,"copias_por_jogo":5,"nome":"Ana"{fim}}}"#);
            serde_json::from_str::<Conta>(&texto).unwrap().nome_escolhido
        };
        assert_eq!(ler(""), None);
        assert_eq!(ler(r#","nome_escolhido":"""#), Some(String::new()));
        assert_eq!(ler(r#","nome_escolhido":"Bia""#), Some("Bia".into()));
    }

    #[test]
    fn fotos_so_dos_servicos() {
        for sim in [
            "https://avatars.cloudflare.steamstatic.com/a_full.jpg",
            "https://avatars.steamstatic.com/a_full.jpg",
            "https://lh3.googleusercontent.com/a/abc=s96-c",
        ] {
            assert!(foto_oficial(sim), "{sim}");
        }
        for nao in
            ["http://avatars.steamstatic.com/a", "https://steamstatic.com.outro.net/a", "https://a.b.steamstatic.com/a"]
        {
            assert!(!foto_oficial(nao), "{nao}");
        }
    }
}
