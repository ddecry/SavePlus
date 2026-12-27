//! Página da biblioteca: destaque no topo e a grade de cards.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Mesh, Painter, Pos2, Rect, RichText,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, emath::easing, lerp, pos2, vec2,
};
use saveplus_core::database::chave;
use saveplus_core::library::Jogo;
use saveplus_core::covers::Tipo;
use saveplus_core::config::{self, Ordem};
use saveplus_core::t;

use crate::app::{Acao, App, Escolha, Filtro, Imagem, Janela, Pagina};
use crate::title_bar;
use crate::style::{self, SOBRE_ARTE, SOBRE_ARTE_SUAVE, Tom, icone, pilula};
use crate::menus::{self, Opcao};
use crate::motion::{Movimento, RAPIDO};
use crate::glass::cartao;

const LARGURA_CARD: f32 = 160.0;
const ESPACO: f32 = 20.0;
const RODAPE: f32 = 52.0;

/// Os controles da linha dos filtros, com as medidas de `menus::seletor`, para a linha toda parecer um conjunto só.
/// O escolhido tem o fundo cheio.
fn pilula_de_filtro(ui: &mut Ui, mov: &Movimento, nome: &str, quantos: Option<usize>, atual: bool) -> egui::Response {
    const MARGEM: f32 = 14.0;
    const VAO: f32 = 7.0;
    let escrever =
        |ui: &Ui, dito: String| ui.painter().layout_no_wrap(dito, FontId::proportional(13.0), Color32::PLACEHOLDER);
    let letras = escrever(ui, nome.to_string());
    let conta = quantos.map(|n| escrever(ui, n.to_string()));
    let largura = letras.size().x + conta.as_ref().map_or(0.0, |c| VAO + c.size().x);
    let (area, resposta) = ui.allocate_exact_size(vec2(largura + 2.0 * MARGEM, 30.0), Sense::click());
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, nome));
    let t = mov.chave(ui.ctx(), resposta.id.with("atual"), atual, 0.2);
    let h = mov.chave(ui.ctx(), resposta.id.with("realce"), resposta.hovered(), RAPIDO);
    let pintor = ui.painter();
    style::pintar_pilula_vidro(pintor, area, 15.0, h);
    pintor.rect_filled(area, 15.0, style::aceso().gamma_multiply(t));
    if style::eh_claro() {
        // A pílula clara por baixo apaga metade do cinza, e o escolhido some no fundo.
        pintor.rect_filled(area, 15.0, style::aceso().gamma_multiply(t));
    }
    if resposta.has_focus() {
        pintor.rect_stroke(area, 15.0, Stroke::new(2.0, style::texto()), StrokeKind::Outside);
    }
    let y = area.center().y - letras.size().y / 2.0;
    let x = area.left() + MARGEM;
    if let Some(conta) = conta {
        let cor = style::mistura(style::cor_fraca(), style::claro(), t);
        pintor.galley(pos2(x + letras.size().x + VAO, y), conta, cor);
    }
    pintor.galley(pos2(x, y), letras, style::texto());
    resposta.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Campo em forma de pílula translúcida leve, com a lupa.
pub fn campo_de_busca(ui: &mut Ui, texto: &mut String, dica: &'static str) {
    let largura = ui.available_width().clamp(140.0, 240.0);
    // Um nome fixo: ao buscar, a página muda em volta do campo e ele perderia o teclado.
    let id = egui::Id::unique(dica);
    let pintor = ui.painter().clone();
    let fundo = pintor.add(Shape::Noop);
    let borda = pintor.add(Shape::Noop);
    let campo = Frame::new().inner_margin(Margin::symmetric(14, 0)).show(ui, |ui| {
        ui.set_width(largura - 28.0);
        ui.set_height(38.0);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.label(style::icone_texto(icone::LUPA, 17.0, style::cor_fraca()));
            ui.add(
                egui::TextEdit::singleline(texto)
                    .id(id)
                    .hint_text(dica)
                    .frame(Frame::NONE)
                    .margin(Margin::ZERO)
                    .min_size(vec2(0.0, 38.0))
                    .align(Align2::LEFT_CENTER)
                    .desired_width(f32::INFINITY),
            );
        });
    });
    let focado = ui.memory(|m| m.has_focus(id));
    let p = style::paleta();
    let h = f32::from(focado);
    let (cor_fundo, cor_borda) = if p.modo_claro {
        let [r, g, b, _] = p.vidro_painel.to_array();
        (
            style::mistura(Color32::from_rgba_unmultiplied(r, g, b, 118), Color32::from_rgba_unmultiplied(r, g, b, 178), h),
            style::mistura(p.linha, Color32::from_rgba_unmultiplied(20, 24, 34, 62), h),
        )
    } else {
        (style::mistura(p.campo, p.realce, h), style::mistura(p.linha, Color32::from_white_alpha(52), h))
    };
    let area = campo.response.rect;
    pintor.set(fundo, Shape::rect_filled(area, 19.0, cor_fundo));
    pintor.set(borda, Shape::rect_stroke(area, 19.0, Stroke::new(1.0, cor_borda), StrokeKind::Inside));
    // A lupa e as pontas também fazem parte do campo.
    if campo.response.contains_pointer() {
        ui.set_cursor_icon(egui::CursorIcon::Text);
        if ui.input(|i| i.pointer.primary_clicked()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
}

/// No card cabe pouco: a situação vai em uma ou duas palavras, e o resto aparece com o mouse.
fn curta(jogo: &Jogo, glifo: &str) -> Option<&'static str> {
    if jogo.dispensa() && jogo.com_a_loja.is_some() && glifo != icone::JOGANDO {
        return Some(t!("Nuvem da loja"));
    }
    match glifo {
        icone::CERTO => Some(t!("Backup em dia")),
        icone::FAZER_BACKUP => Some(t!("Enviando")),
        icone::PESSOA => Some(t!("Save na conta")),
        icone::SEM_SAVE => Some(t!("Sem save")),
        icone::RELOGIO => Some(t!("Sem backup")),
        icone::ALERTA if jogo.falha.is_none() => Some(t!("Save alterado")),
        _ => None,
    }
}

