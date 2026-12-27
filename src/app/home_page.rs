//! Página inicial estilo PlayStation 5: papel de parede dos jogos passando em tela cheia
//! com bolinhas indicadoras, título grande limpo e um único cartão amplo de vidro fosco na base
//! dividido em três áreas (atividade semanal, mais jogados e biblioteca).

use std::collections::HashSet;
use std::time::Duration;

use chrono::{Datelike, Days, Local, NaiveDate, Weekday};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Painter, Rect, RichText, Sense, Stroke, Ui,
    UiBuilder, lerp, pos2, vec2,
};
use saveplus_core::library::Jogo;
use saveplus_core::covers::Tipo;
use saveplus_core::t;
use saveplus_core::translations;

use crate::app::{Acao, App, Filtro, Imagem, Janela, Pagina};
use crate::title_bar;
use crate::library_page::sombra_com_raio;
use crate::style::{self, DIREITA, ESQUERDA, SOBRE_ARTE, Tom, icone, pilula};
use crate::motion::{MEDIO, RAPIDO};
use crate::glass::Vidro;

const TROCA_VITRINE: f64 = 7.5;

struct DiaDaSemana {
    data: NaiveDate,
    backups: usize,
    jogos: usize,
}

impl DiaDaSemana {
    fn atividade(&self) -> usize {
        self.backups.max(self.jogos)
    }
}

fn sigla_do_dia(dia: Weekday, hoje: bool) -> &'static str {
    if hoje {
        return t!("Hoje");
    }
    match dia {
        Weekday::Mon => t!("Seg"),
        Weekday::Tue => t!("Ter"),
        Weekday::Wed => t!("Qua"),
        Weekday::Thu => t!("Qui"),
        Weekday::Fri => t!("Sex"),
        Weekday::Sat => t!("Sáb"),
        Weekday::Sun => t!("Dom"),
    }
}

/// Escurece o próprio papel de parede, de borda a borda: a arte fica limpa no alto e à direita, e os textos claros da
/// esquerda e da base se leem em qualquer cor, sem nenhuma mancha atrás deles. Vale igual nos dois temas.
fn veu_ps5(pintor: &Painter, tela: Rect) {
    let meio_x = lerp(tela.left()..=tela.right(), 0.56);
    let esquerda = Rect::from_min_max(tela.min, pos2(meio_x, tela.bottom()));
    let escuro = Color32::from_rgb(10, 10, 10);
    let c_esq = escuro.gamma_multiply(0.58);
    pintor.add(style::degrade(
        esquerda,
        [c_esq.gamma_multiply(0.25), Color32::TRANSPARENT, c_esq, Color32::TRANSPARENT],
    ));

    let mut antes = (lerp(tela.top()..=tela.bottom(), 0.26), 0.0);
    for (altura, forca) in [(0.4, 0.12), (0.54, 0.36), (0.66, 0.52), (1.0, 0.62)] {
        let y = lerp(tela.top()..=tela.bottom(), altura);
        let faixa = Rect::from_min_max(pos2(tela.left(), antes.0), pos2(tela.right(), y));
        let [cima, baixo] = [antes.1, forca].map(|f| escuro.gamma_multiply(f));
        pintor.add(style::degrade(faixa, [cima, cima, baixo, baixo]));
        antes = (y, forca);
    }
}

impl App {
    /// Pinta a arte do jogo preenchendo a tela toda, sem cortes horizontais.
    fn pintar_papel_de_parede(&self, pintor: &Painter, tela: Rect, jogo: &Jogo, opacidade: f32, zoom: f32) {
        let pronta = |tipo| match self.imagens.get(&(jogo.chave.clone(), tipo)) {
            Some(Imagem::Pronta { textura, desfocada, desde }) => {
                Some((if tipo == Tipo::Capa { desfocada.as_ref()? } else { textura }, *desde))
            }
            _ => None,
        };
        for tipo in [Tipo::Capa, Tipo::Fundo] {
            let Some((textura, desde)) = pronta(tipo) else { continue };
            let t = self.mov.chegada(pintor.ctx(), desde, 0.0, 0.5) * opacidade;
            let uv = style::cobrir(textura.resolution_vec2(), tela.size(), zoom);
            let cor = Color32::WHITE.gamma_multiply(t);
            pintor.add(egui::epaint::RectShape::filled(tela, CornerRadius::ZERO, cor).with_texture(textura.id(), uv));
        }
    }

