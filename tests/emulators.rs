//! Cada jogo de um emulador vira um card, com o nome e só o save dele.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use saveplus_core::database::{Base, Entrada};
use saveplus_core::library::{Jogo, montar};
use saveplus_core::paths::Ambiente;
use saveplus_core::config::Config;
use saveplus_core::emulators;
use saveplus_core::backups::{self, Alvo, Guardado, Origem};
use saveplus_core::watcher::{Cena, Evento, Vigia};
use tempfile::TempDir;

const TOMODACHI: &str = "Tomodachi Life: Living the Dream";

fn pc(raiz: &Path) -> Ambiente {
    let home = raiz.join("Users/ana");
    Ambiente {
        appdata: home.join("AppData/Roaming"),
        local_appdata: home.join("AppData/Local"),
        documentos: home.join("Documents"),
        home,
        ..Default::default()
    }
}

fn escrever(caminho: impl AsRef<Path>, dados: impl AsRef<[u8]>) {
    fs::create_dir_all(caminho.as_ref().parent().unwrap()).unwrap();
    fs::write(caminho, dados).unwrap();
}

/// Como um `ExtraData0` de verdade: número do jogo, a pessoa e o tipo do save no byte 32.
fn no_ryujinx(amb: &Ambiente, ordem: u32, numero: u64, tipo: u8) -> PathBuf {
    let pasta = amb.appdata.join(format!("Ryujinx/bis/user/save/{ordem:016x}"));
    let mut dados = vec![0u8; 512];
    dados[..8].copy_from_slice(&numero.to_le_bytes());
    dados[8] = 1;
    dados[32] = tipo;
    dados[64..72].copy_from_slice(&numero.to_le_bytes());
    escrever(pasta.join("ExtraData0"), &dados);
    escrever(pasta.join("0/Player.sav"), "1");
    pasta
}

fn sfo(titulo: &str) -> Vec<u8> {
    let nomes = b"CATEGORY\0TITLE\0\0";
    let valores = [b"SD\0\0", titulo.as_bytes(), b"\0"].concat();
    let mut dados = b"\0PSF\x01\x01\0\0".to_vec();
    let inicio = 20 + 32;
    for n in [inicio, inicio + nomes.len(), 2] {
        dados.extend((n as u32).to_le_bytes());
    }
    for (nome, tamanho, onde) in [(0u16, 3u32, 0u32), (9, titulo.len() as u32 + 1, 4)] {
        dados.extend(nome.to_le_bytes());
        dados.extend(0x0204u16.to_le_bytes());
        for n in [tamanho, tamanho, onde] {
            dados.extend(n.to_le_bytes());
        }
    }
    [dados, nomes.to_vec(), valores].concat()
}

fn base() -> Base {
    let jogo = |nome: &'static str, caminhos: &[&'static str]| Entrada {
        nome: nome.into(),
        caminhos: caminhos.iter().map(|c| (*c).into()).collect(),
        ..Default::default()
    };
    Base::nova(vec![jogo("Ryujinx", &["<winAppData>/Ryujinx/bis/user/save"]), jogo("Lost Lands: Ice Spell", &[])])
}

fn cards(jogos: &[Jogo]) -> Vec<(&str, Vec<PathBuf>)> {
    jogos.iter().map(|j| (j.nome.as_str(), j.saves.clone())).collect()
}

