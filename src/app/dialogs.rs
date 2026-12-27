//! Janelas por cima da tela: adicionar jogo e confirmações. E os recados do canto.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Id, Key, Layout, Margin, Modal, Rect, RichText, Sense, Vec2, pos2,
    vec2,
};
use saveplus_core::emulators;
use saveplus_core::database::chave as chave_texto;
use saveplus_core::library::{Jogo, Sugestao};
use saveplus_core::covers::Tipo;
use saveplus_core::config::{NoDiscord, Tema};
use saveplus_core::backups::{self, Copia};
use saveplus_core::cloud_space::{Fora, NaNuvem};
use saveplus_core::processes;
use saveplus_core::t;
use saveplus_core::migration::{Achado, Cuidado, Fonte, Preparado};

use crate::app::{Acao, App, Automatico, Escolha, Janela, Pagina};
use crate::style::{self, Tom, icone, pilula};
use crate::menus;
use crate::game_search::COLUNAS;
use crate::glass::Vidro;

fn botoes(ui: &mut egui::Ui, conteudo: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(10.0);
    // A linha limita a altura; sem ela, os botões iriam para o meio do espaço que sobra.
    ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), conteudo));
}

impl App {
    pub fn desenhar_janela(&mut self, ctx: &egui::Context) {
        let mut janela = std::mem::replace(&mut self.janela, Janela::Nenhuma);
        if matches!(janela, Janela::Nenhuma) {
            return;
        }
        let mut fechar = false;
        let mut acoes = Vec::new();
        let t = self.mov.chegada(ctx, self.janela_desde, 0.0, 0.22);
        let fundo = Modal::new(Id::unique("janela")).frame(Frame::NONE).backdrop_color(Color32::from_black_alpha(90));
        let resposta = fundo.show(ctx, |ui| {
            ui.multiply_opacity(t);
            style::sem_grupo(ui);
            Vidro::painel(28.0).caixa(ui, Margin::same(26), |ui| {
            ui.set_width(match janela {
                Janela::Adicionar { .. } => 680.0,
                Janela::Paleta { .. } | Janela::EspacoLocal => 560.0,
                _ => 500.0,
            });
            match &mut janela {
                Janela::Nenhuma => {}
                Janela::Adicionar { texto, focar } => fechar = self.janela_adicionar(ui, texto, focar, &mut acoes),
                Janela::Removidos => fechar = self.janela_removidos(ui, &mut acoes),
                Janela::Sobre => fechar = self.janela_sobre(ui),
                Janela::NovoSave { chave, nome, do_zero } => {
                    ui.heading(t!("Novo save"));
                    ui.add_space(4.0);
                    if self.jogo(chave).is_some_and(|j| emulators::cartao(&j.nome).is_some()) {
                        ui.label(RichText::new(t!("Este cartão de memória guarda saves de vários jogos, e a troca vale para todos eles.")).color(style::vermelho()));
                    }
                    let campo = ui.add(
                        egui::TextEdit::singleline(nome)
                            .hint_text(t!("Por exemplo, 100% ou Nova campanha"))
                            .char_limit(40)
                            .margin(Margin::symmetric(14, 10))
                            .desired_width(f32::INFINITY),
                    );
                    if ui.memory(|m| m.focused().is_none()) {
                        campo.request_focus();
                    }
                    let nota = t!("O jogo abre como na primeira vez.");
                    if let Some(sim) = menus::interruptor(ui, &self.mov, *do_zero, t!("Começar do zero"), nota) {
                        *do_zero = sim;
                    }
                    ui.label(style::fraco(if *do_zero {
                        t!("O save de agora fica salvo, e você volta a ele quando quiser.")
                    } else {
                        t!("O novo save começa igual ao de agora.")
                    }));
                    let enter = campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let pode = backups::nome_de_perfil(nome).is_some() && self.ocupado.is_none();
                    botoes(ui, |ui| {
                        if pilula(ui, &self.mov, "", t!("Criar"), Tom::Principal, pode).clicked() || (enter && pode) {
                            let (chave, nome, do_zero) = (chave.clone(), nome.clone(), *do_zero);
                            acoes.push(Acao::CriarSave { chave, nome, do_zero });
                            fechar = true;
                        }
                        fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
                Janela::ApagarSave(chave, nome) => {
                    let outro = self.jogo(chave).and_then(|j| j.outros.iter().find(|o| o.nome == *nome));
                    let quantos = outro.map_or(0, |o| o.copias.len());
                    ui.heading(t!("Apagar o save \"{0}\"?", style::nome_do_save(nome)));
                    ui.add_space(4.0);
                    ui.label(style::fraco(t!("Os backups dele neste computador somem de vez: {0}.", quantos)));
                    botoes(ui, |ui| {
                        if pilula(ui, &self.mov, icone::LIXEIRA, t!("Apagar"), Tom::Perigo, true).clicked() {
                            acoes.push(Acao::ApagarSave(chave.clone(), nome.clone()));
                            fechar = true;
                        }
                        fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
                Janela::PrimeirosPassos => fechar = self.janela_primeiros_passos(ui, &mut acoes),
                Janela::Traslado(saves) => fechar = self.janela_traslado(ui, saves, &mut acoes),
                Janela::ConferirTraslado(saves) => fechar = self.janela_conferir_traslado(ui, saves, &mut acoes),
                Janela::NotaCopia { chave, arquivo, texto } => {
                    fechar = self.janela_nota_copia(ui, chave, arquivo, texto, &mut acoes);
                }
                Janela::ArquivosCopia { jogo, data, arquivos } => {
                    fechar = self.janela_arquivos_copia(ui, jogo, data, arquivos);
                }
                Janela::DiferencaCopia { jogo, de, para, diff } => {
                    fechar = self.janela_diferenca_copia(ui, jogo, de, para, diff);
                }
                Janela::Integridade(relatorio) => {
                    fechar = self.janela_integridade(ui, relatorio, &mut acoes);
                }
                Janela::Sgdb(chave) => {
                    fechar = self.janela_sgdb(ui, chave, &mut acoes);
                }
                Janela::EspacoLocal => {
                    fechar = self.janela_espaco_local(ui, &mut acoes);
                }
                Janela::Paleta { texto, selecionado, focar } => {
                    fechar = self.janela_paleta(ui, texto, selecionado, focar, &mut acoes);
                }
                Janela::Renomear(chave, texto) => {
                    ui.heading(t!("Nome do jogo"));
                    ui.add_space(4.0);
                    let original = self.jogo(chave).map(|j| j.nome.clone()).unwrap_or_default();
                    let campo = ui.add(
                        egui::TextEdit::singleline(texto)
                            .hint_text(&original)
                            .char_limit(120)
                            .margin(Margin::symmetric(14, 10))
                            .desired_width(f32::INFINITY),
                    );
                    if ui.memory(|m| m.focused().is_none()) {
                        campo.request_focus();
                    }
                    ui.label(style::fraco(t!("Muda só o nome na biblioteca. Os backups continuam na mesma pasta.")));
                    let enter = campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    botoes(ui, |ui| {
                        if pilula(ui, &self.mov, "", t!("Salvar"), Tom::Principal, true).clicked() || enter {
                            acoes.push(Acao::Renomear(chave.clone(), texto.clone()));
                            fechar = true;
                        }
                        fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
                Janela::ApagarCopias(chaves) => {
                    let jogos = || self.jogos.iter().filter(|j| chaves.contains(&j.chave));
                    let quantas: usize = jogos().map(|j| j.copias.len()).sum();
                    let tamanho = jogos().flat_map(|j| &j.copias).map(|c| c.tamanho).sum();
                    ui.heading(match jogos().next() {
                        Some(j) if chaves.len() == 1 => t!("Apagar os backups de {0}?", j.titulo()),
                        _ => t!("Apagar os backups de {0} jogos?", chaves.len()),
                    });
                    ui.label(t!("Backups que serão apagados para sempre: {0} ({1}).", quantas, style::tamanho(tamanho)));
                    ui.label(style::fraco(t!("O save que está no jogo não muda. O que estiver na nuvem também fica.")));
                    botoes(ui, |ui| {
                        if pilula(ui, &self.mov, "", t!("Apagar backups"), Tom::Perigo, quantas > 0).clicked() {
                            acoes.push(Acao::ApagarCopias(chaves.clone()));
                            fechar = true;
                        }
                        fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
                Janela::LimparAntigos(chaves) => {
                    let jogos = self.jogos.iter().filter(|j| chaves.contains(&j.chave));
                    let antigas: Vec<&Copia> =
                        jogos.flat_map(|j| backups::limpaveis(j.todas_as_copias(), &j.fixadas)).collect();
                    let tamanho = antigas.iter().map(|c| c.tamanho).sum();
                    ui.heading(t!("Limpar os backups antigos?"));
                    ui.label(t!("Backups que serão apagados para sempre: {0} ({1}).", antigas.len(), style::tamanho(tamanho)));
                    ui.label(style::fraco(t!("Ficam o mais recente, o último que não parece corrompido, os que você fez e os fixados.")));
                    botoes(ui, |ui| {
                        let pode = !antigas.is_empty() && self.ocupado.is_none();
                        if pilula(ui, &self.mov, "", t!("Apagar backups"), Tom::Perigo, pode).clicked() {
                            acoes.push(Acao::EnxugarAntigos(chaves.clone()));
                            fechar = true;
                        }
                        fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
                Janela::DaquiOuDaNuvem => {
                    let mut nomes: Vec<&str> = self.em_duvida().iter().map(|j| j.titulo()).collect();
                    let quantos = nomes.len();
                    nomes.truncate(5);
                    ui.heading(t!("Qual save vale nestes jogos?"));
                    ui.label(if quantos > nomes.len() {
                        t!("{0} e mais {1}.", nomes.join(", "), quantos - nomes.len())
                    } else {
                        nomes.join(", ")
                    });
                    ui.add_space(4.0);
                    ui.label(t!("Os da nuvem: você confere a lista, e o save daqui ganha um backup antes da troca."));
                    ui.label(t!("Os daqui: o backup deste computador vai para a nuvem e passa a ser o mais novo de lá. Os antigos da nuvem saem aos poucos, conforme chegam novos."));
                    botoes(ui, |ui| {
                        let pode = quantos > 0 && self.ocupado.is_none();
                        if pilula(ui, &self.mov, icone::BAIXAR, t!("Trazer os da nuvem"), Tom::Principal, pode).clicked() {
                            acoes.push(Acao::UsarOsDaNuvem);
                            fechar = true;
                        }
                        if pilula(ui, &self.mov, "", t!("Usar os saves daqui"), Tom::Suave, pode).clicked() {
                            acoes.push(Acao::UsarOsDaqui);
                            fechar = true;
                        }
                        fechar |= pilula(ui, &self.mov, "", t!("Decidir depois"), Tom::Suave, true).clicked();
                    });
                }
                Janela::GuardarTodos => {
                    let prontos: Vec<&Jogo> = self
                        .jogos
                        .iter()
                        .filter(|j| (!j.saves.is_empty() || j.tem_registro_aqui) && !j.dispensa())
                        .collect();
                    let total = prontos.iter().map(|j| j.tamanho).sum();
                    ui.heading(t!("Fazer backup de todos os saves?"));
                    ui.add_space(4.0);
                    ui.label(t!("Jogos com save encontrado: {0}. Total: {1}.", prontos.len(), style::tamanho(total)));
                    ui.label(style::fraco(t!("Jogos que não mudaram desde o último backup não ocupam mais espaço.")));
                    if let Some(maior) = prontos.iter().max_by_key(|j| j.tamanho).filter(|j| j.tamanho > 500 << 20) {
                        ui.label(style::fraco(t!("O maior é {0}, com {1}.", maior.nome, style::tamanho(maior.tamanho))));
                    }
                    botoes(ui, |ui| {
                        if pilula(ui, &self.mov, icone::FAZER_BACKUP, t!("Backup de todos"), Tom::Principal, true).clicked() {
                            acoes.push(Acao::GuardarTodos);
                        }
                        fechar = pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
                Janela::Grandes(chaves, grandes) => {
                    let jogos: Vec<&Jogo> = grandes.iter().filter_map(|c| self.jogo(c)).collect();
                    let total = jogos.iter().map(|j| j.tamanho).sum();
                    ui.heading(match jogos.first() {
                        Some(j) if jogos.len() == 1 => t!("O save de {0} é grande", j.titulo()),
                        _ => t!("{0} saves são grandes", jogos.len()),
                    });
                    ui.add_space(4.0);
                    ui.label(t!("Cada backup novo pode ocupar até {0}.", style::tamanho(total)));
                    if jogos.len() > 1 {
                        let nomes: Vec<&str> = jogos.iter().take(6).map(|j| j.titulo()).collect();
                        ui.add(egui::Label::new(style::fraco(nomes.join(", "))).wrap());
                    }
                    ui.label(style::fraco(t!("Se você aceitar, não pergunto mais, e o backup automático também vale.")));
                    botoes(ui, |ui| {
                        let texto = t!("Fazer backup");
                        if pilula(ui, &self.mov, icone::FAZER_BACKUP, texto, Tom::Principal, true).clicked() {
                            acoes.push(Acao::GuardarGrandes(chaves.clone(), grandes.clone()));
                            fechar = true;
                        }
                        let outros: Vec<String> = chaves.iter().filter(|c| !grandes.contains(c)).cloned().collect();
                        let ha_outros = outros.iter().any(|c| self.jogo(c).is_some_and(|j| !j.saves.is_empty()));
                        if ha_outros && pilula(ui, &self.mov, "", t!("Só os outros"), Tom::Suave, true).clicked() {
                            acoes.push(Acao::GuardarVarios(outros));
                            fechar = true;
                        }
                        fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
                Janela::Sugestoes(saves) => fechar = self.janela_sugestoes(ui, saves, &mut acoes),
                Janela::ExcluirDaNuvem(copia) => {
                    ui.heading(t!("Apagar este backup da nuvem?"));
                    ui.add_space(4.0);
                    ui.label(t!("Ele não está neste {0}, então será apagado para sempre.", style::APARELHO));
                    botoes(ui, |ui| {
                        if pilula(ui, &self.mov, "", t!("Apagar da nuvem"), Tom::Perigo, true).clicked() {
                            acoes.push(Acao::ApagarDaNuvem(copia.clone()));
                            fechar = true;
                        }
                        fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
                Janela::Espaco(jogos) => fechar = self.janela_espaco(ui, jogos, &mut acoes),
                Janela::TirarDaNuvem(jogos) => fechar = self.janela_tirar_da_nuvem(ui, jogos, &mut acoes),
                Janela::Reenviar(jogos) => fechar = self.janela_reenviar(ui, jogos, &mut acoes),
                Janela::Programas(chave, programas) => {
                    let nome = self.jogo(chave).map(|j| j.nome.clone()).unwrap_or_default();
                    ui.heading(t!("Qual programa é {0}?", nome));
                    ui.add_space(4.0);
                    ui.label(t!("Deixe o jogo aberto e escolha o programa dele. Também funciona com emuladores."));
                    if programas.is_empty() {
                        ui.label(style::fraco(t!("Não encontrei nenhum programa aberto.")));
                    }
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for programa in programas.iter() {
                            let botao = egui::Button::new(
                                RichText::new(processes::nome(programa)).family(egui::FontFamily::Proportional),
                            )
                            .min_size(Vec2::new(500.0, 38.0))
                            .truncate();
                            if ui.add(botao).on_hover_text(programa.display().to_string()).clicked() {
                                acoes.push(Acao::LigarPrograma(chave.clone(), programa.clone()));
                                fechar = true;
                            }
                        }
                    });
                    botoes(ui, |ui| {
                        if pilula(ui, &self.mov, icone::LUPA, t!("Buscar programas de novo"), Tom::Suave, true).clicked() {
                            acoes.push(Acao::VerProgramas(chave.clone()));
                        }
                        fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
                Janela::AoFechar => {
                    ui.heading(t!("Continuar fazendo backup dos seus saves?"));
                    ui.add_space(4.0);
                    ui.label(t!("Com o {0} minimizado, ele percebe quando você abre um jogo e faz backup do save sozinho. Usa muito pouco do computador.", saveplus_core::NOME));
                    ui.label(style::fraco(t!("Você pode mudar isso nas Configurações.")));
                    botoes(ui, |ui| {
                        if pilula(ui, &self.mov, "", t!("Continuar minimizado"), Tom::Principal, true).clicked() {
                            acoes.push(Acao::ContinuarAberto(Some(true)));
                            self.recolher(ui.ctx());
                            fechar = true;
                        }
                        if pilula(ui, &self.mov, "", t!("Sair"), Tom::Suave, true).clicked() {
                            acoes.push(Acao::ContinuarAberto(Some(false)));
                            acoes.push(Acao::Sair);
                            fechar = true;
                        }
                    });
                }
                Janela::Excluir(chave, arquivo) => {
                    ui.heading(t!("Excluir este backup?"));
                    ui.add_space(4.0);
                    ui.label(t!("Ele será apagado para sempre. O save que está no jogo não muda."));
                    botoes(ui, |ui| {
                        if pilula(ui, &self.mov, "", t!("Excluir backup"), Tom::Perigo, true).clicked() {
                            acoes.push(Acao::ExcluirCopia(chave.clone(), arquivo.clone()));
                            fechar = true;
                        }
                        fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
                Janela::Restaurar(chave, plano) => {
                    let nome = self.jogo(chave).map(|j| j.nome.clone()).unwrap_or_default();
                    ui.heading(t!("Restaurar o save de {0}?", nome));
                    ui.add_space(4.0);
                    ui.label(t!("Feche o jogo antes. O save atual vai para o histórico, e depois os arquivos do backup entram no lugar."));
                    if emulators::cartao(&nome).is_some() {
                        ui.label(RichText::new(t!("Este cartão de memória guarda saves de vários jogos. Restaurar volta todos eles para a data deste backup.")).color(style::vermelho()));
                    }
                    if self.em_jogo.contains(chave) {
                        ui.label(RichText::new(t!("{0} está aberto agora. Feche o jogo antes de restaurar.", nome)).color(style::vermelho()));
                    }
                    let copia_info = self
                        .jogo(chave)
                        .and_then(|j| j.todas_as_copias().find(|c| c.arquivo == plano.arquivo));
                    let data_backup = copia_info.map(|c| c.quando).or_else(|| {
                        plano.arquivo.file_name().and_then(|n| backups::data_do_nome(&n.to_string_lossy()))
                    });
                    let tam_backup = copia_info
                        .map(|c| c.tamanho)
                        .or_else(|| std::fs::metadata(&plano.arquivo).ok().map(|m| m.len()));
                    self.desenhar_comparacao_saves(
                        ui,
                        chave,
                        data_backup,
                        tam_backup,
                        plano.outro_sistema,
                        t!("Backup escolhido"),
                    );
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for (i, passo) in plano.passos.iter_mut().enumerate() {
                            Frame::new().fill(style::campo()).corner_radius(14).inner_margin(12).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let n = passo.arquivos.len();
                                let exemplo = &passo.arquivos[0];
                                ui.label(if n == 1 { exemplo.clone() } else { t!("{0} arquivos, como {1}", n, exemplo) });
                                match &passo.pasta {
                                    Some(p) => {
                                        ui.add(egui::Label::new(style::fraco(t!("Destino: {0}", p.display()))).wrap())
                                    }
                                    None => ui.label(
                                        RichText::new(t!("Não sei com certeza para onde vão. Escolha a pasta do save."))
                                            .size(13.5)
                                            .color(style::texto()),
                                    ),
                                };
                                ui.visuals_mut().widgets.inactive.weak_bg_fill = style::realce();
                                let usado = passo.palpite.clone().filter(|_| passo.pasta.is_none());
                                if let Some(pasta) = self.escolher_pasta(ui, usado.as_ref()) {
                                    match pasta {
                                        Some(p) => passo.pasta = Some(p),
                                        None => acoes.push(Acao::Escolher(Escolha::PassoDoPlano(i))),
                                    }
                                }
                            });
                        }
                    });
                    if plano.tem_registro {
                        ui.label(style::fraco(t!("Inclui dados do Registro do Windows.")));
                    }
                    if plano.total() > 0 {
                        let id_lista = Id::unique(("arquivos_restaurar", &plano.arquivo));
                        let aberta = ui.data(|d| d.get_temp::<bool>(id_lista)).unwrap_or(false);
                        if menus::dobra(ui, &self.mov, &t!("Ver arquivos ({0})", plano.total()), aberta) {
                            ui.data_mut(|d| d.insert_temp(id_lista, !aberta));
                        }
                        if aberta {
                            egui::ScrollArea::vertical().id_salt("restaurar_arquivos").max_height(140.0).show(ui, |ui| {
                                for passo in &plano.passos {
                                    for arq in &passo.arquivos {
                                        ui.label(RichText::new(arq).size(12.5).color(style::cor_fraca()));
                                    }
                                }
                            });
                        }
                        if self.jogo(chave).is_some_and(|j| !j.saves.is_empty())
                            && ui.link(t!("Comparar com o save atual")).clicked()
                        {
                            acoes.push(Acao::CompararComAtual {
                                chave: chave.clone(),
                                de: t!("Backup escolhido").into(),
                                backup: plano.arquivo.clone(),
                            });
                        }
                    }
                    if let Some(sistema) = plano.outro_sistema {
                        ui.label(style::fraco(t!("Este backup veio do {0}. Alguns jogos não abrem saves de outro sistema.", sistema)));
                    }
                    if !plano.executaveis.is_empty() {
                        ui.label(
                            RichText::new(t!("Cuidado: este backup tem programas, como {0}. Saves quase nunca precisam disso. Só continue se confiar em quem enviou.", plano.executaveis[0]))
                            .color(style::vermelho()),
                        );
                    }
                    botoes(ui, |ui| {
                        let texto = if plano.total() == 0 && plano.tem_registro {
                            t!("Restaurar").into()
                        } else {
                            t!("Restaurar {0}", if plano.total() == 1 { t!("1 arquivo").into() } else { t!("{0} arquivos", plano.total()) })
                        };
                        let pode = plano.pronto() && self.ocupado.is_none();
                        if pilula(ui, &self.mov, icone::RESTAURAR, &texto, Tom::Principal, pode).clicked() {
                            acoes.push(Acao::Restaurar);
                        }
                        fechar = pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
                    });
                }
            }
            });
        });
        if !(fechar || resposta.should_close()) {
            self.janela = janela;
        }
        self.acoes.extend(acoes);
    }

    fn janela_adicionar(
        &mut self,
        ui: &mut egui::Ui,
        texto: &mut String,
        focar: &mut bool,
        acoes: &mut Vec<Acao>,
    ) -> bool {
        ui.heading(t!("Adicionar jogo"));
        ui.add_space(4.0);
        let campo = ui.add(
            egui::TextEdit::singleline(texto)
                .hint_text(t!("Nome do jogo"))
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(14, 10)),
        );
        if std::mem::take(focar) {
            campo.request_focus();
        }
        let nome = texto.trim().to_string();
        let achados = self.procurar_para_adicionar(&nome, COLUNAS * 3, false);
        if campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !nome.is_empty() {
            acoes.push(Acao::Adicionar(achados.first().unwrap_or(&nome).clone()));
        }
        let desconhecido = !nome.is_empty()
            && self.base.buscar(&nome, 1).is_empty()
            && saveplus_core::emulators::buscar_switch(&nome, 1).is_empty()
            && saveplus_core::emulators::buscar_wii(&nome, 1).is_empty();
        ui.label(style::fraco(if nome.is_empty() {
            t!("Vale qualquer jogo: de PC, de emulador ou feito por você.")
        } else if desconhecido {
            t!("Não conheço esse jogo, mas você pode usar o nome e escolher a pasta do save.")
        } else {
            t!("Clique na capa para adicionar o jogo à biblioteca.")
        }));
        let altura = Self::altura_para_capas(ui.ctx().content_rect().size());
        // A altura fixa evita que a janela pule a cada letra.
        // As capas alinham com o campo, e a sobra para o contorno e a barra de rolagem fica na margem da janela.
        let mut lugar = ui.available_rect_before_wrap();
        lugar.min.x -= 4.0;
        lugar.max.x += 14.0;
        let filho = &mut ui.new_child(egui::UiBuilder::new().max_rect(lugar));
        egui::ScrollArea::vertical().id_salt(&nome).auto_shrink(false).max_height(altura).show(filho, |ui| {
            ui.add_space(6.0);
            Frame::new().inner_margin(Margin { left: 4, right: 14, ..Margin::ZERO }).show(ui, |ui| {
                self.desenhar_mini_capas(ui, COLUNAS, acoes);
            });
        });
        // Só a altura conta para a janela, senão ela cresceria com a sobra dos lados.
        ui.add_space(filho.min_rect().height());
        let conhecido = achados.iter().any(|a| a.eq_ignore_ascii_case(&nome));
        let mut fechar = false;
        botoes(ui, |ui| {
            fechar = pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
            if !nome.is_empty()
                && !conhecido
                && pilula(ui, &self.mov, icone::MAIS, &t!("Usar o nome \"{0}\"", nome), Tom::Suave, true).clicked()
            {
                acoes.push(Acao::Adicionar(nome));
            }
        });
        fechar
    }

    /// Botões para dizer a pasta de um save. Devolve o palpite aceito, ou `None` dentro se a pessoa quer procurar.
    fn escolher_pasta(&self, ui: &mut egui::Ui, palpite: Option<&PathBuf>) -> Option<Option<PathBuf>> {
        let mut escolha = None;
        if let Some(p) = palpite {
            ui.add(egui::Label::new(style::fraco(t!("Pode ser {0}", p.display()))).wrap());
        }
        ui.horizontal(|ui| {
            if let Some(p) = palpite
                && style::pilula_pequena(ui, &self.mov, icone::CHECK, t!("Usar esta pasta"), true).clicked()
            {
                escolha = Some(Some(p.clone()));
            }
            if style::pilula_pequena(ui, &self.mov, icone::PASTA, t!("Escolher pasta"), true).clicked() {
                escolha = Some(None);
            }
        });
        escolha
    }

    fn janela_primeiros_passos(&mut self, ui: &mut egui::Ui, acoes: &mut Vec<Acao>) -> bool {
        let com_save: Vec<Jogo> = self.jogos.iter().filter(|j| !j.saves.is_empty()).cloned().collect();
        ui.heading(match (self.jogos.len(), com_save.len()) {
            (0, _) => t!("Ainda não achei jogos neste {0}", style::APARELHO),
            (n, 0) => t!("Achei {0} neste {1}", style::contar_jogos(n), style::APARELHO),
            (_, n) => t!("Achei {0} com save. Proteger todos?", style::contar_jogos(n)),
        });
        ui.add_space(4.0);
        ui.label(style::fraco(if self.jogos.is_empty() {
            t!("Quando você instalar um jogo, ele aparece sozinho. Também dá para adicionar pelo nome.")
        } else {
            t!("Faço o backup agora e, depois, sempre que você jogar.")
        }));
        let mostrar = if com_save.is_empty() { self.jogos.clone() } else { com_save.clone() };
        if !mostrar.is_empty() {
            self.fila_de_capas(ui, &mostrar);
        }
        ui.add_space(4.0);
        self.escolher_destino(ui);
        if self.com_discord {
            menus::risco(ui);
            let ligado = self.config.discord != NoDiscord::Nunca;
            let nota = t!("Seus amigos veem o jogo aberto no seu perfil.");
            if let Some(sim) = menus::interruptor(ui, &self.mov, ligado, t!("Atividade no Discord"), nota) {
                acoes.push(Acao::NoDiscord(if sim { NoDiscord::Sempre } else { NoDiscord::Nunca }));
            }
        }
        let mut fechar = false;
        botoes(ui, |ui| {
            let texto = if com_save.is_empty() { t!("Começar") } else { t!("Proteger todos") };
            let glifo = if com_save.is_empty() { "" } else { icone::FAZER_BACKUP };
            if pilula(ui, &self.mov, glifo, texto, Tom::Principal, self.ocupado.is_none()).clicked() {
                acoes.push(Acao::Apresentado(true));
                fechar = true;
            }
            if pilula(ui, &self.mov, "", t!("Agora não"), Tom::Suave, true).clicked() {
                acoes.push(Acao::Apresentado(false));
                fechar = true;
            }
        });
        fechar
    }

    /// Uma linha de capas. O que não couber vira um número no fim.
    fn fila_de_capas(&mut self, ui: &mut egui::Ui, jogos: &[Jogo]) {
        const CABEM: usize = 6;
        let vao = 10.0;
        let largura = (ui.available_width() - vao * (CABEM as f32 - 1.0)) / CABEM as f32;
        let tamanho = vec2(largura, largura * 1.5);
        ui.add_space(6.0);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), tamanho.y), egui::Sense::hover());
        for (i, jogo) in jogos.iter().take(CABEM).enumerate() {
            let t = self.mov.chegada(ui.ctx(), self.janela_desde, 0.08 + 0.05 * i as f32, 0.3);
            let canto = area.min + vec2(i as f32 * (largura + vao), (1.0 - t) * 12.0);
            let lugar = egui::Rect::from_min_size(canto, tamanho);
            let mut pintor = ui.painter().clone();
            pintor.multiply_opacity(t);
            self.pedir_imagem_de(jogo, Tipo::Capa);
            self.pintar_capa(&pintor, lugar, jogo, 12);
            let sobram = jogos.len() - CABEM.min(jogos.len());
            if i + 1 == CABEM && sobram > 0 {
                pintor.rect_filled(lugar, 12, Color32::from_black_alpha(170));
                let fonte = egui::FontId::new(20.0, style::forte());
                pintor.text(lugar.center(), Align2::CENTER_CENTER, format!("+{}", sobram + 1), fonte, style::texto());
            }
        }
        ui.add_space(6.0);
    }

    fn janela_traslado(&self, ui: &mut egui::Ui, saves: &mut [(Achado, bool)], acoes: &mut Vec<Acao>) -> bool {
        ui.heading(if saves.len() == 1 {
            t!("Achei 1 save seu para este {0}", style::APARELHO)
        } else {
            t!("Achei {0} saves seus para este {1}", saves.len(), style::APARELHO)
        });
        ui.add_space(4.0);
        ui.label(style::fraco(t!(
            "Primeiro eu vejo a pasta certa de cada jogo. Nada muda nos jogos antes de você confirmar."
        )));
        if saves.iter().any(|(s, _)| emulators::cartao(&s.nome).is_some()) {
            ui.label(RichText::new(t!("Um cartão de memória volta inteiro, com os saves de todos os jogos que estão nele.")).color(style::vermelho()));
        }
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            for (i, (save, quero)) in saves.iter_mut().enumerate() {
                if i > 0 {
                    menus::risco(ui);
                }
                let onde = match save.fonte {
                    Fonte::Aqui(_) => t!("na pasta dos backups"),
                    Fonte::Nuvem(_) => t!("na nuvem"),
                };
                let mut nota =
                    format!("{}, {}, {onde}", style::dia_e_hora(save.quando), style::tamanho(save.tamanho));
                if self.jogo(&save.chave).is_some_and(|j| !j.saves.is_empty()) {
                    nota = format!("{}, {nota}", t!("já há um save aqui"));
                }
                if let Some(sim) = menus::interruptor(ui, &self.mov, *quero, &save.nome, &nota) {
                    *quero = sim;
                }
            }
        });
        let mut fechar = false;
        botoes(ui, |ui| {
            let algum = saves.iter().any(|(_, quero)| *quero) && self.ocupado.is_none();
            if pilula(ui, &self.mov, icone::BAIXAR, t!("Baixar e conferir"), Tom::Principal, algum).clicked() {
                let marcados = saves.iter().filter(|(_, quero)| *quero).map(|(a, _)| a.clone()).collect();
                acoes.push(Acao::PrepararTraslado(marcados));
                fechar = true;
            }
            fechar |= pilula(ui, &self.mov, "", t!("Agora não"), Tom::Suave, true).clicked();
        });
        fechar
    }

    /// Quanto cada jogo ocupa na nuvem e quanto sobra sem os marcados, antes de apagar qualquer coisa.
    fn janela_espaco(&self, ui: &mut egui::Ui, jogos: &mut [NaNuvem], acoes: &mut Vec<Acao>) -> bool {
        ui.heading(t!("O que ocupa espaço na nuvem"));
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(style::fraco(t!(
                "Marque o que pode sair. Os backups deste {0} continuam, e o jogo deixa de enviar para a nuvem.",
                style::APARELHO
            )))
            .wrap(),
        );
        let total: u64 = jogos.iter().map(|j| j.tamanho).sum();
        if jogos.iter().any(NaNuvem::dispensavel) {
            let todos = jogos.iter().filter(|j| j.dispensavel()).all(|j| j.sai);
            let texto = if todos { t!("Desmarcar todos") } else { t!("Marcar os que a loja já guarda") };
            if pilula(ui, &self.mov, icone::CHECK, texto, Tom::Suave, true).clicked() {
                jogos.iter_mut().filter(|j| j.dispensavel()).for_each(|j| j.sai = !todos);
            }
        }
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            for (i, jogo) in jogos.iter_mut().enumerate() {
                if i > 0 {
                    menus::risco(ui);
                }
                let tamanho = style::tamanho(jogo.tamanho);
                let nota = match jogo.com_a_loja {
                    _ if jogo.so_la => t!("Só existe na nuvem").into(),
                    Some(loja) => t!("Já está na nuvem da {0}", loja),
                    None if jogo.loja_tem => t!("A loja tem nuvem, mas não achei este save nela").into(),
                    None => String::new(),
                };
                let nota = if nota.is_empty() { tamanho } else { format!("{tamanho}, {nota}") };
                if let Some(sim) = menus::interruptor(ui, &self.mov, jogo.sai, &jogo.nome, &nota) {
                    jogo.sai = sim;
                }
            }
        });
        let saem: u64 = jogos.iter().filter(|j| j.sai).map(|j| j.tamanho).sum();
        let conta = t!("Hoje: {0}. Sem os marcados: {1}.", style::tamanho(total), style::tamanho(total - saem));
        ui.label(RichText::new(conta).family(style::forte()));
        if jogos.iter().any(|j| j.sai && (j.so_la || j.com_a_loja.is_none())) {
            let perigo = jogos.iter().any(|j| j.sai && j.so_la);
            let (texto, cor) = if perigo {
                (t!("Um dos marcados só existe na nuvem. Se sair, o save se perde.").to_string(), style::vermelho())
            } else {
                (
                    t!("Os que não estão na nuvem da loja ficam protegidos só neste {0}.", style::APARELHO),
                    style::claro(),
                )
            };
            ui.add(egui::Label::new(RichText::new(texto).color(cor)).wrap());
        }
        let mut fechar = false;
        botoes(ui, |ui| {
            if pilula(ui, &self.mov, "", t!("Tirar da nuvem"), Tom::Perigo, saem > 0).clicked() {
                let marcados = jogos.iter().filter(|j| j.sai).cloned().collect();
                acoes.push(Acao::Janela(Janela::TirarDaNuvem(marcados)));
            }
            fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
        });
        fechar
    }

    /// Última conferência, com o nome de cada jogo, antes de apagar da nuvem.
    fn janela_tirar_da_nuvem(&self, ui: &mut egui::Ui, jogos: &[NaNuvem], acoes: &mut Vec<Acao>) -> bool {
        ui.heading(t!("Tirar {0} jogos da nuvem?", jogos.len()));
        ui.add_space(4.0);
        let nota = t!("Os backups deles saem da nuvem e só voltam se você enviar de novo.");
        ui.add(egui::Label::new(style::fraco(nota)).wrap());
        egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            for (i, jogo) in jogos.iter().enumerate() {
                if i > 0 {
                    menus::risco(ui);
                }
                ui.add(egui::Label::new(&jogo.nome).truncate());
                let (texto, cor) = match jogo.com_a_loja {
                    _ if jogo.so_la => (t!("Só existe na nuvem").to_string(), style::vermelho()),
                    Some(loja) => (t!("Já está na nuvem da {0}", loja), style::cor_fraca()),
                    None => (t!("Fica só neste {0}", style::APARELHO), style::claro()),
                };
                let texto = format!("{}, {texto}", style::tamanho(jogo.tamanho));
                ui.label(RichText::new(texto).size(12.5).color(cor));
            }
        });
        let mut fechar = false;
        botoes(ui, |ui| {
            if pilula(ui, &self.mov, "", t!("Tirar da nuvem"), Tom::Perigo, true).clicked() {
                acoes.push(Acao::TirarDaNuvem(jogos.iter().map(|j| j.chave.clone()).collect()));
                fechar = true;
            }
            fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
        });
        fechar
    }

    /// Jogos que saíram da nuvem sem estar na da loja, para mandar tudo de novo em um clique.
    fn janela_reenviar(&self, ui: &mut egui::Ui, jogos: &mut [(Fora, bool)], acoes: &mut Vec<Acao>) -> bool {
        ui.heading(t!("Enviar estes jogos de novo para a nuvem?"));
        ui.add_space(4.0);
        let nota = t!(
            "Eles saíram da nuvem, e não achei prova de que a loja guarda o save. Os backups continuam neste {0}.",
            style::APARELHO
        );
        ui.add(egui::Label::new(style::fraco(nota)).wrap());
        let tem_de_fora = jogos.iter().any(|(j, _)| !j.da_steam);
        let tem_da_steam = jogos.iter().any(|(j, _)| j.da_steam);
        let separar = tem_de_fora && tem_da_steam;
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            let mut grupo_steam = false;
            let mut primeiro_no_grupo = true;
            if separar {
                ui.add_space(4.0);
                ui.label(style::fraco(t!("Instalados por fora ou sem nuvem na loja")));
            }
            for (jogo, quero) in jogos.iter_mut() {
                if jogo.da_steam && !grupo_steam {
                    grupo_steam = true;
                    primeiro_no_grupo = true;
                    if separar {
                        ui.add_space(10.0);
                    }
                    ui.label(style::fraco(t!("Jogados na Steam (provavelmente já têm nuvem lá)")));
                }
                if !primeiro_no_grupo {
                    menus::risco(ui);
                }
                primeiro_no_grupo = false;
                let tamanho = style::tamanho(jogo.tamanho);
                if let Some(sim) = menus::interruptor(ui, &self.mov, *quero, &jogo.nome, &tamanho) {
                    *quero = sim;
                }
            }
        });
        let marcados = || jogos.iter().filter(|(_, quero)| *quero).map(|(j, _)| j);
        let total: u64 = marcados().map(|j| j.tamanho).sum();
        let conta = self.nuvem.as_ref().and_then(|n| n.conta.as_ref());
        let livre = conta.map_or(0, |c| c.limite.saturating_sub(c.usado));
        let texto = t!("Total: {0}. Livre na nuvem: {1}.", style::tamanho(total), style::tamanho(livre));
        let cor = if total > livre { style::vermelho() } else { style::texto() };
        ui.label(RichText::new(texto).family(style::forte()).color(cor));
        let mut fechar = false;
        botoes(ui, |ui| {
            let quantos = marcados().count();
            let texto = t!("Enviar para a nuvem ({0})", quantos);
            let pode = quantos > 0 && total <= livre;
            if pilula(ui, &self.mov, icone::FAZER_BACKUP, &texto, Tom::Principal, pode).clicked() {
                acoes.push(Acao::SoAqui(marcados().map(|j| j.chave.clone()).collect(), false));
                fechar = true;
            }
            fechar |= pilula(ui, &self.mov, "", t!("Agora não"), Tom::Suave, true).clicked();
        });
        fechar
    }

    fn janela_sugestoes(&self, ui: &mut egui::Ui, saves: &mut [(Sugestao, bool)], acoes: &mut Vec<Acao>) -> bool {
        ui.heading(t!("Estes são os seus saves?"));
        ui.add_space(4.0);
        let nota = t!("Achei as pastas pelo nome ou pelo número do jogo. Desmarque o que não for save seu.");
        ui.add(egui::Label::new(style::fraco(nota)).wrap());
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            for (i, (save, quero)) in saves.iter_mut().enumerate() {
                if i > 0 {
                    menus::risco(ui);
                }
                let pasta = save.pasta.display().to_string();
                if let Some(sim) = menus::interruptor(ui, &self.mov, *quero, &save.nome, &pasta) {
                    *quero = sim;
                }
            }
        });
        let mut fechar = false;
        botoes(ui, |ui| {
            let quantos = saves.iter().filter(|(_, quero)| *quero).count();
            let texto = t!("Usar estes ({0})", quantos);
            if pilula(ui, &self.mov, icone::CHECK, &texto, Tom::Principal, quantos > 0).clicked() {
                let marcados = saves.iter().filter(|(_, quero)| *quero).map(|(s, _)| s.clone()).collect();
                acoes.push(Acao::UsarSugestoes(marcados));
                fechar = true;
            }
            fechar |= pilula(ui, &self.mov, "", t!("Agora não"), Tom::Suave, true).clicked();
        });
        fechar
    }

    fn janela_conferir_traslado(&self, ui: &mut egui::Ui, saves: &mut [Preparado], acoes: &mut Vec<Acao>) -> bool {
        ui.heading(t!("Confira para onde cada save vai"));
        ui.add_space(4.0);
        ui.label(style::fraco(t!("Se já houver um save na pasta, faço backup dele antes de trocar. Feche os jogos.")));
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            for save in saves.iter_mut() {
                Frame::new().fill(style::campo()).corner_radius(14).inner_margin(12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let aviso = match save.cuidado {
                        _ if save.plano.is_err() => String::new(),
                        Some(Cuidado::SemPasta) if save.pronto() => String::new(),
                        Some(Cuidado::SemPasta) => {
                            t!("Não sei com certeza para onde vai. Escolha a pasta do save.").into()
                        }
                        Some(Cuidado::JaTemSave) => t!("Já há um save aqui, e este entra no lugar dele.").into(),
                        Some(Cuidado::OutroSistema(s)) => t!("Veio do {0}. Pode não funcionar neste jogo aqui.", s),
                        Some(Cuidado::Programas) => {
                            t!("Tem programas dentro, o que saves quase nunca precisam.").into()
                        }
                        None => String::new(),
                    };
                    let aviso = save.plano.as_ref().err().cloned().unwrap_or(aviso);
                    let nota = style::dia_e_hora(save.quando);
                    let pronto = save.pronto();
                    let marcado = save.marcado && pronto;
                    if let Some(sim) = menus::interruptor(ui, &self.mov, marcado, &save.nome, &nota) {
                        save.marcado = sim && pronto;
                    }
                    if !aviso.is_empty() {
                        ui.add(egui::Label::new(aviso).wrap());
                    }
                    if let Ok(plano) = &save.plano {
                        let tam_backup = std::fs::metadata(&plano.arquivo).ok().map(|m| m.len());
                        self.desenhar_comparacao_saves(
                            ui,
                            &save.chave,
                            Some(save.quando),
                            tam_backup,
                            plano.outro_sistema,
                            t!("Save recebido"),
                        );
                    }
                    let Ok(plano) = &save.plano else { return };
                    let mut escolhida = None;
                    for (i, passo) in plano.passos.iter().enumerate() {
                        if let Some(p) = &passo.pasta {
                            ui.add(egui::Label::new(style::fraco(t!("Destino: {0}", p.display()))).wrap());
                            continue;
                        }
                        ui.visuals_mut().widgets.inactive.weak_bg_fill = style::realce();
                        ui.label(style::fraco(t!("{0} arquivos, como {1}", passo.arquivos.len(), passo.arquivos[0])));
                        match self.escolher_pasta(ui, passo.palpite.as_ref()) {
                            Some(Some(p)) => escolhida = Some((i, p)),
                            Some(None) => acoes.push(Acao::Escolher(Escolha::PassoDoTraslado(save.chave.clone(), i))),
                            None => {}
                        }
                    }
                    if let Some((i, p)) = escolhida {
                        save.escolher(i, p);
                    }
                });
            }
        });
        let mut fechar = false;
        botoes(ui, |ui| {
            let quantos = saves.iter().filter(|s| s.marcado && s.pronto()).count();
            let texto = t!("Colocar nos jogos ({0})", quantos);
            let pode = quantos > 0 && self.ocupado.is_none();
            if pilula(ui, &self.mov, icone::RESTAURAR, &texto, Tom::Principal, pode).clicked() {
                acoes.push(Acao::Trazer);
            }
            fechar = pilula(ui, &self.mov, "", t!("Agora não"), Tom::Suave, true).clicked();
        });
        fechar
    }

    /// Comparação lado a lado entre o save atual deste computador e o backup/save que entra no lugar.
    fn desenhar_comparacao_saves(
        &self,
        ui: &mut egui::Ui,
        chave: &str,
        data_backup: Option<chrono::NaiveDateTime>,
        tam_backup: Option<u64>,
        sistema_backup: Option<&'static str>,
        rotulo_backup: &str,
    ) {
        let Some(jogo) = self.jogo(chave).filter(|j| !j.saves.is_empty()) else { return };
        let local_mais_novo = matches!((jogo.mexido, data_backup), (Some(l), Some(b)) if l > b + chrono::TimeDelta::seconds(2));
        let backup_mais_novo = matches!((jogo.mexido, data_backup), (Some(l), Some(b)) if b > l + chrono::TimeDelta::seconds(2));

        ui.add_space(4.0);
        ui.columns(2, |cols| {
            let cartao_lado = |ui: &mut egui::Ui, titulo: &str, sub: &str, data: Option<chrono::NaiveDateTime>, tam: Option<u64>, destaque: bool| {
                Frame::new()
                    .fill(if destaque { style::realce() } else { style::campo() })
                    .corner_radius(12)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(titulo).size(13.0).family(style::forte()));
                            if destaque {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(t!("Mais recente")).size(11.5).color(style::destaque()));
                                });
                            }
                        });
                        if !sub.is_empty() {
                            ui.label(RichText::new(sub).size(12.0).color(style::claro()));
                        }
                        let data_txt = data.map(style::dia_e_hora).unwrap_or_else(|| "—".into());
                        let tam_txt = tam.map(style::tamanho).unwrap_or_else(|| "—".into());
                        ui.label(style::fraco(format!("{data_txt}, {tam_txt}")));
                    });
            };
            cartao_lado(
                &mut cols[0],
                &t!("Neste {0}", style::APARELHO),
                "",
                jogo.mexido,
                Some(jogo.tamanho),
                local_mais_novo,
            );
            let origem = sistema_backup.map(|s| t!("Veio do {0}", s)).unwrap_or_default();
            cartao_lado(&mut cols[1], rotulo_backup, &origem, data_backup, tam_backup, backup_mais_novo);
        });
    }

    /// Janela para configurar ou desligar a frase-chave de criptografia ponta a ponta na nuvem.
    fn janela_nota_copia(
        &self,
        ui: &mut egui::Ui,
        chave: &str,
        arquivo: &str,
        texto: &mut String,
        acoes: &mut Vec<Acao>,
    ) -> bool {
        ui.heading(t!("Nota do backup"));
        ui.add_space(4.0);
        ui.label(style::fraco(t!("Ajuda a lembrar o momento deste save, como \"Antes do chefe final\".")));
        ui.add_space(6.0);
        let campo = ui.add(
            egui::TextEdit::singleline(texto)
                .hint_text(t!("Ex.: Antes do chefe final"))
                .char_limit(120)
                .margin(Margin::symmetric(14, 10))
                .desired_width(f32::INFINITY),
        );
        if ui.memory(|m| m.focused().is_none()) {
            campo.request_focus();
        }
        let enter = campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let mut fechar = false;
        botoes(ui, |ui| {
            if pilula(ui, &self.mov, icone::CHECK, t!("Salvar"), Tom::Principal, true).clicked() || enter {
                acoes.push(Acao::NotaCopia(chave.to_string(), arquivo.to_string(), texto.clone()));
                fechar = true;
            }
            fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
        });
        fechar
    }

    fn janela_arquivos_copia(
        &self,
        ui: &mut egui::Ui,
        jogo: &str,
        data: &str,
        arquivos: &[(String, u64)],
    ) -> bool {
        ui.heading(t!("Arquivos do backup"));
        ui.label(style::fraco(format!("{jogo}, {data}, {}", t!("{0} arquivos", arquivos.len()))));
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt("ver_arquivos_zip").max_height(320.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 12.0);
            for (i, (nome, tam)) in arquivos.iter().enumerate() {
                if i > 0 {
                    menus::risco(ui);
                }
                ui.add_space(4.0);
                egui::Sides::new().shrink_left().truncate().show(
                    ui,
                    |ui| ui.label(RichText::new(nome).size(13.0)),
                    |ui| ui.label(style::fraco(style::tamanho(*tam))),
                );
                ui.add_space(4.0);
            }
        });
        let mut fechar = false;
        botoes(ui, |ui| {
            fechar = pilula(ui, &self.mov, "", t!("Fechar"), Tom::Principal, true).clicked();
        });
        fechar
    }

    fn janela_diferenca_copia(
        &self,
        ui: &mut egui::Ui,
        jogo: &str,
        de: &str,
        para: &str,
        diff: &backups::DiferencaBackups,
    ) -> bool {
        ui.heading(t!("Diferenças entre backups"));
        ui.label(style::fraco(format!("{jogo}, {de} → {para}")));
        ui.add_space(6.0);
        if diff.vazia() {
            ui.label(t!("Os dois backups têm exatamente os mesmos arquivos."));
        } else {
            let resumo = t!(
                "Adicionados: {0}, alterados: {1}, removidos: {2}, iguais: {3}",
                diff.adicionados.len(),
                diff.alterados.len(),
                diff.removidos.len(),
                diff.iguais
            );
            ui.label(style::fraco(resumo));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("diff_backups").max_height(320.0).show(ui, |ui| {
                ui.set_width(ui.available_width() - 12.0);
                let mut linha = 0usize;
                for (nome, tam) in &diff.adicionados {
                    if linha > 0 {
                        menus::risco(ui);
                    }
                    linha += 1;
                    ui.add_space(4.0);
                    egui::Sides::new().shrink_left().truncate().show(
                        ui,
                        |ui| ui.label(RichText::new(format!("+ {nome}")).size(13.0).color(style::destaque())),
                        |ui| ui.label(style::fraco(style::tamanho(*tam))),
                    );
                    ui.add_space(4.0);
                }
                for (nome, antes, depois) in &diff.alterados {
                    if linha > 0 {
                        menus::risco(ui);
                    }
                    linha += 1;
                    ui.add_space(4.0);
                    egui::Sides::new().shrink_left().truncate().show(
                        ui,
                        |ui| ui.label(RichText::new(format!("~ {nome}")).size(13.0).color(style::texto())),
                        |ui| {
                            ui.label(style::fraco(format!(
                                "{} → {}",
                                style::tamanho(*antes),
                                style::tamanho(*depois)
                            )))
                        },
                    );
                    ui.add_space(4.0);
                }
                for (nome, tam) in &diff.removidos {
                    if linha > 0 {
                        menus::risco(ui);
                    }
                    linha += 1;
                    ui.add_space(4.0);
                    egui::Sides::new().shrink_left().truncate().show(
                        ui,
                        |ui| ui.label(RichText::new(format!("- {nome}")).size(13.0).color(style::vermelho())),
                        |ui| ui.label(style::fraco(style::tamanho(*tam))),
                    );
                    ui.add_space(4.0);
                }
            });
        }
        let mut fechar = false;
        botoes(ui, |ui| {
            fechar = pilula(ui, &self.mov, "", t!("Fechar"), Tom::Principal, true).clicked();
        });
        fechar
    }

    fn janela_integridade(
        &self,
        ui: &mut egui::Ui,
        rel: &backups::RelatorioIntegridade,
        acoes: &mut Vec<Acao>,
    ) -> bool {
        ui.heading(t!("Integridade dos backups"));
        ui.add_space(4.0);
        if rel.verificados == 0 {
            ui.label(style::fraco(t!("Nenhum backup local encontrado para verificar.")));
        } else if rel.corrompidos.is_empty() {
            ui.horizontal(|ui| {
                ui.label(style::icone_texto(icone::CERTO, 20.0, style::destaque()));
                ui.label(t!("Todos os {0} backups locais passaram na verificação.", rel.ok));
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(style::icone_texto(icone::ALERTA, 20.0, style::vermelho()));
                ui.label(
                    RichText::new(t!(
                        "{0} de {1} backups estão corrompidos ou ilegíveis.",
                        rel.corrompidos.len(),
                        rel.verificados
                    ))
                    .color(style::vermelho()),
                );
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("integridade_lista").max_height(300.0).show(ui, |ui| {
                ui.set_width(ui.available_width() - 12.0);
                for (i, (jogo, caminho, erro)) in rel.corrompidos.iter().enumerate() {
                    if i > 0 {
                        menus::risco(ui);
                    }
                    ui.add_space(4.0);
                    let arq = caminho.file_name().unwrap_or_default().to_string_lossy();
                    if menus::com_botao(ui, &self.mov, &format!("{jogo} ({arq})"), erro, t!("Abrir")) {
                        acoes.push(Acao::Abrir(caminho.clone()));
                    }
                }
            });
        }
        let mut fechar = false;
        botoes(ui, |ui| {
            fechar = pilula(ui, &self.mov, "", t!("Fechar"), Tom::Principal, true).clicked();
        });
        fechar
    }

    fn janela_sgdb(&self, ui: &mut egui::Ui, chave: &mut String, acoes: &mut Vec<Acao>) -> bool {
        ui.heading("SteamGridDB");
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(style::fraco(t!(
                "Cole sua chave gratuita da API do SteamGridDB para baixar capas, fundos largos e logos PNG de emuladores e jogos fora da Steam."
            )))
            .wrap(),
        );
        ui.add_space(4.0);
        if ui.link(t!("Obter chave gratuita no SteamGridDB")).clicked() {
            acoes.push(Acao::AbrirSite("https://www.steamgriddb.com/profile/preferences/api".into()));
        }
        ui.add_space(8.0);
        let campo = ui.add(
            egui::TextEdit::singleline(chave)
                .password(true)
                .hint_text(t!("Chave da API do SteamGridDB"))
                .margin(Margin::symmetric(12, 8))
                .desired_width(f32::INFINITY),
        );
        let pode = !chave.trim().is_empty();
        let enter = campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let mut fechar = false;
        botoes(ui, |ui| {
            if pilula(ui, &self.mov, icone::CHECK, t!("Salvar"), Tom::Principal, pode).clicked() || (enter && pode) {
                acoes.push(Acao::SalvarSgdb(chave.trim().to_string()));
                fechar = true;
            }
            if self.config.usar_sgdb
                && pilula(ui, &self.mov, "", t!("Desativar"), Tom::Perigo, true).clicked()
            {
                acoes.push(Acao::RemoverSgdb);
                fechar = true;
            }
            fechar |= pilula(ui, &self.mov, "", t!("Cancelar"), Tom::Suave, true).clicked();
        });
        fechar
    }

    fn janela_espaco_local(&self, ui: &mut egui::Ui, acoes: &mut Vec<Acao>) -> bool {
        struct Item {
            chave: String,
            titulo: String,
            copias: usize,
            bytes: u64,
            limpaveis: usize,
            bytes_limpaveis: u64,
        }
        let mut itens: Vec<Item> = self
            .jogos
            .iter()
            .filter_map(|jogo| {
                let guardadas: Vec<&Copia> = jogo.todas_as_copias().collect();
                if guardadas.is_empty() {
                    return None;
                }
                let antigas = backups::limpaveis(guardadas.iter().copied(), &jogo.fixadas);
                Some(Item {
                    chave: jogo.chave.clone(),
                    titulo: jogo.titulo().to_string(),
                    copias: guardadas.len(),
                    bytes: guardadas.iter().map(|c| c.tamanho).sum(),
                    limpaveis: antigas.len(),
                    bytes_limpaveis: antigas.iter().map(|c| c.tamanho).sum(),
                })
            })
            .collect();
        itens.sort_by_key(|i| std::cmp::Reverse(i.bytes));

        let total_bytes: u64 = itens.iter().map(|i| i.bytes).sum();
        let total_copias: usize = itens.iter().map(|i| i.copias).sum();
        let total_limpaveis: usize = itens.iter().map(|i| i.limpaveis).sum();
        let bytes_limpaveis: u64 = itens.iter().map(|i| i.bytes_limpaveis).sum();
        let maior = itens.first().map_or(1, |i| i.bytes).max(1) as f32;

        ui.heading(t!("Espaço ocupado"));
        ui.add_space(4.0);
        if itens.is_empty() {
            ui.label(style::fraco(t!("Nenhum backup local ainda.")));
        } else {
            ui.label(t!(
                "{0} em {1} backups ({2}).",
                style::tamanho(total_bytes),
                total_copias,
                style::contar_jogos(itens.len())
            ));
            if total_limpaveis > 0 {
                ui.add(
                    egui::Label::new(style::fraco(t!(
                        "Dá para liberar {0} removendo {1} backups automáticos antigos. O mais recente, os manuais e os fixados ficam salvos.",
                        style::tamanho(bytes_limpaveis),
                        total_limpaveis
                    )))
                    .wrap(),
                );
            } else {
                ui.label(style::fraco(t!("Todos os backups aqui são recentes, manuais ou fixados.")));
            }
            ui.add_space(8.0);
            let mut fechar_para_jogo = false;
            let livre = self.ocupado.is_none();
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                ui.set_width(ui.available_width() - 12.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                for item in &itens {
                    Frame::new()
                        .fill(style::campo())
                        .corner_radius(14)
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if item.limpaveis > 0 && livre {
                                        let dica = t!(
                                            "Liberar {0} ({1} antigos)",
                                            style::tamanho(item.bytes_limpaveis),
                                            item.limpaveis
                                        );
                                        if ui.link(t!("Limpar antigos")).on_hover_text(dica).clicked() {
                                            acoes.push(Acao::Janela(Janela::LimparAntigos(vec![item.chave.clone()])));
                                        }
                                    }
                                    ui.label(
                                        RichText::new(style::tamanho(item.bytes))
                                            .size(13.0)
                                            .family(style::forte()),
                                    );
                                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                        let link = ui
                                            .add(
                                                egui::Label::new(
                                                    RichText::new(&item.titulo)
                                                        .size(13.5)
                                                        .family(style::forte()),
                                                )
                                                .truncate()
                                                .sense(Sense::click()),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        if link.clicked() {
                                            acoes.push(Acao::AbrirJogo(item.chave.clone(), None));
                                            fechar_para_jogo = true;
                                        }
                                    });
                                });
                            });
                            ui.add_space(4.0);
                            let (trilho, _) =
                                ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
                            ui.painter().rect_filled(trilho, 2.5, style::realce());
                            let frac = (item.bytes as f32 / maior).clamp(0.02, 1.0);
                            let barra = Rect::from_min_size(trilho.min, vec2(trilho.width() * frac, trilho.height()));
                            ui.painter().rect_filled(barra, 2.5, style::destaque());
                            ui.add_space(3.0);
                            let detalhe = if item.copias == 1 {
                                t!("1 backup").into()
                            } else {
                                t!("{0} backups", item.copias)
                            };
                            ui.label(style::fraco(detalhe));
                        });
                }
            });
            if fechar_para_jogo {
                return true;
            }
        }
        let mut fechar = false;
        let livre = self.ocupado.is_none();
        botoes(ui, |ui| {
            fechar |= pilula(ui, &self.mov, "", t!("Fechar"), Tom::Suave, true).clicked();
            if total_limpaveis > 0 {
                let chaves: Vec<String> = itens.iter().filter(|i| i.limpaveis > 0).map(|i| i.chave.clone()).collect();
                if pilula(ui, &self.mov, icone::LIXEIRA, t!("Limpar antigos de todos"), Tom::Principal, livre).clicked()
                {
                    acoes.push(Acao::Janela(Janela::LimparAntigos(chaves)));
                    fechar = true;
                }
            }
            if pilula(ui, &self.mov, icone::PASTA_ABERTA, t!("Abrir pasta"), Tom::Suave, true).clicked() {
                acoes.push(Acao::Abrir(self.config.destino.clone()));
            }
        });
        fechar
    }

    fn janela_paleta(
        &mut self,
        ui: &mut egui::Ui,
        texto: &mut String,
        selecionado: &mut usize,
        focar: &mut bool,
        acoes: &mut Vec<Acao>,
    ) -> bool {
        enum EntradaPaleta {
            Jogo(usize),
            Acao {
                glifo: &'static str,
                titulo: String,
                nota: String,
                acao: Acao,
            },
        }

        let busca_antes = texto.clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.set_min_height(28.0);
            ui.label(style::icone_texto(icone::LUPA, 18.0, style::cor_fraca()));
            let campo = ui.add(
                egui::TextEdit::singleline(texto)
                    .hint_text(t!("Buscar jogo ou ação..."))
                    .frame(egui::Frame::NONE)
                    .font(FontId::new(16.0, style::forte()))
                    .align(egui::Align2::LEFT_CENTER)
                    .desired_width(ui.available_width() - 44.0),
            );
            if std::mem::take(focar) {
                campo.request_focus();
            }
            ui.label(RichText::new("Esc").size(11.5).color(style::cor_fraca()));
        });
        if *texto != busca_antes {
            *selecionado = 0;
        }
        ui.add_space(6.0);
        menus::risco(ui);
        ui.add_space(6.0);

        let alvo = chave_texto(texto.trim());
        let mut entradas: Vec<EntradaPaleta> = Vec::new();

        // 1. Jogos correspondentes (por nome ou apelido).
        let mut indices_jogos: Vec<usize> = (0..self.jogos.len())
            .filter(|&i| {
                if alvo.is_empty() {
                    return true;
                }
                let j = &self.jogos[i];
                j.chave.contains(&alvo) || chave_texto(&j.apelido).contains(&alvo)
            })
            .collect();
        if alvo.is_empty() {
            indices_jogos.sort_by_key(|&i| {
                let j = &self.jogos[i];
                (!j.favorito, std::cmp::Reverse(j.jogado_em.max(j.mexido)), std::cmp::Reverse(j.jogado))
            });
            indices_jogos.truncate(5);
        } else {
            indices_jogos.truncate(8);
        }
        for i in indices_jogos {
            self.pedir_imagem(i, Tipo::Capa);
            entradas.push(EntradaPaleta::Jogo(i));
        }

        // 2. Ações rápidas do aplicativo.
        let mut comandos: Vec<(&'static str, String, String, Acao)> = Vec::new();
        if self.ocupado.is_none() && self.jogos.iter().any(|j| !j.saves.is_empty() || j.tem_registro_aqui) {
            comandos.push((
                icone::FAZER_BACKUP,
                t!("Backup de todos").into(),
                t!("Salva todos os jogos com mudanças").into(),
                Acao::Janela(Janela::GuardarTodos),
            ));
        }
        if self.nuvem.is_some() && self.config.nuvem.is_some() {
            comandos.push((
                icone::NUVEM,
                t!("Sincronizar agora").into(),
                t!("Atualiza e envia backups para a nuvem").into(),
                Acao::SincronizarNuvem,
            ));
        }
        comandos.push((
            icone::MAIS,
            t!("Adicionar jogo").into(),
            t!("Procurar na base e adicionar à biblioteca").into(),
            Acao::Janela(Janela::Adicionar { texto: String::new(), focar: true }),
        ));
        comandos.push((
            icone::PASTA,
            t!("Espaço ocupado").into(),
            t!("Ver tamanho dos backups locais e limpar antigos").into(),
            Acao::Janela(Janela::EspacoLocal),
        ));
        if self.ocupado.is_none() {
            comandos.push((
                icone::CHECK,
                t!("Verificar integridade dos backups").into(),
                t!("Confere todos os arquivos .zip locais").into(),
                Acao::VerificarIntegridade,
            ));
        }
        if !self.procurando {
            comandos.push((
                icone::LUPA,
                t!("Buscar jogos de novo").into(),
                t!("Reescaneia lojas, pastas e emuladores").into(),
                Acao::Procurar,
            ));
        }
        let pausado = self.salvamento() != Automatico::Ligado;
        comandos.push((
            if pausado { icone::SEGUIR } else { icone::PAUSA },
            if pausado { t!("Retomar backup").into() } else { t!("Pausar backup por 1 hora").into() },
            t!("Backup automático").into(),
            Acao::Automatico(if pausado { Automatico::Ligado } else { Automatico::UmaHora }),
        ));
        let proximo_tema = if self.config.tema == Tema::Claro { Tema::Escuro } else { Tema::Claro };
        comandos.push((
            icone::AJUSTES,
            if proximo_tema == Tema::Claro { t!("Mudar para modo claro").into() } else { t!("Mudar para modo escuro").into() },
            t!("Tema").into(),
            Acao::Tema(proximo_tema),
        ));
        comandos.push((
            icone::PASTA_ABERTA,
            t!("Pasta dos backups").into(),
            self.config.destino.display().to_string(),
            Acao::Abrir(self.config.destino.clone()),
        ));
        comandos.push((icone::INICIO, t!("Início").into(), String::new(), Acao::Ir(Pagina::Inicio)));
        comandos.push((icone::BIBLIOTECA, t!("Biblioteca").into(), String::new(), Acao::Ir(Pagina::Biblioteca)));
        comandos.push((icone::AJUSTES, t!("Configurações").into(), String::new(), Acao::Ir(Pagina::Ajustes)));

        for (glifo, titulo, nota, acao) in comandos {
            if alvo.is_empty() || chave_texto(&titulo).contains(&alvo) || chave_texto(&nota).contains(&alvo) {
                entradas.push(EntradaPaleta::Acao { glifo, titulo, nota, acao });
            }
        }
        if alvo.is_empty() {
            entradas.truncate(10);
        }

        if entradas.is_empty() {
            ui.add_space(10.0);
            ui.label(style::fraco(t!("Nenhum jogo ou ação encontrado.")));
            return false;
        }
        *selecionado = (*selecionado).min(entradas.len() - 1);

        let (baixo, cima, enter, shift) = ui.input_mut(|i| {
            let shift = i.modifiers.shift;
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, Key::Enter) || i.consume_key(egui::Modifiers::SHIFT, Key::Enter),
                shift,
            )
        });
        if baixo {
            *selecionado = (*selecionado + 1) % entradas.len();
        }
        if cima {
            *selecionado = if *selecionado == 0 { entradas.len() - 1 } else { *selecionado - 1 };
        }

        let mut escolhido: Option<(usize, bool)> = enter.then_some((*selecionado, shift));

        egui::ScrollArea::vertical().max_height(332.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 8.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            for (idx, item) in entradas.iter().enumerate() {
                let ativo = idx == *selecionado;
                let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                if resp.hovered() {
                    *selecionado = idx;
                }
                let pintor = ui.painter();
                if ativo || resp.hovered() {
                    pintor.rect_filled(area, 12.0, if ativo { style::aceso() } else { style::campo() });
                }
                match item {
                    EntradaPaleta::Jogo(indice) => {
                        let jogo = &self.jogos[*indice];
                        let capa = Rect::from_min_size(pos2(area.left() + 8.0, area.top() + 5.0), vec2(24.0, 34.0));
                        self.pintar_capa(pintor, capa, jogo, 5);
                        let (_, _, status) = self.situacao(jogo);
                        let x = capa.right() + 12.0;
                        let max_w = (area.right() - x - 64.0).max(80.0);
                        let tit = style::cortado(ui, jogo.titulo(), FontId::new(13.5, style::forte()), style::texto(), max_w);
                        let sub_g = style::cortado(ui, &status, FontId::proportional(11.5), style::cor_fraca(), max_w);
                        pintor.galley(pos2(x, area.top() + 6.0), tit, style::texto());
                        pintor.galley(pos2(x, area.top() + 24.0), sub_g, style::cor_fraca());
                        let dica_tag = pintor.layout_no_wrap(t!("Abrir").into(), FontId::proportional(11.5), style::cor_fraca());
                        if ativo {
                            pintor.galley(
                                pos2(area.right() - dica_tag.size().x - 14.0, area.center().y - dica_tag.size().y / 2.0),
                                dica_tag,
                                style::claro(),
                            );
                        }
                    }
                    EntradaPaleta::Acao { glifo, titulo, nota, .. } => {
                        style::pintar_icone(
                            pintor,
                            pos2(area.left() + 20.0, area.center().y),
                            glifo,
                            18.0,
                            if ativo { style::texto() } else { style::claro() },
                        );
                        let x = area.left() + 44.0;
                        let max_w = (area.right() - x - 14.0).max(80.0);
                        let tit = style::cortado(ui, titulo, FontId::new(13.5, style::forte()), style::texto(), max_w);
                        if nota.is_empty() {
                            pintor.galley(pos2(x, area.center().y - tit.size().y / 2.0), tit, style::texto());
                        } else {
                            let sub_g = style::cortado(ui, nota, FontId::proportional(11.5), style::cor_fraca(), max_w);
                            pintor.galley(pos2(x, area.top() + 6.0), tit, style::texto());
                            pintor.galley(pos2(x, area.top() + 24.0), sub_g, style::cor_fraca());
                        }
                    }
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    escolhido = Some((idx, false));
                }
            }
        });

        ui.add_space(6.0);
        menus::risco(ui);
        ui.add_space(6.0);
        ui.label(
            RichText::new(t!("↑↓ navegar   Enter abrir   Shift+Enter jogar   Esc fechar"))
                .size(11.5)
                .color(style::cor_fraca()),
        );

        if let Some((idx, jogar)) = escolhido {
            match entradas.swap_remove(idx) {
                EntradaPaleta::Jogo(indice) => {
                    let chave = self.jogos[indice].chave.clone();
                    if jogar {
                        acoes.push(Acao::Jogar(chave));
                    } else {
                        acoes.push(Acao::AbrirJogo(chave, None));
                    }
                }
                EntradaPaleta::Acao { acao, .. } => acoes.push(acao),
            }
            return true;
        }
        false
    }

    fn janela_removidos(&self, ui: &mut egui::Ui, acoes: &mut Vec<Acao>) -> bool {
        ui.heading(t!("Jogos removidos da biblioteca"));
        ui.add_space(4.0);
        ui.label(style::fraco(t!("Eles só voltam quando você quiser. Os saves e os backups continuam salvos.")));
        let removidos: Vec<_> = self.config.jogos.iter().filter(|(_, a)| a.oculto).collect();
        if removidos.is_empty() {
            ui.label(t!("Nenhum jogo aqui"));
        }
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            for (chave, ajuste) in &removidos {
                let nome = if ajuste.apelido.is_empty() { &ajuste.nome } else { &ajuste.apelido };
                if menus::com_botao(ui, &self.mov, nome, "", t!("Devolver à biblioteca")) {
                    acoes.push(Acao::TrazerDeVolta(vec![(*chave).clone()]));
                }
            }
        });
        let mut fechar = false;
        botoes(ui, |ui| {
            fechar = pilula(ui, &self.mov, "", t!("Fechar"), Tom::Suave, true).clicked();
            if removidos.len() > 1 && pilula(ui, &self.mov, "", t!("Devolver todos"), Tom::Suave, true).clicked() {
                acoes.push(Acao::TrazerDeVolta(removidos.iter().map(|(c, _)| (*c).clone()).collect()));
            }
        });
        fechar
    }

    fn janela_sobre(&self, ui: &mut egui::Ui) -> bool {
        crate::logo::parada(ui, 34.0);
        ui.add_space(4.0);
        ui.label(style::fraco(t!("Versão {0}", env!("CARGO_PKG_VERSION"))));
        ui.label(t!("Faz backup e restaura os saves dos seus jogos. Licença GPL-3.0."));
        ui.add_space(4.0);
        for texto in [
            t!("Locais de save: Ludusavi Manifest e PCGamingWiki. Dados dos jogos: steamdb, de leinstay."),
            t!("Fonte: Inter. Ícones: Phosphor e Simple Icons."),
            t!(
                "Nintendo, PlayStation, Discord, Steam, GitHub, Epic Games, GOG, Google, Google Drive, Dropbox e OneDrive são marcas dos seus donos. O app não tem ligação com eles."
            ),
        ] {
            ui.add(egui::Label::new(style::fraco(texto)).wrap());
        }
        ui.horizontal(|ui| {
            ui.label(style::fraco(t!("Capas dos jogos de console:")));
            ui.hyperlink_to("GameTDB", "https://www.gametdb.com");
        });
        let mut fechar = false;
        botoes(ui, |ui| fechar = pilula(ui, &self.mov, "", t!("Fechar"), Tom::Suave, true).clicked());
        fechar
    }

    pub fn desenhar_recados(&mut self, ctx: &egui::Context) {
        // Na tela de entrada, o canto de baixo ficaria por cima da opção de convidado.
        let (canto, distancia) = if self.na_entrada() {
            (Align2::CENTER_TOP, vec2(0.0, 20.0 + crate::title_bar::ALTURA))
        } else {
            (Align2::RIGHT_BOTTOM, vec2(-24.0, -20.0))
        };
        let area = egui::Area::new(Id::unique("recados"))
            .anchor(canto, distancia)
            .order(egui::Order::Tooltip)
            // Sem botão, o recado não pode segurar os cliques do que está embaixo.
            .interactable(self.recados.iter().any(|r| r.botao.is_some() || !r.desfazer.is_empty()));
        let mut desfeito = None;
        area.show(ctx, |ui| {
            ui.set_width(400.0);
            for r in &mut self.recados {
                let chega = self.mov.chegada(ctx, r.desde, 0.0, 0.3);
                let sai = 1.0 - self.mov.progresso(ctx, r.ate - 0.25, 0.0, 0.25);
                let visivel = if self.mov.ligado { chega.min(sai) } else { 1.0 };
                let (cor, glifo) = if r.erro { (style::vermelho(), icone::ALERTA) } else { (style::texto(), icone::CERTO) };
                ui.scope(|ui| {
                    ui.multiply_opacity(visivel);
                    let lado = ((1.0 - chega) * 60.0) as i8;
                    let fora = Margin { left: lado, right: -lado, top: 0, bottom: 0 };
                    Frame::new().outer_margin(fora).show(ui, |ui| {
                        Vidro::painel(20.0).caixa(ui, Margin::symmetric(18, 14), |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().interact_size.y = 18.0;
                                ui.label(style::icone_texto(glifo, 20.0, cor));
                                ui.add(egui::Label::new(&r.texto).wrap());
                            });
                            if let Some(acao) = &r.botao {
                                let nome = match acao {
                                    Acao::TrocarDeVersao => t!("Atualizar agora"),
                                    Acao::LevarBackups(_) => t!("Copiar os antigos também"),
                                    _ => t!("Ver"),
                                };
                                ui.add_space(4.0);
                                if pilula(ui, &self.mov, icone::SEGUIR, nome, Tom::Suave, true).clicked() {
                                    self.acoes.extend(r.botao.take());
                                    r.ate = self.mov.agora + 0.25;
                                }
                            }
                            if !r.desfazer.is_empty() {
                                ui.add_space(4.0);
                                let botao = pilula(ui, &self.mov, icone::RESTAURAR, t!("Desfazer"), Tom::Suave, true);
                                if botao.clicked() {
                                    desfeito = Some(r.desfazer.iter().map(|j| j.chave.clone()).collect());
                                }
                            }
                        })
                    });
                });
            }
        });
        if let Some(chaves) = desfeito {
            self.acoes.push(Acao::TrazerDeVolta(chaves));
        }
    }
}
