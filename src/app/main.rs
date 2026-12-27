#![cfg_attr(windows, windows_subsystem = "windows")]

mod settings_page;
mod app;
mod tray;
mod title_bar;
mod library_page;
mod game_page;
mod sign_in_page;
mod style;
mod home_page;
mod dialogs;
mod sidebar;
mod menus;
#[cfg(target_os = "macos")]
mod macos;
mod logo;
mod logo_shapes;
mod motion;
mod cover_wall;
mod game_search;
mod selection;
#[cfg(windows)]
mod windows_frame;
mod system;
mod glass;

use std::sync::atomic::Ordering;

use eframe::egui;
use saveplus_core::updates;

fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    macos::dar_nome();
    #[cfg(not(target_os = "macos"))]
    let vez = match system::um_so::tomar_a_vez() {
        Some(trava) => trava,
        None => return Ok(()),
    };
    #[cfg(windows)]
    if system::dentro_do_zip() {
        return Ok(());
    }
    // Uma versão nova baixada da última vez entra agora, antes de a janela aparecer.
    let trocada = system::trocar_de_versao();
    #[cfg(not(target_os = "macos"))]
    let vez = if trocada.is_some() {
        // O outro só abre com a vez livre.
        drop(vez);
        None
    } else {
        Some(vez)
    };
    if let Some(versao) = trocada
        && system::abrir_a_nova(&versao)
    {
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    let vez = vez.or_else(system::um_so::tomar_a_vez);
    let icone = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icons/icon.png"))
        .expect("o ícone é embutido no programa");
    let opcoes = eframe::NativeOptions {
        viewport: title_bar::preparar(egui::ViewportBuilder::default())
            .with_title(saveplus_core::NOME)
            .with_icon(icone)
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    let fim = eframe::run_native(saveplus_core::NOME, opcoes, Box::new(|cc| Ok(Box::new(app::App::novo(cc)))));
    #[cfg(not(target_os = "macos"))]
    drop(vez);
    if app::REABRIR.load(Ordering::Relaxed) {
        let nova = system::trocar_de_versao();
        // Se a nova não abrir, ou nem entrar, a de antes volta para a tela.
        if !nova.is_some_and(|v| system::abrir_a_nova(&v)) {
            let _ = updates::programa().map(|p| updates::abrir(&p));
        }
    }
    fim
}