    pub fn desenhar_inicio(&mut self, ui: &mut Ui) {
        egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            style::sem_grupo(ui);
            let tela = ui.max_rect();
            let ctx = ui.ctx().clone();
            let entrada = self.mov.chegada(&ctx, self.pagina_desde, 0.0, 0.35);

            // Jogos identificados no app (com save, backup ou tempo jogado), priorizando os que têm arte larga nítida.
            let mut vitrine: Vec<usize> = (0..self.jogos.len())
                .filter(|&i| {
                    let j = &self.jogos[i];
                    !j.saves.is_empty() || !j.copias.is_empty() || j.jogado.is_some()
                })
                .collect();
            if vitrine.is_empty() {
                vitrine = (0..self.jogos.len()).collect();
            }
            vitrine.sort_by_key(|&i| {
                let j = &self.jogos[i];
                let tem_arte_larga = j.steam.is_some() || j.capa_da_steam.is_some();
                let ultimo = j.jogado_em.max(j.mexido).max(j.copias.first().map(|c| c.quando));
                (!j.favorito, !tem_arte_larga, std::cmp::Reverse(ultimo), std::cmp::Reverse(j.jogado))
            });
            vitrine.truncate(8);

            if vitrine.is_empty() {
                ui.multiply_opacity(entrada);
                ui.add_space(32.0_f32.max(title_bar::ALTURA + 16.0));
                style::miolo(ui, |ui| self.desenhar_inicio_vazio(ui));
                return;
            }

            let atual =
                vitrine.iter().position(|&i| Some(&self.jogos[i].chave) == self.destaque.atual.as_ref()).unwrap_or(0);
            let indice = vitrine[atual];
            self.destaque.atual.get_or_insert_with(|| self.jogos[indice].chave.clone());
            self.pedir_imagem(indice, Tipo::Capa);
            self.pedir_imagem(indice, Tipo::Fundo);
            self.pedir_imagem(indice, Tipo::Logo);

            let jogo = self.jogos[indice].clone();
            let t = self.mov.chegada(&ctx, self.destaque.desde, 0.0, 0.85);

            // 1) Papel de parede em tela cheia (sem card de jogo por cima e sem corte seco).
            let pintor = ui.painter();
            if let Some(anterior) = self.destaque.anterior.as_ref().and_then(|c| self.jogo(c)).filter(|_| t < 1.0) {
                self.pintar_papel_de_parede(pintor, tela, anterior, 1.0, 1.0);
            }
            self.pintar_papel_de_parede(pintor, tela, &jogo, t, lerp(1.06..=1.0, t));
            veu_ps5(pintor, tela);

            ui.multiply_opacity(entrada);

            // 2) Selo discreto do perfil no topo direito (com menu animado colado embaixo).
            let topo_y = tela.top() + 16.0_f32.max(title_bar::ALTURA + 6.0);
            let menu_ativo = self.desenhar_perfil_ps5(ui, tela, topo_y);

            // 3) Cartão único e mais alto de vidro fosco na base, dividido em 3 seções com divisórias sutis.
            let alt_painel = (tela.height() * 0.28).clamp(198.0, 232.0);
            let margem_base = 26.0;
            let topo_painel = (tela.bottom() - margem_base - alt_painel).max(topo_y + 180.0);
            let area_painel = Rect::from_min_max(
                pos2(tela.left() + ESQUERDA, topo_painel),
                pos2(tela.right() - DIREITA, topo_painel + alt_painel),
            );

            // 4) Área aberta do papel de parede + título grande ancorado logo acima do cartão de vidro.
            let area_vitrine = Rect::from_min_max(
                pos2(tela.left() + ESQUERDA, topo_y + 44.0),
                pos2(tela.right() - DIREITA, topo_painel - 22.0),
            );
            let (em_cima_vitrine, em_cima_pontos) =
                self.desenhar_titulo_e_bolinhas(ui, area_vitrine, &vitrine, atual, &jogo, menu_ativo);

            // 5) Painel único de vidro fosco com as 3 áreas separadas.
            self.desenhar_painel_unico_de_vidro(ui, area_painel, entrada);

            // Troca automática das imagens de fundo (pausa no modo jogo, sem foco ou sobre as bolinhas).
            if em_cima_pontos || !self.alguem_olhando() || self.leve() {
                self.destaque.espera = self.mov.agora;
            } else if !em_cima_vitrine && self.mov.ligado && vitrine.len() > 1 && self.vazio_de_janelas() {
                let falta = TROCA_VITRINE - (self.mov.agora - self.destaque.espera);
                if falta <= 0.0 {
                    let proximo = vitrine[(atual + 1) % vitrine.len()];
                    self.trocar_vitrine_inicio(proximo);
                } else {
                    let antes = falta - 2.0;
                    if antes <= 0.0 {
                        let proximo = vitrine[(atual + 1) % vitrine.len()];
                        self.pedir_imagem(proximo, Tipo::Fundo);
                        self.pedir_imagem(proximo, Tipo::Capa);
                        self.pedir_imagem(proximo, Tipo::Logo);
                    }
                    let espera = if antes > 0.0 { antes } else { falta };
                    ctx.request_repaint_after(Duration::from_secs_f64(espera));
                }
            }
        });
    }

    fn desenhar_inicio_vazio(&mut self, ui: &mut Ui) {
        let largura = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(largura, 140.0), Sense::hover());
        Vidro::liquido(24.0).pintar(ui.painter(), area);
        let dentro = area.shrink2(vec2(28.0, 24.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(dentro).layout(Layout::top_down(Align::Min)));
        child.label(style::titulo(t!("Nenhum jogo encontrado neste {0}", style::APARELHO)));
        child.label(style::fraco(t!("Adicione um pelo nome ou mostre onde ficam seus jogos.")));
        child.add_space(8.0);
        if pilula(&mut child, &self.mov, icone::BIBLIOTECA, t!("Abrir biblioteca"), Tom::Principal, true).clicked() {
            self.acoes.push(Acao::Ir(Pagina::Biblioteca));
        }
    }

    /// Card único do perfil no canto superior direito que expande suavemente para baixo na mesma largura.
    /// Devolve `true` se o menu estava ou ficou aberto neste quadro.
    fn desenhar_perfil_ps5(&mut self, ui: &mut Ui, tela: Rect, topo_y: f32) -> bool {
        let estava_aberto = self.menu_perfil_inicio;
        let ctx = ui.ctx().clone();
        if self.menu_perfil_inicio && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.menu_perfil_inicio = false;
        }

        let nome = self.nome_da_pessoa().to_string();
        let total_segundos: u64 = self.jogos.iter().filter_map(|j| j.jogado).sum();
        let sub = match style::tempo_de_jogo(Some(total_segundos)) {
            Some(h) => format!("{}, {h}", style::contar_jogos(self.jogos.len())),
            None => style::contar_jogos(self.jogos.len()),
        };

        let tem_pasta = self.config.destino.is_dir();
        let tem_saves =
            self.ocupado.is_none() && self.jogos.iter().any(|j| !j.saves.is_empty() || j.tem_registro_aqui);
        let com_nuvem = self.nuvem.is_some();
        let logado = self.config.nuvem.is_some();

        let mut itens: Vec<(&'static str, String, Acao)> = vec![
            (icone::AJUSTES, t!("Configurações").into(), Acao::Ir(Pagina::Ajustes)),
            (icone::BIBLIOTECA, t!("Biblioteca").into(), Acao::Ir(Pagina::Biblioteca)),
        ];
        if tem_pasta {
            let abrir = Acao::Abrir(self.config.destino.clone());
            itens.push((icone::PASTA_ABERTA, t!("Pasta dos backups").into(), abrir));
        }
        if tem_saves {
            itens.push((icone::FAZER_BACKUP, t!("Backup de todos").into(), Acao::Janela(Janela::GuardarTodos)));
        }
        let item_conta = if com_nuvem && !logado {
            Some((icone::ENTRAR, t!("Entrar na conta"), Acao::AbrirEntrada))
        } else if logado {
            Some((icone::SAIR, t!("Sair da conta"), Acao::SairDaNuvem))
        } else {
            None
        };

        let nome_g = ui.painter().layout_no_wrap(nome.clone(), FontId::new(13.5, style::forte()), style::texto());
        let sub_g = ui.painter().layout_no_wrap(sub.clone(), FontId::proportional(11.5), style::claro());
        let larg_txt = nome_g.size().x.max(sub_g.size().x).min(210.0);
        let largura = (34.0 + 10.0 + larg_txt + 24.0).max(220.0);

        let altura_topo = 44.0;
        let altura_linha = 36.0;
        let altura_extra = if item_conta.is_some() { 10.0 + altura_linha } else { 0.0 };
        let altura_opcoes = 14.0 + itens.len() as f32 * altura_linha + altura_extra;

        let aberto = self.mov.chave(&ctx, egui::Id::unique("menu_perfil_inicio_anim"), self.menu_perfil_inicio, MEDIO);
        let altura_atual = lerp(altura_topo..=(altura_topo + altura_opcoes), aberto);
        let pos = pos2(tela.right() - DIREITA - largura, topo_y);
        let card = Rect::from_min_size(pos, vec2(largura, altura_atual));

        let mut clicou_cabecalho = false;
        let mut acao_escolhida: Option<Acao> = None;

        egui::Area::new(egui::Id::unique("card_perfil_inicio"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .movable(false)
            .constrain(false)
            .fade_in(false)
            .show(&ctx, |ui| {
                ui.set_clip_rect(card.expand(36.0));
                // Só aberto ele cobre a página e precisa se separar dela.
                let forca = if style::eh_claro() { 26.0 } else { 38.0 };
                ui.painter().add(sombra_com_raio(card, 20, 22, (forca * aberto) as u8));
                Vidro::liquido(20.0).pintar(ui.painter(), card);
                ui.interact(card, ui.scope_id().with("barreira_card_perfil"), style::BARREIRA);

                // Cabeçalho fixo do perfil (sempre os 44px do topo do mesmo card).
                let cabecalho = Rect::from_min_size(pos, vec2(largura, altura_topo));
                let resp = ui.interact(cabecalho, ui.scope_id().with("perfil_ps5"), Sense::click());
                let h = self.mov.chave(&ctx, resp.id, resp.hovered(), RAPIDO);
                if h > 0.01 {
                    let canto_topo = if aberto > 0.05 {
                        CornerRadius { nw: 20, ne: 20, sw: 0, se: 0 }
                    } else {
                        CornerRadius::same(20)
                    };
                    ui.painter().rect_filled(cabecalho, canto_topo, style::brilho((h * 18.0) as u8));
                }

                let foto = Rect::from_center_size(pos2(cabecalho.left() + 23.0, cabecalho.center().y), vec2(28.0, 28.0));
                self.pintar_foto(ui.painter(), foto);
                ui.painter().circle_stroke(foto.center(), 14.0, Stroke::new(1.0, style::brilho(85)));

                let x = foto.right() + 10.0;
                let max_cab = (largura - (x - cabecalho.left()) - 14.0).max(60.0);
                let nome_c = style::cortado(ui, &nome, FontId::new(13.5, style::forte()), style::texto(), max_cab);
                let sub_c = style::cortado(ui, &sub, FontId::proportional(11.5), style::claro(), max_cab);
                ui.painter().galley(pos2(x, cabecalho.top() + 7.0), nome_c, style::texto());
                ui.painter().galley(pos2(x, cabecalho.top() + 23.0), sub_c, style::claro());

                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    clicou_cabecalho = true;
                }

                // Opções reveladas dentro da própria extensão inferior do card (exatamente a mesma largura).
                if aberto > 0.01 {
                    let corpo = Rect::from_min_max(pos2(card.left(), cabecalho.bottom()), card.right_bottom());
                    let mut child = ui.new_child(
                        UiBuilder::new().max_rect(corpo.shrink2(vec2(8.0, 6.0))).layout(Layout::top_down(Align::Min)),
                    );
                    child.set_clip_rect(corpo.intersect(card));
                    child.multiply_opacity(aberto * aberto);
                    child.spacing_mut().item_spacing.y = 0.0;

                    ui.painter().line_segment(
                        [pos2(card.left() + 14.0, cabecalho.bottom()), pos2(card.right() - 14.0, cabecalho.bottom())],
                        Stroke::new(1.0, style::linha().gamma_multiply(aberto)),
                    );

                    for (idx, (glifo, titulo, acao)) in itens.into_iter().enumerate() {
                        if self.linha_menu_perfil(&mut child, idx, glifo, &titulo) {
                            acao_escolhida = Some(acao);
                        }
                    }
                    if let Some((glifo, titulo, acao)) = item_conta {
                        let (risco_area, _) =
                            child.allocate_exact_size(vec2(child.available_width(), 10.0), Sense::hover());
                        let y = risco_area.center().y;
                        child.painter().line_segment(
                            [pos2(risco_area.left() + 8.0, y), pos2(risco_area.right() - 8.0, y)],
                            Stroke::new(1.0, style::linha()),
                        );
                        if self.linha_menu_perfil(&mut child, 99, glifo, titulo) {
                            acao_escolhida = Some(acao);
                        }
                    }
                }
            });

        if clicou_cabecalho {
            self.menu_perfil_inicio = !self.menu_perfil_inicio;
        } else if let Some(acao) = acao_escolhida {
            self.menu_perfil_inicio = false;
            self.acoes.push(acao);
        } else if self.menu_perfil_inicio && ctx.input(|i| i.pointer.any_click()) {
            let fora = ctx.input(|i| i.pointer.interact_pos().is_some_and(|p| !card.contains(p)));
            if fora {
                self.menu_perfil_inicio = false;
            }
        }

        estava_aberto || self.menu_perfil_inicio
    }

    fn linha_menu_perfil(&self, ui: &mut Ui, idx: usize, glifo: &str, nome: &str) -> bool {
        let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
        let h = self.mov.chave(ui.ctx(), resp.id.with(("mp", idx)), resp.hovered(), RAPIDO);
        let pintor = ui.painter();
        if h > 0.01 {
            pintor.rect_filled(area, CornerRadius::same(11), style::brilho((h * 26.0) as u8));
        }
        let cor = style::mistura(style::claro(), style::texto(), h);
        style::pintar_icone(pintor, pos2(area.left() + 18.0, area.center().y), glifo, 17.0, cor);
        let max_w = area.width() - 44.0;
        let texto = style::cortado(ui, nome, FontId::proportional(13.5), cor, max_w.max(60.0));
        pintor.galley(pos2(area.left() + 36.0, area.center().y - texto.size().y / 2.0), texto, cor);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    /// Título grande e limpo sobre a arte + bolinhas animadas no canto inferior direito.
    /// Clicar na arte ou no título abre o jogo em foco; clicar nas bolinhas troca o jogo.
    fn desenhar_titulo_e_bolinhas(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        vitrine: &[usize],
        atual: usize,
        jogo: &Jogo,
        menu_ativo: bool,
    ) -> (bool, bool) {
        let ctx = ui.ctx().clone();
        let subida = self.mov.chegada(&ctx, self.destaque.desde, 0.05, 0.42);

        // Primeiro as bolinhas no canto inferior direito, para não disputar o clique com a arte.
        let mut em_cima_pontos = false;
        let mut trocar_para = None;
        if vitrine.len() > 1 {
            let mut x = area.right();
            let y = area.bottom() - 8.0;
            for (n, &i) in vitrine.iter().enumerate().rev() {
                let id = ui.scope_id().with(("ps5_bolinha", n));
                let aberto = self.mov.chave(&ctx, id, n == atual, MEDIO);
                let largura = lerp(8.0..=28.0, aberto);
                let ponto = Rect::from_min_max(pos2(x - largura, y - 4.0), pos2(x, y + 4.0));
                let toque = ui.interact(ponto.expand(6.0), id.with("toque"), Sense::click());
                toque.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, self.jogos[i].titulo()));
                em_cima_pontos |= toque.hovered();
                style::pintar_ponto(ui.painter(), ponto, aberto);
                let toque = toque.on_hover_text(self.jogos[i].titulo());
                if toque.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    trocar_para = Some(i);
                }
                x -= largura + 8.0;
            }
        }
        if let Some(novo) = trocar_para {
            self.pedir_imagem(novo, Tipo::Fundo);
            self.pedir_imagem(novo, Tipo::Logo);
            self.trocar_vitrine_inicio(novo);
        }

        // Área clicável do papel de parede e do título grande.
        let zona_clique = area.with_max_y(area.bottom() - 24.0);
        let resp = ui.interact(zona_clique, ui.scope_id().with(("ps5_abrir", &jogo.chave)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, jogo.titulo()));

        let mut meta = Vec::new();
        if let Some(horas) = style::tempo_de_jogo(jogo.jogado) {
            meta.push(horas);
        }
        if let Some(emu) = jogo.emulador {
            meta.push(emu.to_string());
        }
        let (_, glifo, sit_txt) = self.situacao(jogo);
        meta.push(sit_txt);

        let max_w = (area.width() * 0.72).max(300.0);
        let meta_g = style::cortado(ui, &meta.join("   "), FontId::proportional(15.0), SOBRE_ARTE, max_w - 24.0);
        let logo = match self.imagens.get(&(jogo.chave.clone(), Tipo::Logo)) {
            Some(Imagem::Pronta { textura, desde, .. }) => Some((textura.clone(), *desde)),
            _ => None,
        };

        let mut pintor = ui.painter().clone();
        pintor.multiply_opacity(subida);
        let y_meta;
        if let Some((textura, desde)) = logo {
            let t_logo = self.mov.chegada(&ctx, desde, 0.0, 0.35);
            let res = textura.resolution_vec2();
            let lim_w = (area.width() * 0.50).clamp(240.0, 440.0);
            let lim_h = (area.height() * 0.36).clamp(76.0, 134.0);
            let escala = (lim_w / res.x.max(1.0)).min(lim_h / res.y.max(1.0)).min(1.0);
            let tam = res * escala;
            let bloco_h = tam.y + 14.0 + meta_g.size().y;
            let y = area.bottom() - bloco_h - 4.0 + (1.0 - subida) * 14.0;
            let rect_logo = Rect::from_min_size(pos2(area.left(), y), tam);
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            pintor.add(
                egui::epaint::RectShape::filled(rect_logo, CornerRadius::ZERO, Color32::WHITE.gamma_multiply(t_logo))
                    .with_texture(textura.id(), uv),
            );
            y_meta = rect_logo.bottom() + 14.0;
        } else {
            let tit_g = style::cortado(ui, jogo.titulo(), FontId::new(48.0, style::de_titulo()), SOBRE_ARTE, max_w);
            let bloco_h = tit_g.size().y + 10.0 + meta_g.size().y;
            let y = area.bottom() - bloco_h - 4.0 + (1.0 - subida) * 14.0;
            pintor.galley(pos2(area.left(), y), tit_g.clone(), SOBRE_ARTE);
            y_meta = y + tit_g.size().y + 10.0;
        }
        let lugar = Rect::from_min_size(pos2(area.left(), y_meta), meta_g.size() + vec2(24.0, 0.0));
        style::pintar_icone(&pintor, pos2(area.left() + 8.0, lugar.center().y), glifo, 16.0, SOBRE_ARTE);
        pintor.galley(pos2(area.left() + 24.0, y_meta), meta_g, SOBRE_ARTE);

        let em_cima_vitrine = resp.hovered();
        if !menu_ativo && !em_cima_pontos && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.acoes.push(Acao::AbrirJogo(jogo.chave.clone(), None));
        }
        (em_cima_vitrine, em_cima_pontos)
    }

    fn trocar_vitrine_inicio(&mut self, indice: usize) {
        let nova = self.jogos[indice].chave.clone();
        let atual = self.destaque.atual.replace(nova);
        self.destaque.anterior = atual;
        self.destaque.desde = self.mov.agora;
        self.destaque.espera = self.mov.agora;
    }

    /// Um único painel amplo de vidro líquido colorido com 3 áreas separadas por divisórias finas.
    fn desenhar_painel_unico_de_vidro(&mut self, ui: &mut Ui, area: Rect, entrada: f32) {
        let pintor = ui.painter();
        Vidro::liquido(24.0).pintar(pintor, area);

        let dentro = area.shrink2(vec2(26.0, 22.0));
        let gap = 30.0;
        let w = ((dentro.width() - gap * 2.0) / 3.0).max(180.0);

        let r1 = Rect::from_min_size(dentro.min, vec2(w, dentro.height()));
        let r2 = Rect::from_min_size(pos2(r1.right() + gap, dentro.top()), vec2(w, dentro.height()));
        let r3 = Rect::from_min_size(pos2(r2.right() + gap, dentro.top()), vec2(dentro.right() - (r2.right() + gap), dentro.height()));

        for x in [r1.right() + gap / 2.0, r2.right() + gap / 2.0] {
            pintor.line_segment(
                [pos2(x, dentro.top() + 4.0), pos2(x, dentro.bottom() - 4.0)],
                Stroke::new(1.0, style::linha()),
            );
        }

        let mut u1 = ui.new_child(UiBuilder::new().max_rect(r1).layout(Layout::top_down(Align::Min)));
        self.desenhar_area_semana(&mut u1, entrada);

        let mut u2 = ui.new_child(UiBuilder::new().max_rect(r2).layout(Layout::top_down(Align::Min)));
        self.desenhar_area_mais_jogados(&mut u2, entrada);

        let mut u3 = ui.new_child(UiBuilder::new().max_rect(r3).layout(Layout::top_down(Align::Min)));
        self.desenhar_area_biblioteca(&mut u3, entrada);
    }

    /// Área 1: Atividade (gráfico de 7 dias ou 30 dias com alternância rápida).
    fn desenhar_area_semana(&mut self, ui: &mut Ui, entrada: f32) {
        let em_30d = self.config.periodo_30d;
        let total_dias: usize = if em_30d { 30 } else { 7 };
        let hoje = Local::now().date_naive();
        let datas: Vec<NaiveDate> =
            (0..total_dias as u64).rev().filter_map(|d| hoje.checked_sub_days(Days::new(d))).collect();

        // Passada única sobre jogos e backups: O(backups) em vez de O(30 * backups) por quadro.
        let mut backups_por_dia = vec![0usize; datas.len()];
        let mut ativos_por_dia: Vec<HashSet<&str>> = (0..datas.len()).map(|_| HashSet::new()).collect();
        let n = datas.len();
        let indice_data = |data: NaiveDate| -> Option<usize> {
            let atras = hoje.signed_duration_since(data).num_days();
            (0..n as i64).contains(&atras).then(|| n - 1 - atras as usize)
        };
        for jogo in &self.jogos {
            for c in jogo.todas_as_copias() {
                if let Some(idx) = indice_data(c.quando.date()) {
                    backups_por_dia[idx] += 1;
                    ativos_por_dia[idx].insert(&jogo.chave);
                }
            }
            for q in [jogo.jogado_em, jogo.mexido].into_iter().flatten() {
                if let Some(idx) = indice_data(q.date()) {
                    ativos_por_dia[idx].insert(&jogo.chave);
                }
            }
        }
        let dias: Vec<DiaDaSemana> = datas
            .into_iter()
            .enumerate()
            .map(|(i, data)| DiaDaSemana { data, backups: backups_por_dia[i], jogos: ativos_por_dia[i].len() })
            .collect();

        let mut trocar_periodo = None;
        ui.horizontal(|ui| {
            let titulo = if em_30d { t!("Atividade (30 dias)") } else { t!("Atividade na semana") };
            ui.label(RichText::new(titulo).size(15.0).family(style::de_titulo()).color(style::texto()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (rotulo, eh_30) in [("30d", true), ("7d", false)] {
                    let ativo = em_30d == eh_30;
                    let (area, resp) = ui.allocate_exact_size(vec2(32.0, 22.0), Sense::click());
                    let h = self.mov.chave(ui.ctx(), resp.id.with(rotulo), resp.hovered(), RAPIDO);
                    let fundo = if ativo { style::aceso() } else { style::campo().gamma_multiply(h) };
                    ui.painter().rect_filled(area, 11.0, fundo);
                    let cor = if ativo { style::texto() } else { style::mistura(style::cor_fraca(), style::texto(), h) };
                    ui.painter().text(
                        area.center(),
                        Align2::CENTER_CENTER,
                        rotulo,
                        FontId::proportional(11.5),
                        cor,
                    );
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !ativo {
                        trocar_periodo = Some(eh_30);
                    }
                }
            });
        });
        if let Some(p) = trocar_periodo {
            self.acoes.push(Acao::PeriodoInicio(p));
        }

        ui.add_space(10.0);
        let largura = ui.available_width();
        let altura = ui.available_height().clamp(96.0, 150.0);
        let (area, _) = ui.allocate_exact_size(vec2(largura, altura), Sense::hover());
        let pintor = ui.painter();
        let base_y = area.bottom() - 22.0;
        let topo_y = area.top() + 18.0;
        let max_altura = (base_y - topo_y).max(24.0);
        let pico = dias.iter().map(DiaDaSemana::atividade).max().unwrap_or(1).max(1) as f32;

        let meio_y = (topo_y + base_y) / 2.0;
        pintor.line_segment(
            [pos2(area.left(), meio_y), pos2(area.right(), meio_y)],
            Stroke::new(1.0, style::brilho(12)),
        );
        pintor.line_segment(
            [pos2(area.left(), base_y + 1.0), pos2(area.right(), base_y + 1.0)],
            Stroke::new(1.0, style::linha()),
        );

        let passo = largura / dias.len().max(1) as f32;
        let larg_barra = if em_30d { (passo * 0.65).clamp(3.0, 9.0) } else { (passo * 0.40).clamp(12.0, 26.0) };
        let raio_barra = if em_30d { 2 } else { 6 };

        for (i, dia) in dias.iter().enumerate() {
            let eh_hoje = dia.data == hoje;
            let cx = area.left() + passo * (i as f32 + 0.5);
            let col = Rect::from_min_max(
                pos2(area.left() + passo * i as f32, area.top()),
                pos2(area.left() + passo * (i + 1) as f32, area.bottom()),
            );
            let resp = ui.interact(col, ui.scope_id().with(("ps5_dia", em_30d, i)), Sense::hover());
            let h = self.mov.chave(ui.ctx(), resp.id, resp.hovered(), RAPIDO);

            let valor = dia.atividade();
            let alt = if valor == 0 { 4.0 } else { ((valor as f32 / pico) * max_altura).max(10.0) * entrada };
            let barra =
                Rect::from_min_max(pos2(cx - larg_barra / 2.0, base_y - alt), pos2(cx + larg_barra / 2.0, base_y));
            let cor_base = if valor == 0 {
                style::campo()
            } else if eh_hoje {
                style::destaque()
            } else {
                style::aceso()
            };
            pintor.rect_filled(barra, CornerRadius::same(raio_barra), style::mistura(cor_base, style::destaque(), h * 0.8));

            if !em_30d && valor > 0 {
                let cor_n = if eh_hoje || h > 0.2 { style::texto() } else { style::claro() };
                pintor.text(
                    pos2(cx, barra.top() - 9.0),
                    Align2::CENTER_CENTER,
                    valor.to_string(),
                    FontId::proportional(11.5),
                    cor_n,
                );
            }

            if !em_30d {
                let rotulo = sigla_do_dia(dia.data.weekday(), eh_hoje);
                let cor_dia = if eh_hoje { style::texto() } else { style::mistura(style::cor_fraca(), style::texto(), h) };
                let fonte = if eh_hoje { FontId::new(12.0, style::forte()) } else { FontId::proportional(12.0) };
                pintor.text(pos2(cx, area.bottom() - 9.0), Align2::CENTER_CENTER, rotulo, fonte, cor_dia);
            } else if i == 0 || i == dias.len() / 2 || eh_hoje {
                let rotulo = if eh_hoje { t!("Hoje").to_string() } else { dia.data.format("%d/%m").to_string() };
                let alinhamento = if i == 0 {
                    Align2::LEFT_CENTER
                } else if eh_hoje {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::CENTER_CENTER
                };
                let tx = if i == 0 { area.left() } else if eh_hoje { area.right() } else { cx };
                let cor_dia = if eh_hoje { style::texto() } else { style::cor_fraca() };
                pintor.text(pos2(tx, area.bottom() - 9.0), alinhamento, rotulo, FontId::proportional(11.5), cor_dia);
            }

            let dica = format!(
                "{}\n{}, {}",
                dia.data.format("%d/%m"),
                if dia.backups == 1 { t!("1 backup").into() } else { t!("{0} backups", dia.backups) },
                style::contar_jogos(dia.jogos)
            );
            resp.on_hover_text(dica);
        }
    }

    /// Área 2: Top 4 mais jogados (ou mais salvos) com mini capas mais legíveis e barra suave.
    fn desenhar_area_mais_jogados(&mut self, ui: &mut Ui, entrada: f32) {
        let mut por_tempo: Vec<(usize, u64)> = self
            .jogos
            .iter()
            .enumerate()
            .filter_map(|(i, j)| j.jogado.filter(|&s| s >= 60).map(|s| (i, s)))
            .collect();
        por_tempo.sort_by_key(|(_, s)| std::cmp::Reverse(*s));
        por_tempo.truncate(4);

        let usar_tempo = !por_tempo.is_empty();
        let ranking: Vec<(usize, u64, String)> = if usar_tempo {
            por_tempo
                .into_iter()
                .map(|(i, s)| (i, s, style::tempo_de_jogo(Some(s)).unwrap_or_default()))
                .collect()
        } else {
            let mut por_copias: Vec<(usize, u64)> = self
                .jogos
                .iter()
                .enumerate()
                .filter_map(|(i, j)| {
                    let n = j.todas_as_copias().count() as u64;
                    (n > 0).then_some((i, n))
                })
                .collect();
            por_copias.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            por_copias.truncate(4);
            por_copias
                .into_iter()
                .map(|(i, n)| {
                    let texto = if n == 1 { t!("1 backup").into() } else { t!("{0} backups", n) };
                    (i, n, texto)
                })
                .collect()
        };

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if usar_tempo { t!("Mais jogados") } else { t!("Mais salvos") })
                    .size(15.0)
                    .family(style::de_titulo())
                    .color(style::texto()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let total_segundos: u64 = self.jogos.iter().filter_map(|j| j.jogado).sum();
                if let Some(total) = style::tempo_de_jogo(Some(total_segundos)) {
                    ui.label(RichText::new(total).size(12.5).color(style::cor_fraca()));
                }
            });
        });
        ui.add_space(8.0);

        if ranking.is_empty() {
            ui.label(style::fraco(t!("Quando você jogar ou fizer backups, seus jogos favoritos aparecem aqui.")));
            return;
        }

        let maior = ranking.first().map_or(1, |(_, v, _)| *v).max(1) as f32;
        ui.spacing_mut().item_spacing.y = 4.0;
        // Em uma janela baixa, só os que cabem no cartão.
        let cabem = ((ui.available_height() + 4.0) / 36.0).floor().max(1.0) as usize;
        for (pos, (indice, valor, rotulo)) in ranking.into_iter().take(cabem).enumerate() {
            self.pedir_imagem(indice, Tipo::Capa);
            let jogo = self.jogos[indice].clone();
            let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
            let h = self.mov.chave(ui.ctx(), resp.id, resp.hovered(), RAPIDO);
            let pintor = ui.painter();
            pintor.rect_filled(area, 9.0, style::campo().gamma_multiply(h));

            let capa = Rect::from_min_size(pos2(area.left() + 4.0, area.top() + 2.0), vec2(20.0, 28.0));
            self.pintar_capa(pintor, capa, &jogo, 4);

            let x = capa.right() + 10.0;
            let dir = area.right() - 8.0;
            let val_g = pintor.layout_no_wrap(rotulo, FontId::proportional(12.0), style::claro());
            let max_t = (dir - x - val_g.size().x - 8.0).max(30.0);
            let tit_g = style::cortado(ui, jogo.titulo(), FontId::new(13.0, style::forte()), style::texto(), max_t);
            pintor.galley(pos2(x, area.top() + 3.0), tit_g, style::texto());
            pintor.galley(pos2(dir - val_g.size().x, area.top() + 4.0), val_g, style::claro());

            let trilho = Rect::from_min_max(pos2(x, area.bottom() - 6.0), pos2(dir, area.bottom() - 2.5));
            pintor.rect_filled(trilho, 2.0, style::realce());
            let frac = ((valor as f32 / maior) * entrada).clamp(0.0, 1.0);
            let cheia = Rect::from_min_size(trilho.min, vec2((trilho.width() * frac).max(5.0), trilho.height()));
            pintor.rect_filled(
                cheia,
                2.0,
                if pos == 0 { style::destaque() } else { style::mistura(style::aceso(), style::destaque(), h * 0.7) },
            );

            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.acoes.push(Acao::AbrirJogo(jogo.chave, Some(capa)));
            }
        }
    }

    /// Área 3: Biblioteca & Backups — destaque de cobertura, barra segmentada e filtros clicáveis.
    fn desenhar_area_biblioteca(&mut self, ui: &mut Ui, entrada: f32) {
        let em_dia = self.jogos.iter().filter(|j| Filtro::Guardados.aceita(j)).count();
        let falta = self.jogos.iter().filter(|j| Filtro::SemCopia.aceita(j)).count();
        let na_loja = self.jogos.iter().filter(|j| Filtro::NaLoja.aceita(j)).count();
        let sem_save = self.jogos.iter().filter(|j| Filtro::SemPasta.aceita(j)).count();
        let emuladores = self.jogos.iter().filter(|j| Filtro::Emuladores.aceita(j)).count();
        let protegiveis = self.jogos.iter().filter(|j| !j.saves.is_empty() || !j.copias.is_empty()).count();
        let protegidos = self
            .jogos
            .iter()
            .filter(|j| (!j.saves.is_empty() || !j.copias.is_empty()) && !Filtro::SemCopia.aceita(j))
            .count();
        let pct = if protegiveis == 0 { 100 } else { ((protegidos as f32 / protegiveis as f32) * 100.0).round() as u32 };
        let (total_copias, bytes_locais) = self.jogos.iter().fold((0usize, 0u64), |(n, b), j| {
            let (cn, cb) = j.todas_as_copias().fold((0usize, 0u64), |(qn, qb), c| (qn + 1, qb + c.tamanho));
            (n + cn, b + cb)
        });

        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(t!("Biblioteca")).size(15.0).family(style::de_titulo()).color(style::texto()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(style::contar_jogos(self.jogos.len())).size(12.5).color(style::cor_fraca()));
            });
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let numero = if protegiveis == 0 { "—".to_string() } else { format!("{pct}%") };
            ui.label(RichText::new(numero).size(28.0).family(style::de_titulo()).color(style::texto()));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(3.0);
                let titulo_estado = if protegiveis == 0 { t!("Nenhum save encontrado") } else { t!("Backup em dia") };
                ui.label(RichText::new(titulo_estado).size(12.5).color(style::claro()));
                let resumo = format!(
                    "{}, {}",
                    if total_copias == 1 {
                        t!("1 backup").into()
                    } else {
                        t!("{0} backups", translations::milhar(total_copias))
                    },
                    style::tamanho(bytes_locais)
                );
                ui.add(egui::Label::new(RichText::new(resumo).size(12.0).color(style::cor_fraca())).truncate());
            });
        });

        ui.add_space(12.0);
        let cor_sem_save = if style::eh_claro() { style::cor_fraca() } else { style::realce() };
        let segmentos: [(Filtro, usize, Color32); 4] = [
            (Filtro::Guardados, em_dia, style::destaque()),
            (Filtro::SemCopia, falta, style::claro()),
            (Filtro::NaLoja, na_loja, style::cor_fraca()),
            (Filtro::SemPasta, sem_save, cor_sem_save),
        ];
        let soma = segmentos.iter().map(|(_, n, _)| *n).sum::<usize>().max(1) as f32;

        let largura = ui.available_width();
        let (barra, _) = ui.allocate_exact_size(vec2(largura, 10.0), Sense::hover());
        let pintor = ui.painter();
        pintor.rect_filled(barra, 5.0, style::campo());

        let visiveis: Vec<(Filtro, usize, Color32)> = segmentos.into_iter().filter(|(_, n, _)| *n > 0).collect();
        let folga = 2.0;
        let util = (barra.width() - folga * visiveis.len().saturating_sub(1) as f32).max(0.0);
        let mut x = barra.left();
        for (idx, (_, n, cor)) in visiveis.iter().enumerate() {
            let w = (util * (*n as f32 / soma) * entrada).max(6.0);
            let fim = (x + w).min(barra.right());
            let trecho = Rect::from_min_max(pos2(x, barra.top()), pos2(fim, barra.bottom()));
            let canto = CornerRadius {
                nw: if idx == 0 { 5 } else { 2 },
                sw: if idx == 0 { 5 } else { 2 },
                ne: if idx + 1 == visiveis.len() { 5 } else { 2 },
                se: if idx + 1 == visiveis.len() { 5 } else { 2 },
            };
            pintor.rect_filled(trecho, canto, *cor);
            x = fim + folga;
        }

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
            for (filtro, n, cor) in segmentos {
                if n == 0 && filtro != Filtro::Guardados {
                    continue;
                }
                if self.legenda_clicavel(ui, cor, filtro.nome(), n) {
                    self.acoes.push(Acao::Filtrar(filtro));
                }
            }
            if emuladores > 0 && self.legenda_clicavel(ui, style::claro(), t!("Emuladores"), emuladores) {
                self.acoes.push(Acao::Filtrar(Filtro::Emuladores));
            }
        });
    }

    fn legenda_clicavel(&self, ui: &mut Ui, cor: Color32, nome: &str, quantos: usize) -> bool {
        let texto = ui.painter().layout_no_wrap(nome.to_string(), FontId::proportional(12.0), Color32::PLACEHOLDER);
        let num =
            ui.painter().layout_no_wrap(quantos.to_string(), FontId::new(12.0, style::forte()), Color32::PLACEHOLDER);
        let largura = 10.0 + texto.size().x + 5.0 + num.size().x + 2.0;
        let (area, resp) = ui.allocate_exact_size(vec2(largura, 22.0), Sense::click());
        let h = self.mov.chave(ui.ctx(), resp.id, resp.hovered(), RAPIDO);
        let pintor = ui.painter();
        pintor.circle_filled(pos2(area.left() + 4.0, area.center().y), 3.5, cor);
        let x = area.left() + 12.0;
        pintor.galley(
            pos2(x, area.center().y - texto.size().y / 2.0),
            texto.clone(),
            style::mistura(style::cor_fraca(), style::texto(), h),
        );
        pintor.galley(pos2(x + texto.size().x + 5.0, area.center().y - num.size().y / 2.0), num, style::claro());
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }
}
