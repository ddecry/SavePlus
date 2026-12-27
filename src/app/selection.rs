//! Seleção de vários jogos e os menus de ações de um ou de muitos.

use eframe::egui::{self, Id, Key, Margin, Modifiers, RichText, Ui, vec2};
use saveplus_core::library::Jogo;
use saveplus_core::backups::Origem;
use saveplus_core::t;

use crate::app::{Acao, App, Escolha, Janela, Pagina};
use crate::style::{self, ESQUERDA, Tom, icone, pilula};
use crate::menus::Menu;
use crate::glass::Vidro;

impl App {
    /// Marca ou desmarca um jogo.
    pub fn marcar(&mut self, chave: &str) {
        if !self.selecao.remove(chave) {
            self.selecao.insert(chave.to_string());
        }
        self.ancora = Some(chave.to_string());
    }

    /// Marca todos entre o último marcado e este, na ordem da tela.
    pub fn marcar_ate(&mut self, chave: &str) {
        let lugar = |c: &str| self.a_vista.iter().position(|v| v == c);
        let (Some(a), Some(b)) = (self.ancora.as_deref().and_then(lugar), lugar(chave)) else {
            return self.marcar(chave);
        };
        self.selecao.extend(self.a_vista[a.min(b)..=a.max(b)].iter().cloned());
    }

