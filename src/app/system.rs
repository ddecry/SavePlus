//! Preferências do computador que o app respeita.

use saveplus_core::updates::{self, Fonte};
use saveplus_core::activity_log;
#[cfg(windows)]
use saveplus_core::t;

/// A pessoa pediu ao sistema menos movimento na tela.
#[cfg(target_os = "macos")]
pub fn reduz_movimento() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(windows)]
pub fn reduz_movimento() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let mut anima = 1i32;
    // SAFETY: esta pergunta escreve só um BOOL, no endereço dado.
    let respondeu = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut anima).cast(), 0) };
    respondeu != 0 && anima == 0
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn reduz_movimento() -> bool {
    false
}

/// Devolve ao sistema a memória que o app já soltou.
#[cfg(windows)]
pub fn devolver_memoria() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    // SAFETY: usize::MAX nos dois limites pede ao Windows para devolver páginas ociosas do processo atual.
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(target_os = "macos")]
pub fn devolver_memoria() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zona: *mut std::ffi::c_void, alvo: usize) -> usize;
    }
    // SAFETY: zona nula e alvo zero pedem para todas as zonas devolverem o que puderem.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn devolver_memoria() {
    #[cfg(target_env = "gnu")]
    {
        unsafe extern "C" {
            fn malloc_trim(folga: usize) -> std::ffi::c_int;
        }
        // SAFETY: a função só devolve páginas livres.
        unsafe { malloc_trim(0) };
    }
}

/// O app foi aberto de dentro do arquivo compactado: ele roda de uma pasta temporária, que some depois. Avisa e devolve
/// `true` para o app fechar.
#[cfg(windows)]
pub fn dentro_do_zip() -> bool {
    let Ok(programa) = std::env::current_exe() else { return false };
    if !saveplus_core::paths::em_temporaria(&programa, &std::env::temp_dir()) {
        return false;
    }
    saveplus_core::translations::usar(saveplus_core::translations::Idioma::do_sistema());
    let texto = t!(
        "Você abriu o {0} de dentro do arquivo compactado. Extraia a pasta {0} para um lugar seu, como Documentos, e abra por lá.",
        saveplus_core::NOME
    );
    rfd::MessageDialog::new().set_title(saveplus_core::NOME).set_description(texto).show();
    true
}

/// Instala a versão nova que estiver pronta e conferida, e diz qual é.
pub fn trocar_de_versao() -> Option<String> {
    let programa = updates::programa()?;
    let feito = Fonte::default().instalar(env!("CARGO_PKG_VERSION"), &updates::pasta(), &programa);
    feito
        .inspect_err(|e| activity_log::anotar(&activity_log::arquivo(), e))
        .ok()
        .flatten()
        .inspect(|v| activity_log::anotar(&activity_log::arquivo(), &format!("app trocado pela versão {v}")))
}

/// Abre a versão que acabou de entrar. Se o sistema não deixar, põe a de antes no lugar e devolve `false`.
pub fn abrir_a_nova(versao: &str) -> bool {
    let Some(programa) = updates::programa() else { return false };
    let Err(e) = updates::abrir(&programa) else { return true };
    updates::recusar(&updates::pasta(), versao);
    let volta = updates::voltar(&programa);
    let texto = format!("a versão {versao} não abriu ({e}); volta para a de antes: {volta:?}");
    activity_log::anotar(&activity_log::arquivo(), &texto);
    false
}

/// Com este argumento, o app abre já minimizado. É assim que o sistema o abre junto com o computador.
pub const MINIMIZADO: &str = "--minimizado";

/// Abrir junto com o computador, do jeito de cada sistema.
pub mod com_o_computador {
    use saveplus_core::t;

    #[cfg(windows)]
    mod daqui {
        use std::io;
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

        const LUGAR: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

        pub fn ligado() -> bool {
            let chave = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(LUGAR, KEY_READ);
            chave.is_ok_and(|c| c.get_value::<String, _>(saveplus_core::NOME).is_ok())
        }

        pub fn ligar(sim: bool) -> io::Result<()> {
            let (chave, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags(LUGAR, KEY_WRITE)?;
            if sim {
                let programa = std::env::current_exe()?;
                chave.set_value(saveplus_core::NOME, &format!("\"{}\" {}", programa.display(), super::super::MINIMIZADO))
            } else {
                match chave.delete_value(saveplus_core::NOME) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                    outro => outro,
                }
            }
        }
    }

