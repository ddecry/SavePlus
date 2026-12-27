//! A busca de jogos para adicionar: mini capas que surgem suaves, cada uma já no seu lugar.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use eframe::egui::{self, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use saveplus_core::database::Entrada;
use saveplus_core::library::{Jogo, chave_do_jogo};
use saveplus_core::covers::Tipo;
use saveplus_core::t;

use crate::app::{Acao, App};
use crate::style::{self, icone};

pub const COLUNAS: usize = 5;
const ESPACO: f32 = 14.0;
const RODAPE: f32 = 44.0;
/// Espera a pessoa parar de digitar antes de buscar capas, para não baixar as de cada letra.
const PAUSA: f64 = 0.25;

/// Um jogo que a busca achou e que ainda pode entrar na biblioteca.
#[derive(Clone)]
pub struct Achado {
    jogo: Jogo,
    /// A base sabe onde ele guarda o save.
    sabe: bool,
}

#[derive(Default)]
pub struct Procura {
    feita_para: Option<(String, usize, bool)>,
    mudou_em: f64,
    achados: Vec<Achado>,
    /// Quando cada capa apareceu, para só as novas entrarem com animação.
    surgiram: HashMap<String, f64>,
}

impl App {
    fn achar(&self, texto: &str, limite: usize, so_novos: bool) -> Vec<Achado> {
        let achado = |e: &Entrada| Achado {
            jogo: Jogo {
                chave: self.base.chave_do_jogo(&e.nome),
                nome: e.nome.to_string(),
                steam: e.steam,
                capa_do_console: e.console.as_deref().map(String::from),
                na_conta: e.na_conta,
                ..Default::default()
            },
            sabe: !e.caminhos.is_empty(),
        };
        if texto.is_empty() {
            // Sem nada digitado, os jogos de história mais conhecidos que ainda não estão na lista.
            let populares = self.catalogo.jogos.iter().filter_map(|f| self.base.por_steam(f.steam));
            let novos = populares.map(achado).filter(|a| self.jogo(&a.jogo.chave).is_none());
            return novos.take(limite).collect();
        }
        let mut achados: Vec<Achado> = self.base.buscar(texto, 200).into_iter().map(achado).collect();
        for console in saveplus_core::emulators::buscar_switch(texto, 100)
            .into_iter()
            .chain(saveplus_core::emulators::buscar_wii(texto, 100))
        {
            let k = self.base.chave_do_jogo(&console.nome);
            if let Some(existente) = achados.iter_mut().find(|a| a.jogo.chave == k) {
                if existente.jogo.capa_do_console.is_none() {
                    existente.jogo.capa_do_console = console.capa;
                }
                continue;
            }
            achados.push(Achado {
                jogo: Jogo {
                    chave: k,
                    nome: console.nome,
                    capa_da_steam: console.steam,
                    capa_do_console: console.capa,
                    ..Default::default()
                },
                sabe: false,
            });
        }
        // O nome exato primeiro, depois os mais populares; em seguida jogos de console com capa.
        let alvo = chave_do_jogo(texto);
        achados.sort_by_key(|a| {
            let lugar = a.jogo.steam.and_then(|id| self.catalogo.posicao(id)).unwrap_or(usize::MAX);
            let sem_capa_console = a.jogo.capa_do_console.is_none();
            (chave_do_jogo(&a.jogo.nome) != alvo, lugar, sem_capa_console)
        });
        let mut vistos = HashSet::new();
        achados.retain(|a| vistos.insert(a.jogo.chave.clone()));
        achados.retain(|a| !so_novos || self.jogo(&a.jogo.chave).is_none());
        achados.truncate(limite);
        if achados.is_empty() && !alvo.is_empty() && self.jogo(&alvo).is_none() {
            // Um jogo que ninguém conhece também ganha capa, feita com o nome digitado.
            let jogo = Jogo { chave: alvo, nome: texto.to_string(), ..Default::default() };
            achados.push(Achado { jogo, sabe: false });
        }
        achados
    }

    /// Refaz a busca se o texto mudou. Devolve os nomes achados, do melhor para o pior.
    /// `so_novos` deixa de fora o que já está na biblioteca.
    pub fn procurar_para_adicionar(&mut self, texto: &str, limite: usize, so_novos: bool) -> Vec<String> {
        let pedido = (texto.to_string(), limite, so_novos);
        if self.procura.feita_para.as_ref() != Some(&pedido) {
            self.procura.achados = self.achar(texto, limite, so_novos);
            self.procura.feita_para = Some(pedido);
            self.procura.mudou_em = self.mov.agora;
            let achados = &self.procura.achados;
            self.procura.surgiram.retain(|c, _| achados.iter().any(|a| a.jogo.nome == *c));
        }
        self.procura.achados.iter().map(|a| a.jogo.nome.clone()).collect()
    }