#[test]
fn cada_jogo_do_emulador_tem_o_proprio_card() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let tomodachi = no_ryujinx(&amb, 1, 0x0100_51f0_207b_2000, 1);
    // Existe no computador também, então o card diz que este é o do Switch.
    let dos_dois = no_ryujinx(&amb, 2, 0x0100_0030_151b_0000, 1);
    // Fora da lista, com o título que o próprio Ryujinx anotou, e sem título nenhum.
    let anotado = no_ryujinx(&amb, 3, 0x0100_0000_dead_0000, 3);
    escrever(amb.appdata.join("Ryujinx/games/01000000dead0000/gui/metadata.json"), r#"{"title": "Jogo™ Novo"}"#);
    let sem_nome = no_ryujinx(&amb, 4, 0x0100_0000_beef_0000, 1);
    // Um save do sistema e uma pasta sem dono não viram jogo.
    no_ryujinx(&amb, 5, 0x0100_0000_0000_1000, 0);
    escrever(amb.appdata.join("Ryujinx/bis/user/save/0000000000000006/0/x"), "1");
    let config = Config { destino: raiz.path().join("copias"), ..Default::default() };
    let jogos = montar(&base(), &config, &amb, vec![]);
    let certos = vec![
        ("Jogo Novo", vec![anotado]),
        ("Lost Lands: Ice Spell (Switch)", vec![dos_dois]),
        ("Switch 01000000BEEF0000", vec![sem_nome]),
        (TOMODACHI, vec![tomodachi]),
    ];
    assert_eq!(cards(&jogos), certos);
    assert!(jogos.iter().all(|j| j.emulador == Some("Ryujinx") && j.steam.is_none()));
    assert_eq!(jogos[1].capa_da_steam, Some(846690));
    assert_eq!(jogos[3].capa_do_console.as_deref(), Some("switch/US/BLFGA"));
}

#[test]
fn outros_emuladores_que_dizem_de_quem_e_o_save() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let pessoa = amb.appdata.join("eden/nand/user/save/0000000000000000/0123456789ABCDEF0123456789ABCDEF");
    escrever(pessoa.join("0100000000010000/save.bin"), "1");
    escrever(pessoa.join("outra/save.bin"), "1");
    let psp = amb.documentos.join("PPSSPP/PSP/SAVEDATA");
    for pasta in ["ULUS10041DATA00", "ULUS10041DATA01"] {
        escrever(psp.join(pasta).join("PARAM.SFO"), sfo("Jogo  de®\nBolso"));
    }
    escrever(psp.join("ULUS99999/PARAM.SFO"), "estragado");
    let config = Config { destino: raiz.path().join("copias"), ..Default::default() };
    let jogos = montar(&base(), &config, &amb, vec![]);
    let certos = vec![
        ("Jogo de Bolso", vec![psp.join("ULUS10041DATA00"), psp.join("ULUS10041DATA01")]),
        ("Super Mario Odyssey", vec![pessoa.join("0100000000010000")]),
    ];
    assert_eq!(cards(&jogos), certos);
}

#[test]
fn separa_saves_de_cemu_dolphin_e_3ds() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());

    // Cemu (Wii U) com meta.xml em title/
    let cemu_save = amb.appdata.join("Cemu/mlc01/usr/save/00050000/101c9400");
    escrever(cemu_save.join("user/80000001/game_data.sav"), "1");
    escrever(
        amb.appdata.join("Cemu/mlc01/usr/title/00050000/101c9400/meta/meta.xml"),
        "<menu><longname_en>The Legend of Zelda: Breath of the Wild</longname_en><product_code>WUP-P-ALZE</product_code><company_code>0001</company_code></menu>",
    );

    // Dolphin (Wii): 524d4745 == "RMGE" (Super Mario Galaxy)
    let wii_save = amb.appdata.join("Dolphin Emulator/Wii/title/00010000/524d4745");
    escrever(wii_save.join("data/MarioGalaxy.bin"), "1");

    // Azahar (3DS) com SMDH em content/
    let n3ds_jogo = amb.appdata.join(
        "Azahar/sdmc/Nintendo 3DS/00000000000000000000000000000000/00000000000000000000000000000000/title/00040000/001b5000",
    );
    let n3ds_save = n3ds_jogo.join("data/00000001");
    escrever(n3ds_save.join("main"), "1");
    let mut smdh = vec![0u8; 0x400];
    smdh[..4].copy_from_slice(b"SMDH");
    for (i, u) in "Pokemon Ultra Sun".encode_utf16().enumerate() {
        smdh[0x288 + i * 2..0x288 + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
    }
    escrever(n3ds_jogo.join("content/icon.smdh"), &smdh);

    let config = Config { destino: raiz.path().join("copias"), ..Default::default() };
    let jogos = montar(&base(), &config, &amb, vec![]);

    let zelda = jogos.iter().find(|j| j.nome == "The Legend of Zelda: Breath of the Wild").unwrap();
    assert_eq!(zelda.emulador, Some("Cemu"));
    assert_eq!(zelda.capa_do_console.as_deref(), Some("wiiu/US/ALZE01"));
    assert_eq!(zelda.saves, vec![cemu_save]);

    let mario = jogos.iter().find(|j| j.nome == "Super Mario Galaxy").unwrap();
    assert_eq!(mario.emulador, Some("Dolphin"));
    assert_eq!(mario.capa_do_console.as_deref(), Some("wii/US/RMGE01"));
    assert_eq!(mario.saves, vec![wii_save]);

    let poke = jogos.iter().find(|j| j.nome == "Pokemon Ultra Sun").unwrap();
    assert_eq!(poke.emulador, Some("Azahar"));
    assert_eq!(poke.saves, vec![n3ds_save]);
}

