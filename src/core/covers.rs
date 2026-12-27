//! Busca as capas dos jogos: primeiro no PC, depois na Steam, na Microsoft Store e, para jogos de
//! console, no GameTDB.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, RwLock};
use std::time::{Duration, SystemTime};

use image::imageops::FilterType;
use image::{Pixel, RgbaImage};

pub const LARGURA: u32 = 400;
pub const ALTURA: u32 = 600;
/// Nome da chave opcional do SteamGridDB no cofre do sistema.
pub const CHAVE_SGDB: &str = "SavePlus-SGDB";

static SGDB_CHAVE: RwLock<Option<String>> = RwLock::new(None);
static SGDB_IDS: LazyLock<Mutex<HashMap<String, Option<u64>>>> = LazyLock::new(Mutex::default);

/// Define (ou limpa) a chave da API do SteamGridDB usada como reforço para emuladores e jogos fora da Steam.
pub fn definir_chave_sgdb(chave: Option<String>) {
    let limpa = chave.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Ok(mut g) = SGDB_CHAVE.write() {
        *g = limpa;
    }
    if let Ok(mut ids) = SGDB_IDS.lock() {
        ids.clear();
    }
}

fn chave_sgdb() -> Option<String> {
    SGDB_CHAVE.read().ok().and_then(|g| g.clone())
}

#[derive(Debug, Clone)]
pub struct Pedido {
    pub chave: String,
    /// Nome legível do jogo, usado para busca no SteamGridDB quando configurado.
    pub nome: String,
    pub tipo: Tipo,
    pub steam: Option<u32>,
    /// Código na Microsoft Store, para quem não está na Steam.
    pub microsoft: Option<String>,
    /// Lugar da capa no GameTDB, para jogos de emulador: `switch/US/BLFGA`.
    pub console: Option<String>,
    pub propria: Option<PathBuf>,
    pub enderecos: Enderecos,
    /// Largura da capa na tela, em pixels. Guardar mais que isso na memória não melhora a imagem.
    pub largura: u32,
    /// Só as capas dos jogos da biblioteca ficam guardadas no disco. As da busca ficam só na memória.
    pub guardar: bool,
}

/// Limite do cache de capas no disco, em bytes.
pub const LIMITE_CACHE: u64 = 50 << 20;

/// Nomes de arquivo que este jogo pode ter na pasta de cache de capas.
pub fn nomes_no_cache(chave: &str, steam: Option<u32>, microsoft: Option<&str>, console: Option<&str>) -> Vec<String> {
    let mut nomes = Vec::new();
    if let Some(id) = steam {
        nomes.push(format!("{id}.jpg"));
        nomes.push(format!("{id}_fundo.jpg"));
        nomes.push(format!("{id}_logo.png"));
    }
    if let Some(codigo) = microsoft {
        nomes.push(format!("ms_{codigo}.jpg"));
        nomes.push(format!("ms_{codigo}_fundo.jpg"));
        nomes.push(format!("ms_{codigo}_logo.png"));
    }
    if let Some(lugar) = console {
        nomes.push(format!("gametdb_{}.jpg", lugar.replace('/', "_")));
    }
    if !chave.is_empty() {
        let limpa: String = chave.chars().filter(|c| c.is_ascii_alphanumeric()).take(48).collect();
        if !limpa.is_empty() {
            nomes.push(format!("sgdb_{limpa}.jpg"));
            nomes.push(format!("sgdb_{limpa}_fundo.jpg"));
            nomes.push(format!("sgdb_{limpa}_logo.png"));
        }
    }
    nomes
}

/// Apaga capas que não são de nenhum jogo da biblioteca e mantém o cache dentro do limite de espaço.
/// Nunca toca nas fotos de perfil (`perfil_*`).
pub fn limpar_cache(pasta: &Path, manter: &HashSet<String>, limite: u64) {
    let Ok(itens) = std::fs::read_dir(pasta) else { return };
    let mut ficam: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for item in itens.flatten() {
        let caminho = item.path();
        if !caminho.is_file() {
            continue;
        }
        let nome = item.file_name().to_string_lossy().into_owned();
        if nome.starts_with("perfil_") {
            continue;
        }
        if !manter.contains(&nome) {
            let _ = std::fs::remove_file(&caminho);
            continue;
        }
        let Ok(dados) = item.metadata() else { continue };
        let tamanho = dados.len();
        let quando = dados.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total += tamanho;
        ficam.push((caminho, tamanho, quando));
    }
    if total <= limite {
        return;
    }
    // Passando do limite, saem primeiro as capas usadas há mais tempo.
    ficam.sort_by_key(|(_, _, quando)| *quando);
    for (caminho, tamanho, _) in ficam {
        if total <= limite {
            break;
        }
        if std::fs::remove_file(&caminho).is_ok() {
            total = total.saturating_sub(tamanho);
        }
    }
}

