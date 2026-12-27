use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use saveplus_core::database::{Base, Entrada};
use saveplus_core::library::montar;
use saveplus_core::paths::{Ambiente, combina};
use saveplus_core::catalog::Catalogo;
use saveplus_core::config::{self, AjusteJogo, Config};
use saveplus_core::backups::{self, Alvo, Guardado, Origem};
use saveplus_core::detection;
use saveplus_core::watcher::{Cena, Evento, Vigia};
use tempfile::TempDir;

fn pc(raiz: &Path) -> Ambiente {
    let home = raiz.join("Users/ana");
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
    for p in [&amb.appdata, &amb.local_appdata, &amb.documentos, &amb.programdata, &amb.steam[0]] {
        fs::create_dir_all(p).unwrap();
    }
    amb
}

fn escrever(caminho: impl AsRef<Path>, texto: &str) {
    fs::create_dir_all(caminho.as_ref().parent().unwrap()).unwrap();
    fs::write(caminho, texto).unwrap();
}

fn ler(caminho: impl AsRef<Path>) -> String {
    fs::read_to_string(caminho).unwrap()
}

fn alvo(nome: &str) -> Alvo<'_> {
    Alvo { nome, steam: None, pasta: None, perfil: "", ignorados: &[] }
}

fn zip_com(arquivo: &Path, itens: &[(&str, &str)]) {
    let mut z = zip::ZipWriter::new(fs::File::create(arquivo).unwrap());
    for (nome, texto) in itens {
        z.start_file(*nome, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(texto.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn base_embutida_abre_e_busca() {
    let base = Base::embutida();
    assert!(base.jogos.len() > 50_000);
    assert_eq!(base.buscar("stardew valley", 5)[0].nome, "Stardew Valley");
    assert_eq!(base.buscar("hollow kni", 5)[0].nome, "Hollow Knight");
    assert_eq!(base.por_steam(1245620).unwrap().nome, "Elden Ring");
    assert!(base.buscar("  ", 5).is_empty());
}

#[test]
fn curingas() {
    assert!(combina("*.sav", "Slot1.SAV"));
    assert!(combina("user*.dat", "user1.dat"));
    assert!(combina("sa?e*", "save"));
    assert!(!combina("*.sav", "slot.bak"));
    assert!(!combina("a", "ab"));
}

#[test]
fn expande_so_o_que_existe_e_recusa_pastas_genericas() {
    let t = TempDir::new().unwrap();
    let amb = pc(t.path());
    escrever(amb.appdata.join("EldenRing/7656/ER.sl2"), "x");
    assert_eq!(amb.expandir("<winAppData>/EldenRing/<storeUserId>", None), [amb.appdata.join("EldenRing/7656")]);
    assert!(amb.expandir("<winAppData>/Nada", None).is_empty());
    fs::create_dir_all(amb.documentos.join("My Games")).unwrap();
    for ruim in [
        "<winDocuments>",
        "<winDocuments>/My Games",
        "<home>/AppData",
        "<winAppData>/*",
        "<winAppData>/../x",
        "C:/x",
        "<base>/save",
    ] {
        assert!(amb.expandir(ruim, None).is_empty(), "{ruim}");
    }
    let jogo = t.path().join("Jogos/X");
    escrever(jogo.join("a/b/fim.sav"), "x");
    assert_eq!(amb.expandir("<base>/**/*.sav", Some(&jogo)), [jogo.join("a/b/fim.sav")]);
}

#[test]
fn guarda_so_quando_muda_e_restaura_em_outro_pc() {
    let t = TempDir::new().unwrap();
    let destino = t.path().join("nuvem");
    let a = pc(&t.path().join("pc-a"));
    let pasta_sv = |amb: &Ambiente| {
        if cfg!(target_os = "macos") {
            amb.home.join(".config/StardewValley/Saves")
        } else {
            amb.appdata.join("StardewValley/Saves")
        }
    };
    let save = pasta_sv(&a);
    escrever(save.join("Fazenda/dados"), "ano 1");
    escrever(save.join("ação.txt"), "acentos");
    let sv = alvo("Stardew Valley");

    let primeiro = backups::guardar(&destino, &sv, std::slice::from_ref(&save), &a, Origem::Normal).unwrap();
    assert!(matches!(primeiro, Guardado::Novo(_)));
    assert_eq!(
        backups::guardar(&destino, &sv, std::slice::from_ref(&save), &a, Origem::Normal).unwrap(),
        Guardado::SemMudanca
    );
    escrever(save.join("Fazenda/dados"), "ano 2");
    backups::guardar(&destino, &sv, std::slice::from_ref(&save), &a, Origem::Normal).unwrap();
    let copias = backups::listar(&destino, "Stardew Valley");
    assert_eq!(copias.len(), 2);

    // No outro PC, a lista vem da pasta das cópias e o save vai para o lugar certo.
    let b = pc(&t.path().join("pc-b"));
    let base = Base::embutida();
    let config = Config { destino: destino.clone(), ..Default::default() };
    let jogos = montar(&base, &config, &b, vec![]);
    assert_eq!(jogos.len(), 1, "{jogos:#?}");
    assert_eq!(jogos[0].copias.len(), 2);
    let plano = backups::planejar(&copias[0].arquivo, &b, None, &[], |p| jogos[0].aceita(&b, p)).unwrap();
    assert!(plano.pronto());
    assert_eq!(backups::restaurar(&destino, &sv, &[], &b, &plano).unwrap(), 2);
    let novo = pasta_sv(&b);
    assert_eq!(ler(novo.join("Fazenda/dados")), "ano 2");
    assert_eq!(ler(novo.join("ação.txt")), "acentos");
    assert_eq!(backups::listar(&destino, "Stardew Valley").len(), 2, "não havia nada para guardar antes");
}

#[test]
fn restaurar_guarda_o_save_atual_antes() {
    let t = TempDir::new().unwrap();
    let (destino, amb) = (t.path().join("copias"), pc(t.path()));
    let save = amb.documentos.join("Jogo Caseiro");
    escrever(save.join("s.dat"), "velho");
    let j = alvo("Jogo Caseiro");
    let Guardado::Novo(zip) = backups::guardar(&destino, &j, std::slice::from_ref(&save), &amb, Origem::Normal).unwrap()
    else {
        panic!()
    };
    escrever(save.join("s.dat"), "novo");
    escrever(save.join("extra.dat"), "fica");
    let plano = backups::planejar(&zip, &amb, None, &[], |p| p.starts_with(&save)).unwrap();
    backups::restaurar(&destino, &j, std::slice::from_ref(&save), &amb, &plano).unwrap();
    assert_eq!(ler(save.join("s.dat")), "velho");
    assert_eq!(ler(save.join("extra.dat")), "fica");

    let copias = backups::listar(&destino, "Jogo Caseiro");
    let antes = copias.iter().find(|c| c.origem == Origem::AntesDeRestaurar).expect("cópia de segurança");
    let plano = backups::planejar(&antes.arquivo, &amb, None, &[], |p| p.starts_with(&save)).unwrap();
    backups::restaurar(&destino, &j, std::slice::from_ref(&save), &amb, &plano).unwrap();
    assert_eq!(ler(save.join("s.dat")), "novo");
}

#[test]
fn so_os_arquivos_pedidos_entram_na_copia() {
    let t = TempDir::new().unwrap();
    let (destino, amb) = (t.path().join("copias"), pc(t.path()));
    let pasta = amb.home.join("AppData/LocalLow/Team Cherry/Hollow Knight");
    escrever(pasta.join("user1.dat"), "1");
    escrever(pasta.join("user2.dat"), "2");
    escrever(pasta.join("output_log.txt"), "log");
    let saves = amb.expandir("<home>/AppData/LocalLow/Team Cherry/Hollow Knight/*.dat", None);
    let Guardado::Novo(zip) = backups::guardar(&destino, &alvo("Hollow Knight"), &saves, &amb, Origem::Normal).unwrap()
    else {
        panic!()
    };
    let plano = backups::planejar(&zip, &amb, None, &[], |_| true).unwrap();
    assert_eq!(plano.passos.len(), 1);
    assert_eq!(plano.passos[0].arquivos, ["user1.dat", "user2.dat"]);
}

#[test]
fn copia_maliciosa_nao_escolhe_para_onde_vai() {
    let t = TempDir::new().unwrap();
    let (destino, amb) = (t.path().join("copias"), pc(t.path()));
    let base = Base::embutida();
    let config = Config {
        destino: destino.clone(),
        jogos: [(
            "stardewvalley".into(),
            AjusteJogo { nome: "Stardew Valley".into(), adicionado: true, ..Default::default() },
        )]
        .into(),
        ..Default::default()
    };
    let jogo = montar(&base, &config, &amb, vec![]).remove(0);
    let plano = |raiz: &str, item: &str| {
        let zip = t.path().join("mau.zip");
        let ficha = format!(r#"{{"versao":1,"jogo":"x","steam":null,"raizes":["{raiz}"]}}"#);
        zip_com(&zip, &[("_meus-saves.json", &ficha), (item, "oi")]);
        backups::planejar(&zip, &amb, None, &[], |p| jogo.aceita(&amb, p))
    };
    let raiz_sv = if cfg!(target_os = "macos") {
        "<home>/.config/StardewValley/Saves"
    } else {
        "<winAppData>/StardewValley/Saves"
    };
    assert!(plano(raiz_sv, "0/a").unwrap().pronto());
    let inicio = "<winAppData>/Microsoft/Windows/Start Menu/Programs/Startup";
    let p = plano(inicio, "0/a.bat").unwrap();
    assert!(!p.pronto());
    assert_eq!(p.executaveis, ["a.bat"]);
    assert!(backups::restaurar(&destino, &alvo("x"), &[], &amb, &p).is_err());
    assert!(!plano(&format!("{raiz_sv}/../.."), "0/a").unwrap().pronto());
    for item in ["0/../../a", "0//a", "/a", "0/C:/a", "0/..\\\\a", "0/.. /a", "0/. ./a", "0/ /a", "9/a"] {
        assert!(plano(raiz_sv, item).is_err(), "{item}");
    }
}

#[test]
fn importa_zip_comum_e_pasta() {
    let t = TempDir::new().unwrap();
    let (destino, amb) = (t.path().join("copias"), pc(t.path()));
    let j = alvo("Jogo");
    let zip = t.path().join("baixado.zip");
    zip_com(&zip, &[("save/slot1.sav", "um"), ("save/slot2.sav", "dois")]);
    let guardado = backups::importar(&destino, &j, &zip).unwrap();
    let mut plano = backups::planejar(&guardado, &amb, None, &[], |_| true).unwrap();
    assert!(!plano.pronto(), "sem pasta de origem, a pessoa escolhe");
    plano.passos[0].pasta = Some(amb.documentos.join("Jogo"));
    assert_eq!(backups::restaurar(&destino, &j, &[], &amb, &plano).unwrap(), 2);
    assert_eq!(ler(amb.documentos.join("Jogo/save/slot2.sav")), "dois");

    let pasta = t.path().join("solta");
    escrever(pasta.join("a/b.sav"), "x");
    backups::importar(&destino, &j, &pasta).unwrap();
    assert_eq!(backups::listar(&destino, "Jogo").len(), 2);
    let texto = t.path().join("nao.zip");
    fs::write(&texto, "isto não é zip").unwrap();
    assert!(backups::importar(&destino, &j, &texto).is_err());
}

#[test]
fn recusa_arquivo_que_enche_o_disco_e_backup_criptografado() {
    let t = TempDir::new().unwrap();
    let destino = t.path().join("copias");
    let j = alvo("Jogo");

    // Zeros se comprimem mil vezes: pouco no disco, muito ao abrir.
    let bomba = t.path().join("bomba.zip");
    {
        let mut z = zip::ZipWriter::new(fs::File::create(&bomba).unwrap());
        z.start_file("a.sav", zip::write::SimpleFileOptions::default().large_file(true)).unwrap();
        std::io::copy(&mut std::io::Read::take(std::io::repeat(0), (1 << 30) + 1), &mut z).unwrap();
        z.finish().unwrap();
    }
    assert!(backups::importar(&destino, &j, &bomba).unwrap_err().contains("espaço demais"));

    let fechado = t.path().join("fechado.zip");
    zip_com(&fechado, &[("_cifrado.bin", "SP01...")]);
    assert!(backups::importar(&destino, &j, &fechado).unwrap_err().contains("não está corrompido"));
    assert!(backups::receber(&destino, &j, &fechado, "2026-01-02_03-04-05.zip").unwrap_err().contains("criptografado"));
    assert!(backups::listar(&destino, "Jogo").is_empty());
}

#[test]
fn copia_estragada_nao_toca_no_save() {
    let t = TempDir::new().unwrap();
    let (destino, amb) = (t.path().join("copias"), pc(t.path()));
    let save = amb.documentos.join("J");
    let conteudo: String = (0..5000).map(|n| format!("{n} ")).collect();
    escrever(save.join("s.dat"), &conteudo);
    let Guardado::Novo(zip) =
        backups::guardar(&destino, &alvo("J"), std::slice::from_ref(&save), &amb, Origem::Normal).unwrap()
    else {
        panic!()
    };
    let plano = backups::planejar(&zip, &amb, None, &[], |_| true).unwrap();
    let mut dados = fs::read(&zip).unwrap();
    let meio = dados.len() / 2;
    dados[meio] ^= 0xff;
    fs::write(&zip, dados).unwrap();
    escrever(save.join("s.dat"), "intacto");
    assert!(backups::restaurar(&destino, &alvo("J"), std::slice::from_ref(&save), &amb, &plano).is_err());
    assert_eq!(ler(save.join("s.dat")), "intacto");
}

#[test]
fn acha_jogos_da_steam_epic_e_pastas() {
    let t = TempDir::new().unwrap();
    let amb = pc(t.path());
    let outra = t.path().join("D/SteamLibrary");
    fs::create_dir_all(&outra).unwrap();
    let vdf = format!(
        "\"libraryfolders\"\n{{\n\"0\"\n{{\n\t\"path\"\t\t\"{}\"\n}}\n}}",
        outra.display().to_string().replace('\\', "\\\\")
    );
    escrever(amb.steam[0].join("steamapps/libraryfolders.vdf"), &vdf);
    escrever(
        outra.join("steamapps/appmanifest_367520.acf"),
        "\"AppState\"\n{\n\t\"appid\"\t\t\"367520\"\n\t\"name\"\t\t\"Hollow Knight\"\n\t\"installdir\"\t\t\"Hollow Knight\"\n}",
    );
    escrever(
        outra.join("steamapps/appmanifest_228980.acf"),
        "\"appid\" \"228980\"\n\"name\" \"Steamworks Common Redistributables\"\n\"installdir\" \"x\"",
    );
    let bibliotecas = detection::com_bibliotecas(&amb.steam[0]);
    assert_eq!(bibliotecas.len(), 2);
    let jogos = detection::steam(&bibliotecas);
    assert_eq!(jogos.len(), 1);
    assert_eq!(jogos[0].steam, Some(367520));

    escrever(
        amb.programdata.join("Epic/EpicGamesLauncher/Data/Manifests/a.item"),
        r#"{"DisplayName":"Celeste","InstallLocation":"D:/Epic/Celeste","AppCategories":["public","games"]}"#,
    );
    assert_eq!(detection::epic(&amb.programdata)[0].nome, "Celeste");

    let base = Base::embutida();
    let pastas = t.path().join("Jogos");
    fs::create_dir_all(pastas.join("Undertale")).unwrap();
    fs::create_dir_all(pastas.join("pasta qualquer 123")).unwrap();
    let achados = detection::em_pastas(&[pastas], &base);
    assert_eq!(achados.len(), 1);
    assert_eq!(achados[0].nome, "Undertale");
}

#[test]
fn lista_junta_fontes_sem_repetir() {
    let t = TempDir::new().unwrap();
    let amb = pc(t.path());
    escrever(amb.local_appdata.join("UNDERTALE/file0"), "x");
    let manual = t.path().join("emulador/saves");
    escrever(manual.join("a.srm"), "x");
    let e = |nome: &'static str, caminho: &'static str| Entrada {
        nome: nome.into(),
        caminhos: vec![caminho.into()],
        ..Default::default()
    };
    let base = Base::nova(vec![
        e("Undertale", "<winLocalAppData>/UNDERTALE"),
        e("Undertale Demo", "<winLocalAppData>/UNDERTALE"),
        e("Outro", "<winAppData>/Outro"),
    ]);
    let config = Config {
        destino: t.path().join("copias"),
        jogos: [(
            "meujogo".into(),
            AjusteJogo { nome: "Meu Jogo".into(), adicionado: true, saves: vec![manual.clone()], ..Default::default() },
        )]
        .into(),
        ..Default::default()
    };
    let jogos = montar(&base, &config, &amb, vec![]);
    let nomes: Vec<_> = jogos.iter().map(|j| &*j.nome).collect();
    assert_eq!(nomes, ["Meu Jogo", "Undertale"]);
    assert_eq!(jogos[0].saves, [manual]);
}

#[test]
fn nomes_de_pasta() {
    assert_eq!(backups::nome_de_pasta("Hades II"), "Hades II");
    let a = backups::nome_de_pasta("NieR: Automata");
    assert!(a.starts_with("NieR Automata ("));
    assert_ne!(a, backups::nome_de_pasta("NieR? Automata"));
    for ruim in ["CON", "...", "", "COM1", "../../x"] {
        let n = backups::nome_de_pasta(ruim);
        assert!(n.contains('(') && !n.contains(['/', '\\']), "{n}");
    }
}

#[test]
fn ajustes_gravam_e_arquivo_estragado_nao_se_perde() {
    let t = TempDir::new().unwrap();
    let arquivo = t.path().join("x/config.json");
    let c = Config { destino: PathBuf::from("/tmp/abc"), ..Default::default() };
    c.gravar(&arquivo).unwrap();
    assert_eq!(Config::ler(&arquivo).0.destino, c.destino);
    fs::write(&arquivo, "{ ruim").unwrap();
    assert!(Config::ler(&arquivo).1.is_some());
    assert!(t.path().join("x/config.estragado.json").exists());
}

#[test]
fn avisa_quando_o_save_mudou_depois_da_copia() {
    let t = TempDir::new().unwrap();
    let (destino, amb) = (t.path().join("copias"), pc(t.path()));
    let save = if cfg!(target_os = "macos") {
        amb.home.join("Library/Application Support/com.tobyfox.undertale/file0")
    } else {
        amb.local_appdata.join("UNDERTALE/file0")
    };
    escrever(&save, "1");
    let base = Base::embutida();
    let config = Config { destino: destino.clone(), ..Default::default() };
    let jogo = || montar(&base, &config, &amb, vec![]).into_iter().find(|j| j.nome == "Undertale").unwrap();
    assert!(!jogo().mudou(), "sem cópia, não há com o que comparar");
    backups::guardar(&destino, &alvo("Undertale"), &jogo().saves, &amb, Origem::Normal).unwrap();
    assert!(!jogo().mudou());
    let depois = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    fs::File::options().write(true).open(&save).unwrap().set_modified(depois).unwrap();
    assert!(jogo().mudou());
    let mut conferido = jogo();
    conferido.conferido = conferido.mexido;
    assert!(!conferido.mudou());
}

#[test]
fn catalogo_abre() {
    let c = Catalogo::embutido();
    assert!(c.jogos.len() > 9000);
    assert!(c.por_steam(292030).unwrap().nome.starts_with("The Witcher 3"));
    assert!(c.posicao(1091500) < c.posicao(c.jogos[5000].steam));
}

#[test]
fn pastas_do_mac() {
    let raiz = TempDir::new().unwrap();
    let home = raiz.path().join("Users/ana");
    let save = home.join("Library/Application Support/Jogo/saves");
    escrever(save.join("1.sav"), "a");
    // No Mac só a pasta da pessoa é conhecida. As do Windows ficam vazias e não podem casar com nada.
    let amb = Ambiente { home: home.clone(), ..Default::default() };
    assert_eq!(amb.expandir("<home>/Library/Application Support/Jogo/saves", None), std::slice::from_ref(&save));
    assert!(amb.expandir("<winAppData>/Jogo", None).is_empty());
    assert!(amb.ampla_demais(&home.join("Library/Application Support")));
    assert!(amb.ampla_demais(&home.join("Library")));
    assert!(!amb.ampla_demais(&save));
}

#[test]
fn nome_novo_mantem_a_pasta_de_copias_antiga() {
    let raiz = TempDir::new().unwrap();
    assert_eq!(config::pasta_das_copias(raiz.path()), raiz.path().join(saveplus_core::NOME));
    let antiga = raiz.path().join("Meus Saves");
    fs::create_dir(&antiga).unwrap();
    assert_eq!(config::pasta_das_copias(raiz.path()), antiga);
}

#[test]
fn jogos_de_nome_quase_igual_ficam_separados() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let destino = raiz.path().join("copias");
    let entrada = |nome: &'static str, steam, pasta: &str| Entrada {
        nome: nome.into(),
        steam: Some(steam),
        caminhos: vec![format!("<winAppData>/{pasta}").into()],
        ..Default::default()
    };
    let base = Base::nova(vec![
        entrada("Counter Spell", 1, "Um"),
        entrada("Counterspell", 2, "Dois"),
        // Só muda em maiúsculas: as cópias cairiam na mesma pasta, então continua sendo um só.
        entrada("COUNTERSPELL", 3, "Tres"),
    ]);
    let (primeira, segunda) = (base.chave_do_jogo("Counter Spell"), base.chave_do_jogo("Counterspell"));
    assert_eq!(primeira, "counterspell");
    assert_ne!(primeira, segunda);
    assert_eq!(base.chave_do_jogo("COUNTERSPELL"), segunda);
    escrever(amb.appdata.join("Um/a.sav"), "um");
    escrever(amb.appdata.join("Dois/b.sav"), "dois");

    // Antes, o segundo jogo ficava com a chave do primeiro.
    let ajuste = AjusteJogo { nome: "Counterspell".into(), adicionado: true, jogado: 90, ..Default::default() };
    let mut config = Config { destino: destino.clone(), ..Default::default() };
    config.jogos.insert(primeira.clone(), ajuste);
    config.esperando.insert(primeira.clone());
    assert!(config.separar_jogos(&base));
    assert!(!config.separar_jogos(&base), "a troca acontece uma vez só");
    assert!(config.esperando.contains(&segunda) && !config.esperando.contains(&primeira));
    config.jogos.insert(primeira.clone(), AjusteJogo { nome: "Counter Spell".into(), ..Default::default() });

    let jogos = montar(&base, &config, &amb, Vec::new());
    let achar = |chave: &str| jogos.iter().find(|j| j.chave == chave).unwrap();
    assert_eq!(jogos.len(), 2);
    assert_eq!((achar(&segunda).jogado, achar(&primeira).jogado), (Some(90), None));
    for chave in [&primeira, &segunda] {
        let j = achar(chave);
        backups::guardar(&destino, &j.alvo(), &j.saves, &amb, Origem::Normal).unwrap();
    }
    let jogos = montar(&base, &config, &amb, Vec::new());
    assert!(jogos.iter().all(|j| j.copias.len() == 1 && j.saves.len() == 1));
    assert_ne!(jogos[0].copias[0].arquivo.parent(), jogos[1].copias[0].arquivo.parent());
}

/// Um jogo instalado na Steam, com um save, e o vigia olhando para ele a cada 5 segundos.
struct Mesa {
    _raiz: TempDir,
    save: PathBuf,
    programa: PathBuf,
    cena: Cena,
    vigia: Vigia,
    agora: Instant,
}

impl Mesa {
    fn nova() -> Self {
        let raiz = TempDir::new().unwrap();
        let amb = pc(raiz.path());
        let pasta = amb.steam[0].join("steamapps/common/Celeste");
        let save = amb.appdata.join("Celeste/0.celeste");
        escrever(&save, "fase 1");
        let base = Base::nova(vec![
            Entrada { nome: "Celeste".into(), caminhos: vec!["<winAppData>/Celeste".into()], ..Default::default() },
            Entrada {
                nome: "Hades".into(),
                pastas: vec!["Hades".into()],
                caminhos: vec!["<winDocuments>/Hades".into()],
                ..Default::default()
            },
        ]);
        let destino = raiz.path().join("copias");
        let config = Config { destino: destino.clone(), ..Default::default() };
        let instalado = detection::Instalado {
            nome: "Celeste".into(),
            steam: None,
            pasta: pasta.clone(),
            loja: Some("Steam"),
            abrir: None,
        };
        let jogos = Arc::new(montar(&base, &config, &amb, vec![instalado]));
        let cena = Cena { jogos, base: Arc::new(base), amb, destino, intervalo: Duration::from_secs(300), manter: 10 };
        let programa = pasta.join("Celeste.exe");
        Self { _raiz: raiz, save, programa, cena, vigia: Vigia::default(), agora: Instant::now() }
    }

    fn passar(&mut self, segundos: u64, aberto: bool) -> Vec<Evento> {
        let programas = if aberto { vec![self.programa.clone()] } else { vec![] };
        let mut eventos = Vec::new();
        for _ in 0..segundos / 5 {
            self.agora += Duration::from_secs(5);
            eventos.extend(self.vigia.olhar(self.agora, &programas, &self.cena));
        }
        eventos
    }

    fn origens(&self) -> Vec<Origem> {
        backups::listar(&self.cena.destino, "Celeste").iter().map(|c| c.origem).collect()
    }
}

#[test]
fn vigia_guarda_com_o_jogo_aberto_e_ao_fechar() {
    let mut m = Mesa::nova();
    assert!(m.passar(60, false).is_empty());
    let mut eventos = m.passar(290, true);
    assert_eq!(eventos.remove(1), Evento::Programa("celeste".into(), m.programa.clone()));
    assert_eq!(eventos.remove(0), Evento::Abriu("celeste".into()));
    assert_eq!(eventos.len(), 4, "o tempo de jogo sai a cada minuto");
    assert!(eventos.iter().all(|e| *e == Evento::Jogou("celeste".into(), 60)));
    assert!(m.origens().is_empty(), "nada antes do intervalo");
    m.passar(30, true);
    assert_eq!(m.origens(), [Origem::Automatica]);
    m.passar(900, true);
    assert_eq!(m.origens(), [Origem::Automatica], "sem mudança, não cria outra");

    escrever(&m.save, "fase 2, maior");
    let mut eventos = m.passar(30, false);
    eventos.retain(|e| !matches!(e, Evento::Jogou(..)));
    assert!(matches!(eventos.first(), Some(Evento::Guardado { ao_fechar: true, nova: true, .. })), "{eventos:?}");
    assert_eq!(eventos.last(), Some(&Evento::Fechou("celeste".into())));
    assert_eq!(m.origens().iter().filter(|o| **o == Origem::AoFechar).count(), 1);
    assert!(!m.vigia.tem_jogo());
    assert!(m.passar(60, false).is_empty());
}

#[test]
fn vigia_ao_fechar_sem_mudanca_mantem_uma_copia_so() {
    let mut m = Mesa::nova();
    m.passar(330, true);
    m.passar(30, false);
    assert_eq!(m.origens(), [Origem::AoFechar], "a automática passa a valer como a de fechar");
}

#[test]
fn vigia_espera_o_save_parar_de_mudar() {
    let mut m = Mesa::nova();
    m.passar(300, true);
    for i in 0..20 {
        escrever(&m.save, &"x".repeat(100 + i));
        m.passar(5, true);
    }
    assert!(m.origens().is_empty(), "nunca copia enquanto muda");
    m.passar(10, true);
    assert_eq!(m.origens(), [Origem::Automatica]);

    // Um save zerado não vira cópia nem apaga a boa.
    escrever(&m.save, "");
    m.passar(900, true);
    assert_eq!(m.origens(), [Origem::Automatica]);
}

#[test]
fn vigia_ignora_ajudantes_e_avisa_de_jogo_novo() {
    let mut m = Mesa::nova();
    let ajudante = m.programa.with_file_name("UnityCrashHandler64.exe");
    assert!(m.vigia.olhar(m.agora, &[ajudante], &m.cena).is_empty());
    let novo = PathBuf::from("/jogos/Hades/x64/Hades.exe");
    assert_eq!(m.vigia.olhar(m.agora, std::slice::from_ref(&novo), &m.cena), [Evento::ForaDaLista]);
    m.vigia.cena_nova();
    assert!(m.vigia.olhar(m.agora, &[novo], &m.cena).is_empty(), "avisa uma vez só");
}

#[test]
fn copias_automaticas_tem_limite_e_as_da_pessoa_ficam() {
    let m = Mesa::nova();
    let alvo = m.cena.jogos[0].alvo();
    let saves = m.cena.jogos[0].saves.clone();
    backups::guardar(&m.cena.destino, &alvo, &saves, &m.cena.amb, Origem::Normal).unwrap();
    for i in 0..14 {
        escrever(&m.save, &format!("fase {i} de muitas"));
        backups::guardar(&m.cena.destino, &alvo, &saves, &m.cena.amb, Origem::Automatica).unwrap();
    }
    backups::aparar(&m.cena.destino, "Celeste", "", 10);
    let origens = m.origens();
    assert_eq!(origens.iter().filter(|o| **o == Origem::Automatica).count(), 10);
    assert_eq!(origens.iter().filter(|o| **o == Origem::Normal).count(), 1);
}

#[test]
fn lista_de_programas_tem_este_teste() {
    let eu = std::env::current_exe().unwrap();
    assert!(saveplus_core::processes::abertos().contains(&eu));
}

#[test]
fn vigia_segue_o_programa_que_a_pessoa_ligou() {
    let mut m = Mesa::nova();
    let emulador = PathBuf::from("/programas/emulador.bin");
    assert!(m.vigia.olhar(m.agora, std::slice::from_ref(&emulador), &m.cena).is_empty());
    let mut jogos = (*m.cena.jogos).clone();
    jogos[0].programas = vec![emulador.clone()];
    // Um jogo fora da base, reconhecido pelo nome do programa.
    jogos.push(saveplus_core::library::Jogo { chave: "meujogo".into(), nome: "Meu Jogo".into(), ..Default::default() });
    m.cena.jogos = Arc::new(jogos);
    m.vigia.cena_nova();
    let mut eventos = m.vigia.olhar(m.agora, &[emulador, "/outra/pasta/Meu Jogo.exe".into()], &m.cena);
    eventos.sort_by_key(|e| format!("{e:?}"));
    assert!(eventos.contains(&Evento::Programa("meujogo".into(), "/outra/pasta/Meu Jogo.exe".into())));
    eventos.retain(|e| !matches!(e, Evento::Programa(..)));
    assert_eq!(eventos, [Evento::Abriu("celeste".into()), Evento::Abriu("meujogo".into())]);
}

/// Todo texto do código tem linha na tabela, com os mesmos espaços para preencher em todos os idiomas.
#[test]
fn todo_texto_tem_traducao() {
    let espacos = |t: &str| (0..9).filter(|n| t.contains(&format!("{{{n}}}"))).collect::<Vec<_>>();
    let tabela = include_str!("../assets/translations.txt");
    let linhas: Vec<Vec<&str>> = tabela
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split('|').map(str::trim).collect())
        .collect();
    let mut chaves = std::collections::BTreeSet::new();
    for l in &linhas {
        assert_eq!(l.len(), saveplus_core::translations::Idioma::TODOS.len(), "{}", l[0]);
        assert!(l.iter().all(|t| !t.is_empty() && espacos(t) == espacos(l[0])), "{}", l[0]);
        assert!(chaves.insert(l[0].to_string()), "repetido: {}", l[0]);
    }
    let mut usados = std::collections::BTreeSet::<String>::new();
    let pastas = ["core", "app"].map(|p| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(p));
    for arquivo in pastas.iter().flat_map(|p| fs::read_dir(p).unwrap()) {
        let arquivo = arquivo.unwrap().path();
        if arquivo.ends_with("translations.rs") || !arquivo.extension().is_some_and(|e| e == "rs") {
            continue;
        }
        let codigo = fs::read_to_string(arquivo).unwrap();
        for marca in ["t!(", "erro!("] {
            for (i, _) in codigo.match_indices(marca) {
                // `format!(` e `assert!(` também terminam em `t!(`.
                let inteira = !codigo[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_');
                if inteira && let Some(resto) = codigo[i + marca.len()..].trim_start().strip_prefix('"') {
                    let mut fim = resto.match_indices('"').filter(|(i, _)| !resto[..*i].ends_with('\\'));
                    usados.insert(resto[..fim.next().unwrap().0].replace("\\\"", "\""));
                }
            }
        }
    }
    assert_eq!(usados.difference(&chaves).collect::<Vec<_>>(), Vec::<&String>::new(), "sem tradução");
    assert_eq!(chaves.difference(&usados).collect::<Vec<_>>(), Vec::<&String>::new(), "sem uso");
}

#[test]
fn preenche_na_ordem_de_cada_idioma() {
    use saveplus_core::translations::{Idioma, preencher};
    assert_eq!(preencher("{1} de {0}", &[&"{1}", &2]), "2 de {1}");
    assert_eq!(preencher("{x} {9} {", &[&1]), "{x} {9} {");
    assert_eq!(Idioma::do_codigo("pt-BR"), Some(Idioma::Pt));
    assert_eq!(Idioma::do_codigo("de_DE.UTF-8"), Some(Idioma::De));
    assert_eq!(Idioma::do_codigo("ja-JP"), None);
}

#[test]
fn acha_o_save_pelo_que_mudou_com_o_jogo_aberto() {
    use saveplus_core::discovery::{Olheiro, Pista};
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let base = Base::nova(vec![]);
    let antes = std::time::SystemTime::now() - Duration::from_secs(60);
    let olheiro = |nome: &str, desde| {
        let pasta = Some(raiz.path().join("Jogos/Aqui"));
        let jogo = saveplus_core::library::Jogo { nome: nome.into(), steam: Some(4242), pasta, ..Default::default() };
        let olheiro = Olheiro::novo(&amb, &base, &jogo, desde);
        olheiro.varrer();
        olheiro
    };
    let achar = |nome: &str| olheiro(nome, antes).pistas(&amb);
    let certa = |pasta: &Path| vec![Pista { pasta: pasta.into(), forte: true }];

    let (local, roaming) = if cfg!(target_os = "macos") {
        let app_sup = amb.home.join("Library/Application Support");
        (app_sup.clone(), app_sup)
    } else {
        (amb.local_appdata.clone(), amb.appdata.clone())
    };
    let save = local.join("Estudio/Jogo Novo/SaveGames");
    escrever(save.join("a.sav"), "1");
    escrever(save.join("perfil/b.sav"), "1");
    escrever(local.join("Estudio/Jogo Novo/Cache/c.sav"), "1");
    // Mudou ao mesmo tempo, mas é de outro programa.
    escrever(roaming.join("Editor/save.json"), "1");
    escrever(roaming.join("Google/save.dat"), "1");
    escrever(roaming.join("Editor/save.log"), "1");
    assert_eq!(achar("Jogo Novo"), certa(&save));
    // Sem o nome para confirmar, as duas aparecem, e a pessoa decide.
    let duvida = achar("Outro");
    assert_eq!((duvida.len(), duvida.iter().any(|p| p.forte)), (2, false));
    escrever(roaming.join("Nome Interno/4242/perfil.dat"), "1");
    assert_eq!(achar("Outro"), certa(&roaming.join("Nome Interno/4242")), "o número vale como o nome");
    let depois = std::time::SystemTime::now() + Duration::from_secs(60);
    assert_eq!(olheiro("Jogo Novo", depois).pistas(&amb), []);

    // Dentro da instalação, só a pasta de save. O resto muda por outros motivos.
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let roaming2 = if cfg!(target_os = "macos") {
        amb.home.join("Library/Application Support")
    } else {
        amb.appdata.clone()
    };
    let instalado = raiz.path().join("Jogos/Aqui");
    escrever(instalado.join("Game/Data/Save Data/1.bin"), "1");
    escrever(instalado.join("Game/engine.ini"), "1");
    let jogo = saveplus_core::library::Jogo { nome: "Aqui".into(), pasta: Some(instalado.clone()), ..Default::default() };
    let olheiro = Olheiro::novo(&amb, &base, &jogo, antes);
    olheiro.varrer();
    assert_eq!(olheiro.pistas(&amb), certa(&instalado.join("Game/Data/Save Data")));
    // Quem grava mais de uma vez passa na frente.
    escrever(roaming2.join("A/save.dat"), "1");
    escrever(roaming2.join("B/save.dat"), "1");
    let olheiro = Olheiro::novo(&amb, &base, &Default::default(), antes);
    for (dono, segundos) in [("A", 0), ("B", 0), ("B", 60)] {
        olheiro.anotar(&roaming2.join(dono).join("save.dat"), antes + Duration::from_secs(segundos));
    }
    assert_eq!(olheiro.pistas(&amb)[0].pasta, roaming2.join("B"));
}

#[test]
fn acha_o_save_que_sobrou_na_pasta_de_um_jogo_desinstalado() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let jogo = |nome: &'static str| Entrada {
        nome: nome.into(),
        steam: None,
        pastas: vec![nome.into()],
        caminhos: vec!["<base>/saves".into()],
        ..Default::default()
    };
    let base = Base::nova(vec![jogo("Com Save"), jogo("Sem Save")]);
    let comum = amb.steam[0].join("steamapps/common");
    escrever(comum.join("Com Save/saves/1.sav"), "1");
    escrever(comum.join("Sem Save/leia.txt"), "1");
    let sobras = detection::sobras_da_steam(&amb.steam, &[], &base);
    assert_eq!(sobras.len(), 2);
    let jogos = montar(&base, &Config { destino: raiz.path().join("copias"), ..Default::default() }, &amb, sobras);
    let nomes: Vec<_> = jogos.iter().map(|j| (j.nome.as_str(), j.loja, j.saves.len())).collect();
    assert_eq!(nomes, [("Com Save", None, 1)]);
}

#[test]
fn nomes_quase_iguais_nao_se_confundem() {
    let base = Base::embutida();
    let steam = |nome: &str| base.por_nome(nome).unwrap().steam;
    assert_eq!(steam("Counterspell"), Some(1079610));
    assert_eq!(steam("Counter Spell"), Some(351230));
    // Sem o nome exato, vale o parecido.
    assert!(steam("COUNTER-SPELL").is_some());
}

#[test]
fn listas_a_parte_usam_nomes_da_base() {
    let base = Base::embutida();
    let nomes: std::collections::HashSet<&str> = base.jogos.iter().map(|j| &*j.nome).collect();
    for tabela in [
        include_str!("../assets/data/online-only.txt"),
        include_str!("../assets/data/store-covers.txt"),
        include_str!("../assets/data/console-covers.txt"),
    ] {
        for linha in tabela.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let nome = linha.split(" | ").next().unwrap();
            assert!(nomes.contains(nome), "fora da base: {nome}");
        }
    }
    assert!(base.por_nome("Genshin Impact").unwrap().na_conta);
    assert!(!base.por_nome("Celeste").unwrap().na_conta);
}