#[test]
fn o_backup_antigo_do_emulador_fica_e_o_save_nao_vai_para_outro_jogo() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let destino = raiz.path().join("copias");
    let config = Config { destino: destino.clone(), ..Default::default() };
    let tudo = no_ryujinx(&amb, 1, 0x0100_51f0_207b_2000, 1).parent().unwrap().to_path_buf();
    let antigo = Alvo { nome: "Ryujinx", steam: None, pasta: None, perfil: "", ignorados: &[] };
    backups::guardar(&destino, &antigo, &[tudo], &amb, Origem::Normal).unwrap();
    let jogos = montar(&base(), &config, &amb, vec![]);
    assert_eq!(jogos.len(), 2);
    assert_eq!((jogos[0].nome.as_str(), jogos[0].copias.len(), jogos[0].saves.len()), ("Ryujinx", 1, 0));
    let Ok(Guardado::Novo(copia)) = backups::guardar(&destino, &jogos[1].alvo(), &jogos[1].saves, &amb, Origem::Normal)
    else {
        panic!("primeiro backup")
    };
    let planejar = |amb: &Ambiente, jogo: &Jogo| {
        let plano = backups::planejar(&copia, amb, None, &jogo.saves, |p| jogo.aceita(amb, p)).unwrap();
        (plano.passos[0].pasta.clone(), plano.passos[0].palpite.clone())
    };
    assert_eq!(planejar(&amb, &jogos[1]), (Some(jogos[1].saves[0].clone()), None));

    // Em outro computador, a pasta 1 é de outro jogo, e a deste é a 2.
    let outro = pc(&raiz.path().join("outro"));
    no_ryujinx(&outro, 1, 0x0100_0000_0001_0000, 1);
    let certa = no_ryujinx(&outro, 2, 0x0100_51f0_207b_2000, 1);
    let vazio = Config { destino: raiz.path().join("nada"), ..Default::default() };
    let jogos = montar(&base(), &vazio, &outro, vec![]);
    let jogo = jogos.iter().find(|j| j.nome == TOMODACHI).unwrap();
    assert_eq!(planejar(&outro, jogo), (None, Some(certa)));
}

