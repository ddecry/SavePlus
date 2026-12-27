//! Junta tudo o que se sabe sobre os jogos em uma lista só, pronta para virar cards.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::NaiveDateTime;

use crate::database::{Base, Entrada, Lojas, Texto, chave};
use crate::paths::{Ambiente, depois_de};
use crate::config::{Config, Falha};
use crate::backups;
use crate::detection::{self, Instalado};
use crate::emulators;
use crate::discovery::{self, Pista};
use crate::launcher::Jeito;
use crate::processes;

#[derive(Debug, Clone, Default)]
pub struct Jogo {
    pub chave: String,
    pub nome: String,
    pub steam: Option<u32>,
    pub loja: Option<&'static str>,
    /// O emulador que guarda este save.
    pub emulador: Option<&'static str>,
    /// O mesmo jogo na Steam, só para a capa de um jogo de emulador.
    pub capa_da_steam: Option<u32>,
    /// A capa do console no GameTDB.
    pub capa_do_console: Option<String>,
    pub pasta: Option<PathBuf>,
    /// Caminhos da base, usados para conferir onde uma cópia pode ser restaurada.
    pub modelos: Vec<Texto>,
    /// Saves que existem agora neste PC.
    pub saves: Vec<PathBuf>,
    /// Subpastas ou extensões que ficam fora dos backups deste jogo.
    pub ignorados: Vec<String>,
    pub tamanho: u64,
    /// Última vez que algum arquivo do save mudou.
    pub mexido: Option<NaiveDateTime>,
    pub conferido: Option<NaiveDateTime>,
    pub falha: Option<Falha>,
    pub manual: bool,
    /// O app achou a pasta sozinho, fora da lista de lugares conhecidos.
    pub descoberto: bool,
    /// Parte do save fica no Registro do Windows.
    pub registro: bool,
    /// Chaves HKCU conhecidas deste jogo (quando existe suporte nativo a backup de Registro).
    pub chaves_registro: Vec<String>,
    /// Há chaves do Registro deste jogo presentes agora neste Windows.
    pub tem_registro_aqui: bool,
    /// O progresso fica na conta do jogador, e não no computador.
    pub na_conta: bool,
    /// Lojas que guardam o save deste jogo na nuvem delas, segundo a base.
    pub na_nuvem: Lojas,
    /// A loja que já cuida do save neste computador.
    pub com_a_loja: Option<&'static str>,
    /// Há sinais de que este save é da versão Steam (instalado por ela, em `userdata` ou jogado nela, sem marcas de cópia por fora).
    pub da_steam: bool,
    /// A pessoa quer o backup mesmo com o save já guardado em outro lugar.
    pub mesmo_assim: bool,
    /// Os backups não vão para a nuvem do app.
    pub so_aqui: bool,
    pub capa: Option<PathBuf>,
    /// Programas que a pessoa disse que são este jogo.
    pub programas: Vec<PathBuf>,
    /// Cópias do save em uso.
    pub copias: Vec<backups::Copia>,
    /// Nomes de arquivos de backup fixados para não serem apagados na rotação automática.
    pub fixadas: BTreeSet<String>,
    /// O save em uso. Vazio é o principal.
    pub perfil: String,
    /// Os outros saves deste jogo.
    pub outros: Vec<OutroSave>,
    /// Programa que a pessoa escolheu para abrir o jogo.
    pub abrir: Option<PathBuf>,
    /// Programa do jogo que o app já viu aberto.
    pub visto: Option<PathBuf>,
    /// Como a loja abre o jogo, quando ela diz.
    pub da_loja: Option<Jeito>,
    /// A pessoa concordou em fazer backup deste save, mesmo sendo grande.
    pub aceita_grande: bool,
    /// As cópias automáticas deste jogo estão pausadas.
    pub pausado: bool,
    /// Jogo marcado como favorito pela pessoa.
    pub favorito: bool,
    /// Nome escolhido pela pessoa, só para mostrar.
    pub apelido: String,
    /// Segundos de jogo. `None` se ninguém contou.
    pub jogado: Option<u64>,
    pub jogado_em: Option<NaiveDateTime>,
}

