//! Menu da esquerda: seções da biblioteca, ajustes e o andamento do que está sendo guardado.

use std::f32::consts::TAU;

use eframe::egui::{
    self, Align2, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::app::{Acao, App, Pagina};
use crate::title_bar::ALTURA;
use crate::library_page::sombra_com_raio;
use crate::style::{self, BORDA, LARGURA_LATERAL, LATERAL_ABERTA, LATERAL_LIMITES, icone};
use crate::menus;
use crate::motion::{MEDIO, RAPIDO};
use crate::glass::Vidro;
use saveplus_core::t;

const LINHA: f32 = 40.0;
/// Altura de um item com o espaço até o próximo.
const PASSO: f32 = LINHA + 4.0;
impl App {
    pub fn desenhar_lateral(&mut self, ui: &mut Ui) {
        let topo = if cfg!(target_os = "macos") {
            // Embaixo dos botões do sistema, que ficam neste canto.
            ui.max_rect().top() + ALTURA + 6.0
        } else {
            ui.max_rect().top() + BORDA
        };
        let caixa_lateral = |larg: f32| {
            Rect::from_min_max(
                pos2(ui.max_rect().left() + BORDA, topo),
                pos2(ui.max_rect().left() + BORDA + larg, ui.max_rect().bottom() - BORDA),
            )
        };
        let pos_min = pos2(ui.max_rect().left() + BORDA, topo);
        egui::Area::new(Id::unique("lateral"))
            .order(egui::Order::Middle)
            .fixed_pos(pos_min)
            .movable(false)
            .constrain(false)
            .fade_in(false)
            .show(ui.ctx(), |ui| {
                // Checa o mouse na própria camada do menu (Order::Middle) antes de avançar a mola,
                // para o vidro, sombra, logo e textos ficarem 100% sincronizados no mesmo quadro.
                let area_atual = caixa_lateral(egui::lerp(LARGURA_LATERAL..=self.menu_aberto(), self.menu.valor));
                let menu_aberto_popup = egui::Popup::is_id_open(ui.ctx(), Id::unique("menu da pessoa"));
                let puxando = ui.ctx().is_being_dragged(Id::unique("borda do menu"));
                let com_mouse = menu_aberto_popup || puxando || ui.rect_contains_pointer(area_atual.expand(BORDA));
                let aberto = self.abertura.is_none() && (com_mouse || std::mem::take(&mut self.menu_com_foco));
                self.menu.seguir(ui.ctx(), f32::from(aberto), self.mov.ligado);

                let largura = egui::lerp(LARGURA_LATERAL..=self.menu_aberto(), self.menu.valor);
                let area = caixa_lateral(largura);
                // Segura os cliques nos vãos, para não acertarem a página embaixo.
                ui.interact(area, ui.scope_id().with("vidro"), style::BARREIRA);
                ui.set_clip_rect(area.expand(40.0));
                // Só aberto ele cobre a página e precisa se separar dela.
                let forca = if style::eh_claro() { 18.0 } else { 28.0 };
                ui.painter().add(sombra_com_raio(area, 24, 24, (forca * self.menu.valor.clamp(0.0, 1.0)) as u8));
                Vidro::liquido(24.0).pintar(ui.painter(), area);
                let dentro = area.shrink2(vec2(12.0, 16.0));
                ui.set_min_size(area.size());
                let ui = &mut ui.new_child(UiBuilder::new().max_rect(dentro));
                ui.set_clip_rect(area);
                ui.spacing_mut().item_spacing.y = 4.0;
                self.desenhar_marca(ui);
                ui.add_space(18.0);

                let atual = match self.pagina {
                    Pagina::Inicio => 0,
                    Pagina::Biblioteca => 1,
                    Pagina::Jogo(_) => usize::from(self.voltar_para != Pagina::Inicio),
                    Pagina::Ajustes => 2,
                };
                // O fundo do item escolhido desliza de um para o outro, por baixo dos textos.
                let destino = ui.cursor().top() + PASSO * atual as f32;
                let y = self.mov.valor(ui.ctx(), ui.scope_id().with("escolhido"), destino, MEDIO);
                let fundo = Rect::from_min_size(pos2(ui.max_rect().left(), y), vec2(ui.available_width(), LINHA));
                ui.painter().rect_filled(fundo, 14.0, style::realce());

                if self.item(ui, icone::INICIO, t!("Início"), "", atual == 0) {
                    self.acoes.push(Acao::Ir(Pagina::Inicio));
                }
                let quantos = self.jogos.len().to_string();
                if self.item(ui, icone::BIBLIOTECA, t!("Biblioteca"), &quantos, atual == 1) {
                    self.acoes.push(Acao::Ir(Pagina::Biblioteca));
                }
                if self.item(ui, icone::AJUSTES, t!("Configurações"), "", atual == 2) {
                    self.acoes.push(Acao::Ir(Pagina::Ajustes));
                }
                self.desenhar_andamento(ui);
                self.desenhar_borda_do_menu(ui, area);
            });
    }

    /// Até onde o menu vai agora, com a borda dele.
    #[cfg(windows)]
    pub fn fim_do_menu(&self) -> f32 {
        2.0 * BORDA + egui::lerp(LARGURA_LATERAL..=self.menu_aberto(), self.menu.valor)
    }

    /// Largura do menu com ele todo aberto.
    pub fn menu_aberto(&self) -> f32 {
        self.config.largura_do_menu.unwrap_or(LATERAL_ABERTA).clamp(*LATERAL_LIMITES.start(), *LATERAL_LIMITES.end())
    }

    /// A borda direita, que a pessoa arrasta para ajustar a largura. Dois cliques voltam ao tamanho de fábrica.
    fn desenhar_borda_do_menu(&mut self, ui: &Ui, menu: Rect) {
        if self.menu.valor < 0.95 {
            return;
        }
        let area = menu.with_min_x(menu.right() - 9.0);
        let resposta = ui.interact(area, Id::unique("borda do menu"), Sense::click_and_drag());
        let h = self.mov.chave(ui.ctx(), resposta.id, resposta.hovered() || resposta.dragged(), RAPIDO);
        let pega = Rect::from_center_size(pos2(menu.right() - 5.0, menu.center().y), vec2(3.0, 44.0));
        ui.painter().rect_filled(pega, 1.5, style::brilho((h * 130.0) as u8));
        if let Some(ponto) = resposta.interact_pointer_pos().filter(|_| resposta.dragged()) {
            let largura = ponto.x + 5.0 - menu.left();
            self.config.largura_do_menu = Some(largura.clamp(*LATERAL_LIMITES.start(), *LATERAL_LIMITES.end()));
        }
        if resposta.double_clicked() {
            self.config.largura_do_menu = None;
        }
        if resposta.double_clicked() || resposta.drag_stopped() {
            self.gravar_config();
        }
        resposta.on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
    }

    /// Quanto os textos do menu aparecem. Eles entram quando já há espaço.
    fn textos_do_menu(&self) -> f32 {
        ((self.menu.valor - 0.3) / 0.6).clamp(0.0, 1.0)
    }

    fn item(&mut self, ui: &mut Ui, glifo: &str, nome: &str, contagem: &str, atual: bool) -> bool {
        let (area, resposta) = ui.allocate_exact_size(vec2(ui.available_width(), LINHA), Sense::click());
        resposta.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, atual, nome));
        let h = self.mov.chave(ui.ctx(), resposta.id, resposta.hovered() && !atual, RAPIDO);
        self.menu_com_foco |= resposta.has_focus();
        let textos = self.textos_do_menu();
        let pintor = ui.painter();
        pintor.rect_filled(area, 14.0, style::brilho((h * 16.0) as u8));
        if resposta.has_focus() {
            pintor.rect_stroke(area, CornerRadius::same(14), Stroke::new(2.0, style::texto()), StrokeKind::Inside);
        }
        let base_cor = if style::eh_claro() { style::claro() } else { style::cor_fraca() };
        let cor = style::mistura(base_cor, style::texto(), if atual { 1.0 } else { h });
        let meio = area.center().y;
        style::pintar_icone(pintor, pos2(area.left() + 24.0, meio), glifo, 20.0, cor);
        let fonte = if atual { FontId::new(14.0, style::forte()) } else { FontId::proportional(14.0) };
        let x = area.left() + 50.0 + h * 2.0;
        pintor.text(pos2(x, meio), Align2::LEFT_CENTER, nome, fonte, cor.gamma_multiply(textos));
        let fraco = base_cor.gamma_multiply(textos);
        // No lugar que ele tem com o menu aberto, para não passar por cima do nome no caminho.
        let direita = area.left() + self.menu_aberto() - 24.0 - 12.0;
        pintor.text(pos2(direita, meio), Align2::RIGHT_CENTER, contagem, FontId::proportional(13.0), fraco);
        resposta.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    /// Um pedaço de aro que dá uma volta por segundo. Ele para sem ninguém olhando, porque o trabalho pode depender de uma
    /// resposta da pessoa ao sistema e demorar minutos.
    fn pintar_aro(&self, ui: &Ui, centro: Pos2, raio: f32) {
        let gira = self.mov.ligado && self.alguem_olhando();
        let inicio = if gira { (self.mov.agora % 1.0) as f32 * TAU } else { -TAU / 4.0 };
        let ponto = |n: u8| centro + raio * Vec2::angled(inicio + f32::from(n) / 24.0 * TAU * 0.7);
        ui.painter().line((0..=24).map(ponto).collect(), Stroke::new(2.0, style::texto()));
        if gira {
            ui.ctx().request_repaint();
        }
    }

    /// Rodapé: a pessoa e, embaixo do nome, o que está acontecendo agora.
    fn desenhar_andamento(&mut self, ui: &mut Ui) {
        let trabalho = match (&self.ocupado, self.procurando) {
            (Some(t), _) => Some(t.clone()),
            (None, true) => Some(t!("Procurando jogos").to_string()),
            _ => None,
        };
        let area =
            Rect::from_min_max(pos2(ui.max_rect().left(), ui.max_rect().bottom() - 48.0), ui.max_rect().right_bottom());
        let resposta = ui.interact(area, ui.scope_id().with("pessoa"), Sense::click());
        self.menu_com_foco |= resposta.has_focus();
        let t = self.mov.chave(ui.ctx(), resposta.id.with("realce"), resposta.hovered(), RAPIDO);
        ui.painter().rect_filled(area, 14.0, style::campo().gamma_multiply(t));
        if resposta.has_focus() {
            ui.painter().rect_stroke(area, 14.0, Stroke::new(2.0, style::texto()), StrokeKind::Inside);
        }
        let foto = Rect::from_center_size(pos2(area.left() + 24.0, area.center().y), vec2(34.0, 34.0));
        self.pintar_foto(ui.painter(), foto);
        if trabalho.is_some() {
            // Um aro em volta da foto gira enquanto o app trabalha.
            self.pintar_aro(ui, foto.center(), 20.0);
        }
        let jogando = self.em_jogo.iter().next().and_then(|c| self.jogo(c)).map(|j| t!("Jogando {0}", j.titulo()));
        let nota = trabalho.or(jogando).unwrap_or_else(|| {
            let nuvem = saveplus_core::config::nuvem_da_pasta(&self.config.destino);
            match (nuvem, &self.config.nuvem) {
                (Some(nuvem), _) => nuvem.into(),
                (None, Some(_)) => t!("Nuvem do {0}", saveplus_core::NOME),
                (None, None) => t!("Neste {0}", style::APARELHO),
            }
        });
        let nome = self.nome_da_pessoa().to_string();
        resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{nome}. {nota}")));
        let textos = self.textos_do_menu();
        let largura = self.menu_aberto() - 24.0 - 60.0;
        let nome = style::cortado(ui, &nome, FontId::new(13.5, style::forte()), style::texto(), largura);
        let nota = style::cortado(ui, &nota, FontId::proportional(12.0), style::cor_fraca(), largura);
        for (texto, y) in [(nome, 7.0), (nota, 26.0)] {
            let lugar = pos2(area.left() + 50.0, area.top() + y);
            ui.painter().add(egui::epaint::TextShape::new(lugar, texto, style::texto()).with_opacity_factor(textos));
        }
        let menu = egui::Popup::menu(&resposta).id(Id::unique("menu da pessoa")).align(egui::RectAlign::TOP_START);
        let mut acoes = Vec::new();
        // Cabe dentro da barra, com a mesma largura do cartão da pessoa.
        menus::abrir(menu, self.mov, self.menu_aberto() - 24.0 - 2.0 * menus::MARGEM, |menu| {
            let com_nuvem = self.nuvem.is_some();
            if com_nuvem && self.config.nuvem.is_none() && menu.item(icone::ENTRAR, t!("Entrar na conta")) {
                acoes.push(Acao::AbrirEntrada);
            }
            if menu.item(icone::AJUSTES, t!("Configurações")) {
                acoes.push(Acao::Ir(Pagina::Ajustes));
            }
            if self.config.destino.is_dir() && menu.item(icone::PASTA_ABERTA, t!("Pasta dos backups")) {
                acoes.push(Acao::Abrir(self.config.destino.clone()));
            }
            if self.config.nuvem.is_some() {
                menu.risco();
                if menu.item(icone::SAIR, t!("Sair da conta")) {
                    acoes.push(Acao::SairDaNuvem);
                }
            }
        });
        self.acoes.append(&mut acoes);
        resposta.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
}
