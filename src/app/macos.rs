//! O que só dá para fazer falando direto com o macOS.

use saveplus_core::t;
use objc2::MainThreadMarker;
use objc2::sel;
use objc2_app_kit::{NSApplication, NSWindowStyleMask};
use objc2_foundation::{NSProcessInfo, NSString};

/// O menu do Mac usa o nome do processo. Precisa vir antes de a janela abrir.
pub fn dar_nome() {
    NSProcessInfo::processInfo().setProcessName(&NSString::from_str(saveplus_core::NOME));
}

/// Minimiza como o botão amarelo. O comando do egui marca a janela como minimizada
/// e, no Mac, nunca desmarca, então ela voltaria congelada.
pub fn minimizar() {
    let Some(principal) = MainThreadMarker::new() else { return };
    for janela in NSApplication::sharedApplication(principal).windows() {
        if janela.isVisible() && janela.styleMask().contains(NSWindowStyleMask::Miniaturizable) {
            janela.miniaturize(None);
        }
    }
}

/// Traz a janela de volta para a frente ao clicar em "Abrir" na barra de menu do Mac.
pub fn mostrar() {
    let Some(principal) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(principal);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    for janela in app.windows() {
        if janela.styleMask().contains(NSWindowStyleMask::Miniaturizable) {
            janela.deminiaturize(None);
            janela.makeKeyAndOrderFront(None);
        }
    }
}

/// Troca os textos em inglês do menu do app.
pub fn traduzir_menu() {
    let Some(principal) = MainThreadMarker::new() else { return };
    let menu = NSApplication::sharedApplication(principal).mainMenu();
    let Some(menu) = menu.and_then(|m| m.itemAtIndex(0)).and_then(|i| i.submenu()) else { return };
    let nome = saveplus_core::NOME;
    for item in menu.itemArray() {
        let texto = match item.action() {
            Some(a) if a == sel!(orderFrontStandardAboutPanel:) => t!("Sobre o {0}", nome),
            Some(a) if a == sel!(hide:) => t!("Ocultar {0}", nome),
            Some(a) if a == sel!(hideOtherApplications:) => t!("Ocultar outros").to_string(),
            Some(a) if a == sel!(unhideAllApplications:) => t!("Mostrar tudo").to_string(),
            Some(a) if a == sel!(terminate:) => t!("Sair do {0}", nome),
            // Os serviços são o único item com outro menu dentro.
            _ if item.hasSubmenu() => t!("Serviços").to_string(),
            _ => continue,
        };
        item.setTitle(&NSString::from_str(&texto));
    }
}