#[test]
fn capa_da_microsoft_so_vem_do_servidor_dela() {
    use saveplus_core::covers::{Tipo, imagem_da_microsoft};
    let resposta = |uri: &str| {
        serde_json::json!({"Products": [{"LocalizedProperties": [{"Images": [
            {"ImagePurpose": "Logo", "Uri": "//store-images.s-microsoft.com/image/logo"},
            {"ImagePurpose": "Poster", "Uri": uri},
        ]}]}]})
    };
    let boa = resposta("//store-images.s-microsoft.com/image/poster");
    let certa = Some(("https://store-images.s-microsoft.com/image/poster".to_string(), false));
    assert_eq!(imagem_da_microsoft(&boa, Tipo::Capa), certa);
    assert_eq!(imagem_da_microsoft(&boa, Tipo::Fundo), None);
    let poster = "https://store-images.s-microsoft.com/image/poster?w=1024&h=1024&q=90";
    assert_eq!(saveplus_core::covers::capa_quadrada_da_microsoft(&boa).as_deref(), Some(poster));
    assert_eq!(imagem_da_microsoft(&resposta("//exemplo.com/poster"), Tipo::Capa), None);
    assert_eq!(imagem_da_microsoft(&serde_json::json!({"Products": []}), Tipo::Capa), None);
}