#[test]
fn com_o_emulador_aberto_conta_o_jogo_que_gravou() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let save = no_ryujinx(&amb, 1, 0x0100_51f0_207b_2000, 1);
    no_ryujinx(&amb, 2, 0x0100_0000_0001_0000, 1);
    let config = Config { destino: raiz.path().join("copias"), ..Default::default() };
    let base = Arc::new(base());
    let montada = |amb: &Ambiente| Arc::new(montar(&base, &config, amb, vec![]));
    let mut cena = Cena {
        jogos: montada(&amb),
        base: base.clone(),
        amb: amb.clone(),
        destino: config.destino.clone(),
        intervalo: Duration::from_secs(60),
        manter: 10,
    };
    let programa = [PathBuf::from("/programas/Ryujinx.exe")];
    let (mut vigia, mut agora) = (Vigia::default(), Instant::now());
    let mut passar = |vigia: &mut Vigia, cena: &Cena, segundos: u64, aberto: bool| {
        let mut eventos = Vec::new();
        for _ in 0..segundos / 5 {
            agora += Duration::from_secs(5);
            eventos.extend(vigia.olhar(agora, if aberto { &programa } else { &[] }, cena));
        }
        eventos
    };
    std::thread::sleep(Duration::from_millis(1100));
    let eventos = passar(&mut vigia, &cena, 60, true);
    assert_eq!(eventos, [Evento::Programa("ryujinx".into(), programa[0].clone())], "nenhum jogo gravou ainda");
    std::thread::sleep(Duration::from_millis(1100));
    escrever(save.join("0/Player.sav"), "ilha nova");
    let chave = cena.base.chave_do_jogo(TOMODACHI);
    let eventos = passar(&mut vigia, &cena, 30, true);
    assert_eq!(eventos, [Evento::Abriu(chave.clone())]);
    std::thread::sleep(Duration::from_millis(1100));
    // Um jogo aberto pela primeira vez entra na lista com o emulador ainda aberto.
    no_ryujinx(&amb, 3, 0x0100_0000_beef_0000, 1);
    assert!(passar(&mut vigia, &cena, 30, true).contains(&Evento::ForaDaLista));
    cena.jogos = montada(&amb);
    vigia.cena_nova();
    let eventos = passar(&mut vigia, &cena, 60, false);
    let guardado = |c: &str| eventos.iter().any(|e| matches!(e, Evento::Guardado { chave, .. } if chave == c));
    assert!(guardado(&chave) && guardado("switch01000000beef0000"), "{eventos:?}");
    assert!(backups::listar(&config.destino, "Super Mario Odyssey").is_empty());
}

#[test]
fn busca_jogos_de_switch_com_capa_para_adicionar() {
    let achados = saveplus_core::emulators::buscar_switch("Super Mario Odyssey", 10);
    let mario = achados.first().expect("Super Mario Odyssey está na lista embutida");
    assert_eq!(mario.nome, "Super Mario Odyssey");
    assert_eq!(mario.capa.as_deref(), Some("switch/US/AAACA"));

    let tomodachi = saveplus_core::emulators::switch_por_nome(TOMODACHI).expect("Tomodachi Life está na lista");
    assert_eq!(tomodachi.capa.as_deref(), Some("switch/US/BLFGA"));
}

#[test]
fn busca_jogos_de_wii_com_capa_para_adicionar() {
    let achados = saveplus_core::emulators::buscar_wii("Super Mario Galaxy", 10);
    let galaxy = achados.first().expect("Super Mario Galaxy está na lista embutida de Wii");
    assert_eq!(galaxy.nome, "Super Mario Galaxy");
    assert!(galaxy.capa.as_deref().is_some_and(|c| c.starts_with("wii/")));
    assert!(saveplus_core::emulators::wii_por_nome("Super Mario Galaxy").is_some());
}