impl App {
    /// Cor, ícone e texto de como está a cópia deste jogo.
    pub fn situacao(&self, jogo: &Jogo) -> (Color32, &'static str, String) {
        if self.em_jogo.contains(&jogo.chave) {
            return (style::destaque(), icone::JOGANDO, t!("Jogando agora").into());
        }
        if self.nuvem.as_ref().is_some_and(|n| n.subindo.as_ref() == Some(&jogo.nome)) {
            return (style::destaque(), icone::FAZER_BACKUP, t!("Enviando para a nuvem").into());
        }
        if jogo.suspeita().is_some() || jogo.sumiu() {
            return (style::vermelho(), icone::ALERTA, t!("Save corrompido?").into());
        }
        if let Some(loja) = jogo.com_a_loja.filter(|_| jogo.dispensa()) {
            return (style::cor_fraca(), icone::logo(loja).unwrap_or(icone::NUVEM), t!("Na nuvem da {0}", loja));
        }
        if jogo.dispensa() {
            return (style::cor_fraca(), icone::PESSOA, t!("Progresso na conta").into());
        }
        if jogo.falha.as_ref().is_some_and(|f| f.permissao || !jogo.saves.is_empty()) {
            return (style::vermelho(), icone::ALERTA, t!("O backup falhou").into());
        }
        if jogo.pausado {
            return (style::cor_fraca(), icone::PAUSA, t!("Backup pausado").into());
        }
        match (jogo.copias.first(), jogo.saves.is_empty()) {
            (Some(_), false) if jogo.mudou() => (style::texto(), icone::ALERTA, t!("Mudou desde o último backup").into()),
            (Some(c), _) => (style::texto(), icone::CERTO, t!("Salvo {0}", style::ha_quanto_tempo(c.quando))),
            (None, false) => (style::texto(), icone::RELOGIO, t!("Ainda sem backup").into()),
            (None, true) => (style::cor_fraca(), icone::SEM_SAVE, t!("Save não encontrado").into()),
        }
    }