pub fn pasta_cache() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join(crate::config::PASTA_DO_APP).join("capas")
}

/// Qual das imagens do jogo buscar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tipo {
    /// Em pé, para os cards.
    Capa,
    /// Em pé e pequena, para o fundo da tela de entrada.
    Mini,
    /// Larga, para o topo da tela.
    Fundo,
    /// Logo transparente em PNG, para destacar o jogo na tela inicial.
    Logo,
}

impl Tipo {
    fn nome(self) -> &'static str {
        match self {
            Self::Capa | Self::Mini => "library_600x900.jpg",
            Self::Fundo => "library_hero.jpg",
            Self::Logo => "logo.png",
        }
    }

    fn lados(self) -> (u32, u32) {
        match self {
            Self::Capa => (LARGURA, ALTURA),
            Self::Mini => (240, 360),
            Self::Fundo => (2048, 800),
            Self::Logo => (760, 220),
        }
    }
}

/// A Steam guarda as imagens dos jogos da pessoa em pastas que mudaram de formato com o tempo.
fn na_steam(steam: &[PathBuf], id: u32, nome: &str) -> Option<PathBuf> {
    let cache = steam.first()?.join("appcache/librarycache");
    let antigo = cache.join(format!("{id}_{nome}"));
    if antigo.is_file() {
        return Some(antigo);
    }
    let pasta = cache.join(id.to_string());
    let direto = pasta.join(nome);
    if direto.is_file() {
        return Some(direto);
    }
    std::fs::read_dir(pasta).ok()?.flatten().map(|i| i.path().join(nome)).find(|p| p.is_file())
}

const IMAGENS: &str = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps";
const API: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/";

/// Endereços das imagens de um jogo, relativos à pasta dele no servidor da Steam.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Enderecos {
    pub capa: Option<String>,
    pub fundo: Option<String>,
    pub larga: Option<String>,
    pub logo: Option<String>,
}

impl Enderecos {
    fn de(&self, tipo: Tipo) -> Option<&String> {
        match tipo {
            Tipo::Capa | Tipo::Mini => self.capa.as_ref(),
            Tipo::Fundo => self.fundo.as_ref(),
            Tipo::Logo => self.logo.as_ref(),
        }
    }
}

/// Endereço público da capa de um jogo da Steam, na maior resolução que a loja tem, para mostrar fora do app.
pub fn endereco_da_capa(id: u32, conhecidos: &Enderecos) -> String {
    let capa = conhecidos.capa.as_deref().unwrap_or(Tipo::Capa.nome());
    // As capas antigas, em PNG, só existem em um tamanho.
    let capa = if capa.ends_with(".jpg") { dobro(capa) } else { capa.to_string() };
    format!("{IMAGENS}/{id}/{capa}")
}

fn pedir(agente: &ureq::Agent, endereco: &str) -> Option<Vec<u8>> {
    let mut resposta = agente.get(endereco).call().ok()?;
    resposta.body_mut().with_config().limit(8 << 20).read_to_vec().ok()
}

/// Pergunta à loja da Steam onde estão as imagens. Jogos novos não usam mais o nome fixo.
fn perguntar(agente: &ureq::Agent, id: u32) -> Option<Enderecos> {
    let pedido = serde_json::json!({
        "ids": [{"appid": id}],
        "context": {"language": "english", "country_code": "US"},
        "data_request": {"include_assets": true},
    });
    let mut resposta = agente.get(API).query("input_json", pedido.to_string()).call().ok()?;
    let texto = resposta.body_mut().read_to_string().ok()?;
    let dados: serde_json::Value = serde_json::from_str(&texto).ok()?;
    let imagens = &dados["response"]["store_items"][0]["assets"];
    let campo = |nome: &str| imagens[nome].as_str().map(str::to_string);
    Some(Enderecos {
        capa: campo("library_capsule"),
        fundo: campo("library_hero"),
        larga: campo("header"),
        logo: campo("library_logo"),
    })
}

