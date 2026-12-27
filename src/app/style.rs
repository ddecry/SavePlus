//! Cores, letras e as peças que se repetem na tela.
//!
//! Botões e menus são em preto e branco. A cor fica nas capas dos jogos e no vermelho de erro e de apagar.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use eframe::egui::emath::GuiRounding as _;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Mesh, Painter, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, Theme, Ui, Vec2, Visuals, pos2, vec2,
};

use chrono::NaiveDateTime;
use saveplus_core::config::Tema;
use saveplus_core::{t, translations};

use crate::motion::{Movimento, RAPIDO};
use crate::glass::Vidro;

/// Texto sobre arte escura de jogos (sempre claro, mesmo no modo claro).
pub const SOBRE_ARTE: Color32 = Color32::from_rgb(245, 245, 245);
pub const SOBRE_ARTE_SUAVE: Color32 = Color32::from_rgb(212, 212, 216);

#[derive(Clone, Copy)]
pub struct Paleta {
    pub modo_claro: bool,
    pub fundo: Color32,
    pub menu: Color32,
    pub cartao: Color32,
    pub campo: Color32,
    pub realce: Color32,
    pub linha: Color32,
    pub aceso: Color32,
    pub texto: Color32,
    pub fraco: Color32,
    pub claro: Color32,
    pub tinta: Color32,
    pub vermelho: Color32,
    pub destaque: Color32,
    pub vidro_painel: Color32,
    pub vidro_liquido: Color32,
    pub vidro_principal: Color32,
}

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(
        ((r as u16 * a as u16 + 127) / 255) as u8,
        ((g as u16 * a as u16 + 127) / 255) as u8,
        ((b as u16 * a as u16 + 127) / 255) as u8,
        a,
    )
}

const PALETAS: [Paleta; 7] = [
    // 0: Escuro (padrão)
    Paleta {
        modo_claro: false,
        fundo: Color32::from_rgb(10, 10, 10),
        menu: Color32::from_rgb(38, 38, 38),
        cartao: branco(13),
        campo: branco(18),
        realce: branco(28),
        linha: branco(20),
        aceso: branco(58),
        texto: Color32::from_rgb(245, 245, 245),
        fraco: Color32::from_rgb(163, 163, 163),
        claro: Color32::from_rgb(200, 200, 200),
        tinta: Color32::from_rgb(10, 10, 10),
        vermelho: Color32::from_rgb(255, 122, 110),
        destaque: Color32::from_rgb(245, 245, 245),
        vidro_painel: Color32::from_rgb(20, 20, 20),
        vidro_liquido: Color32::from_rgb(18, 18, 22),
        vidro_principal: Color32::from_rgb(76, 78, 88),
    },
    // 1: Claro (translúcido e neutro, sem botões coloridos)
    Paleta {
        modo_claro: true,
        fundo: Color32::from_rgb(244, 245, 248),
        menu: Color32::from_rgb(252, 253, 255),
        cartao: rgba(255, 255, 255, 122),
        campo: rgba(18, 22, 32, 14),
        realce: rgba(18, 22, 32, 26),
        linha: rgba(18, 22, 32, 24),
        aceso: rgba(18, 22, 32, 36),
        texto: Color32::from_rgb(20, 22, 28),
        fraco: Color32::from_rgb(90, 95, 108),
        claro: Color32::from_rgb(54, 58, 68),
        tinta: Color32::from_rgb(255, 255, 255),
        vermelho: Color32::from_rgb(218, 56, 48),
        destaque: Color32::from_rgb(32, 34, 42),
        vidro_painel: Color32::from_rgb(252, 253, 255),
        vidro_liquido: Color32::from_rgb(250, 251, 254),
        vidro_principal: Color32::from_rgb(48, 50, 58),
    },
    // 2: Meia-noite (azul profundo estilo PS5)
    Paleta {
        modo_claro: false,
        fundo: Color32::from_rgb(8, 13, 24),
        menu: Color32::from_rgb(20, 30, 52),
        cartao: rgba(120, 165, 255, 15),
        campo: rgba(140, 180, 255, 22),
        realce: rgba(150, 190, 255, 36),
        linha: rgba(150, 190, 255, 28),
        aceso: rgba(110, 175, 255, 76),
        texto: Color32::from_rgb(238, 244, 255),
        fraco: Color32::from_rgb(142, 163, 196),
        claro: Color32::from_rgb(186, 204, 230),
        tinta: Color32::from_rgb(8, 13, 24),
        vermelho: Color32::from_rgb(255, 122, 118),
        destaque: Color32::from_rgb(110, 176, 255),
        vidro_painel: Color32::from_rgb(16, 25, 46),
        vidro_liquido: Color32::from_rgb(14, 24, 46),
        vidro_principal: Color32::from_rgb(56, 78, 118),
    },
    // 3: Ametista
    Paleta {
        modo_claro: false,
        fundo: Color32::from_rgb(15, 10, 23),
        menu: Color32::from_rgb(33, 23, 50),
        cartao: rgba(195, 150, 255, 15),
        campo: rgba(200, 160, 255, 22),
        realce: rgba(205, 165, 255, 36),
        linha: rgba(205, 165, 255, 28),
        aceso: rgba(185, 142, 255, 76),
        texto: Color32::from_rgb(244, 238, 255),
        fraco: Color32::from_rgb(168, 152, 196),
        claro: Color32::from_rgb(206, 194, 228),
        tinta: Color32::from_rgb(15, 10, 23),
        vermelho: Color32::from_rgb(255, 122, 134),
        destaque: Color32::from_rgb(185, 142, 255),
        vidro_painel: Color32::from_rgb(28, 20, 44),
        vidro_liquido: Color32::from_rgb(26, 18, 42),
        vidro_principal: Color32::from_rgb(86, 66, 122),
    },
    // 4: Esmeralda
    Paleta {
        modo_claro: false,
        fundo: Color32::from_rgb(7, 19, 16),
        menu: Color32::from_rgb(18, 39, 33),
        cartao: rgba(110, 235, 185, 14),
        campo: rgba(110, 235, 185, 20),
        realce: rgba(110, 235, 185, 34),
        linha: rgba(110, 235, 185, 26),
        aceso: rgba(75, 224, 168, 72),
        texto: Color32::from_rgb(236, 250, 245),
        fraco: Color32::from_rgb(136, 178, 164),
        claro: Color32::from_rgb(183, 217, 206),
        tinta: Color32::from_rgb(7, 19, 16),
        vermelho: Color32::from_rgb(255, 128, 118),
        destaque: Color32::from_rgb(75, 224, 168),
        vidro_painel: Color32::from_rgb(14, 34, 28),
        vidro_liquido: Color32::from_rgb(12, 32, 26),
        vidro_principal: Color32::from_rgb(44, 96, 78),
    },
    // 5: Ouro
    Paleta {
        modo_claro: false,
        fundo: Color32::from_rgb(17, 14, 10),
        menu: Color32::from_rgb(38, 32, 23),
        cartao: rgba(245, 200, 120, 14),
        campo: rgba(245, 200, 120, 20),
        realce: rgba(245, 200, 120, 34),
        linha: rgba(245, 200, 120, 26),
        aceso: rgba(240, 186, 92, 74),
        texto: Color32::from_rgb(250, 244, 234),
        fraco: Color32::from_rgb(181, 166, 143),
        claro: Color32::from_rgb(215, 204, 185),
        tinta: Color32::from_rgb(17, 14, 10),
        vermelho: Color32::from_rgb(255, 126, 108),
        destaque: Color32::from_rgb(240, 186, 92),
        vidro_painel: Color32::from_rgb(34, 28, 20),
        vidro_liquido: Color32::from_rgb(32, 26, 18),
        vidro_principal: Color32::from_rgb(112, 88, 52),
    },
    // 6: Papel (modo claro quente e neutro, sem botões coloridos)
    Paleta {
        modo_claro: true,
        fundo: Color32::from_rgb(246, 241, 232),
        menu: Color32::from_rgb(253, 250, 244),
        cartao: rgba(255, 252, 246, 130),
        campo: rgba(56, 44, 28, 14),
        realce: rgba(56, 44, 28, 26),
        linha: rgba(56, 44, 28, 24),
        aceso: rgba(56, 44, 28, 38),
        texto: Color32::from_rgb(33, 27, 21),
        fraco: Color32::from_rgb(112, 99, 84),
        claro: Color32::from_rgb(73, 63, 52),
        tinta: Color32::from_rgb(254, 251, 245),
        vermelho: Color32::from_rgb(198, 56, 44),
        destaque: Color32::from_rgb(56, 46, 36),
        vidro_painel: Color32::from_rgb(253, 250, 243),
        vidro_liquido: Color32::from_rgb(252, 248, 240),
        vidro_principal: Color32::from_rgb(62, 54, 44),
    },
];