/// Um save do jogo que não está em uso agora. Só existe nas cópias.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutroSave {
    pub nome: String,
    pub copias: Vec<backups::Copia>,
}

impl OutroSave {
    /// Como ele estava na hora em que saiu de uso, seja qual for o tipo da cópia.
    pub fn ultima(&self) -> Option<&backups::Copia> {
        self.copias.first()
    }
}

impl Jogo {
    /// Um jogo conhecido que não está instalado.
    fn da_base(base: &Base, e: &Entrada) -> Self {
        Self {
            chave: base.chave_do_jogo(&e.nome),
            nome: e.nome.to_string(),
            steam: e.steam,
            capa_do_console: e.console.as_deref().map(String::from),
            modelos: e.caminhos.clone(),
            registro: e.registro,
            na_conta: e.na_conta,
            na_nuvem: e.na_nuvem,
            ..Default::default()
        }
    }

    /// Separa as cópias do save em uso das cópias dos outros. `criados` são os que podem não ter cópia nenhuma.
    pub fn por_copias(&mut self, todas: Vec<backups::Copia>, criados: &[String]) {
        let vazio = |nome: &String| (nome.clone(), Vec::new());
        let mut saves: BTreeMap<String, Vec<backups::Copia>> = criados.iter().map(vazio).collect();
        for copia in todas {
            saves.entry(copia.perfil.clone()).or_default().push(copia);
        }
        self.copias = saves.remove(&self.perfil).unwrap_or_default();
        self.outros = saves.into_iter().map(|(nome, copias)| OutroSave { nome, copias }).collect();
    }

    /// As cópias de todos os saves do jogo.
    pub fn todas_as_copias(&self) -> impl Iterator<Item = &backups::Copia> {
        self.copias.iter().chain(self.outros.iter().flat_map(|o| &o.copias))
    }

    /// O save é grande, e a pessoa ainda não disse se quer o backup.
    pub fn pede_licenca(&self) -> bool {
        self.tamanho > backups::PEDE_LICENCA && !self.aceita_grande
    }

    /// O save já está guardado pela loja ou pela conta do jogo, então o app não faz backup sozinho.
    /// O save já está em dia na nuvem da loja: o jogo aparece só para mostrar, até a pessoa ligar o backup.
    pub fn demonstra(&self) -> bool {
        self.dispensa() && self.com_a_loja.is_some()
    }

    pub fn dispensa(&self) -> bool {
        !self.mesmo_assim && (self.na_conta || self.com_a_loja.is_some())
    }

    /// O nome que aparece na tela.
    pub fn titulo(&self) -> &str {
        if self.apelido.is_empty() { &self.nome } else { &self.apelido }
    }

    /// O save mudou depois da última vez que foi guardado.
    pub fn mudou(&self) -> bool {
        let guardado = self.copias.iter().map(|c| c.quando).chain(self.conferido).max();
        // As datas das cópias não têm frações de segundo.
        matches!((self.mexido, guardado), (Some(m), Some(g)) if m > g + chrono::TimeDelta::seconds(1))
    }

    /// A cópia suspeita mais nova, se nada aconteceu com o save depois dela.
    pub fn suspeita(&self) -> Option<&backups::Copia> {
        self.copias.first().filter(|c| c.origem.suspeita())
    }

    pub fn ultima_boa(&self) -> Option<&backups::Copia> {
        self.copias.iter().find(|c| c.origem.boa())
    }

    /// O jogo estava aberto e o save sumiu ou ficou vazio, mas há uma cópia boa.
    pub fn sumiu(&self) -> bool {
        self.tamanho == 0 && self.falha.as_ref().is_some_and(|f| !f.permissao) && self.ultima_boa().is_some()
    }

