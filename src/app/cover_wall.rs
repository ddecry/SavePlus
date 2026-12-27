//! O fundo da tela de entrada: capas de jogos conhecidos passando devagar, em colunas inclinadas.
//!
//! As imagens vêm da Steam, como as da biblioteca, e nunca vão dentro do app.

use eframe::egui::{Color32, CornerRadius, Mesh, Rect, Shape, Ui, emath::Rot2, epaint::RectShape, pos2, vec2};
use saveplus_core::library::Jogo;

use crate::app::{App, Imagem};
use crate::style;
use saveplus_core::covers::Tipo;

const COLUNAS: usize = 7;
const LINHAS: usize = 5;
/// Números da Steam, uma coluna por linha. As cores vizinhas são diferentes de propósito.
const JOGOS: [[u32; LINHAS]; COLUNAS] = [
    [292_030, 367_520, 1_091_500, 1_057_090, 1_174_180],
    [413_150, 1_245_620, 1_817_070, 990_080, 1_145_360],
    [1_593_500, 268_910, 435_150, 1_888_930, 220],
    [1_086_940, 632_470, 620, 374_320, 524_220],
    [1_903_340, 638_970, 2_215_430, 870_780, 814_380],
    [504_230, 1_426_210, 2_358_720, 1_151_640, 1_687_950],
    [1_030_300, 261_570, 753_640, 883_710, 105_600],
];

const VAO: f32 = 14.0;
/// Inclinação das colunas, em radianos.
const INCLINACAO: f32 = -0.12;
/// Pontos por segundo.
const PASSEIO: f32 = 11.0;
/// Segundos para parar ou voltar ao passo normal.
const FREADA: f32 = 1.5;

#[derive(Default)]
pub struct Parede {
    jogos: Vec<Jogo>,
    /// Quanto as colunas já andaram, em pontos.
    andou: f32,
    /// De 0, parada, a 1, no passo normal. Ela freia e arranca aos poucos.
    ritmo: f32,
    /// Hora do último quadro.
    vista: f64,
}

impl App {
    /// O fundo só se move com alguém olhando e se o sistema não pede menos movimento.
    pub fn parede_anda(&self) -> bool {
        self.mov.ligado && self.alguem_olhando() && !self.sistema_parado
    }

