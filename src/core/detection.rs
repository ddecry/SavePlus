//! Acha os jogos instalados: Steam, Epic, GOG, programas do Windows e pastas da pessoa.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use chrono::{DateTime, Local, NaiveDateTime};
use sha1::{Digest, Sha1};

use crate::database::{Base, Entrada};
use crate::launcher::{Jeito, endereco_da_epic};
use crate::processes;

#[derive(Debug, Clone, PartialEq)]
pub struct Instalado {
    pub nome: String,
    pub steam: Option<u32>,
    pub pasta: PathBuf,
    /// `None` é uma pasta que sobrou de um jogo desinstalado.
    pub loja: Option<&'static str>,
    /// Como a loja abre o jogo, quando ela diz.
    pub abrir: Option<Jeito>,
}

/// Os jogos com o save em dia na nuvem da Steam. `principal` é a pasta da Steam.
///
/// Ela anota os arquivos de cada um em `userdata/<conta>/<jogo>/remotecache.vdf`, mas a anotação continua lá depois que a
/// pessoa desliga a nuvem. Por isso, a conta também precisa dizer que o jogo está sincronizado. Com mais de uma conta, não
/// dá para saber de qual é o save, então vale a resposta de todas que têm o jogo.
pub fn na_nuvem_da_steam(principal: &Path) -> HashSet<u32> {
    let itens = |p: PathBuf| std::fs::read_dir(p).into_iter().flatten().flatten().map(|i| i.path());
    let (mut em_dia, mut fora) = (HashSet::new(), HashSet::new());
    for conta in itens(principal.join("userdata")) {
        let ler = |arquivo: &str| std::fs::read(conta.join(arquivo)).map(|d| String::from_utf8_lossy(&d).into_owned());
        // Sem o arquivo, vale o padrão da Steam, que é ligada. Se ele existe e não dá para ler, não há como saber.
        let (tudo, alguns) = match ler("7/remote/sharedconfig.vdf") {
            Ok(texto) => nuvem_desligada(&texto),
            Err(e) => (e.kind() != std::io::ErrorKind::NotFound, Vec::new()),
        };
        fora.extend(alguns);
        let sincronizados = sincronizados(&ler("config/localconfig.vdf").unwrap_or_default());
        for pasta in itens(conta.clone()).filter(|p| p.join("remotecache.vdf").is_file()) {
            let Some(id) = pasta.file_name().and_then(|n| n.to_str()?.parse().ok()) else { continue };
            if tudo || !sincronizados.contains(&id) {
                fora.insert(id)
            } else {
                em_dia.insert(id)
            };
        }
    }
    &em_dia - &fora
}