#[test]
fn separa_saves_de_pcsx2_gamecube_duckstation_e_retroarch() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let config = Config { destino: raiz.path().join("copias"), ..Default::default() };

    // PCSX2 (PS2): cartão em pasta com `icon.sys`
    let ps2_dir = amb.documentos.join("PCSX2/memcards/Mcd001.ps2/BASLUS-20312FINAL");
    let mut icon_sys = vec![0u8; 0x104];
    icon_sys[0..4].copy_from_slice(b"PS2D");
    icon_sys[0xC0..0xC0 + 14].copy_from_slice(b"Final Fantasy ");
    fs::create_dir_all(&ps2_dir).unwrap();
    fs::write(ps2_dir.join("icon.sys"), &icon_sys).unwrap();
    fs::write(ps2_dir.join("BASLUS-20312FINAL"), b"dados").unwrap();

    // Dolphin (GameCube): arquivo `.gci` com ID6 `GALE01`
    let gc_dir = amb.appdata.join("Dolphin Emulator/GC/USA/Card A");
    let mut gci = vec![0u8; 0x80];
    gci[0..6].copy_from_slice(b"GALE01");
    fs::create_dir_all(&gc_dir).unwrap();
    fs::write(gc_dir.join("01-GALE-SuperSmashBros.gci"), &gci).unwrap();

    // DuckStation (PS1): cartão por jogo (e um cartão compartilhado que deve ser ignorado)
    let ps1_dir = amb.documentos.join("DuckStation/memcards");
    fs::create_dir_all(&ps1_dir).unwrap();
    fs::write(ps1_dir.join("Metal Gear Solid (SLUS-00594)_1.mcd"), b"mcd").unwrap();
    fs::write(ps1_dir.join("shared_card_1.mcd"), b"compartilhado").unwrap();

    // RetroArch: saves em subpasta de core com arquivo acompanhante `.rtc`
    let ra_dir = amb.appdata.join("RetroArch/saves/mGBA");
    fs::create_dir_all(&ra_dir).unwrap();
    fs::write(ra_dir.join("Chrono Trigger (USA).srm"), b"sram").unwrap();
    fs::write(ra_dir.join("Chrono Trigger (USA).rtc"), b"relogio").unwrap();

    let jogos = montar(&base(), &config, &amb, vec![]);
    let nomes: Vec<&str> = jogos.iter().map(|j| j.nome.as_str()).collect();

    let ps2 = jogos.iter().find(|j| j.nome == "Final Fantasy").expect(&format!("PS2 faltou: {nomes:?}"));
    assert_eq!(ps2.emulador, Some("PCSX2"));
    assert_eq!(ps2.capa_do_console.as_deref(), Some("ps2/US/SLUS-20312"));

    let gc = jogos.iter().find(|j| j.emulador == Some("Dolphin")).expect(&format!("GC faltou: {nomes:?}"));
    assert_eq!(gc.capa_do_console.as_deref(), Some("wii/US/GALE01"));

    let ps1 = jogos.iter().find(|j| j.nome == "Metal Gear Solid").expect(&format!("PS1 faltou: {nomes:?}"));
    assert_eq!(ps1.emulador, Some("DuckStation"));
    assert_eq!(ps1.capa_do_console.as_deref(), Some("ps1/US/SLUS-00594"));
    let cartoes: Vec<_> = jogos.iter().filter(|j| emulators::cartao(&j.nome).is_some()).collect();
    assert!(cartoes.len() == 1 && cartoes[0].nome.contains("shared"), "o compartilhado fica à parte: {nomes:?}");

    let ra = jogos.iter().find(|j| j.nome == "Chrono Trigger").expect(&format!("RetroArch faltou: {nomes:?}"));
    assert_eq!(ra.emulador, Some("RetroArch"));
    assert_eq!(ra.saves.len(), 2, "deve agrupar .srm e .rtc no mesmo jogo");
}

