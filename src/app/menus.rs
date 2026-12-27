//! Menus que abrem por cima da tela e as linhas dos ajustes, todos no mesmo desenho.

use eframe::egui::{
    self, Color32, Context, FontId, Frame, Id, Margin, Popup, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
    lerp, pos2, vec2,
};

use crate::style::{self, icone};
use crate::motion::{Movimento, RAPIDO};
use crate::glass::Vidro;

/// Espaço entre a borda do menu e os itens.
pub const MARGEM: f32 = 6.0;
const RAIO: f32 = 10.0;
const ALTURA_DA_LINHA: f32 = 54.0;

/// Quando o menu `id` abriu. Vale enquanto ele é desenhado em todos os quadros.
fn abriu_em(ctx: &Context, id: Id, agora: f64) -> f64 {
    let quadro = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        let (visto, desde) = d.get_temp(id).unwrap_or((0u64, agora));
        let desde = if visto + 1 < quadro { agora } else { desde };
        d.insert_temp(id, (quadro, desde));
        desde
    })
}

/// O que está dentro de um menu aberto. Cada item entra um pouco depois do anterior.
pub struct Menu<'a> {
    pub ui: &'a mut Ui,
    mov: Movimento,
    desde: f64,
    ordem: usize,
    largura: f32,
    risco: bool,
}

impl Menu<'_> {
    pub fn item(&mut self, glifo: &str, texto: &str) -> bool {
        self.pintar(glifo, texto, "", None, style::texto())
    }

    pub fn perigo(&mut self, glifo: &str, texto: &str) -> bool {
        self.pintar(glifo, texto, "", None, style::vermelho())
    }

    pub fn opcao(&mut self, opcao: &Opcao, atual: bool) -> bool {
        self.pintar("", &opcao.nome, &opcao.nota, Some(atual), style::texto())
    }

    /// Separa o que vem depois. Só aparece entre dois itens, nunca no começo nem no fim.
    pub fn risco(&mut self) {
        self.risco = self.ordem > 0;
    }

    fn pintar_risco(&mut self) {
        let (area, _) = self.ui.allocate_exact_size(vec2(self.largura, 9.0), Sense::hover());
        self.ui.painter().hline(area.shrink2(vec2(10.0, 0.0)).x_range(), area.center().y, Stroke::new(1.0, style::linha()));
    }

    fn pintar(&mut self, glifo: &str, texto: &str, nota: &str, escolhido: Option<bool>, cor: Color32) -> bool {
        if std::mem::take(&mut self.risco) {
            self.pintar_risco();
        }
        let atraso = 0.012 * self.ordem.min(6) as f32;
        self.ordem += 1;
        let ui = &mut *self.ui;
        let entrada = self.mov.chegada(ui.ctx(), self.desde, atraso, 0.16);
        let altura = if nota.is_empty() { 36.0 } else { 50.0 };
        let (area, resposta) = ui.allocate_exact_size(vec2(self.largura, altura), Sense::click());
        resposta.widget_info(|| match escolhido {
            Some(sim) => egui::WidgetInfo::selected(egui::Role::RadioButton, true, sim, texto),
            None => egui::WidgetInfo::labeled(egui::Role::Button, true, texto),
        });
        let h = self.mov.chave(ui.ctx(), resposta.id, resposta.hovered() || resposta.has_focus(), RAPIDO);
        let mut pintor = ui.painter().clone();
        pintor.multiply_opacity(entrada);
        pintor.rect_filled(area, RAIO, style::brilho((h * 26.0) as u8));
        if resposta.has_focus() {
            pintor.rect_stroke(area, RAIO, Stroke::new(1.5, style::texto()), StrokeKind::Inside);
        }
        let meio = area.center().y;
        let mut x = area.left() + 12.0;
        if !glifo.is_empty() {
            style::pintar_icone(&pintor, pos2(x + 9.0, meio), glifo, 18.0, cor);
            x += 30.0;
        }
        let certo = escolhido == Some(true);
        let largura = area.right() - x - if escolhido.is_some() { 34.0 } else { 12.0 };
        let fonte = if certo { FontId::new(14.0, style::forte()) } else { FontId::proportional(14.0) };
        let nome = style::cortado(ui, texto, fonte, cor, largura);
        let sobe = if nota.is_empty() { 0.0 } else { 9.0 };
        pintor.galley(pos2(x, meio - sobe - nome.size().y / 2.0), nome, cor);
        if !nota.is_empty() {
            let nota = style::cortado(ui, nota, FontId::proportional(12.0), style::cor_fraca(), largura);
            pintor.galley(pos2(x, meio + 9.0 - nota.size().y / 2.0), nota, style::cor_fraca());
        }
        if certo {
            style::pintar_icone(&pintor, pos2(area.right() - 18.0, meio), icone::CHECK, 16.0, style::destaque());
        }
        resposta.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }
}