static TEMA_ATUAL: AtomicU8 = AtomicU8::new(0);

pub fn paleta() -> &'static Paleta {
    &PALETAS[(TEMA_ATUAL.load(Ordering::Relaxed) as usize).min(PALETAS.len() - 1)]
}

pub fn eh_claro() -> bool {
    paleta().modo_claro
}

pub fn fundo() -> Color32 {
    paleta().fundo
}
pub fn menu() -> Color32 {
    paleta().menu
}
pub fn campo() -> Color32 {
    paleta().campo
}
pub fn realce() -> Color32 {
    paleta().realce
}
pub fn linha() -> Color32 {
    paleta().linha
}
pub fn aceso() -> Color32 {
    paleta().aceso
}
pub fn texto() -> Color32 {
    paleta().texto
}
pub fn cor_fraca() -> Color32 {
    paleta().fraco
}
pub fn claro() -> Color32 {
    paleta().claro
}
pub fn vermelho() -> Color32 {
    paleta().vermelho
}
pub fn destaque() -> Color32 {
    paleta().destaque
}

/// Realce suave de superfície (branco translúcido no escuro, preto translúcido no claro).
pub fn brilho(a: u8) -> Color32 {
    if eh_claro() { Color32::from_black_alpha(a) } else { Color32::from_white_alpha(a) }
}

/// Troca o tema em tempo real e reaplica as cores no `egui::Context`.
pub fn usar_tema(ctx: &egui::Context, tema: Tema) {
    TEMA_ATUAL.store(tema.indice() as u8, Ordering::Relaxed);
    aplicar_cores(ctx);
}

