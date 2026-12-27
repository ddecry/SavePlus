//! Tira a barra de título do Windows sem perder o que ela faz.
//!
//! A janela continua sendo uma janela comum: a sombra, os cantos, as bordas dos lados e o encaixe são do Windows. Só o espaço
//! da barra passa para o app, que responde ao Windows o que há em cada ponto dela: arrastar, um botão ou a borda de cima.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};

use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ScreenToClient,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent};
use windows_sys::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA, DefSubclassProc, SHAppBarMessage,
    SetWindowSubclass,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnableMenuItem, GetClientRect, GetSystemMenu, HTCAPTION, HTCLIENT, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, HTTOP,
    IsZoomed, MF_ENABLED, MF_GRAYED, NCCALCSIZE_PARAMS, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE,
    SC_RESTORE, SC_SIZE, SM_CXPADDEDBORDER, SM_CYSIZEFRAME, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowPos, TPM_RETURNCMD, TrackPopupMenu, WM_DPICHANGED, WM_MOUSEMOVE, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
    WM_NCRBUTTONDOWN, WM_NCRBUTTONUP, WM_SYSCOMMAND,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Botao {
    Minimizar = 1,
    Maximizar,
    Fechar,
}

impl Botao {
    /// O botão no ponto que o Windows diz, um dos valores `HT...`.
    fn no_ponto(onde: u32) -> Option<Self> {
        match onde {
            HTMINBUTTON => Some(Self::Minimizar),
            HTMAXBUTTON => Some(Self::Maximizar),
            HTCLOSE => Some(Self::Fechar),
            _ => None,
        }
    }

    fn do_numero(n: u32) -> Option<Self> {
        [Self::Minimizar, Self::Maximizar, Self::Fechar].into_iter().find(|b| *b as u32 == n)
    }
}

// Medidas em pixels da tela, que o desenho atualiza a cada quadro.
static ALTURA: AtomicI32 = AtomicI32::new(0);
static LARGURA: AtomicI32 = AtomicI32::new(0);
static INICIO: AtomicI32 = AtomicI32::new(0);
static EM_CIMA: AtomicU32 = AtomicU32::new(0);
static APERTADO: AtomicU32 = AtomicU32::new(0);
static TELA: OnceLock<egui::Context> = OnceLock::new();

/// Diz ao Windows a altura da barra, a largura de cada botão e onde a parte de arrastar começa.
pub fn medir(altura: i32, largura: i32, inicio: i32) {
    ALTURA.store(altura, Relaxed);
    LARGURA.store(largura, Relaxed);
    INICIO.store(inicio, Relaxed);
}

/// O botão com o mouse em cima e o que está apertado.
pub fn mouse() -> (Option<Botao>, Option<Botao>) {
    (Botao::do_numero(EM_CIMA.load(Relaxed)), Botao::do_numero(APERTADO.load(Relaxed)))
}

/// Passa a cuidar da moldura desta janela.
pub fn instalar(janela: &impl HasWindowHandle, ctx: &egui::Context) {
    let Ok(RawWindowHandle::Win32(janela)) = janela.window_handle().map(|j| j.as_raw()) else { return };
    let janela = janela.hwnd.get() as HWND;
    let _ = TELA.set(ctx.clone());
    // SAFETY: a janela é deste programa e desta linha, e `atender` vive até o fim dele.
    unsafe {
        if SetWindowSubclass(janela, Some(atender), 1, 0) != 0 {
            let so_a_moldura = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(janela, std::ptr::null_mut(), 0, 0, 0, 0, so_a_moldura);
        }
    }
}

fn marcar(qual: &AtomicU32, botao: Option<Botao>) {
    let novo = botao.map_or(0, |b| b as u32);
    if qual.swap(novo, Relaxed) != novo
        && let Some(tela) = TELA.get()
    {
        tela.request_repaint();
    }
}

/// Grossura da borda de redimensionar, que o Windows também deixa para fora da tela em uma janela maximizada.
unsafe fn borda(janela: HWND) -> i32 {
    unsafe {
        let dpi = GetDpiForWindow(janela);
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

/// Uma barra de tarefas que se esconde só volta se a janela maximizada deixar livre uma linha daquele lado.
unsafe fn deixar_a_barra_de_tarefas(janela: HWND, area: &mut RECT) {
    const LINHA: i32 = 2;
    unsafe {
        let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(MonitorFromWindow(janela, MONITOR_DEFAULTTONEAREST), &raw mut monitor) == 0 {
            return;
        }
        let tem = |lado| {
            let mut dados = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                uEdge: lado,
                rc: monitor.rcMonitor,
                ..Default::default()
            };
            SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &raw mut dados) != 0
        };
        if tem(ABE_BOTTOM) {
            area.bottom -= LINHA;
        } else if tem(ABE_TOP) {
            area.top += LINHA;
        } else if tem(ABE_LEFT) {
            area.left += LINHA;
        } else if tem(ABE_RIGHT) {
            area.right -= LINHA;
        }
    }
}

/// Os dois números de 16 bits que o Windows põe em um `LPARAM`. Em um segundo monitor, podem ser negativos.
fn ponto(l: LPARAM) -> POINT {
    POINT { x: i32::from(l as u16 as i16), y: i32::from((l >> 16) as u16 as i16) }
}