/// Usa a internet: `cargo test -- --ignored endereco_publico_da_capa`.
#[test]
#[ignore]
fn endereco_publico_da_capa() {
    use saveplus_core::covers::{agente, procurar_endereco};
    let agente = agente();
    let base = Base::embutida();
    let microsoft = |nome: &str| base.por_nome(nome).unwrap().microsoft.clone();
    for (steam, loja) in [(Some(351230), None), (None, microsoft("Fortnite")), (None, microsoft("2XKO"))] {
        let endereco = procurar_endereco(&agente, steam, loja.as_deref()).expect("a loja responde");
        let mut imagem = agente.get(&endereco).call().expect("a capa existe");
        println!("{endereco} {}", imagem.body_mut().read_to_vec().unwrap().len());
    }
}

/// Usa a internet: `cargo test -- --ignored capas_fora_da_steam`.
#[test]
#[ignore]
fn capas_fora_da_steam() {
    use saveplus_core::covers::{self, Pedido, Tipo};
    let (base, agente) = (Base::embutida(), covers::agente());
    let nomes = ["Genshin Impact", "Minecraft: Java Edition", "Fortnite", "League of Legends", "Valorant", "Roblox"];
    let sem_capa: Vec<_> = base
        .jogos
        .iter()
        .filter(|j| j.microsoft.is_some() || nomes.contains(&&*j.nome))
        .filter(|j| {
            let pedido = Pedido {
                chave: j.nome.to_string(),
                nome: j.nome.to_string(),
                tipo: Tipo::Capa,
                steam: j.steam,
                microsoft: j.microsoft.as_deref().map(String::from),
                console: None,
                propria: None,
                enderecos: Default::default(),
                largura: 240,
                guardar: false,
            };
            covers::buscar(&pedido, &[], Some(&agente)).is_none()
        })
        .map(|j| &j.nome)
        .collect();
    assert!(sem_capa.is_empty(), "{sem_capa:?}");
}

