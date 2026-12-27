//! Bandeja do sistema (Windows), barra de menu (Mac) e notificações nativas discretas.
//!
//! Usa apenas APIs nativas do sistema já presentes no projeto (`Shell_NotifyIconW` no Windows,
//! `NSStatusBar` + `osascript` no macOS), sem dependências extras e com gasto mínimo em segundo plano.

use std::sync::mpsc::Sender;

use eframe::egui;

// No Linux ainda não há bandeja.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcaoBandeja {
    Abrir,
    AlternarPausa,
    BackupTodos,
    Sair,
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct EstadoBandeja {
    pub status: String,
    pub abrir: String,
    pub pausa: String,
    pub backup: String,
    pub sair: String,
}

pub struct Bandeja {
    estado: EstadoBandeja,
    #[cfg(windows)]
    win: Option<win::Alca>,
    #[cfg(target_os = "macos")]
    mac: Option<mac_barra::Barra>,
}

impl Bandeja {
    pub fn criar(envio: Sender<AcaoBandeja>, ctx: egui::Context) -> Self {
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = (envio, ctx);
        Self {
            estado: EstadoBandeja::default(),
            #[cfg(windows)]
            win: win::iniciar(envio, ctx),
            #[cfg(target_os = "macos")]
            mac: mac_barra::criar(envio, ctx),
        }
    }

    /// Indica se o ícone na bandeja está ativo (no Windows permite ocultar a janela ao fechar).
    #[cfg(windows)]
    pub fn ativa(&self) -> bool {
        self.win.is_some()
    }

    /// Atualiza os rótulos e status do menu só quando algo realmente mudou.
    pub fn atualizar(&mut self, novo: EstadoBandeja) {
        if self.estado == novo {
            return;
        }
        self.estado = novo;
        #[cfg(windows)]
        if let Some(ref w) = self.win {
            w.atualizar(&self.estado);
        }
        #[cfg(target_os = "macos")]
        if let Some(ref m) = self.mac {
            m.atualizar(&self.estado);
        }
    }

    /// Envia uma notificação nativa discreta do sistema (usada quando o app está em segundo plano).
    pub fn notificar(&self, titulo: &str, corpo: &str) {
        #[cfg(windows)]
        if let Some(ref w) = self.win {
            w.notificar(titulo, corpo);
        }
        #[cfg(target_os = "macos")]
        {
            let titulo = titulo.replace('\\', "\\\\").replace('"', "\\\"");
            let corpo = corpo.replace('\\', "\\\\").replace('"', "\\\"");
            std::thread::spawn(move || {
                let script = format!("display notification \"{corpo}\" with title \"{titulo}\"");
                let _ = std::process::Command::new("/usr/bin/osascript").args(["-e", &script]).status();
            });
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = (titulo, corpo);
        }
    }
}

#[cfg(windows)]
mod win {
    use std::ptr::{null, null_mut};
    use std::sync::{Arc, Mutex, OnceLock, mpsc::Sender};

    use eframe::egui;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_LARGE_ICON, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW,
        GetCursorPos, GetMessageW, GetSystemMetrics, HICON, IDI_APPLICATION, IMAGE_ICON, LR_SHARED, LoadIconW, LoadImageW, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG,
        PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXICON, SM_CXSMICON, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
        TPM_RETURNCMD, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    use super::{AcaoBandeja, EstadoBandeja};

    const WM_BANDEJA: u32 = WM_APP + 1;
    const WM_ATUALIZAR_TIP: u32 = WM_APP + 2;
    const WM_NOTIFICAR: u32 = WM_APP + 3;

    // Os números dos ícones embutidos pelo `build.rs`.
    const ICONE_DO_APP: usize = 1;
    const ICONE_CLARO: usize = 2;
    const ICONE_ESCURO: usize = 3;

    const ID_ABRIR: usize = 1001;
    const ID_PAUSA: usize = 1002;
    const ID_BACKUP: usize = 1003;
    const ID_SAIR: usize = 1004;

    struct Compartilhado {
        envio: Sender<AcaoBandeja>,
        ctx: egui::Context,
        estado: Mutex<EstadoBandeja>,
        aviso: Mutex<Option<(String, String)>>,
    }

    /// O aviso que o Windows manda quando a barra de tarefas nasce de novo, sem nenhum ícone.
    static BARRA_NOVA: OnceLock<u32> = OnceLock::new();
    static DADOS: OnceLock<Arc<Compartilhado>> = OnceLock::new();