    /// Pasta de save que o sistema não deixa o app ler.
    pub fn sem_permissao(&self, amb: &Ambiente) -> Option<PathBuf> {
        if self.manual {
            let negada =
                |p: &&PathBuf| std::fs::read_dir(p).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
            return self.saves.iter().find(negada).cloned();
        }
        self.modelos.iter().find_map(|m| amb.negado(m, self.pasta.as_deref()))
    }

    /// Procura os saves de novo, porque um jogo aberto pode ter criado o primeiro agora.
    pub fn saves_de_agora(&self, amb: &Ambiente) -> Vec<PathBuf> {
        if self.manual || self.emulador.is_some() {
            return self.saves.clone();
        }
        let conhecidos = achar_saves(amb, &self.modelos, self.pasta.as_deref());
        if conhecidos.is_empty() && self.descoberto { self.saves.clone() } else { conhecidos }
    }

    pub fn alvo(&self) -> backups::Alvo<'_> {
        backups::Alvo {
            nome: &self.nome,
            steam: self.steam,
            pasta: self.pasta.as_deref(),
            perfil: &self.perfil,
            ignorados: &self.ignorados,
        }
    }

    /// Confere se um arquivo restaurado cairia em um local de save deste jogo.
    pub fn aceita(&self, amb: &Ambiente, alvo: &Path) -> bool {
        self.modelos.iter().any(|m| amb.dentro_do_modelo(m, self.pasta.as_deref(), alvo))
            || ((self.manual || self.emulador.is_some()) && self.saves.iter().any(|s| depois_de(alvo, s).is_some()))
    }
}

/// Um save que o app achou e só usa se a pessoa confirmar.
#[derive(Debug, Clone, PartialEq)]
pub struct Sugestao {
    pub chave: String,
    pub nome: String,
    pub steam: Option<u32>,
    pub pasta: PathBuf,
    pub mexido: Option<NaiveDateTime>,
}

/// Procura o save de quem ainda não tem um pelos nomes das pastas. O que não deixa dúvida entra na lista,
/// mesmo de um jogo que não está instalado. O resto volta como sugestão.
fn descobrir(base: &Base, config: &Config, amb: &Ambiente, lista: &mut Vec<Jogo>) -> Vec<Sugestao> {
    let indice = discovery::Indice::novo(amb, base);
    let de_outro = |lista: &[Jogo], pasta: &Path| {
        let junto = |s: &PathBuf| depois_de(pasta, s).is_some() || depois_de(s, pasta).is_some();
        lista.iter().any(|j| j.saves.iter().any(junto))
    };
    let recusou = |chave: &str, pasta: &PathBuf| config.jogos.get(chave).is_some_and(|a| a.recusadas.contains(pasta));
    let mut sugestoes: Vec<Sugestao> = Vec::new();
    let mut sugerir = |jogo: &Jogo, pasta: PathBuf| {
        let mexido = backups::medir(std::slice::from_ref(&pasta)).1;
        sugestoes.push(Sugestao {
            chave: jogo.chave.clone(),
            nome: jogo.nome.clone(),
            steam: jogo.steam,
            pasta,
            mexido,
        });
    };
    let fora: Vec<Jogo> = indice.jogos(base).into_iter().map(|e| Jogo::da_base(base, e)).collect();
    for i in 0..lista.len() {
        let jogo = &lista[i];
        let ajuste = config.jogos.get(&jogo.chave);
        if !jogo.saves.is_empty() || jogo.na_conta || ajuste.is_some_and(|a| !a.saves.is_empty()) {
            continue;
        }
        let vista = ajuste.and_then(|a| a.descoberta.clone()).filter(|p| p.exists());
        let mut pistas: Vec<Pista> = vista.map(|pasta| Pista { pasta, forte: true }).into_iter().collect();
        pistas.extend(indice.pistas(base, &jogo.nome, jogo.steam, jogo.pasta.as_deref(), jogo.loja.is_some()));
        pistas.retain(|p| !recusou(&jogo.chave, &p.pasta) && !amb.ampla_demais(&p.pasta) && !de_outro(lista, &p.pasta));
        match pistas.into_iter().next() {
            Some(p) if p.forte => {
                lista[i].saves = vec![p.pasta];
                lista[i].descoberto = true;
            }
            Some(p) => sugerir(&lista[i], p.pasta),
            None => {}
        }
    }
    let mut vistos: HashSet<String> = lista.iter().map(|j| j.chave.clone()).collect();
    for mut jogo in fora {
        let oculto = config.jogos.get(&jogo.chave).is_some_and(|a| a.oculto);
        if !vistos.insert(jogo.chave.clone()) || oculto || jogo.na_conta {
            continue;
        }
        let mut pistas = indice.pistas(base, &jogo.nome, jogo.steam, None, false);
        pistas.retain(|p| !recusou(&jogo.chave, &p.pasta) && !amb.ampla_demais(&p.pasta) && !de_outro(lista, &p.pasta));
        match pistas.into_iter().next() {
            Some(p) if p.forte => {
                jogo.saves = vec![p.pasta];
                jogo.descoberto = true;
                lista.push(jogo);
            }
            Some(p) => sugerir(&jogo, p.pasta),
            None => {}
        }
    }
    sugestoes.sort_by_key(|s| s.nome.to_lowercase());
    sugestoes
}