    pub fn desenhar_biblioteca(&mut self, ui: &mut Ui) {
        egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            style::sem_grupo(ui);
            let entrada = self.mov.chegada(ui.ctx(), self.pagina_desde, 0.0, 0.3);
            ui.multiply_opacity(entrada);
            let alvo = chave(self.busca.trim());
            self.teclas_da_selecao(ui);
            egui::ScrollArea::vertical().id_salt("biblioteca").auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(26.0_f32.max(title_bar::ALTURA + 12.0));
                style::miolo(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                    self.desenhar_boas_vindas(ui);
                    self.desenhar_cabecalho(ui);
                    self.desenhar_filtros(ui);
                    ui.add_space(12.0);
                    let achou = |j: &Jogo| j.chave.contains(&alvo) || chave(&j.apelido).contains(&alvo);
                    let mut visiveis: Vec<usize> = (0..self.jogos.len())
                        .filter(|&i| self.filtro.aceita(&self.jogos[i]))
                        .filter(|&i| alvo.is_empty() || achou(&self.jogos[i]))
                        .collect();
                    // A lista já vem por nome, e a ordenação mantém essa ordem nos empates.
                    match self.config.ordem {
                        Ordem::Nome => {}
                        Ordem::Recentes => visiveis.sort_by_key(|&i| {
                            let j = &self.jogos[i];
                            std::cmp::Reverse(j.jogado_em.max(j.mexido))
                        }),
                        Ordem::MaisJogados => visiveis.sort_by_key(|&i| std::cmp::Reverse(self.jogos[i].jogado)),
                        Ordem::Maior => visiveis.sort_by_key(|&i| {
                            let j = &self.jogos[i];
                            let tamanho = j.tamanho.max(j.copias.first().map_or(0, |c| c.tamanho));
                            std::cmp::Reverse(tamanho)
                        }),
                    }
                    self.a_vista.clear();
                    if visiveis.is_empty() {
                        self.desenhar_vazio(ui);
                    } else {
                        self.desenhar_grupos(ui, &visiveis);
                    }
                    if !alvo.is_empty() {
                        self.desenhar_sugestoes(ui);
                    }
                    // Espaço para a barra da seleção não cobrir os últimos.
                    ui.add_space(if self.selecao.is_empty() { 28.0 } else { 100.0 });
                });
            });
        });
    }

    fn desenhar_cabecalho(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t!("Biblioteca")).size(22.0).family(style::de_titulo()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let da = self.ocupado.is_none()
                    && self.jogos.iter().any(|j| !j.saves.is_empty() || j.tem_registro_aqui);
                if pilula(ui, &self.mov, icone::FAZER_BACKUP, t!("Backup de todos"), Tom::Suave, da).clicked() {
                    self.acoes.push(Acao::Janela(Janela::GuardarTodos));
                }
                if pilula(ui, &self.mov, icone::MAIS, t!("Adicionar jogo"), Tom::Suave, true).clicked() {
                    self.acoes.push(Acao::Janela(Janela::Adicionar { texto: String::new(), focar: true }));
                }
                campo_de_busca(ui, &mut self.busca, t!("Buscar na biblioteca"));
                if std::mem::take(&mut self.focar_busca) {
                    ui.memory_mut(|m| m.request_focus(egui::Id::unique(t!("Buscar na biblioteca"))));
                }
            });
        });
    }

    /// As separações da biblioteca em uma linha e, no fim dela, a ordem.
    fn desenhar_filtros(&mut self, ui: &mut Ui) {
        if self.jogos.is_empty() {
            return;
        }
        let mov = self.mov;
        let ordem_atual = self.config.ordem;
        let em_lista = self.config.em_lista;
        let mut filtro_novo = None;
        let mut ordem_nova = None;
        let mut trocar_lista = false;
        egui::Sides::new().shrink_left().show(
            ui,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for filtro in Filtro::TODOS {
                        let n = self.jogos.iter().filter(|j| filtro.aceita(j)).count();
                        if matches!(filtro, Filtro::Favoritos | Filtro::NaLoja | Filtro::Emuladores | Filtro::Pausados)
                            && n == 0
                            && self.filtro != filtro
                        {
                            continue;
                        }
                        if self.opcao_de_filtro(ui, filtro.nome(), n, self.filtro == filtro) {
                            filtro_novo = Some(filtro);
                        }
                    }
                });
            },
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let ordens = [Ordem::Nome, Ordem::Recentes, Ordem::MaisJogados, Ordem::Maior];
                    let nomes = [t!("De A a Z"), t!("Jogados recentemente"), t!("Mais jogados"), t!("Maior save")]
                        .map(Opcao::nova);
                    let atual = ordens.iter().position(|o| *o == ordem_atual);
                    if let Some(i) = menus::seletor(ui, &mov, t!("Ordem"), atual, &nomes) {
                        ordem_nova = Some(ordens[i]);
                    }
                    let rotulo_visao = if em_lista { t!("Grade") } else { t!("Lista") };
                    if pilula_de_filtro(ui, &mov, rotulo_visao, None, false).clicked() {
                        trocar_lista = true;
                    }
                });
            },
        );
        if let Some(f) = filtro_novo {
            self.acoes.push(Acao::Filtrar(f));
        }
        if let Some(o) = ordem_nova {
            self.acoes.push(Acao::Ordenar(o));
        }
        if trocar_lista {
            self.acoes.push(Acao::ModoLista(!em_lista));
        }
    }

    fn opcao_de_filtro(&self, ui: &mut Ui, nome: &str, quantos: usize, atual: bool) -> bool {
        let resposta = pilula_de_filtro(ui, &self.mov, nome, Some(quantos), atual);
        resposta.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, atual, format!("{nome}, {quantos}"))
        });
        resposta.clicked()
    }

    pub fn janela_das_sugestoes(&self) -> Janela {
        Janela::Sugestoes(self.sugestoes.iter().map(|s| (s.clone(), true)).collect())
    }

    fn desenhar_boas_vindas(&mut self, ui: &mut Ui) {
        if self.config.destino_confirmado {
            return;
        }
        cartao(ui, |ui| {
            ui.label(style::titulo(t!("Onde seus backups vão ficar?")));
            ui.label(style::fraco(t!(
                "Em uma pasta na nuvem, eles ficam a salvo mesmo se este {0} quebrar.",
                style::APARELHO
            )));
            self.escolher_destino(ui);
        });
        ui.add_space(18.0);
    }

    /// Primeiro os jogos instalados, depois os que só deixaram o save neste computador.
    fn desenhar_grupos(&mut self, ui: &mut Ui, visiveis: &[usize]) {
        let (instalados, outros): (Vec<usize>, Vec<usize>) =
            visiveis.iter().partition(|&&i| self.jogos[i].loja.is_some());
        if instalados.is_empty() || outros.is_empty() {
            self.desenhar_grade(ui, visiveis, true);
            return;
        }
        let titulo = |ui: &mut Ui, nome: &str, quantos: usize, nota: &str| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(nome).size(16.0).family(style::forte()));
                ui.label(style::fraco(quantos.to_string()));
            });
            if !nota.is_empty() {
                ui.label(style::fraco(nota));
            }
            ui.add_space(6.0);
        };
        titulo(ui, t!("Instalados"), instalados.len(), "");
        self.desenhar_grade(ui, &instalados, false);
        ui.add_space(22.0);
        let nota = t!("Não encontrei a instalação, mas faço backup do save do mesmo jeito.");
        titulo(ui, t!("Não instalados"), outros.len(), nota);
        self.desenhar_grade(ui, &outros, true);
    }

    /// Ao buscar na biblioteca, mostra também jogos que ainda não estão nela.
    fn desenhar_sugestoes(&mut self, ui: &mut Ui) {
        let busca = self.busca.trim().to_string();
        // Uma fila só, para não competir com os jogos que a pessoa já tem.
        let colunas = ((ui.available_width() / 130.0) as usize).max(4);
        if self.procurar_para_adicionar(&busca, colunas, true).is_empty() {
            return;
        }
        ui.add_space(26.0);
        ui.label(style::titulo(t!("Adicionar à biblioteca")));
        ui.add_space(8.0);
        let mut acoes = Vec::new();
        self.desenhar_mini_capas(ui, colunas, &mut acoes);
        self.acoes.append(&mut acoes);
    }

    fn desenhar_grade(&mut self, ui: &mut Ui, visiveis: &[usize], por_ultimo: bool) {
        if self.config.em_lista {
            self.desenhar_lista(ui, visiveis);
            return;
        }
        let largura = ui.available_width();
        let colunas = (((largura + ESPACO) / (LARGURA_CARD + ESPACO)).floor() as usize).max(1);
        let card = (largura - ESPACO * (colunas - 1) as f32) / colunas as f32;
        let tamanho = vec2(card, card * 1.5 + RODAPE);
        let com_adicionar =
            por_ultimo && self.filtro == Filtro::Todos && self.busca.trim().is_empty();
        let total = visiveis.len() + usize::from(com_adicionar);
        let linhas = total.div_ceil(colunas);
        let altura = linhas as f32 * (tamanho.y + ESPACO) - ESPACO;
        let (area, _) = ui.allocate_exact_size(vec2(largura, altura), Sense::hover());
        self.a_vista.extend(visiveis.iter().map(|&i| self.jogos[i].chave.clone()));
        // Só os cards na tela contam para o atraso da entrada, senão os de baixo demorariam.
        let mut na_tela = 0;
        for n in 0..total {
            let canto =
                area.min + vec2((n % colunas) as f32 * (card + ESPACO), (n / colunas) as f32 * (tamanho.y + ESPACO));
            let lugar = Rect::from_min_size(canto, tamanho);
            if !ui.is_rect_visible(lugar) {
                continue;
            }
            let atraso = 0.014 * (na_tela as f32).min(8.0);
            na_tela += 1;
            let t = self.mov.chegada(ui.ctx(), self.grade_desde, atraso, 0.24);
            let lugar = lugar.translate(vec2(0.0, (1.0 - t) * 12.0));
            match visiveis.get(n) {
                Some(&i) => self.desenhar_card(ui, i, lugar, t),
                None => self.desenhar_card_adicionar(ui, lugar, t),
            }
        }
    }

    /// Modo lista compacta da Biblioteca: mini capa, título, origem/emulador, tamanho e status em uma linha.
    fn desenhar_lista(&mut self, ui: &mut Ui, visiveis: &[usize]) {
        self.a_vista.extend(visiveis.iter().map(|&i| self.jogos[i].chave.clone()));
        ui.spacing_mut().item_spacing.y = 4.0;
        for &i in visiveis {
            let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
            // Só as linhas na tela carregam capa, para uma biblioteca grande não encher a memória.
            if !ui.is_rect_visible(area) {
                continue;
            }
            self.pedir_imagem(i, Tipo::Capa);
            let jogo = self.jogos[i].clone();
            let marcado = self.selecao.contains(&jogo.chave);
            let menu = egui::Popup::context_menu(&resp);
            let h = self.mov.chave(ui.ctx(), resp.id, resp.hovered() || menu.is_open(), RAPIDO);
            let pintor = ui.painter();
            let fundo = if marcado {
                style::aceso()
            } else {
                style::mistura(style::campo(), style::realce(), h)
            };
            pintor.rect_filled(area, 12.0, fundo);
            if marcado {
                pintor.rect_stroke(area, 12.0, Stroke::new(1.5, style::destaque()), StrokeKind::Inside);
            }

            let capa = Rect::from_min_size(pos2(area.left() + 8.0, area.top() + 5.0), vec2(28.0, 42.0));
            self.pintar_capa(pintor, capa, &jogo, 5);

            let (cor_sit, glifo, sit_txt) = self.situacao(&jogo);
            let cor_sit = if cor_sit == style::vermelho() { style::texto() } else { cor_sit };
            let tam = jogo.tamanho.max(jogo.copias.first().map_or(0, |c| c.tamanho));
            let tam_txt = if tam > 0 { style::tamanho(tam) } else { "—".into() };
            let tam_g = pintor.layout_no_wrap(tam_txt, FontId::proportional(12.5), style::cor_fraca());
            let sit_g = style::cortado(ui, &sit_txt, FontId::proportional(13.0), cor_sit, 220.0);

            let dir_tam = area.right() - 14.0;
            let x_tam = dir_tam - tam_g.size().x;
            let x_sit = (x_tam - 22.0 - sit_g.size().x).max(capa.right() + 180.0);

            let max_tit = (x_sit - 28.0 - (capa.right() + 14.0)).max(80.0);
            let tit_g = style::cortado(ui, jogo.titulo(), FontId::new(14.0, style::forte()), style::texto(), max_tit);
            let origem = jogo.emulador.or(jogo.loja).unwrap_or("");
            let sub_y = area.center().y + 8.0;
            if origem.is_empty() {
                pintor.galley(pos2(capa.right() + 14.0, area.center().y - tit_g.size().y / 2.0), tit_g, style::texto());
            } else {
                pintor.galley(pos2(capa.right() + 14.0, area.top() + 9.0), tit_g, style::texto());
                let sub_g = style::cortado(ui, origem, FontId::proportional(12.0), style::cor_fraca(), max_tit);
                pintor.galley(pos2(capa.right() + 14.0, sub_y - sub_g.size().y / 2.0), sub_g, style::cor_fraca());
            }

            if jogo.favorito {
                style::pintar_icone(
                    pintor,
                    pos2(x_sit - 34.0, area.center().y),
                    icone::ESTRELA_CHEIA,
                    14.0,
                    Color32::from_rgb(245, 198, 72),
                );
            }
            style::pintar_icone(pintor, pos2(x_sit - 12.0, area.center().y), glifo, 15.0, cor_sit);
            pintor.galley(pos2(x_sit, area.center().y - sit_g.size().y / 2.0), sit_g, cor_sit);
            pintor.galley(pos2(x_tam, area.center().y - tam_g.size().y / 2.0), tam_g, style::cor_fraca());

            let mut acoes = Vec::new();
            let varios = marcado && self.selecao.len() > 1;
            let mut selecionar = false;
            menus::abrir(menu, self.mov, 240.0, |menu| {
                if varios {
                    self.menu_de_varios(menu, &mut acoes);
                } else {
                    selecionar = self.menu_do_jogo(menu, &jogo, !marcado, &mut acoes);
                }
            });
            self.acoes.append(&mut acoes);

            let clicou = resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            let teclas = ui.input(|i| i.modifiers);
            if clicou && teclas.shift && self.ancora.is_some() {
                self.marcar_ate(&jogo.chave);
            } else if selecionar || clicou && (teclas.command || teclas.shift || !self.selecao.is_empty()) {
                self.marcar(&jogo.chave);
            } else if clicou {
                self.acoes.push(Acao::AbrirJogo(jogo.chave, Some(capa)));
            }
        }
    }

    fn desenhar_vazio(&mut self, ui: &mut Ui) {
        ui.add_space(70.0);
        ui.vertical_centered(|ui| {
            let cabeca = |ui: &mut Ui, glifo, titulo: &str, nota: &str| {
                ui.label(style::icone_texto(glifo, 44.0, style::cor_fraca()));
                ui.label(style::titulo(titulo));
                ui.label(style::fraco(nota));
                ui.add_space(8.0);
            };
            let busca = self.busca.trim().to_string();
            if self.procurando && self.jogos.is_empty() {
                cabeca(ui, icone::LUPA, t!("Procurando seus jogos"), t!("Isso leva alguns segundos."));
            } else if self.jogos.is_empty() {
                cabeca(
                    ui,
                    icone::BIBLIOTECA,
                    &t!("Nenhum jogo encontrado neste {0}", style::APARELHO),
                    t!("Adicione um pelo nome ou mostre onde ficam seus jogos."),
                );
                if pilula(ui, &self.mov, icone::MAIS, t!("Adicionar jogo"), Tom::Principal, true).clicked() {
                    self.acoes.push(Acao::Janela(Janela::Adicionar { texto: String::new(), focar: true }));
                }
                if pilula(ui, &self.mov, icone::PASTA, t!("Escolher pasta de jogos"), Tom::Suave, true).clicked() {
                    self.acoes.push(Acao::Escolher(Escolha::PastaDeJogos));
                }
            } else if busca.is_empty() {
                cabeca(
                    ui,
                    self.filtro.icone(),
                    t!("Nenhum jogo aqui"),
                    t!("Nenhum jogo da sua biblioteca está assim agora."),
                );
            } else {
                cabeca(ui, icone::LUPA, t!("Nenhum jogo com esse nome"), t!("Você pode adicionar à sua biblioteca."));
                if pilula(ui, &self.mov, icone::MAIS, &t!("Adicionar \"{0}\"", busca), Tom::Principal, true).clicked() {
                    self.acoes.push(Acao::Janela(Janela::Adicionar { texto: busca, focar: true }));
                }
            }
        });
    }

    fn desenhar_card(&mut self, ui: &mut Ui, indice: usize, lugar: Rect, entrada: f32) {
        self.pedir_imagem(indice, Tipo::Capa);
        let jogo = &self.jogos[indice];
        let id = ui.scope_id().with(("card", &jogo.chave));
        let resposta = ui.interact(lugar, id, Sense::click());
        let marcado = self.selecao.contains(&jogo.chave);
        let marcando = !self.selecao.is_empty();
        resposta.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, marcado, jogo.titulo()));
        let menu = egui::Popup::context_menu(&resposta);
        let em_cima = resposta.contains_pointer() && self.vazio_de_janelas() && !egui::Popup::is_any_open(ui.ctx());
        let h = self.mov.chave(ui.ctx(), id, em_cima || menu.is_open(), 0.2);
        let mut pintor = ui.painter().clone();
        pintor.multiply_opacity(entrada);

        let base = Rect::from_min_size(lugar.min, vec2(lugar.width(), lugar.height() - RODAPE));
        // Uma cópia que acabou de dar certo faz o card dar um pulinho.
        let festa =
            self.festas.get(&jogo.chave).map(|&d| self.mov.progresso(ui.ctx(), d, 0.0, 1.6)).filter(|f| *f < 1.0);
        let pulo = festa.map_or(0.0, |f| (std::f32::consts::PI * (f * 4.0).min(1.0)).sin() * 5.0);
        let capa = base.translate(vec2(0.0, -6.0 * h)).expand(3.0 * h + pulo);
        self.pintar_capa(&pintor, capa, jogo, 14);
        if let Some(loja) = jogo.com_a_loja.filter(|_| jogo.demonstra()) {
            // Só para mostrar: apagado, com a logo de quem guarda o save. Com o mouse em cima, a capa volta.
            pintor.rect_filled(capa, 14.0, Color32::from_black_alpha(lerp(150.0..=30.0, h) as u8));
            let selo = capa.right_top() + vec2(-22.0, 22.0);
            pintor.circle_filled(selo, 13.0, Color32::from_black_alpha(190));
            style::pintar_icone(&pintor, selo, icone::logo(loja).unwrap_or(icone::NUVEM), 15.0, SOBRE_ARTE);
        } else if jogo.pausado {
            pintor.rect_filled(capa, 14.0, Color32::from_black_alpha(130));
            let selo = capa.right_top() + vec2(-22.0, 22.0);
            pintor.circle_filled(selo, 13.0, Color32::from_black_alpha(170));
            style::pintar_icone(&pintor, selo, icone::PAUSA, 14.0, SOBRE_ARTE);
        } else if jogo.favorito {
            let selo = capa.right_top() + vec2(-20.0, 20.0);
            pintor.circle_filled(selo, 12.0, Color32::from_black_alpha(165));
            style::pintar_icone(&pintor, selo, icone::ESTRELA_CHEIA, 13.0, Color32::from_rgb(245, 198, 72));
        }
        if h > 0.0 && h < 1.0 && resposta.hovered() {
            pintar_brilho(&pintor, capa, h);
        }
        let m = self.mov.chave(ui.ctx(), id.with("marcado"), marcado, 0.16);
        let contorno = if marcado {
            Stroke::new(3.0, style::destaque())
        } else if resposta.has_focus() {
            Stroke::new(2.5, style::destaque())
        } else {
            Stroke::new(1.0 + h, style::mistura(style::brilho(28), style::brilho(150), h))
        };
        pintor.rect_stroke(capa, CornerRadius::same(14), contorno, StrokeKind::Outside);

        if h > 0.0 && festa.is_none() {
            self.pintar_detalhes(ui, &pintor, capa, jogo, h);
        }
        if let Some(f) = festa {
            let some = 1.0 - ((f - 0.75) / 0.25).clamp(0.0, 1.0);
            let mut p = pintor.clone();
            p.multiply_opacity(some);
            p.rect_filled(capa, 14.0, Color32::from_black_alpha(130));
            let raio = 30.0 * easing::back_out((f * 4.0).min(1.0));
            p.circle_filled(capa.center(), raio, SOBRE_ARTE);
            p.text(
                capa.center(),
                Align2::CENTER_CENTER,
                icone::CHECK,
                FontId::new(raio.max(1.0) * 1.1, style::icones()),
                Color32::from_rgb(10, 10, 10),
            );
        }

        let nome = style::cortado(ui, jogo.titulo(), FontId::new(14.0, style::forte()), style::texto(), lugar.width());
        pintor.galley(pos2(lugar.left(), base.bottom() + 11.0), nome, style::texto());
        // O aviso em vermelho fica só nas Configurações e na página do jogo.
        let (cor, glifo, texto) = self.situacao(jogo);
        let cor = if cor == style::vermelho() { style::texto() } else { cor };
        let explicada = explicar(jogo, glifo, &texto);
        let texto = curta(jogo, glifo).map_or(texto, String::from);
        let y = base.bottom() + 32.0;
        pintor.text(pos2(lugar.left(), y), Align2::LEFT_TOP, glifo, FontId::new(15.0, style::icones()), cor);
        let horas = style::tempo_de_jogo(jogo.jogado).unwrap_or_default();
        let horas = pintor.layout_no_wrap(horas, FontId::proportional(13.0), style::cor_fraca());
        let largura = lugar.width() - 20.0 - if horas.is_empty() { 0.0 } else { horas.size().x + 8.0 };
        pintor.galley(pos2(lugar.right() - horas.size().x, y), horas, style::cor_fraca());
        let texto = style::cortado(ui, &texto, FontId::proportional(13.0), style::cor_fraca(), largura);
        let fim = lugar.left() + 20.0 + texto.size().x;
        pintor.galley(pos2(lugar.left() + 20.0, y), texto, style::cor_fraca());
        let linha = y - 3.0..=y + 19.0;
        dica(ui, Rect::from_x_y_ranges(lugar.left()..=fim, linha.clone()), ("situação", &jogo.chave), &explicada);
        if jogo.jogado.is_some_and(|t| t > 0) {
            let horas = Rect::from_x_y_ranges(fim.max(lugar.right() - 60.0)..=lugar.right(), linha);
            dica(ui, horas, ("horas", &jogo.chave), t!("Tempo jogado"));
        }
        if jogo.demonstra() || jogo.pausado {
            let selo = Rect::from_center_size(capa.right_top() + vec2(-22.0, 22.0), Vec2::splat(28.0));
            dica(ui, selo, ("selo", &jogo.chave), &explicada);
        }

        // A marca aparece com o mouse em cima e fica à vista enquanto há jogos marcados.
        let mut marcou = false;
        let v = if marcando { 1.0 } else { h };
        if v > 0.0 && festa.is_none() {
            let centro = capa.left_top() + vec2(22.0, 22.0);
            let toque = Rect::from_center_size(centro, Vec2::splat(36.0));
            let marca = ui.interact(toque, id.with("marca"), Sense::click());
            let dito = t!("Selecionar {0}", jogo.titulo());
            marca.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, marcado, dito.as_str()));
            let b = self.mov.chave(ui.ctx(), marca.id, marca.hovered() || marca.has_focus(), RAPIDO);
            let mut p = pintor.clone();
            p.multiply_opacity(v);
            // Uma caixa de marcar, com o visto apagado, para não parecer uma mancha na capa.
            let caixa = Rect::from_center_size(centro, Vec2::splat(22.0));
            p.rect_filled(caixa, 7.0, style::mistura(Color32::from_black_alpha(190), SOBRE_ARTE, m));
            p.rect_stroke(caixa, 7.0, Stroke::new(1.5, style::mistura(SOBRE_ARTE_SUAVE, SOBRE_ARTE, b.max(m))), StrokeKind::Inside);
            let visto = style::mistura(Color32::from_white_alpha(70 + (b * 130.0) as u8), Color32::from_rgb(10, 10, 10), m);
            style::pintar_icone(&p, centro, icone::CHECK, 14.0, visto);
            marcou = marca.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(dito).clicked();
        }
        let mut acoes = Vec::new();
        let jogo = jogo.clone();
        let varios = marcado && self.selecao.len() > 1;
        let mut selecionar = false;
        menus::abrir(menu, self.mov, 240.0, |menu| {
            if varios {
                self.menu_de_varios(menu, &mut acoes);
            } else {
                selecionar = self.menu_do_jogo(menu, &jogo, !marcado, &mut acoes);
            }
        });
        self.acoes.append(&mut acoes);
        let clicou = resposta.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        let teclas = ui.input(|i| i.modifiers);
        if clicou && teclas.shift && self.ancora.is_some() {
            self.marcar_ate(&jogo.chave);
        } else if marcou || selecionar || clicou && (teclas.command || teclas.shift || marcando) {
            self.marcar(&jogo.chave);
        } else if clicou {
            self.acoes.push(Acao::AbrirJogo(jogo.chave, Some(capa)));
        }
    }

    /// Com o mouse em cima, a capa conta o que não cabe embaixo dela.
    fn pintar_detalhes(&self, ui: &Ui, pintor: &Painter, capa: Rect, jogo: &Jogo, h: f32) {
        // Quem usa uma pasta do Google Drive ou parecida tem a cópia lá, mas só o programa dela sabe quando chegou.
        let da_pasta = config::nuvem_da_pasta(&self.config.destino).filter(|_| !jogo.copias.is_empty());
        let nuvem = match da_pasta {
            Some(nome) => {
                let glifo = icone::logo(nome).unwrap_or(icone::NA_NUVEM);
                Some((glifo, nome.to_string(), t!("Os backups ficam na sua pasta do {0}", nome)))
            }
            None => self.na_nuvem_desde(jogo).map(|q| {
                (icone::NA_NUVEM, style::ha_quanto_tempo(q), t!("Último envio para a nuvem do SavePlus").into())
            }),
        };
        let linhas: [Option<(&str, String, String)>; 3] = [
            jogo.jogado_em
                .map(|q| (icone::JOGANDO, style::ha_quanto_tempo(q), t!("Última vez que você jogou").into())),
            jogo.copias.first().map(|c| {
                (icone::APARELHO, style::ha_quanto_tempo(c.quando), t!("Último backup neste {0}", style::APARELHO))
            }),
            nuvem,
        ];
        let linhas: Vec<_> = linhas.into_iter().flatten().collect();
        if linhas.is_empty() {
            return;
        }
        let mut p = pintor.with_clip_rect(capa.intersect(pintor.clip_rect()));
        p.multiply_opacity(h);
        let altura = 20.0 * linhas.len() as f32 + 14.0;
        let folha = capa.with_min_y(capa.bottom() - altura - 40.0);
        let (nada, escuro) = (Color32::TRANSPARENT, Color32::from_black_alpha(225));
        let meio = folha.with_max_y(folha.top() + 40.0);
        p.add(style::degrade(meio, [nada, nada, escuro, escuro]));
        let canto = CornerRadius { sw: 14, se: 14, ..CornerRadius::ZERO };
        p.rect_filled(folha.with_min_y(meio.bottom()), canto, escuro);
        for (n, (glifo, quando, dito)) in linhas.into_iter().enumerate() {
            let meio = capa.bottom() - altura + 12.0 + 20.0 * n as f32 + (1.0 - h) * 8.0;
            style::pintar_icone(&p, pos2(capa.left() + 20.0, meio), glifo, 17.0, SOBRE_ARTE_SUAVE);
            let mut texto = egui::text::LayoutJob::simple_singleline(quando, FontId::proportional(13.0), SOBRE_ARTE);
            texto.wrap = egui::text::TextWrapping::truncate_at_width(capa.width() - 66.0);
            let texto = p.layout_job(texto);
            let x = capa.left() + 34.0;
            let linha = Rect::from_x_y_ranges(capa.left() + 8.0..=x + texto.size().x + 6.0, meio - 10.0..=meio + 10.0);
            p.galley(pos2(x, meio - texto.size().y / 2.0), texto, SOBRE_ARTE);
            dica(ui, linha, ("detalhe", &jogo.chave, n), &dito);
        }
    }

    fn desenhar_card_adicionar(&mut self, ui: &mut Ui, lugar: Rect, entrada: f32) {
        let area = Rect::from_min_size(lugar.min, vec2(lugar.width(), lugar.height() - RODAPE)).shrink(1.0);
        let resposta = ui.interact(area, ui.scope_id().with("card-adicionar"), Sense::click());
        resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Adicionar jogo")));
        let h = self.mov.chave(ui.ctx(), resposta.id, resposta.hovered() || resposta.has_focus(), 0.2);
        let mut pintor = ui.painter().clone();
        pintor.multiply_opacity(entrada);
        let cor = style::mistura(style::realce(), style::texto(), h);
        pintor.rect_filled(area, 14.0, style::brilho((h * 12.0) as u8));
        pintor.extend(Shape::dashed_line(&contorno_arredondado(area, 14.0), Stroke::new(1.5, cor), 7.0, 6.0));
        let centro = area.center();
        pintor.text(
            centro - vec2(0.0, 14.0),
            Align2::CENTER_CENTER,
            icone::MAIS,
            FontId::new(28.0 + h * 4.0, style::icones()),
            style::mistura(style::cor_fraca(), style::texto(), h),
        );
        pintor.text(
            centro + vec2(0.0, 18.0),
            Align2::CENTER_CENTER,
            t!("Adicionar jogo"),
            FontId::proportional(13.5),
            style::texto(),
        );
        if resposta.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.acoes.push(Acao::Janela(Janela::Adicionar { texto: String::new(), focar: true }));
        }
    }

    /// Mostra a capa do jogo ou, sem ela, uma capa feita com o nome.
    pub fn pintar_capa(&self, pintor: &Painter, area: Rect, jogo: &Jogo, canto: u8) {
        let canto = CornerRadius::same(canto);
        let mut visivel = 0.0;
        let imagem = self.imagens.get(&(jogo.chave.clone(), Tipo::Capa));
        if let Some(Imagem::Pronta { desde, .. }) = imagem {
            visivel = self.mov.chegada(pintor.ctx(), *desde, 0.0, 0.35);
        }
        // Enquanto a imagem não chega, um espaço liso. A capa feita com o nome é só para quem não tem imagem.
        if matches!(imagem, Some(Imagem::Nenhuma)) {
            pintar_capa_com_nome(pintor, area, jogo, canto);
        } else if visivel < 1.0 {
            pintor.rect_filled(area, canto, style::campo());
        }
        if let Some(Imagem::Pronta { textura, .. }) = imagem {
            let uv = style::cobrir(textura.resolution_vec2(), area.size(), 1.0);
            let cor = Color32::WHITE.gamma_multiply(visivel);
            pintor.add(egui::epaint::RectShape::filled(area, canto, cor).with_texture(textura.id(), uv));
        }
    }

    /// Imagem larga atrás dos textos: a do jogo ou a capa desfocada. Some aos poucos embaixo.
    pub fn pintar_fundo(&self, pintor: &Painter, area: Rect, jogo: &Jogo, opacidade: f32, zoom: f32) {
        let pronta = |tipo| match self.imagens.get(&(jogo.chave.clone(), tipo)) {
            Some(Imagem::Pronta { textura, desfocada, desde }) => {
                Some((if tipo == Tipo::Capa { desfocada.as_ref()? } else { textura }, *desde))
            }
            _ => None,
        };
        for tipo in [Tipo::Capa, Tipo::Fundo] {
            let Some((textura, desde)) = pronta(tipo) else { continue };
            let t = self.mov.chegada(pintor.ctx(), desde, 0.0, 0.5) * opacidade;
            let uv = style::cobrir(textura.resolution_vec2(), area.size(), zoom);
            let mut malha = Mesh::with_texture(textura.id());
            // Faixas com opacidade que cai em curva: uma reta deixaria uma emenda visível.
            const FAIXAS: u32 = 12;
            for n in 0..=FAIXAS {
                let y = n as f32 / FAIXAS as f32;
                let some = ((y - 0.35) / 0.65).clamp(0.0, 1.0);
                let cor = Color32::WHITE.gamma_multiply(t * (1.0 - some * some * (3.0 - 2.0 * some)));
                for x in [0.0, 1.0] {
                    malha.vertices.push(egui::epaint::Vertex {
                        pos: area.lerp_inside(vec2(x, y)),
                        uv: uv.lerp_inside(vec2(x, y)),
                        color: cor,
                    });
                }
                if n > 0 {
                    let i = n * 2;
                    malha.add_triangle(i - 2, i - 1, i);
                    malha.add_triangle(i - 1, i, i + 1);
                }
            }
            pintor.add(Shape::mesh(malha));
        }
    }

    /// Desenha a logo oficial transparente em PNG do jogo (se já carregada) ou o título em texto.
    pub fn desenhar_titulo_ou_logo(&self, ui: &mut Ui, jogo: &Jogo, max_w: f32, max_h: f32) {
        if let Some(Imagem::Pronta { textura, desde, .. }) = self.imagens.get(&(jogo.chave.clone(), Tipo::Logo)) {
            let t_logo = self.mov.chegada(ui.ctx(), *desde, 0.0, 0.32);
            let res = textura.resolution_vec2();
            let escala = (max_w / res.x.max(1.0)).min(max_h / res.y.max(1.0)).min(1.0);
            let tam = res * escala;
            let (rect_logo, _) = ui.allocate_exact_size(tam, Sense::hover());
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let pintor = ui.painter();
            pintor.add(
                egui::epaint::RectShape::filled(
                    rect_logo.translate(vec2(0.0, 2.5)),
                    CornerRadius::ZERO,
                    Color32::BLACK.gamma_multiply(0.36 * t_logo),
                )
                .with_texture(textura.id(), uv),
            );
            pintor.add(
                egui::epaint::RectShape::filled(rect_logo, CornerRadius::ZERO, Color32::WHITE.gamma_multiply(t_logo))
                    .with_texture(textura.id(), uv),
            );
            return;
        }
        const LETRA: f32 = 32.0;
        let fonte = FontId::new(LETRA, style::de_titulo());
        let mut nome = egui::text::LayoutJob::simple(jogo.titulo().to_string(), fonte, SOBRE_ARTE, ui.available_width());
        nome.wrap.max_rows = 2;
        // A fonte guarda um vão em cima das maiúsculas. Sem ele, a letra encosta no topo.
        ui.add_space(-0.24 * LETRA);
        ui.label(nome);
    }

    /// Cor atrás de toda a janela: a capa do jogo em foco, muito desfocada, trocando devagar.
    pub fn pintar_ambiente(&mut self, ui: &Ui) {
        let foco = match &self.pagina {
            Pagina::Inicio | Pagina::Biblioteca => {
                self.destaque.atual.clone().or_else(|| self.jogos.first().map(|j| j.chave.clone()))
            }
            Pagina::Jogo(chave) => Some(chave.clone()),
            Pagina::Ajustes => None,
        };
        // Enquanto a imagem nova não chega, fica a anterior.
        if let Some(chave) = foco.filter(|c| self.ambiente.jogo.as_ref() != Some(c))
            && let Some(Imagem::Pronta { desfocada: Some(nova), .. }) = self.imagens.get(&(chave.clone(), Tipo::Capa))
        {
            self.ambiente.anterior = self.ambiente.atual.replace(nova.clone());
            self.ambiente.jogo = Some(chave);
            self.ambiente.desde = self.mov.agora;
        }
        let area = ui.max_rect();
        let pintor = ui.painter();
        let fundo = style::fundo();
        pintor.rect_filled(area, 0.0, fundo);
        let t = self.mov.progresso(ui.ctx(), self.ambiente.desde, 0.0, 0.8);
        for (textura, t) in [(&self.ambiente.anterior, 1.0), (&self.ambiente.atual, t)] {
            let Some(textura) = textura else { continue };
            let mut malha = Mesh::with_texture(textura.id());
            let uv = style::cobrir(textura.resolution_vec2(), area.size(), 1.0);
            malha.add_rect_with_uv(area, uv, Color32::WHITE.gamma_multiply(t));
            pintor.add(Shape::mesh(malha));
        }
        let op = if style::eh_claro() { 0.62 } else { 0.86 };
        pintor.rect_filled(area, 0.0, fundo.gamma_multiply(op));
    }
}

