//! A API da nuvem.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use axum::body::Body;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use futures_util::StreamExt;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;

use crate::database::{self, agora};

const MB: i64 = 1024 * 1024;
const DIA: i64 = 86_400;
/// Um envio que não terminou neste tempo é dado como perdido.
const PARADO: i64 = 1200;

pub struct Limites {
    pub total: i64,
    pub conta: i64,
    pub arquivo: i64,
    pub copias: i64,
    pub envios_dia: i64,
    pub envios_conta: i64,
}

pub struct App {
    dados: PathBuf,
    segredo: String,
    limites: Limites,
    banco: Mutex<Connection>,
}

#[derive(Debug)]
pub struct Erro(StatusCode, &'static str, pub String);
type Resultado<T> = Result<T, Erro>;

/// O motivo é um código fixo, para o app mostrar o aviso na língua da pessoa.
fn erro<T>(status: u16, motivo: &'static str, texto: impl Into<String>) -> Resultado<T> {
    Err(Erro(StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), motivo, texto.into()))
}

impl IntoResponse for Erro {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "erro": self.2, "motivo": self.1 }))).into_response()
    }
}

macro_rules! interno {
    ($($tipo:ty),*) => { $(impl From<$tipo> for Erro {
        fn from(e: $tipo) -> Self {
            eprintln!("erro interno: {e}");
            Self(StatusCode::INTERNAL_SERVER_ERROR, "interno", "Algo deu errado na nuvem. Tente de novo daqui a pouco.".into())
        }
    })* };
}
interno!(rusqlite::Error, std::io::Error, getrandom::Error);

#[derive(Clone, Serialize)]
struct Copia {
    id: String,
    jogo: String,
    nome: String,
    tamanho: i64,
    sha256: String,
    criado: i64,
    #[serde(skip)]
    pronta: bool,
}

const CAMPOS: &str = "id, jogo, nome, tamanho, sha256, criado, pronta";