#[test]
fn separa_saves_de_shadps4_xenia_melonds_e_mgba() {
    let casa = TempDir::new().unwrap();
    let amb = pc(casa.path());
    let config = Config { destino: casa.path().join("copias"), ..Config::default() };

    // shadPS4 (PS4): save em user/savedata/1/CUSA00900 com param.sfo
    let ps4_dir = amb.appdata.join("shadPS4/user/savedata/1/CUSA00900");
    fs::create_dir_all(&ps4_dir).unwrap();
    fs::write(ps4_dir.join("param.sfo"), sfo("Bloodborne")).unwrap();
    fs::write(ps4_dir.join("userdata0000"), b"hunter").unwrap();

    // Xenia (Xbox 360): save em content/<perfil>/<title_id>/00000001
    let xenia_dir = amb.documentos.join("Xenia/content/E0000123456789AB/4D530877/00000001");
    fs::create_dir_all(&xenia_dir).unwrap();
    fs::write(xenia_dir.join("save.dat"), b"halo").unwrap();

    // melonDS (DS): save .sav em saves/
    let ds_dir = amb.appdata.join("melonDS/saves");
    fs::create_dir_all(&ds_dir).unwrap();
    fs::write(ds_dir.join("Pokemon HeartGold (USA).sav"), b"poke").unwrap();

    // mGBA (GBA): save .sav em saves/
    let gba_dir = amb.appdata.join("mGBA/saves");
    fs::create_dir_all(&gba_dir).unwrap();
    fs::write(gba_dir.join("Metroid Fusion (USA).sav"), b"samus").unwrap();

    let jogos = montar(&base(), &config, &amb, vec![]);
    let nomes: Vec<&str> = jogos.iter().map(|j| j.nome.as_str()).collect();

    let ps4 = jogos.iter().find(|j| j.nome.starts_with("Bloodborne")).expect(&format!("PS4 faltou: {nomes:?}"));
    assert_eq!(ps4.emulador, Some("shadPS4"));

    let x360 = jogos.iter().find(|j| j.nome == "Xbox 360 4D530877").expect(&format!("Xenia faltou: {nomes:?}"));
    assert_eq!(x360.emulador, Some("Xenia"));

    let ds = jogos.iter().find(|j| j.nome == "Pokemon HeartGold").expect(&format!("melonDS faltou: {nomes:?}"));
    assert_eq!(ds.emulador, Some("melonDS"));

    let gba = jogos.iter().find(|j| j.nome == "Metroid Fusion").expect(&format!("mGBA faltou: {nomes:?}"));
    assert_eq!(gba.emulador, Some("mGBA"));
}

#[test]
fn separa_saves_de_vita3k_snes9x_desmume_e_project64() {
    let casa = TempDir::new().unwrap();
    let amb = pc(casa.path());
    let config = Config { destino: casa.path().join("copias"), ..Config::default() };

    // Vita3K (PS Vita): ux0/user/00/savedata/PCSE00120 + título em ux0/app/PCSE00120/sce_sys/param.sfo
    let vita_save = amb.appdata.join("Vita3K/Vita3K/ux0/user/00/savedata/PCSE00120");
    let vita_app = amb.appdata.join("Vita3K/Vita3K/ux0/app/PCSE00120/sce_sys");
    fs::create_dir_all(&vita_save).unwrap();
    fs::create_dir_all(&vita_app).unwrap();
    fs::write(vita_save.join("data0001.bin"), b"persona").unwrap();
    fs::write(vita_app.join("param.sfo"), sfo("Persona 4 Golden")).unwrap();

    // Snes9x (SNES): Saves/<Jogo>.srm
    let snes = amb.documentos.join("Snes9x/Saves");
    fs::create_dir_all(&snes).unwrap();
    fs::write(snes.join("Super Metroid (USA).srm"), b"snes").unwrap();

    // DeSmuME (DS): Battery/<Jogo>.dsv
    let desmume = amb.appdata.join("DeSmuME/Battery");
    fs::create_dir_all(&desmume).unwrap();
    fs::write(desmume.join("Castlevania - Order of Ecclesia (USA).dsv"), b"ds").unwrap();

    // Project64 (N64): Save/<Jogo>.eep
    let n64 = amb.documentos.join("Project64/Save");
    fs::create_dir_all(&n64).unwrap();
    fs::write(n64.join("Super Mario 64 (USA).eep"), b"mario").unwrap();

    let jogos = montar(&base(), &config, &amb, vec![]);
    let nomes: Vec<&str> = jogos.iter().map(|j| j.nome.as_str()).collect();

    let vita = jogos.iter().find(|j| j.nome.starts_with("Persona 4 Golden")).expect(&format!("Vita3K faltou: {nomes:?}"));
    assert_eq!(vita.emulador, Some("Vita3K"));

    let snes_j = jogos.iter().find(|j| j.nome == "Super Metroid").expect(&format!("Snes9x faltou: {nomes:?}"));
    assert_eq!(snes_j.emulador, Some("Snes9x"));

    let ds_j = jogos.iter().find(|j| j.nome.starts_with("Castlevania")).expect(&format!("DeSmuME faltou: {nomes:?}"));
    assert_eq!(ds_j.emulador, Some("DeSmuME"));

    let n64_j = jogos.iter().find(|j| j.nome == "Super Mario 64").expect(&format!("Project64 faltou: {nomes:?}"));
    assert_eq!(n64_j.emulador, Some("Project64"));
}