/// As contas da Steam neste computador, no formato de 64 bits que vários jogos usam no nome da pasta do save.
pub fn contas_steam(principal: &Path) -> HashSet<u64> {
    const BASE_64: u64 = 76_561_197_960_265_728;
    std::fs::read_dir(principal.join("userdata"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|c| c.file_name().to_str()?.parse::<u64>().ok())
        .map(|id| BASE_64 + id)
        .collect()
}

/// Se o caminho fica dentro da pasta `userdata` da própria Steam.
pub fn dentro_da_steam(principal: &Path, caminho: &Path) -> bool {
    crate::paths::depois_de(caminho, &principal.join("userdata")).is_some()
}

/// Sinais claros de que o save vem de uma cópia instalada por fora da Steam (OnlineFix, Epic, Microsoft Store ou conta genérica).
pub fn save_de_fora_da_steam(saves: &[PathBuf], contas: &HashSet<u64>) -> bool {
    // Conta padrão usada por várias cópias de fora da Steam (RUNE/Goldberg).
    const CONTA_GENERICA: u64 = 76_561_197_960_271_872;
    saves.iter().any(|caminho| {
        let partes: Vec<String> = caminho
            .components()
            .filter_map(|c| c.as_os_str().to_str().map(str::to_lowercase))
            .collect();
        let onlinefix = partes.iter().any(|p| p == "onlinefix");
        let epic = partes.iter().any(|p| p == "epic" || p == "savedataepic");
        let microsoft = partes.iter().any(|p| p == "packages") && partes.iter().any(|p| p == "wgs");
        let conta_estranha = partes.iter().any(|p| {
            let texto = p.strip_prefix("user_").unwrap_or(p);
            let parece_steam64 = texto.len() == 17 && texto.starts_with("7656119") && texto.bytes().all(|b| b.is_ascii_digit());
            parece_steam64
                && texto.parse::<u64>().is_ok_and(|id| id == CONTA_GENERICA || (!contas.is_empty() && !contas.contains(&id)))
        });
        onlinefix || epic || microsoft || conta_estranha
    })
}

/// Se o save está dentro de `userdata/<conta>/<jogo>/remote` da própria Steam, com nuvem ligada nessa conta e arquivos iguais no `remotecache.vdf`.
pub fn no_userdata_da_steam(principal: &Path, jogo: u32, saves: &[PathBuf], arquivos: &[PathBuf]) -> bool {
    if arquivos.is_empty() {
        return false;
    }
    let userdata = principal.join("userdata");
    saves.iter().any(|save| {
        let Some(resto) = crate::paths::depois_de(save, &userdata) else { return false };
        let [conta, id, remote, ..] = resto.as_slice() else {
            return false;
        };
        if id.parse::<u32>().ok() != Some(jogo) || !remote.eq_ignore_ascii_case("remote") {
            return false;
        }
        let pasta_conta = userdata.join(conta);
        let desligada = match std::fs::read(pasta_conta.join("7/remote/sharedconfig.vdf")) {
            Ok(d) => {
                let (tudo, alguns) = nuvem_desligada(&String::from_utf8_lossy(&d));
                tudo || alguns.contains(&jogo)
            }
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        if desligada {
            return false;
        }
        let anotacao = pasta_conta.join(jogo.to_string()).join("remotecache.vdf");
        let enviados = std::fs::read(anotacao).map(|d| enviados(&String::from_utf8_lossy(&d))).unwrap_or_default();
        !enviados.is_empty() && cobre(&enviados, arquivos)
    })
}

/// Se os arquivos do save são os mesmos que a Steam enviou, comparando tamanho e SHA-1 com o `remotecache.vdf`.
///
/// O jogo pode ter sido sincronizado por outra conta, ou por outra instalação, e o save daqui ser diferente. Um arquivo que
/// a Steam conhece e não bate já basta para dizer que não. Os que ela nunca enviou, como opções, podem ser poucos.
pub fn iguais_na_steam(principal: &Path, jogo: u32, arquivos: &[PathBuf]) -> bool {
    let contas = std::fs::read_dir(principal.join("userdata")).into_iter().flatten().flatten();
    contas.map(|c| c.path().join(jogo.to_string()).join("remotecache.vdf")).any(|anotacao| {
        let enviados = std::fs::read(anotacao).map(|d| enviados(&String::from_utf8_lossy(&d))).unwrap_or_default();
        !enviados.is_empty() && cobre(&enviados, arquivos)
    })
}

/// Tamanho e SHA-1 de um arquivo que a Steam enviou.
type Enviado = (u64, String);

fn cobre(enviados: &HashMap<String, Vec<Enviado>>, arquivos: &[PathBuf]) -> bool {
    let (mut quantos, mut bytes, mut de_fora, mut bytes_de_fora) = (0u64, 0u64, 0u64, 0u64);
    for arquivo in arquivos {
        let (Some(nome), Ok(dados)) = (arquivo.file_name(), arquivo.metadata()) else { return false };
        let tamanho = dados.len();
        quantos += 1;
        bytes += tamanho;
        match enviados.get(&nome.to_string_lossy().to_lowercase()) {
            Some(la) => {
                let mut do_tamanho = la.iter().filter(|(t, _)| *t == tamanho).peekable();
                if do_tamanho.peek().is_none() {
                    return false;
                }
                let Some(sha) = sha1_de(arquivo, &dados) else { return false };
                if !do_tamanho.any(|(_, s)| *s == sha) {
                    return false;
                }
            }
            None => {
                de_fora += 1;
                bytes_de_fora += tamanho;
            }
        }
    }
    quantos > de_fora && de_fora * 10 <= quantos && bytes_de_fora * 10 <= bytes
}

/// O que está na nuvem, pelo nome do arquivo: `syncstate` 1 é enviado, e `persiststate` 0 é que não foi apagado.
fn enviados(texto: &str) -> HashMap<String, Vec<Enviado>> {
    let mut arquivos: HashMap<String, HashMap<String, String>> = HashMap::new();
    valores_do_vdf(texto, |lugar, chave, valor| {
        if let [_, arquivo] = lugar {
            arquivos.entry(arquivo.clone()).or_default().insert(chave.into(), valor.to_lowercase());
        }
    });
    let mut por_nome: HashMap<String, Vec<Enviado>> = HashMap::new();
    for (caminho, dados) in arquivos {
        let valor = |c: &str| dados.get(c).map(String::as_str);
        if valor("syncstate") == Some("1")
            && valor("persiststate").is_none_or(|p| p == "0")
            && let (Some(Ok(tamanho)), Some(sha)) = (valor("size").map(str::parse), valor("sha"))
        {
            let nome = caminho.rsplit(['/', '\\', '%']).next().unwrap_or(&caminho);
            por_nome.entry(nome.to_string()).or_default().push((tamanho, sha.to_string()));
        }
    }
    por_nome
}

/// O SHA-1 do arquivo. Só lê de novo quando ele muda, porque a biblioteca passa por aqui a cada busca.
fn sha1_de(arquivo: &Path, dados: &std::fs::Metadata) -> Option<String> {
    static LIDOS: Mutex<BTreeMap<PathBuf, (u64, SystemTime, String)>> = Mutex::new(BTreeMap::new());
    let (tamanho, mudou) = (dados.len(), dados.modified().ok()?);
    let lidos = || LIDOS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, _, sha)) = lidos().get(arquivo).filter(|(t, m, _)| (*t, *m) == (tamanho, mudou)) {
        return Some(sha.clone());
    }
    let mut conta = Sha1::new();
    std::io::copy(&mut std::fs::File::open(arquivo).ok()?, &mut conta).ok()?;
    let sha: String = conta.finalize().iter().map(|b| format!("{b:02x}")).collect();
    lidos().insert(arquivo.to_path_buf(), (tamanho, mudou, sha.clone()));
    Some(sha)
}