/// Altura dos botões em forma de pílula.
pub const ALTURA_DA_PILULA: f32 = 38.0;
/// Distância do menu flutuante até a borda da janela.
pub const BORDA: f32 = 12.0;
/// Segura os cliques sem virar um item para o teclado e os leitores de tela.
pub const BARREIRA: egui::Sense = egui::Sense::CLICK.union(egui::Sense::DRAG);
/// Menu fechado, só com os ícones. Aberto, ele passa por cima da página.
pub const LARGURA_LATERAL: f32 = 72.0;
/// Largura do menu aberto. A pessoa ajusta arrastando a borda dele.
pub const LATERAL_ABERTA: f32 = 240.0;
pub const LATERAL_LIMITES: std::ops::RangeInclusive<f32> = 200.0..=360.0;
/// Onde o conteúdo das páginas começa e quanto sobra à direita. As imagens passam por baixo do menu.
pub const ESQUERDA: f32 = BORDA + LARGURA_LATERAL + 24.0;
pub const DIREITA: f32 = 32.0;

const fn branco(a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(a, a, a, a)
}

/// Tira da acessibilidade os grupos em volta da tela. Eles não têm tamanho, e o Mac parava neles
/// sem chegar aos botões de dentro.
pub fn sem_grupo(ui: &Ui) {
    for pai in ui.stack().iter() {
        ui.ctx().accesskit_node_builder(pai.unique_id, |no| no.set_role(egui::accesskit::Role::GenericContainer));
    }
}

/// Coluna do conteúdo de uma página, ao lado do menu.
pub fn miolo<R>(ui: &mut Ui, conteudo: impl FnOnce(&mut Ui) -> R) -> R {
    let mut area = ui.available_rect_before_wrap();
    area.min.x = ui.max_rect().left() + ESQUERDA;
    area.max.x = ui.max_rect().right() - DIREITA;
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), conteudo).inner
}

/// Ícones do Phosphor, na fonte `icones`.
pub mod icone {
    /// Desenhado por código em `pintar_icone`, no mesmo traço do Phosphor.
    pub const INICIO: &str = "\u{f030}";
    pub const ESTRELA: &str = "\u{f031}";
    pub const ESTRELA_CHEIA: &str = "\u{f032}";
    pub const BIBLIOTECA: &str = "\u{e464}";
    pub const RELOGIO: &str = "\u{e1a0}";
    pub const CERTO: &str = "\u{e184}";
    pub const LUPA: &str = "\u{e30c}";
    pub const PASTA_ABERTA: &str = "\u{e256}";
    pub const PASTA: &str = "\u{e24a}";
    pub const AJUSTES: &str = "\u{e272}";
    pub const MAIS: &str = "\u{e3d4}";
    pub const VOLTAR: &str = "\u{e058}";
    pub const TRES_PONTOS: &str = "\u{e208}";
    pub const RESTAURAR: &str = "\u{e038}";
    pub const PESSOA: &str = "\u{e4c2}";
    pub const IMAGEM: &str = "\u{e2ca}";
    pub const OCULTAR: &str = "\u{e224}";
    pub const NUVEM: &str = "\u{f020}";
    pub const FAZER_BACKUP: &str = "\u{f021}";
    pub const NA_NUVEM: &str = "\u{f022}";
    pub const BAIXAR: &str = "\u{f023}";
    pub const SEM_SAVE: &str = "\u{f024}";
    pub const ALERTA: &str = "\u{e4e2}";
    pub const IMPORTAR: &str = "\u{e232}";
    pub const ZIP: &str = "\u{e958}";
    pub const JOGANDO: &str = "\u{e26e}";
    pub const CHECK: &str = "\u{e182}";
    pub const PAUSA: &str = "\u{e39e}";
    pub const SEGUIR: &str = "\u{e3d0}";
    pub const LIXEIRA: &str = "\u{e4a6}";
    pub const LAPIS: &str = "\u{e3b4}";
    pub const SAIR: &str = "\u{e42a}";
    pub const EXPORTAR: &str = "\u{eaf0}";
    pub const ENTRAR: &str = "\u{e428}";
    pub const APARELHO: &str = "\u{e560}";
    const DISCORD: &str = "\u{f004}";
    const GITHUB: &str = "\u{f005}";
    const STEAM: &str = "\u{f000}";
    const EPIC: &str = "\u{f001}";
    const GOG: &str = "\u{f002}";
    const DROPBOX: &str = "\u{f003}";
    pub const DRIVE: &str = "\u{f010}";
    pub const GOOGLE: &str = "\u{f018}";

    /// Logo da loja ou da nuvem, se der para usar.
    pub fn logo(nome: &str) -> Option<&'static str> {
        Some(match nome {
            "Discord" => DISCORD,
            "Steam" => STEAM,
            "Epic" => EPIC,
            "GOG" => GOG,
            "Dropbox" => DROPBOX,
            "GitHub" => GITHUB,
            "Google" => GOOGLE,
            "Google Drive" => DRIVE,
            // A Microsoft só permite a logo do OneDrive com licença.
            _ => return None,
        })
    }
}

/// Como chamar o computador nos textos.
pub const APARELHO: &str = if cfg!(target_os = "macos") { "Mac" } else { "PC" };

/// "1 jogo", "10.013 jogos".
pub fn contar_jogos(n: usize) -> String {
    if n == 1 { t!("1 jogo").into() } else { t!("{0} jogos", translations::milhar(n)) }
}

pub fn forte() -> FontFamily {
    FontFamily::Name("forte".into())
}

/// A letra dos títulos.
const LETRA_DO_TITULO: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");

pub fn de_titulo() -> FontFamily {
    FontFamily::Name("titulo".into())
}

