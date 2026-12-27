//! Animações. Tudo parte do relógio da tela e só pede novos quadros enquanto algo se move.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{Context, Id, emath::easing};

/// Marca se alguma animação pediu outro quadro nesta passagem, para manter bordas lisas enquanto há movimento.
static ANIMANDO: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
pub struct Movimento {
    pub agora: f64,
    pub ligado: bool,
}

pub const RAPIDO: f32 = 0.14;
pub const MEDIO: f32 = 0.22;

/// Curva simétrica (smoothstep): acelera e pousa macio tanto ao abrir (0 -> 1) quanto ao fechar (1 -> 0).
fn curva_suave(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Movimento {
    pub fn novo(ctx: &Context, ligado: bool) -> Self {
        ANIMANDO.store(false, Ordering::Relaxed);
        Self { agora: ctx.input(|i| i.time), ligado }
    }

    /// Informa se alguma animação esteve em curso neste quadro.
    pub fn animando(&self) -> bool {
        ANIMANDO.load(Ordering::Relaxed)
    }

    /// Vai de 0 a 1 em `duracao` segundos, contados de `desde` mais `atraso`.
    pub fn progresso(&self, ctx: &Context, desde: f64, atraso: f32, duracao: f32) -> f32 {
        if !self.ligado {
            return 1.0;
        }
        let t = ((self.agora - desde) as f32 - atraso) / duracao;
        if t < 1.0 {
            ANIMANDO.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }
        t.clamp(0.0, 1.0)
    }

    /// Progresso de sentido único que começa rápido e pousa devagar.
    pub fn chegada(&self, ctx: &Context, desde: f64, atraso: f32, duracao: f32) -> f32 {
        easing::cubic_out(self.progresso(ctx, desde, atraso, duracao))
    }

    /// Liga e desliga suavemente nos dois sentidos (abrir e fechar), como o realce do mouse e menus.
    pub fn chave(&self, ctx: &Context, id: Id, ligada: bool, duracao: f32) -> f32 {
        let duracao = if self.ligado { duracao } else { 0.0 };
        let v = ctx.animate_bool_with_time_and_easing(id, ligada, duracao, curva_suave);
        if v > 0.001 && v < 0.999 {
            ANIMANDO.store(true, Ordering::Relaxed);
        }
        v
    }

    /// Acompanha um valor que muda usando mola criticamente amortecida (sem tranco nem movimento linear).
    pub fn valor(&self, ctx: &Context, id: Id, alvo: f32, duracao: f32) -> f32 {
        if !self.ligado || duracao <= 0.0 {
            ctx.data_mut(|d| d.insert_temp(id, Mola { valor: alvo, velocidade: 0.0 }));
            return alvo;
        }
        let mut mola = ctx.data_mut(|d| {
            d.get_temp::<Mola>(id).unwrap_or(Mola { valor: alvo, velocidade: 0.0 })
        });
        let forca = (5.0 / duracao).clamp(14.0, 32.0);
        mola.seguir_com(ctx, alvo, self.ligado, forca);
        ctx.data_mut(|d| d.insert_temp(id, mola));
        mola.valor
    }
}

/// Valor que segue um alvo como uma mola sem balanço. Se o alvo muda no meio, a velocidade continua.
#[derive(Clone, Copy, Default)]
pub struct Mola {
    pub valor: f32,
    velocidade: f32,
}

impl Mola {
    /// Mola do menu: firme e macia, chega em cerca de 0,26 segundo.
    const FORCA: f32 = 22.0;

    pub fn seguir(&mut self, ctx: &Context, alvo: f32, ligada: bool) {
        self.seguir_com(ctx, alvo, ligada, Self::FORCA);
    }

    fn seguir_com(&mut self, ctx: &Context, alvo: f32, ligada: bool, forca: f32) {
        // Limita `dt` a 33 ms para que um quadro isolado mais lento nunca faça a animação saltar.
        let dt = ctx.input(|i| i.stable_dt).min(0.033);
        let falta = self.valor - alvo;
        let c = self.velocidade + forca * falta;
        let queda = (-forca * dt).exp();
        self.valor = (alvo + (falta + c * dt) * queda).max(0.0);
        self.velocidade = (self.velocidade - forca * c * dt) * queda;
        if !ligada || (self.valor - alvo).abs() < 0.001 && self.velocidade.abs() < 0.01 {
            *self = Self { valor: alvo, velocidade: 0.0 };
        } else {
            ANIMANDO.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }
    }

    pub fn parada(&self) -> bool {
        self.velocidade == 0.0
    }
}
