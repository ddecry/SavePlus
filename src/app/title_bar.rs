//! A barra de cima. No Windows ela é do próprio app, com os botões de minimizar, maximizar e fechar no tema. No Mac ficam os
//! botões do sistema, por cima do fundo do app. No Linux a janela segue com a barra do sistema.

use eframe::egui;
#[cfg(target_os = "macos")]
use eframe::egui::Ui;

use crate::app::App;

/// Quanto da janela a barra ocupa, por cima da página.
pub const ALTURA: f32 = if cfg!(windows) {
    36.0
} else if cfg!(target_os = "macos") {
    28.0
} else {
    0.0
};

/// Prepara a janela para ficar sem a barra do sistema.
pub fn preparar(janela: egui::ViewportBuilder) -> egui::ViewportBuilder {
    if cfg!(target_os = "macos") {
        janela.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false)
    } else {
        janela
    }
}

impl App {
    /// No Mac, a parte vazia do alto arrasta a janela, como a barra do sistema fazia.
    #[cfg(target_os = "macos")]
    pub fn arrastar_pela_barra(&self, ui: &Ui) {
        let area = ui.max_rect().with_max_y(ui.max_rect().top() + ALTURA);
        let resposta = ui.interact(area, egui::Id::unique("barra"), egui::Sense::click_and_drag());
        if resposta.double_clicked() {
            let cheia = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!cheia));
        } else if resposta.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }

    /// Os três botões da janela, por cima de tudo. Quem recebe o mouse neles é o Windows, em `sem_moldura`.
    #[cfg(windows)]
    pub fn desenhar_barra(&self, ctx: &egui::Context) {
        use crate::style;
        use crate::motion::RAPIDO;
        use crate::windows_frame::{self, Botao};
        use eframe::egui::{Color32, Id, LayerId, Order, Rect, Stroke, pos2, vec2};

        const LARGURA: f32 = 46.0;
        let tela = ctx.content_rect();
        // À esquerda fica o menu, que precisa do mouse até o alto da janela.
        let menu = if self.na_entrada() || self.abertura.is_some() { 0.0 } else { self.fim_do_menu() };
        let escala = ctx.pixels_per_point();
        windows_frame::medir((ALTURA * escala) as i32, (LARGURA * escala) as i32, (menu * escala) as i32);

        let pintor = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("botoes da janela")));
        // Um fundo discreto só deles, que acompanha o tema e garante contraste sobre imagens.
        let grupo =
            Rect::from_min_max(pos2(tela.right() - 3.0 * LARGURA, tela.top()), pos2(tela.right(), tela.top() + ALTURA));
        pintor.rect_filled(grupo.shrink2(vec2(4.0, 5.0)), 9.0, style::fundo().gamma_multiply(0.72));
        let (em_cima, apertado) = windows_frame::mouse();
        let cheia = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        // Fora de foco, os botões apagam um pouco, como os do sistema.
        let normal = if self.em_foco {
            style::texto()
        } else {
            style::mistura(style::cor_fraca(), style::texto(), 0.4)
        };
        for (n, botao) in [Botao::Fechar, Botao::Maximizar, Botao::Minimizar].into_iter().enumerate() {
            let direita = tela.right() - LARGURA * n as f32;
            let area = Rect::from_min_max(pos2(direita - LARGURA, tela.top()), pos2(direita, tela.top() + ALTURA));
            let h = self.mov.chave(ctx, Id::unique(("botao da janela", n)), em_cima == Some(botao), RAPIDO);
            let forca = h * if apertado == Some(botao) { 0.7 } else { 1.0 };
            let fundo = if botao == Botao::Fechar {
                Color32::from_rgb(200, 48, 44).gamma_multiply(forca)
            } else {
                style::brilho((forca * 34.0) as u8)
            };
            // Um botão arredondado, um pouco menor que a área que responde ao mouse.
            pintor.rect_filled(area.shrink2(vec2(4.0, 5.0)), 9.0, fundo);
            let cor_traco = if botao == Botao::Fechar {
                style::mistura(normal, Color32::WHITE, h)
            } else {
                style::mistura(normal, style::texto(), h)
            };
            let traco = Stroke::new(1.2, cor_traco);
            let c = area.center();
            match botao {
                Botao::Minimizar => {
                    pintor.line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], traco);
                }
                Botao::Maximizar if cheia => {
                    // Duas janelas, uma atrás da outra: volta ao tamanho de antes.
                    let frente = Rect::from_center_size(c + vec2(-1.0, 1.0), vec2(8.0, 8.0));
                    pintor.rect_stroke(frente, 2.0, traco, egui::StrokeKind::Middle);
                    let (x, y) = (frente.right() + 2.5, frente.top() - 2.5);
                    let atras = vec![pos2(frente.left() + 2.5, y), pos2(x, y), pos2(x, frente.bottom() - 2.5)];
                    pintor.add(egui::Shape::line(atras, traco));
                }
                Botao::Maximizar => {
                    let quadro = Rect::from_center_size(c, vec2(10.0, 10.0));
                    pintor.rect_stroke(quadro, 2.5, traco, egui::StrokeKind::Middle);
                }
                Botao::Fechar => {
                    pintor.line_segment([c - vec2(4.5, 4.5), c + vec2(4.5, 4.5)], traco);
                    pintor.line_segment([c + vec2(-4.5, 4.5), c + vec2(4.5, -4.5)], traco);
                }
            }
        }
    }
}