/// Uma das bolinhas que mostram qual jogo está em destaque. O contorno fino a separa de uma arte branca.
pub fn pintar_ponto(pintor: &Painter, area: Rect, aberto: f32) {
    let cor = mistura(Color32::from_white_alpha(130), SOBRE_ARTE, aberto);
    let contorno = Stroke::new(1.0, Color32::from_black_alpha(80));
    pintor.rect(area, 4.0, cor, contorno, egui::StrokeKind::Outside);
}

pub fn icones() -> FontFamily {
    FontFamily::Name("icones".into())
}

pub fn aplicar(ctx: &egui::Context) {
    ajustar_letras(ctx, 1.0);
    aplicar_cores(ctx);
}

pub fn aplicar_cores(ctx: &egui::Context) {
    let p = paleta();
    ctx.set_theme(if p.modo_claro { Theme::Light } else { Theme::Dark });
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(13.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, FontId::new(22.0, de_titulo())),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = Vec2::splat(8.0);
        s.spacing.button_padding = vec2(12.0, 7.0);
        s.spacing.interact_size.y = 34.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        // A barra de rolagem não pode brilhar mais que o conteúdo, e sem elástico para fora do topo/base.
        s.spacing.scroll.bar_width = 6.0;
        s.spacing.scroll.active_handle_opacity = 0.3;
        s.spacing.scroll.interact_handle_opacity = 0.5;
        s.spacing.scroll.kinetic.rubber_band = false;
        // Rótulos não são texto para copiar. Quem serve para isso, como o caminho de uma pasta, avisa.
        s.interaction.selectable_labels = false;
        let mut v = if p.modo_claro { Visuals::light() } else { Visuals::dark() };
        if !p.modo_claro {
            // No escuro, o padrão engrossa a borda das letras e deixa curvas e ícones serrilhados em telas comuns.
            v.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Gamma(0.75);
        }
        v.text_options.font_hinting = false;
        v.panel_fill = p.fundo;
        v.window_fill = p.menu;
        v.window_stroke = Stroke::new(1.0, p.linha);
        v.window_corner_radius = CornerRadius::same(16);
        v.menu_corner_radius = CornerRadius::same(14);
        v.extreme_bg_color = p.campo;
        v.selection.bg_fill = if p.modo_claro { p.aceso } else { Color32::from_rgb(84, 84, 84) };
        v.selection.stroke = Stroke::new(1.5, p.texto);
        v.hyperlink_color = p.texto;
        let w = &mut v.widgets;
        for (estado, fundo, linha) in [
            (&mut w.noninteractive, p.cartao, p.linha),
            (&mut w.inactive, p.campo, Color32::TRANSPARENT),
            (&mut w.hovered, p.realce, p.linha),
            (&mut w.active, p.linha, p.linha),
            (&mut w.open, p.realce, p.linha),
        ] {
            estado.bg_fill = fundo;
            estado.weak_bg_fill = fundo;
            estado.bg_stroke = Stroke::new(1.0, linha);
            estado.fg_stroke = Stroke::new(1.5, p.texto);
            estado.corner_radius = CornerRadius::same(14);
            estado.expansion = 0.0;
        }
        s.visuals = v;
        // As dicas do mouse e os menus flutuam com uma sombra discreta, no lugar da sombra marcada do egui.
        let sombra = egui::Shadow { offset: [0, 3], blur: 14, spread: 0, color: Color32::from_black_alpha(36) };
        s.visuals.popup_shadow = sombra;
        s.visuals.window_shadow = sombra;
    });
}

/// Nome de um dos saves do jogo, para mostrar.
pub fn nome_do_save(perfil: &str) -> &str {
    if perfil.is_empty() { t!("Principal") } else { perfil }
}

pub fn titulo(texto: impl Into<String>) -> RichText {
    RichText::new(texto).size(16.0).family(de_titulo())
}

pub fn fraco(texto: impl Into<String>) -> RichText {
    RichText::new(texto).size(13.0).color(fraco_cor())
}

fn fraco_cor() -> Color32 {
    paleta().fraco
}

/// O Google não deixa mudar a cor da logo do Drive. Cada parte é uma letra da fonte de ícones.
const CORES_DO_DRIVE: [(&str, Color32); 6] = [
    ("\u{f010}", Color32::from_rgb(0x00, 0x66, 0xda)),
    ("\u{f011}", Color32::from_rgb(0x00, 0xac, 0x47)),
    ("\u{f012}", Color32::from_rgb(0xea, 0x43, 0x35)),
    ("\u{f013}", Color32::from_rgb(0x00, 0x83, 0x2d)),
    ("\u{f014}", Color32::from_rgb(0x26, 0x84, 0xfc)),
    ("\u{f015}", Color32::from_rgb(0xff, 0xba, 0x00)),
];

const CORES_DO_GOOGLE: [(&str, Color32); 4] = [
    ("\u{f018}", Color32::from_rgb(0xea, 0x43, 0x35)),
    ("\u{f019}", Color32::from_rgb(0x42, 0x85, 0xf4)),
    ("\u{f01a}", Color32::from_rgb(0xfb, 0xbc, 0x05)),
    ("\u{f01b}", Color32::from_rgb(0x34, 0xa8, 0x53)),
];