/// `capa.jpg` também existe com o dobro do tamanho, em `capa_2x.jpg`.
fn dobro(caminho: &str) -> String {
    match caminho.rsplit_once('.') {
        Some((nome, extensao)) => format!("{nome}_2x.{extensao}"),
        None => caminho.to_string(),
    }
}

/// Baixa a imagem. O segundo valor diz se é a capa larga da loja, usada quando não há capa em pé.
fn baixar(agente: &ureq::Agent, id: u32, tipo: Tipo, conhecidos: &Enderecos) -> Option<(Vec<u8>, bool)> {
    let tentar = |caminho: &str| {
        let endereco = |c: &str| format!("{IMAGENS}/{id}/{c}");
        match tipo {
            Tipo::Capa | Tipo::Fundo | Tipo::Logo => {
                pedir(agente, &endereco(&dobro(caminho))).or_else(|| pedir(agente, &endereco(caminho)))
            }
            Tipo::Mini => pedir(agente, &endereco(caminho)),
        }
    };
    if let Some(dados) = conhecidos.de(tipo).and_then(|c| tentar(c)).or_else(|| tentar(tipo.nome())) {
        return Some((dados, false));
    }
    let achados = perguntar(agente, id).unwrap_or_default();
    if let Some(dados) = achados.de(tipo).and_then(|c| tentar(c)) {
        return Some((dados, false));
    }
    if matches!(tipo, Tipo::Fundo | Tipo::Logo) {
        return None;
    }
    let larga = achados.larga.or(conhecidos.larga.clone()).unwrap_or_else(|| "header.jpg".into());
    pedir(agente, &format!("{IMAGENS}/{id}/{larga}")).map(|d| (d, true))
}

const LOJA_MICROSOFT: &str = "https://displaycatalog.mp.microsoft.com/v7.0/products";

/// Imagem do jogo na Microsoft Store: o pôster em pé, ou a arte larga para o fundo.
fn baixar_da_microsoft(agente: &ureq::Agent, codigo: &str, tipo: Tipo) -> Option<Vec<u8>> {
    let (endereco, larga) = imagem_da_microsoft(&ficha_da_microsoft(agente, codigo)?, tipo)?;
    if tipo == Tipo::Logo {
        return pedir(agente, &format!("{endereco}?w=760&h=240&format=png"));
    }
    let (largura, altura) = if larga { (1920, 1080) } else { (600, 900) };
    pedir(agente, &format!("{endereco}?w={largura}&h={altura}&q=92"))
}

fn ficha_da_microsoft(agente: &ureq::Agent, codigo: &str) -> Option<serde_json::Value> {
    let pedido = agente.get(LOJA_MICROSOFT).query("bigIds", codigo).query("market", "US").query("languages", "en-us");
    let texto = pedido.call().ok()?.body_mut().with_config().limit(4 << 20).read_to_string().ok()?;
    serde_json::from_str(&texto).ok()
}

/// Descobre na internet o endereço público da capa de um jogo que não está no catálogo embutido.
pub fn procurar_endereco(agente: &ureq::Agent, steam: Option<u32>, microsoft: Option<&str>) -> Option<String> {
    if let Some(id) = steam {
        let achados = perguntar(agente, id)?;
        // Sem capa em pé, a imagem larga da loja.
        return match (&achados.capa, &achados.larga) {
            (None, Some(larga)) => Some(format!("{IMAGENS}/{id}/{larga}")),
            _ => Some(endereco_da_capa(id, &achados)),
        };
    }
    capa_quadrada_da_microsoft(&ficha_da_microsoft(agente, microsoft?)?)
}

/// A capa quadrada, que cabe inteira no Discord. Sem ela, o pôster.
pub fn capa_quadrada_da_microsoft(dados: &serde_json::Value) -> Option<String> {
    let endereco = escolher_da_microsoft(dados, &["BoxArt", "Poster"])?;
    Some(format!("{endereco}?w=1024&h=1024&q=90"))
}