/// O que há neste ponto da janela, que o Windows só sabe dizer que é do app.
fn na_barra(x: i32, y: i32, largura: i32, borda_de_cima: i32) -> u32 {
    if y < borda_de_cima {
        return HTTOP;
    }
    if y >= ALTURA.load(Relaxed) {
        return HTCLIENT;
    }
    match (largura - 1 - x) / LARGURA.load(Relaxed).max(1) {
        0 => HTCLOSE,
        1 => HTMAXBUTTON,
        2 => HTMINBUTTON,
        _ if x >= INICIO.load(Relaxed) => HTCAPTION,
        _ => HTCLIENT,
    }
}

unsafe extern "system" fn atender(janela: HWND, aviso: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    // SAFETY: os ponteiros em `l` são os que o Windows manda com cada aviso, válidos durante a chamada.
    unsafe {
        let normal = || DefSubclassProc(janela, aviso, w, l);
        match aviso {
            WM_NCCALCSIZE if w != 0 => {
                let area = &raw mut (*(l as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                let cima = (*area).top;
                let r = normal();
                if r != 0 {
                    return r;
                }
                // Os lados e a parte de baixo ficam como o Windows quer. A barra passa a ser do app.
                (*area).top = cima;
                if IsZoomed(janela) != 0 {
                    (*area).top += borda(janela);
                    deixar_a_barra_de_tarefas(janela, &mut *area);
                }
                0
            }
            WM_NCHITTEST => {
                let r = normal();
                if r != HTCLIENT as LRESULT {
                    return r;
                }
                let mut p = ponto(l);
                let mut area = RECT::default();
                ScreenToClient(janela, &raw mut p);
                GetClientRect(janela, &raw mut area);
                let de_cima = if IsZoomed(janela) != 0 { 0 } else { borda(janela) };
                na_barra(p.x, p.y, area.right, de_cima) as LRESULT
            }
            WM_NCMOUSEMOVE => {
                marcar(&EM_CIMA, Botao::no_ponto(w as u32));
                let mut saida = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: janela,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&raw mut saida);
                normal()
            }
            WM_NCMOUSELEAVE | WM_MOUSEMOVE => {
                marcar(&EM_CIMA, None);
                marcar(&APERTADO, None);
                normal()
            }
            // O Windows desenharia os botões antigos dele por cima.
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if Botao::no_ponto(w as u32).is_some() => {
                marcar(&APERTADO, Botao::no_ponto(w as u32));
                0
            }
            WM_NCLBUTTONUP if Botao::no_ponto(w as u32).is_some() => {
                let botao = Botao::no_ponto(w as u32);
                let mesmo = Botao::do_numero(APERTADO.load(Relaxed)) == botao;
                marcar(&APERTADO, None);
                let comando = match botao {
                    Some(Botao::Minimizar) => SC_MINIMIZE,
                    Some(Botao::Maximizar) if IsZoomed(janela) != 0 => SC_RESTORE,
                    Some(Botao::Maximizar) => SC_MAXIMIZE,
                    _ => SC_CLOSE,
                };
                if mesmo {
                    PostMessageW(janela, WM_SYSCOMMAND, comando as WPARAM, l);
                }
                0
            }
            WM_NCRBUTTONDOWN if w as u32 == HTCAPTION => 0,
            WM_NCRBUTTONUP if w as u32 == HTCAPTION => {
                let p = ponto(l);
                let menu = GetSystemMenu(janela, 0);
                let cheia = IsZoomed(janela) != 0;
                for (item, vale) in [(SC_RESTORE, cheia), (SC_MOVE, !cheia), (SC_SIZE, !cheia), (SC_MAXIMIZE, !cheia)] {
                    EnableMenuItem(menu, item, if vale { MF_ENABLED } else { MF_GRAYED });
                }
                let comando = TrackPopupMenu(menu, TPM_RETURNCMD, p.x, p.y, 0, janela, std::ptr::null());
                if comando != 0 {
                    PostMessageW(janela, WM_SYSCOMMAND, comando as WPARAM, 0);
                }
                0
            }
            WM_DPICHANGED => {
                let r = normal();
                // A conta da biblioteca de janelas ainda inclui a barra antiga. Vale o tamanho que o Windows pediu.
                let a = &*(l as *const RECT);
                let sem_ordem = SWP_NOZORDER | SWP_NOACTIVATE;
                let (largura, altura) = (a.right - a.left, a.bottom - a.top);
                SetWindowPos(janela, std::ptr::null_mut(), a.left, a.top, largura, altura, sem_ordem);
                r
            }
            _ => normal(),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cada_ponto_da_barra_diz_o_que_e() {
        medir(36, 46, 96);
        let em = |x, y| na_barra(x, y, 1240, 8);
        assert_eq!([em(600, 2), em(1239, 2)], [HTTOP, HTTOP]);
        assert_eq!([em(1239, 20), em(1180, 20), em(1110, 20)], [HTCLOSE, HTMAXBUTTON, HTMINBUTTON]);
        assert_eq!([em(600, 20), em(40, 20), em(600, 36)], [HTCAPTION, HTCLIENT, HTCLIENT]);
        assert_eq!(na_barra(1239, 2, 1240, 0), HTCLOSE, "maximizada, o canto da tela fecha");
        let l = ((-10i16 as u16 as isize) << 16) | (-300i16 as u16 as isize);
        assert_eq!((ponto(l).x, ponto(l).y), (-300, -10));
    }
}