/// Desenha um ícone ou uma logo a partir do meio.
pub fn pintar_icone(pintor: &Painter, centro: Pos2, glifo: &str, tamanho: f32, cor: Color32) {
    if glifo == icone::INICIO {
        pintar_casa(pintor, centro, tamanho, cor);
        return;
    }
    if glifo == icone::ESTRELA || glifo == icone::ESTRELA_CHEIA {
        pintar_estrela(pintor, centro, tamanho, cor, glifo == icone::ESTRELA_CHEIA);
        return;
    }
    let fonte = FontId::new(tamanho, icones());
    let partes: &[(&str, Color32)] = match glifo {
        icone::DRIVE => &CORES_DO_DRIVE,
        icone::GOOGLE => &CORES_DO_GOOGLE,
        _ => &[(glifo, cor)],
    };
    for (parte, cor) in partes {
        let letras = pintor.layout_no_wrap((*parte).to_string(), fonte.clone(), *cor);
        pintar_firme(pintor, centro - letras.size() / 2.0, letras);
    }
}

/// Ícone de casa com o mesmo peso de linha dos ícones do Phosphor.
fn pintar_casa(pintor: &Painter, centro: Pos2, tamanho: f32, cor: Color32) {
    let r = tamanho * 0.38;
    let traco = Stroke::new((tamanho * 0.08).clamp(1.2, 2.0), cor);
    let topo = centro + vec2(0.0, -r * 0.92);
    let esq_teto = centro + vec2(-r, -r * 0.08);
    let dir_teto = centro + vec2(r, -r * 0.08);
    let base_y = centro.y + r * 0.88;
    let esq_base = pos2(centro.x - r * 0.74, base_y);
    let dir_base = pos2(centro.x + r * 0.74, base_y);
    let porta_y = centro.y + r * 0.24;
    let porta_esq = centro.x - r * 0.25;
    let porta_dir = centro.x + r * 0.25;
    pintor.add(Shape::line(vec![esq_teto, topo, dir_teto], traco));
    pintor.add(Shape::line(
        vec![
            pos2(esq_base.x, centro.y - r * 0.25),
            esq_base,
            pos2(porta_esq, base_y),
            pos2(porta_esq, porta_y),
            pos2(porta_dir, porta_y),
            pos2(porta_dir, base_y),
            dir_base,
            pos2(dir_base.x, centro.y - r * 0.25),
        ],
        traco,
    ));
}

/// Estrela vetorial nítida para Favoritos (vazada ou preenchida).
fn pintar_estrela(pintor: &Painter, centro: Pos2, tamanho: f32, cor: Color32, cheia: bool) {
    let r_ext = tamanho * 0.44;
    let r_int = r_ext * 0.44;
    let mut pontos = Vec::with_capacity(10);
    for i in 0..10 {
        let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let r = if i % 2 == 0 { r_ext } else { r_int };
        pontos.push(centro + vec2(ang.cos() * r, ang.sin() * r));
    }
    let traco = Stroke::new((tamanho * 0.085).clamp(1.1, 1.8), cor);
    if cheia {
        pintor.add(Shape::convex_polygon(pontos.clone(), cor, Stroke::NONE));
        // Triângulos das pontas para garantir preenchimento exato em polígono côncavo.
        for i in 0..5 {
            let p_ext = pontos[i * 2];
            let p_prev = pontos[(i * 2 + 9) % 10];
            let p_next = pontos[(i * 2 + 1) % 10];
            pintor.add(Shape::convex_polygon(vec![centro, p_prev, p_ext, p_next], cor, Stroke::NONE));
        }
    } else {
        pintor.add(Shape::closed_line(pontos, traco));
    }
}

pub fn icone_texto(glifo: &str, tamanho: f32, cor: Color32) -> RichText {
    RichText::new(glifo).size(tamanho).color(cor).family(icones())
}