/// Um navegador ou outro programa comum que entrou na lista por ter o nome de um jogo. Os backups dele, se houver,
/// ficam onde estão.
fn so_parece_jogo(jogo: &Jogo, base: &Base) -> bool {
    if !processes::comum(&jogo.nome) {
        return false;
    }
    // As lojas também vendem programas. O jogo de verdade está na lista de jogos.
    if matches!(jogo.loja, Some("Steam" | "Epic" | "GOG")) {
        return base.por_nome(&jogo.nome).is_none();
    }
    // Um navegador muda arquivos o tempo todo, então ter achado uma pasta não prova nada.
    jogo.saves.is_empty() || processes::navegador(&jogo.nome)
}

/// Tira itens repetidos ou que já estão dentro de outra pasta da lista.
fn sem_repetir(mut caminhos: Vec<PathBuf>) -> Vec<PathBuf> {
    caminhos.sort_by_key(|p| p.components().count());
    let mut fica: Vec<PathBuf> = Vec::new();
    for c in caminhos {
        if !fica.iter().any(|f| depois_de(&c, f).is_some()) {
            fica.push(c);
        }
    }
    fica
}

/// Como o jogo aparece quando nenhuma loja o instalou, mas o app já o viu aberto.
pub const POR_FORA: &str = "Por fora";

/// A pasta de instalação em volta do programa, se o nome dela disser que é deste jogo.
/// Sem isso, uma pasta como `D:\Jogos` faria tudo o que está nela contar como o mesmo jogo.
fn pasta_do_programa(base: &Base, amb: &Ambiente, chave: &str, programa: &Path) -> Option<PathBuf> {
    let do_jogo = |p: &&Path| {
        let nome = p.file_name().unwrap_or_default().to_string_lossy();
        let nome = nome.strip_suffix(".app").unwrap_or(&nome);
        let achado = base.por_pasta(nome).map(|e| base.chave_do_jogo(&e.nome));
        achado.unwrap_or_else(|| chave_do_jogo(nome)) == chave
    };
    programa.ancestors().skip(1).find(do_jogo).filter(|p| !amb.ampla_demais(p)).map(Path::to_path_buf)
}

/// Pasta de itens baixados que o jogo busca de novo sozinho. Pode ter muitos gigabytes e não é o save.
fn de_itens_baixados(modelo: &str) -> bool {
    let ultima = modelo.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    matches!(ultima.as_str(), "mods" | "workshop")
}

fn tem_conteudo(caminho: &Path) -> bool {
    !caminho.is_dir() || std::fs::read_dir(caminho).is_ok_and(|mut i| i.next().is_some())
}