/// Os jogos que a Steam deixou iguais aqui e na nuvem: `last_sync_state` em `Steam/Apps/<id>/cloud`.
fn sincronizados(texto: &str) -> HashSet<u32> {
    let mut jogos = HashSet::new();
    valores_do_vdf(texto, |lugar, chave, valor| {
        if let [.., apps, id, cloud] = lugar
            && (apps.as_str(), cloud.as_str(), chave, valor) == ("apps", "cloud", "last_sync_state", "synchronized")
        {
            jogos.extend(id.parse::<u32>());
        }
    });
    jogos
}

/// Se a nuvem está desligada na conta inteira, e em quais jogos: `CloudEnabled` em `Steam` e em `Steam/Apps/<id>`.
fn nuvem_desligada(texto: &str) -> (bool, Vec<u32>) {
    let (mut todos, mut alguns) = (false, Vec::new());
    valores_do_vdf(texto, |lugar, chave, valor| {
        if chave != "cloudenabled" || valor != "0" {
            return;
        }
        match lugar {
            [.., steam] if steam == "steam" => todos = true,
            [.., steam, apps, id] if steam == "steam" && apps == "apps" => alguns.extend(id.parse::<u32>()),
            _ => {}
        }
    });
    (todos, alguns)
}

/// Passa por cada valor de um arquivo da Steam, com os nomes dos blocos em volta em minúsculas.
fn valores_do_vdf(texto: &str, mut cada: impl FnMut(&[String], &str, &str)) {
    let mut lugar: Vec<String> = Vec::new();
    let mut nome = String::new();
    for linha in texto.lines().map(str::trim) {
        match linha {
            "{" => lugar.push(std::mem::take(&mut nome)),
            "}" => {
                lugar.pop();
            }
            _ => match pares_vdf(linha).pop() {
                Some((chave, valor)) => cada(&lugar, &chave, &valor),
                None => nome = linha.trim_matches('"').to_lowercase(),
            },
        }
    }
}

