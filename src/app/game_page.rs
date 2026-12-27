//! Página de um jogo: topo com a arte, ações, cópias e pastas do save.

use eframe::egui::{
    self, Align, Color32, Frame, Id, Layout, Margin, Rect, RichText, Sense, Ui, UiBuilder, Vec2,
    emath::GuiRounding, lerp, pos2, vec2,
};
use saveplus_core::library::Jogo;
use saveplus_core::covers::Tipo;
use saveplus_core::backups::{self, Copia, Origem};
use saveplus_core::launcher::{self, Jeito};
use saveplus_core::processes;
use saveplus_core::t;

use crate::app::{Acao, App, Escolha, Janela, Pagina};
use crate::title_bar;
use crate::library_page::sombrear;
use crate::style::{self, DIREITA, ESQUERDA, SOBRE_ARTE, SOBRE_ARTE_SUAVE, Tom, icone, pilula};
use crate::menus;
use crate::glass::cartao;

const TOPO: f32 = 304.0;

impl App {
    pub fn desenhar_jogo(&mut self, ui: &mut Ui, chave: &str) {
        let Some(indice) = self.jogos.iter().position(|j| j.chave == chave) else {
            // O jogo saiu da lista em uma busca nova.
            self.acoes.push(Acao::Ir(Pagina::Biblioteca));
            return;
        };
        self.pedir_imagem(indice, Tipo::Capa);
        self.pedir_imagem(indice, Tipo::Fundo);
        self.pedir_imagem(indice, Tipo::Logo);
        let jogo = self.jogos[indice].clone();
        egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            style::sem_grupo(ui);
            let ctx = ui.ctx().clone();
            let entrada = self.mov.chegada(&ctx, self.pagina_desde, 0.0, 0.35);
            let mut capa_no_lugar = Rect::NOTHING;
            egui::ScrollArea::vertical().id_salt(&jogo.chave).auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                capa_no_lugar = self.desenhar_topo_do_jogo(ui, &jogo, entrada);
                let depois = self.mov.chegada(&ctx, self.pagina_desde, 0.05, 0.26);
                ui.multiply_opacity(depois);
                ui.add_space(20.0);
                style::miolo(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(18.0, 8.0);
                    self.desenhar_suspeita(ui, &jogo);
                    if jogo.dispensa() {
                        self.desenhar_dispensa(ui, &jogo);
                    } else {
                        self.desenhar_grande(ui, &jogo);
                        self.desenhar_falha(ui, &jogo);
                    }
                    if jogo.saves.is_empty() && !jogo.dispensa() {
                        // Sem o save, achar a pasta dele é o que mais importa na página.
                        cartao(ui, |ui| self.desenhar_pastas(ui, &jogo));
                        ui.add_space(10.0);
                    }
                    ui.columns(2, |colunas| {
                        cartao(&mut colunas[0], |ui| self.desenhar_copias(ui, &jogo));
                        cartao(&mut colunas[1], |ui| self.desenhar_saves(ui, &jogo));
                        colunas[1].add_space(10.0);
                        cartao(&mut colunas[1], |ui| self.desenhar_mais_opcoes(ui, &jogo));
                    });
                    ui.add_space(24.0);
                });
            });
            // A capa voa do card até aqui, por cima de tudo.
            if let Some(origem) = self.voo {
                let t = self.mov.chegada(&ctx, self.pagina_desde, 0.0, 0.38);
                let area =
                    Rect::from_min_max(origem.min.lerp(capa_no_lugar.min, t), origem.max.lerp(capa_no_lugar.max, t));
                self.pintar_capa(ui.painter(), area, &jogo, 14);
                if t >= 1.0 {
                    self.voo = None;
                }
            }
        });
    }

    /// O save parece corrompido: explica e oferece voltar ao último backup bom.
    fn desenhar_suspeita(&mut self, ui: &mut Ui, jogo: &Jogo) {
        let sumiu = jogo.sumiu();
        let Some(boa) = jogo.ultima_boa().filter(|_| sumiu || jogo.suspeita().is_some()) else { return };
        cartao(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(style::icone_texto(icone::ALERTA, 20.0, style::vermelho()));
                ui.label(style::titulo(if sumiu {
                    t!("O save sumiu ou ficou vazio")
                } else {
                    t!("Este save parece corrompido")
                }));
            });
            let quando = style::dia_e_hora(boa.quando);
            ui.add(egui::Label::new(style::fraco(if sumiu {
                t!("O último backup bom é de {0}. Se você não apagou o save, dá para voltar a ele.", quando)
            } else {
                t!("Ele ficou vazio ou muito menor que o backup bom de {0}. Se você começou um jogo novo ou apagou um slot, está tudo certo.", quando)
            })).wrap());
            ui.add_space(4.0);
            let livre = self.ocupado.is_none();
            ui.horizontal(|ui| {
                let voltar = t!("Voltar ao último backup bom");
                if pilula(ui, &self.mov, icone::RESTAURAR, voltar, Tom::Principal, livre).clicked() {
                    self.acoes.push(Acao::PlanejarRestauracao(jogo.chave.clone(), boa.arquivo.clone()));
                }
                if pilula(ui, &self.mov, icone::CHECK, t!("Está tudo certo"), Tom::Suave, livre).clicked() {
                    self.acoes.push(Acao::Confiar(jogo.chave.clone()));
                }
            });
        });
        ui.add_space(10.0);
    }

    /// O save já está guardado em outro lugar: diz onde e deixa ligar o backup daqui.
    fn desenhar_dispensa(&mut self, ui: &mut Ui, jogo: &Jogo) {
        cartao(ui, |ui| {
            let (_, glifo, titulo) = self.situacao(jogo);
            ui.horizontal(|ui| {
                ui.label(style::icone_texto(glifo, 20.0, style::texto()));
                ui.label(style::titulo(titulo));
            });
            let texto = match jogo.com_a_loja {
                Some(loja) => {
                    t!("A {0} já guarda este save, então ele fica fora do backup automático e não ocupa espaço.", loja)
                }
                None => t!(
                    "O progresso deste jogo fica na sua conta, e não neste {0}. Você não precisa fazer backup.",
                    style::APARELHO
                ),
            };
            ui.add(egui::Label::new(style::fraco(texto)).wrap());
            if !jogo.saves.is_empty() {
                ui.add_space(4.0);
                if pilula(ui, &self.mov, icone::FAZER_BACKUP, t!("Fazer backup mesmo assim"), Tom::Suave, true)
                    .clicked()
                {
                    self.acoes.push(Acao::MesmoAssim(vec![jogo.chave.clone()], true));
                }
            }
        });
        ui.add_space(10.0);
    }

    /// O último backup automático não deu certo: diz por quê e o que fazer.
    fn desenhar_falha(&mut self, ui: &mut Ui, jogo: &Jogo) {
        let Some(falha) = &jogo.falha else { return };
        cartao(ui, |ui| {
            let quando = style::ha_quanto_tempo(falha.quando);
            ui.label(RichText::new(t!("Última tentativa, {0}: {1}", quando, falha.texto)).color(style::vermelho()));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if falha.permissao
                    && cfg!(target_os = "macos")
                    && pilula(ui, &self.mov, icone::AJUSTES, t!("Abrir Ajustes do Sistema"), Tom::Principal, true)
                        .clicked()
                {
                    self.acoes.push(Acao::LiberarPastas);
                }
                if pilula(ui, &self.mov, "", t!("Ver log"), Tom::Suave, true).clicked() {
                    self.acoes.push(Acao::VerRegistro);
                }
            });
        });
        ui.add_space(10.0);
    }

    /// O save é grande: nada é copiado antes de a pessoa concordar.
    fn desenhar_grande(&mut self, ui: &mut Ui, jogo: &Jogo) {
        if !jogo.pede_licenca() {
            return;
        }
        cartao(ui, |ui| {
            ui.label(style::titulo(t!("Este save tem {0}", style::tamanho(jogo.tamanho))));
            let nota =
                t!("Cada backup novo ocupa quase esse espaço. O backup automático dele só começa se você quiser.");
            ui.add(egui::Label::new(style::fraco(nota)).wrap());
            ui.add_space(4.0);
            let texto = t!("Fazer backup mesmo assim");
            if pilula(ui, &self.mov, icone::FAZER_BACKUP, texto, Tom::Principal, self.ocupado.is_none()).clicked() {
                self.acoes.push(Acao::AceitarGrande(jogo.chave.clone()));
            }
        });
        ui.add_space(10.0);
    }

    /// Com o mouse ou o foco em cima, a capa mostra que dá para pôr outra imagem.
    fn oferecer_troca_de_capa(&mut self, ui: &Ui, capa: Rect, jogo: &Jogo) {
        let id = ui.scope_id().with(("trocar capa", &jogo.chave));
        let resposta = ui.interact(capa, id, Sense::click());
        resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Trocar capa do jogo")));
        let h = self.mov.chave(ui.ctx(), id, resposta.hovered() || resposta.has_focus(), 0.18);
        if h > 0.0 {
            let mut pintor = ui.painter().clone();
            pintor.multiply_opacity(h);
            pintor.rect_filled(capa, 14, Color32::from_black_alpha(150));
            style::pintar_icone(&pintor, capa.center() - vec2(0.0, 12.0), icone::IMAGEM, 24.0, SOBRE_ARTE);
            pintor.text(
                capa.center() + vec2(0.0, 16.0),
                egui::Align2::CENTER_CENTER,
                t!("Trocar capa do jogo"),
                egui::FontId::new(13.0, style::forte()),
                SOBRE_ARTE,
            );
        }
        if resposta.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.acoes.push(Acao::Escolher(Escolha::Capa(jogo.chave.clone())));
        }
    }

    /// Devolve onde a capa fica, para a animação de abertura.
    fn desenhar_topo_do_jogo(&mut self, ui: &mut Ui, jogo: &Jogo, entrada: f32) -> Rect {
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOPO), Sense::hover());
        self.pintar_fundo(ui.painter(), area, jogo, entrada, lerp(1.06..=1.0, entrada));
        sombrear(ui.painter(), area);

        let volta =
            Rect::from_min_size(area.left_top() + vec2(ESQUERDA, 20.0_f32.max(title_bar::ALTURA + 8.0)), vec2(200.0, 38.0));
        let mut dentro = ui.new_child(UiBuilder::new().max_rect(volta).id_salt("volta"));
        let destino = self.voltar_para.clone();
        let rotulo_volta = if destino == Pagina::Inicio { t!("Início") } else { t!("Biblioteca") };
        if pilula(&mut dentro, &self.mov, icone::VOLTAR, rotulo_volta, Tom::Vidro, true).clicked()
            || ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.vazio_de_janelas()
        {
            self.acoes.push(Acao::Ir(destino));
        }

        let capa = Rect::from_min_size(pos2(area.left() + ESQUERDA, area.bottom() - 204.0), vec2(134.0, 200.0));
        let capa = capa.round_to_pixels(ui.ctx().pixels_per_point());
        if self.voo.is_none() {
            self.pintar_capa(ui.painter(), capa, jogo, 14);
            self.oferecer_troca_de_capa(ui, capa, jogo);
        }

        let deslize = (1.0 - entrada) * 14.0;
        let textos = Rect::from_min_max(
            pos2(capa.right() + 26.0 + deslize, capa.top()),
            pos2(area.right() - DIREITA, capa.bottom()),
        );
        let mut dentro =
            ui.new_child(UiBuilder::new().max_rect(textos).layout(Layout::bottom_up(Align::Min)).id_salt("textos"));
        dentro.multiply_opacity(entrada);
        dentro.spacing_mut().item_spacing = vec2(10.0, 6.0);

        // A linha nasce com a altura dos botões, para eles terminarem exatamente na base da capa.
        dentro.spacing_mut().interact_size.y = style::ALTURA_DA_PILULA;
        let livre = self.ocupado.is_none();
        dentro.horizontal(|ui| {
            if pilula(ui, &self.mov, icone::SEGUIR, t!("Jogar"), Tom::PrincipalNaArte, true).clicked() {
                self.acoes.push(Acao::Jogar(jogo.chave.clone()));
            }
            let pode = livre && (!jogo.saves.is_empty() || jogo.tem_registro_aqui);
            if pilula(ui, &self.mov, icone::FAZER_BACKUP, t!("Fazer backup agora"), Tom::Vidro, pode).clicked() {
                self.acoes.push(Acao::Guardar(jogo.chave.clone()));
            }
            let glifo_fav = if jogo.favorito { icone::ESTRELA_CHEIA } else { icone::ESTRELA };
            let dica_fav = if jogo.favorito { t!("Remover dos favoritos") } else { t!("Favoritar") };
            if pilula(ui, &self.mov, glifo_fav, "", Tom::Vidro, true).on_hover_text(dica_fav).clicked() {
                self.acoes.push(Acao::Favoritar(jogo.chave.clone(), !jogo.favorito));
            }
            // As mesmas ações do botão direito na biblioteca.
            let mais = pilula(ui, &self.mov, icone::TRES_PONTOS, "", Tom::Vidro, true);
            let mut acoes = Vec::new();
            menus::abrir(egui::Popup::menu(&mais), self.mov, 240.0, |menu| {
                self.menu_do_jogo(menu, jogo, false, &mut acoes);
            });
            self.acoes.append(&mut acoes);
        });

        let onde = match jogo.loja {
            _ if jogo.emulador.is_some() => t!("No emulador {0}", jogo.emulador.unwrap_or_default()),
            Some("Pasta") => t!("Encontrado na sua pasta de jogos").to_string(),
            Some("Windows" | "Aplicativos" | saveplus_core::library::POR_FORA) => {
                t!("Instalado neste {0}", style::APARELHO)
            }
            Some(loja) => t!("Instalado pela {0}", loja),
            None => t!("Instalação não encontrada").to_string(),
        };
        let (cor, glifo, texto) = self.situacao(jogo);
        // Sobre a arte do jogo, o texto fica sempre claro para manter contraste mesmo no modo claro.
        let claro = SOBRE_ARTE_SUAVE;
        let cor_topo = if cor == style::vermelho() { cor } else { SOBRE_ARTE };
        let tempo = style::tempo_de_jogo(jogo.jogado).map(|h| t!("Jogado por {0}", h));
        let ultima = jogo.jogado_em.map(|q| t!("Última vez {0}", style::ha_quanto_tempo(q)));
        let partidas: Vec<String> = tempo.into_iter().chain(ultima).collect();

        dentro.spacing_mut().interact_size.y = 20.0;
        dentro.add_space(if partidas.is_empty() { 10.0 } else { 8.0 });
        if !partidas.is_empty() {
            dentro.label(RichText::new(partidas.join("   ")).size(13.0).color(claro));
        }
        dentro.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(style::icone_texto(glifo, 17.0, cor_topo));
            ui.label(RichText::new(texto).color(SOBRE_ARTE));
            ui.add_space(12.0);
            if let Some(logo) = jogo.loja.and_then(icone::logo) {
                ui.label(style::icone_texto(logo, 17.0, claro));
            }
            ui.label(RichText::new(onde).color(claro));
        });
        dentro.add_space(6.0);
        // O nome começa no topo da capa, seja qual for a altura dele.
        let resto = dentro.available_rect_before_wrap();
        let mut dentro = dentro.new_child(UiBuilder::new().max_rect(resto).layout(Layout::top_down(Align::Min)));
        let max_h = resto.height().clamp(68.0, 96.0);
        let max_w = (textos.width() * 0.78).clamp(240.0, 420.0);
        self.desenhar_titulo_ou_logo(&mut dentro, jogo, max_w, max_h);
        capa
    }

    fn desenhar_copias(&mut self, ui: &mut Ui, jogo: &Jogo) {
        let livre = self.ocupado.is_none();
        ui.horizontal(|ui| {
            ui.label(style::titulo(t!("Backups")));
            if !jogo.copias.is_empty() {
                ui.label(style::fraco(jogo.copias.len().to_string()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let importar = pilula(ui, &self.mov, icone::IMPORTAR, t!("Importar save"), Tom::Suave, livre);
                let menu = egui::Popup::menu(&importar).align(egui::RectAlign::BOTTOM_END);
                menus::abrir(menu, self.mov, 250.0, |menu| {
                    if menu.item(icone::ZIP, t!("Importar arquivo (.zip, .7z, .rar)")) {
                        self.acoes.push(Acao::Escolher(Escolha::ImportarZip(jogo.chave.clone())));
                    }
                    if menu.item(icone::PASTA, t!("Importar pasta com o save")) {
                        self.acoes.push(Acao::Escolher(Escolha::ImportarPasta(jogo.chave.clone())));
                    }
                });
            });
        });
        let na_nuvem = self.so_na_nuvem(jogo);
        if jogo.copias.is_empty() && na_nuvem.is_empty() {
            ui.label(style::fraco(t!("Nenhum backup ainda. Salve agora ou importe um save de outro lugar.")));
            return;
        }
        if !jogo.copias.is_empty() {
            let total_bytes: u64 = jogo.copias.iter().map(|c| c.tamanho).sum();
            let limpaveis = backups::limpaveis(jogo.todas_as_copias(), &jogo.fixadas).len();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let resumo = if jogo.copias.len() == 1 {
                    format!("{}, {}", t!("1 backup"), style::tamanho(total_bytes))
                } else {
                    format!("{}, {}", t!("{0} backups", jogo.copias.len()), style::tamanho(total_bytes))
                };
                ui.label(style::fraco(resumo));
                if !jogo.saves.is_empty()
                    && jogo.mudou()
                    && let Some(ultima) = jogo.copias.first()
                    && ui.link(t!("Ver o que mudou")).clicked()
                {
                    self.acoes.push(Acao::CompararComAtual {
                        chave: jogo.chave.clone(),
                        de: style::dia_e_hora(ultima.quando),
                        backup: ultima.arquivo.clone(),
                    });
                }
                if limpaveis > 0 && livre && ui.link(t!("Limpar antigos")).clicked() {
                    self.acoes.push(Acao::Janela(Janela::LimparAntigos(vec![jogo.chave.clone()])));
                }
            });
        }
        // O card termina junto com a janela, e a lista rola dentro dele.
        let altura = (ui.ctx().content_rect().height() - TOPO - 156.0).clamp(230.0, 440.0);
        egui::ScrollArea::vertical().id_salt("backups").max_height(altura).auto_shrink([false, true]).show(ui, |ui| {
            // Espaço para a barra de rolagem não cobrir os botões.
            ui.set_max_width(ui.available_width() - 10.0);
            for (n, copia) in jogo.copias.iter().enumerate() {
                let t = self.mov.chegada(ui.ctx(), self.pagina_desde, 0.12 + 0.04 * n.min(8) as f32, 0.3);
                // A cópia recém-criada chega acesa e apaga aos poucos.
                let nova = self.festas.get(&jogo.chave).filter(|_| n == 0);
                let brilho = nova.map_or(0.0, |&d| 1.0 - self.mov.progresso(ui.ctx(), d, 0.3, 1.4));
                let anterior = jogo.copias.get(n + 1);
                ui.scope(|ui| {
                    ui.multiply_opacity(t);
                    self.desenhar_copia(ui, jogo, copia, anterior, brilho);
                });
            }
            if !na_nuvem.is_empty() {
                ui.add_space(6.0);
                ui.label(style::fraco(t!("Só na nuvem")));
            }
            for copia in na_nuvem {
                ui.horizontal(|ui| {
                    let quando =
                        backups::data_do_nome(&copia.nome).map_or_else(|| copia.nome.clone(), style::dia_e_hora);
                    ui.label(quando);
                    let perfil = backups::perfil_do_nome(&copia.nome);
                    let de_qual = if perfil == jogo.perfil { "" } else { style::nome_do_save(&perfil) };
                    ui.label(style::fraco(format!("{} {de_qual}", style::tamanho(copia.tamanho))));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if pilula(ui, &self.mov, icone::BAIXAR, t!("Baixar"), Tom::Suave, livre).clicked() {
                            self.acoes.push(Acao::BaixarDaNuvem(jogo.chave.clone(), copia.clone()));
                        }
                        if ui.add_enabled(livre, egui::Link::new(t!("Apagar"))).clicked() {
                            self.acoes.push(Acao::Janela(Janela::ExcluirDaNuvem(copia)));
                        }
                    });
                });
            }
        });
    }

    fn desenhar_copia(&mut self, ui: &mut Ui, jogo: &Jogo, copia: &Copia, anterior: Option<&Copia>, brilho: f32) {
        let nome_arq = copia.arquivo.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let ajuste = self.config.jogos.get(&jogo.chave);
        let nota = ajuste.and_then(|a| a.notas_copias.get(&nome_arq)).cloned().unwrap_or_default();
        let fixada = ajuste.is_some_and(|a| a.fixadas.contains(&nome_arq));
        let na_nuvem = self.nuvem.as_ref().is_some_and(|n| {
            n.copias.iter().any(|c| c.jogo == jogo.nome && saveplus_core::uploads::mesma_copia(&c.nome, &nome_arq))
        });

        let fundo = style::mistura(style::campo(), style::brilho(80), brilho);
        Frame::new().fill(fundo).corner_radius(14).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(style::dia_e_hora(copia.quando));
                        if fixada {
                            ui.label(style::icone_texto(icone::CHECK, 14.0, style::destaque()))
                                .on_hover_text(t!("Backup fixado (não é apagado automaticamente)"));
                        }
                        if na_nuvem {
                            ui.label(style::icone_texto(icone::NA_NUVEM, 14.0, style::cor_fraca()))
                                .on_hover_text(t!("Salvo na nuvem"));
                        }
                    });
                    if !nota.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&nota).size(13.0).color(style::claro())).truncate());
                    }
                    let tipo = match copia.origem {
                        Origem::Normal => "",
                        Origem::AntesDeRestaurar => t!(", antes de restaurar"),
                        Origem::Importada => t!(", importado"),
                        Origem::Automatica => t!(", automático"),
                        Origem::AoFechar => t!(", ao fechar o jogo"),
                        Origem::Suspeita | Origem::SuspeitaDaPessoa => t!(", parece corrompido"),
                    };
                    ui.label(style::fraco(format!("{}{tipo}", style::tamanho(copia.tamanho))));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mais = pilula(ui, &self.mov, icone::TRES_PONTOS, "", Tom::Suave, true);
                    let menu = egui::Popup::menu(&mais).align(egui::RectAlign::BOTTOM_END);
                    menus::abrir(menu, self.mov, 224.0, |menu| {
                        let rotulo_nota = if nota.is_empty() { t!("Adicionar nota") } else { t!("Editar nota") };
                        if menu.item(icone::LAPIS, rotulo_nota) {
                            self.acoes.push(Acao::Janela(Janela::NotaCopia {
                                chave: jogo.chave.clone(),
                                arquivo: nome_arq.clone(),
                                texto: nota.clone(),
                            }));
                        }
                        let rotulo_fixar = if fixada { t!("Desafixar backup") } else { t!("Fixar backup") };
                        if menu.item(icone::CHECK, rotulo_fixar) {
                            self.acoes.push(Acao::FixarCopia(jogo.chave.clone(), nome_arq.clone(), !fixada));
                        }
                        if menu.item(icone::PASTA, t!("Ver arquivos")) {
                            self.acoes.push(Acao::VerArquivosCopia(
                                jogo.titulo().to_string(),
                                style::dia_e_hora(copia.quando),
                                copia.arquivo.clone(),
                            ));
                        }
                        if !jogo.saves.is_empty() && menu.item(icone::LUPA, t!("Comparar com o save atual")) {
                            self.acoes.push(Acao::CompararComAtual {
                                chave: jogo.chave.clone(),
                                de: style::dia_e_hora(copia.quando),
                                backup: copia.arquivo.clone(),
                            });
                        }
                        if let Some(ant) = anterior
                            && menu.item(icone::LUPA, t!("Comparar com o anterior"))
                        {
                            self.acoes.push(Acao::CompararCopias {
                                jogo: jogo.titulo().to_string(),
                                de: style::dia_e_hora(ant.quando),
                                para: style::dia_e_hora(copia.quando),
                                novo: copia.arquivo.clone(),
                                anterior: ant.arquivo.clone(),
                            });
                        }
                        menu.risco();
                        if menu.item(icone::EXPORTAR, t!("Exportar backup")) {
                            self.acoes.push(Acao::Escolher(Escolha::Exportar(copia.arquivo.clone())));
                        }
                        if menu.item(icone::PASTA_ABERTA, t!("Mostrar backup na pasta")) {
                            self.acoes.push(Acao::Abrir(copia.arquivo.clone()));
                        }
                        menu.risco();
                        if menu.perigo(icone::LIXEIRA, t!("Excluir backup")) {
                            self.acoes.push(Acao::Janela(Janela::Excluir(jogo.chave.clone(), copia.arquivo.clone())));
                        }
                    });
                    if style::pilula_pequena(ui, &self.mov, icone::RESTAURAR, t!("Restaurar"), self.ocupado.is_none())
                        .clicked()
                    {
                        self.acoes.push(Acao::PlanejarRestauracao(jogo.chave.clone(), copia.arquivo.clone()));
                    }
                });
            });
        });
    }

    /// Os saves que a pessoa tem neste jogo, para trocar com um clique.
    fn desenhar_saves(&mut self, ui: &mut Ui, jogo: &Jogo) {
        let pode = self.ocupado.is_none();
        ui.horizontal(|ui| {
            ui.label(style::titulo(t!("Seus saves")));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if pilula(ui, &self.mov, icone::MAIS, t!("Novo save"), Tom::Suave, pode).clicked() {
                    let (chave, nome) = (jogo.chave.clone(), String::new());
                    self.acoes.push(Acao::Janela(Janela::NovoSave { chave, nome, do_zero: false }));
                }
            });
        });
        if jogo.outros.is_empty() {
            ui.label(style::fraco(t!("Tenha mais de um, como 100% e Nova campanha, e troque quando quiser.")));
        } else {
            self.linha_do_save(ui, jogo, &jogo.perfil, jogo.copias.first(), true);
            for outro in &jogo.outros {
                self.linha_do_save(ui, jogo, &outro.nome, outro.ultima(), false);
            }
        }
    }

    fn linha_do_save(&mut self, ui: &mut Ui, jogo: &Jogo, nome: &str, ultima: Option<&Copia>, em_uso: bool) {
        Frame::new().fill(style::campo()).corner_radius(14).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.push_id(("save", nome), |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if em_uso {
                            ui.label(style::icone_texto(icone::CERTO, 18.0, style::destaque()));
                            ui.label(style::fraco(t!("Em uso")));
                        } else {
                            let mais = pilula(ui, &self.mov, icone::TRES_PONTOS, "", Tom::Suave, true);
                            let menu = egui::Popup::menu(&mais).align(egui::RectAlign::BOTTOM_END);
                            menus::abrir(menu, self.mov, 210.0, |menu| {
                                if menu.perigo(icone::LIXEIRA, t!("Apagar este save")) {
                                    let janela = Janela::ApagarSave(jogo.chave.clone(), nome.to_string());
                                    self.acoes.push(Acao::Janela(janela));
                                }
                            });
                            let livre = self.ocupado.is_none();
                            if pilula(ui, &self.mov, "", t!("Usar"), Tom::Principal, livre).clicked() {
                                self.acoes.push(Acao::TrocarSave(jogo.chave.clone(), nome.to_string()));
                            }
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.add(egui::Label::new(style::nome_do_save(nome)).truncate());
                            let quando = match ultima {
                                Some(c) => t!("Salvo {0}", style::ha_quanto_tempo(c.quando)),
                                None => t!("Ainda sem backup").into(),
                            };
                            ui.add(egui::Label::new(style::fraco(quando)).truncate());
                        });
                    });
                });
            });
        });
    }

    /// O que se mexe uma vez ou nunca. Fica fechado até a pessoa abrir.
    fn desenhar_mais_opcoes(&mut self, ui: &mut Ui, jogo: &Jogo) {
        let id = Id::unique("mais opcoes do jogo");
        let aberto = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        if menus::dobra(ui, &self.mov, t!("Mais opções"), aberto) {
            ui.data_mut(|d| d.insert_temp(id, !aberto));
        }
        if !aberto {
            return;
        }
        ui.add_space(8.0);
        if !jogo.saves.is_empty() {
            self.desenhar_pastas(ui, jogo);
            ui.add_space(6.0);
            menus::risco(ui);
            ui.add_space(6.0);
        }
        self.desenhar_programas(ui, jogo);
        ui.add_space(6.0);
        menus::risco(ui);
        ui.add_space(6.0);
        self.desenhar_jogar(ui, jogo);
    }

    fn desenhar_pastas(&mut self, ui: &mut Ui, jogo: &Jogo) {
        let chave = || jogo.chave.clone();
        ui.label(style::titulo(t!("Onde está o save")));
        if jogo.na_conta {
            ui.label(style::fraco(t!(
                "O progresso deste jogo fica na sua conta, e não neste {0}. Você não precisa fazer backup.",
                style::APARELHO
            )));
        } else if jogo.saves.is_empty() {
            let texto = if jogo.tem_registro_aqui {
                t!("O save deste jogo fica no Registro do Windows e entra automaticamente no backup.")
            } else if jogo.registro && jogo.modelos.is_empty() {
                t!("O save deste jogo fica no Registro do Windows, e o app ainda não faz backup dele.")
            } else {
                t!("Não encontrei o save. Se você já jogou, mostre a pasta dele uma vez.")
            };
            ui.label(style::fraco(texto));
            self.desenhar_palpites(ui, jogo);
        }
        for save in &jogo.saves {
            Frame::new().fill(style::campo()).corner_radius(14).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.x = 14.0;
                let caminho = RichText::new(save.display().to_string()).size(13.0);
                egui::Sides::new().shrink_left().truncate().show(
                    ui,
                    |ui| ui.add(egui::Label::new(caminho).selectable(true)),
                    |ui| {
                        // Tirar a única pasta não teria efeito: a busca automática a acharia de novo.
                        if (jogo.saves.len() > 1 || jogo.manual || jogo.descoberto) && ui.link(t!("Remover")).clicked()
                        {
                            self.acoes.push(Acao::TirarSave(chave(), save.clone()));
                        }
                        if ui.link(t!("Abrir")).clicked() {
                            self.acoes.push(Acao::Abrir(save.clone()));
                        }
                    },
                );
            });
        }
        if jogo.descoberto {
            let nota = t!("Achei esta pasta sozinho. Se não for o save, remova ou escolha outra.");
            ui.add(egui::Label::new(style::fraco(nota)).wrap());
        }
        if !jogo.saves.is_empty() {
            ui.label(style::fraco(t!("Tamanho: {0}", style::tamanho(jogo.tamanho))));
        }
        if saveplus_core::emulators::cartao(&jogo.nome).is_some() {
            ui.label(RichText::new(t!("Este cartão de memória guarda saves de vários jogos. O backup leva todos eles, e restaurar também volta todos.")).size(13.0).color(style::texto()));
        }
        if jogo.registro && !jogo.saves.is_empty() {
            let aviso = if !jogo.chaves_registro.is_empty() {
                t!("Parte do save fica no Registro do Windows e também entra no backup no Windows.")
            } else {
                t!("Parte do save fica no Registro do Windows e não entra no backup.")
            };
            ui.label(RichText::new(aviso).size(13.0).color(style::texto()));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if pilula(ui, &self.mov, icone::PASTA, t!("Escolher pasta"), Tom::Suave, true).clicked() {
                self.acoes.push(Acao::Escolher(Escolha::PastaDeSave(chave())));
            }
            if pilula(ui, &self.mov, "", t!("Escolher arquivo"), Tom::Suave, true).clicked() {
                self.acoes.push(Acao::Escolher(Escolha::ArquivoDeSave(chave())));
            }
            if jogo.manual
                && !jogo.modelos.is_empty()
                && pilula(ui, &self.mov, "", t!("Voltar para o automático"), Tom::Suave, true).clicked()
            {
                self.acoes.push(Acao::VoltarAoAutomatico(chave()));
            }
        });
        if !jogo.saves.is_empty() {
            ui.add_space(10.0);
            self.desenhar_ignorados(ui, jogo);
        }
    }

    /// Subpastas ou extensões que ficam fora do backup deste jogo (útil para tirar capturas ou caches pesados).
    fn desenhar_ignorados(&mut self, ui: &mut Ui, jogo: &Jogo) {
        ui.label(style::titulo(t!("Ignorar no backup")));
        ui.add(
            egui::Label::new(style::fraco(t!(
                "Subpastas ou extensões que ficam de fora do backup, como screenshots ou .mp4."
            )))
            .wrap(),
        );
        if !jogo.ignorados.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (i, regra) in jogo.ignorados.iter().enumerate() {
                    Frame::new()
                        .fill(style::campo())
                        .corner_radius(14)
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new(regra).size(13.0));
                                if ui.link("×").on_hover_text(t!("Remover")).clicked() {
                                    self.acoes.push(Acao::RemoverIgnorado(jogo.chave.clone(), i));
                                }
                            });
                        });
                }
            });
        }
        let id = Id::unique(("novo_ignorado", &jogo.chave));
        let mut texto = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
        let mut enviar = false;
        ui.horizontal(|ui| {
            let campo = ui.add(
                egui::TextEdit::singleline(&mut texto)
                    .hint_text(t!("Ex.: screenshots, .mp4"))
                    .margin(Margin::symmetric(12, 7))
                    .desired_width((ui.available_width() - 108.0).clamp(140.0, 260.0)),
            );
            if campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                enviar = true;
            }
            let pode = !texto.trim().is_empty();
            if style::pilula_pequena(ui, &self.mov, icone::MAIS, t!("Adicionar"), pode).clicked() {
                enviar = true;
            }
        });
        if enviar && !texto.trim().is_empty() {
            self.acoes.push(Acao::AdicionarIgnorado(jogo.chave.clone(), std::mem::take(&mut texto)));
        }
        ui.data_mut(|d| d.insert_temp(id, texto));
    }

    /// Pastas que mudaram enquanto o jogo estava aberto, para a pessoa confirmar.
    fn desenhar_palpites(&mut self, ui: &mut Ui, jogo: &Jogo) {
        let sugerida = self.sugestoes.iter().find(|s| s.chave == jogo.chave).map(|s| vec![s.pasta.clone()]);
        let achada = sugerida.is_some();
        let Some(pastas) = sugerida.or_else(|| self.palpites.get(&jogo.chave).cloned()) else { return };
        ui.label(if achada {
            t!("Achei esta pasta com o nome ou o número do jogo. É o save?")
        } else {
            t!("Isto mudou enquanto o jogo estava aberto. É o save?")
        });
        for pasta in pastas {
            Frame::new().fill(style::campo()).corner_radius(14).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(pasta.display().to_string()).size(13.0)).wrap());
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.spacing_mut().item_spacing.x = 14.0;
                    if ui.link(t!("Usar esta")).clicked() {
                        self.acoes.push(Acao::UsarPalpite(jogo.chave.clone(), pasta.clone()));
                    }
                    if ui.link(t!("Abrir")).clicked() {
                        self.acoes.push(Acao::Abrir(pasta.clone()));
                    }
                });
            });
        }
        if ui.link(t!("Nenhuma delas")).clicked() {
            self.acoes.push(Acao::EsquecerPalpites(jogo.chave.clone()));
        }
    }

    fn desenhar_jogar(&mut self, ui: &mut Ui, jogo: &Jogo) {
        ui.label(style::titulo(t!("Botão Jogar")));
        let abre = match launcher::jeito(jogo) {
            Some(Jeito::Loja(_)) => t!("Abre pela {0}.", jogo.loja.unwrap_or_default()),
            Some(Jeito::Programa(p)) => t!("Abre {0}.", processes::nome(&p)),
            None => t!("Na primeira vez, você mostra qual é o jogo.").into(),
        };
        ui.label(style::fraco(abre));
        if pilula(ui, &self.mov, icone::SEGUIR, t!("Escolher o que abrir"), Tom::Suave, true).clicked() {
            self.acoes.push(Acao::Escolher(Escolha::Programa(jogo.chave.clone())));
        }
    }

    fn desenhar_programas(&mut self, ui: &mut Ui, jogo: &Jogo) {
        ui.label(style::titulo(t!("Backup automático")));
        let texto = match &jogo.pasta {
            _ if !self.config.automatico => t!("Está desativado nas Configurações."),
            _ if !self.config.destino_confirmado => {
                t!("Está parado até você escolher onde salvar os backups, na Biblioteca.")
            }
            _ if !jogo.programas.is_empty() => t!("Começa quando um destes programas abre."),
            Some(_) => t!("Reconheço este jogo pela pasta onde ele está instalado."),
            None => {
                t!("Tento reconhecer pelo nome. Se \"Jogando agora\" não aparecer com ele aberto, escolha o programa.")
            }
        };
        ui.label(style::fraco(texto));
        for programa in &jogo.programas {
            ui.horizontal(|ui| {
                ui.label(processes::nome(programa)).on_hover_text(programa.display().to_string());
                if ui.link(t!("Remover")).clicked() {
                    self.acoes.push(Acao::DesligarPrograma(jogo.chave.clone(), programa.clone()));
                }
            });
        }
        if pilula(ui, &self.mov, icone::JOGANDO, t!("Escolher o programa do jogo"), Tom::Suave, true).clicked() {
            self.acoes.push(Acao::VerProgramas(jogo.chave.clone()));
        }
    }
}