#[test]
fn a_capa_do_console_tenta_as_outras_regioes() {
    let enderecos = saveplus_core::covers::enderecos_no_gametdb("switch/EN/ABCDA", &["coverM"]);
    assert_eq!(enderecos[0], "https://art.gametdb.com/switch/coverM/EN/ABCDA.jpg");
    assert_eq!(enderecos.len(), 3);
    let wii = saveplus_core::covers::enderecos_no_gametdb("wii/US/RZDE01", &["coverM"]);
    assert_eq!(wii[0], "https://art.gametdb.com/wii/cover/US/RZDE01.png");
    assert_eq!(wii.len(), 3);
    assert!(saveplus_core::covers::enderecos_no_gametdb("estranho", &["coverM"]).is_empty());

    let base = Base::embutida();
    for nome in [
        "The Legend of Zelda: A Link to the Past",
        "The Legend of Zelda: Majora's Mask (Zelda 64: Recompiled)",
        "The Legend of Zelda: Ocarina of Time (Ship of Harkinian)",
        "The Legend of Zelda: Twilight Princess (Dusklight)",
    ] {
        assert!(base.por_nome(nome).and_then(|e| e.console.as_deref()).is_some(), "sem capa GameTDB: {nome}");
    }
}

/// Usa a internet: `cargo test -- --ignored capas_de_console`.
#[test]
#[ignore]
fn capas_de_console() {
    use saveplus_core::covers::{self, Pedido, Tipo};
    let agente = covers::agente();
    for lugar in ["switch/US/BLFGA", "switch/US/ACBAA", "switch/US/AABPA", "ps3/US/BLUS30443"] {
        let pedido = Pedido {
            chave: lugar.into(),
            nome: lugar.into(),
            tipo: Tipo::Capa,
            steam: None,
            microsoft: None,
            console: Some(lugar.into()),
            propria: None,
            enderecos: Default::default(),
            largura: 240,
            guardar: false,
        };
        assert!(covers::buscar(&pedido, &[], Some(&agente)).is_some(), "{lugar}");
        println!("{:?}", covers::procurar_no_gametdb(&agente, lugar));
    }
}

/// Um jogo da base que ainda não está na lista, porque nunca salvou.
fn hades(m: &mut Mesa) -> PathBuf {
    m.programa = PathBuf::from("/jogos/Hades/Hades.exe");
    m.cena.amb.documentos.join("Hades/1.sav")
}

/// O que o app faz quando o vigia pede para procurar de novo.
fn procurar_de_novo(m: &mut Mesa) {
    let config = Config { destino: m.cena.destino.clone(), ..Default::default() };
    m.cena.jogos = Arc::new(montar(&m.cena.base, &config, &m.cena.amb, vec![]));
    m.vigia.cena_nova();
}

#[test]
fn primeiro_save_criado_com_o_jogo_aberto_ganha_copia() {
    // O save aparece com o jogo aberto, e o jogo entra na lista antes de fechar.
    let mut m = Mesa::nova();
    let save = hades(&mut m);
    assert_eq!(m.passar(60, true), [Evento::ForaDaLista]);
    escrever(&save, "primeiro");
    assert_eq!(m.passar(60, true), [Evento::ForaDaLista], "o save novo pede outra busca");
    procurar_de_novo(&mut m);
    assert_eq!(m.passar(10, true).first(), Some(&Evento::Abriu("hades".into())));
    m.passar(60, false);
    assert_eq!(backups::listar(&m.cena.destino, "Hades").len(), 1);

    // O jogo salva e fecha logo, antes de entrar na lista.
    let mut m = Mesa::nova();
    let save = hades(&mut m);
    m.passar(10, true);
    escrever(&save, "primeiro");
    assert_eq!(m.passar(5, false), [Evento::ForaDaLista]);
    procurar_de_novo(&mut m);
    m.passar(60, false);
    assert_eq!(backups::listar(&m.cena.destino, "Hades")[0].origem, Origem::AoFechar);
}

#[test]
fn nada_deixa_de_ser_guardado_em_silencio() {
    // Sem save nenhum.
    let mut m = Mesa::nova();
    fs::remove_file(&m.save).unwrap();
    m.passar(10, true);
    assert!(m.passar(60, false).contains(&Evento::SemSave("celeste".into())));

    // Destino que não dá para criar: há um arquivo no lugar da pasta.
    let mut m = Mesa::nova();
    escrever(&m.cena.destino, "não sou uma pasta");
    m.passar(10, true);
    let eventos = m.passar(200, false);
    assert!(eventos.iter().any(|e| matches!(e, Evento::Falhou(c, _) if c == "celeste")), "{eventos:?}");

    // Destino que ainda não existe é criado.
    let mut m = Mesa::nova();
    m.cena.destino = m.cena.destino.join("nuvem/SavePlus");
    m.passar(10, true);
    m.passar(60, false);
    assert_eq!(m.origens(), [Origem::AoFechar]);
}

#[cfg(unix)]
#[test]
fn pasta_sem_permissao_avisa_em_vez_de_parecer_vazia() {
    use std::os::unix::fs::PermissionsExt;
    let mut m = Mesa::nova();
    let pasta = m.save.parent().unwrap().to_path_buf();
    fs::set_permissions(&pasta, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&pasta).is_ok() {
        eprintln!("rodando como root: permissão não vale, teste pulado");
        return;
    }
    m.passar(10, true);
    let eventos = m.passar(60, false);
    fs::set_permissions(&pasta, fs::Permissions::from_mode(0o755)).unwrap();
    let certo = Evento::SemPermissao { chave: "celeste".into(), nome: "Celeste".into(), pasta };
    assert!(eventos.contains(&certo), "{eventos:?}");
}

#[test]
fn registro_anota_e_nao_cresce_sem_fim() {
    let t = TempDir::new().unwrap();
    let arquivo = t.path().join("ajustes/registro.txt");
    saveplus_core::activity_log::anotar(&arquivo, "celeste: abriu");
    assert!(ler(&arquivo).ends_with(" celeste: abriu\n"));
    escrever(&arquivo, &"x".repeat(300 << 10));
    saveplus_core::activity_log::anotar(&arquivo, "outra");
    assert!(ler(&arquivo).len() < 100);
}

#[test]
fn horas_da_steam() {
    let raiz = TempDir::new().unwrap();
    let vdf = r#""UserLocalConfigStore"
{
    "Software"
    {
        "Valve"
        {
            "Steam"
            {
                "apps"
                {
                    "367520"
                    {
                        "LastPlayed"		"1700000000"
                        "Playtime"		"90"
                        "cloud"
                        {
                            "last_sync_state"		"synchronized"
                        }
                    }
                }
            }
        }
    }
}
"#;
    escrever(raiz.path().join("userdata/1/config/localconfig.vdf"), vdf);
    let tempos = detection::tempo_na_steam(raiz.path());
    assert_eq!(tempos.len(), 1);
    assert_eq!(tempos[&367520].segundos, 90 * 60);
    assert!(tempos[&367520].ultima.is_some());
}

#[test]
fn vigia_conta_as_horas_mesmo_pausado() {
    let mut m = Mesa::nova();
    Arc::make_mut(&mut m.cena.jogos)[0].pausado = true;
    let mut eventos = m.passar(900, true);
    eventos.extend(m.passar(30, false));
    assert!(m.origens().is_empty(), "pausado não guarda sozinho");
    let conta = |e: &Evento| if let Evento::Jogou(_, s) = e { *s } else { 0 };
    let total: u64 = eventos.iter().map(conta).sum();
    assert!((880..=930).contains(&total), "{total}");
}

