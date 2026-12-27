//! Trocar de save, levar saves para outro computador e perceber save corrompido.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use saveplus_core::database::{Base, Entrada, Lojas};
use saveplus_core::library::{Jogo, montar};
use saveplus_core::paths::Ambiente;
use saveplus_core::config::{AjusteJogo, Config};
use saveplus_core::backups::{self, Guardado, Origem};
use saveplus_core::detection::{self, Instalado};
use saveplus_core::discord::{self, Atividade};
use saveplus_core::cloud_space;
use saveplus_core::launcher::{self, Jeito};
use saveplus_core::cloud::CopiaNaNuvem;
use saveplus_core::migration::{self, Cuidado, Fonte};
use tempfile::TempDir;

fn pc(raiz: &Path, pessoa: &str) -> Ambiente {
    let home = raiz.join("Users").join(pessoa);
    let amb = Ambiente {
        appdata: home.join("AppData/Roaming"),
        local_appdata: home.join("AppData/Local"),
        documentos: home.join("Documents"),
        publico: raiz.join("Users/Public"),
        programdata: raiz.join("ProgramData"),
        windir: raiz.join("Windows"),
        steam: vec![raiz.join("Steam")],
        garrafas: Vec::new(),
        home,
    };
    fs::create_dir_all(&amb.steam[0]).unwrap();
    amb
}

fn escrever(caminho: impl AsRef<Path>, texto: &str) {
    fs::create_dir_all(caminho.as_ref().parent().unwrap()).unwrap();
    fs::write(caminho, texto).unwrap();
}

fn ler(caminho: impl AsRef<Path>) -> String {
    fs::read_to_string(caminho).unwrap()
}

/// Todos os arquivos de uma pasta e o conteúdo deles.
fn tudo(pasta: &Path) -> Vec<(String, String)> {
    let mut saida = Vec::new();
    let mut fila = vec![pasta.to_path_buf()];
    while let Some(p) = fila.pop() {
        for i in fs::read_dir(p).into_iter().flatten().flatten() {
            if i.path().is_dir() {
                fila.push(i.path());
            } else {
                let nome = i.path().strip_prefix(pasta).unwrap().to_string_lossy().replace('\\', "/");
                saida.push((nome, ler(i.path())));
            }
        }
    }
    saida.sort();
    saida
}

fn base() -> Base {
    let jogo = |nome: &'static str, caminho: &'static str| Entrada {
        nome: nome.into(),
        caminhos: vec![caminho.into()],
        ..Default::default()
    };
    Base::nova(vec![
        jogo("Celeste", "<winAppData>/Celeste/Saves"),
        jogo("Contas", "<winAppData>/Contas/<storeUserId>"),
        jogo("Na Pasta", "<base>/save"),
    ])
}

struct Casa {
    _raiz: TempDir,
    amb: Ambiente,
    config: Config,
    base: Base,
}

impl Casa {
    fn nova() -> Self {
        let raiz = TempDir::new().unwrap();
        let config = Config { destino: raiz.path().join("copias"), ..Default::default() };
        Self { amb: pc(&raiz.path().join("pc-a"), "ana"), config, base: base(), _raiz: raiz }
    }

    /// Outro computador, com outra pessoa no sistema, olhando para a mesma pasta de cópias.
    fn outro(&self) -> Self {
        let raiz = TempDir::new().unwrap();
        Self { amb: pc(&raiz.path().join("D"), "beto"), config: self.config.clone(), base: base(), _raiz: raiz }
    }

    fn jogo(&self, chave: &str) -> Jogo {
        let jogos = montar(&self.base, &self.config, &self.amb, vec![]);
        jogos.into_iter().find(|j| j.chave == chave).unwrap()
    }

    fn guardar(&self, chave: &str, origem: Origem) -> Guardado {
        let j = self.jogo(chave);
        backups::guardar(&self.config.destino, &j.alvo(), &j.saves, &self.amb, origem).unwrap()
    }

    /// Faz o que o app faz ao trocar: planeja, troca e só então anota o save em uso.
    fn trocar(&mut self, chave: &str, para: &str) -> Result<usize, String> {
        let j = self.jogo(chave);
        let ultima = j.outros.iter().find(|o| o.nome == para).and_then(|o| o.ultima());
        let plano = ultima.map(|c| {
            backups::planejar(&c.arquivo, &self.amb, j.pasta.as_deref(), &j.saves, |p| j.aceita(&self.amb, p)).unwrap()
        });
        let feito = backups::trocar_de_save(&self.config.destino, &j.alvo(), &j.saves, &self.amb, plano.as_ref())?;
        let ajuste: &mut AjusteJogo = self.config.jogos.entry(chave.into()).or_default();
        let antes = std::mem::replace(&mut ajuste.perfil, para.into());
        ajuste.perfis.extend([antes, para.to_string()]);
        Ok(feito)
    }

    fn preparar(&self, chave: &str) -> migration::Preparado {
        let j = self.jogo(chave);
        let copia = j.todas_as_copias().next().unwrap().clone();
        migration::preparar(&j, &self.amb, &copia)
    }
}