    pub struct Alca {
        hwnd: isize,
    }

    impl Alca {
        pub fn atualizar(&self, novo: &EstadoBandeja) {
            if let Some(d) = DADOS.get() {
                if let Ok(mut e) = d.estado.lock() {
                    *e = novo.clone();
                }
                unsafe {
                    PostMessageW(self.hwnd as HWND, WM_ATUALIZAR_TIP, 0, 0);
                }
            }
        }

        pub fn notificar(&self, titulo: &str, corpo: &str) {
            if let Some(d) = DADOS.get() {
                if let Ok(mut a) = d.aviso.lock() {
                    *a = Some((titulo.to_string(), corpo.to_string()));
                }
                unsafe {
                    PostMessageW(self.hwnd as HWND, WM_NOTIFICAR, 0, 0);
                }
            }
        }
    }

    impl Drop for Alca {
        fn drop(&mut self) {
            unsafe {
                PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
            }
        }
    }

    fn largo(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// Um ícone do programa no tamanho pedido, sem o Windows esticar outro.
    fn icone(numero: usize, medida: i32) -> HICON {
        unsafe {
            let lado = GetSystemMetrics(medida);
            let feito = LoadImageW(GetModuleHandleW(null()), numero as *const u16, IMAGE_ICON, lado, lado, LR_SHARED);
            if feito.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { feito }
        }
    }

    /// O "S+" que aparece na barra de tarefas de agora: claro na barra escura e escuro na clara.
    fn icone_da_barra() -> HICON {
        let clara = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|c| c.get_value::<u32, _>("SystemUsesLightTheme"))
            .is_ok_and(|v| v != 0);
        icone(if clara { ICONE_ESCURO } else { ICONE_CLARO }, SM_CXSMICON)
    }

    fn copiar_u16<const N: usize>(destino: &mut [u16; N], texto: &str) {
        destino.fill(0);
        for (i, ch) in texto.encode_utf16().take(N.saturating_sub(1)).enumerate() {
            destino[i] = ch;
        }
    }