#[test]
fn vigia_deixa_o_save_com_a_loja() {
    let mut m = Mesa::nova();
    Arc::make_mut(&mut m.cena.jogos)[0].com_a_loja = Some("Steam");
    let eventos = m.passar(900, true);
    assert!(eventos.contains(&Evento::Jogou("celeste".into(), 60)));
    m.passar(30, false);
    assert!(m.origens().is_empty());
    Arc::make_mut(&mut m.cena.jogos)[0].mesmo_assim = true;
    m.passar(330, true);
    assert_eq!(m.origens(), [Origem::Automatica]);
}

#[test]
fn aparar_respeita_a_escolha_e_as_manuais() {
    let mut m = Mesa::nova();
    m.cena.manter = 2;
    for n in 0..5 {
        escrever(&m.save, &"x".repeat(n + 10));
        m.passar(330, true);
    }
    assert_eq!(m.origens(), [Origem::Automatica; 2]);
}

#[test]
fn nuvens_conhecidas_pela_pasta() {
    let nuvem = |p: &str| saveplus_core::config::nuvem_da_pasta(std::path::Path::new(p));
    assert_eq!(nuvem("/a/Library/CloudStorage/GoogleDrive-x@y.z/Meu Drive/SavePlus"), Some("Google Drive"));
    assert_eq!(nuvem("/a/OneDrive - Empresa/SavePlus"), Some("OneDrive"));
    assert_eq!(nuvem("/a/Dropbox/SavePlus"), Some("Dropbox"));
    assert_eq!(nuvem("/a/Dropboxes/SavePlus"), None);
}

#[test]
fn nuvens_instaladas_sao_achadas() {
    let casa = TempDir::new().unwrap();
    let c = casa.path();
    let no_mac = ["GoogleDrive-a@b.c/Meu Drive", "GoogleDrive-d@e.f/My Drive", "OneDrive-Personal", "Dropbox"];
    for pasta in no_mac.map(|p| format!("Library/CloudStorage/{p}")).iter().map(String::as_str).chain(["Dropboxes"]) {
        fs::create_dir_all(c.join(pasta)).unwrap();
    }
    fs::create_dir_all(c.join("Library/CloudStorage/iCloud")).unwrap();
    let mut achadas = Vec::new();
    saveplus_core::config::nuvens_na_casa(c, &mut achadas);
    let mut nomes: Vec<&str> = achadas.iter().map(|(n, _)| n.as_str()).collect();
    nomes.sort_unstable();
    assert_eq!(nomes, ["Dropbox", "Google Drive", "Google Drive", "OneDrive"]);
    let anotado = br#"{"personal":{"path":"/x/Dropbox","host":1},"business":{"path":"/x/Dropbox (Firma)"},"y":{}}"#;
    assert_eq!(saveplus_core::config::pastas_do_dropbox(anotado).len(), 2);
    assert!(saveplus_core::config::pastas_do_dropbox(b"nada").is_empty());
    assert!(saveplus_core::config::espaco_livre(c).is_some_and(|livre| livre > 0));
}

/// Dois computadores usam a mesma pasta do Drive. Nenhum apaga nem sobrescreve o que é do outro.
#[test]
fn a_mesma_nuvem_em_dois_computadores() {
    let raiz = TempDir::new().unwrap();
    let drive = raiz.path().join("Meu Drive");
    fs::create_dir(&drive).unwrap();
    let destino = drive.join("SavePlus");
    backups::usar_computador("aaaa1111");
    let amb = pc(raiz.path());
    let save = raiz.path().join("save");
    let alvo = Alvo { nome: "Celeste", steam: None, pasta: None, perfil: "", ignorados: &[] };
    let guardar = |texto: &str| {
        escrever(save.join("1.sav"), texto);
        backups::guardar(&destino, &alvo, std::slice::from_ref(&save), &amb, Origem::Automatica).unwrap()
    };
    let Guardado::Novo(daqui) = guardar("daqui") else { panic!("tinha de ser novo") };
    let nome = daqui.file_name().unwrap().to_str().unwrap().to_string();
    assert_eq!(backups::computador_do_nome(&nome), "aaaa1111");
    let de_la: Vec<_> = (1..4)
        .map(|n| daqui.with_file_name(format!("2026-01-0{n}_10-00-00_automatica@bbbb2222.zip")))
        .collect();
    // Esta veio de uma pasta comum, sem dizer de qual computador.
    let sem_marca = daqui.with_file_name("2026-01-05_10-00-00_automatica.zip");
    for p in de_la.iter().chain([&sem_marca]) {
        fs::copy(&daqui, p).unwrap();
    }
    for n in 0..3 {
        guardar(&"x".repeat(n + 10));
    }
    backups::aparar(&destino, "Celeste", "", 1);
    let copias = backups::listar(&destino, "Celeste");
    assert_eq!(copias.iter().filter(|c| c.origem == Origem::Automatica).count(), 5, "1 daqui, 3 de lá e a sem marca");
    assert!(de_la.iter().all(|p| p.is_file()));
    // Liberar espaço também não mexe nas de lá, que podem estar fixadas naquele computador.
    guardar("mais uma daqui");
    let (saiu, _) = backups::enxugar_antigos(&destino, "Celeste", &std::collections::BTreeSet::new());
    assert_eq!(saiu, 1);
    assert!(de_la.iter().chain([&sem_marca]).all(|p| p.is_file()));
    // Fora da nuvem, a pasta é só deste computador, e as que vieram de lá podem sair.
    let pacote = raiz.path().join("pacote");
    assert_eq!(backups::importar_tudo(&destino, &pacote).unwrap().1, 5);
    assert!(backups::enxugar_antigos(&pacote, "Celeste", &std::collections::BTreeSet::new()).0 >= 2);
    // Com o Drive fechado, o backup falha em vez de criar uma pasta comum.
    fs::rename(&drive, raiz.path().join("fechado")).unwrap();
    assert!(backups::guardar(&destino, &alvo, std::slice::from_ref(&save), &amb, Origem::Normal).is_err());
    assert!(backups::importar_tudo(&pacote, &destino).is_err());
    let de_fora = fs::read_dir(pacote.join("Celeste")).unwrap().flatten().map(|i| i.path());
    let de_fora = de_fora.into_iter().find(|p| p.extension().is_some_and(|e| e == "zip")).unwrap();
    assert!(backups::importar(&destino, &alvo, &de_fora).is_err());
    assert!(!drive.exists());
}

/// As etiquetas saíram do app. Quem usou uma versão com elas não pode perder o resto.
#[test]
fn configuracao_com_etiquetas_abre_sem_perder_o_resto() {
    let casa = TempDir::new().unwrap();
    let arquivo = casa.path().join("config.json");
    let mut antes = Config { destino: casa.path().join("backups"), intervalo: 15, ..Default::default() };
    let notas = [("a.zip".to_string(), "Antes do chefe".to_string())].into();
    let ajuste = AjusteJogo { nome: "Celeste".into(), favorito: true, jogado: 3600, notas_copias: notas, ..Default::default() };
    antes.jogos.insert("celeste".into(), ajuste);
    let sem = serde_json::to_value(&antes).unwrap();
    let mut com = sem.clone();
    com["jogos"]["celeste"]["etiquetas"] = serde_json::json!(["Zerando", "100%"]);
    fs::write(&arquivo, com.to_string()).unwrap();
    let (lido, aviso) = Config::ler(&arquivo);
    assert!(aviso.is_none());
    assert_eq!(serde_json::to_value(&lido).unwrap(), sem);
}

/// Os links de baixar dizem a versão, porque o GitHub não conta uma versão de teste como a última.
#[test]
fn links_de_baixar_levam_a_esta_versao() {
    let base = format!("https://github.com/ddecry/SavePlus/releases/download/v{}/", env!("CARGO_PKG_VERSION"));
    for leia in [include_str!("../README.md"), include_str!("../docs/README.pt-BR.md")] {
        let links: Vec<&str> =
            leia.split("](").skip(1).filter_map(|r| r.split(')').next()).filter(|l| l.contains("/download/")).collect();
        assert_eq!(links, ["Windows", "macOS", "Linux"].map(|so| format!("{base}SavePlus-{so}.zip")));
    }
}

#[test]
fn relato_nao_leva_nada_da_pessoa() {
    use saveplus_core::bug_report::{Assunto, detalhes, endereco};
    let mut config = Config { destino: "/Users/ana/Dropbox/SavePlus".into(), ..Default::default() };
    (config.nuvem, config.foto) = (Some("Ana".into()), "https://x/ana.png".into());
    config.jogos.insert("celeste".into(), AjusteJogo { nome: "Celeste".into(), ..Default::default() });
    let bug = endereco(Assunto::Bug);
    assert!(bug.starts_with("https://github.com/ddecry/SavePlus/issues/new?template=bug.yml&version="), "{bug}");
    assert!(!bug.contains([' ', '"', '(']), "{bug}");
    assert!(endereco(Assunto::Seguranca).ends_with("/security/advisories/new"));
    let texto = detalhes(&config);
    assert!(texto.contains("Backups in: Dropbox"), "{texto}");
    let casa = dirs::home_dir().unwrap().display().to_string();
    for pessoal in ["ana", "Ana", "eleste", casa.as_str(), "/Users"] {
        assert!(!texto.contains(pessoal) && !bug.contains(pessoal), "{pessoal}: {texto} {bug}");
    }
}

#[test]
fn destino_e_testado_antes_de_usar() {
    let raiz = TempDir::new().unwrap();
    let nova = raiz.path().join("Meu Drive").join("SavePlus");
    assert!(saveplus_core::config::preparar_destino(&nova).is_err(), "com o Drive fechado, não cria uma pasta comum");
    assert!(!nova.exists());
    fs::create_dir(nova.parent().unwrap()).unwrap();
    saveplus_core::config::preparar_destino(&nova).unwrap();
    assert!(nova.is_dir());
    assert_eq!(fs::read_dir(&nova).unwrap().count(), 0, "o arquivo de teste não fica");
    let arquivo = raiz.path().join("arquivo");
    fs::write(&arquivo, "x").unwrap();
    assert!(saveplus_core::config::preparar_destino(&arquivo.join("SavePlus")).is_err());
}

#[test]
fn jogo_instalado_por_fora_e_achado_pelo_programa_visto() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let base = Base::nova(vec![Entrada {
        nome: "Risk of Rain 2".into(),
        steam: Some(632360),
        caminhos: vec!["<base>/saves".into()],
        ..Default::default()
    }]);
    let montado = |programa: &Path| {
        let mut config = Config { destino: raiz.path().join("copias"), ..Default::default() };
        let ajuste = config.jogos.entry("riskofrain2".into()).or_default();
        (ajuste.nome, ajuste.adicionado) = ("Risk of Rain 2".into(), true);
        ajuste.visto = Some(programa.to_path_buf());
        montar(&base, &config, &amb, vec![]).remove(0)
    };
    let pasta = raiz.path().join("Jogos/Risk of Rain 2");
    let programa = pasta.join("bin/ror2.exe");
    assert_eq!((montado(&programa).loja, montado(&programa).pasta), (None, None), "o programa não existe mais");
    escrever(&programa, "x");
    escrever(pasta.join("saves/1.sav"), "1");
    let jogo = montado(&programa);
    assert_eq!((jogo.pasta.as_ref(), jogo.saves.len()), (Some(&pasta), 1));
    assert_eq!(saveplus_core::launcher::jeito(&jogo), Some(saveplus_core::launcher::Jeito::Programa(programa)));
    // Solto em uma pasta com outros jogos, o programa serve para abrir, mas a pasta não é dele.
    let solto = raiz.path().join("Jogos/ror2.exe");
    escrever(&solto, "x");
    assert_eq!((montado(&solto).pasta, montado(&solto).visto), (None, Some(solto)));
}

#[test]
fn itens_baixados_ficam_fora_do_save() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let caminhos = ["Mods", "Saves"].map(|p| format!("<winDocuments>/My Games/Tabletop Simulator/{p}").into());
    let base = Base::nova(vec![Entrada {
        nome: "Tabletop Simulator".into(),
        caminhos: caminhos.into(),
        ..Default::default()
    }]);
    let meus = amb.documentos.join("My Games/Tabletop Simulator");
    escrever(meus.join("Mods/enorme.bin"), "1");
    escrever(meus.join("Saves/1.json"), "1");
    let config = Config { destino: raiz.path().join("copias"), ..Default::default() };
    assert_eq!(montar(&base, &config, &amb, vec![])[0].saves, [meus.join("Saves")]);
}