#[test]
fn troca_de_save_nao_mistura_nem_perde_nada() {
    let mut c = Casa::nova();
    let save = c.amb.appdata.join("Celeste/Saves");
    escrever(save.join("0.celeste"), "campanha principal");
    escrever(save.join("fotos/a.png"), "foto");
    escrever(save.join("so-na-principal.dat"), "x");
    let principal = tudo(&save);

    // Do zero: nada do save anterior fica na pasta.
    c.trocar("celeste", "Nova campanha").unwrap();
    assert_eq!(tudo(&save), []);
    assert!(fs::read_dir(&save).unwrap().next().is_none(), "nem pastas vazias");
    escrever(save.join("0.celeste"), "campanha nova");
    let nova = tudo(&save);

    // Ida e volta, com o que mudou em cada uma.
    c.trocar("celeste", "").unwrap();
    assert_eq!(tudo(&save), principal);
    escrever(save.join("0.celeste"), "campanha principal, fase 2");
    let principal = tudo(&save);
    c.trocar("celeste", "Nova campanha").unwrap();
    assert_eq!(tudo(&save), nova);
    c.trocar("celeste", "").unwrap();
    assert_eq!(tudo(&save), principal);
}

#[test]
fn cada_save_tem_as_suas_copias() {
    let mut c = Casa::nova();
    let save = c.amb.appdata.join("Celeste/Saves/0.celeste");
    escrever(&save, &"grande ".repeat(1000));
    c.trocar("celeste", "100%").unwrap();
    escrever(&save, "pequeno");
    // O save novo é bem menor que o principal, mas isso não quer dizer nada.
    assert!(matches!(c.guardar("celeste", Origem::Automatica), Guardado::Novo(_)));
    let j = c.jogo("celeste");
    assert_eq!((j.perfil.as_str(), j.copias.len()), ("100%", 1));
    assert_eq!(j.outros.iter().map(|o| (o.nome.as_str(), o.copias.len())).collect::<Vec<_>>(), [("", 1)]);
    // O limite das automáticas de um não apaga as do outro.
    backups::aparar(&c.config.destino, "Celeste", "", 0);
    assert_eq!(c.jogo("celeste").copias.len(), 1);
}

#[test]
fn se_a_troca_falhar_o_save_volta() {
    let mut c = Casa::nova();
    let save = c.amb.appdata.join("Celeste/Saves");
    escrever(save.join("0.celeste"), "principal");
    c.trocar("celeste", "Outro").unwrap();
    escrever(save.join("0.celeste"), "outro");
    escrever(save.join("b/1.celeste"), "mais");
    let antes = tudo(&save);

    // Um destino impossível no meio do plano, para falhar já com o save fora do lugar.
    let j = c.jogo("celeste");
    let arquivo = &j.outros[0].ultima().unwrap().arquivo;
    let mut plano = backups::planejar(arquivo, &c.amb, None, &j.saves, |p| j.aceita(&c.amb, p)).unwrap();
    let barreira = c.amb.home.join("arquivo");
    escrever(&barreira, "não é pasta");
    plano.passos[0].pasta = Some(barreira.join("dentro"));
    assert!(backups::trocar_de_save(&c.config.destino, &j.alvo(), &j.saves, &c.amb, Some(&plano)).is_err());
    assert_eq!(tudo(&save), antes);
}

#[test]
fn nome_de_save_nunca_vira_caminho() {
    assert_eq!(backups::nome_de_perfil("../../etc"), Some("etc".into()));
    assert_eq!(backups::nome_de_perfil(" 100%  "), Some("100%".into()));
    assert_eq!(backups::nome_de_perfil("a~b:c"), Some("a b c".into()));
    assert_eq!(backups::nome_de_perfil(" .. / "), None);
    assert_eq!(backups::perfil_do_nome("2026-12-24_10-00-00_automatica~Nova campanha.zip"), "Nova campanha");
    let ruim = backups::perfil_do_nome("2026-12-24_10-00-00~../../x/y.zip");
    assert!(!ruim.contains(['/', '\\']) && !ruim.starts_with('.'), "{ruim}");
}

