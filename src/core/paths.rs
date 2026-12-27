//! Traduz caminhos da base (`<winAppData>/Jogo/*.sav`) para pastas deste computador e de volta.

use std::path::{Component, Path, PathBuf};

/// Prefixo Windows (CrossOver, Whisky ou Heroic Wine no Mac) onde jogos de PC guardam saves.
#[derive(Debug, Clone, Default)]
pub struct Garrafa {
    pub appdata: PathBuf,
    pub local_appdata: PathBuf,
    pub documentos: PathBuf,
    pub publico: PathBuf,
    pub programdata: PathBuf,
}

/// Pastas deste computador que os marcadores da base representam.
#[derive(Debug, Clone, Default)]
pub struct Ambiente {
    pub home: PathBuf,
    pub appdata: PathBuf,
    pub local_appdata: PathBuf,
    pub documentos: PathBuf,
    pub publico: PathBuf,
    pub programdata: PathBuf,
    pub windir: PathBuf,
    /// Pastas da Steam, com a instalação principal primeiro.
    pub steam: Vec<PathBuf>,
    /// Prefixos Wine/CrossOver/Whisky detectados no Mac para achar saves de jogos Windows.
    pub garrafas: Vec<Garrafa>,
}

/// Pastas que guardam coisas de muitos programas. Nunca são o save de um jogo só.
const GENERICAS: &[&str] = &[
    "my games",
    "saved games",
    "appdata",
    "local",
    "locallow",
    "roaming",
    "documents",
    "packages",
    "desktop",
    "downloads",
    "steam",
    "steamapps",
    "common",
    "userdata",
    "programs",
    "temp",
    "microsoft",
    "windows",
    "onedrive",
    "library",
    "application support",
    "preferences",
    "containers",
    "group containers",
    "caches",
    "applications",
    "users",
];