pub fn mistura(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tom {
    Principal,
    Suave,
    /// Só o texto, para a opção que não deve chamar atenção.
    Discreto,
    /// Vidro, para ficar por cima de imagens.
    Vidro,
    /// O principal por cima de imagens. Nos temas claros ele é claro e quase opaco.
    PrincipalNaArte,
    Perigo,
}

/// Fundo translúcido leve no estilo vidro fosco para botões e campos, sem pesar na placa de vídeo.
pub fn pintar_pilula_vidro(pintor: &Painter, area: Rect, raio: f32, h: f32) {
    let p = paleta();
    let canto = CornerRadius::same(raio as u8);
    let (fundo, borda) = if p.modo_claro {
        let [r, g, b, _] = p.vidro_painel.to_array();
        (
            mistura(rgba(r, g, b, 118), rgba(r, g, b, 178), h),
            mistura(p.linha, rgba(20, 24, 34, 52), h),
        )
    } else {
        (mistura(p.campo, p.realce, h), mistura(p.linha, branco(48), h))
    };
    pintor.rect_filled(area, canto, fundo);
    pintor.rect_stroke(area, canto, Stroke::new(1.0, borda), StrokeKind::Inside);
}

/// Fundo translúcido neutro e leve para o botão principal, sem precisar copiar a tela na placa de vídeo.
fn pintar_pilula_principal(pintor: &Painter, area: Rect, raio: f32, h: f32) {
    let p = paleta();
    let canto = CornerRadius::same(raio as u8);
    let [r, g, b, _] = p.vidro_principal.to_array();
    let (fundo, borda) = if p.modo_claro {
        (
            mistura(rgba(r, g, b, 206), rgba(r, g, b, 232), h),
            mistura(rgba(255, 255, 255, 45), rgba(255, 255, 255, 80), h),
        )
    } else {
        (
            mistura(rgba(r, g, b, 178), rgba(r, g, b, 212), h),
            mistura(brilho(46), brilho(92), h),
        )
    };
    pintor.rect_filled(area, canto, fundo);
    pintor.rect_stroke(area, canto, Stroke::new(1.0, borda), StrokeKind::Inside);
}

/// Botão em forma de pílula, com ícone e realce animado.
pub fn pilula(ui: &mut Ui, mov: &Movimento, glifo: &str, texto: &str, tom: Tom, ativa: bool) -> Response {
    let p = paleta();
    let na_arte = matches!(tom, Tom::Vidro | Tom::PrincipalNaArte);
    let (repouso, realce, tinta) = match tom {
        Tom::PrincipalNaArte if p.modo_claro => (p.menu.gamma_multiply(0.92), p.menu, p.texto),
        Tom::Vidro if p.modo_claro => (Color32::TRANSPARENT, Color32::TRANSPARENT, p.texto),
        Tom::Principal | Tom::PrincipalNaArte => (Color32::TRANSPARENT, Color32::TRANSPARENT, SOBRE_ARTE),
        Tom::Perigo => (p.vermelho, mistura(p.vermelho, Color32::WHITE, 0.2), p.tinta),
        Tom::Suave => (Color32::TRANSPARENT, Color32::TRANSPARENT, p.texto),
        Tom::Discreto => (Color32::TRANSPARENT, p.campo, p.texto),
        Tom::Vidro => (Color32::TRANSPARENT, branco(12), SOBRE_ARTE),
    };
    let fonte = FontId::new(14.0, forte());
    let letras = ui.painter().layout_no_wrap(texto.to_string(), fonte, tinta);
    let (com_icone, com_texto) = (!glifo.is_empty(), !texto.is_empty());
    let largura = letras.size().x + if com_icone { 18.0 } else { 0.0 } + if com_icone && com_texto { 8.0 } else { 0.0 };
    let folga = if com_texto { 36.0 } else { 20.0 };
    let sentido = if ativa { Sense::click() } else { Sense::hover() };
    let (area, resposta) = ui.allocate_exact_size(vec2(largura + folga, ALTURA_DA_PILULA), sentido);
    let nome = if com_texto { texto } else { t!("Mais opções") };
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ativa, nome));
    let resposta = if com_texto { resposta } else { resposta.on_hover_text(nome) };
    let h = mov.chave(ui.ctx(), resposta.id.with("realce"), ativa && resposta.hovered(), RAPIDO);
    let aperto = mov.chave(ui.ctx(), resposta.id.with("aperto"), resposta.is_pointer_button_down_on(), 0.08);
    let mut pintor = ui.painter().clone();
    if !ativa {
        pintor.multiply_opacity(if na_arte { 0.55 } else { 0.4 });
    }
    let area = area.shrink(aperto * 1.5);
    let canto = CornerRadius::same(19);
    match tom {
        Tom::Vidro => Vidro::claro(19.0, h).pintar(&pintor, area),
        Tom::PrincipalNaArte if p.modo_claro => {}
        Tom::Principal | Tom::PrincipalNaArte => pintar_pilula_principal(&pintor, area, 19.0, h),
        Tom::Suave => pintar_pilula_vidro(&pintor, area, 19.0, h),
        _ => {}
    }
    if repouso != Color32::TRANSPARENT || realce != Color32::TRANSPARENT {
        pintor.rect_filled(area, canto, mistura(repouso, realce, h));
    }
    if resposta.has_focus() {
        // Sobre uma arte, o aro claro por fora e o escuro por dentro aparecem em qualquer cor.
        let fora = if na_arte { SOBRE_ARTE } else { p.texto };
        pintor.rect_stroke(area, canto, Stroke::new(2.0, fora), StrokeKind::Outside);
        if na_arte && p.modo_claro {
            pintor.rect_stroke(area, canto, Stroke::new(2.0, p.texto), StrokeKind::Inside);
        }
    }
    let mut x = area.center().x - largura / 2.0;
    if com_icone {
        pintar_icone(&pintor, pos2(x + 9.0, area.center().y), glifo, 18.0, tinta);
        x += 26.0;
    }
    pintor.galley(pos2(x, area.center().y - letras.size().y / 2.0), letras, tinta);
    if ativa { resposta.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resposta }
}

/// Botão suave menor, no tamanho dos controles das Configurações.
pub fn pilula_pequena(ui: &mut Ui, mov: &Movimento, glifo: &str, texto: &str, ativa: bool) -> Response {
    let p = paleta();
    let fonte = FontId::proportional(13.5);
    let letras = ui.painter().layout_no_wrap(texto.to_string(), fonte, p.texto);
    let com_icone = !glifo.is_empty();
    let largura = letras.size().x + if com_icone { 15.0 + 7.0 } else { 0.0 };
    let sentido = if ativa { Sense::click() } else { Sense::hover() };
    let (area, resposta) = ui.allocate_exact_size(vec2(largura + 28.0, 32.0), sentido);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ativa, texto));
    let h = mov.chave(ui.ctx(), resposta.id.with("realce"), ativa && resposta.hovered(), RAPIDO);
    let aperto = mov.chave(ui.ctx(), resposta.id.with("aperto"), resposta.is_pointer_button_down_on(), 0.08);
    let mut pintor = ui.painter().clone();
    if !ativa {
        pintor.multiply_opacity(0.4);
    }
    let area = area.shrink(aperto * 1.2);
    let canto = CornerRadius::same(16);
    pintar_pilula_vidro(&pintor, area, 16.0, h);
    if resposta.has_focus() {
        pintor.rect_stroke(area, canto, Stroke::new(2.0, p.texto), StrokeKind::Outside);
    }
    let mut x = area.center().x - largura / 2.0;
    if com_icone {
        pintar_icone(&pintor, pos2(x + 7.5, area.center().y), glifo, 15.0, p.texto);
        x += 22.0;
    }
    pintor.galley(pos2(x, area.center().y - letras.size().y / 2.0), letras, p.texto);
    if ativa { resposta.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resposta }
}