#[test]
fn save_que_encolheu_ou_zerou_fica_separado() {
    let c = Casa::nova();
    let save = c.amb.appdata.join("Celeste/Saves");
    let bom = "progresso de muitas horas ".repeat(400);
    escrever(save.join("0.celeste"), &bom);
    assert!(matches!(c.guardar("celeste", Origem::Automatica), Guardado::Novo(_)));
    // Crescer ou mudar um pouco é normal.
    escrever(save.join("0.celeste"), &(bom.clone() + "mais"));
    assert!(matches!(c.guardar("celeste", Origem::Automatica), Guardado::Novo(_)));

    for ruim in ["quase nada".to_string(), "\0".repeat(bom.len())] {
        escrever(save.join("0.celeste"), &ruim);
        assert!(matches!(c.guardar("celeste", Origem::Automatica), Guardado::Suspeito(_)));
        // De novo, sem mudança, não vira cópia boa.
        assert!(matches!(c.guardar("celeste", Origem::AoFechar), Guardado::Suspeito(_)));
    }
    let j = c.jogo("celeste");
    assert!(j.suspeita().is_some());
    let boa = j.ultima_boa().unwrap().clone();

    // Muitas cópias ruins nunca empurram a última boa para fora.
    for i in 0..8 {
        escrever(save.join("0.celeste"), &format!("ruim {i}"));
        c.guardar("celeste", Origem::Automatica);
        backups::aparar(&c.config.destino, "Celeste", "", 2);
    }
    let j = c.jogo("celeste");
    assert_eq!(j.ultima_boa(), Some(&boa));
    assert!(j.copias.iter().filter(|c| c.origem.suspeita()).count() <= 2);

    // Voltar ao último bom.
    let plano = backups::planejar(&boa.arquivo, &c.amb, None, &j.saves, |p| j.aceita(&c.amb, p)).unwrap();
    backups::aplicar(&c.config.destino, &j.alvo(), &j.saves, &c.amb, &plano).unwrap();
    assert_eq!(ler(save.join("0.celeste")), bom + "mais");
}

#[test]
fn a_pessoa_pode_dizer_que_o_save_esta_certo() {
    let c = Casa::nova();
    let save = c.amb.appdata.join("Celeste/Saves/0.celeste");
    escrever(&save, &"x".repeat(9000));
    c.guardar("celeste", Origem::Normal);
    escrever(&save, "comecei de novo");
    c.guardar("celeste", Origem::Automatica);
    backups::confiar(c.jogo("celeste").suspeita().unwrap()).unwrap();
    let j = c.jogo("celeste");
    assert!(j.suspeita().is_none());
    assert_eq!(j.copias[0].origem, Origem::Normal);
    assert_eq!(c.guardar("celeste", Origem::Automatica), Guardado::SemMudanca);
}

#[test]
fn save_vai_para_a_pasta_do_jogo_no_outro_computador() {
    let a = Casa::nova();
    escrever(a.amb.appdata.join("Celeste/Saves/0.celeste"), "da ana");
    a.guardar("celeste", Origem::Normal);

    let b = a.outro();
    let jogos = montar(&b.base, &b.config, &b.amb, vec![]);
    let achados = migration::achados(&Base::nova(Vec::new()), &jogos, &[], &BTreeSet::new(), |_| false);
    assert_eq!(achados.len(), 1);
    assert!(matches!(achados[0].fonte, Fonte::Aqui(_)));
    let p = b.preparar("celeste");
    let plano = p.plano.as_ref().unwrap();
    assert_eq!(plano.passos[0].pasta, Some(b.amb.appdata.join("Celeste/Saves")), "a pasta do beto, não a da ana");
    // Os caminhos do teste são de Windows. Fora dele, o save conta como vindo de outro sistema.
    assert!(p.pronto());
    let j = b.jogo("celeste");
    backups::aplicar(&b.config.destino, &j.alvo(), &j.saves, &b.amb, plano).unwrap();
    assert_eq!(ler(b.amb.appdata.join("Celeste/Saves/0.celeste")), "da ana");
    assert_eq!(ler(a.amb.appdata.join("Celeste/Saves/0.celeste")), "da ana");
}

#[test]
fn save_que_ja_existe_no_outro_computador_ganha_copia_e_nao_vem_marcado() {
    let a = Casa::nova();
    escrever(a.amb.appdata.join("Celeste/Saves/0.celeste"), "da ana");
    a.guardar("celeste", Origem::Normal);
    let b = a.outro();
    escrever(b.amb.appdata.join("Celeste/Saves/0.celeste"), "do beto");
    let p = b.preparar("celeste");
    assert_eq!(p.cuidado, Some(Cuidado::JaTemSave));
    assert!(!p.marcado);
    let j = b.jogo("celeste");
    backups::aplicar(&b.config.destino, &j.alvo(), &j.saves, &b.amb, p.plano.as_ref().unwrap()).unwrap();
    assert_eq!(ler(b.amb.appdata.join("Celeste/Saves/0.celeste")), "da ana");
    let antes = b.jogo("celeste").copias.into_iter().find(|c| c.origem == Origem::AntesDeRestaurar).unwrap();
    let mut texto = String::new();
    let mut zip = zip::ZipArchive::new(fs::File::open(antes.arquivo).unwrap()).unwrap();
    zip.by_name("0/0.celeste").unwrap().read_to_string(&mut texto).unwrap();
    assert_eq!(texto, "do beto");
}

#[test]
fn sem_certeza_da_pasta_o_app_pergunta() {
    // O jogo não está instalado no outro computador, e o save fica dentro da pasta dele.
    let a = Casa::nova();
    let pasta = a.amb.home.join("Jogos/Na Pasta");
    escrever(pasta.join("save/1.sav"), "x");
    let instalado = Instalado { nome: "Na Pasta".into(), steam: None, pasta, loja: Some("Pasta"), abrir: None };
    let j = montar(&a.base, &a.config, &a.amb, vec![instalado]).remove(0);
    backups::guardar(&a.config.destino, &j.alvo(), &j.saves, &a.amb, Origem::Normal).unwrap();
    let b = a.outro();
    let mut p = b.preparar("napasta");
    assert!(!p.pronto() && !p.marcado);
    assert_eq!(p.cuidado, Some(Cuidado::SemPasta));
    p.escolher(0, b.amb.home.join("Meus Jogos/Na Pasta/save"));
    assert!(p.pronto() && p.marcado);
}