impl Ambiente {
    pub fn deste_pc() -> Self {
        let home = dirs::home_dir().unwrap_or_default();
        let var = |nome: &str, padrao: &str| {
            std::env::var_os(nome).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(padrao))
        };
        // No Mac a base só usa a pasta da pessoa; as outras são do Windows (ou garrafas CrossOver/Whisky).
        if cfg!(target_os = "macos") {
            let garrafas = garrafas_do_mac(&home);
            return Self { home, garrafas, ..Default::default() };
        }
        Self {
            appdata: dirs::data_dir().unwrap_or_else(|| home.join("AppData/Roaming")),
            local_appdata: dirs::data_local_dir().unwrap_or_else(|| home.join("AppData/Local")),
            documentos: dirs::document_dir().unwrap_or_else(|| home.join("Documents")),
            publico: var("PUBLIC", "C:/Users/Public"),
            programdata: var("PROGRAMDATA", "C:/ProgramData"),
            windir: var("WINDIR", "C:/Windows"),
            steam: Vec::new(),
            garrafas: Vec::new(),
            home,
        }
    }

    fn marcador(&self, nome: &str, base: Option<&Path>) -> Vec<PathBuf> {
        let uma = |p: &PathBuf, extrair: fn(&Garrafa) -> &PathBuf| {
            let mut v = Vec::new();
            if !p.as_os_str().is_empty() {
                v.push(p.clone());
            }
            for g in &self.garrafas {
                let gp = extrair(g);
                if !gp.as_os_str().is_empty() {
                    v.push(gp.clone());
                }
            }
            v
        };
        match nome {
            "<home>" => {
                if self.home.as_os_str().is_empty() { Vec::new() } else { vec![self.home.clone()] }
            }
            "<winAppData>" => uma(&self.appdata, |g| &g.appdata),
            "<winLocalAppData>" => uma(&self.local_appdata, |g| &g.local_appdata),
            "<winDocuments>" => uma(&self.documentos, |g| &g.documentos),
            "<winPublic>" => uma(&self.publico, |g| &g.publico),
            "<winProgramData>" => uma(&self.programdata, |g| &g.programdata),
            "<winDir>" => {
                if self.windir.as_os_str().is_empty() { Vec::new() } else { vec![self.windir.clone()] }
            }
            "<root>" => self.steam.clone(),
            "<base>" => base.map(|b| vec![b.to_path_buf()]).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// Separa o caminho da base em raízes reais e nas partes que vêm depois.
    /// Devolve vazio para textos estranhos, caminhos fixos e pastas genéricas.
    fn partes(&self, modelo: &str, base: Option<&Path>) -> (Vec<PathBuf>, Vec<String>) {
        let nada = (Vec::new(), Vec::new());
        let mut pedacos = modelo.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".");
        let Some(inicio) = pedacos.next() else { return nada };
        let usuario = self.home.file_name().map(|n| n.to_string_lossy().into_owned());
        let mut resto = Vec::new();
        for p in pedacos {
            let p = p.replace("<storeUserId>", "*").replace("<osUserName>", usuario.as_deref().unwrap_or("*"));
            if p == ".." || p.contains(['<', '>', ':']) {
                return nada;
            }
            resto.push(p);
        }
        let so_genericas =
            resto.iter().all(|p| GENERICAS.contains(&p.to_lowercase().as_str()) || p.chars().all(|c| c == '*'));
        if so_genericas {
            return nada;
        }
        (self.marcador(inicio, base), resto)
    }

    /// Arquivos e pastas que existem agora e batem com o caminho da base.
    /// Pasta que o sistema não deixou ler no caminho até o save. Quem não existe não conta.
    pub fn negado(&self, modelo: &str, base: Option<&Path>) -> Option<PathBuf> {
        let (raizes, partes) = self.partes(modelo, base);
        raizes.into_iter().find_map(|mut caminho| {
            caminho.extend(partes.iter().take_while(|p| !tem_curinga(p)));
            for pasta in caminho.ancestors() {
                match std::fs::read_dir(pasta) {
                    Ok(_) => return None,
                    Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Some(pasta.to_path_buf()),
                    Err(_) => {}
                }
            }
            None
        })
    }

    pub fn expandir(&self, modelo: &str, base: Option<&Path>) -> Vec<PathBuf> {
        let (raizes, partes) = self.partes(modelo, base);
        let mut atuais = raizes;
        for (i, parte) in partes.iter().enumerate() {
            if tem_curinga(parte) {
                let mut proximos = Vec::new();
                for pasta in &atuais {
                    if parte == "**" {
                        if pasta.is_dir() {
                            proximos.push(pasta.clone());
                            subpastas(pasta, 0, &mut proximos);
                        }
                        continue;
                    }
                    let Ok(itens) = std::fs::read_dir(pasta) else { continue };
                    for item in itens.flatten() {
                        if combina(parte, &item.file_name().to_string_lossy()) {
                            proximos.push(item.path());
                        }
                    }
                }
                atuais = proximos;
            } else {
                for p in &mut atuais {
                    p.push(parte);
                }
                // Só vale consultar o disco no fim ou antes de listar uma pasta.
                if i + 1 == partes.len() {
                    atuais.retain(|p| p.exists());
                }
            }
        }
        atuais.sort();
        atuais.dedup();
        atuais
    }

    /// Diz se `alvo` fica dentro do local descrito pela base, exista ele ou não.
    pub fn dentro_do_modelo(&self, modelo: &str, base: Option<&Path>, alvo: &Path) -> bool {
        let (raizes, partes) = self.partes(modelo, base);
        raizes.iter().any(|raiz| {
            let Some(resto) = depois_de(alvo, raiz) else { return false };
            casa_prefixo(&partes, &resto)
        })
    }

    /// Troca a pasta deste PC pelo marcador, para a cópia servir em outro computador.
    pub fn generalizar(&self, caminho: &Path, base: Option<&Path>) -> String {
        let mut opcoes: Vec<(&str, &Path)> = vec![
            ("<home>", &self.home),
            ("<winAppData>", &self.appdata),
            ("<winLocalAppData>", &self.local_appdata),
            ("<winDocuments>", &self.documentos),
            ("<winPublic>", &self.publico),
            ("<winProgramData>", &self.programdata),
        ];
        opcoes.extend(self.steam.iter().map(|s| ("<root>", s.as_path())));
        opcoes.extend(base.map(|b| ("<base>", b)));
        for g in &self.garrafas {
            opcoes.push(("<winAppData>", g.appdata.as_path()));
            opcoes.push(("<winLocalAppData>", g.local_appdata.as_path()));
            opcoes.push(("<winDocuments>", g.documentos.as_path()));
            opcoes.push(("<winPublic>", g.publico.as_path()));
            opcoes.push(("<winProgramData>", g.programdata.as_path()));
        }
        opcoes
            .into_iter()
            .filter(|(_, p)| !p.as_os_str().is_empty())
            .filter_map(|(m, p)| Some((p.components().count(), m, depois_de(caminho, p)?)))
            .max_by_key(|(n, _, _)| *n)
            .map(|(_, m, resto)| std::iter::once(m.to_string()).chain(resto).collect::<Vec<_>>().join("/"))
            .unwrap_or_else(|| caminho.to_string_lossy().replace('\\', "/"))
    }

    /// Desfaz `generalizar`. Não aceita `..`, que poderia sair da pasta prometida.
    pub fn localizar(&self, modelo: &str, base: Option<&Path>) -> Option<PathBuf> {
        let mut pedacos = modelo.split('/');
        let inicio = pedacos.next()?;
        let resto: Vec<&str> = pedacos.filter(|p| !p.is_empty()).collect();
        if resto.iter().any(|p| *p == ".." || *p == ".") {
            return None;
        }
        if !inicio.starts_with('<') {
            let fixo = PathBuf::from(modelo);
            return fixo.is_absolute().then_some(fixo);
        }
        let raizes = self.marcador(inicio, base);
        let montar = |r: &PathBuf| resto.iter().fold(r.clone(), |p, parte| p.join(parte));
        let candidatos: Vec<PathBuf> = raizes.iter().map(montar).collect();
        candidatos.iter().find(|p| p.exists()).or(candidatos.first()).cloned()
    }

    /// Pastas amplas demais para guardar inteiras, como Documentos ou o disco C:.
    pub fn ampla_demais(&self, pasta: &Path) -> bool {
        let especiais = [
            &self.home,
            &self.appdata,
            &self.local_appdata,
            &self.documentos,
            &self.publico,
            &self.programdata,
            &self.windir,
        ];
        let nome = pasta.file_name().map(|n| n.to_string_lossy().to_lowercase());
        nome.is_none_or(|n| GENERICAS.contains(&n.as_str()))
            || especiais
                .into_iter()
                .chain(&self.steam)
                .any(|e| !e.as_os_str().is_empty() && depois_de(e, pasta).is_some())
    }
}