/// Texto de uma linha que termina em reticências quando não cabe.
pub fn cortado(ui: &Ui, texto: &str, fonte: FontId, cor: Color32, largura: f32) -> Arc<egui::Galley> {
    let mut t = egui::text::LayoutJob::simple_singleline(texto.to_string(), fonte, cor);
    t.wrap = egui::text::TextWrapping::truncate_at_width(largura);
    ui.painter().layout_job(t)
}

/// Retângulo com uma cor em cada canto: esquerda e direita de cima, depois de baixo.
pub fn degrade(area: Rect, cores: [Color32; 4]) -> Shape {
    let mut malha = Mesh::default();
    let cantos = [area.left_top(), area.right_top(), area.left_bottom(), area.right_bottom()];
    for (ponto, cor) in cantos.into_iter().zip(cores) {
        malha.colored_vertex(ponto, cor);
    }
    malha.add_triangle(0, 1, 2);
    malha.add_triangle(1, 2, 3);
    Shape::mesh(malha)
}

/// Parte da textura que preenche `area` sem esticar. `zoom` acima de 1 aproxima.
pub fn cobrir(textura: Vec2, area: Vec2, zoom: f32) -> Rect {
    let escala = (area.x / textura.x).max(area.y / textura.y) * zoom;
    let visivel = area / (textura * escala);
    Rect::from_center_size(Pos2::new(0.5, 0.5), visivel)
}

/// Tamanho em unidades conhecidas, com vírgula decimal.
pub fn tamanho(bytes: u64) -> String {
    let mut valor = bytes as f64;
    for unidade in ["bytes", "KB", "MB", "GB"] {
        if valor < 1024.0 || unidade == "GB" {
            let casas = usize::from(unidade != "bytes" && valor < 100.0);
            return format!("{} {unidade}", translations::decimal(valor, casas));
        }
        valor /= 1024.0;
    }
    unreachable!("GB sempre retorna")
}

/// "45 min" ou "12 h". Menos de um minuto não conta.
pub fn tempo_de_jogo(segundos: Option<u64>) -> Option<String> {
    match segundos? / 60 {
        0 => None,
        minutos @ ..60 => Some(t!("{0} min", minutos)),
        minutos => Some(t!("{0} h", translations::milhar((minutos / 60) as usize))),
    }
}

pub fn dia(quando: NaiveDateTime) -> String {
    quando.format(t!("%d/%m/%Y")).to_string()
}

pub fn dia_e_hora(quando: NaiveDateTime) -> String {
    quando.format(t!("%d/%m/%Y às %H:%M")).to_string()
}

/// "agora", "há 3 horas", "há 2 dias" ou a data.
pub fn ha_quanto_tempo(quando: NaiveDateTime) -> String {
    let d = chrono::Local::now().naive_local() - quando;
    match (d.num_minutes(), d.num_hours(), d.num_days()) {
        (..1, ..) => t!("agora").into(),
        (1, ..) => t!("há {0} minuto", 1),
        (n, 0, _) => t!("há {0} minutos", n),
        (_, 1, _) => t!("há {0} hora", 1),
        (_, n, 0) => t!("há {0} horas", n),
        (_, _, 1) => t!("há {0} dia", 1),
        (_, _, n @ ..30) => t!("há {0} dias", n),
        _ => t!("em {0}", dia(quando)),
    }
}

/// Botão para entrar com um serviço. Todos são iguais e nas cores que o Google aceita em tela escura:
/// <https://developers.google.com/identity/branding-guidelines>.
pub fn botao_de_servico(ui: &mut Ui, mov: &Movimento, logo: &str, texto: &str, aceso: bool, tamanho: Vec2) -> Response {
    const FUNDO_DO_BOTAO: Color32 = Color32::from_rgb(0x13, 0x13, 0x14);
    const BORDA: Color32 = Color32::from_rgb(0x8e, 0x91, 0x8f);
    const LETRAS: Color32 = Color32::from_rgb(0xe3, 0xe3, 0xe3);
    let (area, resposta) = ui.allocate_exact_size(tamanho, if aceso { Sense::click() } else { Sense::hover() });
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, aceso, texto));
    let h = mov.chave(ui.ctx(), resposta.id.with("realce"), aceso && resposta.hovered(), RAPIDO);
    let p = mov.chave(ui.ctx(), resposta.id.with("aperto"), resposta.is_pointer_button_down_on(), 0.08);
    let mut pintor = ui.painter().clone();
    if !aceso {
        pintor.multiply_opacity(0.4);
    }
    let raio = tamanho.y / 2.0;
    let area = area.round_to_pixels(pintor.pixels_per_point()).shrink(p * 1.5);
    pintor.rect_filled(area, raio, mistura(FUNDO_DO_BOTAO, Color32::from_rgb(0x2a, 0x2a, 0x2c), h));
    let borda = if resposta.has_focus() {
        Stroke::new(2.0, SOBRE_ARTE)
    } else {
        Stroke::new(1.0, mistura(BORDA, SOBRE_ARTE, h))
    };
    pintor.rect_stroke(area, raio, borda, StrokeKind::Inside);
    // As logos ficam em coluna, e o texto, no meio do espaço que sobra.
    let logo_x = area.left() + raio;
    pintar_icone(&pintor, pos2(logo_x, area.center().y), logo, 22.0, LETRAS);
    let meio = pos2((logo_x + 10.0 + area.right() - raio + 10.0) / 2.0, area.center().y);
    let letras = pintor.layout_no_wrap(texto.to_string(), FontId::new(14.0, forte()), LETRAS);
    pintar_firme(&pintor, meio - letras.size() / 2.0, letras);
    if aceso { resposta.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resposta }
}

