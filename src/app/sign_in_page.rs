//! A tela de entrada: ligar a conta da nuvem ou continuar como convidado, só neste computador.

use eframe::egui::{Align, Layout, Margin, Rect, RichText, Ui, UiBuilder, Vec2, pos2, vec2};
use saveplus_core::config::Config;
use saveplus_core::t;
use saveplus_core::translations::{self, Idioma};

use crate::app::{Acao, App};
use crate::style::{self, SOBRE_ARTE, SOBRE_ARTE_SUAVE, Tom, icone, pilula};
use crate::glass::Vidro;

/// Os serviços de entrada que o app conhece, com o código da nuvem e o nome, na ordem em que aparecem.
pub const SERVICOS: [(&str, &str); 4] =
    [("discord", "Discord"), ("google", "Google"), ("steam", "Steam"), ("github", "GitHub")];

/// Largura do painel e margem dentro dele.
const LARGURA: f32 = 344.0;
const MARGEM: f32 = 22.0;
/// Altura dos botões de entrar e espaço entre eles.
const BOTAO: f32 = 44.0;
const VAO: f32 = 8.0;

impl App {
    /// A pessoa ainda não escolheu entre a conta e o uso só neste computador.
    pub fn na_entrada(&self) -> bool {
        self.nuvem.is_some() && self.config.nuvem.is_none() && !self.config.convidado
    }

    pub fn desenhar_entrada(&mut self, ui: &mut Ui) {
        self.desenhar_parede(ui);
        let tela = ui.max_rect();
        let coluna = |largura: f32, topo: f32, base: f32| {
            let meio = tela.center().x;
            let area = Rect::from_min_max(pos2(meio - largura / 2.0, topo), pos2(meio + largura / 2.0, base));
            UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Center))
        };
        // O nome, o painel e os idiomas formam um grupo no meio da tela.
        let botoes = self.servicos_aceitos().len() as f32;
        let grupo = 230.0 + botoes * (BOTAO + VAO);
        let marca = pos2(tela.center().x, tela.top() + 34.0 + ((tela.height() - grupo) / 2.0).max(0.0));
        self.desenhar_marca_da_entrada(ui, marca);
        let painel = ui.scope_builder(coluna(LARGURA, marca.y + 46.0, tela.bottom()), |ui| {
            Vidro::entrada(26.0).caixa(ui, Margin::same(MARGEM as i8), |ui| {
                ui.set_width(LARGURA - 2.0 * MARGEM);
                ui.vertical_centered(|ui| {
                    if !self.mostrar_codigo(ui) {
                        style::texto_firme(ui, t!("Seus saves, em qualquer computador."), 14.0, SOBRE_ARTE);
                        ui.add_space(8.0);
                        ui.spacing_mut().item_spacing.y = VAO;
                        self.botoes_de_servico(ui, vec2(LARGURA - 2.0 * MARGEM, BOTAO));
                    }
                    // Também vale no passo do código, para quem desistir da conta.
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(8.0);
                    if style::texto_clicavel(ui, t!("Continuar como convidado"), true).clicked() {
                        self.acoes.push(Acao::SerConvidado);
                    }
                    let nota = t!("Sem conta, seus saves ficam só neste {0}.", style::APARELHO);
                    style::texto_firme(ui, &nota, 12.0, SOBRE_ARTE_SUAVE);
                });
            });
        });
        ui.scope_builder(coluna(420.0, painel.response.rect.bottom() + 10.0, tela.bottom()), |ui| {
            self.escolher_idioma(ui);
        });
    }

    fn servicos_aceitos(&self) -> Vec<(&'static str, &'static str)> {
        let aceitos = |lista: &[String]| -> Vec<_> {
            SERVICOS.into_iter().filter(|(codigo, _)| lista.iter().any(|s| s == codigo)).collect()
        };
        let agora = aceitos(&self.config.entradas);
        // Sem nenhum conhecido, ficam os do começo.
        if agora.is_empty() { aceitos(&Config::default().entradas) } else { agora }
    }

    /// O código que a pessoa confere no navegador, se houver uma entrada em andamento.
    fn mostrar_codigo(&mut self, ui: &mut Ui) -> bool {
        let Some((codigo, endereco)) = self.nuvem.as_ref().and_then(|n| n.codigo.clone()) else { return false };
        ui.label(t!("Entre pelo navegador e confirme que o código lá é igual a este:"));
        ui.add_space(16.0);
        ui.label(RichText::new(codigo).size(42.0).family(style::forte()));
        ui.add_space(16.0);
        if pilula(ui, &self.mov, "", t!("Abrir de novo"), Tom::Suave, true).clicked() {
            self.acoes.push(Acao::AbrirSite(endereco));
        }
        if pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Discreto, true).clicked() {
            self.acoes.push(Acao::DesistirDaNuvem);
        }
        true
    }

    /// Um botão para cada serviço que a nuvem aceita agora.
    fn botoes_de_servico(&mut self, ui: &mut Ui, tamanho: Vec2) {
        let entrando = self.nuvem.as_ref().and_then(|n| n.entrando());
        for (codigo, nome) in self.servicos_aceitos() {
            // O escolhido continua legível enquanto o navegador abre. Só os outros se apagam.
            let escolhido = entrando == Some(codigo);
            let texto = if escolhido { t!("Abrindo o navegador").to_string() } else { t!("Entrar com {0}", nome) };
            let aceso = escolhido || entrando.is_none();
            let logo = icone::logo(nome).unwrap_or_default();
            let botao = style::botao_de_servico(ui, &self.mov, logo, &texto, aceso, tamanho);
            if botao.clicked() && entrando.is_none() {
                self.acoes.push(Acao::EntrarNaNuvem(codigo));
            }
        }
    }

    fn escolher_idioma(&mut self, ui: &mut Ui) {
        // Os nomes têm larguras diferentes, então o começo da fila é medido para ela ficar no meio.
        let larguras = Idioma::TODOS.map(|i| style::largura_clicavel(ui, i.nome(), i == translations::atual()));
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - larguras.iter().sum::<f32>()) / 2.0);
            for idioma in Idioma::TODOS {
                if style::texto_clicavel(ui, idioma.nome(), idioma == translations::atual()).clicked() {
                    self.acoes.push(Acao::Falar(Some(idioma)));
                }
            }
        });
    }
}