/// O GOG só sincroniza com o Galaxy, e muita gente usa os jogos sem ele. `dados` é a pasta `ProgramData`.
pub fn tem_o_galaxy(dados: &Path) -> bool {
    dados.join("GOG.com/Galaxy/storage").is_dir()
}

/// Lê pares `"chave" "valor"` dos arquivos da Steam. A estrutura aninhada não importa aqui.
fn pares_vdf(texto: &str) -> Vec<(String, String)> {
    texto
        .lines()
        .filter_map(|linha| {
            let mut campos = Vec::new();
            let mut atual: Option<String> = None;
            let mut letras = linha.chars();
            while let Some(c) = letras.next() {
                match (&mut atual, c) {
                    (Some(s), '\\') => s.extend(letras.next()),
                    (Some(_), '"') => campos.extend(atual.take()),
                    (Some(s), c) => s.push(c),
                    (None, '"') => atual = Some(String::new()),
                    _ => {}
                }
            }
            let mut campos = campos.into_iter();
            Some((campos.next()?.to_lowercase(), campos.next()?))
        })
        .collect()
}

pub fn pastas_steam() -> Vec<PathBuf> {
    let mut candidatas: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        for (raiz, chave, valor) in [
            (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"),
        ] {
            if let Ok(p) = RegKey::predef(raiz).open_subkey(chave).and_then(|k| k.get_value::<String, _>(valor)) {
                candidatas.push(p.into());
            }
        }
        candidatas.push(r"C:\Program Files (x86)\Steam".into());
    }
    #[cfg(not(windows))]
    if let Some(home) = dirs::home_dir() {
        candidatas.push(home.join("Library/Application Support/Steam"));
        candidatas.push(home.join(".local/share/Steam"));
        candidatas.push(home.join(".steam/steam"));
    }
    candidatas.into_iter().find(|p| p.join("steamapps").is_dir()).map(|p| com_bibliotecas(&p)).unwrap_or_default()
}

/// A pasta principal da Steam seguida das bibliotecas em outros discos.
pub fn com_bibliotecas(principal: &Path) -> Vec<PathBuf> {
    // Refaz o caminho para trocar as barras `/` que a Steam grava no registro.
    let principal: PathBuf = principal.components().collect();
    let mut todas = vec![principal.clone()];
    if let Ok(texto) = std::fs::read_to_string(principal.join("steamapps/libraryfolders.vdf")) {
        for (chave, valor) in pares_vdf(&texto) {
            if chave == "path" {
                let p: PathBuf = Path::new(&valor).components().collect();
                let repetida = todas.iter().any(|t| crate::paths::depois_de(t, &p).is_some_and(|r| r.is_empty()));
                if p.is_dir() && !repetida {
                    todas.push(p);
                }
            }
        }
    }
    todas
}

/// Quanto tempo a Steam diz que um jogo ficou aberto, e quando foi a última vez.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tempo {
    pub segundos: u64,
    pub ultima: Option<NaiveDateTime>,
}

/// Tempo de jogo que a Steam já guarda neste computador. `principal` é a pasta dela.
pub fn tempo_na_steam(principal: &Path) -> HashMap<u32, Tempo> {
    let mut tempos: HashMap<u32, Tempo> = HashMap::new();
    let contas = std::fs::read_dir(principal.join("userdata")).into_iter().flatten().flatten();
    for texto in contas.filter_map(|c| std::fs::read_to_string(c.path().join("config/localconfig.vdf")).ok()) {
        for (id, tempo) in tempo_no_vdf(&texto) {
            // Com mais de uma conta no computador, vale a que jogou mais.
            let atual = tempos.entry(id).or_default();
            if tempo.segundos > atual.segundos || atual.ultima.is_none() {
                *atual = tempo;
            }
        }
    }
    tempos
}

/// Os números ficam em `.../Steam/apps/<id>`, com `Playtime` em minutos e `LastPlayed` em segundos desde 1970.
fn tempo_no_vdf(texto: &str) -> HashMap<u32, Tempo> {
    let mut tempos: HashMap<u32, Tempo> = HashMap::new();
    valores_do_vdf(texto, |lugar, chave, valor| {
        let [.., steam, apps, id] = lugar else { return };
        let (Ok(id), Ok(n)) = (id.parse(), valor.parse::<i64>()) else { return };
        if steam != "steam" || apps != "apps" || n <= 0 {
            return;
        }
        match chave {
            "playtime" => tempos.entry(id).or_default().segundos = n as u64 * 60,
            "lastplayed" => {
                let quando = DateTime::from_timestamp(n, 0).map(|d| d.with_timezone(&Local).naive_local());
                tempos.entry(id).or_default().ultima = quando;
            }
            _ => {}
        }
    });
    tempos
}