/// Ação em cima de uma capa: escura e fosca, com um fio claro para não sumir nas capas escuras.
/// Conta o que um símbolo quer dizer quando o mouse para nele. O clique continua valendo para o que está embaixo.
fn dica(ui: &Ui, area: Rect, id: impl egui::AsIdSalt, dito: &str) {
    ui.interact(area, ui.scope_id().with(id), Sense::hover()).on_hover_text(dito);
}

/// O que a situação de um jogo quer dizer, com mais palavras do que cabem no card.
fn explicar(jogo: &Jogo, glifo: &str, texto: &str) -> String {
    if jogo.demonstra() && glifo != icone::JOGANDO {
        let loja = jogo.com_a_loja.unwrap_or_default();
        return t!("O save já fica na nuvem da {0}. O backup daqui só liga se você quiser.", loja);
    }
    match glifo {
        icone::CERTO => return format!("{texto}. {}", t!("O save não mudou desde o último backup.")),
        icone::PESSOA => t!("Este jogo guarda o progresso na sua conta, e não no computador."),
        icone::PAUSA => t!("O backup automático deste jogo está pausado."),
        icone::SEM_SAVE => t!("O app não achou o save deste jogo. Clique no jogo para escolher a pasta."),
        icone::RELOGIO => t!("O save foi achado, mas ainda não tem backup."),
        _ => texto,
    }
    .to_string()
}