    pub fn desenhar_parede(&mut self, ui: &Ui) {
        if self.parede.jogos.is_empty() {
            let jogo = |id: u32| match self.catalogo.por_steam(id) {
                Some(ficha) => Jogo {
                    // Uma chave só da parede, para não se misturar com o jogo da biblioteca.
                    chave: format!("parede {id}"),
                    nome: ficha.nome.clone(),
                    steam: Some(id),
                    ..Default::default()
                },
                None => Jogo { chave: id.to_string(), steam: Some(id), ..Default::default() },
            };
            self.parede.jogos = JOGOS.iter().flatten().map(|id| jogo(*id)).collect();
        }
        // Sem ninguém olhando, a parede para e não gasta o computador.
        let passou = (self.mov.agora - self.parede.vista).min(0.033) as f32;
        let muda = if self.parede_anda() { passou } else { -passou };
        self.parede.ritmo = if self.em_foco { (self.parede.ritmo + muda / FREADA).clamp(0.0, 1.0) } else { 0.0 };
        if self.parede.ritmo > 0.0 || self.parede_anda() {
            self.parede.andou += PASSEIO * self.parede.ritmo * passou;
            // Acompanha o VSync nativo do monitor (60/120/144 Hz) sem perder quadros no Windows.
            ui.ctx().request_repaint();
        }
        self.parede.vista = self.mov.agora;

        let tela = ui.max_rect();
        let giro = Rot2::from_angle(INCLINACAO);
        // Lados de uma parede reta que, inclinada, ainda cobre a tela.
        let (cosseno, seno) = (INCLINACAO.cos().abs(), INCLINACAO.sin().abs());
        let lados = vec2(tela.width() * cosseno + tela.height() * seno, tela.height() * cosseno + tela.width() * seno);
        let coluna = lados.x / COLUNAS as f32;
        let capa = vec2(coluna - VAO, (coluna - VAO) * 1.5);
        let passo = capa.y + VAO;
        // Em janelas altas e estreitas, cada coluna repete os jogos dela.
        let linhas = LINHAS * ((lados.y + passo) / (passo * LINHAS as f32)).ceil().max(1.0) as usize;
        let volta = linhas as f32 * passo;

        let pintor = ui.painter();
        let mut a_pedir = Vec::new();
        for c in 0..COLUNAS {
            let sentido = if c % 2 == 0 { -1.0 } else { 1.0 };
            let x = (c as f32 + 0.5) * coluna - lados.x / 2.0;
            for l in 0..linhas {
                let y = l as f32 * passo + c as f32 * passo * 0.37 + self.parede.andou * sentido;
                let centro = tela.center() + giro * vec2(x, y.rem_euclid(volta) - volta / 2.0);
                let area = Rect::from_center_size(centro, capa);
                if !tela.intersects(area.expand(capa.y * seno)) {
                    continue;
                }
                let indice = c * LINHAS + l % LINHAS;
                let jogo = &self.parede.jogos[indice];
                a_pedir.push(indice);
                let canto = CornerRadius::same(12);
                let imagem = self.imagens.get(&(jogo.chave.clone(), Tipo::Mini));
                let visivel = match imagem {
                    Some(Imagem::Pronta { desde, .. }) => self.mov.chegada(pintor.ctx(), *desde, 0.0, 0.9),
                    _ => 0.0,
                };
                if visivel < 1.0 {
                    // Sem imagem, cada lugar tem um cinza próprio, e a parede continua inteira.
                    let tom = Color32::from_gray(38 + (indice * 7 % 5) as u8 * 9);
                    pintor.add(RectShape::filled(area, canto, tom).with_angle(INCLINACAO));
                }
                if let Some(Imagem::Pronta { textura, .. }) = imagem {
                    let uv = style::cobrir(textura.resolution_vec2(), capa, 1.0);
                    let cor = Color32::WHITE.gamma_multiply(visivel);
                    let forma = RectShape::filled(area, canto, cor).with_texture(textura.id(), uv);
                    pintor.add(forma.with_angle(INCLINACAO));
                }
            }
        }
        pintor.add(sombra_da_parede(tela));
        for indice in a_pedir {
            let jogo = self.parede.jogos[indice].clone();
            self.pedir_imagem_de(&jogo, Tipo::Mini);
        }
    }

    /// Depois da entrada, as capas do fundo saem da memória.
    pub fn soltar_parede(&mut self) {
        if !self.parede.jogos.is_empty() {
            self.parede = Parede::default();
            self.imagens.retain(|(_, tipo), _| *tipo != Tipo::Mini);
        }
    }
}

/// Escurece a parede, um pouco mais no meio e embaixo, onde ficam os textos.
fn sombra_da_parede(tela: Rect) -> Shape {
    const DIVISOES: u32 = 24;
    let mut malha = Mesh::default();
    for j in 0..=DIVISOES {
        for i in 0..=DIVISOES {
            let (x, y) = (i as f32 / DIVISOES as f32, j as f32 / DIVISOES as f32);
            let meio = (-((x - 0.5).powi(2) / 0.09 + (y - 0.5).powi(2) / 0.4)).exp();
            let base = ((y - 0.7) / 0.3).clamp(0.0, 1.0);
            let luz = 0.46 * (1.0 - 0.45 * meio) * (1.0 - 0.6 * base);
            malha.colored_vertex(
                pos2(tela.left() + x * tela.width(), tela.top() + y * tela.height()),
                Color32::from_rgb(10, 10, 10).gamma_multiply(1.0 - luz),
            );
            if i < DIVISOES && j < DIVISOES {
                let n = j * (DIVISOES + 1) + i;
                malha.add_triangle(n, n + 1, n + DIVISOES + 1);
                malha.add_triangle(n + 1, n + DIVISOES + 1, n + DIVISOES + 2);
            }
        }
    }
    malha.into()
}