/// Um cartão de PS1 de 128 KB: cada arquivo tem 128 bytes de ficha, e 0x51 marca o que está em uso.
fn cartao_ps1(usado: bool) -> Vec<u8> {
    let mut dados = vec![0u8; 128 * 1024];
    dados[..2].copy_from_slice(b"MC");
    for ficha in 1..16 {
        dados[ficha * 128] = if usado && ficha == 1 { 0x51 } else { 0xA0 };
    }
    dados
}

/// Um cartão de GameCube: a lista de saves fica no segundo e no terceiro blocos de 8 KB, com 0xFF no que está livre.
fn cartao_gc(usado: bool) -> Vec<u8> {
    let mut dados = vec![0u8; 64 * 0x2000];
    dados[0x2000..0x6000].fill(0xFF);
    if usado {
        dados[0x2000..0x2006].copy_from_slice(b"GALE01");
    }
    dados
}

#[test]
fn cartao_compartilhado_tem_um_backup_so_dele() {
    let raiz = TempDir::new().unwrap();
    let amb = pc(raiz.path());
    let config = Config { destino: raiz.path().join("copias"), ..Default::default() };
    let duck = amb.local_appdata.join("DuckStation/memcards");
    escrever(duck.join("shared_card_1.mcd"), cartao_ps1(true));
    escrever(duck.join("shared_card_2.mcd"), cartao_ps1(false));
    escrever(duck.join("Ape Escape_1.mcd"), cartao_ps1(true));
    let ps2 = amb.documentos.join("PCSX2/memcards");
    escrever(ps2.join("Mcd001.ps2"), b"Sony PS2 Memory Card Format 1.2.0.0 com saves");
    escrever(ps2.join("Mcd002.ps2"), vec![0xFF; 0x8000]);
    let gc = amb.documentos.join("Dolphin Emulator/GC");
    escrever(gc.join("MemoryCardA.USA.raw"), cartao_gc(true));
    escrever(gc.join("MemoryCardB.USA.raw"), cartao_gc(false));
    escrever(gc.join("SRAM.raw"), "1");
    escrever(gc.join("NetPlayTemp.USA.raw"), cartao_gc(true));

    let nomes = |jogos: &[Jogo]| jogos.iter().map(|j| j.nome.clone()).collect::<Vec<_>>();
    let jogos = montar(&base(), &config, &amb, vec![]);
    let (da_duck, do_ps2, do_gc) = (
        "DuckStation Memory Card (shared_card_1)",
        "PCSX2 Memory Card (Mcd001)",
        "Dolphin Memory Card (MemoryCardA.USA)",
    );
    assert_eq!(nomes(&jogos), ["Ape Escape", do_gc, da_duck, do_ps2]);
    let cartao = jogos.iter().find(|j| j.nome == da_duck).unwrap();
    assert_eq!((cartao.emulador, &cartao.saves), (Some("DuckStation"), &vec![duck.join("shared_card_1.mcd")]));
    assert!(emulators::cartao(&cartao.nome).is_some() && emulators::cartao("Ape Escape").is_none());

    // O backup volta para o mesmo arquivo.
    let Ok(Guardado::Novo(copia)) =
        backups::guardar(&config.destino, &cartao.alvo(), &cartao.saves, &amb, Origem::Normal)
    else {
        panic!("primeiro backup")
    };
    let plano = backups::planejar(&copia, &amb, None, &cartao.saves, |p| cartao.aceita(&amb, p)).unwrap();
    assert!(plano.pronto() && plano.total() == 1);

    // Um cartão que ficou vazio ou sumiu continua na lista, para dar para voltar ao backup.
    escrever(duck.join("shared_card_1.mcd"), cartao_ps1(false));
    assert!(nomes(&montar(&base(), &config, &amb, vec![])).contains(&da_duck.to_string()));
    fs::remove_dir_all(&duck).unwrap();
    let jogos = montar(&base(), &config, &amb, vec![]);
    let cartao = jogos.iter().find(|j| j.nome == da_duck).expect("o backup do cartão sumiu da lista");
    assert_eq!((cartao.copias.len(), cartao.saves.len()), (1, 0));
}

