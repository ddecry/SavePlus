//! O logo desenhado: "S+", "Save+" e "SavePlus", e o caminho entre eles com o "+" rolando.
//!
//! As formas ficam em `logo_shapes.txt`, em milésimos do tamanho da letra, com a linha de base em y = 0.
//! O resultado é só a opacidade de cada ponto, para o app pintar com a cor do tema.

use std::sync::LazyLock;
use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    Pixmap, Point, Shader, SpreadMode, Stroke, Transform,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Estado {
    /// "S+"
    Inicial,
    /// "Save+"
    Curto,
    /// "SavePlus"
    Inteiro,
}

impl Estado {
    /// Centro do "+" e meio do nome.
    fn medidas(self) -> (f32, f32) {
        match self {
            Self::Inicial => (792.31, 536.78),
            Self::Curto => (2212.67, 1246.96),
            Self::Inteiro => (FURO.0, 1985.32),
        }
    }
}

/// Largura do nome parado, na proporção do tamanho da letra.
pub fn largura(estado: Estado) -> f32 {
    let (centro_do_mais, _) = estado.medidas();
    let fim = if estado == Estado::Inteiro { FORMAS[7].x.1 } else { centro_do_mais + 250.0 };
    (fim - FORMAS[0].x.0) / 1000.0
}

/// Duração, em segundos, de cada caminho.
pub fn duracao(de: Estado, para: Estado) -> f32 {
    use Estado::{Curto, Inicial, Inteiro};
    match (de, para) {
        (Inicial, Curto) | (Curto, Inicial) | (Curto, Inteiro) | (Inteiro, Curto) => 1.2,
        (Inicial, Inteiro) => 1.7,
        (Inteiro, Inicial) => 1.5,
        _ => 0.0,
    }
}

/// Meio do "+" dentro do P.
const FURO: (f32, f32) = (2301.24, -474.0);
/// Tamanho do "+" dentro do P, comparado com o solto.
const ESCALA_NO_FURO: f32 = 0.572;
/// Altura do "+" solto.
const ALTURA_DO_MAIS: f32 = -300.0;
/// Raio do ponto no meio do direcional.
const PONTO: f32 = 41.0;
/// Meio da altura das maiúsculas.
const MEIO: f32 = -363.8;
/// Largura e altura da imagem, com folga para o "+" girando.
const QUADRO: (f32, f32) = (4200.0, 1000.0);
/// Entre estes tamanhos, em pontos da tela, o ponto vai sumindo e os vãos crescem, para o nome pequeno não borrar.
const PEQUENO: (f32, f32) = (28.0, 48.0);

struct Letra {
    x: (f32, f32),
    cheia: Path,
    fora: Path,
}

/// As oito letras e, por último, o "+" com o meio em (0, 0).
static FORMAS: LazyLock<Vec<Letra>> = LazyLock::new(|| {
    include_str!("logo_shapes.txt")
        .lines()
        .map(|linha| {
            let p: Vec<&str> = linha.split('\t').collect();
            let n = |i: usize| p[i].parse().expect("número em logo_shapes.txt");
            Letra {
                x: (n(1), n(2)),
                cheia: ler(p[3]),
                fora: ler(p[4]),
            }
        })
        .collect()
});

/// Lê um caminho de SVG que só usa M, L, Q, C e Z, sempre em posições absolutas.
fn ler(texto: &str) -> Path {
    let mut b = PathBuilder::new();
    for parte in texto
        .split_inclusive(|c: char| c.is_ascii_alphabetic())
        .collect::<Vec<_>>()
        .windows(2)
    {
        let comando = parte[0].chars().last().unwrap_or(' ');
        let numeros = parte[1].trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let n: Vec<f32> = numeros
            .split_whitespace()
            .map(|v| v.parse().expect("número no caminho"))
            .collect();
        match (comando, n.as_slice()) {
            ('M', &[x, y]) => b.move_to(x, y),
            ('L', &[x, y]) => b.line_to(x, y),
            ('Q', &[a, b1, x, y]) => b.quad_to(a, b1, x, y),
            ('C', &[a, b1, c, d, x, y]) => b.cubic_to(a, b1, c, d, x, y),
            ('Z', _) => b.close(),
            _ => panic!("comando {comando} em logo_shapes.txt"),
        }
    }
    b.close();
    b.finish().expect("forma vazia em logo_shapes.txt")
}