/// Pastas que a Steam deixou para trás ao desinstalar. Alguns jogos guardam o save ali dentro.
pub fn sobras_da_steam(bibliotecas: &[PathBuf], instalados: &[Instalado], base: &Base) -> Vec<Instalado> {
    let pastas = bibliotecas.iter().filter_map(|b| std::fs::read_dir(b.join("steamapps/common")).ok());
    pastas
        .flat_map(|itens| itens.flatten())
        .map(|item| item.path())
        .filter(|p| !instalados.iter().any(|i| i.pasta == *p))
        .filter_map(|pasta| {
            let e = base.por_pasta(&pasta.file_name()?.to_string_lossy())?;
            Some(Instalado { nome: e.nome.to_string(), steam: e.steam, pasta, loja: None, abrir: None })
        })
        .collect()
}

pub fn steam(bibliotecas: &[PathBuf]) -> Vec<Instalado> {
    let mut jogos = Vec::new();
    for biblioteca in bibliotecas {
        let apps = biblioteca.join("steamapps");
        let Ok(itens) = std::fs::read_dir(&apps) else { continue };
        for item in itens.flatten() {
            let nome = item.file_name().to_string_lossy().into_owned();
            if !(nome.starts_with("appmanifest_") && nome.ends_with(".acf")) {
                continue;
            }
            let Ok(texto) = std::fs::read_to_string(item.path()) else { continue };
            let pares = pares_vdf(&texto);
            let valor = |c: &str| pares.iter().find(|(k, _)| k == c).map(|(_, v)| v.clone());
            let (Some(id), Some(nome), Some(dir)) =
                (valor("appid").and_then(|v| v.parse().ok()), valor("name"), valor("installdir"))
            else {
                continue;
            };
            let ferramenta = nome.starts_with("Proton ")
                || nome.starts_with("Steam Linux Runtime")
                || nome.starts_with("Steamworks Common");
            if !ferramenta {
                let pasta = apps.join("common").join(dir);
                jogos.push(Instalado { nome, steam: Some(id), pasta, loja: Some("Steam"), abrir: None });
            }
        }
    }
    jogos
}

/// `dados` é a pasta comum dos programas: `ProgramData` no Windows, `Application Support` no Mac.
pub fn epic(dados: &Path) -> Vec<Instalado> {
    let pasta = dados.join("Epic/EpicGamesLauncher/Data/Manifests");
    let Ok(itens) = std::fs::read_dir(pasta) else { return Vec::new() };
    itens
        .flatten()
        .filter(|i| i.path().extension().is_some_and(|e| e == "item"))
        .filter_map(|i| {
            let dados: serde_json::Value = serde_json::from_slice(&std::fs::read(i.path()).ok()?).ok()?;
            let eh_jogo =
                dados["AppCategories"].as_array().is_none_or(|c| c.is_empty() || c.iter().any(|x| x == "games"));
            eh_jogo.then_some(())?;
            Some(Instalado {
                nome: dados["DisplayName"].as_str()?.to_string(),
                steam: None,
                pasta: Path::new(dados["InstallLocation"].as_str()?).components().collect(),
                loja: Some("Epic"),
                abrir: endereco_da_epic(&dados).map(Jeito::Loja),
            })
        })
        .collect()
}

/// Jogos em pastas que a pessoa indicou, como `D:\Jogos`: cada subpasta conhecida conta.
pub fn em_pastas(pastas: &[PathBuf], base: &Base) -> Vec<Instalado> {
    let mut jogos = Vec::new();
    for pasta in pastas {
        let Ok(itens) = std::fs::read_dir(pasta) else { continue };
        for item in itens.flatten().filter(|i| i.path().is_dir()) {
            let nome = item.file_name().to_string_lossy().into_owned();
            if processes::comum(&nome) || processes::pasta_de_comum(&item.path()) {
                continue;
            }
            if let Some(e) = base.por_pasta(nome.strip_suffix(".app").unwrap_or(&nome)) {
                jogos.push(Instalado {
                    nome: e.nome.to_string(),
                    steam: e.steam,
                    pasta: item.path(),
                    loja: Some("Pasta"),
                    abrir: None,
                });
            }
        }
    }
    jogos
}