    /// Ctrl+A ou Cmd+A marca todos os que estão na lista, e Esc desmarca.
    pub fn teclas_da_selecao(&mut self, ui: &Ui) {
        let livre = self.vazio_de_janelas() && !egui::Popup::is_any_open(ui.ctx());
        if !livre || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
            self.selecao.extend(self.a_vista.iter().cloned());
        }
        if !self.selecao.is_empty() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.selecao.clear();
        }
    }

    /// Tudo o que dá para fazer com um jogo. Devolve se a pessoa pediu para selecionar.
    pub fn menu_do_jogo(&self, menu: &mut Menu, jogo: &Jogo, oferecer_selecao: bool, acoes: &mut Vec<Acao>) -> bool {
        let chave = || jogo.chave.clone();
        let livre = self.ocupado.is_none();
        if menu.item(icone::SEGUIR, t!("Jogar")) {
            acoes.push(Acao::Jogar(chave()));
        }
        let (glifo_fav, rotulo_fav) = if jogo.favorito {
            (icone::ESTRELA_CHEIA, t!("Remover dos favoritos"))
        } else {
            (icone::ESTRELA, t!("Favoritar"))
        };
        if menu.item(glifo_fav, rotulo_fav) {
            acoes.push(Acao::Favoritar(chave(), !jogo.favorito));
        }
        menu.risco();
        if livre && (!jogo.saves.is_empty() || jogo.tem_registro_aqui) && menu.item(icone::FAZER_BACKUP, t!("Fazer backup agora")) {
            acoes.push(Acao::Guardar(chave()));
        }
        let ultima = jogo.copias.iter().find(|c| c.origem.boa() || c.origem == Origem::Importada);
        if let Some(ultima) = ultima.filter(|_| livre)
            && menu.item(icone::RESTAURAR, t!("Restaurar último backup"))
        {
            acoes.push(Acao::PlanejarRestauracao(chave(), ultima.arquivo.clone()));
        }
        if let Some(save) = jogo.saves.first()
            && menu.item(icone::PASTA_ABERTA, t!("Abrir pasta do save"))
        {
            acoes.push(Acao::Abrir(save.clone()));
        }
        for outro in jogo.outros.iter().take(4).filter(|_| livre) {
            if menu.item(icone::BIBLIOTECA, &t!("Usar o save \"{0}\"", style::nome_do_save(&outro.nome))) {
                acoes.push(Acao::TrocarSave(chave(), outro.nome.clone()));
            }
        }
        menu.risco();
        if menu.item(icone::LAPIS, t!("Mudar nome do jogo")) {
            acoes.push(Acao::Janela(Janela::Renomear(chave(), jogo.titulo().into())));
        }
        if menu.item(icone::IMAGEM, t!("Trocar capa do jogo")) {
            acoes.push(Acao::Escolher(Escolha::Capa(chave())));
        }
        if jogo.capa.is_some() && menu.item(icone::RESTAURAR, t!("Voltar à capa original")) {
            acoes.push(Acao::CapaOriginal(chave()));
        }
        if menu.item(icone::PASTA, t!("Escolher pasta do save")) {
            acoes.push(Acao::Escolher(Escolha::PastaDeSave(chave())));
        }
        menu.risco();
        if jogo.com_a_loja.is_some() && !self.config.tambem_com_a_loja {
            let texto =
                if jogo.mesmo_assim { t!("Deixar só na nuvem da loja") } else { t!("Fazer backup mesmo assim") };
            if menu.item(icone::FAZER_BACKUP, texto) {
                acoes.push(Acao::MesmoAssim(vec![chave()], !jogo.mesmo_assim));
            }
        }
        if self.config.nuvem.is_some() && !jogo.dispensa() {
            let texto = if jogo.so_aqui { t!("Enviar para a nuvem") } else { t!("Não enviar para a nuvem") };
            if menu.item(icone::NUVEM, texto) {
                acoes.push(Acao::SoAqui(vec![chave()], !jogo.so_aqui));
            }
        }
        let (glifo, texto) = pausa(!jogo.pausado);
        if !jogo.dispensa() && menu.item(glifo, texto) {
            acoes.push(Acao::Pausar(vec![chave()], !jogo.pausado));
        }
        let selecionar = oferecer_selecao && menu.item(icone::CERTO, t!("Selecionar jogo"));
        menu.risco();
        if menu.item(icone::OCULTAR, t!("Remover da biblioteca")) {
            acoes.push(Acao::Remover(vec![chave()]));
        }
        if !jogo.copias.is_empty() && menu.perigo(icone::LIXEIRA, t!("Apagar backups")) {
            acoes.push(Acao::Janela(Janela::ApagarCopias(vec![chave()])));
        }
        selecionar
    }

    /// Jogos marcados que ainda estão na lista.
    fn marcados(&self) -> Vec<&Jogo> {
        self.jogos.iter().filter(|j| self.selecao.contains(&j.chave)).collect()
    }

    pub fn menu_de_varios(&self, menu: &mut Menu, acoes: &mut Vec<Acao>) {
        let jogos = self.marcados();
        let chaves = || jogos.iter().map(|j| j.chave.clone()).collect::<Vec<_>>();
        if self.ocupado.is_none() && menu.item(icone::FAZER_BACKUP, t!("Fazer backup agora")) {
            acoes.push(Acao::GuardarVarios(chaves()));
        }
        let da_loja: Vec<_> = jogos.iter().filter(|j| j.dispensa() && j.com_a_loja.is_some()).collect();
        if !da_loja.is_empty() && menu.item(icone::FAZER_BACKUP, t!("Fazer backup mesmo assim")) {
            acoes.push(Acao::MesmoAssim(da_loja.iter().map(|j| j.chave.clone()).collect(), true));
        }
        let favoritar = jogos.iter().any(|j| !j.favorito);
        let (glifo_fav, texto_fav) = if favoritar {
            (icone::ESTRELA, t!("Favoritar"))
        } else {
            (icone::ESTRELA_CHEIA, t!("Remover dos favoritos"))
        };
        if menu.item(glifo_fav, texto_fav) {
            acoes.push(Acao::FavoritarVarios(chaves(), favoritar));
        }
        if self.ocupado.is_none()
            && jogos.iter().any(|j| !j.copias.is_empty())
            && menu.item(icone::EXPORTAR, t!("Exportar selecionados"))
        {
            acoes.push(Acao::Escolher(Escolha::ExportarVarios(chaves())));
        }
        let pausar = jogos.iter().any(|j| !j.pausado);
        let (glifo, texto) = pausa(pausar);
        if menu.item(glifo, texto) {
            acoes.push(Acao::Pausar(chaves(), pausar));
        }
        menu.risco();
        if menu.item(icone::OCULTAR, t!("Remover da biblioteca")) {
            acoes.push(Acao::Remover(chaves()));
        }
        if jogos.iter().any(|j| !j.copias.is_empty()) && menu.perigo(icone::LIXEIRA, t!("Apagar backups")) {
            acoes.push(Acao::Janela(Janela::ApagarCopias(chaves())));
        }
    }

    /// Barra que sobe quando há jogos marcados.
    pub fn desenhar_selecao(&mut self, ui: &Ui) {
        let id = Id::unique("barra da selecao");
        let mostrar = self.pagina == Pagina::Biblioteca && !self.selecao.is_empty();
        let t = self.mov.chave(ui.ctx(), id, mostrar, 0.22);
        if !mostrar || t <= 0.0 {
            return;
        }
        let jogos = self.marcados();
        let chaves: Vec<String> = jogos.iter().map(|j| j.chave.clone()).collect();
        let pausar = jogos.iter().any(|j| !j.pausado);
        let favoritar = jogos.iter().any(|j| !j.favorito);
        let com_copias = jogos.iter().any(|j| !j.copias.is_empty());
        let com_save = jogos.iter().any(|j| !j.saves.is_empty());
        let mov = self.mov;
        let livre = self.ocupado.is_none();
        let meio = (ESQUERDA - 24.0) / 2.0;
        let area = egui::Area::new(id.with("area"))
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(meio, -20.0 + (1.0 - t) * 30.0))
            .order(egui::Order::Middle);
        // Em janela estreita, os botões passam para uma segunda linha.
        let largura = (ui.ctx().content_rect().width() - ESQUERDA - 60.0).max(300.0);
        area.show(ui.ctx(), |ui| {
            ui.multiply_opacity(t);
            Vidro::painel(28.0).caixa(ui, Margin::symmetric(12, 9), |ui| {
                ui.set_max_width(largura);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add_space(8.0);
                    let texto = if chaves.len() == 1 {
                        t!("1 selecionado").into()
                    } else {
                        t!("{0} selecionados", chaves.len())
                    };
                    ui.label(RichText::new(texto).family(style::forte()));
                    ui.add_space(8.0);
                    let pode = livre && com_save;
                    if pilula(ui, &mov, icone::FAZER_BACKUP, t!("Fazer backup agora"), Tom::Principal, pode).clicked() {
                        self.acoes.push(Acao::GuardarVarios(chaves.clone()));
                    }
                    let (glifo_fav, texto_fav) = if favoritar {
                        (icone::ESTRELA, t!("Favoritar"))
                    } else {
                        (icone::ESTRELA_CHEIA, t!("Remover dos favoritos"))
                    };
                    if pilula(ui, &mov, glifo_fav, texto_fav, Tom::Suave, true).clicked() {
                        self.acoes.push(Acao::FavoritarVarios(chaves.clone(), favoritar));
                    }
                    if com_copias && pilula(ui, &mov, icone::EXPORTAR, t!("Exportar"), Tom::Suave, livre).clicked() {
                        self.acoes.push(Acao::Escolher(Escolha::ExportarVarios(chaves.clone())));
                    }
                    let (glifo, texto) = pausa(pausar);
                    if pilula(ui, &mov, glifo, texto, Tom::Suave, true).clicked() {
                        self.acoes.push(Acao::Pausar(chaves.clone(), pausar));
                    }
                    if pilula(ui, &mov, icone::OCULTAR, t!("Remover da biblioteca"), Tom::Suave, true).clicked() {
                        self.acoes.push(Acao::Remover(chaves.clone()));
                    }
                    if com_copias && pilula(ui, &mov, icone::LIXEIRA, t!("Apagar backups"), Tom::Suave, true).clicked()
                    {
                        self.acoes.push(Acao::Janela(Janela::ApagarCopias(chaves.clone())));
                    }
                    let fechar =
                        ui.push_id("desmarcar", |ui| pilula(ui, &mov, "", t!("Cancelar seleção"), Tom::Discreto, true));
                    if fechar.inner.clicked() {
                        self.selecao.clear();
                    }
                });
            });
        });
    }
}

fn pausa(pausar: bool) -> (&'static str, &'static str) {
    if pausar { (icone::PAUSA, t!("Pausar backup")) } else { (icone::SEGUIR, t!("Retomar backup")) }
}