pub(crate) fn achar_saves(amb: &Ambiente, modelos: &[Texto], pasta: Option<&Path>) -> Vec<PathBuf> {
    // Se só houver a pasta de itens, ela é o que se sabe do save, e fica.
    let so_itens = modelos.iter().all(|m| de_itens_baixados(m));
    let modelos = modelos.iter().filter(|m| so_itens || !de_itens_baixados(m));
    sem_repetir(modelos.flat_map(|m| amb.expandir(m, pasta)).filter(|p| tem_conteudo(p)).collect())
}

/// Procura os jogos neste PC. Pode levar alguns segundos, então roda fora da tela.
pub fn procurar(base: &Base, config: &Config) -> (Ambiente, Vec<Jogo>, Vec<Sugestao>) {
    let mut amb = Ambiente::deste_pc();
    amb.steam = detection::pastas_steam();
    let mut instalados = detection::steam(&amb.steam);
    instalados.extend(detection::sobras_da_steam(&amb.steam, &instalados, base));
    let dados =
        if cfg!(target_os = "macos") { amb.home.join("Library/Application Support") } else { amb.programdata.clone() };
    instalados.extend(detection::epic(&dados));
    let heroic_cfg = if cfg!(target_os = "macos") {
        amb.home.join("Library/Application Support")
    } else if cfg!(windows) {
        amb.appdata.clone()
    } else {
        dirs::config_dir().unwrap_or_else(|| amb.home.join(".config"))
    };
    instalados.extend(detection::heroic(&heroic_cfg, base));
    instalados.extend(detection::xbox(&detection::pastas_xbox(), &amb.local_appdata, base));
    if cfg!(target_os = "macos") {
        instalados.extend(detection::garrafas_mac(&amb.home, base));
    }
    instalados.extend(detection::em_aplicativos(&amb.home, base));
    instalados.extend(detection::do_registro(base));
    instalados.extend(detection::em_pastas(&config.pastas_de_jogos, base));
    let (mut jogos, sugestoes) = montar_com_sugestoes(base, config, &amb, instalados);
    // O tempo da Steam é o das cópias dela. Um jogo instalado por fora só tem o que o app contou.
    let na_steam = amb.steam.first().map(|p| detection::tempo_na_steam(p)).unwrap_or_default();
    for jogo in jogos.iter_mut().filter(|j| j.loja == Some("Steam") || j.da_steam) {
        if let Some(tempo) = jogo.steam.and_then(|id| na_steam.get(&id)) {
            // A Steam já conta as mesmas partidas que o app viu, então vale o maior, e não a soma.
            jogo.jogado = jogo.jogado.max(Some(tempo.segundos).filter(|s| *s > 0));
            jogo.jogado_em = jogo.jogado_em.max(tempo.ultima);
        }
    }
    (amb, jogos, sugestoes)
}

pub fn montar(base: &Base, config: &Config, amb: &Ambiente, instalados: Vec<Instalado>) -> Vec<Jogo> {
    montar_com_sugestoes(base, config, amb, instalados).0
}