/// Mostra o menu, se ele estiver aberto, em uma folha de vidro que desliza para fora do botão.
pub fn abrir(popup: Popup<'_>, mov: Movimento, largura: f32, conteudo: impl FnOnce(&mut Menu)) {
    let ctx = popup.ctx().clone();
    let id = popup.get_id().with("abriu");
    // O clique que abre só vale dentro de `show`, então o relógio começa quando o menu já está aberto.
    let desde = if popup.is_open() { abriu_em(&ctx, id, mov.agora) } else { mov.agora };
    let t = if popup.is_open() { mov.chegada(&ctx, desde, 0.0, 0.18) } else { 0.0 };
    popup.frame(Frame::NONE).gap(lerp(-4.0..=6.0, t)).show(|ui| {
        ui.multiply_opacity(t);
        Vidro::painel(16.0).caixa(ui, Margin::same(MARGEM as i8), |ui| {
            ui.set_width(largura);
            ui.spacing_mut().item_spacing = Vec2::splat(2.0);
            conteudo(&mut Menu { ui, mov, desde, ordem: 0, largura, risco: false });
        });
    });
}

/// Uma escolha dentro de uma lista.
#[derive(Default)]
pub struct Opcao {
    pub nome: String,
    pub nota: String,
}

impl Opcao {
    pub fn nova(nome: impl Into<String>) -> Self {
        Self { nome: nome.into(), ..Self::default() }
    }
}

/// Seta que vira para cima quando a lista abre.
fn pintar_seta(pintor: &egui::Painter, centro: egui::Pos2, aberta: f32, cor: Color32) {
    let y = lerp(2.0..=-2.0, aberta);
    let pontos = vec![centro + vec2(-4.0, -y), centro + vec2(0.0, y), centro + vec2(4.0, -y)];
    pintor.add(egui::Shape::line(pontos, Stroke::new(1.6, cor)));
}

/// Botão pequeno que mostra a escolha atual e abre a lista.
pub fn seletor(ui: &mut Ui, mov: &Movimento, nome: &str, atual: Option<usize>, opcoes: &[Opcao]) -> Option<usize> {
    let valor = atual.map_or("", |i| opcoes[i].nome.as_str());
    let letras = ui.painter().layout_no_wrap(valor.to_string(), FontId::proportional(13.0), style::texto());
    let (area, resposta) = ui.allocate_exact_size(vec2(letras.size().x + 42.0, 30.0), Sense::click());
    let h = mov.chave(ui.ctx(), resposta.id.with("realce"), resposta.hovered(), RAPIDO);
    style::pintar_pilula_vidro(ui.painter(), area, 15.0, h);
    if resposta.has_focus() {
        ui.painter().rect_stroke(area, 15.0, Stroke::new(2.0, style::texto()), StrokeKind::Outside);
    }
    ui.painter().galley(pos2(area.left() + 14.0, area.center().y - letras.size().y / 2.0), letras, style::texto());
    abrir_lista(ui, mov, &resposta, area, (nome, valor), atual, opcoes)
}

