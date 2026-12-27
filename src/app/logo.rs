//! O logo do app: "SavePlus" vira "S+" na abertura e pousa no menu, onde vira "Save+" com ele aberto.
//! Na tela de entrada é o contrário: ele começa em "S+" e termina inteiro.

use eframe::egui::{self, Color32, ColorImage, Context, Id, Mesh, Painter, Pos2, Rect, Sense, TextureHandle, Ui, emath, vec2};

use crate::app::App;
use crate::style;
use crate::logo_shapes::{self as desenho, Estado, duracao};

/// Tamanho do nome no meio da tela, na abertura.
const GRANDE: f32 = 72.0;
/// Tamanho do nome no menu fechado, em "S+".
const NO_MENU: f32 = 24.0;

/// Tamanho do nome no menu aberto, em "Save+".
fn no_menu_aberto(largura: f32) -> f32 {
    (largura * 0.16).clamp(32.0, 50.0)
}
/// Tamanho do nome na tela de entrada.
const NA_ENTRADA: f32 = 54.0;

// Tempos da abertura, em segundos. O "+" termina de rolar já no voo.
const ENTRADA: f32 = 0.5;
const ROLA: f32 = 0.9;
const VOO: f32 = 2.0;
const FIM: f32 = 2.9;

// Na tela de entrada o nome abre de "S+" a "SavePlus" antes de voar.
const ROLA_NA_ENTRADA: f32 = 0.7;
const VOO_NA_ENTRADA: f32 = 2.4;
const FIM_NA_ENTRADA: f32 = 3.2;

// Depois, parado na entrada, ele se fecha e se abre de novo de tempos em tempos.
const DESCANSO: f32 = 9.0;
/// Quanto ele fica em "S+" antes de abrir de novo.
const EM_INICIAL: f32 = 0.8;
const VOLTA: f32 = DESCANSO + 1.5 + EM_INICIAL + 1.7;

/// Começa e termina devagar, sem tranco.
fn suave(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Desfaz a curva do desenho, para o "+" andar exatamente como a borda do menu, na ida, na volta e se ela mudar no meio.
fn sem_a_curva(v: f32) -> f32 {
    let s = 0.5 - ((1.0 - 2.0 * v.clamp(0.0, 1.0)).asin() / 3.0).sin();
    1.0 - (1.0 - s).max(0.0).powf(1.0 / 1.6)
}

fn trecho(t: f32, inicio: f32, duracao: f32) -> f32 {
    ((t - inicio) / duracao).clamp(0.0, 1.0)
}

/// O logo no meio do caminho entre dois estados. `t` anda em ritmo constante, porque a curva já está no desenho.
#[derive(Clone, Copy, PartialEq)]
struct Passo {
    de: Estado,
    para: Estado,
    t: f32,
}

impl Passo {
    /// `segundos` depois de o movimento começar.
    fn depois_de(de: Estado, para: Estado, segundos: f32) -> Self {
        Self { de, para, t: trecho(segundos, 0.0, duracao(de, para)) }
    }

    /// O nome da tela de entrada, `t` segundos depois do começo de uma volta.
    fn na_volta(t: f32) -> Self {
        let fecha = duracao(Estado::Inteiro, Estado::Inicial);
        let t = t - DESCANSO;
        if t < fecha + EM_INICIAL {
            Self::depois_de(Estado::Inteiro, Estado::Inicial, t)
        } else {
            Self::depois_de(Estado::Inicial, Estado::Inteiro, t - fecha - EM_INICIAL)
        }
    }

    fn parado(self) -> bool {
        self.t <= 0.0 || self.t >= 1.0
    }
}

/// O desenho que já está na placa de vídeo. Só é refeito quando o movimento, o tamanho ou a tela mudam.
#[derive(Clone)]
struct Pronto {
    passo: Passo,
    tamanho: f32,
    densidade: f32,
    textura: TextureHandle,
}

fn textura(ctx: &Context, onde: Id, passo: Passo, tamanho: f32) -> TextureHandle {
    let densidade = ctx.pixels_per_point();
    let antes = ctx.data(|d| d.get_temp::<Pronto>(onde));
    if let Some(p) = &antes
        && (p.passo, p.tamanho, p.densidade) == (passo, tamanho, densidade)
    {
        return p.textura.clone();
    }
    let imagem = desenho::desenhar(&desenho::pose(passo.de, passo.para, passo.t), tamanho, densidade);
    let pontos = imagem.alfa.into_iter().map(Color32::from_white_alpha).collect();
    let imagem = ColorImage::new([imagem.largura, imagem.altura], pontos);
    let textura = match antes {
        Some(mut p) => {
            p.textura.set(imagem, egui::TextureOptions::LINEAR);
            p.textura
        }
        None => ctx.load_texture("logo", imagem, egui::TextureOptions::LINEAR),
    };
    let pronto = Pronto { passo, tamanho, densidade, textura: textura.clone() };
    ctx.data_mut(|d| d.insert_temp(onde, pronto));
    textura
}

/// Pinta o logo com o meio dele em `centro`. `firme` encaixa nos pixels, para ele ficar nítido parado.
fn pintar(pintor: &Painter, onde: &str, centro: Pos2, tamanho: f32, passo: Passo, firme: bool, cor: Color32) {
    let ctx = pintor.ctx();
    let textura = textura(ctx, Id::unique(("logo", onde)), passo, tamanho);
    let densidade = ctx.pixels_per_point();
    let lado = textura.resolution_vec2() / densidade;
    let mut canto = centro - lado / 2.0;
    if firme {
        canto = (canto.to_vec2() * densidade).round().to_pos2() / densidade;
    }
    let mut malha = Mesh::with_texture(textura.id());
    malha.add_rect_with_uv(
        Rect::from_min_size(canto, lado),
        Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
        cor,
    );
    pintor.add(malha);
}

/// O nome inteiro, sem movimento, encostado à esquerda.
pub fn parada(ui: &mut Ui, tamanho: f32) {
    let largura = desenho::largura(Estado::Inteiro) * tamanho;
    let (area, resposta) = ui.allocate_exact_size(vec2(largura, tamanho), Sense::hover());
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, saveplus_core::NOME));
    let passo = Passo { de: Estado::Inicial, para: Estado::Inteiro, t: 1.0 };
    pintar(ui.painter(), "sobre", area.center(), tamanho, passo, true, style::texto());
}