/// Jogos instalados pelo Heroic Games Launcher (Epic/Legendary, GOG e Sideload) no Windows, Mac e Linux.
/// `config_dir` é `%APPDATA%` no Windows, `~/Library/Application Support` no Mac e `~/.config` no Linux.
pub fn heroic(config_dir: &Path, base: &Base) -> Vec<Instalado> {
    let raiz = config_dir.join("heroic");
    if !raiz.is_dir() {
        return Vec::new();
    }
    let mut jogos = Vec::new();

    // 1) Epic via Legendary: `legendaryConfig/legendary/installed.json` (mapa app_name -> { title, install_path })
    if let Ok(bytes) = std::fs::read(raiz.join("legendaryConfig/legendary/installed.json"))
        && let Ok(serde_json::Value::Object(mapa)) = serde_json::from_slice::<serde_json::Value>(&bytes)
    {
        for item in mapa.values() {
            let (Some(titulo), Some(pasta)) = (item["title"].as_str(), item["install_path"].as_str()) else {
                continue;
            };
            let pasta = PathBuf::from(pasta);
            if pasta.is_dir() {
                jogos.push(Instalado {
                    nome: titulo.to_string(),
                    steam: None,
                    pasta,
                    loja: Some("Heroic"),
                    abrir: None,
                });
            }
        }
    }

    // 2) GOG via Heroic: `gog_store/installed.json` (`{ installed: [{ appName, install_path }] }`)
    if let Ok(bytes) = std::fs::read(raiz.join("gog_store/installed.json"))
        && let Ok(dados) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && let Some(lista) = dados["installed"].as_array()
    {
        let titulos: HashMap<String, String> = std::fs::read(raiz.join("gog_store/library.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v["games"].as_array().cloned())
            .into_iter()
            .flatten()
            .filter_map(|g| Some((g["app_name"].as_str()?.to_string(), g["title"].as_str()?.to_string())))
            .collect();
        for item in lista {
            let Some(pasta) = item["install_path"].as_str().map(PathBuf::from).filter(|p| p.is_dir()) else {
                continue;
            };
            let nome = item["appName"]
                .as_str()
                .and_then(|id| titulos.get(id).cloned())
                .or_else(|| {
                    let dir = pasta.file_name()?.to_string_lossy();
                    base.por_pasta(&dir).map(|e| e.nome.to_string()).or_else(|| Some(dir.into_owned()))
                });
            if let Some(nome) = nome {
                jogos.push(Instalado { nome, steam: None, pasta, loja: Some("Heroic"), abrir: None });
            }
        }
    }

    // 3) Sideload / Amazon via Heroic: `sideload_apps/library.json`
    if let Ok(bytes) = std::fs::read(raiz.join("sideload_apps/library.json"))
        && let Ok(dados) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && let Some(lista) = dados["games"].as_array()
    {
        for item in lista {
            let Some(titulo) = item["title"].as_str() else { continue };
            let pasta = item["install"]["install_path"]
                .as_str()
                .or_else(|| item["folder_name"].as_str())
                .map(PathBuf::from);
            if let Some(pasta) = pasta.filter(|p| p.is_dir()) {
                jogos.push(Instalado {
                    nome: titulo.to_string(),
                    steam: None,
                    pasta,
                    loja: Some("Heroic"),
                    abrir: None,
                });
            }
        }
    }

    jogos
}

/// Jogos do Xbox App / Microsoft Store / Game Pass PC: pastas `XboxGames` e pacotes com `SystemAppData/wgs`.
pub fn xbox(raizes_xbox: &[PathBuf], local_appdata: &Path, base: &Base) -> Vec<Instalado> {
    let mut jogos = Vec::new();
    for raiz in raizes_xbox {
        let Ok(itens) = std::fs::read_dir(raiz) else { continue };
        for item in itens.flatten().filter(|i| i.path().is_dir()) {
            let nome = item.file_name().to_string_lossy().into_owned();
            if processes::comum(&nome) {
                continue;
            }
            if let Some(e) = base.por_pasta(&nome).or_else(|| base.por_nome(&nome)) {
                jogos.push(Instalado {
                    nome: e.nome.to_string(),
                    steam: e.steam,
                    pasta: item.path(),
                    loja: Some("Xbox"),
                    abrir: None,
                });
            }
        }
    }
    let pacotes = local_appdata.join("Packages");
    if let Ok(itens) = std::fs::read_dir(&pacotes) {
        let por_ms: HashMap<String, &Entrada> = base
            .jogos
            .iter()
            .filter_map(|e| Some((e.microsoft.as_deref()?.to_lowercase(), e)))
            .collect();
        for item in itens.flatten() {
            let pasta = item.path();
            if !pasta.join("SystemAppData/wgs").is_dir() {
                continue;
            }
            let nome = item.file_name().to_string_lossy().to_lowercase();
            let prefixo = nome.split('_').next().unwrap_or(&nome);
            if let Some(e) = por_ms.get(&nome).or_else(|| por_ms.get(prefixo)) {
                jogos.push(Instalado {
                    nome: e.nome.to_string(),
                    steam: e.steam,
                    pasta,
                    loja: Some("Xbox"),
                    abrir: None,
                });
            }
        }
    }
    jogos
}

/// Raízes `XboxGames` em todos os discos do Windows (ex.: `C:\XboxGames`, `D:\XboxGames`).
pub fn pastas_xbox() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        ('C'..='Z')
            .map(|d| PathBuf::from(format!("{d}:\\XboxGames")))
            .filter(|p| p.is_dir())
            .collect()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Jogos Windows instalados dentro de garrafas CrossOver, Whisky ou Heroic no macOS.
pub fn garrafas_mac(home: &Path, base: &Base) -> Vec<Instalado> {
    let mut jogos = Vec::new();
    for raiz in [
        home.join("Library/Application Support/CrossOver/Bottles"),
        home.join("Library/Containers/com.isaacmarovitz.Whisky/Bottles"),
        home.join("Games/Heroic/Prefixes/default"),
    ] {
        for item in std::fs::read_dir(raiz).into_iter().flatten().flatten() {
            let dc = item.path().join("drive_c");
            if !dc.is_dir() {
                continue;
            }
            let steam_dir = dc.join("Program Files (x86)/Steam");
            if steam_dir.join("steamapps").is_dir() {
                jogos.extend(steam(&[steam_dir]));
            }
            let extras = [dc.join("Games"), dc.join("Program Files"), dc.join("Program Files (x86)")];
            for mut j in em_pastas(&extras, base) {
                j.loja = Some("CrossOver");
                jogos.push(j);
            }
        }
    }
    jogos
}

/// Jogos em Aplicativos, no Mac. Só entram os que têm save conhecido, para deixar programas de fora.
pub fn em_aplicativos(home: &Path, base: &Base) -> Vec<Instalado> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let mut jogos = em_pastas(&[PathBuf::from("/Applications"), home.join("Applications")], base);
    jogos.retain(|j| base.por_nome(&j.nome).is_some_and(|e| !e.caminhos.is_empty()));
    jogos.iter_mut().for_each(|j| j.loja = Some("Aplicativos"));
    jogos
}

/// O jogo que um item da lista de programas do Windows é, se for um. Muitos programas têm nome de jogo, então
/// é preciso mais um sinal: o save conhecido ou a pasta com o nome dele.
pub fn jogo_na_lista_de_programas<'a>(base: &'a Base, nome: &str, pasta: &Path) -> Option<&'a Entrada> {
    if processes::comum(nome) || processes::pasta_de_comum(pasta) {
        return None;
    }
    let nome_da_pasta = pasta.file_name().unwrap_or_default().to_string_lossy();
    let da_pasta = |e: &&Entrada| base.por_pasta(&nome_da_pasta).is_some_and(|p| p.nome == e.nome);
    base.por_nome(nome).filter(|e| !e.caminhos.is_empty() || da_pasta(e))
}