/// Pinta a seta, dá nome ao botão e mostra a lista dele.
fn abrir_lista(
    ui: &Ui,
    mov: &Movimento,
    resposta: &Response,
    botao: Rect,
    (nome, valor): (&str, &str),
    atual: Option<usize>,
    opcoes: &[Opcao],
) -> Option<usize> {
    resposta.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, nome);
        info.current_text_value = Some(valor.to_string());
        info
    });
    let popup = Popup::menu(resposta).anchor(botao).align(egui::RectAlign::BOTTOM_END);
    let aberta = mov.chave(ui.ctx(), resposta.id.with("aberta"), popup.is_open(), 0.2);
    pintar_seta(ui.painter(), pos2(botao.right() - 17.0, botao.center().y), aberta, style::cor_fraca());
    let mut escolhida = None;
    abrir(popup, *mov, 270.0, |menu| {
        for (i, opcao) in opcoes.iter().enumerate() {
            if menu.opcao(opcao, atual == Some(i)) {
                escolhida = Some(i);
            }
        }
    });
    resposta.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    escolhida.filter(|i| Some(*i) != atual)
}

/// O fundo e os textos de uma linha dos ajustes. `direita` é o espaço do controle.
fn linha(ui: &mut Ui, titulo: &str, nota: &str, direita: f32, sentido: Sense) -> (Rect, Response) {
    let (area, resposta) = ui.allocate_exact_size(vec2(ui.available_width(), ALTURA_DA_LINHA), sentido);
    let largura = area.width() - direita - 16.0;
    let nome = style::cortado(ui, titulo, FontId::proportional(14.0), style::texto(), largura);
    let sobe = if nota.is_empty() { 0.0 } else { 9.0 };
    let meio = area.center().y;
    ui.painter().galley(pos2(area.left(), meio - sobe - nome.size().y / 2.0), nome, style::texto());
    if !nota.is_empty() {
        let nota = style::cortado(ui, nota, FontId::proportional(13.0), style::cor_fraca(), largura);
        ui.painter().galley(pos2(area.left(), meio + 10.0 - nota.size().y / 2.0), nota, style::cor_fraca());
    }
    (area, resposta)
}

/// Linha fina entre duas opções.
pub fn risco(ui: &mut Ui) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(area, 0.0, style::linha());
}

/// Uma opção com várias escolhas: só a atual aparece, e a linha toda abre a lista.
pub fn escolha(
    ui: &mut Ui,
    mov: &Movimento,
    titulo: &str,
    nota: &str,
    atual: Option<usize>,
    valor: &str,
    opcoes: &[Opcao],
) -> Option<usize> {
    let letras = style::cortado(ui, valor, FontId::proportional(13.5), style::texto(), 220.0);
    let direita = letras.size().x + 46.0;
    let (area, resposta) = linha(ui, titulo, nota, direita, Sense::click());
    let botao = Rect::from_min_max(
        pos2(area.right() - direita, area.center().y - 16.0),
        pos2(area.right(), area.center().y + 16.0),
    );
    let h = mov.chave(ui.ctx(), resposta.id.with("realce"), resposta.hovered(), RAPIDO);
    style::pintar_pilula_vidro(ui.painter(), botao, 16.0, h);
    if resposta.has_focus() {
        ui.painter().rect_stroke(botao, 16.0, Stroke::new(2.0, style::texto()), StrokeKind::Outside);
    }
    ui.painter().galley(pos2(botao.left() + 15.0, botao.center().y - letras.size().y / 2.0), letras, style::texto());
    abrir_lista(ui, mov, &resposta, botao, (titulo, valor), atual, opcoes)
}