/// Escurece a arte de borda a borda, com mais força à esquerda, onde ficam os textos.
pub fn sombrear(pintor: &Painter, area: Rect) {
    let direita = area.right();
    // Mais forte na altura do nome e dos botões, e sem emenda com a página embaixo.
    let mut antes = (area.top(), 0.0);
    for (altura, forca) in [(0.2, 0.7), (0.4, 0.88), (0.84, 0.88), (1.0, 0.0)] {
        let y = lerp(area.top()..=area.bottom(), altura);
        let faixa = Rect::from_min_max(pos2(area.left(), antes.0), pos2(direita, y));
        let base = Color32::from_rgb(10, 10, 10);
        let [cima, baixo] = [antes.1, forca].map(|f| base.gamma_multiply(f));
        let [cima_direita, baixo_direita] = [antes.1, forca].map(|f| base.gamma_multiply(f * 0.4));
        pintor.add(style::degrade(faixa, [cima, cima_direita, baixo, baixo_direita]));
        antes = (y, forca);
    }
}

/// Sombra discreta em volta do que flutua sobre a página, como menus e janelas. Textos, ícones e capas não têm sombra:
/// sobre uma arte clara, quem escurece é a própria arte.
pub fn sombra_com_raio(area: Rect, raio: u8, desfoque: u8, forca: u8) -> Shape {
    let (deslocamento, a) = if style::eh_claro() {
        (3, forca / 3)
    } else {
        (4, ((f32::from(forca)) * 0.75) as u8)
    };
    let s = egui::Shadow { offset: [0, deslocamento], blur: desfoque, spread: 0, color: Color32::from_black_alpha(a) };
    s.as_shape(area, CornerRadius::same(raio)).into()
}