#[cfg(windows)]
pub fn do_registro(base: &Base) -> Vec<Instalado> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    let mut jogos = Vec::new();
    let subchaves = |raiz, caminho: &str| -> Vec<RegKey> {
        RegKey::predef(raiz)
            .open_subkey(caminho)
            .map(|k| k.enum_keys().flatten().filter_map(|n| k.open_subkey(n).ok()).collect())
            .unwrap_or_default()
    };
    for k in subchaves(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\GOG.com\Games") {
        // Conteúdo extra (DLC) aponta para o jogo principal em `dependsOn`.
        let dlc = k.get_value::<String, _>("dependsOn").is_ok_and(|d| !d.is_empty());
        if let (false, Ok(nome), Ok(pasta)) =
            (dlc, k.get_value::<String, _>("gameName"), k.get_value::<String, _>("path"))
        {
            let programa = k.get_value::<String, _>("exe").ok().map(PathBuf::from).filter(|p| p.is_absolute());
            let abrir = programa.map(Jeito::Programa);
            jogos.push(Instalado { nome, steam: None, pasta: pasta.into(), loja: Some("GOG"), abrir });
        }
    }
    // Ubisoft Connect: `SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs\*`
    for k in subchaves(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs") {
        if let Ok(pasta) = k.get_value::<String, _>("InstallDir") {
            let pasta = PathBuf::from(pasta.trim_matches('"'));
            if pasta.is_dir()
                && let Some(dir) = pasta.file_name().map(|n| n.to_string_lossy().into_owned())
                && let Some(e) = base.por_pasta(&dir).or_else(|| base.por_nome(&dir))
            {
                jogos.push(Instalado {
                    nome: e.nome.to_string(),
                    steam: e.steam,
                    pasta,
                    loja: Some("Ubisoft"),
                    abrir: None,
                });
            }
        }
    }
    // EA App / Origin: `SOFTWARE\WOW6432Node\EA Games\*` e `SOFTWARE\EA Games\*`
    for caminho in [r"SOFTWARE\WOW6432Node\EA Games", r"SOFTWARE\EA Games"] {
        for k in subchaves(HKEY_LOCAL_MACHINE, caminho) {
            let pasta = k
                .get_value::<String, _>("Install Dir")
                .or_else(|_| k.get_value::<String, _>("InstallDir"));
            if let Ok(pasta) = pasta {
                let pasta = PathBuf::from(pasta.trim_matches('"'));
                if pasta.is_dir()
                    && let Some(dir) = pasta.file_name().map(|n| n.to_string_lossy().into_owned())
                    && let Some(e) = base.por_pasta(&dir).or_else(|| base.por_nome(&dir))
                {
                    jogos.push(Instalado {
                        nome: e.nome.to_string(),
                        steam: e.steam,
                        pasta,
                        loja: Some("EA"),
                        abrir: None,
                    });
                }
            }
        }
    }
    // A lista de programas tem de tudo, então só entra o que a base reconhece como jogo.
    for (raiz, caminho) in [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        for k in subchaves(raiz, caminho) {
            let (Ok(nome), Ok(pasta)) =
                (k.get_value::<String, _>("DisplayName"), k.get_value::<String, _>("InstallLocation"))
            else {
                continue;
            };
            let pasta = PathBuf::from(pasta.trim_matches('"'));
            if let (Some(e), true) =
                (jogo_na_lista_de_programas(base, &nome, &pasta), pasta.is_absolute() && pasta.is_dir())
            {
                let pub_txt = k.get_value::<String, _>("Publisher").unwrap_or_default().to_lowercase();
                let loja = if pub_txt.contains("blizzard") || pub_txt.contains("battle.net") {
                    "Battle.net"
                } else if pub_txt.contains("electronic arts") {
                    "EA"
                } else if pub_txt.contains("ubisoft") {
                    "Ubisoft"
                } else {
                    "Windows"
                };
                jogos.push(Instalado {
                    nome: e.nome.to_string(),
                    steam: e.steam,
                    pasta,
                    loja: Some(loja),
                    abrir: None,
                });
            }
        }
    }
    jogos
}

#[cfg(not(windows))]
pub fn do_registro(_base: &Base) -> Vec<Instalado> {
    Vec::new()
}