/// A lista de jogos e os saves que só entram nela se a pessoa confirmar.
pub fn montar_com_sugestoes(
    base: &Base,
    config: &Config,
    amb: &Ambiente,
    instalados: Vec<Instalado>,
) -> (Vec<Jogo>, Vec<Sugestao>) {
    let mut lista: Vec<Jogo> = Vec::new();
    let mut indice: HashMap<String, usize> = HashMap::new();

    let mut incluir = |nome: &str, steam: Option<u32>, loja, pasta: Option<PathBuf>, da_loja: Option<Jeito>| {
        let conhecido = steam.and_then(|id| base.por_steam(id)).or_else(|| base.por_nome(nome));
        let nome = conhecido.map_or(nome, |e| &e.nome).to_string();
        let k = base.chave_do_jogo(&nome);
        if let Some(&i) = indice.get(&k) {
            let jogo: &mut Jogo = &mut lista[i];
            jogo.loja = jogo.loja.or(loja);
            jogo.pasta = jogo.pasta.take().or(pasta);
            jogo.da_loja = jogo.da_loja.take().or(da_loja);
            return;
        }
        indice.insert(k.clone(), lista.len());
        lista.push(Jogo {
            chave: k,
            steam: steam.or(conhecido.and_then(|e| e.steam)),
            capa_do_console: conhecido.and_then(|e| e.console.as_deref().map(String::from)),
            modelos: conhecido.map(|e| e.caminhos.clone()).unwrap_or_default(),
            registro: conhecido.is_some_and(|e| e.registro),
            na_conta: conhecido.is_some_and(|e| e.na_conta),
            na_nuvem: conhecido.map(|e| e.na_nuvem).unwrap_or_default(),
            nome,
            loja,
            pasta,
            da_loja,
            ..Default::default()
        });
    };

    // Quem está instalado vem antes, para uma sobra não tomar o lugar da pasta de verdade.
    let (instalados, sobras): (Vec<_>, Vec<_>) = instalados.into_iter().partition(|i| i.loja.is_some());
    for i in instalados {
        incluir(&i.nome, i.steam, i.loja, Some(i.pasta), i.abrir);
    }
    for i in sobras {
        let modelos = base.por_nome(&i.nome).map(|e| e.caminhos.as_slice()).unwrap_or_default();
        if !achar_saves(amb, modelos, Some(&i.pasta)).is_empty() {
            incluir(&i.nome, i.steam, None, Some(i.pasta), None);
        }
    }
    for ajuste in config.jogos.values().filter(|a| a.adicionado || !a.saves.is_empty()) {
        incluir(&ajuste.nome, ajuste.steam, None, None, None);
    }
    for (nome, steam) in backups::jogos_guardados(&config.destino) {
        incluir(&nome, steam, None, None, None);
    }

    for jogo in lista.iter_mut().filter(|j| j.loja.is_none()) {
        // Instalado por fora das lojas: o app só sabe onde ele fica porque já o viu aberto.
        let visto = config.jogos.get(&jogo.chave).and_then(|a| a.visto.clone());
        let visto = visto.filter(|p| p.is_file() && !processes::programa_comum(p));
        if let Some(programa) = visto {
            jogo.pasta = pasta_do_programa(base, amb, &jogo.chave, &programa).or(jogo.pasta.take());
            jogo.loja = Some(POR_FORA);
            jogo.visto = Some(programa);
        }
    }

    for jogo in &mut lista {
        jogo.saves = achar_saves(amb, &jogo.modelos, jogo.pasta.as_deref());
    }

    // Jogos sem instalador conhecido ainda deixam o save no lugar de sempre.
    let mut vistos: HashSet<PathBuf> = lista.iter().flat_map(|j| j.saves.iter().cloned()).collect();
    for e in &base.jogos {
        let k = base.chave_do_jogo(&e.nome);
        if indice.contains_key(&k) {
            continue;
        }
        // No Mac, olhar a área protegida de outro app faz o sistema pedir permissão. Só vale para jogos da lista.
        if e.caminhos.iter().any(|c| c.contains("Library/Containers")) {
            continue;
        }
        let saves = achar_saves(amb, &e.caminhos, None);
        if saves.is_empty() || saves.iter().any(|s| vistos.contains(s)) {
            continue;
        }
        vistos.extend(saves.iter().cloned());
        indice.insert(k.clone(), lista.len());
        lista.push(Jogo { saves, ..Jogo::da_base(base, e) });
    }
    separar_emulados(base, config, amb, &mut lista);
    let sugestoes = descobrir(base, config, amb, &mut lista);
    let na_steam = amb.steam.first().map(|p| detection::na_nuvem_da_steam(p)).unwrap_or_default();
    let contas_steam = amb.steam.first().map(|p| detection::contas_steam(p)).unwrap_or_default();
    let jogados_steam: HashSet<u32> = amb
        .steam
        .first()
        .map(|p| detection::tempo_na_steam(p))
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, t)| t.segundos > 0 || t.ultima.is_some())
        .map(|(id, _)| id)
        .collect();
    let galaxy = detection::tem_o_galaxy(&amb.programdata);

    for jogo in &mut lista {
        if let Some(ajuste) = config.jogos.get(&jogo.chave) {
            jogo.capa = ajuste.capa.clone();
            jogo.programas.clone_from(&ajuste.programas);
            jogo.conferido = ajuste.conferido;
            jogo.pausado = ajuste.pausado;
            jogo.so_aqui = ajuste.so_aqui;
            jogo.aceita_grande = ajuste.aceita_grande;
            jogo.apelido.clone_from(&ajuste.apelido);
            jogo.jogado = Some(ajuste.jogado).filter(|s| *s > 0);
            jogo.jogado_em = ajuste.jogado_em;
            jogo.falha.clone_from(&ajuste.falha);
            jogo.ignorados.clone_from(&ajuste.ignorados);
            jogo.fixadas.clone_from(&ajuste.fixadas);
            jogo.favorito = ajuste.favorito;
            if !ajuste.saves.is_empty() {
                jogo.manual = true;
                jogo.saves = sem_repetir(ajuste.saves.clone());
            }
        }
        if jogo.steam.is_none() && jogo.capa_do_console.is_none()
            && let Some(console) = emulators::switch_por_nome(&jogo.nome).or_else(|| emulators::wii_por_nome(&jogo.nome))
        {
            jogo.capa_da_steam = jogo.capa_da_steam.or(console.steam);
            jogo.capa_do_console = console.capa;
        }
        let de_fora = jogo.emulador.is_some()
            || jogo.descoberto
            || matches!(jogo.loja, Some("Epic" | "GOG" | "Xbox" | "Ubisoft" | "EA" | "Battle.net" | "Heroic" | "CrossOver" | POR_FORA))
            || detection::save_de_fora_da_steam(&jogo.saves, &contas_steam);
        jogo.da_steam = !de_fora
            && jogo.steam.is_some_and(|id| {
                jogo.loja == Some("Steam")
                    || amb.steam.first().is_some_and(|s| jogo.saves.iter().any(|p| detection::dentro_da_steam(s, p)))
                    || jogados_steam.contains(&id)
                    || na_steam.contains(&id)
            });
        jogo.com_a_loja = loja_que_cuida(jogo, amb, &na_steam, &contas_steam, galaxy);
        jogo.mesmo_assim = config.jogos.get(&jogo.chave).is_some_and(|a| a.mesmo_assim)
            || config.tambem_com_a_loja && jogo.com_a_loja.is_some();
        jogo.chaves_registro = crate::windows_registry::chaves_do_jogo(&jogo.nome);
        jogo.tem_registro_aqui = crate::windows_registry::existe(&jogo.chaves_registro);
        (jogo.tamanho, jogo.mexido) = backups::medir_com(&jogo.saves, &jogo.ignorados);
        let ajuste = config.jogos.get(&jogo.chave);
        jogo.perfil = ajuste.map(|a| a.perfil.clone()).unwrap_or_default();
        jogo.abrir = ajuste.and_then(|a| a.abrir.clone());
        let criados = ajuste.map(|a| a.perfis.as_slice()).unwrap_or_default();
        jogo.por_copias(backups::listar(&config.destino, &jogo.nome), criados);
    }
    lista.retain(|j| {
        let ajuste = config.jogos.get(&j.chave);
        !ajuste.is_some_and(|a| a.oculto) && !(so_parece_jogo(j, base) && !ajuste.is_some_and(|a| a.pela_pessoa))
    });
    lista.sort_by_key(|j| j.titulo().to_lowercase());
    (lista, sugestoes)
}