/// Faixa de luz que atravessa a capa quando o mouse entra.
fn pintar_brilho(pintor: &Painter, area: Rect, t: f32) {
    let pintor = pintor.with_clip_rect(area.shrink(1.0).intersect(pintor.clip_rect()));
    let largura = area.width() * 0.55;
    let x = lerp(area.left() - largura * 2.0..=area.right() + largura, t);
    let tombo = area.height() * 0.3;
    let luz = Color32::from_white_alpha((46.0 * (std::f32::consts::PI * t).sin()) as u8);
    let mut malha = Mesh::default();
    for (dx, cor) in [(0.0, Color32::TRANSPARENT), (largura / 2.0, luz), (largura, Color32::TRANSPARENT)] {
        malha.colored_vertex(pos2(x + dx + tombo, area.top()), cor);
        malha.colored_vertex(pos2(x + dx, area.bottom()), cor);
    }
    for i in [0, 2] {
        malha.add_triangle(i, i + 1, i + 2);
        malha.add_triangle(i + 1, i + 2, i + 3);
    }
    pintor.add(Shape::mesh(malha));
}

fn contorno_arredondado(area: Rect, raio: f32) -> Vec<Pos2> {
    let cantos = [
        (area.right_top() + vec2(-raio, raio), -90.0_f32),
        (area.right_bottom() + vec2(-raio, -raio), 0.0),
        (area.left_bottom() + vec2(raio, -raio), 90.0),
        (area.left_top() + vec2(raio, raio), 180.0),
    ];
    let mut pontos: Vec<Pos2> = cantos
        .into_iter()
        .flat_map(|(centro, inicio)| {
            (0..=6).map(move |n| centro + Vec2::angled((inicio + n as f32 * 15.0).to_radians()) * raio)
        })
        .collect();
    pontos.push(pontos[0]);
    pontos
}