/// Escolhe a imagem na resposta da loja. Só aceita o servidor de imagens dela.
pub fn imagem_da_microsoft(dados: &serde_json::Value, tipo: Tipo) -> Option<(String, bool)> {
    let usos: &[&str] = match tipo {
        Tipo::Fundo => &["SuperHeroArt", "TitledHeroArt"],
        Tipo::Logo => &["Logo"],
        Tipo::Capa | Tipo::Mini => &["Poster"],
    };
    escolher_da_microsoft(dados, usos).map(|endereco| (endereco, tipo == Tipo::Fundo))
}

fn escolher_da_microsoft(dados: &serde_json::Value, usos: &[&str]) -> Option<String> {
    let imagens = dados["Products"][0]["LocalizedProperties"][0]["Images"].as_array()?;
    let achada = usos.iter().find_map(|uso| imagens.iter().find(|i| i["ImagePurpose"] == *uso))?;
    let caminho = achada["Uri"].as_str()?.trim_start_matches("https:");
    caminho.starts_with("//store-images.s-microsoft.com/").then(|| format!("https:{caminho}"))
}

const GAMETDB: &str = "https://art.gametdb.com";

/// Endereços de uma capa do GameTDB, do melhor para o pior. Nem toda região tem a sua, então as outras vêm depois.
pub fn enderecos_no_gametdb(lugar: &str, tamanhos: &[&str]) -> Vec<String> {
    let partes: Vec<&str> = lugar.split('/').collect();
    let [console, lingua, codigo] = partes[..] else { return Vec::new() };
    let outras = ["US", "EN", "JA"].into_iter().filter(|l| *l != lingua);
    if console == "wii" {
        return std::iter::once(lingua)
            .chain(outras)
            .map(|l| format!("{GAMETDB}/wii/cover/{l}/{codigo}.png"))
            .collect();
    }
    std::iter::once(lingua)
        .chain(outras)
        .flat_map(|l| tamanhos.iter().map(move |t| format!("{GAMETDB}/{console}/{t}/{l}/{codigo}.jpg")))
        .collect()
}

/// O endereço da capa do console que existe, na maior resolução, para mostrar fora do app.
pub fn procurar_no_gametdb(agente: &ureq::Agent, lugar: &str) -> Option<String> {
    enderecos_no_gametdb(lugar, &["coverHQ", "coverM"]).into_iter().find(|e| agente.head(e).call().is_ok())
}

pub fn agente() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).tls_config(tls).build().into()
}

fn abrir(arquivo: &Path, tipo: Tipo) -> Option<RgbaImage> {
    preparar(&std::fs::read(arquivo).ok()?, tipo)
}