/// O Windows conta o que mudou, sem o app reler as pastas.
#[cfg(windows)]
#[test]
fn o_windows_avisa_o_que_o_jogo_gravou() {
    use saveplus_core::discovery::Olheiro;
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let jogo = saveplus_core::library::Jogo { nome: "Jogo Novo".into(), ..Default::default() };
    let olheiro = Olheiro::novo(&amb, &Base::nova(vec![]), &jogo, std::time::SystemTime::now());
    assert!(!olheiro.precisa_varrer());
    let save = amb.appdata.join("Jogo Novo/Saves");
    escrever(save.join("1.sav"), "1");
    std::thread::sleep(Duration::from_secs(1));
    escrever(save.join("1.sav"), "12");
    let limite = Instant::now() + Duration::from_secs(10);
    while olheiro.pistas(&amb).is_empty() && Instant::now() < limite {
        std::thread::sleep(Duration::from_millis(200));
    }
    let pistas = olheiro.pistas(&amb);
    assert_eq!(pistas.iter().map(|p| (p.pasta.clone(), p.forte)).collect::<Vec<_>>(), [(save, true)]);
}

#[test]
fn descobre_saves_pelo_numero_e_pelo_nome_da_pasta() {
    use saveplus_core::library::montar_com_sugestoes;
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let jogo = |nome: &'static str, steam| Entrada { nome: nome.into(), steam: Some(steam), ..Default::default() };
    let base = Base::nova(vec![
        jogo("Risk of Rain 2", 632360),
        jogo("Vazio", 4000),
        jogo("Sem Pista", 777777),
        jogo("Aventura", 555555),
        jogo("Nuvem Antiga", 888888),
    ]);
    let (publicos, dados, meus_jogos) = if cfg!(target_os = "macos") {
        let app_sup = amb.home.join("Library/Application Support");
        (app_sup.clone(), app_sup.clone(), app_sup)
    } else {
        (amb.publico.join("Documents"), amb.appdata.clone(), amb.documentos.join("My Games"))
    };
    let chuva = publicos.join("Grupo/632360/Saves");
    escrever(chuva.join("perfil.xml"), "1");
    escrever(publicos.join("Grupo/632360/conquistas.ini"), "1");
    escrever(publicos.join("Grupo/4000/vazio.sav"), "");
    let sem_pista = dados.join("Grupo/777777");
    escrever(sem_pista.join("opcoes.ini"), "1");
    let aventura = meus_jogos.join("Aventura");
    escrever(aventura.join("slot1.sav"), "1");
    let remota = amb.steam[0].join("userdata/10/888888/remote");
    escrever(remota.join("save.dat"), "1");
    let mut config = Config { destino: raiz.path().join("copias"), ..Default::default() };
    let ver = |config: &Config, instalados| {
        let (jogos, duvidas) = montar_com_sugestoes(&base, config, &amb, instalados);
        assert!(jogos.iter().all(|j| j.saves.is_empty() || j.descoberto));
        let certos: Vec<_> = jogos.into_iter().filter(|j| !j.saves.is_empty()).map(|j| (j.nome, j.saves)).collect();
        (certos, duvidas.into_iter().map(|s| (s.nome, s.pasta)).collect::<Vec<_>>())
    };
    let nome = |n: &str| n.to_string();
    let certos = vec![(nome("Nuvem Antiga"), vec![remota.clone()]), (nome("Risk of Rain 2"), vec![chuva.clone()])];
    // Só o nome, sem o jogo no PC, pode ser coincidência. O número sem nada com cara de save também.
    let duvidas = vec![(nome("Aventura"), aventura.clone()), (nome("Sem Pista"), sem_pista.clone())];
    assert_eq!(ver(&config, vec![]), (certos, duvidas));
    // Instalado, o nome basta.
    let instalado = detection::Instalado {
        nome: "Aventura".into(),
        steam: None,
        pasta: raiz.path().join("Jogos/Aventura"),
        loja: Some("Epic"),
        abrir: None,
    };
    assert!(ver(&config, vec![instalado]).0.contains(&(nome("Aventura"), vec![aventura])));

    // Para restaurar nela, a pessoa ainda confirma.
    let jogos = montar(&base, &config, &amb, vec![]);
    let achado = jogos.iter().find(|j| j.nome == "Risk of Rain 2").unwrap();
    let para = Alvo { nome: &achado.nome, steam: None, pasta: None, perfil: "", ignorados: &[] };
    let copia = backups::guardar(&config.destino, &para, &achado.saves, &amb, Origem::Normal).unwrap();
    let Guardado::Novo(copia) = copia else { panic!("primeiro backup") };
    let plano = backups::planejar(&copia, &amb, None, &achado.saves, |p| achado.aceita(&amb, p)).unwrap();
    assert_eq!((plano.passos[0].pasta.clone(), plano.passos[0].palpite.clone()), (None, Some(chuva.clone())));

    // O que a pessoa recusou não volta, e o que ela escolheu vale mais.
    config.jogos.entry("riskofrain2".into()).or_default().recusadas = vec![chuva];
    config.jogos.entry("sempista".into()).or_default().recusadas = vec![sem_pista];
    let (certos, duvidas) = ver(&config, vec![]);
    assert_eq!((certos.len(), duvidas.len()), (1, 1));
}

/// "Tick Tock" parece "Ticktock", mas a pasta de quem fez diz que é outro jogo, com o nome completo.
/// Uma pasta só com conquistas e opções não põe jogo nenhum na lista.
#[test]
#[cfg(not(target_os = "macos"))]
fn a_pasta_diz_o_nome_completo_e_conquista_nao_e_save() {
    use saveplus_core::library::montar_com_sugestoes;
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let locallow = amb.local_appdata.with_file_name("LocalLow");
    let relogio = locallow.join("OtherTales/Tick Tock");
    escrever(relogio.join("SaveData.dat"), "1");
    escrever(relogio.join("Player.log"), "1");
    let conquistas = amb.appdata.join("Grupo/1466860");
    escrever(conquistas.join("save/achievements.json"), "1");
    escrever(conquistas.join("save/user_settings.ini"), "1");
    let config = Config { destino: raiz.path().join("copias"), ..Default::default() };
    let (jogos, duvidas) = montar_com_sugestoes(&Base::embutida(), &config, &amb, vec![]);
    let achados: Vec<_> = jogos.into_iter().map(|j| (j.nome, j.steam, j.saves)).collect();
    assert_eq!(achados, [("Tick Tock: A Tale for Two".to_string(), Some(790740), vec![relogio])]);
    assert_eq!(duvidas, []);
}

/// Para cada jogo da base, finge que ela não sabe onde fica o save, cria um no lugar de verdade e vê se o app acha.
/// O arquivo tem um nome que não ajuda, e outros programas gravam ao mesmo tempo.
#[test]
#[ignore = "demora alguns minutos e só serve para medir"]
fn mede_quantos_saves_cada_jeito_acha() {
    use saveplus_core::library::montar_com_sugestoes;
    use saveplus_core::discovery::Olheiro;
    let cheia = Base::embutida();
    let com_lugar: Vec<&Entrada> = cheia.jogos.iter().filter(|j| !j.caminhos.is_empty() && !j.na_conta).collect();
    let mut contas = std::collections::BTreeMap::<&str, u32>::new();
    for (n, jogo) in com_lugar.iter().step_by(10).enumerate() {
        let raiz = TempDir::new().unwrap();
        let amb = pc(raiz.path());
        let nome_da_pasta = jogo.pastas.first().unwrap_or(&jogo.nome).replace(['/', ':', '?', '"', '*'], "");
        let pasta = raiz.path().join("Jogos").join(nome_da_pasta);
        fs::create_dir_all(&pasta).unwrap();
        let arquivo = jogo.caminhos.iter().find_map(|modelo| {
            let mut caminho = modelo.replace("<storeUserId>", "76561198000000001").replace("<osUserName>", "ana");
            for (marca, p) in [
                ("<home>", &amb.home),
                ("<winAppData>", &amb.appdata),
                ("<winLocalAppData>Low", &amb.local_appdata.with_file_name("LocalLow")),
                ("<winLocalAppData>", &amb.local_appdata),
                ("<winDocuments>", &amb.documentos),
                ("<winPublic>", &amb.publico),
                ("<winProgramData>", &amb.programdata),
                ("<root>", &amb.steam[0]),
                ("<base>", &pasta),
            ] {
                caminho = caminho.replace(marca, p.to_str().unwrap());
            }
            let caminho = caminho.replace("/**", "").replace(['*', '?'], "1");
            let certo = caminho.starts_with(raiz.path().to_str().unwrap()) && !caminho.contains(['<', '[', '{']);
            let caminho = PathBuf::from(caminho);
            certo.then(|| if caminho.extension().is_some() { caminho } else { caminho.join("1.bin") })
        });
        let Some(arquivo) = arquivo else {
            *contas.entry("fora da medida").or_default() += 1;
            continue;
        };
        if arquivo.is_dir() || fs::create_dir_all(arquivo.parent().unwrap()).is_err() {
            continue;
        }
        fs::write(&arquivo, "1").unwrap();
        for outro in ["Google/Chrome/save.dat", "Editor/save.json", "Notas/estado.json", "discord/a.log"] {
            escrever(amb.appdata.join(outro), "1");
        }
        *contas.entry("medidos").or_default() += 1;
        let base = Base::nova(vec![Entrada { caminhos: vec![], ..(*jogo).clone() }]);
        let config = Config { destino: raiz.path().join("copias"), ..Default::default() };
        let instalado = detection::Instalado {
            nome: jogo.nome.to_string(),
            steam: jogo.steam,
            pasta: pasta.clone(),
            loja: Some("Windows"),
            abrir: None,
        };
        let certa = |p: &Path| arquivo.starts_with(p) && !amb.ampla_demais(p);
        let (jogos, duvidas) = montar_com_sugestoes(&base, &config, &amb, vec![instalado]);
        let Some(meu) = jogos.iter().find(|j| j.nome == jogo.nome) else { continue };
        let pelo_nome = match (meu.saves.first(), duvidas.first()) {
            (Some(p), _) if certa(p) => "nome: certo sozinho",
            (Some(_), _) => "nome: errado sozinho",
            (_, Some(d)) if certa(&d.pasta) => "nome: pergunta certa",
            (_, Some(_)) => "nome: pergunta errada",
            _ => "nome: não acha",
        };
        *contas.entry(pelo_nome).or_default() += 1;
        let olheiro = Olheiro::novo(&amb, &base, meu, std::time::SystemTime::now() - Duration::from_secs(60));
        olheiro.varrer();
        let pistas = olheiro.pistas(&amb);
        let aberto = match pistas.iter().find(|p| certa(&p.pasta)) {
            _ if pistas.first().is_some_and(|p| p.forte && !certa(&p.pasta)) => "aberto: errado sozinho",
            Some(p) if p.forte => "aberto: certo sozinho",
            Some(_) => "aberto: pergunta certa",
            None => "aberto: não acha",
        };
        *contas.entry(aberto).or_default() += 1;
        let juntos = [pelo_nome, aberto];
        let total = if juntos.iter().any(|j| j.contains("errado sozinho")) {
            "total: errado sozinho"
        } else if juntos.iter().any(|j| j.contains("certo sozinho")) {
            "total: certo sozinho"
        } else if juntos.iter().any(|j| j.contains("pergunta certa")) {
            "total: pergunta certa"
        } else {
            "total: não acha"
        };
        *contas.entry(total).or_default() += 1;
        let ruim = total.contains("não acha") || total.contains("errado");
        if total.contains("errado") || ruim && n % 9 == 0 {
            println!("{total}: {} | {}", jogo.nome, arquivo.strip_prefix(raiz.path()).unwrap().display());
        }
    }
    println!("{contas:#?}");
}

#[test]
fn programa_comum_nao_vira_jogo() {
    let raiz = TempDir::new().unwrap();
    let jogo = |nome: &'static str, caminhos: &[&str]| Entrada {
        nome: nome.into(),
        pastas: vec![nome.into()],
        caminhos: caminhos.iter().map(|c| c.to_string().into()).collect(),
        ..Default::default()
    };
    let base = Base::nova(vec![jogo("Brave", &[]), jogo("Celeste", &["<winAppData>/Celeste"]), jogo("Raro", &[])]);
    let achar = |nome: &str, pasta: &str| {
        detection::jogo_na_lista_de_programas(&base, nome, &raiz.path().join(pasta)).map(|e| e.nome.clone())
    };
    assert_eq!(achar("Brave", "BraveSoftware/Brave-Browser/Application"), None);
    assert_eq!(achar("Celeste", "Qualquer"), Some("Celeste".into()));
    assert_eq!((achar("Raro", "Application"), achar("Raro", "Raro")), (None, Some("Raro".into())));
    escrever(raiz.path().join("Raro/chrome.exe"), "x");
    assert_eq!(achar("Raro", "Raro"), None);

    // Aberto, ele também não conta como jogo, a não ser que uma loja o tenha instalado.
    let mut m = Mesa::nova();
    let pasta = raiz.path().join("Brave");
    let brave = saveplus_core::library::Jogo {
        chave: "brave".into(),
        nome: "Brave".into(),
        pasta: Some(pasta.clone()),
        loja: Some("Windows"),
        ..Default::default()
    };
    Arc::make_mut(&mut m.cena.jogos).push(brave);
    m.programa = pasta.join("brave.exe");
    assert!(m.passar(30, true).is_empty());
    Arc::make_mut(&mut m.cena.jogos)[1].loja = Some("Steam");
    m.vigia.cena_nova();
    assert_eq!(m.passar(5, true).first(), Some(&Evento::Abriu("brave".into())));
}