/// Troca o card de cada emulador por um card para cada jogo dele. O do emulador só fica se já tiver backups, que
/// continuam valendo, e para de ganhar outros.
fn separar_emulados(base: &Base, config: &Config, amb: &Ambiente, lista: &mut Vec<Jogo>) {
    for emulador in emulators::todos() {
        let dele = emulador.chave();
        let ajuste = config.jogos.get(&dele);
        // A pessoa escolheu as pastas do emulador, então ele segue como ela deixou.
        if ajuste.is_some_and(|a| !a.saves.is_empty()) {
            continue;
        }
        let visto = ajuste.and_then(|a| a.visto.clone()).filter(|p| p.is_file());
        let card = lista.iter().position(|j| j.chave == dele);
        let instalado = card.and_then(|i| lista[i].pasta.clone());
        let pasta = instalado.or_else(|| visto.as_deref()?.parent().map(Path::to_path_buf));
        let mut jogos = emulador.jogos(base, amb, pasta.as_deref());
        jogos.retain(|j| !j.vazio || !backups::listar(&config.destino, &j.nome).is_empty());
        if jogos.is_empty() {
            continue;
        }
        if let Some(i) = card {
            if backups::listar(&config.destino, &lista[i].nome).is_empty() {
                lista.remove(i);
            } else {
                lista[i].saves.clear();
                lista[i].modelos.clear();
            }
        }
        for jogo in jogos {
            let chave = base.chave_do_jogo(&jogo.nome);
            let i = lista.iter().position(|j| j.chave == chave).unwrap_or_else(|| {
                lista.push(Jogo { chave, nome: jogo.nome, ..Default::default() });
                lista.len() - 1
            });
            lista[i].emulador = Some(emulador.nome);
            lista[i].capa_da_steam = jogo.capa_da_steam;
            lista[i].capa_do_console = jogo.capa_do_console;
            lista[i].visto.clone_from(&visto);
            lista[i].saves.extend(jogo.saves);
        }
    }
    // Um cartão que sumiu continua na lista enquanto tiver backups, senão ninguém acharia o caminho de volta.
    for pasta in std::fs::read_dir(&config.destino).into_iter().flatten().flatten() {
        let nome = pasta.file_name().to_string_lossy().into_owned();
        let Some(emulador) = emulators::cartao(&nome) else { continue };
        let chave = base.chave_do_jogo(&nome);
        if !lista.iter().any(|j| j.chave == chave) && !backups::listar(&config.destino, &nome).is_empty() {
            lista.push(Jogo { chave, nome, emulador: Some(emulador.nome), ..Default::default() });
        }
    }
}