/// Remove bordas totalmente transparentes de uma logo PNG para ela alinhar certinho à esquerda.
pub fn recortar_transparente(imagem: &RgbaImage) -> RgbaImage {
    let (w, h) = imagem.dimensions();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);
    for (x, y, p) in imagem.enumerate_pixels() {
        if p.0[3] > 8 {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if min_x > max_x || min_y > max_y {
        return imagem.clone();
    }
    let x0 = min_x.saturating_sub(2);
    let y0 = min_y.saturating_sub(2);
    let x1 = (max_x + 3).min(w);
    let y1 = (max_y + 3).min(h);
    image::imageops::crop_imm(imagem, x0, y0, x1 - x0, y1 - y0).to_image()
}

/// Reduz e corta no centro para caber no lugar onde a imagem aparece.
/// Para `Tipo::Fundo` e `Tipo::Logo`, mantém a proporção original até o teto em alta definição.
fn preparar(dados: &[u8], tipo: Tipo) -> Option<RgbaImage> {
    let imagem = image::load_from_memory(dados).ok()?;
    let (largura, altura) = tipo.lados();
    if tipo == Tipo::Logo {
        let limpa = recortar_transparente(&imagem.to_rgba8());
        if limpa.width() <= largura && limpa.height() <= altura {
            return Some(limpa);
        }
        return Some(image::DynamicImage::ImageRgba8(limpa).resize(largura, altura, FilterType::CatmullRom).to_rgba8());
    }
    if tipo == Tipo::Fundo {
        if imagem.width() <= largura && imagem.height() <= altura {
            return Some(imagem.to_rgba8());
        }
        return Some(imagem.resize(largura, altura, FilterType::CatmullRom).to_rgba8());
    }
    Some(imagem.resize_to_fill(largura, altura, FilterType::CatmullRom).to_rgba8())
}

/// Capa em pé feita com a imagem larga da loja: ela inteira no meio, sobre ela mesma desfocada.
fn montar_em_pe(dados: &[u8]) -> Option<RgbaImage> {
    let larga = image::load_from_memory(dados).ok()?;
    let pequena = larga.resize_to_fill(LARGURA / 8, ALTURA / 8, FilterType::Triangle).to_rgba8();
    let mut capa =
        image::imageops::resize(&image::imageops::blur(&pequena, 3.0), LARGURA, ALTURA, FilterType::CatmullRom);
    capa.pixels_mut().for_each(|p| p.0[..3].iter_mut().for_each(|c| *c = (u16::from(*c) * 3 / 5) as u8));
    let frente = larga.resize(LARGURA, ALTURA, FilterType::Triangle).to_rgba8();
    image::imageops::overlay(&mut capa, &frente, 0, i64::from((ALTURA - frente.height()) / 2));
    Some(capa)
}

/// Versão pequena, desfocada e em tons de cinza da capa, para servir de fundo quando não há imagem larga.
pub fn desfocar(capa: &RgbaImage) -> RgbaImage {
    let mut pequena = image::imageops::resize(capa, 64, 96, FilterType::Triangle);
    for p in pequena.pixels_mut() {
        let [luz] = p.to_luma().0;
        p.0[..3].fill(luz);
    }
    let meio = image::imageops::crop_imm(&pequena, 0, 30, 64, 24).to_image();
    image::imageops::blur(&image::imageops::resize(&meio, 256, 96, FilterType::CatmullRom), 7.0)
}

/// A imagem do tamanho em que ela aparece.
pub fn buscar(pedido: &Pedido, steam: &[PathBuf], agente: Option<&ureq::Agent>) -> Option<RgbaImage> {
    let imagem = achar(pedido, steam, agente)?;
    if pedido.tipo != Tipo::Capa || pedido.largura >= imagem.width() {
        return Some(imagem);
    }
    let altura = pedido.largura * imagem.height() / imagem.width();
    Some(image::imageops::resize(&imagem, pedido.largura, altura, FilterType::CatmullRom))
}

fn achar(pedido: &Pedido, steam: &[PathBuf], agente: Option<&ureq::Agent>) -> Option<RgbaImage> {
    let tipo = pedido.tipo;
    if let Some(propria) = &pedido.propria {
        let imagem = abrir(propria, Tipo::Capa);
        match tipo {
            Tipo::Capa if imagem.is_some() => return imagem,
            // Uma capa escolhida pela pessoa também dá o tom do fundo.
            Tipo::Fundo if imagem.is_some() => return None,
            _ => {}
        }
    }
    pedido
        .steam
        .and_then(|id| buscar_na_steam(pedido, id, steam, agente))
        .or_else(|| buscar_na_microsoft(pedido.microsoft.as_deref()?, tipo, pedido.guardar, agente))
        .or_else(|| buscar_no_gametdb(pedido.console.as_deref()?, tipo, pedido.guardar, agente))
        .or_else(|| buscar_no_sgdb(pedido, agente))
}

/// Guarda a imagem já reduzida, que abre bem mais rápido que a da loja.
/// Logos usam PNG para preservar o fundo transparente.
fn guardar(arquivo: &Path, imagem: &RgbaImage, tipo: Tipo) {
    let mut dados = Vec::new();
    let feito = if tipo == Tipo::Logo {
        let mut cursor = std::io::Cursor::new(&mut dados);
        image::DynamicImage::ImageRgba8(imagem.clone()).write_to(&mut cursor, image::ImageFormat::Png)
    } else {
        let sem_fundo = image::DynamicImage::ImageRgba8(imagem.clone()).to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut dados, 92).encode_image(&sem_fundo)
    };
    if feito.is_ok() && std::fs::create_dir_all(pasta_cache()).is_ok() {
        let _ = std::fs::write(arquivo, dados);
    }
}