    #[cfg(not(windows))]
    mod daqui {
        use std::path::PathBuf;
        use std::{fs, io};

        #[cfg(target_os = "macos")]
        fn arquivo() -> PathBuf {
            dirs::home_dir().unwrap_or_default().join("Library/LaunchAgents/app.saveplus.abrir.plist")
        }

        #[cfg(not(target_os = "macos"))]
        fn arquivo() -> PathBuf {
            dirs::config_dir().unwrap_or_default().join("autostart/saveplus.desktop")
        }

        #[cfg(target_os = "macos")]
        fn conteudo(programa: &str) -> String {
            let programa = programa.replace('&', "&amp;").replace('<', "&lt;");
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                 \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\"><dict>\n\
                 <key>Label</key><string>app.saveplus.abrir</string>\n\
                 <key>ProgramArguments</key><array><string>{programa}</string><string>{}</string></array>\n\
                 <key>RunAtLoad</key><true/>\n\
                 </dict></plist>\n",
                super::super::MINIMIZADO
            )
        }

        #[cfg(not(target_os = "macos"))]
        fn conteudo(programa: &str) -> String {
            let nome = saveplus_core::NOME;
            format!(
                "[Desktop Entry]\nType=Application\nName={nome}\nExec=\"{programa}\" {}\n",
                super::super::MINIMIZADO
            )
        }

        pub fn ligado() -> bool {
            arquivo().is_file()
        }

        pub fn ligar(sim: bool) -> io::Result<()> {
            let arquivo = arquivo();
            if !sim {
                return match fs::remove_file(arquivo) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                    outro => outro,
                };
            }
            let programa = std::env::current_exe()?;
            if let Some(pasta) = arquivo.parent() {
                fs::create_dir_all(pasta)?;
            }
            fs::write(arquivo, conteudo(&programa.to_string_lossy()))
        }
    }

    pub fn ligado() -> bool {
        daqui::ligado()
    }

    pub fn ligar(sim: bool) -> Result<(), String> {
        // O Mac abre um app recém-baixado de uma pasta provisória, que muda de lugar a cada vez.
        let provisorio = std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains("/AppTranslocation/"));
        if sim && provisorio {
            return Err(t!("Mova o {0} para a pasta Aplicativos e abra de lá antes de ativar isto.", saveplus_core::NOME));
        }
        daqui::ligar(sim).map_err(|e| t!("Não consegui mudar isso no sistema: {0}", e))
    }
}

/// Só um app por vez cuida dos saves. O segundo pede para o primeiro aparecer e sai.
/// No Mac, o próprio sistema já cuida disso.
#[cfg(not(target_os = "macos"))]
pub mod um_so {
    use std::fs::{self, File, OpenOptions, TryLockError};
    use std::io;
    use std::path::PathBuf;
    use std::time::Duration;

    fn pasta() -> PathBuf {
        saveplus_core::config::arquivo_padrao().parent().map(PathBuf::from).unwrap_or_default()
    }

    /// `None` se já há outro aberto. O arquivo devolvido precisa ficar vivo até o app fechar.
    pub fn tomar_a_vez() -> Option<Option<File>> {
        let pasta = pasta();
        // Sem conseguir criar a trava, é melhor abrir do que não abrir.
        let _ = fs::create_dir_all(&pasta);
        // No Windows, `File::create` trunca o arquivo e falha antes do `try_lock` se outro processo segura a trava.
        let aberto = OpenOptions::new().read(true).write(true).create(true).open(pasta.join("aberto"));
        let trava = match aberto {
            Ok(f) => f,
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) || e.kind() == io::ErrorKind::PermissionDenied => {
                let _ = fs::write(pasta.join("chamado"), "");
                return None;
            }
            Err(_) => return Some(None),
        };
        match trava.try_lock() {
            Err(TryLockError::WouldBlock) => {
                let _ = fs::write(pasta.join("chamado"), "");
                None
            }
            _ => Some(Some(trava)),
        }
    }

    /// Espera outro app chamar e traz a janela para a frente.
    pub fn atender(ctx: &eframe::egui::Context) {
        use eframe::egui::ViewportCommand;
        let (ctx, chamado) = (ctx.clone(), pasta().join("chamado"));
        let _ = fs::remove_file(&chamado);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                if fs::remove_file(&chamado).is_ok() {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    ctx.request_repaint();
                }
            }
        });
    }
}