fn mistura(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn suave(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Sai macio e freia por mais tempo.
fn curva(t: f32) -> f32 {
    suave(1.0 - (1.0 - t.clamp(0.0, 1.0)).powf(1.6))
}

/// Tudo o que muda durante o movimento.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    mais: (f32, f32),
    escala: f32,
    graus: f32,
    /// Tamanho do ponto do direcional, de 0 a 1.
    ponto: f32,
    /// Quanto cada letra já apareceu, de 0 a 1.
    letras: [f32; 8],
    meio: f32,
}

/// O logo no meio do caminho entre dois estados. `t` vai de 0 a 1 em ritmo constante: a curva já está aqui dentro.
pub fn pose(de: Estado, para: Estado, t: f32) -> Pose {
    use Estado::{Curto, Inicial, Inteiro};
    // A volta é a ida ao contrário.
    if de as u8 > para as u8 {
        return pose(para, de, 1.0 - t);
    }
    let (de, para, t) = match (de, para) {
        (Inicial, Inicial) => (Inicial, Inteiro, 0.0),
        (Curto, Curto) => (Inicial, Curto, 1.0),
        (Inteiro, Inteiro) => (Inicial, Inteiro, 1.0),
        _ => (de, para, t.clamp(0.0, 1.0)),
    };
    let ((x0, m0), (x1, m1)) = (de.medidas(), para.medidas());
    let direto = de == Inicial;
    let anda = if para == Inteiro {
        curva(t / 0.74)
    } else {
        curva(t)
    };
    let x = mistura(x0, x1, anda);
    // Quanto o "+" já pousou no P.
    let pouso = match (para == Inteiro, direto) {
        (false, _) => 0.0,
        (true, true) => suave((anda - 0.3) / 0.7),
        (true, false) => suave(anda),
    };
    let (g0, g1, salto) = match (de, para) {
        (Inicial, Curto) => (0.0, 180.0, 90.0),
        (Curto, _) => (180.0, 270.0, 30.0),
        _ => (0.0, 270.0, 90.0),
    };
    let y = mistura(ALTURA_DO_MAIS, FURO.1, pouso) - (std::f32::consts::PI * anda).sin() * salto;

    let (inicio, trecho) = if direto { (0.36, 0.64) } else { (0.06, 0.94) };
    let plus = if para == Inteiro {
        ((t - inicio) / trecho).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut letras = [1.0; 8];
    for (i, p) in letras.iter_mut().enumerate().skip(1) {
        *p = if i < 4 {
            // "ave" aparece conforme o "+" passa por cima.
            let (a, b) = FORMAS[i].x;
            let a = (a + 60.0).max(Inicial.medidas().0 + 1.0);
            suave((x - a) / (b + 165.0 - a))
        } else {
            curva((plus - [0.0, 0.2, 0.3, 0.4][i - 4]) / 0.6)
        };
    }
    Pose {
        mais: (x, y),
        escala: mistura(1.0, ESCALA_NO_FURO, pouso),
        graus: mistura(g0, g1, anda),
        ponto: 1.0 - (pouso * 1.7).min(1.0),
        letras,
        meio: mistura(m0, m1, curva(t)),
    }
}

/// Opacidade de cada ponto da imagem, de 0 a 255, linha por linha. O nome fica centralizado nela.
pub struct Imagem {
    pub largura: usize,
    pub altura: usize,
    pub alfa: Vec<u8>,
}

/// `tamanho` é o da letra em pontos da tela, como em `FontId`; `densidade` é o `pixels_per_point`.
pub fn desenhar(pose: &Pose, tamanho: f32, densidade: f32) -> Imagem {
    let e = (tamanho * densidade / 1000.0).max(0.001);
    let (w, h) = (
        (QUADRO.0 * e).ceil().max(1.0),
        (QUADRO.1 * e).ceil().max(1.0),
    );
    let mut tela = Pixmap::new(w as u32, h as u32).expect("tamanho do logo");
    let base = Transform::from_row(e, 0.0, 0.0, e, w / 2.0 - pose.meio * e, h / 2.0 - MEIO * e);
    let folga = suave((tamanho - PEQUENO.0) / (PEQUENO.1 - PEQUENO.0));
    let vao = mistura(92.0, 50.0, folga);
    let pincel = |tinta: Shader<'static>, modo| Paint {
        shader: tinta,
        blend_mode: modo,
        ..Paint::default()
    };
    let branco = || Shader::SolidColor(Color::WHITE);
    let traco = |largura| Stroke {
        width: largura,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };

    let letra = |tela: &mut Pixmap, i: usize| {
        let (l, p) = (&FORMAS[i], pose.letras[i]);
        if p <= 0.0 {
            return;
        }
        let onde = base.pre_translate(-80.0 * (1.0 - p), 0.0);
        let tinta = || {
            // A borda de quem ainda está aparecendo é macia; no P ela é curta, para o "+" virar furo de uma vez.
            let macia = (l.x.1 - l.x.0) * if i == 4 { 0.35 } else { 0.9 };
            let borda = mistura(l.x.0, l.x.1 + macia, p);
            let paradas = vec![
                GradientStop::new(0.0, Color::WHITE),
                GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 0)),
            ];
            let (a, b) = (
                Point::from_xy(borda - macia, 0.0),
                Point::from_xy(borda, 0.0),
            );
            let some = (p < 1.0).then(|| {
                LinearGradient::new(a, b, paradas, SpreadMode::Pad, Transform::identity())
            });
            some.flatten().unwrap_or_else(branco)
        };
        // Primeiro abre o vão em volta, depois pinta.
        let apaga = pincel(tinta(), BlendMode::DestinationOut);
        tela.fill_path(&l.fora, &apaga, FillRule::Winding, onde, None);
        tela.stroke_path(&l.fora, &apaga, &traco(vao), onde, None);
        tela.fill_path(
            &l.cheia,
            &pincel(tinta(), BlendMode::SourceOver),
            FillRule::EvenOdd,
            onde,
            None,
        );
    };
    let mais = &FORMAS[8].cheia;
    let cruz = base
        .pre_translate(pose.mais.0, pose.mais.1)
        .pre_rotate(pose.graus)
        .pre_scale(pose.escala, pose.escala);

    (0..4).for_each(|i| letra(&mut tela, i));
    let apaga = pincel(branco(), BlendMode::DestinationOut);
    tela.fill_path(mais, &apaga, FillRule::Winding, cruz, None);
    tela.stroke_path(mais, &apaga, &traco(vao / pose.escala), cruz, None);
    (4..8).for_each(|i| letra(&mut tela, i));

    // Fora do P o "+" pinta; em cima dele, abre o furo.
    let mut b = PathBuilder::new();
    b.push_path(mais);
    if pose.ponto * folga > 0.0 {
        b.push_circle(0.0, 0.0, PONTO * pose.ponto * folga);
    }
    if let Some(forma) = b.finish() {
        tela.fill_path(
            &forma,
            &pincel(branco(), BlendMode::Xor),
            FillRule::EvenOdd,
            cruz,
            None,
        );
    }
    let alfa = tela.pixels().iter().map(|p| p.alpha()).collect();
    Imagem {
        largura: w as usize,
        altura: h as usize,
        alfa,
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use Estado::{Curto, Inicial, Inteiro};

    fn soma(p: &Pose) -> u64 {
        desenhar(p, 72.0, 1.0)
            .alfa
            .iter()
            .map(|&a| u64::from(a))
            .sum()
    }

    #[test]
    fn os_caminhos_se_encontram_nos_estados() {
        for (a, b) in [
            (pose(Inicial, Curto, 1.0), pose(Curto, Inteiro, 0.0)),
            (pose(Curto, Inteiro, 1.0), pose(Inicial, Inteiro, 1.0)),
            (pose(Inteiro, Inicial, 1.0), pose(Inicial, Curto, 0.0)),
        ] {
            let (a, b) = (soma(&a), soma(&b));
            assert!(a.abs_diff(b) < a / 200, "{a} e {b}");
        }
    }

    #[test]
    fn nada_salta_no_caminho() {
        for (de, para) in [(Inicial, Curto), (Curto, Inteiro), (Inicial, Inteiro)] {
            let mut antes = pose(de, para, 0.0);
            for i in 1..=100 {
                let agora = pose(de, para, i as f32 / 100.0);
                assert!(
                    (agora.mais.0 - antes.mais.0).abs() < 60.0
                        && (agora.escala - antes.escala).abs() < 0.05
                );
                antes = agora;
            }
        }
    }

    #[test]
    fn o_nome_cabe_na_imagem() {
        for (de, para) in [(Inicial, Curto), (Curto, Inteiro), (Inicial, Inteiro)] {
            for i in 0..=20 {
                let m = desenhar(&pose(de, para, i as f32 / 20.0), 72.0, 1.0);
                let (w, h) = (m.largura, m.altura);
                let na_borda = (0..h).any(|y| m.alfa[y * w] > 0 || m.alfa[y * w + w - 1] > 0)
                    || (0..w).any(|x| m.alfa[x] > 0 || m.alfa[(h - 1) * w + x] > 0);
                assert!(!na_borda, "{de:?} para {para:?}, quadro {i}");
            }
        }
    }
}