/// Abre uma imagem guardada. Fundos antigos reduzidos a 480px são trocados pela versão em alta definição
/// quando houver internet; capas antigas são ajustadas na primeira vez.
fn abrir_guardada(arquivo: &Path, tipo: Tipo, pode_guardar: bool, pode_baixar: bool) -> Option<RgbaImage> {
    let imagem = image::load_from_memory(&std::fs::read(arquivo).ok()?).ok()?;
    let (largura, altura) = tipo.lados();
    if tipo == Tipo::Logo {
        let rgba = imagem.to_rgba8();
        if rgba.width() <= largura && rgba.height() <= altura {
            return Some(rgba);
        }
        let reduzida = image::DynamicImage::ImageRgba8(rgba).resize(largura, altura, FilterType::CatmullRom).to_rgba8();
        if pode_guardar {
            guardar(arquivo, &reduzida, tipo);
        }
        return Some(reduzida);
    }
    if tipo == Tipo::Fundo {
        if pode_baixar && imagem.height() <= 480 {
            return None;
        }
        if imagem.width() <= largura && imagem.height() <= altura {
            return Some(imagem.to_rgba8());
        }
        let reduzida = imagem.resize(largura, altura, FilterType::CatmullRom).to_rgba8();
        if pode_guardar {
            guardar(arquivo, &reduzida, tipo);
        }
        return Some(reduzida);
    }
    if (imagem.width(), imagem.height()) == (largura, altura) {
        return Some(imagem.to_rgba8());
    }
    if pode_baixar && tipo == Tipo::Capa && imagem.width() < largura {
        return None;
    }
    let imagem = imagem.resize_to_fill(largura, altura, FilterType::CatmullRom).to_rgba8();
    if pode_guardar {
        guardar(arquivo, &imagem, tipo);
    }
    Some(imagem)
}

fn buscar_na_microsoft(codigo: &str, tipo: Tipo, pode_guardar: bool, agente: Option<&ureq::Agent>) -> Option<RgbaImage> {
    let guardada = pasta_cache().join(match tipo {
        Tipo::Fundo => format!("ms_{codigo}_fundo.jpg"),
        Tipo::Logo => format!("ms_{codigo}_logo.png"),
        Tipo::Capa | Tipo::Mini => format!("ms_{codigo}.jpg"),
    });
    if let Some(imagem) = abrir_guardada(&guardada, tipo, pode_guardar, agente.is_some()) {
        return Some(imagem);
    }
    let dados = baixar_da_microsoft(agente?, codigo, tipo)?;
    let imagem = preparar(&dados, tipo)?;
    if pode_guardar {
        guardar(&guardada, &imagem, tipo);
    }
    Some(imagem)
}

/// Só tem capas em pé. O fundo é feito com a própria capa.
fn buscar_no_gametdb(lugar: &str, tipo: Tipo, pode_guardar: bool, agente: Option<&ureq::Agent>) -> Option<RgbaImage> {
    if matches!(tipo, Tipo::Fundo | Tipo::Logo) {
        return None;
    }
    let guardada = pasta_cache().join(format!("gametdb_{}.jpg", lugar.replace('/', "_")));
    if let Some(imagem) = abrir_guardada(&guardada, tipo, pode_guardar, agente.is_some()) {
        return Some(imagem);
    }
    let agente = agente?;
    let dados = enderecos_no_gametdb(lugar, &["coverHQ", "coverM"]).iter().find_map(|e| pedir(agente, e))?;
    let imagem = preparar(&dados, tipo)?;
    if pode_guardar {
        guardar(&guardada, &imagem, tipo);
    }
    Some(imagem)
}

fn buscar_na_steam(pedido: &Pedido, id: u32, steam: &[PathBuf], agente: Option<&ureq::Agent>) -> Option<RgbaImage> {
    let tipo = pedido.tipo;
    let pode_guardar = pedido.guardar;
    let guardada = pasta_cache().join(match tipo {
        Tipo::Capa => format!("{id}.jpg"),
        Tipo::Mini => format!("{id}_mini.jpg"),
        Tipo::Fundo => format!("{id}_fundo.jpg"),
        Tipo::Logo => format!("{id}_logo.png"),
    });
    let grande = || (tipo == Tipo::Mini).then(|| abrir(&pasta_cache().join(format!("{id}.jpg")), tipo)).flatten();
    if let Some(imagem) = abrir_guardada(&guardada, tipo, pode_guardar, agente.is_some())
        .or_else(grande)
        .or_else(|| abrir(&na_steam(steam, id, tipo.nome())?, tipo))
    {
        return Some(imagem);
    }
    let (dados, larga) = baixar(agente?, id, tipo, &pedido.enderecos)?;
    if larga {
        return montar_em_pe(&dados);
    }
    let imagem = preparar(&dados, tipo)?;
    if pode_guardar {
        guardar(&guardada, &imagem, tipo);
    }
    Some(imagem)
}