fn tom_do_jogo(jogo: &Jogo) -> Color32 {
    const TONS: [u8; 5] = [26, 30, 34, 38, 42];
    let soma = jogo.chave.bytes().fold(0x811c_9dc5_u32, |s, b| (s ^ u32::from(b)).wrapping_mul(0x0100_0193));
    Color32::from_gray(TONS[(soma >> 8) as usize % TONS.len()])
}

fn pintar_capa_com_nome(pintor: &Painter, area: Rect, jogo: &Jogo, canto: CornerRadius) {
    let tom = tom_do_jogo(jogo);
    pintor.rect_filled(area, canto, tom);
    let dentro = pintor.with_clip_rect(area.intersect(pintor.clip_rect()));
    // A primeira letra, enorme e apagada, faz as vezes da arte da capa.
    if let Some(inicial) = jogo.nome.chars().find(|c| c.is_alphanumeric()) {
        dentro.text(
            pos2(area.right() - area.width() * 0.06, area.top() + area.height() * 0.36),
            Align2::RIGHT_CENTER,
            inicial.to_uppercase(),
            FontId::new((area.width() * 0.95).round(), style::forte()),
            Color32::from_white_alpha(20),
        );
    }
    let margem = area.width() * 0.08;
    let letra = (area.width() * 0.115).max(7.0);
    let fonte = FontId::new(letra, style::forte());
    let mut texto = egui::text::LayoutJob::simple(jogo.nome.clone(), fonte, SOBRE_ARTE, area.width() * 0.84);
    texto.wrap.max_rows = 4;
    let texto = dentro.layout_job(texto);
    // Um filete claro separa a arte do nome, como em uma lombada. Nomes longos empurram os dois para cima.
    let y = (area.top() + area.height() * 0.64).min(area.bottom() - margem * 2.5 - texto.size().y);
    let x = area.left() + margem;
    dentro
        .line_segment([pos2(x, y), pos2(x + area.width() * 0.16, y)], Stroke::new(1.5, Color32::from_white_alpha(120)));
    dentro.galley(pos2(x, y + margem), texto, SOBRE_ARTE);
}