#[test]
fn outra_conta_no_jogo_vira_palpite() {
    let a = Casa::nova();
    escrever(a.amb.appdata.join("Contas/76561190000000001/s.sav"), "x");
    a.guardar("contas", Origem::Normal);
    let b = a.outro();
    let daqui = b.amb.appdata.join("Contas/76561190000000002");
    escrever(daqui.join("config.ini"), "y");
    let p = b.preparar("contas");
    let passo = &p.plano.as_ref().unwrap().passos[0];
    assert_eq!((passo.pasta.as_ref(), passo.palpite.as_ref()), (None, Some(&daqui)));
    assert!(!p.marcado);
}

#[test]
fn nuvem_sem_nada_em_comum_espera_a_pessoa() {
    let c = Casa::nova();
    escrever(c.amb.appdata.join("Celeste/Saves/0.celeste"), "daqui");
    c.guardar("celeste", Origem::Normal);
    let la: CopiaNaNuvem = serde_json::from_value(serde_json::json!({
        "id": "1", "jogo": "Celeste", "nome": "2020-01-02_03-04-05.zip", "tamanho": 10, "sha256": "", "criado": 0
    }))
    .unwrap();
    let jogos = [c.jogo("celeste")];
    let esperando = migration::sem_nada_em_comum(&Base::nova(Vec::new()), &jogos, std::slice::from_ref(&la));
    assert!(esperando.contains("celeste"));
    let achados = migration::achados(&Base::nova(Vec::new()), &jogos, std::slice::from_ref(&la), &esperando, |_| false);
    assert!(matches!(achados[0].fonte, Fonte::Nuvem(_)));
    assert!(
        migration::achados(&Base::nova(Vec::new()), &jogos, &[la], &esperando, |_| true).is_empty(),
        "jogo removido não volta"
    );

    let nome = jogos[0].copias[0].arquivo.file_name().unwrap().to_string_lossy().into_owned();
    let igual: CopiaNaNuvem = serde_json::from_value(serde_json::json!({
        "id": "2", "jogo": "Celeste", "nome": nome, "tamanho": 10, "sha256": "", "criado": 0
    }))
    .unwrap();
    assert!(migration::sem_nada_em_comum(&Base::nova(Vec::new()), &jogos, &[igual]).is_empty());
}

#[test]
fn jogar_abre_pela_loja_ou_pelo_programa() {
    let t = TempDir::new().unwrap();
    let steam = Jogo { loja: Some("Steam"), steam: Some(620), ..Default::default() };
    assert_eq!(launcher::jeito(&steam), Some(Jeito::Loja("steam://rungameid/620".into())));
    let escolhido = t.path().join("jogo.exe");
    escrever(&escolhido, "");
    let outro = Jogo { abrir: Some(escolhido.clone()), ..steam };
    assert_eq!(launcher::jeito(&outro), Some(Jeito::Programa(escolhido)));
    assert_eq!(launcher::jeito(&Jogo::default()), None);
    // Ter o jogo na lista sem estar instalado não pode mandar a Steam instalar.
    assert_eq!(launcher::jeito(&Jogo { steam: Some(620), ..Default::default() }), None);

    let manifesto = r#"{"DisplayName":"Jogo","InstallLocation":"C:/J","AppName":"Fulano",
        "CatalogNamespace":"abc","CatalogItemId":"def","AppCategories":["games"]}"#;
    escrever(t.path().join("Epic/EpicGamesLauncher/Data/Manifests/1.item"), manifesto);
    let epic = detection::epic(t.path()).remove(0);
    let certo = "com.epicgames.launcher://apps/abc%3Adef%3AFulano?action=launch&silent=true";
    assert_eq!(epic.abrir, Some(Jeito::Loja(certo.into())));
    let ruim = serde_json::json!({ "AppName": "x&calc.exe" });
    assert_eq!(launcher::endereco_da_epic(&ruim), None);
}

/// Deixa um jogo com a nuvem da Steam neste estado, em uma conta.
fn na_steam(c: &Casa, conta: &str, jogos: &[(u32, &str)]) {
    let conta = c.amb.steam[0].join("userdata").join(conta);
    let mut apps = String::new();
    for (id, estado) in jogos {
        escrever(conta.join(format!("{id}/remotecache.vdf")), "");
        apps += &format!("\"{id}\"\n{{\n\"cloud\"\n{{\n\"last_sync_state\"\t\t\"{estado}\"\n}}\n}}\n");
    }
    escrever(conta.join("config/localconfig.vdf"), &vdf(&format!("\"apps\"\n{{\n{apps}}}")));
}