const SGDB_API: &str = "https://www.steamgriddb.com/api/v2";

/// Codifica o nome do jogo para uso na rota `/search/autocomplete/{termo}` do SteamGridDB.
pub fn codificar_url_sgdb(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    for b in texto.trim().bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn pedir_sgdb_json(agente: &ureq::Agent, chave_api: &str, rota: &str) -> Option<serde_json::Value> {
    let mut resp = agente
        .get(&format!("{SGDB_API}{rota}"))
        .header("Authorization", &format!("Bearer {chave_api}"))
        .call()
        .ok()?;
    let texto = resp.body_mut().with_config().limit(2 << 20).read_to_string().ok()?;
    let json: serde_json::Value = serde_json::from_str(&texto).ok()?;
    json["success"].as_bool().filter(|&ok| ok)?;
    Some(json)
}

fn id_no_sgdb(agente: &ureq::Agent, chave_api: &str, pedido: &Pedido) -> Option<u64> {
    if let Ok(mapa) = SGDB_IDS.lock()
        && let Some(&cached) = mapa.get(&pedido.chave)
    {
        return cached;
    }
    let achado = pedido
        .steam
        .and_then(|sid| pedir_sgdb_json(agente, chave_api, &format!("/games/steam/{sid}"))?["data"]["id"].as_u64())
        .or_else(|| {
            if pedido.nome.trim().is_empty() {
                return None;
            }
            let termo = codificar_url_sgdb(&pedido.nome);
            pedir_sgdb_json(agente, chave_api, &format!("/search/autocomplete/{termo}"))?["data"][0]["id"].as_u64()
        });
    if let Ok(mut mapa) = SGDB_IDS.lock() {
        mapa.insert(pedido.chave.clone(), achado);
    }
    achado
}

/// Busca opcional no SteamGridDB para capas, fundos largos e logos PNG de emuladores e jogos fora da Steam.
fn buscar_no_sgdb(pedido: &Pedido, agente: Option<&ureq::Agent>) -> Option<RgbaImage> {
    let tipo = pedido.tipo;
    let limpa: String = pedido.chave.chars().filter(|c| c.is_ascii_alphanumeric()).take(48).collect();
    if limpa.is_empty() {
        return None;
    }
    let guardada = pasta_cache().join(match tipo {
        Tipo::Fundo => format!("sgdb_{limpa}_fundo.jpg"),
        Tipo::Logo => format!("sgdb_{limpa}_logo.png"),
        Tipo::Capa | Tipo::Mini => format!("sgdb_{limpa}.jpg"),
    });
    if let Some(imagem) = abrir_guardada(&guardada, tipo, pedido.guardar, agente.is_some()) {
        return Some(imagem);
    }
    let (agente, chave_api) = (agente?, chave_sgdb()?);
    let gid = id_no_sgdb(agente, &chave_api, pedido)?;
    let rota = match tipo {
        Tipo::Capa | Tipo::Mini => format!("/grids/game/{gid}?dimensions=600x900&limit=1"),
        Tipo::Fundo => format!("/heroes/game/{gid}?limit=1"),
        Tipo::Logo => format!("/logos/game/{gid}?limit=1"),
    };
    let json = pedir_sgdb_json(agente, &chave_api, &rota)?;
    let url = json["data"][0]["url"].as_str()?;
    // Só aceita o domínio oficial de imagens do SteamGridDB.
    if !url.starts_with("https://cdn2.steamgriddb.com/") && !url.starts_with("https://cdn.steamgriddb.com/") {
        return None;
    }
    let dados = pedir(agente, url)?;
    let imagem = preparar(&dados, tipo)?;
    if pedido.guardar {
        guardar(&guardada, &imagem, tipo);
    }
    Some(imagem)
}