#[test]
fn save_enorme_espera_a_pessoa_concordar() {
    let mut m = Mesa::nova();
    // Um arquivo esparso: tem o tamanho, mas não ocupa o disco.
    fs::File::create(&m.save).unwrap().set_len(backups::PEDE_LICENCA + 1).unwrap();
    let eventos = m.passar(700, true);
    let avisos = eventos.iter().filter(|e| matches!(e, Evento::Grande(..))).count();
    assert_eq!((avisos, m.origens().len()), (1, 0), "avisa uma vez e não copia");
    assert_eq!(m.passar(30, false).last(), Some(&Evento::Fechou("celeste".into())));
    Arc::make_mut(&mut m.cena.jogos)[0].aceita_grande = true;
    m.vigia.cena_nova();
    m.passar(330, true);
    assert_eq!(m.origens(), [Origem::Automatica]);
}

#[test]
fn navegador_que_entrou_antes_do_filtro_sai_da_lista() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let mut config = Config { destino: raiz.path().join("copias"), ..Default::default() };
    let guardado = config.destino.join("Brave").join("backup.zip");
    std::fs::create_dir_all(guardado.parent().unwrap()).unwrap();
    std::fs::write(&guardado, b"x").unwrap();
    let ajuste = saveplus_core::config::AjusteJogo { nome: "Brave".into(), adicionado: true, ..Default::default() };
    config.jogos.insert("brave".into(), ajuste);
    let tem = |config: &Config| montar(&Base::nova(vec![]), config, &amb, vec![]).iter().any(|j| j.nome == "Brave");
    assert!(!tem(&config));
    assert!(guardado.exists());
    // Nem com uma pasta adotada como save por engano.
    escrever(raiz.path().join("perfil/dados"), "x");
    config.jogos.get_mut("brave").unwrap().saves = vec![raiz.path().join("perfil")];
    assert!(!tem(&config));
    config.jogos.get_mut("brave").unwrap().pela_pessoa = true;
    assert!(tem(&config));

    // Os jogos de verdade com esses nomes, instalados por uma loja, continuam. Os programas da loja, não.
    let base = Base::embutida();
    let da_steam = |nome: &str| saveplus_core::detection::Instalado {
        nome: nome.into(),
        steam: None,
        pasta: raiz.path().join("jogo").join(nome),
        loja: Some("Steam"),
        abrir: None,
    };
    let instalados = ["Brave", "Chrome", "Warp", "ARC", "Wallpaper Engine", "Blender"].map(da_steam).to_vec();
    let mut nomes: Vec<_> = montar(&base, &Config::default(), &amb, instalados).into_iter().map(|j| j.nome).collect();
    nomes.sort();
    assert_eq!(nomes, ["ARC", "Brave", "Chrome", "Warp"]);
}

#[test]
fn reconhece_quando_foi_aberto_de_dentro_do_zip() {
    use saveplus_core::paths::em_temporaria;
    let temporaria = Path::new("/casa/Temp");
    assert!(em_temporaria(Path::new("/casa/Temp/Rar$EXa1/SavePlus/SavePlus.exe"), temporaria));
    assert!(!em_temporaria(Path::new("/casa/Documentos/SavePlus/SavePlus.exe"), temporaria));
    assert!(!em_temporaria(Path::new("/casa/Temporada/SavePlus/SavePlus.exe"), temporaria));
}

#[test]
fn programa_fora_da_lista_de_jogos_nunca_conta_como_jogo() {
    let base = Base::embutida();
    for nome in ["Waterfox", "LibreWolf", "Yandex Browser", "Maxthon", "Pale Moon", "DuckDuckGo", "iTunes", "Rainmeter"]
    {
        assert!(base.por_nome(nome).is_none() && base.por_pasta(nome).is_none(), "{nome}");
    }
}

#[test]
fn cache_de_capas_limpa_sobras_respeita_limite_e_preserva_perfil() {
    use saveplus_core::covers;
    use std::collections::HashSet;
    let pasta = TempDir::new().unwrap();
    let p = pasta.path();
    fs::write(p.join("perfil_abc123"), vec![1u8; 500]).unwrap();
    fs::write(p.join("999.jpg"), vec![2u8; 400]).unwrap();
    fs::write(p.join("100.jpg"), vec![3u8; 300]).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(p.join("200.jpg"), vec![4u8; 300]).unwrap();

    let mut manter: HashSet<String> = HashSet::new();
    manter.extend(covers::nomes_no_cache("cem", Some(100), None, None));
    manter.extend(covers::nomes_no_cache("duzentos", Some(200), None, None));

    // Limite de 400 bytes: `999.jpg` sai por não estar na biblioteca, `100.jpg` sai por ser a mais antiga, `200.jpg` e `perfil_abc123` ficam.
    covers::limpar_cache(p, &manter, 400);
    assert!(p.join("perfil_abc123").is_file(), "foto de perfil nunca é apagada");
    assert!(!p.join("999.jpg").exists(), "capa fora da biblioteca sai");
    assert!(!p.join("100.jpg").exists(), "capa mais antiga sai ao passar do limite");
    assert!(p.join("200.jpg").is_file(), "capa mais recente fica");
}

#[test]
fn regras_de_exclusao_por_jogo_tiram_subpastas_e_extensoes_do_backup() {
    let casa = TempDir::new().unwrap();
    let save = casa.path().join("save");
    let destino = casa.path().join("backups");
    escrever(save.join("slot1.sav"), "progresso");
    escrever(save.join("screenshots/foto1.png"), &"x".repeat(5000));
    escrever(save.join("clip.mp4"), &"y".repeat(8000));

    assert_eq!(backups::normalizar_regra(" *.MP4 "), Some(".mp4".into()));
    assert_eq!(backups::normalizar_regra("Screenshots/"), Some("screenshots".into()));

    let regras = vec!["screenshots".into(), ".mp4".into()];
    let (tamanho, _) = backups::medir_com(std::slice::from_ref(&save), &regras);
    assert_eq!(tamanho, "progresso".len() as u64);

    let alvo = Alvo { nome: "Jogo Pesado", steam: None, pasta: None, perfil: "", ignorados: &regras };
    let Guardado::Novo(arquivo) =
        backups::guardar(&destino, &alvo, std::slice::from_ref(&save), &Ambiente::deste_pc(), Origem::Normal).unwrap()
    else {
        panic!("esperava novo backup");
    };
    let mut zip = zip::ZipArchive::new(fs::File::open(arquivo).unwrap()).unwrap();
    let nomes: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned()).collect();
    assert!(nomes.iter().any(|n| n.ends_with("slot1.sav")));
    assert!(!nomes.iter().any(|n| n.contains("screenshots") || n.ends_with(".mp4")));
}

#[test]
fn exportar_tudo_leva_o_backup_mais_recente_de_cada_jogo_e_recusa_subpasta() {
    let casa = TempDir::new().unwrap();
    let origem = casa.path().join("backups");
    let pendrive = casa.path().join("pendrive");
    let save1 = casa.path().join("s1");
    let save2 = casa.path().join("s2");
    escrever(save1.join("a.sav"), "v1");
    escrever(save2.join("b.sav"), "b1");
    let amb = Ambiente::deste_pc();
    backups::guardar(&origem, &alvo("Jogo Um"), std::slice::from_ref(&save1), &amb, Origem::Normal).unwrap();
    escrever(save1.join("a.sav"), "v2");
    backups::guardar(&origem, &alvo("Jogo Um"), std::slice::from_ref(&save1), &amb, Origem::Normal).unwrap();
    backups::guardar(&origem, &alvo("Jogo Dois"), std::slice::from_ref(&save2), &amb, Origem::Normal).unwrap();

    assert!(backups::exportar_tudo(&origem, &origem.join("dentro")).is_err());
    let (jogos, bytes) = backups::exportar_tudo(&origem, &pendrive).unwrap();
    assert_eq!(jogos, 2);
    assert!(bytes > 0);
    assert_eq!(backups::listar(&pendrive, "Jogo Um").len(), 1);
    assert_eq!(backups::listar(&pendrive, "Jogo Dois").len(), 1);
}

#[test]
fn backup_fixado_nunca_e_apagado_e_listar_arquivos_mostra_conteudo() {
    let casa = TempDir::new().unwrap();
    let destino = casa.path().join("backups");
    let save = casa.path().join("save");
    let amb = Ambiente::deste_pc();
    escrever(save.join("slot1.sav"), "v1");
    escrever(save.join("sub/mapa.dat"), "mapa");
    let Guardado::Novo(primeira) =
        backups::guardar(&destino, &alvo("Jogo Pin"), std::slice::from_ref(&save), &amb, Origem::Automatica).unwrap()
    else {
        panic!("esperava primeiro backup");
    };
    let arquivos = backups::listar_arquivos(&primeira).unwrap();
    assert_eq!(arquivos, vec![("slot1.sav".into(), 2), ("sub/mapa.dat".into(), 4)]);

    let mut fixadas = std::collections::BTreeSet::new();
    fixadas.insert(primeira.file_name().unwrap().to_string_lossy().into_owned());
    escrever(save.join("slot1.sav"), "v2");
    backups::guardar(&destino, &alvo("Jogo Pin"), std::slice::from_ref(&save), &amb, Origem::Automatica).unwrap();
    escrever(save.join("slot1.sav"), "v3");
    backups::guardar(&destino, &alvo("Jogo Pin"), std::slice::from_ref(&save), &amb, Origem::Automatica).unwrap();

    // Limite de 1 automático: a 2ª sai, mas a 1ª (fixada) e a 3ª (mais recente) permanecem.
    backups::aparar_com(&destino, "Jogo Pin", "", 1, &fixadas);
    let restantes = backups::listar(&destino, "Jogo Pin");
    assert_eq!(restantes.len(), 2);
    assert!(restantes.iter().any(|c| c.arquivo == primeira));
}

#[test]
fn importar_preserva_registro_seguro_recusa_inseguro_e_restaurar_vence_somente_leitura() {
    use saveplus_core::windows_registry::{ChaveReg, SnapshotRegistro, ValorReg};
    use std::io::Write;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    let casa = TempDir::new().unwrap();
    let destino = casa.path().join("backups");
    let amb = Ambiente::deste_pc();

    // 1) Zip contendo apenas _registro.json seguro é aceito e preservado em `importar` / `planejar`.
    let zip_reg = casa.path().join("reg_ok.zip");
    {
        let mut raiz = ChaveReg::default();
        raiz.valores.insert("Nivel".into(), ValorReg { tipo: 4, bytes: 9u32.to_le_bytes().to_vec() });
        let snap = SnapshotRegistro {
            versao: 1,
            chaves: [(r"Software\Funselektor Labs Inc.\Absolute Drift".to_string(), raiz)].into_iter().collect(),
        };
        let mut z = ZipWriter::new(fs::File::create(&zip_reg).unwrap());
        z.start_file("_save.json", SimpleFileOptions::default()).unwrap();
        z.write_all(br#"{"versao":1,"jogo":"Absolute Drift","steam":null,"raizes":[],"sistema":"windows"}"#).unwrap();
        z.start_file("_registro.json", SimpleFileOptions::default()).unwrap();
        z.write_all(&serde_json::to_vec(&snap).unwrap()).unwrap();
        z.finish().unwrap();
    }
    let importado = backups::importar(&destino, &alvo("Absolute Drift"), &zip_reg).unwrap();
    let plano = backups::planejar(&importado, &amb, None, &[], |_| true).unwrap();
    assert!(plano.tem_registro);
    assert!(backups::listar_arquivos(&importado).unwrap().iter().any(|(n, _)| n.contains("Registro")));

    // 2) Zip com chave insegura em _registro.json é recusado na importação.
    let zip_ruim = casa.path().join("reg_ruim.zip");
    {
        let snap = SnapshotRegistro {
            versao: 1,
            chaves: [(r"Software\Microsoft\Windows\CurrentVersion\Run".to_string(), ChaveReg::default())]
                .into_iter()
                .collect(),
        };
        let mut z = ZipWriter::new(fs::File::create(&zip_ruim).unwrap());
        z.start_file("_registro.json", SimpleFileOptions::default()).unwrap();
        z.write_all(&serde_json::to_vec(&snap).unwrap()).unwrap();
        z.finish().unwrap();
    }
    assert!(backups::importar(&destino, &alvo("Absolute Drift"), &zip_ruim).is_err());

    // 3) Restaurar sobrescreve arquivo de save mesmo marcado como somente leitura.
    let save = casa.path().join("save_ro");
    escrever(save.join("slot.sav"), "bom");
    let Guardado::Novo(copia_boa) =
        backups::guardar(&destino, &alvo("JogoRO"), std::slice::from_ref(&save), &amb, Origem::Normal).unwrap()
    else {
        panic!("esperava backup");
    };
    escrever(save.join("slot.sav"), "alterado");
    let arq = save.join("slot.sav");
    let mut perms = fs::metadata(&arq).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&arq, perms).unwrap();

    let plano = backups::planejar(&copia_boa, &amb, None, std::slice::from_ref(&save), |_| true).unwrap();
    backups::restaurar(&destino, &alvo("JogoRO"), std::slice::from_ref(&save), &amb, &plano).unwrap();
    assert_eq!(fs::read_to_string(&arq).unwrap(), "bom");
}