    pub fn iniciar(envio: Sender<AcaoBandeja>, ctx: egui::Context) -> Option<Alca> {
        let dados = Arc::new(Compartilhado {
            envio,
            ctx,
            estado: Mutex::new(EstadoBandeja::default()),
            aviso: Mutex::new(None),
        });
        let _ = DADOS.set(dados);

        let (tx, rx) = std::sync::mpsc::sync_channel::<Option<isize>>(1);
        std::thread::spawn(move || unsafe {
            let hinst = GetModuleHandleW(null());
            let classe = largo("SavePlusBandeja");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(tratar),
                hInstance: hinst,
                lpszClassName: classe.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            // Escondida, mas não só de mensagens: essas não ficam sabendo quando o tema do Windows muda.
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                classe.as_ptr(),
                classe.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinst,
                null(),
            );
            if hwnd.is_null() {
                let _ = tx.send(None);
                return;
            }
            let _ = BARRA_NOVA.set(RegisterWindowMessageW(largo("TaskbarCreated").as_ptr()));
            let nid = ficha_do_icone(hwnd);
            if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
                DestroyWindow(hwnd);
                let _ = tx.send(None);
                return;
            }
            let _ = tx.send(Some(hwnd as isize));

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            Shell_NotifyIconW(NIM_DELETE, &nid);
        });

        rx.recv().ok().flatten().map(|hwnd| Alca { hwnd })
    }

    fn ficha_do_icone(hwnd: HWND) -> NOTIFYICONDATAW {
        // SAFETY: todos os campos aceitam zero.
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_BANDEJA;
        nid.hIcon = icone_da_barra();
        copiar_u16(&mut nid.szTip, saveplus_core::NOME);
        nid
    }

    fn mandar(acao: AcaoBandeja) {
        if let Some(d) = DADOS.get() {
            let _ = d.envio.send(acao);
            d.ctx.request_repaint();
        }
    }

    unsafe extern "system" fn tratar(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_BANDEJA => {
                    let ev = (l as u32) & 0xFFFF;
                    if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                        mandar(AcaoBandeja::Abrir);
                    } else if ev == WM_RBUTTONUP {
                        mostrar_menu(hwnd);
                    }
                    0
                }
                WM_ATUALIZAR_TIP => {
                    if let Some(d) = DADOS.get()
                        && let Ok(e) = d.estado.lock()
                    {
                        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                        nid.hWnd = hwnd;
                        nid.uID = 1;
                        nid.uFlags = NIF_TIP;
                        let tip = if e.status.is_empty() {
                            saveplus_core::NOME.to_string()
                        } else {
                            format!("{}: {}", saveplus_core::NOME, e.status)
                        };
                        copiar_u16(&mut nid.szTip, &tip);
                        Shell_NotifyIconW(NIM_MODIFY, &nid);
                    }
                    0
                }
                WM_NOTIFICAR => {
                    if let Some(d) = DADOS.get()
                        && let Ok(mut a) = d.aviso.lock()
                        && let Some((titulo, corpo)) = a.take()
                    {
                        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                        nid.hWnd = hwnd;
                        nid.uID = 1;
                        nid.uFlags = NIF_INFO;
                        nid.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
                        nid.hBalloonIcon = icone(ICONE_DO_APP, SM_CXICON);
                        copiar_u16(&mut nid.szInfoTitle, &titulo);
                        copiar_u16(&mut nid.szInfo, &corpo);
                        Shell_NotifyIconW(NIM_MODIFY, &nid);
                    }
                    0
                }
                WM_SETTINGCHANGE => {
                    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                    nid.hWnd = hwnd;
                    nid.uID = 1;
                    nid.uFlags = NIF_ICON;
                    nid.hIcon = icone_da_barra();
                    Shell_NotifyIconW(NIM_MODIFY, &nid);
                    0
                }
                // O Explorer reiniciou: o ícone precisa entrar de novo.
                _ if BARRA_NOVA.get().is_some_and(|m| *m != 0 && *m == msg) => {
                    Shell_NotifyIconW(NIM_ADD, &ficha_do_icone(hwnd));
                    PostMessageW(hwnd, WM_ATUALIZAR_TIP, 0, 0);
                    0
                }
                WM_CLOSE => {
                    DestroyWindow(hwnd);
                    0
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    0
                }
                _ => DefWindowProcW(hwnd, msg, w, l),
            }
        }
    }

    unsafe fn mostrar_menu(hwnd: HWND) {
        let Some(d) = DADOS.get() else { return };
        let estado = d.estado.lock().map(|e| e.clone()).unwrap_or_default();
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let abrir = largo(&estado.abrir);
            let status = largo(&estado.status);
            let pausa = largo(&estado.pausa);
            let backup = largo(&estado.backup);
            let sair = largo(&estado.sair);
            AppendMenuW(menu, MF_STRING, ID_ABRIR, abrir.as_ptr());
            if !estado.status.is_empty() {
                AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, status.as_ptr());
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, ID_BACKUP, backup.as_ptr());
            AppendMenuW(menu, MF_STRING, ID_PAUSA, pausa.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, ID_SAIR, sair.as_ptr());

            let mut p = POINT::default();
            GetCursorPos(&mut p);
            SetForegroundWindow(hwnd);
            let escolhido = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD, p.x, p.y, 0, hwnd, null());
            DestroyMenu(menu);
            match escolhido as usize {
                ID_ABRIR => mandar(AcaoBandeja::Abrir),
                ID_PAUSA => mandar(AcaoBandeja::AlternarPausa),
                ID_BACKUP => mandar(AcaoBandeja::BackupTodos),
                ID_SAIR => mandar(AcaoBandeja::Sair),
                _ => {}
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod mac_barra {
    use std::sync::{OnceLock, mpsc::Sender};

    use eframe::egui;
    use objc2::rc::Retained;
    use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_app_kit::{NSBitmapImageRep, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
    use objc2_foundation::{NSData, NSObject, NSObjectProtocol, NSSize, NSString};

    use super::{AcaoBandeja, EstadoBandeja};

    static ENVIO: OnceLock<(Sender<AcaoBandeja>, egui::Context)> = OnceLock::new();

    fn mandar(acao: AcaoBandeja) {
        if let Some((envio, ctx)) = ENVIO.get() {
            let _ = envio.send(acao);
            ctx.request_repaint();
        }
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "SavePlusMenuBarraAlvo"]
        #[ivars = ()]
        struct Alvo;

        unsafe impl NSObjectProtocol for Alvo {}

        impl Alvo {
            #[unsafe(method(abrir:))]
            fn abrir(&self, _sender: Option<&NSObject>) {
                mandar(AcaoBandeja::Abrir);
            }

            #[unsafe(method(pausar:))]
            fn pausar(&self, _sender: Option<&NSObject>) {
                mandar(AcaoBandeja::AlternarPausa);
            }

            #[unsafe(method(backup:))]
            fn backup(&self, _sender: Option<&NSObject>) {
                mandar(AcaoBandeja::BackupTodos);
            }

            #[unsafe(method(sair:))]
            fn sair(&self, _sender: Option<&NSObject>) {
                mandar(AcaoBandeja::Sair);
            }
        }
    );

    impl Alvo {
        fn novo(mtm: MainThreadMarker) -> Retained<Self> {
            let this = mtm.alloc::<Self>().set_ivars(());
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct Barra {
        item: Retained<NSStatusItem>,
        _alvo: Retained<Alvo>,
        item_abrir: Retained<NSMenuItem>,
        item_status: Retained<NSMenuItem>,
        item_backup: Retained<NSMenuItem>,
        item_pausa: Retained<NSMenuItem>,
        item_sair: Retained<NSMenuItem>,
    }

    impl Barra {
        pub fn atualizar(&self, e: &EstadoBandeja) {
            self.item_abrir.setTitle(&NSString::from_str(&e.abrir));
            self.item_status.setTitle(&NSString::from_str(&e.status));
            self.item_status.setHidden(e.status.is_empty());
            self.item_backup.setTitle(&NSString::from_str(&e.backup));
            self.item_pausa.setTitle(&NSString::from_str(&e.pausa));
            self.item_sair.setTitle(&NSString::from_str(&e.sair));
        }
    }

    impl Drop for Barra {
        fn drop(&mut self) {
            if let Some(mtm) = MainThreadMarker::new() {
                let _ = mtm;
                NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
            }
        }
    }

    /// O "S+" da barra de menus. Como modelo, o Mac escolhe a cor conforme a barra.
    fn desenho() -> Retained<NSImage> {
        let lado = NSSize::new(18.0, 18.0);
        let imagem = NSImage::initWithSize(NSImage::alloc(), lado);
        for bytes in [
            include_bytes!("../../assets/icons/tray-template.png").as_slice(),
            include_bytes!("../../assets/icons/tray-template@2x.png").as_slice(),
        ] {
            if let Some(versao) = NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(bytes)) {
                versao.setSize(lado);
                imagem.addRepresentation(&versao);
            }
        }
        imagem.setTemplate(true);
        imagem.setAccessibilityDescription(Some(&NSString::from_str(saveplus_core::NOME)));
        imagem
    }

    pub fn criar(envio: Sender<AcaoBandeja>, ctx: egui::Context) -> Option<Barra> {
        let mtm = MainThreadMarker::new()?;
        let _ = ENVIO.set((envio, ctx));
        let status_bar = NSStatusBar::systemStatusBar();
        let item = status_bar.statusItemWithLength(NSVariableStatusItemLength);
        if let Some(btn) = item.button(mtm) {
            btn.setImage(Some(&desenho()));
        }
        let alvo = Alvo::novo(mtm);
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);

        let vazio = NSString::from_str("");
        let fazer = |titulo: &str, acao: Option<objc2::runtime::Sel>, ativo: bool| {
            let mi = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc::<NSMenuItem>(),
                    &NSString::from_str(titulo),
                    acao,
                    &vazio,
                )
            };
            mi.setEnabled(ativo);
            if acao.is_some() {
                unsafe { mi.setTarget(Some(&alvo)) };
            }
            mi
        };

        let item_abrir = fazer(saveplus_core::NOME, Some(sel!(abrir:)), true);
        let item_status = fazer("", None, false);
        item_status.setHidden(true);
        let item_backup = fazer("", Some(sel!(backup:)), true);
        let item_pausa = fazer("", Some(sel!(pausar:)), true);
        let item_sair = fazer("", Some(sel!(sair:)), true);

        menu.addItem(&item_abrir);
        menu.addItem(&item_status);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&item_backup);
        menu.addItem(&item_pausa);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&item_sair);
        item.setMenu(Some(&menu));

        Some(Barra {
            item,
            _alvo: alvo,
            item_abrir,
            item_status,
            item_backup,
            item_pausa,
            item_sair,
        })
    }
}