fn ler_copia(l: &Row) -> rusqlite::Result<Copia> {
    Ok(Copia {
        id: l.get(0)?,
        jogo: l.get(1)?,
        nome: l.get(2)?,
        tamanho: l.get(3)?,
        sha256: l.get(4)?,
        criado: l.get(5)?,
        pronta: l.get(6)?,
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn resumo(texto: &str) -> String {
    hex(&Sha256::digest(texto.as_bytes()))
}

fn hex64(t: &str) -> bool {
    t.len() == 64 && t.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn conta_valida(t: &str) -> bool {
    (1..=64).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn portador(partes: &Parts) -> &str {
    partes.headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()?.strip_prefix("Bearer ")).unwrap_or("")
}

impl App {
    pub fn abrir(dados: PathBuf, segredo: &str, limites: Limites) -> rusqlite::Result<Self> {
        let banco = Mutex::new(database::abrir(&dados.join("nuvem.db"))?);
        Ok(Self { dados, segredo: resumo(segredo), limites, banco })
    }

    fn banco(&self) -> MutexGuard<'_, Connection> {
        self.banco.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn arquivo(&self, id: &str) -> PathBuf {
        self.dados.join("arquivos").join(format!("{id}.zip"))
    }

    fn ids(&self, consulta: &str, valores: impl rusqlite::Params) -> Resultado<Vec<String>> {
        let banco = self.banco();
        let mut c = banco.prepare(consulta)?;
        Ok(c.query_map(valores, |l| l.get(0))?.collect::<Result<_, _>>()?)
    }

    /// Apaga o arquivo antes da linha: se algo falhar no meio, o espaço continua contado.
    async fn apagar(&self, ids: Vec<String>) -> Resultado<()> {
        for id in ids {
            match tokio::fs::remove_file(self.arquivo(&id)).await {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
            self.banco().execute("DELETE FROM copias WHERE id = ?1", [&id])?;
        }
        Ok(())
    }

    /// Apaga o que sobrou de envios interrompidos.
    pub async fn limpar(&self) -> Resultado<()> {
        let paradas = self.ids("SELECT id FROM copias WHERE pronta = 0 AND criado < ?1", [agora() - PARADO])?;
        self.apagar(paradas).await?;
        self.banco().execute("DELETE FROM envios WHERE dia < ?1", [agora() / DIA - 2])?;
        Ok(())
    }

    fn usado(&self, conta: &str) -> Resultado<i64> {
        let consulta = "SELECT bytes FROM uso WHERE conta = ?1";
        Ok(self.banco().query_row(consulta, [conta], |l| l.get(0)).optional()?.unwrap_or(0))
    }

    fn contar_envio(&self, conta: &str) -> Resultado<()> {
        let banco = self.banco();
        let somar = |conta: &str, maximo: i64| {
            banco.execute(
                "INSERT INTO envios (dia, conta, quantos) VALUES (?1, ?2, 1)
                 ON CONFLICT (dia, conta) DO UPDATE SET quantos = quantos + 1 WHERE quantos < ?3",
                params![agora() / DIA, conta, maximo],
            )
        };
        if somar(conta, self.limites.envios_conta)? == 0 {
            return erro(429, "envios_conta", "Muitos envios hoje. A nuvem volta a aceitar amanhã.");
        }
        if somar("", self.limites.envios_dia)? == 0 {
            return erro(503, "envios_total", "A nuvem chegou ao limite de envios de hoje. Tente de novo amanhã.");
        }
        Ok(())
    }

    fn achar(&self, conta: &str, id: &str) -> Resultado<Copia> {
        let consulta = format!("SELECT {CAMPOS} FROM copias WHERE id = ?1 AND conta = ?2 AND pronta = 1");
        let achada = self.banco().query_row(&consulta, [id, conta], ler_copia).optional()?;
        achada.map_or_else(|| erro(404, "sumiu", "Essa cópia não está mais na nuvem."), Ok)
    }

    fn igual(&self, conta: &str, jogo: &str, nome: &str) -> Resultado<Option<Copia>> {
        let consulta = format!("SELECT {CAMPOS} FROM copias WHERE conta = ?1 AND jogo = ?2 AND nome = ?3");
        Ok(self.banco().query_row(&consulta, [conta, jogo, nome], ler_copia).optional()?)
    }

    /// Recebe o arquivo no disco e confere o tamanho e a soma.
    async fn receber(&self, c: &Copia, corpo: Body) -> std::io::Result<bool> {
        let mut arquivo = tokio::fs::File::create(self.arquivo(&c.id)).await?;
        let mut soma = Sha256::new();
        let mut recebido = 0;
        let mut pedacos = corpo.into_data_stream();
        while let Some(pedaco) = pedacos.next().await {
            let Ok(pedaco) = pedaco else { return Ok(false) };
            recebido += pedaco.len() as i64;
            if recebido > c.tamanho {
                return Ok(false);
            }
            soma.update(&pedaco);
            arquivo.write_all(&pedaco).await?;
        }
        arquivo.sync_all().await?;
        Ok(recebido == c.tamanho && hex(&soma.finalize()) == c.sha256)
    }
}

/// A conta dona da chave que veio no pedido.
struct Conta(String);

impl FromRequestParts<Arc<App>> for Conta {
    type Rejection = Erro;
    async fn from_request_parts(partes: &mut Parts, app: &Arc<App>) -> Resultado<Self> {
        let chave = portador(partes);
        let achada = if hex64(chave) {
            let consulta = "SELECT conta FROM chaves WHERE resumo = ?1";
            app.banco().query_row(consulta, [resumo(chave)], |l| l.get(0)).optional()?
        } else {
            None
        };
        let texto = "Este computador não está mais ligado à sua conta. Ligue de novo nos ajustes.";
        achada.map_or_else(|| erro(401, "desligado", texto), |c| Ok(Self(c)))
    }
}

/// O site, que cria e cancela chaves.
struct Admin;

impl FromRequestParts<Arc<App>> for Admin {
    type Rejection = Erro;
    async fn from_request_parts(partes: &mut Parts, app: &Arc<App>) -> Resultado<Self> {
        // Compara os resumos, para o tempo de resposta não revelar o segredo aos poucos.
        if resumo(portador(partes)) == app.segredo { Ok(Self) } else { erro(401, "segredo", "Segredo incorreto.") }
    }
}

async fn saude(State(app): State<Arc<App>>) -> Resultado<Json<Value>> {
    app.banco().query_row("SELECT 1", [], |_| Ok(()))?;
    Ok(Json(json!({ "ok": true })))
}

async fn conta(State(app): State<Arc<App>>, Conta(conta): Conta) -> Resultado<Json<Value>> {
    let l = &app.limites;
    Ok(Json(json!({
        "usado": app.usado(&conta)?, "limite": l.conta, "limite_arquivo": l.arquivo, "copias_por_jogo": l.copias,
    })))
}

async fn listar(State(app): State<Arc<App>>, Conta(conta): Conta) -> Resultado<Json<Value>> {
    let banco = app.banco();
    let consulta =
        format!("SELECT {CAMPOS} FROM copias WHERE conta = ?1 AND pronta = 1 ORDER BY criado DESC, nome DESC");
    let copias: Vec<Copia> = banco.prepare(&consulta)?.query_map([conta], ler_copia)?.collect::<Result<_, _>>()?;
    Ok(Json(json!({ "copias": copias })))
}

#[derive(Deserialize)]
struct Envio {
    #[serde(default)]
    jogo: String,
    #[serde(default)]
    nome: String,
}

fn campo(valor: &str, nome: &str, maximo: usize) -> Resultado<()> {
    if valor.is_empty() || valor.chars().count() > maximo || valor.chars().any(|c| c.is_ascii_control()) {
        return erro(400, "campo_invalido", format!("Campo inválido: {nome}."));
    }
    Ok(())
}

/// Barra vídeos, programas e outros arquivos soltos. O conteúdo do zip o app confere ao restaurar.
async fn parece_zip(arquivo: &std::path::Path) -> std::io::Result<bool> {
    let mut inicio = Vec::new();
    tokio::fs::File::open(arquivo).await?.take(4).read_to_end(&mut inicio).await?;
    Ok(inicio == *b"PK\x03\x04")
}

async fn enviar(
    State(app): State<Arc<App>>,
    Conta(conta): Conta,
    Query(e): Query<Envio>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resultado<Json<Copia>> {
    // Em uma tarefa separada: se a conexão cair, o que chegou pela metade ainda é apagado.
    let tarefa = tokio::spawn(async move { guardar(&app, conta, e, &cabecalhos, corpo).await });
    tarefa
        .await
        .unwrap_or_else(|_| erro(500, "interno", "Algo deu errado na nuvem. Tente de novo daqui a pouco."))
        .map(Json)
}

async fn guardar(app: &App, conta: String, e: Envio, cabecalhos: &HeaderMap, corpo: Body) -> Resultado<Copia> {
    let l = &app.limites;
    campo(&e.jogo, "jogo", 200)?;
    campo(&e.nome, "nome", 120)?;
    let texto = |nome: &str| cabecalhos.get(nome).and_then(|v| v.to_str().ok()).unwrap_or("");
    let sha256 = texto("x-sha256").to_string();
    if !hex64(&sha256) {
        return erro(400, "sem_soma", "Falta a soma SHA-256 do arquivo.");
    }
    let tamanho = texto(CONTENT_LENGTH.as_str()).parse().unwrap_or(0);
    if tamanho <= 0 {
        return erro(411, "sem_tamanho", "Falta o tamanho do arquivo.");
    }
    if tamanho > l.arquivo {
        return erro(413, "grande", format!("Cada cópia pode ter até {} MB na nuvem.", l.arquivo / MB));
    }

    if let Some(antes) = app.igual(&conta, &e.jogo, &e.nome)? {
        if antes.pronta && antes.sha256 == sha256 {
            return Ok(antes);
        }
        if antes.pronta {
            return erro(409, "nome_usado", "Já existe outra cópia com esse nome na nuvem.");
        }
        // Pode ser outro envio ainda andando. Só um envio perdido dá lugar a este.
        if antes.criado > agora() - PARADO {
            return erro(409, "enviando", "Essa cópia já está sendo enviada.");
        }
        app.apagar(vec![antes.id]).await?;
    }
    app.contar_envio(&conta)?;

    let mut id = [0u8; 16];
    getrandom::fill(&mut id)?;
    let nova = Copia { id: hex(&id), jogo: e.jogo, nome: e.nome, tamanho, sha256, criado: agora(), pronta: false };
    // Reserva o espaço em um comando só, para dois envios juntos não passarem do limite.
    let reservadas = app.banco().execute(
        "INSERT OR IGNORE INTO copias (id, conta, jogo, nome, tamanho, sha256, criado)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7
         WHERE COALESCE((SELECT bytes FROM uso WHERE conta = ?2), 0) + ?5 <= ?8
           AND (SELECT bytes FROM uso WHERE conta = '') + ?5 <= ?9",
        params![nova.id, conta, nova.jogo, nova.nome, tamanho, nova.sha256, nova.criado, l.conta, l.total],
    )?;
    if reservadas == 0 {
        if app.igual(&conta, &nova.jogo, &nova.nome)?.is_some() {
            return erro(409, "enviando", "Essa cópia já está sendo enviada.");
        }
        if app.usado(&conta)? + tamanho > l.conta {
            return erro(507, "espaco_conta", "Seu espaço na nuvem acabou. Apague cópias antigas.");
        }
        return erro(507, "espaco_total", "A nuvem do SavePlus está cheia.");
    }

    let chegou = app.receber(&nova, corpo).await;
    if !matches!(chegou, Ok(true)) {
        app.apagar(vec![nova.id]).await?;
        return if chegou? {
            unreachable!()
        } else {
            erro(400, "incompleto", "O arquivo não chegou inteiro. Tente de novo.")
        };
    }
    if !parece_zip(&app.arquivo(&nova.id)).await? {
        app.apagar(vec![nova.id]).await?;
        return erro(415, "nao_zip", "A nuvem só guarda cópias .zip feitas pelo SavePlus.");
    }
    if app.banco().execute("UPDATE copias SET pronta = 1 WHERE id = ?1", [&nova.id])? == 0 {
        // A conta foi apagada durante o envio.
        tokio::fs::remove_file(app.arquivo(&nova.id)).await?;
        return erro(409, "apagada", "Essa cópia foi apagada durante o envio.");
    }
    let antigas = app.ids(
        "SELECT id FROM copias WHERE conta = ?1 AND jogo = ?2 AND pronta = 1
         ORDER BY criado DESC, nome DESC LIMIT -1 OFFSET ?3",
        params![conta, nova.jogo, l.copias],
    )?;
    app.apagar(antigas).await?;
    Ok(nova)
}

async fn baixar(
    State(app): State<Arc<App>>,
    Conta(conta): Conta,
    Path(id): Path<String>,
) -> Resultado<impl IntoResponse> {
    let c = app.achar(&conta, &id)?;
    let arquivo = tokio::fs::File::open(app.arquivo(&c.id)).await?;
    let cabecalhos = [
        (CONTENT_TYPE.as_str(), "application/zip".to_string()),
        (CONTENT_LENGTH.as_str(), c.tamanho.to_string()),
        ("x-sha256", c.sha256),
        (X_CONTENT_TYPE_OPTIONS.as_str(), "nosniff".into()),
        (CACHE_CONTROL.as_str(), "no-store".into()),
    ];
    Ok((cabecalhos, Body::from_stream(ReaderStream::new(arquivo))))
}

async fn apagar_uma(
    State(app): State<Arc<App>>,
    Conta(conta): Conta,
    Path(id): Path<String>,
) -> Resultado<Json<Value>> {
    let c = app.achar(&conta, &id)?;
    app.apagar(vec![c.id]).await?;
    Ok(Json(json!({})))
}

async fn apagar_tudo(State(app): State<Arc<App>>, Conta(conta): Conta) -> Resultado<Json<Value>> {
    let ids = app.ids("SELECT id FROM copias WHERE conta = ?1", [conta])?;
    app.apagar(ids).await?;
    Ok(Json(json!({})))
}

async fn uso(State(app): State<Arc<App>>, _: Admin) -> Resultado<Json<Value>> {
    let usado = app.usado("")?;
    let contas: i64 = app.banco().query_row("SELECT COUNT(DISTINCT conta) FROM chaves", [], |l| l.get(0))?;
    Ok(Json(json!({ "usado": usado, "limite": app.limites.total, "contas": contas })))
}

async fn criar_chave(
    State(app): State<Arc<App>>,
    _: Admin,
    Path(chave): Path<String>,
    corpo: String,
) -> Resultado<Json<Value>> {
    if !hex64(&chave) {
        return erro(400, "resumo_invalido", "O resumo da chave é inválido.");
    }
    let dados: Value = serde_json::from_str(&corpo).unwrap_or_default();
    let Some(conta) = dados["conta"].as_str().filter(|c| conta_valida(c)) else {
        return erro(400, "conta_invalida", "Conta inválida.");
    };
    let consulta = "INSERT INTO chaves (resumo, conta, criado) VALUES (?1, ?2, ?3) ON CONFLICT (resumo) DO NOTHING";
    let banco = app.banco();
    banco.execute(consulta, params![chave, conta, agora()])?;
    // Até 10 computadores por conta. A chave mais antiga para de valer.
    banco.execute(
        "DELETE FROM chaves WHERE resumo IN
           (SELECT resumo FROM chaves WHERE conta = ?1 ORDER BY criado DESC LIMIT -1 OFFSET 10)",
        [conta],
    )?;
    Ok(Json(json!({})))
}

async fn cancelar_chave(State(app): State<Arc<App>>, _: Admin, Path(chave): Path<String>) -> Resultado<Json<Value>> {
    if !hex64(&chave) {
        return erro(400, "resumo_invalido", "O resumo da chave é inválido.");
    }
    app.banco().execute("DELETE FROM chaves WHERE resumo = ?1", [chave])?;
    Ok(Json(json!({})))
}

/// O app saiu da conta: a chave dele para de valer.
async fn sair(State(app): State<Arc<App>>, _: Conta, cabecalhos: HeaderMap) -> Resultado<Json<Value>> {
    let chave = cabecalhos.get("authorization").and_then(|v| v.to_str().ok()?.strip_prefix("Bearer ")).unwrap_or("");
    app.banco().execute("DELETE FROM chaves WHERE resumo = ?1", [resumo(chave)])?;
    Ok(Json(json!({})))
}

async fn apagar_conta(State(app): State<Arc<App>>, _: Admin, Path(conta): Path<String>) -> Resultado<Json<Value>> {
    // As chaves saem primeiro, para nada novo entrar enquanto os arquivos são apagados.
    app.banco().execute("DELETE FROM chaves WHERE conta = ?1", [&conta])?;
    let ids = app.ids("SELECT id FROM copias WHERE conta = ?1", [conta])?;
    app.apagar(ids).await?;
    Ok(Json(json!({})))
}

async fn desconhecido() -> Erro {
    Erro(StatusCode::NOT_FOUND, "rota", "Esse endereço não existe.".into())
}

pub fn rotas(app: Arc<App>) -> Router {
    Router::new()
        .route("/v1/saude", get(saude))
        .route("/v1/conta", get(conta))
        .route("/v1/chave", delete(sair))
        .route("/v1/copias", get(listar).put(enviar).delete(apagar_tudo))
        .route("/v1/copias/{id}", get(baixar).delete(apagar_uma))
        .route("/v1/admin/uso", get(uso))
        .route("/v1/admin/chaves/{chave}", put(criar_chave).delete(cancelar_chave))
        .route("/v1/admin/contas/{conta}", delete(apagar_conta))
        .fallback(desconhecido)
        .method_not_allowed_fallback(desconhecido)
        .with_state(app)
}
