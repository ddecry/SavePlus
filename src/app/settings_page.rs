//! Página de ajustes: a conta no alto e, embaixo, uma linha por opção.

use std::path::PathBuf;

use chrono::Local;
use eframe::egui::{self, Align, FontId, Frame, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use saveplus_core::config::{self, NoDiscord, Tema};
use saveplus_core::cloud::Conta;
use saveplus_core::bug_report::Assunto;
use saveplus_core::t;
use saveplus_core::translations::Idioma;
use saveplus_core::migration::Fonte;

use crate::app::{Acao, App, Automatico, Escolha, Janela, Versao};
use crate::title_bar;
use crate::sign_in_page::SERVICOS;
use crate::style::{self, Tom, icone, pilula};
use crate::menus::{self, Opcao, risco};
use crate::motion::RAPIDO;
use crate::glass::cartao;

const INTERVALOS: [u32; 5] = [2, 5, 10, 15, 30];
const MANTER: [u32; 4] = [5, 10, 20, 50];
/// Abaixo disto, o próximo backup pode não caber.
const POUCO_ESPACO: u64 = 500 << 20;

impl App {
    pub fn desenhar_ajustes(&mut self, ui: &mut Ui) {
        egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            style::sem_grupo(ui);
            let t = self.mov.chegada(ui.ctx(), self.pagina_desde, 0.0, 0.3);
            ui.multiply_opacity(t);
            egui::ScrollArea::vertical().id_salt("ajustes").auto_shrink(false).show(ui, |ui| {
                ui.add_space(26.0_f32.max(title_bar::ALTURA + 12.0));
                style::miolo(ui, |ui| {
                    // Uma coluna no meio: em janela larga, linhas compridas separam a opção do valor dela.
                    let mut coluna = ui.available_rect_before_wrap();
                    coluna = Rect::from_center_size(coluna.center(), vec2(coluna.width().min(760.0), coluna.height()));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(coluna), |ui| {
                        ui.add_space((1.0 - t) * 16.0);
                        ui.label(RichText::new(t!("Configurações")).size(22.0).family(style::de_titulo()));
                        ui.add_space(10.0);
                        if self.nuvem.is_some() {
                            cartao(ui, |ui| self.ajuste_conta(ui));
                        }
                        self.desenhar_atencao(ui);
                        self.grupo(ui, t!("Geral"), Self::ajustes_gerais);
                        self.grupo(ui, t!("Backup"), Self::ajustes_do_salvamento);
                        self.grupo(ui, t!("Onde salvar"), Self::ajustes_do_destino);
                        self.grupo(ui, t!("Biblioteca"), Self::ajustes_da_biblioteca);
                        self.grupo(ui, t!("Aplicativo"), Self::ajustes_do_app);
                        self.grupo(ui, t!("Ajuda"), Self::ajustes_da_ajuda);
                        ui.add_space(28.0);
                    });
                });
            });
        });
    }

    fn grupo(&mut self, ui: &mut Ui, nome: &str, conteudo: impl FnOnce(&mut Self, &mut Ui)) {
        ui.add_space(18.0);
        ui.label(RichText::new(nome).size(13.0).color(style::cor_fraca()));
        cartao(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            conteudo(self, ui);
        });
    }

    fn ajustes_gerais(&mut self, ui: &mut Ui) {
        let mov = self.mov;
        let opcoes: Vec<Opcao> = Tema::TODOS.into_iter().map(|t| Opcao::nova(t.nome())).collect();
        let atual = Tema::TODOS.iter().position(|t| *t == self.config.tema);
        let valor = self.config.tema.nome();
        let nota = t!("Alterna entre modo escuro, claro e paletas com cores sutis.");
        if let Some(i) = menus::escolha(ui, &mov, t!("Tema"), nota, atual, valor, &opcoes) {
            self.acoes.push(Acao::Tema(Tema::TODOS[i]));
        }
        risco(ui);
        let idiomas: Vec<Option<Idioma>> = std::iter::once(None).chain(Idioma::TODOS.map(Some)).collect();
        let nome = |i: &Option<Idioma>| i.map_or(t!("Igual ao do sistema"), |i| i.nome());
        let opcoes: Vec<Opcao> = idiomas.iter().map(|i| Opcao::nova(nome(i))).collect();
        let atual = idiomas.iter().position(|i| *i == self.config.idioma);
        let valor = nome(&self.config.idioma);
        if let Some(i) = menus::escolha(ui, &mov, t!("Idioma"), "", atual, valor, &opcoes) {
            self.acoes.push(Acao::Falar(idiomas[i]));
        }
        risco(ui);
        let nota = t!("Abre minimizado e já cuida dos seus saves.");
        if let Some(sim) = menus::interruptor(ui, &mov, self.com_o_computador, t!("Iniciar com o computador"), nota) {
            self.acoes.push(Acao::AbrirComOComputador(sim));
        }
        risco(ui);
        let escolhas = [Some(true), Some(false), None];
        let opcoes = [t!("Continuar minimizado"), t!("Sair do app"), t!("Perguntar")].map(Opcao::nova);
        let atual = escolhas.iter().position(|e| *e == self.config.continuar_aberto);
        let valor = atual.map(|i| opcoes[i].nome.clone()).unwrap_or_default();
        let nota = t!("Minimizado, ele continua salvando enquanto você joga.");
        if let Some(i) = menus::escolha(ui, &mov, t!("Ao fechar a janela"), nota, atual, &valor, &opcoes) {
            self.acoes.push(Acao::ContinuarAberto(escolhas[i]));
        }
        risco(ui);
        let escolhas = [NoDiscord::Sempre, NoDiscord::SoComJogo, NoDiscord::Nunca];
        let opcoes = [t!("Sempre"), t!("Só com um jogo aberto"), t!("Desativada")].map(Opcao::nova);
        let atual = escolhas.iter().position(|e| *e == self.config.discord);
        let valor = atual.map(|i| opcoes[i].nome.clone()).unwrap_or_default();
        let nota = t!("Mostra o jogo aberto no seu perfil do Discord.");
        if let Some(i) = menus::escolha(ui, &mov, t!("Atividade no Discord"), nota, atual, &valor, &opcoes) {
            self.acoes.push(Acao::NoDiscord(escolhas[i]));
        }
        risco(ui);
        let escolhas = [None, Some(90), Some(100), Some(110), Some(125), Some(150)];
        let nome = |t: &config::TamanhoDaTela| Opcao::nova(t.map_or(t!("Automático").into(), |t| format!("{t}%")));
        let opcoes: Vec<Opcao> = escolhas.iter().map(nome).collect();
        let atual = escolhas.iter().position(|e| *e == self.config.tamanho);
        let valor = atual.map(|i| opcoes[i].nome.clone()).unwrap_or_default();
        let nota = t!("Textos, botões e capas maiores ou menores. No automático, segue a sua tela.");
        if let Some(i) = menus::escolha(ui, &mov, t!("Tamanho da interface"), nota, atual, &valor, &opcoes) {
            self.acoes.push(Acao::Tamanho(escolhas[i]));
        }
        risco(ui);
        let nota = t!("Tira as animações e o vidro. Gasta menos do computador.");
        if let Some(sim) = menus::interruptor(ui, &mov, !self.config.animacoes, t!("Reduzir efeitos"), nota) {
            self.acoes.push(Acao::Animar(!sim));
        }
        risco(ui);
        let nota = t!("Enquanto você joga, reduz os efeitos e a memória. O backup continua.");
        if let Some(sim) = menus::interruptor(ui, &mov, self.config.modo_leve, t!("Modo leve com jogo aberto"), nota) {
            self.acoes.push(Acao::ModoLeve(sim));
        }
    }

    fn ajustes_do_salvamento(&mut self, ui: &mut Ui) {
        let mov = self.mov;
        let atual = self.salvamento();
        let escolhas = [Automatico::Ligado, Automatico::UmaHora, Automatico::Desligado];
        let opcoes = [t!("Ativado"), t!("Pausar backup por 1 hora"), t!("Desativado")].map(Opcao::nova);
        let valor = match (atual, self.config.pausado_ate) {
            (Automatico::UmaHora, Some(ate)) => t!("Backup pausado até {0}", ate.format("%H:%M")),
            (Automatico::Desligado, _) => t!("Desativado").into(),
            _ => t!("Ativado").into(),
        };
        let nota = if self.config.destino_confirmado {
            t!("Salva durante o jogo e de novo quando você fecha.")
        } else {
            t!("Começa depois que você escolher onde salvar.")
        };
        let posicao = escolhas.iter().position(|e| *e == atual);
        if let Some(i) = menus::escolha(ui, &mov, t!("Backup automático"), nota, posicao, &valor, &opcoes) {
            self.acoes.push(Acao::Automatico(escolhas[i]));
        }
        risco(ui);
        let opcoes = INTERVALOS.map(|m| Opcao::nova(t!("{0} min", m)));
        let atual = INTERVALOS.iter().position(|m| *m == self.config.intervalo);
        let valor = t!("{0} min", self.config.intervalo);
        if let Some(i) = menus::escolha(ui, &mov, t!("Salvar a cada"), "", atual, &valor, &opcoes) {
            self.acoes.push(Acao::Intervalo(INTERVALOS[i]));
        }
        risco(ui);
        let nome = |n: u32| t!("{0} automáticos", n);
        let opcoes = MANTER.map(|n| Opcao {
            nome: nome(n),
            nota: t!("e {0} de quando o jogo fechou", n * 3),
            ..Opcao::default()
        });
        let atual = MANTER.iter().position(|n| *n == self.config.manter);
        let nota = t!("Os que você faz manualmente nunca são apagados sozinhos.");
        let valor = nome(self.config.manter);
        if let Some(i) = menus::escolha(ui, &mov, t!("Backups por jogo"), nota, atual, &valor, &opcoes) {
            self.acoes.push(Acao::Manter(MANTER[i]));
        }
        risco(ui);
        let nota = t!("Steam, Epic e GOG já guardam esses saves. Desligado, eles não ocupam espaço aqui.");
        let ligado = self.config.tambem_com_a_loja;
        if let Some(sim) = menus::interruptor(ui, &mov, ligado, t!("Incluir jogos com nuvem da loja"), nota) {
            self.acoes.push(Acao::TambemComALoja(sim));
        }
        risco(ui);
        let nota = t!("Mostra um aviso quando você fecha o jogo e o backup é feito.");
        if let Some(sim) = menus::interruptor(ui, &mov, self.config.avisar, t!("Notificar ao salvar"), nota) {
            self.acoes.push(Acao::Avisar(sim));
        }
    }

    fn ajustes_do_destino(&mut self, ui: &mut Ui) {
        let mov = self.mov;
        self.escolher_destino(ui);
        risco(ui);
        let destino = self.config.destino.clone();
        let caminho = destino.display().to_string();
        if destino.is_dir() {
            if menus::com_botao(ui, &mov, t!("Pasta dos backups"), &caminho, t!("Abrir")) {
                self.acoes.push(Acao::Abrir(destino));
            }
            risco(ui);
            let (total_copias, total_bytes) = self.jogos.iter().fold((0usize, 0u64), |(n, b), j| {
                let (cn, cb) = j.todas_as_copias().fold((0usize, 0u64), |(qn, qb), c| (qn + 1, qb + c.tamanho));
                (n + cn, b + cb)
            });
            let nota_espaco = if total_copias == 0 {
                t!("Nenhum backup local ainda.").into()
            } else {
                t!("{0} em {1} backups locais.", style::tamanho(total_bytes), total_copias)
            };
            if menus::com_botao(ui, &mov, t!("Espaço ocupado"), &nota_espaco, t!("Ver")) {
                self.acoes.push(Acao::Janela(Janela::EspacoLocal));
            }
            risco(ui);
            let nota = t!("Copia o backup mais recente de cada jogo para um pendrive ou outra pasta.");
            if menus::com_botao(ui, &mov, t!("Exportar todos os backups"), nota, t!("Exportar"))
                && self.ocupado.is_none()
            {
                self.acoes.push(Acao::Escolher(Escolha::ExportarTudo));
            }
            risco(ui);
            let nota = t!("Traz de volta os backups de uma pasta exportada ou de outro computador.");
            if menus::com_botao(ui, &mov, t!("Importar pacote de backups"), nota, t!("Importar"))
                && self.ocupado.is_none()
            {
                self.acoes.push(Acao::Escolher(Escolha::ImportarTudo));
            }
            risco(ui);
            let nota = t!("Testa todos os backups locais (.zip) para conferir se nenhum arquivo corrompeu.");
            if menus::com_botao(ui, &mov, t!("Verificar integridade dos backups"), nota, t!("Verificar"))
                && self.ocupado.is_none()
            {
                self.acoes.push(Acao::VerificarIntegridade);
            }
        } else if menus::com_botao(ui, &mov, t!("A pasta ainda não existe"), &caminho, t!("Criar e testar")) {
            self.acoes.push(Acao::UsarDestino(destino));
        }
        let faltam = self.para_trazer().len();
        if faltam > 0 {
            risco(ui);
            let nota = t!("Seus backups de outro computador, ou de jogos sem save aqui: {0}.", faltam);
            if menus::com_botao(ui, &mov, t!("Trazer saves para este computador"), &nota, t!("Ver")) {
                self.acoes.push(Acao::VerTraslado);
            }
        }
    }

    /// Onde os backups estão e um botão para cada lugar que dá para usar: este computador, as nuvens da própria pessoa
    /// e outra pasta.
    pub fn escolher_destino(&mut self, ui: &mut Ui) {
        let mov = self.mov;
        let destino = self.config.destino.clone();
        let nuvem = config::nuvem_da_pasta(&destino);
        let aqui = config::destino_padrao();
        let existe = destino.is_dir();
        let titulo = match nuvem {
            Some(nuvem) if existe => t!("Conectado ao {0}", nuvem),
            Some(nuvem) => t!("Não encontrei a pasta do {0}", nuvem),
            None if destino == aqui => t!("Só neste {0}", style::APARELHO),
            None => destino.file_name().unwrap_or(destino.as_os_str()).to_string_lossy().into_owned(),
        };
        let nota = match (nuvem, self.espaco_livre) {
            (Some(nuvem), _) if !existe => t!("Abra o {0} e confira se você entrou na conta. Os backups continuam lá.", nuvem),
            (_, Some(livre)) if existe && livre < POUCO_ESPACO => {
                t!("Pouco espaço: só {0} livres. Os próximos backups podem falhar.", style::tamanho(livre))
            }
            (Some(nuvem), _) => t!("Seus backups vão para a sua conta do {0}.", nuvem),
            (None, _) if self.config.nuvem.is_some() => {
                t!("Os mais novos vão também para a nuvem do {0}.", saveplus_core::NOME)
            }
            (None, _) => t!("Conecte uma nuvem sua para não depender de um computador só.").into(),
        };
        if nuvem.is_some() {
            // Desconectar só muda para onde vão os próximos. Nada é apagado da nuvem.
            if menus::com_botao(ui, &mov, &titulo, &nota, t!("Desconectar")) && self.ocupado.is_none() {
                self.acoes.push(Acao::UsarDestino(aqui.clone()));
            }
        } else {
            menus::com_texto(ui, &titulo, &nota);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let mut ja_marcado = destino == aqui;
            if self.selo_de_lugar(ui, icone::APARELHO, &t!("Neste {0}", style::APARELHO), ja_marcado, "") {
                self.acoes.push(Acao::UsarDestino(aqui));
            }
            for (nome, site) in config::PROGRAMAS_DE_NUVEM {
                let glifo = icone::logo(nome).unwrap_or(icone::NUVEM);
                let pastas: Vec<PathBuf> = self.nuvens.iter().filter(|(n, _)| n == nome).map(|(_, p)| p.clone()).collect();
                if pastas.is_empty() {
                    let marcado = nuvem == Some(nome);
                    ja_marcado |= marcado;
                    let dica = t!("Falta instalar o programa do {0}. Clique para abrir o site.", nome);
                    if self.selo_de_lugar(ui, glifo, nome, marcado, &dica) {
                        self.acoes.push(Acao::BaixarNuvem(nome, site));
                    }
                }
                // Com mais de uma conta, cada pasta tem o seu botão, e o caminho aparece na dica.
                for raiz in pastas {
                    let marcado = destino.starts_with(&raiz);
                    ja_marcado |= marcado;
                    let pasta = config::pasta_das_copias(&raiz);
                    let dica = pasta.display().to_string();
                    if ui.push_id(&raiz, |ui| self.selo_de_lugar(ui, glifo, nome, marcado, &dica)).inner {
                        self.acoes.push(Acao::UsarDestino(pasta));
                    }
                }
            }
            if self.selo_de_lugar(ui, icone::PASTA, t!("Outra pasta"), !ja_marcado, "") {
                self.acoes.push(Acao::Escolher(Escolha::Destino));
            }
        });
        ui.add_space(8.0);
    }

    /// Um lugar para os backups. Devolve se a pessoa quer usar este. No que já está em uso, só "Outra pasta" responde.
    fn selo_de_lugar(&self, ui: &mut Ui, glifo: &str, nome: &str, marcado: bool, dica: &str) -> bool {
        let cor = if marcado { style::texto() } else { style::cor_fraca() };
        let letras = style::cortado(ui, nome, FontId::proportional(13.0), cor, 150.0);
        let largura = letras.size().x + if marcado { 68.0 } else { 48.0 };
        let (area, resposta) = ui.allocate_exact_size(vec2(largura, 34.0), Sense::click());
        resposta.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, marcado, nome));
        let h = self.mov.chave(ui.ctx(), resposta.id, resposta.hovered(), RAPIDO);
        style::pintar_pilula_vidro(ui.painter(), area, 17.0, if marcado { 1.0 } else { h });
        let pintor = ui.painter();
        if marcado {
            style::pintar_icone(pintor, pos2(area.right() - 19.0, area.center().y), icone::CHECK, 14.0, style::destaque());
        }
        if resposta.has_focus() {
            pintor.rect_stroke(area, 17.0, Stroke::new(2.0, style::texto()), StrokeKind::Outside);
        }
        style::pintar_icone(pintor, pos2(area.left() + 21.0, area.center().y), glifo, 17.0, cor);
        pintor.galley(pos2(area.left() + 36.0, area.center().y - letras.size().y / 2.0), letras, cor);
        let resposta = resposta.on_hover_cursor(egui::CursorIcon::PointingHand);
        let resposta = if dica.is_empty() { resposta } else { resposta.on_hover_text(dica) };
        resposta.clicked() && self.ocupado.is_none() && (!marcado || glifo == icone::PASTA)
    }

    fn ajustes_da_biblioteca(&mut self, ui: &mut Ui) {
        let mov = self.mov;
        let nota = t!("Da Steam e, para os outros jogos, da Microsoft Store.");
        if let Some(sim) = menus::interruptor(ui, &mov, self.config.baixar_capas, t!("Baixar capas"), nota) {
            self.acoes.push(Acao::BaixarCapas(sim));
        }
        risco(ui);
        let nota = if self.config.usar_sgdb {
            t!("Ativado. Busca capas, fundos e logos para emuladores e jogos fora da Steam.")
        } else {
            t!("Opcional: chave gratuita para buscar capas, fundos e logos de emuladores e jogos fora da Steam.")
        };
        let rotulo = if self.config.usar_sgdb { t!("Gerenciar") } else { t!("Configurar") };
        if menus::com_botao(ui, &mov, "SteamGridDB", nota, rotulo) {
            self.acoes.push(Acao::Janela(Janela::Sgdb(String::new())));
        }
        risco(ui);
        let nota = t!("Cada subpasta com nome de jogo entra na biblioteca.");
        if menus::com_botao(ui, &mov, t!("Pastas de jogos"), nota, t!("Adicionar pasta")) {
            self.acoes.push(Acao::Escolher(Escolha::PastaDeJogos));
        }
        for (i, pasta) in self.config.pastas_de_jogos.iter().enumerate() {
            let nome = pasta.file_name().unwrap_or(pasta.as_os_str()).to_string_lossy();
            if menus::com_botao(ui, &mov, &nome, &pasta.display().to_string(), t!("Remover")) {
                self.acoes.push(Acao::TirarPastaDeJogos(i));
            }
        }
        risco(ui);
        let nota = if self.procurando { t!("Procurando jogos") } else { "" };
        if menus::com_botao(ui, &mov, t!("Buscar jogos de novo"), nota, t!("Buscar")) && !self.procurando {
            self.acoes.push(Acao::Procurar);
        }
        // As que ainda não foram vistas ficam no aviso embaixo do perfil.
        if !self.sugestoes.is_empty() && self.sugestoes_novas() == 0 {
            risco(ui);
            let nota = style::contar_jogos(self.sugestoes.len());
            if menus::com_botao(ui, &mov, t!("Saves para conferir"), &nota, t!("Conferir")) {
                self.acoes.push(Acao::Janela(self.janela_das_sugestoes()));
            }
        }
        let removidos = self.config.jogos.values().filter(|a| a.oculto).count();
        if removidos > 0 {
            risco(ui);
            let nota = style::contar_jogos(removidos);
            if menus::com_botao(ui, &mov, t!("Jogos removidos da biblioteca"), &nota, t!("Ver")) {
                self.acoes.push(Acao::Janela(Janela::Removidos));
            }
        }
    }

    fn ajustes_do_app(&mut self, ui: &mut Ui) {
        let mov = self.mov;
        let versao = t!("Versão {0}", env!("CARGO_PKG_VERSION"));
        if menus::com_botao(ui, &mov, &t!("Sobre o {0}", saveplus_core::NOME), &versao, t!("Ver")) {
            self.acoes.push(Acao::Janela(Janela::Sobre));
        }
        risco(ui);
        let (nota, botao, acao) = match &self.versao {
            Versao::Parada => (String::new(), t!("Buscar"), Some(Acao::BuscarVersao)),
            Versao::Procurando => (t!("Buscando...").into(), t!("Buscar"), None),
            Versao::EmDia => (t!("Você já tem a mais nova.").into(), t!("Buscar"), Some(Acao::BuscarVersao)),
            Versao::NadaPublicado => {
                (t!("Nenhuma versão foi publicada ainda.").into(), t!("Buscar"), Some(Acao::BuscarVersao))
            }
            Versao::Baixando(v) => (t!("Baixando a versão {0}...", v), t!("Buscar"), None),
            Versao::Pronta(v) => {
                (t!("A versão {0} está pronta para usar.", v), t!("Atualizar agora"), Some(Acao::TrocarDeVersao))
            }
            Versao::NaPagina(v, pagina) => {
                (t!("A versão {0} já saiu.", v), t!("Ver"), Some(Acao::AbrirPagina(pagina.clone())))
            }
            Versao::Falhou(e) => (e.clone(), t!("Buscar"), Some(Acao::BuscarVersao)),
        };
        if menus::com_botao(ui, &mov, t!("Versão nova"), &nota, botao) {
            self.acoes.extend(acao);
        }
        risco(ui);
        let nota = t!("Baixa a versão nova e troca quando você abrir o app de novo.");
        if let Some(sim) = menus::interruptor(ui, &mov, self.config.atualizar, t!("Atualizar sozinho"), nota) {
            self.acoes.push(Acao::AtualizarSozinho(sim));
        }
        risco(ui);
        let nota = t!("Fecha de vez e para o backup automático.");
        if menus::com_botao(ui, &mov, &t!("Sair do {0}", saveplus_core::NOME), nota, t!("Sair")) {
            self.acoes.push(Acao::Sair);
        }
    }

    /// Tudo aqui abre o GitHub no navegador. A pessoa revê e publica, e o app não envia nada.
    fn ajustes_da_ajuda(&mut self, ui: &mut Ui) {
        let mov = self.mov;
        let nota = t!("Abre o GitHub com a versão e o sistema preenchidos. Você revisa antes de publicar.");
        if menus::com_botao(ui, &mov, t!("Algo deu errado?"), nota, t!("Reportar um bug")) {
            self.acoes.push(Acao::Relatar(Assunto::Bug));
        }
        risco(ui);
        let nota = t!("As ideias ficam públicas no GitHub, para outras pessoas comentarem.");
        if menus::com_botao(ui, &mov, t!("Tem uma ideia?"), nota, t!("Sugerir algo")) {
            self.acoes.push(Acao::Relatar(Assunto::Ideia));
        }
        risco(ui);
        let nota = t!("Versão, sistema e opções do app, para colar no relato. Sem nomes, pastas ou jogos.");
        if menus::com_botao(ui, &mov, t!("Detalhes técnicos"), nota, t!("Copiar")) {
            ui.ctx().copy_text(saveplus_core::bug_report::detalhes(&self.config));
            self.recado(Ok(t!("Detalhes copiados.").into()));
        }
        risco(ui);
        let nota = t!("Só quem cuida do projeto vê, até estar corrigida.");
        if menus::com_botao(ui, &mov, t!("Falha de segurança"), nota, t!("Avisar")) {
            self.acoes.push(Acao::Relatar(Assunto::Seguranca));
        }
    }

    /// Nome da conta, ou como chamar quem não tem uma.
    pub fn nome_da_pessoa(&self) -> &str {
        match &self.config.nuvem {
            Some(nome) if nome.is_empty() => t!("Sua conta"),
            Some(nome) => nome,
            None => t!("Convidado"),
        }
    }

    /// A foto redonda da pessoa. Prioriza a foto personalizada local, depois a da conta, depois a inicial.
    pub fn pintar_foto(&self, pintor: &egui::Painter, area: Rect) {
        let raio = area.width() / 2.0;
        // Tudo com a mesma forma, para o arredondamento em pixels mover o conjunto por igual.
        pintor.rect_filled(area, raio, style::realce());
        let local_chave = self.config.foto_local.as_ref().map(|p| format!("local:{}", p.display()));
        let pintou_local = local_chave.as_deref().is_some_and(|k| self.pintar_foto_de(pintor, area, k));
        if !pintou_local {
            if self.config.nuvem.is_none() {
                style::pintar_icone(pintor, area.center(), icone::PESSOA, raio, style::texto());
            } else if !self.pintar_foto_de(pintor, area, &self.config.foto) {
                let letra: String = self.nome_da_pessoa().chars().take(1).flat_map(char::to_uppercase).collect();
                let letras = pintor.layout_no_wrap(letra, FontId::new(raio, style::forte()), style::texto());
                pintor.galley(area.center() - letras.size() / 2.0, letras, style::texto());
            }
        }
        pintor.rect_stroke(area, raio, Stroke::new(1.0, style::realce()), StrokeKind::Inside);
    }

    /// Devolve `false` se esta foto ainda não chegou.
    fn pintar_foto_de(&self, pintor: &egui::Painter, area: Rect, endereco: &str) -> bool {
        let Some(Some(foto)) = self.fotos.get(endereco) else { return false };
        let uv = style::cobrir(foto.resolution_vec2(), area.size(), 1.0);
        let forma = egui::epaint::RectShape::filled(area, area.width() / 2.0, egui::Color32::WHITE);
        pintor.add(forma.with_texture(foto.id(), uv));
        true
    }

    /// Os serviços ligados, para a pessoa escolher de qual vem a foto. Quem está sem foto aparece com um mais, que abre
    /// a página da conta para buscar. Só some quando não há o que escolher nem o que buscar.
    fn escolher_foto(&mut self, ui: &mut Ui, conta: &Conta) {
        let ligados: Vec<_> = SERVICOS
            .into_iter()
            .filter_map(|(codigo, nome)| {
                let servico = conta.servicos.iter().find(|s| s.servico == codigo)?;
                Some((nome, servico))
            })
            .collect();
        if ligados.is_empty() || (ligados.len() == 1 && !ligados[0].1.foto.is_empty()) {
            return;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.set_min_height(40.0);
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(style::fraco(t!("Foto do perfil")));
            for (nome, servico) in ligados {
                let sem_foto = servico.foto.is_empty();
                let atual = !sem_foto && servico.servico == conta.foto_de;
                let (area, resposta) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
                let dito = if sem_foto { t!("Buscar a foto no {0}", nome) } else { t!("Usar a foto do {0}", nome) };
                resposta.widget_info(|| match sem_foto {
                    true => egui::WidgetInfo::labeled(egui::Role::Button, true, &dito),
                    false => egui::WidgetInfo::selected(egui::Role::RadioButton, true, atual, &dito),
                });
                let h = self.mov.chave(ui.ctx(), resposta.id, resposta.hovered() || resposta.has_focus(), RAPIDO);
                let pintor = ui.painter();
                let foto = area.shrink(3.0);
                if sem_foto || !self.pintar_foto_de(pintor, foto, &servico.foto) {
                    pintor.rect_filled(foto, foto.width() / 2.0, style::realce());
                }
                if sem_foto {
                    style::pintar_icone(pintor, area.center(), icone::MAIS, 16.0, style::texto());
                }
                let anel = if atual { style::destaque() } else { style::mistura(style::linha(), style::cor_fraca(), h) };
                pintor.circle_stroke(area.center(), 19.0, Stroke::new(if atual { 2.0 } else { 1.5 }, anel));
                // A logo diz de onde é a foto.
                let selo = area.right_bottom() - vec2(7.0, 7.0);
                pintor.circle_filled(selo, 9.0, style::menu());
                style::pintar_icone(pintor, selo, icone::logo(nome).unwrap_or_default(), 12.0, style::texto());
                let clicou = resposta.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(dito).clicked();
                if clicou && sem_foto {
                    self.acoes.push(Acao::LigarServico);
                } else if clicou && !atual {
                    self.acoes.push(Acao::EscolherFoto(servico.servico.clone()));
                }
            }
            if !conta.foto_escolhida.is_empty() && ui.link(t!("Voltar para o automático")).clicked() {
                self.acoes.push(Acao::EscolherFoto(String::new()));
            }
        });
    }

    /// O nome da pessoa e, ao lado, o lápis para escrever outro. `escolhido` só existe em uma nuvem que deixa trocar.
    fn nome_no_cartao(&mut self, ui: &mut Ui, escolhido: Option<&str>) {
        let fonte = FontId::new(19.0, style::forte());
        let Some(escolhido) = escolhido else {
            self.nick = None;
            let nome = RichText::new(self.nome_da_pessoa()).font(fonte);
            ui.add(egui::Label::new(nome).truncate());
            return;
        };
        let Some(mut texto) = self.nick.take() else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let nome = style::cortado(ui, self.nome_da_pessoa(), fonte, style::texto(), ui.available_width() - 34.0);
                ui.label(nome);
                let (area, resposta) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Mudar o nick")));
                let h = self.mov.chave(ui.ctx(), resposta.id, resposta.hovered(), RAPIDO);
                ui.painter().rect_filled(area, 13.0, style::realce().gamma_multiply(h));
                if resposta.has_focus() {
                    ui.painter().rect_stroke(area, 13.0, Stroke::new(2.0, style::texto()), StrokeKind::Inside);
                }
                let cor = style::mistura(style::cor_fraca(), style::texto(), h);
                style::pintar_icone(ui.painter(), area.center(), icone::LAPIS, 15.0, cor);
                if resposta.on_hover_text(t!("Mudar o nick")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.nick = Some(self.nome_da_pessoa().to_string());
                }
            });
            return;
        };
        let id = egui::Id::unique("nick da conta");
        let nova = ui.memory(|m| !m.has_focus(id)) && ui.data(|d| d.get_temp::<bool>(id).is_none());
        let campo = ui.add(
            egui::TextEdit::singleline(&mut texto)
                .id(id)
                .font(FontId::proportional(15.0))
                .align(egui::Align2::LEFT_CENTER)
                .char_limit(32)
                .margin(egui::Margin::symmetric(12, 6))
                .desired_width(ui.available_width().min(260.0)),
        );
        if nova {
            campo.request_focus();
            ui.data_mut(|d| d.insert_temp(id, true));
        }
        let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        let mut acabou = campo.lost_focus() && (enter || esc);
        let limpo = texto.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut salvar = campo.lost_focus() && enter;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            salvar |= ui.link(t!("Salvar")).clicked();
            acabou |= ui.link(t!("Cancelar")).clicked();
            if !escolhido.is_empty() && ui.link(t!("Voltar para o automático")).clicked() {
                self.acoes.push(Acao::EscolherNome(String::new()));
                acabou = true;
            }
        });
        if salvar {
            if !limpo.is_empty() && limpo != self.nome_da_pessoa() {
                self.acoes.push(Acao::EscolherNome(limpo));
            }
            acabou = true;
        }
        if acabou {
            ui.data_mut(|d| d.remove::<bool>(id));
        } else {
            self.nick = Some(texto);
        }
    }

    fn ajuste_conta(&mut self, ui: &mut Ui) {
        let mov = self.mov;
        let ligada = self.config.nuvem.is_some();
        let (conta, problema) = match &self.nuvem {
            Some(n) => (n.conta.clone(), n.problema.clone()),
            None => (None, None),
        };
        ui.horizontal(|ui| {
            let (foto, resp_foto) = ui.allocate_exact_size(vec2(60.0, 60.0), Sense::click());
            self.pintar_foto(ui.painter(), foto);
            let h_foto = self.mov.chave(ui.ctx(), resp_foto.id, resp_foto.hovered(), RAPIDO);
            if h_foto > 0.01 {
                let mut pintor = ui.painter().clone();
                pintor.multiply_opacity(h_foto);
                pintor.rect_filled(foto, 30.0, egui::Color32::from_black_alpha(130));
                style::pintar_icone(&pintor, foto.center(), icone::IMAGEM, 20.0, style::SOBRE_ARTE);
            }
            if resp_foto
                .on_hover_text(t!("Trocar foto de perfil"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.acoes.push(Acao::Escolher(Escolha::FotoPerfil));
            }
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 150.0).max(120.0));
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add_space(6.0);
                let escolhido = conta.as_ref().filter(|_| ligada).and_then(|c| c.nome_escolhido.as_deref());
                self.nome_no_cartao(ui, escolhido);
                let nota = match config::nuvem_da_pasta(&self.config.destino) {
                    _ if !ligada => t!("Seus saves ficam só neste computador.").into(),
                    Some(nuvem) => t!("Seus backups vão para o seu {0}, e não para cá.", nuvem),
                    None => t!("Sua conta do {0}", saveplus_core::NOME),
                };
                ui.add(egui::Label::new(style::fraco(nota)).truncate());
                if self.config.foto_local.is_some()
                    && ui.link(t!("Usar foto da conta")).clicked()
                {
                    self.acoes.push(Acao::LimparFotoLocal);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !ligada {
                    if pilula(ui, &mov, icone::ENTRAR, t!("Entrar"), Tom::Principal, true).clicked() {
                        self.acoes.push(Acao::AbrirEntrada);
                    }
                } else if pilula(ui, &mov, "", t!("Sair da conta"), Tom::Suave, true).clicked() {
                    self.acoes.push(Acao::SairDaNuvem);
                }
            });
        });
        if !ligada {
            return;
        }
        if let Some(conta) = &conta {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for (codigo, nome) in SERVICOS {
                    let ligado = conta.entradas.iter().any(|e| e == codigo);
                    if !ligado && !self.config.entradas.iter().any(|e| e == codigo) {
                        continue;
                    }
                    // O nome em cada serviço ajuda quem tem mais de uma conta.
                    let apelido = conta.servicos.iter().find(|s| s.servico == codigo).map(|s| s.nome.as_str());
                    if self.selo_de_servico(ui, nome, ligado, apelido.unwrap_or_default()) {
                        self.acoes.push(Acao::LigarServico);
                    }
                }
            });
            self.escolher_foto(ui, conta);
            ui.add_space(8.0);
            let cheio = (conta.usado as f32 / conta.limite.max(1) as f32).clamp(0.0, 1.0);
            let (barra, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
            ui.painter().rect_filled(barra, 3.0, style::realce());
            let cheia = Rect::from_min_size(barra.min, vec2((barra.width() * cheio).max(6.0), 6.0));
            ui.painter().rect_filled(cheia, 3.0, style::destaque());
            let (usado, limite) = (style::tamanho(conta.usado), style::tamanho(conta.limite));
            let uso = t!(
                "Usado: {0} de {1}. Ficam os {2} últimos backups de cada jogo.",
                usado,
                limite,
                conta.copias_por_jogo
            );
            ui.label(style::fraco(uso));
            let tem_copias = self.nuvem.as_ref().is_some_and(|n| !n.copias.is_empty());
            let fora = self.sem_nuvem();
            let faltam = self.para_trazer().iter().filter(|a| matches!(a.fonte, Fonte::Nuvem(_))).count();
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if style::pilula_pequena(ui, &mov, icone::NA_NUVEM, t!("Sincronizar agora"), self.ocupado.is_none())
                    .clicked()
                {
                    self.acoes.push(Acao::SincronizarNuvem);
                }
                if tem_copias
                    && style::pilula_pequena(ui, &mov, icone::NUVEM, t!("O que ocupa espaço"), self.ocupado.is_none())
                        .clicked()
                {
                    self.acoes.push(Acao::Janela(Janela::Espaco(self.espaco_na_nuvem())));
                }
                if !fora.is_empty()
                    && style::pilula_pequena(
                        ui,
                        &mov,
                        icone::FAZER_BACKUP,
                        &t!("Fora da nuvem ({0})", fora.len()),
                        true,
                    )
                    .clicked()
                {
                    self.acoes.push(Acao::Janela(Self::janela_de_reenvio(fora)));
                }
                if faltam > 0
                    && style::pilula_pequena(
                        ui,
                        &mov,
                        icone::BAIXAR,
                        &t!("Baixar saves da nuvem ({0})", faltam),
                        true,
                    )
                    .clicked()
                {
                    self.acoes.push(Acao::VerTraslado);
                }
            });
        }
        if let Some(problema) = &problema {
            // Com a nuvem ligada, é um aviso sobre um backup, que segue salvo no computador.
            ui.label(RichText::new(problema).color(if conta.is_none() { style::vermelho() } else { style::claro() }));
        }
        let faltam_sem_conta = if conta.is_none() {
            self.para_trazer().iter().filter(|a| matches!(a.fonte, Fonte::Nuvem(_))).count()
        } else {
            0
        };
        let parada = problema.is_some() && conta.is_none();
        if parada || faltam_sem_conta > 0 {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if parada && style::pilula_pequena(ui, &mov, "", t!("Tentar de novo"), true).clicked() {
                    self.acoes.push(Acao::ReligarNuvem);
                }
                if faltam_sem_conta > 0
                    && style::pilula_pequena(
                        ui,
                        &mov,
                        icone::BAIXAR,
                        &t!("Baixar saves da nuvem ({0})", faltam_sem_conta),
                        true,
                    )
                    .clicked()
                {
                    self.acoes.push(Acao::VerTraslado);
                }
            });
        }
    }

    /// Um serviço ligado à conta ou, vazado, um que ainda dá para ligar. Devolve se a pessoa quer ligar.
    fn selo_de_servico(&self, ui: &mut Ui, nome: &str, ligado: bool, apelido: &str) -> bool {
        let texto = match (ligado, apelido) {
            (false, _) => t!("Conectar {0}", nome),
            (true, "") => nome.to_string(),
            (true, apelido) => apelido.to_string(),
        };
        let cor = if ligado { style::texto() } else { style::cor_fraca() };
        let letras = style::cortado(ui, &texto, FontId::proportional(13.0), cor, 150.0);
        let largura = letras.size().x + if ligado { 68.0 } else { 48.0 };
        let (area, resposta) = ui.allocate_exact_size(vec2(largura, 34.0), Sense::click());
        let dito = if ligado { t!("{0}, conectado à conta", nome) } else { texto.clone() };
        resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &dito));
        let h = self.mov.chave(ui.ctx(), resposta.id, resposta.hovered(), RAPIDO);
        let pintor = ui.painter();
        if ligado {
            pintor.rect_filled(area, 17.0, style::mistura(style::campo(), style::realce(), h));
            pintor.rect_stroke(area, 17.0, Stroke::new(1.0, style::mistura(style::linha(), style::cor_fraca(), h)), StrokeKind::Inside);
            style::pintar_icone(pintor, pos2(area.right() - 19.0, area.center().y), icone::CHECK, 14.0, style::destaque());
        } else {
            pintor.rect_filled(area, 17.0, style::campo().gamma_multiply(h));
            pintor.rect_stroke(area, 17.0, Stroke::new(1.0, style::mistura(style::linha(), style::texto(), h)), StrokeKind::Inside);
        }
        if resposta.has_focus() {
            pintor.rect_stroke(area, 17.0, Stroke::new(2.0, style::texto()), StrokeKind::Outside);
        }
        let logo = icone::logo(nome).unwrap_or_default();
        style::pintar_icone(pintor, pos2(area.left() + 21.0, area.center().y), logo, 17.0, cor);
        pintor.galley(pos2(area.left() + 36.0, area.center().y - letras.size().y / 2.0), letras, cor);
        resposta.on_hover_text(dito).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    /// Como está o salvamento automático agora.
    pub fn salvamento(&self) -> Automatico {
        match self.config.pausado_ate {
            _ if !self.config.automatico => Automatico::Desligado,
            Some(ate) if ate > Local::now().naive_local() => Automatico::UmaHora,
            _ => Automatico::Ligado,
        }
    }

    /// O único lugar dos avisos, embaixo do perfil. Primeiro o que pode fazer perder save, depois o que só espera uma
    /// escolha. Trazer saves de outro computador não é um aviso: fica como opção em "Onde salvar".
    fn desenhar_atencao(&mut self, ui: &mut Ui) {
        let mut linhas: Vec<(bool, String, String, &'static str, Acao)> = Vec::new();
        for jogo in &self.jogos {
            let nota = if jogo.sumiu() {
                t!("O save sumiu ou ficou vazio").to_string()
            } else if jogo.suspeita().is_some() {
                t!("Este save parece corrompido").to_string()
            } else if let Some(f) = jogo.falha.as_ref().filter(|f| f.permissao || !jogo.saves.is_empty()) {
                f.texto.clone()
            } else {
                continue;
            };
            let abrir = Acao::AbrirJogo(jogo.chave.clone(), None);
            linhas.push((true, jogo.titulo().to_string(), nota, t!("Ver jogo"), abrir));
        }
        let duvidas = self.em_duvida().len();
        if duvidas > 0 {
            let titulo = t!("Escolher entre o save daqui e o da nuvem").to_string();
            let nota = t!(
                "{0}. Até você escolher, os backups deles ficam só neste computador.",
                style::contar_jogos(duvidas)
            );
            linhas.push((false, titulo, nota, t!("Escolher"), Acao::Janela(Janela::DaquiOuDaNuvem)));
        }
        let sugestoes = self.sugestoes_novas();
        if sugestoes > 0 {
            let titulo = if sugestoes == 1 {
                t!("Talvez eu tenha achado mais 1 save").into()
            } else {
                t!("Talvez eu tenha achado mais {0} saves", sugestoes)
            };
            let nota = t!("Não tenho certeza de que são seus. Confira antes de eu fazer backup.").to_string();
            linhas.push((false, titulo, nota, t!("Conferir"), Acao::Janela(self.janela_das_sugestoes())));
        }
        if linhas.is_empty() {
            return;
        }
        let grave = linhas.iter().any(|l| l.0);
        ui.add_space(12.0);
        cartao(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                let cor = if grave { style::vermelho() } else { style::texto() };
                ui.label(style::icone_texto(icone::ALERTA, 18.0, cor));
                ui.label(style::titulo(t!("Precisa de atenção")));
            });
            for (i, (_, titulo, nota, botao, acao)) in linhas.into_iter().enumerate() {
                if i > 0 {
                    risco(ui);
                }
                if menus::com_botao(ui, &self.mov, &titulo, &nota, botao) {
                    self.acoes.push(acao);
                }
            }
            if sugestoes > 0 && ui.link(t!("Agora não")).clicked() {
                self.acoes.push(Acao::DispensarSugestoes);
            }
        });
    }
}