/// A loja que guarda este save na nuvem dela. Um jogo que também existe na loja, mas foi instalado por fora, não conta:
/// a loja não sabe do save dele.
fn loja_que_cuida(
    jogo: &Jogo,
    amb: &Ambiente,
    na_steam: &HashSet<u32>,
    contas_steam: &HashSet<u64>,
    galaxy: bool,
) -> Option<&'static str> {
    let sincroniza = |loja| match loja {
        "Steam" => {
            !detection::save_de_fora_da_steam(&jogo.saves, contas_steam)
                && jogo.steam.is_some_and(|id| {
                    let Some(s) = amb.steam.first() else { return false };
                    let arquivos = backups::tudo_dos_saves(&jogo.saves);
                    (na_steam.contains(&id) && detection::iguais_na_steam(s, id, &arquivos))
                        || detection::no_userdata_da_steam(s, id, &jogo.saves, &arquivos)
                })
        }
        "GOG" => galaxy,
        _ => true,
    };
    let loja = match jogo.loja {
        Some(loja) => loja,
        // Desinstalado, com o save no lugar que o jogo usa: a Steam ainda lembra se era dela.
        None if !jogo.descoberto => "Steam",
        None => return None,
    };
    (jogo.na_nuvem.tem(loja) && sincroniza(loja)).then_some(loja)
}

/// Chave estável do jogo. Nomes só com símbolos usam o próprio nome.
pub fn chave_do_jogo(nome: &str) -> String {
    let k = chave(nome);
    if k.is_empty() { nome.trim().to_lowercase() } else { k }
}