impl App {
    /// O nome no menu: "S+" com ele fechado e um "Save+" grande com ele aberto.
    pub fn desenhar_marca(&mut self, ui: &mut Ui) {
        let (area, resposta) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, saveplus_core::NOME));
        self.lugar_da_marca = area.center();
        if self.abertura.is_none() {
            let aberto = self.menu.valor.clamp(0.0, 1.0);
            let tamanho = emath::lerp(NO_MENU..=no_menu_aberto(self.menu_aberto()), aberto);
            let passo = Passo { de: Estado::Inicial, para: Estado::Curto, t: sem_a_curva(aberto) };
            let firme = self.menu.parada();
            pintar(ui.painter(), "nome", area.center(), tamanho, passo, firme, style::texto());
        }
    }

    /// O nome da entrada está se fechando ou se abrindo.
    pub fn nome_em_movimento(&self) -> bool {
        self.na_entrada() && self.relogio_do_nome > DESCANSO
    }

    /// Na tela de entrada, o nome fica inteiro e, de vez em quando, passa por "S+" e "Save+".
    pub fn desenhar_marca_da_entrada(&mut self, ui: &Ui, centro: Pos2) {
        self.lugar_da_marca = centro;
        if self.abertura.is_none() {
            // Fora de foco, ele termina o que começou e descansa.
            if self.nome_em_movimento() || self.parede_anda() {
                self.relogio_do_nome = (self.relogio_do_nome + ui.input(|i| i.stable_dt).min(0.05)) % VOLTA;
            }
            if self.nome_em_movimento() {
                ui.ctx().request_repaint();
            }
            let passo = Passo::na_volta(self.relogio_do_nome);
            pintar(ui.painter(), "nome", centro, NA_ENTRADA, passo, passo.parado(), style::SOBRE_ARTE);
        }
    }

    /// Anda com a abertura, que acontece uma vez. Um clique ou uma tecla pula.
    pub fn avancar_abertura(&mut self, ctx: &egui::Context) {
        let Some(antes) = self.abertura else { return };
        // Um quadro lento, comum ao abrir, não come um pedaço da animação.
        let t = antes + ctx.input(|i| i.stable_dt).min(0.05);
        let pular = ctx.input(|i| {
            i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        });
        ctx.request_repaint();
        let fim = if self.na_entrada() { FIM_NA_ENTRADA } else { FIM };
        self.abertura = (t < fim && !pular && self.mov.ligado).then_some(t);
    }

    pub fn desenhar_abertura(&self, ctx: &egui::Context) {
        let Some(t) = self.abertura else { return };
        let tela = ctx.content_rect();
        let camada = egui::LayerId::new(egui::Order::Tooltip, Id::unique("abertura"));
        // Segura os cliques, para não acertarem o que está embaixo.
        egui::Area::new(camada.id).order(camada.order).fixed_pos(tela.min).constrain(false).show(ctx, |ui| {
            ui.allocate_rect(tela, style::BARREIRA);
        });
        // Direto na camada, porque o primeiro quadro de uma `Area` não aparece.
        let pintor = &ctx.layer_painter(camada);
        let na_entrada = self.na_entrada();
        let (inicio, fim) = if na_entrada { (VOO_NA_ENTRADA, FIM_NA_ENTRADA) } else { (VOO, FIM) };
        let p = trecho(t, inicio, fim - inicio);
        let voo = suave(p);
        pintor.rect_filled(tela, 0.0, style::fundo().gamma_multiply((1.0 - voo).max(0.0)));

        let entrada = suave(trecho(t, 0.0, ENTRADA));
        let (passo, pouso) = if na_entrada {
            (Passo::depois_de(Estado::Inicial, Estado::Inteiro, t - ROLA_NA_ENTRADA), NA_ENTRADA)
        } else {
            (Passo::depois_de(Estado::Inteiro, Estado::Inicial, t - ROLA), NO_MENU)
        };
        let centro = tela.center().lerp(self.lugar_da_marca, voo);
        let tamanho = (0.96 + 0.04 * entrada) * emath::lerp(GRANDE..=pouso, voo);
        pintar(pintor, "nome", centro, tamanho, passo, false, style::texto().gamma_multiply(entrada));
    }
}