#[test]
fn nomes_com_acento_nao_derrubam_a_procura() {
    let casa = TempDir::new().unwrap();
    let amb = pc(casa.path());
    let config = Config { destino: casa.path().join("copias"), ..Config::default() };
    escrever(amb.appdata.join("DuckStation/memcards/Pérola Negra_1.mcd"), "1");
    escrever(amb.appdata.join("DuckStation/memcards/É Campeão SLUS-00594_1.mcd"), "1");
    escrever(amb.appdata.join("PCSX2/memcards/Cartão/BASLUS-20312FFX/dados"), "1");
    // Nove bytes, como um código de PS4, mas o quarto cai no meio de uma letra.
    escrever(amb.appdata.join("shadPS4/user/savedata/1/CUSã1234/dados"), "1");
    let jogos = montar(&base(), &config, &amb, vec![]);
    let nomes: Vec<&str> = jogos.iter().map(|j| j.nome.as_str()).collect();
    for nome in ["Pérola Negra", "É Campeão", "PS2 SLUS-20312"] {
        assert!(nomes.contains(&nome), "faltou {nome}: {nomes:?}");
    }
}

#[test]
fn xenia_guarda_so_o_save_e_nao_as_expansoes() {
    let casa = TempDir::new().unwrap();
    let amb = pc(casa.path());
    let config = Config { destino: casa.path().join("copias"), ..Config::default() };
    let conteudo = amb.documentos.join("Xenia/content");
    // Hoje: perfil, jogo e tipo. O tipo 1 é save, e os outros são expansões e atualizações baixadas.
    let novo = conteudo.join("E0000123456789AB/4D530877");
    escrever(novo.join("00000001/save/dados"), "1");
    escrever(novo.join("00000002/expansao"), "x".repeat(5000));
    escrever(conteudo.join("0000000000000000/4D530910/00000002/expansao"), "x".repeat(5000));
    // As versões antigas não separavam por perfil.
    let antigo = conteudo.join("415607E6");
    escrever(antigo.join("00000001/save/dados"), "1");
    escrever(antigo.join("00000002/expansao"), "x".repeat(5000));
    let jogos = montar(&base(), &config, &amb, vec![]);
    let achados: Vec<_> = jogos.iter().map(|j| (j.nome.as_str(), j.saves.as_slice())).collect();
    assert_eq!(
        achados,
        [
            ("Xbox 360 415607E6", [antigo.join("00000001")].as_slice()),
            ("Xbox 360 4D530877", [novo.join("00000001")].as_slice()),
        ]
    );
}