fn vdf(dentro: &str) -> String {
    let abre = "\"Store\"\n{\n\"Software\"\n{\n\"Valve\"\n{\n\"Steam\"\n{\n";
    format!("{abre}{dentro}\n}}\n}}\n}}\n}}\n")
}

/// Anota no `remotecache.vdf` os arquivos como estão agora, com o nome que a Steam usa.
fn enviar_a_steam(c: &Casa, conta: &str, jogo: u32, arquivos: &[(&str, &Path)]) {
    use sha1::{Digest, Sha1};
    let mut texto = format!("\"{jogo}\"\n{{\n\"ChangeNumber\"\t\"5\"\n");
    for (nome, caminho) in arquivos {
        let dados = fs::read(caminho).unwrap();
        let sha: String = Sha1::digest(&dados).iter().map(|b| format!("{b:02x}")).collect();
        texto += &format!(
            "\"{nome}\"\n{{\n\"size\"\t\"{}\"\n\"sha\"\t\"{sha}\"\n\"syncstate\"\t\"1\"\n\"persiststate\"\t\"0\"\n}}\n",
            dados.len()
        );
    }
    escrever(c.amb.steam[0].join(format!("userdata/{conta}/{jogo}/remotecache.vdf")), &(texto + "}\n"));
}

#[test]
fn save_igual_ao_da_steam_e_conferido_arquivo_por_arquivo() {
    let c = Casa::nova();
    let pasta = c.amb.appdata.join("Jogo");
    let nomes: Vec<String> = (1..=20).map(|n| format!("Fase{n}.sav")).collect();
    for n in &nomes {
        escrever(pasta.join(n), &"x".repeat(100));
    }
    let arquivos = || backups::tudo_dos_saves(std::slice::from_ref(&pasta));
    let iguais = || detection::iguais_na_steam(&c.amb.steam[0], 10, &arquivos());
    assert!(!iguais());
    let caminhos: Vec<_> = nomes.iter().map(|n| (format!("%WinAppData%Jogo/{n}"), pasta.join(n))).collect();
    let enviar = |quantos: usize| {
        let lista: Vec<_> = caminhos[..quantos].iter().map(|(n, p)| (n.as_str(), p.as_path())).collect();
        enviar_a_steam(&c, "2", 10, &lista);
    };
    enviar_a_steam(&c, "1", 10, &[]);
    enviar(20);
    assert!(iguais());
    // Uma opção que a Steam não leva não muda nada. Muita coisa de fora, sim.
    escrever(pasta.join("opcoes.ini"), "volume");
    assert!(iguais());
    escrever(pasta.join("Pontos/1.bak"), &"y".repeat(900));
    assert!(!iguais(), "a maior parte só existe aqui");
    fs::remove_dir_all(pasta.join("Pontos")).unwrap();
    // Mesmo tamanho e outro conteúdo: alguém jogou sem a Steam enviar.
    escrever(pasta.join("Fase3.sav"), &"z".repeat(100));
    assert!(!iguais());
    enviar(20);
    assert!(iguais());
    enviar(10);
    assert!(!iguais(), "metade nunca subiu");
}

#[test]
fn nuvem_da_steam_e_percebida() {
    let c = Casa::nova();
    let ids = || {
        let mut ids: Vec<u32> = detection::na_nuvem_da_steam(&c.amb.steam[0]).into_iter().collect();
        ids.sort();
        ids
    };
    assert!(ids().is_empty());
    escrever(c.amb.steam[0].join("userdata/1/30/remotecache.vdf"), "");
    assert!(ids().is_empty(), "a anotação sozinha não prova nada");
    na_steam(
        &c,
        "1",
        &[(620, "synchronized"), (440, "synchronized"), (10, "changeslocally"), (20, "conflictingchanges")],
    );
    assert_eq!(ids(), [440, 620]);

    // Outra conta com o mesmo jogo atrasado: o save pode ser dela.
    na_steam(&c, "2", &[(440, "changesincloud"), (50, "synchronized")]);
    assert_eq!(ids(), [50, 620]);

    // Nuvem desligada em um jogo e na conta toda.
    let ajustes = c.amb.steam[0].join("userdata/1/7/remote/sharedconfig.vdf");
    escrever(&ajustes, &vdf("\"CloudEnabled\"\t\t\"1\""));
    assert_eq!(ids(), [50, 620]);
    escrever(&ajustes, &vdf("\"apps\"\n{\n\"620\"\n{\n\"cloudenabled\"\t\t\"0\"\n}\n}"));
    assert_eq!(ids(), [50]);
    escrever(&ajustes, &vdf("\"CloudEnabled\"\t\t\"0\""));
    assert_eq!(ids(), [50]);
}

/// Um Discord de mentira: guarda o que recebeu e responde sempre "certo".
#[derive(Clone, Default)]
struct Falso(Arc<Mutex<Vec<u8>>>, Arc<Mutex<Vec<u8>>>);