/// Opção que é só um texto pequeno, sublinhado com o mouse em cima.
pub fn texto_clicavel(ui: &mut Ui, texto: &str, forte: bool) -> Response {
    let letras = letras_clicaveis(ui, texto, forte);
    let (area, resposta) = ui.allocate_exact_size(letras.size() + vec2(16.0, 10.0), Sense::click());
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, texto));
    let dentro = area.shrink2(vec2(8.0, 5.0));
    pintar_firme(ui.painter(), dentro.min, letras);
    if resposta.hovered() {
        ui.painter().hline(dentro.x_range(), dentro.bottom() + 1.0, Stroke::new(1.0, SOBRE_ARTE));
    }
    if resposta.has_focus() {
        ui.painter().rect_stroke(area, 8.0, Stroke::new(2.0, SOBRE_ARTE), StrokeKind::Inside);
    }
    resposta.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Espaço que `texto_clicavel` vai ocupar na linha.
pub fn largura_clicavel(ui: &Ui, texto: &str, forte: bool) -> f32 {
    letras_clicaveis(ui, texto, forte).size().x + 16.0
}

fn letras_clicaveis(ui: &Ui, texto: &str, forte: bool) -> std::sync::Arc<egui::Galley> {
    let fonte = FontId::new(13.0, if forte { self::forte() } else { FontFamily::Proportional });
    ui.painter().layout_no_wrap(texto.to_string(), fonte, if forte { SOBRE_ARTE } else { SOBRE_ARTE_SUAVE })
}

/// Texto parado da tela de entrada. Enquanto o nome se move ali, o egui não encaixa os textos nos pixels,
/// e estes ficariam borrados se não fossem encaixados aqui.
pub fn texto_firme(ui: &mut Ui, texto: &str, tamanho: f32, cor: Color32) {
    let letras = ui.painter().layout_no_wrap(texto.to_string(), FontId::proportional(tamanho), cor);
    let (area, resposta) = ui.allocate_exact_size(letras.size(), Sense::hover());
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, texto));
    pintar_firme(ui.painter(), area.min, letras);
}

fn pintar_firme(pintor: &Painter, canto: Pos2, letras: std::sync::Arc<egui::Galley>) {
    pintor.galley(canto.round_to_pixels(pintor.pixels_per_point()), letras, texto());
}

/// Ajusta as letras à tela. Em uma tela comum, com poucos pixels por letra, o peso normal fica fino e borrado: lá o texto
/// usa o peso médio.
pub fn ajustar_letras(ctx: &egui::Context, escala: f32) {
    let comum = escala < 1.5;
    let mut fontes = FontDefinitions::default();
    for (nome, dados) in [
        ("inter", include_bytes!("../../assets/fonts/Inter-Regular.ttf").as_slice()),
        ("inter-media", include_bytes!("../../assets/fonts/Inter-Medium.ttf").as_slice()),
        ("inter-forte", include_bytes!("../../assets/fonts/Inter-SemiBold.ttf").as_slice()),
        ("titulo", LETRA_DO_TITULO),
        ("icones", include_bytes!("../../assets/fonts/icons.ttf").as_slice()),
    ] {
        fontes.font_data.insert(nome.into(), Arc::new(FontData::from_static(dados)));
    }
    // A média só tem as letras dos idiomas do app. Os nomes de jogos com outras letras usam a normal.
    let mut reservas = fontes.families[&FontFamily::Proportional].clone();
    reservas.insert(0, "inter".into());
    let texto = if comum { "inter-media" } else { "inter" };
    for (familia, nome) in [(FontFamily::Proportional, texto), (forte(), "inter-forte"), (de_titulo(), "titulo"), (icones(), "icones")] {
        let lista = std::iter::once(nome.to_string()).chain(reservas.iter().cloned()).collect();
        fontes.families.insert(familia, lista);
    }
    ctx.set_fonts(fontes);
}

/// Quanto aumentar tudo em uma tela com esta altura, já descontada a escala do sistema.
pub fn aumento_da_tela(altura: f32) -> f32 {
    match altura {
        a if a < 700.0 => 0.85,
        a if a < 1300.0 => 1.0,
        a if a < 1900.0 => 1.2,
        _ => 1.5,
    }
}