#[test]
fn detecta_heroic_xbox_e_garrafas_do_mac() {
    let casa = TempDir::new().unwrap();
    let base = Base::embutida();

    // 1) Heroic Games Launcher (Legendary + GOG)
    let jogo_epic = casa.path().join("jogos/Celeste");
    fs::create_dir_all(&jogo_epic).unwrap();
    let installed = serde_json::json!({
        "celeste": { "title": "Celeste", "install_path": jogo_epic.to_string_lossy() }
    });
    escrever(casa.path().join("cfg/heroic/legendaryConfig/legendary/installed.json"), &installed.to_string());
    let achados_heroic = detection::heroic(&casa.path().join("cfg"), &base);
    assert_eq!(achados_heroic.len(), 1);
    assert_eq!(achados_heroic[0].nome, "Celeste");
    assert_eq!(achados_heroic[0].loja, Some("Heroic"));

    // 2) XboxGames folder detection
    let xbox_dir = casa.path().join("XboxGames");
    fs::create_dir_all(xbox_dir.join("Hollow Knight")).unwrap();
    let achados_xbox = detection::xbox(std::slice::from_ref(&xbox_dir), &casa.path().join("local"), &base);
    assert!(achados_xbox.iter().any(|j| j.nome == "Hollow Knight" && j.loja == Some("Xbox")));

    // 3) CrossOver / Whisky bottle detection on macOS
    let garrafa = casa.path().join("home/Library/Application Support/CrossOver/Bottles/SteamWin/drive_c");
    fs::create_dir_all(garrafa.join("Games/Hollow Knight")).unwrap();
    fs::create_dir_all(garrafa.join("users/crossover/AppData/LocalLow/Team Cherry")).unwrap();
    let achados_mac = detection::garrafas_mac(&casa.path().join("home"), &base);
    assert!(achados_mac.iter().any(|j| j.nome == "Hollow Knight" && j.loja == Some("CrossOver")));
    let garrafas = saveplus_core::paths::garrafas_do_mac(&casa.path().join("home"));
    assert_eq!(garrafas.len(), 1);
    assert!(garrafas[0].local_appdata.ends_with("users/crossover/AppData/Local"));
}

#[test]
fn comparar_backups_mostra_diferencas_e_verificar_tudo_acha_corrompido() {
    let casa = TempDir::new().unwrap();
    let destino = casa.path().join("backups");
    let save = casa.path().join("save");
    let amb = Ambiente::deste_pc();

    escrever(save.join("igual.dat"), "fixo");
    escrever(save.join("mudou.dat"), "v1");
    escrever(save.join("saiu.dat"), "adeus");
    let Guardado::Novo(b1) =
        backups::guardar(&destino, &alvo("JogoDiff"), std::slice::from_ref(&save), &amb, Origem::Normal).unwrap()
    else {
        panic!("esperava b1");
    };

    fs::remove_file(save.join("saiu.dat")).unwrap();
    escrever(save.join("mudou.dat"), "versao-2-maior");
    escrever(save.join("novo.dat"), "ola");
    let Guardado::Novo(b2) =
        backups::guardar(&destino, &alvo("JogoDiff"), std::slice::from_ref(&save), &amb, Origem::Normal).unwrap()
    else {
        panic!("esperava b2");
    };

    let diff = backups::comparar_backups(&b2, &b1).unwrap();
    assert_eq!(diff.iguais, 1);
    assert_eq!(diff.adicionados, vec![("novo.dat".into(), 3)]);
    assert_eq!(diff.alterados, vec![("mudou.dat".into(), 2, 14)]);
    assert_eq!(diff.removidos, vec![("saiu.dat".into(), 5)]);

    // Ambos íntegros inicialmente.
    let rel_ok = backups::verificar_tudo(&destino, |_, _, _| {});
    assert_eq!(rel_ok.verificados, 2);
    assert_eq!(rel_ok.ok, 2);
    assert!(rel_ok.corrompidos.is_empty());

    // Corrompe um dos arquivos zip e verifica que `verificar_tudo` detecta.
    fs::write(&b1, b"nao e um zip valido").unwrap();
    let rel_ruim = backups::verificar_tudo(&destino, |_, _, _| {});
    assert_eq!(rel_ruim.verificados, 2);
    assert_eq!(rel_ruim.ok, 1);
    assert_eq!(rel_ruim.corrompidos.len(), 1);
    assert_eq!(rel_ruim.corrompidos[0].1, b1);
}

#[test]
fn logo_png_recorta_margem_transparente_e_fica_no_cache() {
    let mut img = image::RgbaImage::from_pixel(100, 60, image::Rgba([0, 0, 0, 0]));
    for y in 20..35 {
        for x in 30..70 {
            img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
        }
    }
    let recortada = saveplus_core::covers::recortar_transparente(&img);
    assert!(recortada.width() < 50 && recortada.width() >= 40);
    assert!(recortada.height() < 25 && recortada.height() >= 15);
    let nomes = saveplus_core::covers::nomes_no_cache("eldenring", Some(1245620), Some("ABC"), None);
    assert!(nomes.contains(&"1245620_logo.png".to_string()));
    assert!(nomes.contains(&"ms_ABC_logo.png".to_string()));
    assert!(nomes.contains(&"sgdb_eldenring_logo.png".to_string()));
    assert_eq!(saveplus_core::covers::codificar_url_sgdb("Zelda: Breath of the Wild"), "Zelda%3A%20Breath%20of%20the%20Wild");
}

#[test]
fn enxugar_antigos_preserva_recente_manual_e_fixado_e_importar_tudo_restaura_pacote() {
    let casa = TempDir::new().unwrap();
    let origem = casa.path().join("backups");
    let pacote = casa.path().join("pendrive");
    let outro_pc = casa.path().join("outro_pc");
    let save = casa.path().join("save");
    let amb = Ambiente::deste_pc();

    // Cria 4 backups do mesmo jogo: 1 manual, 2 automáticos antigos (1 fixado) e 1 automático mais recente.
    escrever(save.join("slot.sav"), "v1-manual");
    let Guardado::Novo(manual) =
        backups::guardar(&origem, &alvo("Celeste"), std::slice::from_ref(&save), &amb, Origem::Normal).unwrap()
    else {
        panic!("esperava manual");
    };
    std::thread::sleep(Duration::from_millis(1100));

    escrever(save.join("slot.sav"), "v2-auto-fixado");
    let Guardado::Novo(auto_fixado) =
        backups::guardar(&origem, &alvo("Celeste"), std::slice::from_ref(&save), &amb, Origem::Automatica).unwrap()
    else {
        panic!("esperava auto_fixado");
    };
    std::thread::sleep(Duration::from_millis(1100));

    escrever(save.join("slot.sav"), "v3-auto-removivel");
    let Guardado::Novo(auto_velho) =
        backups::guardar(&origem, &alvo("Celeste"), std::slice::from_ref(&save), &amb, Origem::Automatica).unwrap()
    else {
        panic!("esperava auto_velho");
    };
    std::thread::sleep(Duration::from_millis(1100));

    escrever(save.join("slot.sav"), "v4-auto-mais-recente");
    let Guardado::Novo(auto_novo) =
        backups::guardar(&origem, &alvo("Celeste"), std::slice::from_ref(&save), &amb, Origem::Automatica).unwrap()
    else {
        panic!("esperava auto_novo");
    };

    let mut fixadas = std::collections::BTreeSet::new();
    fixadas.insert(auto_fixado.file_name().unwrap().to_string_lossy().into_owned());
    let (removidos, bytes) = backups::enxugar_antigos(&origem, "Celeste", &fixadas);
    assert_eq!(removidos, 1);
    assert!(bytes > 0);
    assert!(manual.exists(), "manual deve ficar");
    assert!(auto_fixado.exists(), "fixado deve ficar");
    assert!(!auto_velho.exists(), "automático antigo não fixado deve sair");
    assert!(auto_novo.exists(), "mais recente do perfil deve ficar");

    // Exporta pacote e importa no outro PC; corrompido é ignorado e reimportar não duplica.
    let (exp_jogos, _) = backups::exportar_tudo(&origem, &pacote).unwrap();
    assert_eq!(exp_jogos, 1);
    let pasta_celeste = backups::pasta_do_jogo(&pacote, "Celeste");
    fs::write(pasta_celeste.join("2025-01-01_00-00-00.zip"), b"lixo corrompido").unwrap();

    let (imp_jogos, imp_copias, ignorados) = backups::importar_tudo(&pacote, &outro_pc).unwrap();
    assert_eq!(imp_jogos, 1);
    assert_eq!(imp_copias, 1);
    assert_eq!(ignorados, 1);
    assert_eq!(backups::listar(&outro_pc, "Celeste").len(), 1);

    // Segunda importação da mesma pasta não sobrescreve nem duplica.
    let (imp2_jogos, imp2_copias, imp2_ign) = backups::importar_tudo(&pacote, &outro_pc).unwrap();
    assert_eq!(imp2_jogos, 0);
    assert_eq!(imp2_copias, 0);
    assert_eq!(imp2_ign, 2);
}

#[test]
fn comparar_com_atual_e_exportar_selecionados_funcionam() {
    let casa = TempDir::new().unwrap();
    let destino = casa.path().join("backups");
    let saida = casa.path().join("parcial");
    let save1 = casa.path().join("save1");
    let save2 = casa.path().join("save2");
    let amb = Ambiente::deste_pc();

    escrever(save1.join("fixo.dat"), "igual");
    escrever(save1.join("progresso.sav"), "capitulo-1");
    escrever(save1.join("temp.sav"), "apagar");
    let Guardado::Novo(backup1) =
        backups::guardar(&destino, &alvo("Jogo Um"), std::slice::from_ref(&save1), &amb, Origem::Normal).unwrap()
    else {
        panic!("esperava backup1");
    };
    escrever(save2.join("mundo.sav"), "dois");
    assert!(backups::guardar(&destino, &alvo("Jogo Dois"), std::slice::from_ref(&save2), &amb, Origem::Normal).is_ok());

    // Altera o save atual no disco e compara diretamente com o backup sem criar zip novo.
    fs::remove_file(save1.join("temp.sav")).unwrap();
    escrever(save1.join("progresso.sav"), "capitulo-2-avancado");
    escrever(save1.join("extra.sav"), "novo");

    let diff = backups::comparar_com_atual(&backup1, &alvo("Jogo Um"), std::slice::from_ref(&save1), &amb, &destino)
        .unwrap();
    assert_eq!(diff.iguais, 1);
    assert_eq!(diff.adicionados, vec![("extra.sav".into(), 4)]);
    assert_eq!(diff.alterados, vec![("progresso.sav".into(), 10, 19)]);
    assert_eq!(diff.removidos, vec![("temp.sav".into(), 6)]);

    // Exportar selecionados leva apenas o jogo escolhido.
    let (qtd, bytes) = backups::exportar_selecionados(&destino, &saida, &["Jogo Um".into()]).unwrap();
    assert_eq!(qtd, 1);
    assert!(bytes > 0);
    assert_eq!(backups::listar(&saida, "Jogo Um").len(), 1);
    assert!(backups::listar(&saida, "Jogo Dois").is_empty());
}