fn tem_curinga(parte: &str) -> bool {
    parte.contains(['*', '?'])
}

fn subpastas(pasta: &Path, nivel: usize, saida: &mut Vec<PathBuf>) {
    if nivel >= 6 {
        return;
    }
    let Ok(itens) = std::fs::read_dir(pasta) else { return };
    for item in itens.flatten() {
        if item.file_type().is_ok_and(|t| t.is_dir()) {
            saida.push(item.path());
            subpastas(&item.path(), nivel + 1, saida);
        }
    }
}

fn igual(a: &str, b: &str) -> bool {
    if cfg!(any(windows, target_os = "macos")) { a.to_lowercase() == b.to_lowercase() } else { a == b }
}

/// Partes de `caminho` que vêm depois de `raiz`, ou `None` se ele estiver fora dela.
pub fn depois_de(caminho: &Path, raiz: &Path) -> Option<Vec<String>> {
    let texto = |c: Component| c.as_os_str().to_string_lossy().replace('\\', "/");
    let mut c = caminho.components();
    for r in raiz.components() {
        if !igual(&texto(c.next()?), &texto(r)) {
            return None;
        }
    }
    let resto: Vec<Component> = c.collect();
    resto.iter().all(|c| matches!(c, Component::Normal(_))).then(|| resto.into_iter().map(texto).collect())
}

fn casa_prefixo(modelo: &[String], alvo: &[String]) -> bool {
    match (modelo.split_first(), alvo.split_first()) {
        (None, _) => true,
        (Some((m, resto)), _) if m == "**" => (0..=alvo.len()).any(|pular| casa_prefixo(resto, &alvo[pular..])),
        (Some(_), None) => false,
        (Some((m, rm)), Some((a, ra))) => combina(m, a) && casa_prefixo(rm, ra),
    }
}

/// Compara um nome com um padrão que usa `*` e `?`, sem diferenciar maiúsculas.
pub fn combina(padrao: &str, nome: &str) -> bool {
    let p: Vec<char> = padrao.to_lowercase().chars().collect();
    let n: Vec<char> = nome.to_lowercase().chars().collect();
    let (mut i, mut j) = (0, 0);
    let mut volta: Option<(usize, usize)> = None;
    while j < n.len() {
        if i < p.len() && p[i] == '*' {
            volta = Some((i, j));
            i += 1;
        } else if i < p.len() && (p[i] == '?' || p[i] == n[j]) {
            i += 1;
            j += 1;
        } else if let Some((vi, vj)) = volta {
            i = vi + 1;
            j = vj + 1;
            volta = Some((vi, vj + 1));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// Descobre prefixos `drive_c` de CrossOver, Whisky e Heroic no macOS.
pub fn garrafas_do_mac(home: &Path) -> Vec<Garrafa> {
    let mut drive_cs = Vec::new();
    for raiz in [
        home.join("Library/Application Support/CrossOver/Bottles"),
        home.join("Library/Containers/com.isaacmarovitz.Whisky/Bottles"),
        home.join("Games/Heroic/Prefixes/default"),
    ] {
        for item in std::fs::read_dir(raiz).into_iter().flatten().flatten() {
            let dc = item.path().join("drive_c");
            if dc.is_dir() {
                drive_cs.push(dc);
            }
        }
    }
    let mut saida = Vec::new();
    for dc in drive_cs {
        let users = dc.join("users");
        let publico = users.join("Public");
        let programdata = dc.join("ProgramData");
        for u in std::fs::read_dir(&users).into_iter().flatten().flatten() {
            let p = u.path();
            let nome = u.file_name().to_string_lossy().to_lowercase();
            if !p.is_dir() || nome == "public" {
                continue;
            }
            saida.push(Garrafa {
                appdata: p.join("AppData/Roaming"),
                local_appdata: p.join("AppData/Local"),
                documentos: p.join("Documents"),
                publico: publico.clone(),
                programdata: programdata.clone(),
            });
        }
    }
    saida
}

/// O programa está em uma pasta que um descompactador criou dentro da pasta temporária.
pub fn em_temporaria(programa: &Path, temporaria: &Path) -> bool {
    depois_de(programa, temporaria).is_some_and(|r| r.len() > 1)
}