    /// Esquece a busca anterior, para a próxima entrar animada de novo.
    pub fn limpar_procura(&mut self) {
        self.procura = Default::default();
    }

    /// As mini capas da última busca. Clicar em uma põe o jogo na biblioteca ou abre o que já está lá.
    pub fn desenhar_mini_capas(&mut self, ui: &mut Ui, colunas: usize, acoes: &mut Vec<Acao>) {
        let achados = self.procura.achados.clone();
        let largura = ui.available_width();
        let mini = (largura - ESPACO * (colunas - 1) as f32) / colunas as f32;
        let tamanho = vec2(mini, mini * 1.5 + RODAPE);
        let linhas = achados.len().div_ceil(colunas) as f32;
        let (area, _) = ui.allocate_exact_size(vec2(largura, linhas * (tamanho.y + ESPACO)), Sense::hover());
        let falta = PAUSA - (self.mov.agora - self.procura.mudou_em);
        if falta > 0.0 {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(falta));
        }
        for (n, achado) in achados.iter().enumerate() {
            let id = ui.scope_id().with(("mini", &achado.jogo.chave));
            let canto =
                area.min + vec2((n % colunas) as f32 * (mini + ESPACO), (n / colunas) as f32 * (tamanho.y + ESPACO));
            let lugar = Rect::from_min_size(canto, tamanho);
            if !ui.is_rect_visible(lugar) {
                continue;
            }
            if falta <= 0.0 {
                self.pedir_imagem_de(&achado.jogo, Tipo::Capa);
            }
            let agora = self.mov.agora;
            // Quem já estava aparece direto no lugar novo. Deslizar faria uma capa passar por cima da outra.
            let surgiu = *self.procura.surgiram.entry(achado.jogo.nome.clone()).or_insert(agora);
            let entrada = self.mov.chegada(ui.ctx(), surgiu, 0.0, 0.22);
            if self.desenhar_mini_capa(ui, id, achado, lugar, entrada) {
                acoes.push(Acao::Adicionar(achado.jogo.nome.clone()));
            }
        }
    }

    fn desenhar_mini_capa(&self, ui: &Ui, id: egui::Id, achado: &Achado, lugar: Rect, entrada: f32) -> bool {
        let jogo = &achado.jogo;
        let tem = self.jogo(&jogo.chave).is_some();
        let nota = match (tem, achado.sabe) {
            (true, _) => t!("Na biblioteca"),
            _ if jogo.na_conta => t!("progresso na conta"),
            (_, true) => t!("encontra sozinho"),
            _ => t!("escolher pasta"),
        };
        let resposta = ui.interact(lugar, id, Sense::click());
        resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {nota}", jogo.nome)));
        if resposta.gained_focus() {
            ui.scroll_to_rect(lugar, None);
        }
        let h = self.mov.chave(ui.ctx(), id, resposta.hovered() || resposta.has_focus(), 0.18);
        let mut pintor = ui.painter().clone();
        pintor.multiply_opacity(entrada);

        let base = Rect::from_min_size(lugar.min, vec2(lugar.width(), lugar.height() - RODAPE));
        let capa = base.translate(vec2(0.0, (1.0 - entrada) * 12.0 - 3.0 * h)).expand(2.0 * h);
        self.pintar_capa(&pintor, capa, jogo, 10);
        let contorno = if resposta.has_focus() {
            Stroke::new(2.5, style::texto())
        } else {
            Stroke::new(1.0 + 0.5 * h, egui::Color32::from_white_alpha((24.0 + 130.0 * h) as u8))
        };
        pintor.rect_stroke(capa, CornerRadius::same(10), contorno, StrokeKind::Outside);

        let nome = style::cortado(ui, &jogo.nome, FontId::new(13.0, style::forte()), style::texto(), lugar.width());
        pintor.galley(pos2(lugar.left(), base.bottom() + 8.0), nome, style::texto());
        let y = base.bottom() + 25.0;
        let glifo = if tem {
            icone::CERTO
        } else if jogo.na_conta {
            icone::PESSOA
        } else if achado.sabe {
            icone::LUPA
        } else {
            icone::PASTA
        };
        style::pintar_icone(&pintor, pos2(lugar.left() + 6.5, y + 7.5), glifo, 13.0, style::cor_fraca());
        let nota = style::cortado(ui, nota, FontId::proportional(12.0), style::cor_fraca(), lugar.width() - 18.0);
        pintor.galley(pos2(lugar.left() + 18.0, y), nota, style::cor_fraca());
        resposta.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&jogo.nome).clicked()
    }

    /// Altura que as capas podem ocupar em uma janela sem ela sair da tela.
    pub fn altura_para_capas(tela: Vec2) -> f32 {
        (tela.y - 300.0).clamp(200.0, 505.0)
    }
}