/// Uma opção de ligar e desligar. Devolve o valor novo, se mudou.
pub fn interruptor(ui: &mut Ui, mov: &Movimento, ligado: bool, titulo: &str, nota: &str) -> Option<bool> {
    let (area, resposta) = linha(ui, titulo, nota, 50.0, Sense::click());
    resposta.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, ligado, titulo));
    let t = mov.chave(ui.ctx(), resposta.id, ligado, 0.2);
    let pintor = ui.painter();
    let trilho = Rect::from_center_size(pos2(area.right() - 21.0, area.center().y), vec2(42.0, 24.0));
    let ligado_cor = if style::eh_claro() { style::destaque().gamma_multiply(0.72) } else { style::destaque().gamma_multiply(0.55) };
    pintor.rect_filled(trilho, 12.0, style::mistura(style::realce(), ligado_cor, t));
    if resposta.has_focus() {
        pintor.rect_stroke(trilho, 12.0, Stroke::new(2.0, style::texto()), StrokeKind::Outside);
    }
    let x = lerp(trilho.left() + 12.0..=trilho.right() - 12.0, t);
    let bola_off = if style::eh_claro() { Color32::WHITE } else { style::cor_fraca() };
    pintor.circle_filled(pos2(x, trilho.center().y), 9.0, style::mistura(bola_off, Color32::WHITE, t));
    resposta.on_hover_cursor(egui::CursorIcon::PointingHand).clicked().then_some(!ligado)
}

/// Uma linha que só informa.
pub fn com_texto(ui: &mut Ui, titulo: &str, nota: &str) {
    linha(ui, titulo, nota, 0.0, Sense::hover());
}

/// Uma linha que faz algo com um botão à direita.
pub fn com_botao(ui: &mut Ui, mov: &Movimento, titulo: &str, nota: &str, botao: &str) -> bool {
    let letras = ui.painter().layout_no_wrap(botao.to_string(), FontId::proportional(13.5), style::texto());
    let direita = letras.size().x + 30.0;
    let (area, _) = linha(ui, titulo, nota, direita, Sense::hover());
    let lugar = Rect::from_min_max(
        pos2(area.right() - direita, area.center().y - 16.0),
        pos2(area.right(), area.center().y + 16.0),
    );
    let id = ui.scope_id().with((titulo, "botao"));
    let resposta = ui.interact(lugar, id, Sense::click());
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{botao}. {titulo}")));
    let h = mov.chave(ui.ctx(), id, resposta.hovered(), RAPIDO);
    style::pintar_pilula_vidro(ui.painter(), lugar, 16.0, h);
    if resposta.has_focus() {
        ui.painter().rect_stroke(lugar, 16.0, Stroke::new(2.0, style::texto()), StrokeKind::Outside);
    }
    ui.painter().galley(lugar.center() - letras.size() / 2.0, letras, style::texto());
    resposta.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Título que abre e fecha o que vem embaixo dele. Devolve se foi clicado.
pub fn dobra(ui: &mut Ui, mov: &Movimento, titulo: &str, aberta: bool) -> bool {
    let (area, resposta) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    resposta.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, aberta, titulo));
    let t = mov.chave(ui.ctx(), resposta.id, aberta, 0.2);
    let h = mov.chave(ui.ctx(), resposta.id.with("realce"), resposta.hovered(), RAPIDO);
    if resposta.has_focus() {
        ui.painter().rect_stroke(area.expand(4.0), 10.0, Stroke::new(2.0, style::texto()), StrokeKind::Outside);
    }
    let letras = style::cortado(ui, titulo, FontId::new(16.0, style::forte()), style::texto(), area.width() - 30.0);
    ui.painter().galley(pos2(area.left(), area.center().y - letras.size().y / 2.0), letras, style::texto());
    pintar_seta(
        ui.painter(),
        pos2(area.right() - 8.0, area.center().y),
        t,
        style::mistura(style::cor_fraca(), style::texto(), h),
    );
    resposta.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