impl Write for Falso {
    fn write(&mut self, dados: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend(dados);
        let mut volta = self.1.lock().unwrap();
        // Antes de cada resposta, um sinal de vida, que o app também precisa atender.
        for tipo in [3u32, 1] {
            volta.extend(tipo.to_le_bytes());
            volta.extend(2u32.to_le_bytes());
            volta.extend(b"{}");
        }
        Ok(dados.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for Falso {
    fn read(&mut self, saida: &mut [u8]) -> io::Result<usize> {
        let mut volta = self.1.lock().unwrap();
        let n = saida.len().min(volta.len());
        saida[..n].copy_from_slice(&volta[..n]);
        volta.drain(..n);
        Ok(n)
    }
}

#[test]
fn discord_recebe_o_jogo_aberto() {
    let falso = Falso::default();
    let (envio, pedidos) = mpsc::channel();
    let dele = falso.clone();
    std::thread::spawn(move || discord::trabalhar(&pedidos, move || Ok(dele.clone())));
    let atividade = Atividade {
        jogo: Some("Celeste".into()),
        linhas: vec!["42 h de jogo".into()],
        imagem: Some("https://exemplo/capa.jpg".into()),
        desde: Some(1_700_000_000),
    };
    envio.send(Some(atividade)).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    let bytes = falso.0.lock().unwrap().clone();
    let mut mensagens = Vec::new();
    let mut resto = &bytes[..];
    while resto.len() >= 8 {
        let numero = |i: usize| u32::from_le_bytes(resto[i..i + 4].try_into().unwrap());
        let (tipo, fim) = (numero(0), 8 + numero(4) as usize);
        mensagens.push((tipo, serde_json::from_slice::<serde_json::Value>(&resto[8..fim]).unwrap()));
        resto = &resto[fim..];
    }
    assert_eq!(mensagens[0].0, 0);
    assert_eq!(mensagens[0].1["v"], 1);
    let (_, pedido) = mensagens.iter().find(|(tipo, _)| *tipo == 1).unwrap();
    assert_eq!(pedido["cmd"], "SET_ACTIVITY");
    let a = &pedido["args"]["activity"];
    assert_eq!(a["name"], "Celeste");
    assert_eq!(a["details"], "42 h de jogo");
    assert!(a.get("state").is_none());
    assert_eq!(a["timestamps"]["start"], 1_700_000_000);
    assert_eq!(a["assets"]["large_image"], "https://exemplo/capa.jpg");
    assert_eq!(a["assets"]["small_image"], "saveplus");
}

#[test]
fn copia_de_outro_save_nao_se_mistura_ao_restaurar() {
    let mut c = Casa::nova();
    let save = c.amb.appdata.join("Celeste/Saves");
    escrever(save.join("a.sav"), "principal");
    c.trocar("celeste", "B").unwrap();
    escrever(save.join("b.sav"), "do B");
    let j = c.jogo("celeste");
    let arquivo: PathBuf = j.outros[0].ultima().unwrap().arquivo.clone();
    let plano = backups::planejar(&arquivo, &c.amb, None, &j.saves, |p| j.aceita(&c.amb, p)).unwrap();
    assert_eq!(plano.perfil, "");
    backups::aplicar(&c.config.destino, &j.alvo(), &j.saves, &c.amb, &plano).unwrap();
    assert_eq!(tudo(&save), [("a.sav".to_string(), "principal".to_string())]);
}

#[test]
fn discord_recebe_a_capa_grande() {
    use saveplus_core::covers::{Enderecos, endereco_da_capa};
    let com = |capa: &str| Enderecos { capa: Some(capa.into()), ..Default::default() };
    assert!(endereco_da_capa(7, &Enderecos::default()).ends_with("/7/library_600x900_2x.jpg"));
    assert!(endereco_da_capa(7, &com("ab/library_capsule.jpg")).ends_with("/7/ab/library_capsule_2x.jpg"));
    assert!(endereco_da_capa(7, &com("portrait.png")).ends_with("/7/portrait.png"));
}

fn instalado(c: &Casa, loja: &'static str) -> Instalado {
    let pasta = c.amb.home.join("jogos/Celeste");
    Instalado {
        nome: "Celeste".into(),
        pasta,
        steam: (loja == "Steam").then_some(504230),
        loja: Some(loja),
        abrir: None,
    }
}

/// O save fica com a loja só quando há sinal de que ela cuida dele neste computador.
#[test]
fn save_na_nuvem_da_loja_fica_fora_do_backup() {
    let mut c = Casa::nova();
    c.base = Base::nova(vec![Entrada {
        nome: "Celeste".into(),
        steam: Some(504230),
        caminhos: vec!["<winAppData>/Celeste/Saves".into()],
        na_nuvem: Lojas(1 | 2 | 4),
        ..Default::default()
    }]);
    escrever(c.amb.appdata.join("Celeste/Saves/0.celeste"), "fase 1");
    let com = |c: &Casa, i: Vec<Instalado>| {
        montar(&c.base, &c.config, &c.amb, i).into_iter().find(|j| j.chave == "celeste").unwrap().com_a_loja
    };
    assert_eq!(com(&c, vec![instalado(&c, "Steam")]), None, "a Steam nunca sincronizou aqui");
    assert_eq!(com(&c, vec![]), None);
    assert_eq!(com(&c, vec![instalado(&c, "Epic")]), Some("Epic"));
    assert_eq!(com(&c, vec![instalado(&c, "GOG")]), None, "sem o Galaxy, o GOG não sincroniza");
    fs::create_dir_all(c.amb.programdata.join("GOG.com/Galaxy/storage")).unwrap();
    assert_eq!(com(&c, vec![instalado(&c, "GOG")]), Some("GOG"));

    na_steam(&c, "1", &[(504230, "synchronized")]);
    assert_eq!(com(&c, vec![instalado(&c, "Steam")]), None, "sincronizado, mas sem o save daqui");
    let save = c.amb.appdata.join("Celeste/Saves/0.celeste");
    enviar_a_steam(&c, "1", 504230, &[("Saves/0.celeste", &save)]);
    assert_eq!(com(&c, vec![instalado(&c, "Steam")]), Some("Steam"));
    assert_eq!(com(&c, vec![]), Some("Steam"), "desinstalado");
    assert_eq!(com(&c, vec![instalado(&c, saveplus_core::library::POR_FORA)]), None, "a cópia de fora não é da loja");

    // A pessoa manda mais, em um jogo ou em todos.
    let jogo = |c: &Casa| montar(&c.base, &c.config, &c.amb, vec![instalado(c, "Steam")]).remove(0);
    assert!(jogo(&c).dispensa());
    c.config.jogos.insert("celeste".into(), AjusteJogo { mesmo_assim: true, ..Default::default() });
    assert!(!jogo(&c).dispensa());
    c.config.jogos.clear();
    c.config.tambem_com_a_loja = true;
    assert!(!jogo(&c).dispensa());
}

/// O caso que tirou da nuvem jogos que ninguém mais guardava: a Steam tem nuvem para o jogo, e a cópia é de fora dela.
#[test]
fn da_nuvem_so_sai_o_que_a_loja_guarda() {
    let mut c = Casa::nova();
    let jogo = |nome: &'static str, steam, caminho: &'static str| Entrada {
        nome: nome.into(),
        steam: Some(steam),
        caminhos: vec![caminho.into()],
        na_nuvem: Lojas(1),
        ..Default::default()
    };
    c.base = Base::nova(vec![
        jogo("Celeste", 504230, "<winAppData>/Celeste/Saves"),
        jogo("Hades", 1145360, "<winDocuments>/Hades"),
        jogo("Risk of Rain 2", 632360, "<winPublic>/Documents/Qualquer/632360/Saves"),
    ]);
    c.amb.publico = c.amb.home.parent().unwrap().join("Public");
    escrever(c.amb.appdata.join("Celeste/Saves/0.celeste"), "fase 1");
    escrever(c.amb.documentos.join("Hades/Profile1.sav"), "sala");
    escrever(c.amb.publico.join("Documents/Qualquer/632360/Saves/perfil.xml"), "moedas");
    // A Steam já sincronizou os três algum dia. O Hades de agora foi instalado por fora.
    na_steam(&c, "1", &[(504230, "synchronized"), (1145360, "synchronized"), (632360, "synchronized")]);
    enviar_a_steam(&c, "1", 504230, &[("Saves/0.celeste", &c.amb.appdata.join("Celeste/Saves/0.celeste"))]);
    // O Risk of Rain 2 tem na nuvem o save de outra cópia, com o mesmo nome.
    escrever(c.amb.home.join("outro.xml"), "zerado");
    enviar_a_steam(&c, "1", 632360, &[("UserProfiles/perfil.xml", &c.amb.home.join("outro.xml"))]);
    let de_fora = Instalado { nome: "Hades".into(), ..instalado(&c, saveplus_core::library::POR_FORA) };
    let jogos = |c: &Casa| montar(&c.base, &c.config, &c.amb, vec![de_fora.clone()]);
    for j in jogos(&c) {
        backups::guardar(&c.config.destino, &j.alvo(), &j.saves, &c.amb, Origem::Normal).unwrap();
    }
    let na_nuvem = |nome: &str| CopiaNaNuvem {
        id: nome.into(),
        jogo: nome.into(),
        nome: "2026-12-24_01-30-00.zip".into(),
        tamanho: 10,
        sha256: String::new(),
        criado: 0,
    };
    let copias = ["Celeste", "Hades", "Risk of Rain 2"].map(na_nuvem);
    let linhas = cloud_space::ocupado(&c.base, &jogos(&c), &c.config.destino, &copias);
    let saem: Vec<_> = linhas.iter().filter(|l| l.sai || l.dispensavel()).map(|l| l.nome.as_str()).collect();
    assert_eq!(saem, ["Celeste"]);

    // Os três saíram com a versão antiga: só os dois sem prova voltam, e um que ainda está lá não precisa.
    for chave in ["celeste", "hades", "riskofrain2"] {
        c.config.jogos.insert(chave.into(), AjusteJogo { so_aqui: true, ..Default::default() });
    }
    let voltam = |copias: &[CopiaNaNuvem]| {
        let mut nomes: Vec<_> = cloud_space::sem_nuvem(&c.base, &jogos(&c), copias).into_iter().map(|f| f.nome).collect();
        nomes.sort();
        nomes
    };
    assert_eq!(voltam(&[]), ["Hades", "Risk of Rain 2"]);
    assert_eq!(voltam(&copias[1..2]), ["Risk of Rain 2"]);
}

#[test]
fn reenvio_separa_jogos_da_steam_dos_instalados_por_fora() {
    let mut c = Casa::nova();
    let entrada = |nome: &'static str, steam, caminho: &'static str| Entrada {
        nome: nome.into(),
        steam: Some(steam),
        caminhos: vec![caminho.into()],
        na_nuvem: Lojas(1),
        ..Default::default()
    };
    c.base = Base::nova(vec![
        entrada("Enigma of Fear", 1507580, "<winAppData>/Enigma"),
        entrada("Silent Hill 2", 2124490, "<winAppData>/SilentHill2/76561197960271872"),
        entrada("Risk of Rain 2", 632360, "<winPublic>/Documents/OnlineFix/632360/Saves"),
        entrada("Resident Evil 3", 952060, "<winAppData>/Steam/userdata/1/952060/remote"),
    ]);
    c.amb.publico = c.amb.home.parent().unwrap().join("Public");
    c.amb.steam = vec![c.amb.appdata.join("Steam")];

    escrever(c.amb.appdata.join("Enigma/save.dat"), &"a".repeat(200));
    escrever(c.amb.appdata.join("SilentHill2/76561197960271872/save.dat"), &"b".repeat(50));
    escrever(c.amb.publico.join("Documents/OnlineFix/632360/Saves/save.xml"), &"c".repeat(100));
    let re3_save = c.amb.appdata.join("Steam/userdata/1/952060/remote/data000.bin");
    escrever(&re3_save, &"d".repeat(80));

    // Conta Steam real (id 1) jogou Enigma of Fear por 4170 min e tem RE3 no próprio userdata/remote.
    let localconfig = vdf(
        "\"apps\"\n{\n\"1507580\"\n{\n\"Playtime\"\t\"4170\"\n}\n\"952060\"\n{\n\"Playtime\"\t\"400\"\n}\n}",
    );
    escrever(c.amb.steam[0].join("userdata/1/config/localconfig.vdf"), &localconfig);
    enviar_a_steam(&c, "1", 952060, &[("data000.bin", &re3_save)]);

    let jogos = montar(&c.base, &c.config, &c.amb, vec![]);
    for j in &jogos {
        backups::guardar(&c.config.destino, &j.alvo(), &j.saves, &c.amb, Origem::Normal).unwrap();
        c.config.jogos.insert(j.chave.clone(), AjusteJogo { so_aqui: true, ..Default::default() });
    }
    let jogos = montar(&c.base, &c.config, &c.amb, vec![]);
    // RE3 está dentro do userdata da Steam com remotecache batendo: já conta como nuvem da loja.
    let re3 = jogos.iter().find(|j| j.nome == "Resident Evil 3").unwrap();
    assert_eq!(re3.com_a_loja, Some("Steam"));

    let fora = cloud_space::sem_nuvem(&c.base, &jogos, &[]);
    let resumo: Vec<(&str, bool)> = fora.iter().map(|f| (f.nome.as_str(), f.da_steam)).collect();
    // Instalados por fora vêm primeiro (da_steam = false); Enigma of Fear (jogado na Steam) vem separado no fim.
    assert_eq!(resumo, [("Risk of Rain 2", false), ("Silent Hill 2", false), ("Enigma of Fear", true)]);
}

#[test]
fn backup_leva_so_o_save() {
    let c = Casa::nova();
    let pasta = c.amb.appdata.join("Celeste/Saves");
    escrever(pasta.join("0.celeste"), "fase 1");
    escrever(pasta.join("Mods/grande.bin"), &"m".repeat(5000));
    escrever(pasta.join("perfil/Cache/x"), "x");
    escrever(pasta.join("perfil/1.dat"), "p");
    escrever(pasta.join("Player.log"), "linha");
    let jogo = c.jogo("celeste");
    assert_eq!(jogo.tamanho, 7, "o tamanho mostrado é o do save");
    c.guardar("celeste", Origem::Normal);
    let copia = c.jogo("celeste").copias.remove(0);
    let zip = zip::ZipArchive::new(fs::File::open(&copia.arquivo).unwrap()).unwrap();
    let nomes: Vec<_> = zip.file_names().flatten().filter(|n| !n.contains("_meus-saves")).collect();
    assert_eq!(nomes.len(), 2, "{nomes:?}");

    // Se só há disso, é melhor levar do que ficar sem nada.
    let outra = c.amb.appdata.join("Contas/1/logs/unico.txt");
    escrever(&outra, "tudo");
    assert_eq!(c.jogo("contas").tamanho, 4);
}
