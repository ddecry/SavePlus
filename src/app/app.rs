//! Estado do app e tudo o que acontece fora da tela.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, ColorImage, Rect, TextureHandle, TextureOptions};
use saveplus_core::updates;
use saveplus_core::database::Base;
use saveplus_core::library::{self, Jogo, Sugestao};
use saveplus_core::paths::Ambiente;
use saveplus_core::covers::{self, Tipo};
use saveplus_core::uploads::{self, Novidade, Pedido};
use saveplus_core::catalog::Catalogo;
use saveplus_core::config::{self, AjusteJogo, Config, Falha, NoDiscord, Ordem, Tema};
use saveplus_core::backups::{self, Copia, Guardado, Origem, Plano};
use saveplus_core::detection;
use saveplus_core::discord::{self, Atividade};
use saveplus_core::emulators;
use saveplus_core::cloud_space::{self, Fora, NaNuvem};
use saveplus_core::discovery::{Olheiro, Pista};
use saveplus_core::launcher;
use saveplus_core::cloud::{self, Conta, CopiaNaNuvem};
use saveplus_core::processes;
use saveplus_core::activity_log;
use saveplus_core::t;
use saveplus_core::translations::Idioma;
use saveplus_core::migration::{self, Achado, Fonte, Preparado};
use saveplus_core::watcher::{self, Cena, Evento, Vigia};

use crate::tray::{AcaoBandeja, Bandeja, EstadoBandeja};
use crate::style;
use crate::style::icone;
use crate::motion::{Mola, Movimento};
use crate::cover_wall::Parede;
use crate::game_search::Procura;
use crate::system;

/// Resultado de um trabalho feito em outra linha de execução.
enum Aviso {
    /// Está na hora de ver se há versão nova.
    HoraDeAtualizar,
    /// Como ficou a atualização, e se foi a pessoa que pediu.
    Versao(Versao, bool),
    CapaPublica(String, Option<String>),
    Lista(Ambiente, Vec<Jogo>, Vec<Sugestao>),
    Imagem {
        chave: String,
        tipo: Tipo,
        imagem: Option<ColorImage>,
        desfocada: Option<ColorImage>,
    },
    Copias {
        chave: String,
        copias: Vec<Copia>,
        conferido: bool,
        texto: Result<String, String>,
    },
    Todos {
        copias: Vec<(String, Vec<Copia>, bool)>,
        texto: Result<String, String>,
    },
    Andamento(String),
    Plano(String, Result<Plano, String>),
    Pasta(Escolha, Option<PathBuf>),
    Feito(Result<String, String>),
    Vigia(Evento),
    /// O que mudou enquanto um jogo sem save conhecido estava aberto. No fim, ele já fechou.
    Pistas {
        chave: String,
        pistas: Vec<Pista>,
        fim: bool,
    },
    Olheiro(String, Olheiro),
    Nuvem(Novidade),
    /// A pasta das cópias passou ou não no teste de gravação. Sem caminho, é a pasta que já estava em uso.
    Destino(Option<PathBuf>, Result<(), String>),
    /// As nuvens instaladas neste computador e o espaço livre na pasta dos backups.
    Nuvens(Vec<(String, PathBuf)>, Option<u64>),
    Foto(String, Option<ColorImage>),
    /// O jogo passou a usar outro dos saves dele.
    Perfil(String, String),
    /// Os saves já estão neste computador e cada um tem, ou não, para onde ir. O texto diz o que falhou.
    Traslado(Vec<Preparado>, Vec<String>),
    /// Resultado da verificação de integridade dos backups locais.
    Integridade(backups::RelatorioIntegridade),
    /// Concluiu uma operação em disco que altera os backups locais e pede recarga da lista.
    Recarregar(Result<String, String>),
}

/// Como está o salvamento automático.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Automatico {
    Ligado,
    /// Pausado até a hora anotada nos ajustes.
    UmaHora,
    Desligado,
}

/// Para que serve a pasta ou o arquivo que a pessoa está escolhendo.
#[derive(Clone)]
pub enum Escolha {
    PastaDeSave(String),
    ArquivoDeSave(String),
    Capa(String),
    FotoPerfil,
    ImportarZip(String),
    ImportarPasta(String),
    Exportar(PathBuf),
    ExportarTudo,
    ExportarVarios(Vec<String>),
    ImportarTudo,
    Destino,
    PastaDeJogos,
    /// O programa que o botão de jogar abre.
    Programa(String),
    PassoDoPlano(usize),
    /// Pasta de um save que está sendo trazido: a chave do jogo e o passo do plano dele.
    PassoDoTraslado(String, usize),
}

/// O que a pessoa pediu na tela. É executado depois de desenhar.
pub enum Acao {
    Ir(Pagina),
    /// Abre a página do jogo. O retângulo é de onde a capa sai voando.
    AbrirJogo(String, Option<Rect>),
    Filtrar(Filtro),
    Ordenar(Ordem),
    Guardar(String),
    GuardarTodos,
    GuardarVarios(Vec<String>),
    /// A pessoa concordou com os saves grandes.
    GuardarGrandes(Vec<String>, Vec<String>),
    AceitarGrande(String),
    UsarSugestoes(Vec<Sugestao>),
    /// Tira o aviso de saves achados da biblioteca.
    DispensarSugestoes,
    Procurar,
    Escolher(Escolha),
    /// A pessoa confirmou uma pasta que o app sugeriu.
    UsarPalpite(String, PathBuf),
    /// Nenhuma das pastas sugeridas é o save.
    EsquecerPalpites(String),
    TirarSave(String, PathBuf),
    VoltarAoAutomatico(String),
    CapaOriginal(String),
    LiberarPastas,
    VerRegistro,
    PlanejarRestauracao(String, PathBuf),
    Restaurar,
    ExcluirCopia(String, PathBuf),
    Adicionar(String),
    /// Tira da lista. O save e as cópias ficam onde estão.
    Remover(Vec<String>),
    /// Põe de volta na lista jogos que a pessoa removeu.
    TrazerDeVolta(Vec<String>),
    /// Para ou volta a guardar sozinho estes jogos.
    Pausar(Vec<String>, bool),
    ApagarCopias(Vec<String>),
    /// Troca o nome que aparece. Vazio volta ao original.
    Renomear(String, String),
    /// Cria a pasta, testa se dá para gravar nela e só então passa a usar.
    UsarDestino(PathBuf),
    /// Abre o site de uma nuvem que ainda não está neste computador.
    BaixarNuvem(&'static str, &'static str),
    /// Copia para a pasta em uso os backups da que estava antes.
    LevarBackups(PathBuf),
    TirarPastaDeJogos(usize),
    BaixarCapas(bool),
    Animar(bool),
    Tema(Tema),
    ModoLeve(bool),
    /// Buscar versões novas do app sozinho.
    AtualizarSozinho(bool),
    BuscarVersao,
    /// Fechar, instalar a versão que já está pronta e abrir de novo.
    TrocarDeVersao,
    AbrirPagina(String),
    /// Faz backup também dos jogos que a loja já guarda.
    TambemComALoja(bool),
    /// O mesmo, só para estes jogos.
    MesmoAssim(Vec<String>, bool),
    /// Tira estes jogos da nuvem do app. Os backups do computador ficam.
    TirarDaNuvem(Vec<String>),
    /// Se os backups destes jogos vão para a nuvem do app.
    SoAqui(Vec<String>, bool),
    Tamanho(config::TamanhoDaTela),
    /// De qual serviço vem a foto da conta. Vazio é o automático.
    EscolherFoto(String),
    /// O nick novo. Vazio volta para o automático.
    EscolherNome(String),
    /// Volta da foto personalizada local para a foto da conta (ou inicial).
    LimparFotoLocal,
    /// Salva ou remove a chave opcional do SteamGridDB no cofre do sistema.
    SalvarSgdb(String),
    RemoverSgdb,
    Automatico(Automatico),
    Manter(u32),
    Avisar(bool),
    AbrirComOComputador(bool),
    VerProgramas(String),
    LigarPrograma(String, PathBuf),
    DesligarPrograma(String, PathBuf),
    Intervalo(u32),
    ContinuarAberto(Option<bool>),
    /// `None` volta para o idioma do computador.
    Falar(Option<Idioma>),
    /// Entrar na nuvem com um destes serviços, como "discord".
    EntrarNaNuvem(&'static str),
    /// Usar só neste computador, sem conta.
    SerConvidado,
    /// Volta para a tela de entrada.
    AbrirEntrada,
    /// Abre a página em que a pessoa liga mais um serviço à conta dela.
    LigarServico,
    DesistirDaNuvem,
    SairDaNuvem,
    BaixarDaNuvem(String, CopiaNaNuvem),
    ApagarDaNuvem(CopiaNaNuvem),
    /// Tenta ler de novo a chave que o sistema não liberou.
    ReligarNuvem,
    Jogar(String),
    /// Nos jogos que esperavam uma escolha, vale o save deste computador.
    UsarOsDaqui,
    /// Mostra os saves da nuvem dos jogos em dúvida, para trazer.
    UsarOsDaNuvem,
    /// Passa a usar outro dos saves do jogo.
    TrocarSave(String, String),
    /// Cria um save com este nome, igual ao de agora ou começando do zero.
    CriarSave {
        chave: String,
        nome: String,
        do_zero: bool,
    },
    /// Apaga as cópias de um save que não está em uso.
    ApagarSave(String, String),
    /// Mostra os saves da conta e da pasta dos backups que ainda não estão nos jogos daqui.
    VerTraslado,
    /// Baixa o que falta e decide para onde cada save vai. Não mexe em nenhum jogo.
    PrepararTraslado(Vec<Achado>),
    /// Põe nos jogos os saves marcados na janela.
    Trazer,
    /// Sai dos primeiros passos. `true` testa a pasta e faz backup de todos.
    Apresentado(bool),
    /// A pessoa conferiu, e o save que parecia corrompido está certo.
    Confiar(String),
    NoDiscord(NoDiscord),
    AbrirSite(String),
    /// Abre no GitHub a página de um bug, ideia ou falha de segurança.
    Relatar(saveplus_core::bug_report::Assunto),
    Sair,
    /// Adiciona ou remove uma regra de subpasta/extensão ignorada no backup deste jogo.
    AdicionarIgnorado(String, String),
    RemoverIgnorado(String, usize),
    /// Salva ou apaga uma nota em um backup específico (`chave`, `nome_arquivo`, `texto`).
    NotaCopia(String, String, String),
    /// Fixa ou desafixa um backup para protegê-lo da rotação automática.
    FixarCopia(String, String, bool),
    /// Abre a lista de arquivos de dentro de um backup `.zip`.
    VerArquivosCopia(String, String, PathBuf),
    /// Força atualização imediata e envio da fila da nuvem.
    SincronizarNuvem,
    /// Alterna entre grade de capas e modo lista compacta na Biblioteca.
    ModoLista(bool),
    /// Alterna entre 7 dias e 30 dias no gráfico do Início.
    PeriodoInicio(bool),
    /// Importa um arquivo ou pasta solto por drag-and-drop na página do jogo.
    ImportarCaminho(String, PathBuf),
    /// Troca a capa do jogo por uma imagem solta por drag-and-drop.
    TrocarCapaCaminho(String, PathBuf),
    /// Marca ou desmarca um jogo como favorito.
    Favoritar(String, bool),
    /// Marca ou desmarca vários jogos como favoritos.
    FavoritarVarios(Vec<String>, bool),
    /// Verifica a integridade de todos os backups locais `.zip`.
    VerificarIntegridade,
    /// Remove backups automáticos antigos de um ou mais jogos (preservando o mais recente, manuais e fixados).
    EnxugarAntigos(Vec<String>),
    /// Compara dois backups do mesmo jogo arquivo a arquivo.
    CompararCopias {
        jogo: String,
        de: String,
        para: String,
        novo: PathBuf,
        anterior: PathBuf,
    },
    /// Compara um backup `.zip` com o save atual no disco do jogo.
    CompararComAtual {
        chave: String,
        de: String,
        backup: PathBuf,
    },
    Abrir(PathBuf),
    Janela(Janela),
}

pub enum Janela {
    Nenhuma,
    Adicionar {
        texto: String,
        focar: bool,
    },
    GuardarTodos,
    /// Os jogos pedidos e, entre eles, os que têm save grande demais para copiar sem perguntar.
    Grandes(Vec<String>, Vec<String>),
    /// Saves achados, e se a pessoa quer cada um.
    Sugestoes(Vec<(Sugestao, bool)>),
    /// Jogos que a pessoa tirou da lista.
    Removidos,
    /// Confere quantos backups automáticos sairiam antes de apagar.
    LimparAntigos(Vec<String>),
    /// A escolha entre os saves deste computador e os da conta.
    DaquiOuDaNuvem,
    ApagarCopias(Vec<String>),
    /// Chave do jogo e o nome que está sendo escrito.
    Renomear(String, String),
    Sobre,
    Excluir(String, PathBuf),
    /// Apagar uma cópia que está só na nuvem.
    ExcluirDaNuvem(CopiaNaNuvem),
    /// Apagar da nuvem do app o que já está guardado na nuvem das lojas.
    /// O que cada jogo ocupa na nuvem, para a pessoa escolher o que sai.
    Espaco(Vec<NaNuvem>),
    /// Os escolhidos para sair da nuvem, para conferir antes de apagar.
    TirarDaNuvem(Vec<NaNuvem>),
    /// Jogos que ficaram fora da nuvem, e se a pessoa quer mandar cada um de novo.
    Reenviar(Vec<(Fora, bool)>),
    /// Programas abertos agora, para ligar um deles ao jogo.
    Programas(String, Vec<PathBuf>),
    /// Primeira vez que a pessoa fecha a janela com o salvamento automático ligado.
    AoFechar,
    Restaurar(String, Plano),
    NovoSave {
        chave: String,
        nome: String,
        do_zero: bool,
    },
    ApagarSave(String, String),
    /// Depois da entrada: os jogos achados e onde os backups vão ficar.
    PrimeirosPassos,
    /// Saves que dá para trazer, e se a pessoa quer cada um.
    Traslado(Vec<(Achado, bool)>),
    /// Para onde cada save vai, antes de escrever.
    ConferirTraslado(Vec<Preparado>),
    /// Editar a nota de um backup específico.
    NotaCopia {
        chave: String,
        arquivo: String,
        texto: String,
    },
    /// Mostrar os arquivos salvos dentro de um backup `.zip`.
    ArquivosCopia {
        jogo: String,
        data: String,
        arquivos: Vec<(String, u64)>,
    },
    /// Diferenças arquivo a arquivo entre dois backups do mesmo jogo.
    DiferencaCopia {
        jogo: String,
        de: String,
        para: String,
        diff: backups::DiferencaBackups,
    },
    /// Relatório do verificador de integridade dos backups locais.
    Integridade(backups::RelatorioIntegridade),
    /// Configurar ou remover a chave opcional do SteamGridDB.
    Sgdb(String),
    /// Gerenciador de espaço ocupado pelos backups locais no disco.
    EspacoLocal,
    /// Paleta de comandos e busca rápida (Cmd/Ctrl+K).
    Paleta {
        texto: String,
        selecionado: usize,
        focar: bool,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub enum Pagina {
    Inicio,
    Biblioteca,
    Jogo(String),
    Ajustes,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filtro {
    Todos,
    Favoritos,
    SemCopia,
    Guardados,
    SemPasta,
    Emuladores,
    Pausados,
    /// A loja já cuida do save: aparece só para mostrar.
    NaLoja,
}

impl Filtro {
    pub const TODOS: [Self; 8] = [
        Self::Todos,
        Self::Favoritos,
        Self::SemCopia,
        Self::Guardados,
        Self::SemPasta,
        Self::Emuladores,
        Self::Pausados,
        Self::NaLoja,
    ];

    pub fn nome(self) -> &'static str {
        match self {
            Self::Todos => t!("Tudo"),
            Self::Favoritos => t!("Favoritos"),
            Self::SemCopia => t!("Falta backup"),
            Self::Guardados => t!("Em dia"),
            Self::SemPasta => t!("Sem save"),
            Self::Emuladores => t!("Emuladores"),
            Self::Pausados => t!("Pausados"),
            Self::NaLoja => t!("Nuvem da loja"),
        }
    }

    pub fn icone(self) -> &'static str {
        match self {
            Self::Todos => icone::BIBLIOTECA,
            Self::Favoritos => icone::ESTRELA_CHEIA,
            Self::SemCopia => icone::RELOGIO,
            Self::Guardados => icone::CERTO,
            Self::SemPasta => icone::SEM_SAVE,
            Self::Emuladores => icone::JOGANDO,
            Self::Pausados => icone::PAUSA,
            Self::NaLoja => icone::NUVEM,
        }
    }

    pub fn aceita(self, jogo: &Jogo) -> bool {
        let pendente = !jogo.dispensa()
            && (jogo.suspeita().is_some()
                || ((!jogo.saves.is_empty() || jogo.tem_registro_aqui) && (jogo.copias.is_empty() || jogo.mudou())));
        match self {
            Self::Todos => true,
            Self::Favoritos => jogo.favorito,
            Self::SemCopia => pendente,
            Self::Guardados => !jogo.demonstra() && (jogo.dispensa() || !jogo.copias.is_empty() && !pendente),
            Self::SemPasta => !jogo.dispensa() && jogo.saves.is_empty() && !jogo.tem_registro_aqui && jogo.copias.is_empty(),
            Self::Emuladores => jogo.emulador.is_some(),
            Self::Pausados => jogo.pausado,
            Self::NaLoja => jogo.demonstra(),
        }
    }
}

pub enum Imagem {
    Buscando,
    Nenhuma,
    Pronta { textura: TextureHandle, desfocada: Option<TextureHandle>, desde: f64 },
}

/// O que muda o tamanho das imagens na memória.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Ritmo {
    leve: bool,
    minimizado: bool,
    /// Pixels por ponto da tela.
    escala: f32,
}

/// Qual jogo aparece no topo da biblioteca e desde quando.
#[derive(Default)]
pub struct Destaque {
    pub atual: Option<String>,
    pub anterior: Option<String>,
    pub desde: f64,
    pub espera: f64,
}

/// Conta da nuvem. Só existe quando o app tem um endereço de nuvem.
pub struct NuvemDoApp {
    carteiro: Sender<Pedido>,
    /// Entrada em andamento: o serviço escolhido e o sinal para desistir dela.
    entrando: Option<(&'static str, Arc<AtomicBool>)>,
    /// Código curto e página que a pessoa confirma no navegador.
    pub codigo: Option<(String, String)>,
    pub copias: Vec<CopiaNaNuvem>,
    pub conta: Option<Conta>,
    pub problema: Option<String>,
    /// Nome do jogo que está subindo agora.
    pub subindo: Option<String>,
}

impl NuvemDoApp {
    pub fn entrando(&self) -> Option<&'static str> {
        self.entrando.as_ref().map(|(servico, _)| *servico)
    }
}

/// Capa desfocada que colore o fundo da janela.
#[derive(Default)]
pub struct FundoDaJanela {
    pub jogo: Option<String>,
    pub atual: Option<TextureHandle>,
    pub anterior: Option<TextureHandle>,
    pub desde: f64,
}

/// A pessoa pediu para trocar de versão: depois de fechar, o app instala a nova e abre de novo.
pub static REABRIR: AtomicBool = AtomicBool::new(false);

/// Em que pé está a atualização do app.
pub enum Versao {
    Parada,
    Procurando,
    EmDia,
    NadaPublicado,
    Baixando(String),
    Pronta(String),
    /// Existe, mas o app não consegue se trocar: o endereço da página dela.
    NaPagina(String, String),
    Falhou(String),
}

pub struct Recado {
    pub texto: String,
    pub erro: bool,
    pub desde: f64,
    pub ate: f64,
    /// Jogos removidos que o botão "Desfazer" traz de volta.
    pub desfazer: Vec<Jogo>,
    /// O que o botão do recado faz, se houver um.
    pub botao: Option<Acao>,
}

type PedidoDeImagem = (covers::Pedido, Vec<PathBuf>, bool);

/// Pilha de imagens a buscar. A mais recente sai primeiro, porque é a que está na tela agora.
type FilaDeImagens = Arc<(Mutex<Vec<PedidoDeImagem>>, Condvar)>;

/// Recado da tela para o vigia. `None` desliga o salvamento automático.
enum Comando {
    Seguir,
    Nova(Option<Box<Cena>>),
}

type Posto = Arc<(Mutex<Comando>, Condvar)>;

const PEDIDOS_NA_FILA: usize = 60;
/// Imagens guardadas além das que estão na tela, para voltar a elas sem espera.
const IMAGENS_NA_MEMORIA: usize = 40;
/// No máximo quantos fundos panorâmicos ficam na placa de vídeo ao mesmo tempo (atual + anterior da transição).
const FUNDOS_NA_MEMORIA: usize = 2;
/// Largura de um card, em pontos. Eles crescem um pouco para preencher a linha.
const LARGURA_DA_CAPA: f32 = 200.0;
/// Segundos entre o fim de um trabalho pesado e a devolução da memória dele ao sistema.
const DEVOLVER_EM: f64 = 5.0;

pub struct App {
    pub base: Arc<Base>,
    pub catalogo: Arc<Catalogo>,
    pub procura: Procura,
    /// Pastas que podem ser o save de jogos que a base não conhece.
    pub palpites: HashMap<String, Vec<PathBuf>>,
    /// Saves achados que esperam a pessoa confirmar.
    pub sugestoes: Vec<Sugestao>,
    /// Desde quando está aberto cada jogo sem save conhecido.
    /// Quem observa os jogos abertos que não têm save conhecido, e quantas vezes já foi consultado.
    olheiros: HashMap<String, (Arc<Olheiro>, u32)>,
    /// Jogos que já fecharam e ganham o backup assim que o save entrar na lista.
    guardar_ao_achar: BTreeSet<String>,
    pub config: Config,
    arquivo_config: PathBuf,
    pub amb: Ambiente,
    pub jogos: Vec<Jogo>,
    pub procurando: bool,
    procurar_de_novo: bool,
    /// Última busca, para refazer quando a pessoa volta do jogo.
    procurou_em: f64,
    pub em_foco: bool,
    /// Hora do último sinal da pessoa: mouse, teclado ou a volta para a janela.
    pub mexeu_em: f64,
    pub ocupado: Option<String>,
    pub versao: Versao,
    /// Há uma busca de versão nova esperando o jogo fechar.
    atualizar_depois: bool,
    pub busca: String,
    /// Pede foco no campo de busca da biblioteca no próximo quadro (para Cmd/Ctrl+K funcionar de qualquer aba).
    pub focar_busca: bool,
    pub filtro: Filtro,
    /// Jogos marcados para uma ação em conjunto.
    pub selecao: BTreeSet<String>,
    /// De onde parte a seleção com Shift.
    pub ancora: Option<String>,
    /// Jogos na ordem em que aparecem agora.
    pub a_vista: Vec<String>,
    pub pagina: Pagina,
    /// Para onde o botão de voltar da página de um jogo retorna.
    pub voltar_para: Pagina,
    pub pagina_desde: f64,
    pub grade_desde: f64,
    /// De onde sai a capa na abertura da página de um jogo.
    pub voo: Option<Rect>,
    pub destaque: Destaque,
    pub ambiente: FundoDaJanela,
    /// Quando cada jogo foi guardado, para comemorar na tela.
    pub festas: HashMap<String, f64>,
    /// Abertura do menu, de 0 (só ícones) a 1.
    /// O menu flutuante do perfil na tela inicial está aberto.
    pub menu_perfil_inicio: bool,
    tema_aplicado: Tema,
    pub menu: Mola,
    /// O teclado está em um item do menu, que fica aberto para mostrar o nome.
    pub menu_com_foco: bool,
    /// Segundos já mostrados da abertura, enquanto ela dura.
    pub abertura: Option<f32>,
    /// O nick enquanto a pessoa escreve, no cartão da conta.
    pub nick: Option<String>,
    /// As capas que passam no fundo da tela de entrada.
    pub parede: Parede,
    /// Segundos dentro de uma volta do nome na tela de entrada.
    pub relogio_do_nome: f32,
    /// Como o app estava desenhando no último quadro.
    ritmo: Ritmo,
    /// O aumento que o app pôs na tela por último.
    aumento: f32,
    /// Quando devolver ao sistema a memória que sobrou.
    devolver_em: Option<f64>,
    /// A pessoa pediu ao sistema para reduzir movimentos.
    pub sistema_parado: bool,
    /// Meio do nome no menu, para a abertura pousar nele.
    pub lugar_da_marca: egui::Pos2,
    /// Jogos abertos agora, que estão sendo guardados sozinhos.
    pub em_jogo: BTreeSet<String>,
    /// Quando cada jogo aberto abriu, em segundos desde 1970.
    aberto_em: HashMap<String, i64>,
    discord: Sender<Option<Atividade>>,
    /// O que o Discord está mostrando.
    no_discord: Option<Atividade>,
    /// Capas públicas procuradas na internet para o Discord. Vazio enquanto procura ou quando não há.
    capas_publicas: HashMap<String, Option<String>>,
    /// O Discord estava aberto quando o app abriu.
    pub com_discord: bool,
    /// A lista de jogos já chegou alguma vez.
    pub lista_pronta: bool,
    /// A pessoa acabou de entrar na conta: comparar com o que já havia na nuvem.
    acabou_de_entrar: bool,
    /// Há uma conta ou pasta nova, então vale oferecer os saves dela.
    oferecer_traslado: bool,
    /// Os saves que estão sendo trazidos, enquanto baixam.
    trazendo: Vec<Achado>,
    /// Fazer backup de todos assim que a pasta passar no teste.
    proteger_depois: bool,
    posto: Posto,
    pub nuvem: Option<NuvemDoApp>,
    saindo: bool,
    /// As fotos da conta, uma por serviço, pelo endereço. `None` é a que não deu para baixar.
    pub fotos: HashMap<String, Option<TextureHandle>>,
    /// A pessoa foi ao navegador ligar outro serviço. Ao voltar, a conta é lida de novo.
    ligando_servico: bool,
    pub com_o_computador: bool,
    /// Quadros que faltam para minimizar, quando o sistema abriu o app junto com o computador.
    minimizar_em: Option<u8>,
    pub mov: Movimento,
    pub janela: Janela,
    pub janela_desde: f64,
    pub imagens: HashMap<(String, Tipo), Imagem>,
    pub recados: Vec<Recado>,
    pub nuvens: Vec<(String, PathBuf)>,
    /// A nuvem que a pessoa pediu e ainda falta instalar. O app conecta assim que a pasta dela aparecer.
    pub nuvem_pedida: Option<&'static str>,
    /// Espaço livre na pasta dos backups, medido quando a janela volta a ficar em uso.
    pub espaco_livre: Option<u64>,
    pub acoes: Vec<Acao>,
    /// Quando cada imagem esteve na tela pela última vez.
    vistas: HashMap<(String, Tipo), f64>,
    fila_imagens: FilaDeImagens,
    envio: Sender<Aviso>,
    avisos: Receiver<Aviso>,
    bandeja: Bandeja,
    bandeja_rx: Receiver<AcaoBandeja>,
    ctx: egui::Context,
}

/// Minutos entre uma varredura e outra, onde o sistema não avisa o que mudou no disco.
const VARRER_A_CADA: u32 = 5;

impl App {
    pub fn novo(cc: &eframe::CreationContext<'_>) -> Self {
        crate::style::aplicar(&cc.egui_ctx);
        crate::glass::preparar(cc.gl.as_ref());
        #[cfg(windows)]
        crate::windows_frame::instalar(cc, &cc.egui_ctx);
        let arquivo_config = config::arquivo_padrao();
        // Primeiro o do computador, para um aviso sobre os ajustes já sair no idioma certo.
        Config::default().aplicar_idioma();
        let (mut config, aviso) = Config::ler(&arquivo_config);
        if config.usar_sgdb
            && let Ok(Some(chave)) = saveplus_core::vault::ler(covers::CHAVE_SGDB)
        {
            covers::definir_chave_sgdb(Some(chave));
        }
        crate::style::usar_tema(&cc.egui_ctx, config.tema);
        let tema_aplicado = config.tema;
        let base = Arc::new(Base::embutida());
        if config.separar_jogos(&base) {
            // Sem gravar agora, a troca só se repete na próxima vez.
            let _ = config.gravar(&arquivo_config);
        }
        config.aplicar_idioma();
        #[cfg(target_os = "macos")]
        crate::macos::traduzir_menu();
        let (envio, avisos) = channel();
        let (bandeja_tx, bandeja_rx) = channel();
        let bandeja = Bandeja::criar(bandeja_tx, cc.egui_ctx.clone());
        if config.computador.is_empty() {
            config.computador = codigo_novo();
            let _ = config.gravar(&arquivo_config);
        }
        backups::usar_computador(&config.computador);
        if let Some(endereco) = config.endereco_da_nuvem.as_deref().filter(|_| config.nuvem.is_some()) {
            cloud::usar_endereco_da_conta(endereco);
        }
        // Os pacotes públicos não trazem endereço, então quem já tem conta continua com o que está usando.
        if config.nuvem.is_some() && config.endereco_da_nuvem != cloud::endereco() {
            config.endereco_da_nuvem = cloud::endereco();
            let _ = config.gravar(&arquivo_config);
        }
        let nuvem = abrir_nuvem(&envio, &cc.egui_ctx);
        let mut app = Self {
            base,
            catalogo: Arc::new(Catalogo::embutido()),
            procura: Procura::default(),
            palpites: HashMap::new(),
            sugestoes: Vec::new(),
            olheiros: HashMap::new(),
            guardar_ao_achar: BTreeSet::new(),
            vistas: HashMap::new(),
            config,
            arquivo_config,
            amb: Ambiente::deste_pc(),
            jogos: Vec::new(),
            procurando: false,
            procurar_de_novo: false,
            procurou_em: 0.0,
            em_foco: true,
            mexeu_em: 0.0,
            ocupado: None,
            versao: Versao::Parada,
            atualizar_depois: false,
            busca: String::new(),
            focar_busca: false,
            filtro: Filtro::Todos,
            selecao: BTreeSet::new(),
            ancora: None,
            a_vista: Vec::new(),
            pagina: Pagina::Inicio,
            voltar_para: Pagina::Inicio,
            pagina_desde: 0.0,
            grade_desde: 0.0,
            voo: None,
            destaque: Destaque::default(),
            ambiente: FundoDaJanela::default(),
            festas: HashMap::new(),
            menu_perfil_inicio: false,
            tema_aplicado,
            menu: Mola::default(),
            menu_com_foco: false,
            abertura: Some(0.0),
            nick: None,
            parede: Parede::default(),
            relogio_do_nome: 0.0,
            ritmo: Ritmo::default(),
            aumento: 1.0,
            devolver_em: None,
            sistema_parado: system::reduz_movimento(),
            lugar_da_marca: egui::Pos2::ZERO,
            em_jogo: BTreeSet::new(),
            aberto_em: HashMap::new(),
            discord: discord::contratar(),
            no_discord: None,
            capas_publicas: HashMap::new(),
            com_discord: discord::aberto(),
            lista_pronta: false,
            acabou_de_entrar: false,
            oferecer_traslado: false,
            trazendo: Vec::new(),
            proteger_depois: false,
            posto: vigiar(&envio, &cc.egui_ctx),
            nuvem,
            saindo: false,
            fotos: HashMap::new(),
            ligando_servico: false,
            com_o_computador: system::com_o_computador::ligado(),
            minimizar_em: std::env::args().any(|a| a == system::MINIMIZADO).then_some(3),
            mov: Movimento { agora: 0.0, ligado: true },
            janela: Janela::Nenhuma,
            janela_desde: 0.0,
            imagens: HashMap::new(),
            recados: Vec::new(),
            nuvens: Vec::new(),
            nuvem_pedida: None,
            espaco_livre: None,
            acoes: Vec::new(),
            fila_imagens: buscadores_de_imagens(&envio, &cc.egui_ctx),
            envio,
            avisos,
            bandeja,
            bandeja_rx,
            ctx: cc.egui_ctx.clone(),
        };
        if let Some(texto) = aviso {
            app.recado(Err(texto));
        }
        if app.config.nuvem.is_some() {
            app.pedir_a_nuvem(Pedido::Ligar);
        } else if app.na_entrada() {
            // O convidado não fala com a nuvem, nem para isto.
            app.pedir_a_nuvem(Pedido::Servicos);
        }
        #[cfg(not(target_os = "macos"))]
        system::um_so::atender(&app.ctx);
        if app.com_o_computador {
            // O app pode ter mudado de pasta. Se não der, continua valendo o que estava.
            let _ = system::com_o_computador::ligar(true);
        }
        app.buscar_fotos();
        app.cuidar_da_versao();
        if app.config.destino_confirmado && !app.config.destino.is_dir() {
            let destino = app.config.destino.clone();
            app.em_segundo_plano(move |_| Aviso::Destino(None, config::preparar_destino(&destino)));
        }
        app.procurar();
        app
    }

    pub fn jogo(&self, chave: &str) -> Option<&Jogo> {
        self.jogos.iter().find(|j| j.chave == chave)
    }

    pub fn recado(&mut self, texto: Result<String, String>) {
        let (texto, erro) = match texto {
            Ok(t) => (t, false),
            Err(t) => (t, true),
        };
        let desde = self.mov.agora;
        self.recados.push(Recado {
            texto,
            erro,
            desde,
            ate: desde + if erro { 12.0 } else { 5.0 },
            desfazer: Vec::new(),
            botao: None,
        });
        if self.recados.len() > 3 {
            self.recados.remove(0);
        }
    }

    /// Avisa se o app acabou de ser atualizado e marca as horas de buscar a próxima versão.
    fn cuidar_da_versao(&mut self) {
        let atual = env!("CARGO_PKG_VERSION");
        if self.config.versao != atual {
            let numeros = updates::numeros;
            // Quem abre pela primeira vez não atualizou nada.
            if numeros(&self.config.versao).is_some_and(|antes| Some(antes) < numeros(atual)) {
                self.recado(Ok(t!("Atualizado para a versão {0}.", atual)));
                if let Some(recado) = self.recados.last_mut() {
                    // Os primeiros segundos são da animação de abertura.
                    recado.ate += 5.0;
                }
            }
            self.config.versao = atual.into();
            self.so_gravar();
        }
        let (envio, ctx) = (self.envio.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            // A abertura fica livre para a biblioteca e as capas.
            std::thread::sleep(Duration::from_secs(8));
            for volta in 0.. {
                if envio.send(Aviso::HoraDeAtualizar).is_err() {
                    return;
                }
                ctx.request_repaint();
                if volta == 0 {
                    std::thread::sleep(Duration::from_secs(60));
                    if let Some(programa) = updates::programa() {
                        updates::limpar(&programa);
                    }
                }
                std::thread::sleep(Duration::from_secs(12 * 3600));
            }
        });
    }

    /// Vê se há versão nova e, se der, já deixa pronta para a próxima abertura.
    fn atualizar(&mut self, pedida: bool) {
        if matches!(self.versao, Versao::Procurando | Versao::Baixando(_) | Versao::Pronta(_)) {
            return;
        }
        if !pedida && !self.config.atualizar {
            return;
        }
        if !pedida && !self.em_jogo.is_empty() {
            self.atualizar_depois = true;
            return;
        }
        self.versao = Versao::Procurando;
        self.em_segundo_plano(move |envio| {
            let (fonte, pasta, atual) =
                (updates::Fonte::default(), updates::pasta(), env!("CARGO_PKG_VERSION"));
            let nova = match fonte.procurar(atual) {
                Ok(updates::Achado::Nova(nova)) => nova,
                Ok(updates::Achado::EmDia) => return Aviso::Versao(Versao::EmDia, pedida),
                Ok(updates::Achado::NadaPublicado) => return Aviso::Versao(Versao::NadaPublicado, pedida),
                Err(e) => return Aviso::Versao(Versao::Falhou(e), pedida),
            };
            let insiste = pedida || !updates::recusada(&pasta, &nova.versao);
            let pode = updates::programa().is_some_and(|p| updates::pode_trocar(&p));
            if nova.pacote.is_none() || !insiste || !pode {
                return Aviso::Versao(Versao::NaPagina(nova.versao, nova.pagina), pedida);
            }
            let _ = envio.send(Aviso::Versao(Versao::Baixando(nova.versao.clone()), pedida));
            let feito = fonte.baixar(&nova, atual, &pasta);
            let versao = feito.map_or_else(Versao::Falhou, |()| Versao::Pronta(nova.versao));
            Aviso::Versao(versao, pedida)
        });
    }

    fn mudou_a_versao(&mut self, versao: Versao, pedida: bool) {
        let botao = match &versao {
            Versao::Pronta(v) => Some((t!("A versão {0} está pronta para usar.", v), Acao::TrocarDeVersao)),
            Versao::NaPagina(v, pagina) => Some((t!("A versão {0} já saiu.", v), Acao::AbrirPagina(pagina.clone()))),
            // Sem ninguém ter pedido, uma falha não interrompe: ela fica nas Configurações.
            Versao::Falhou(e) if pedida => {
                self.recado(Err(e.clone()));
                None
            }
            _ => None,
        };
        if let Some((texto, acao)) = botao {
            self.recado(Ok(texto));
            if let Some(recado) = self.recados.last_mut() {
                recado.botao = Some(acao);
                recado.ate += 10.0;
            }
        }
        self.versao = versao;
    }

    fn em_segundo_plano(&self, trabalho: impl FnOnce(&Sender<Aviso>) -> Aviso + Send + 'static) {
        let (envio, ctx) = (self.envio.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let aviso = trabalho(&envio);
            // Se o app já fechou, não há mais quem receba.
            let _ = envio.send(aviso);
            ctx.request_repaint();
        });
    }

    pub fn gravar_config(&mut self) {
        self.so_gravar();
        self.avisar_vigia();
    }

    fn so_gravar(&mut self) {
        if let Err(e) = self.config.gravar(&self.arquivo_config) {
            self.recado(Err(t!("Não consegui salvar as configurações: {0}", e)));
        }
    }

    fn usar_foto_da_conta(&mut self) {
        let foto = self.nuvem.as_ref().and_then(|n| n.conta.as_ref()).map(|c| c.foto.clone()).unwrap_or_default();
        if self.config.foto != foto {
            self.config.foto = foto;
            self.so_gravar();
        }
        // Também quando ela não veio na abertura, como sem internet.
        self.buscar_fotos();
    }

    /// Baixa a foto da conta, as dos outros serviços ligados e carrega a foto local personalizada.
    fn buscar_fotos(&self) {
        if let Some(caminho) = self.config.foto_local.clone() {
            let chave = format!("local:{}", caminho.display());
            if !matches!(self.fotos.get(&chave), Some(Some(_))) {
                self.em_segundo_plano(move |_| {
                    let foto = cloud::foto_local(&caminho);
                    Aviso::Foto(chave, foto.map(para_textura))
                });
            }
        }
        let conta = self.nuvem.as_ref().and_then(|n| n.conta.as_ref());
        let outras = conta.iter().flat_map(|c| &c.servicos).map(|s| s.foto.clone());
        let mut enderecos: Vec<String> = std::iter::once(self.config.foto.clone()).chain(outras).collect();
        enderecos.sort();
        enderecos.dedup();
        enderecos.retain(|e| !e.is_empty() && !matches!(self.fotos.get(e), Some(Some(_))));
        for endereco in enderecos {
            self.em_segundo_plano(move |_| {
                let foto = cloud::foto(&endereco, &covers::pasta_cache());
                Aviso::Foto(endereco, foto.map(para_textura))
            });
        }
    }

    /// O salvamento automático está ligado e já sabe onde guardar.
    pub fn vigiando(&self) -> bool {
        self.salvamento() == Automatico::Ligado && self.config.destino_confirmado
    }

    fn cena(&self) -> Cena {
        Cena {
            jogos: Arc::new(self.jogos.clone()),
            base: self.base.clone(),
            amb: self.amb.clone(),
            destino: self.config.destino.clone(),
            intervalo: Duration::from_secs(u64::from(self.config.intervalo.max(1)) * 60),
            manter: self.config.manter.max(1) as usize,
        }
    }

    /// O jogo está aberto agora, mesmo com o salvamento automático desligado.
    fn esta_aberto(&self, chave: &str) -> bool {
        self.em_jogo.contains(chave) || watcher::esta_aberto(chave, &processes::abertos(), &self.cena())
    }

    fn avisar_vigia(&mut self) {
        let cena = self.vigiando().then(|| Box::new(self.cena()));
        if cena.is_none() {
            self.em_jogo.clear();
            self.aberto_em.clear();
        }
        let (posto, sinal) = &*self.posto;
        *posto.lock().expect("o vigia não entra em pânico com a trava") = Comando::Nova(cena);
        sinal.notify_one();
    }

    /// Tem alguém usando a janela. Um aviso do sistema na frente não tira o foco dela, e por isso o tempo parado também conta.
    pub fn alguem_olhando(&self) -> bool {
        const DESCANSA_EM: f64 = 45.0;
        self.em_foco && self.mov.agora - self.mexeu_em < DESCANSA_EM
    }

    fn pedir_a_nuvem(&self, pedido: Pedido) {
        if let Some(n) = &self.nuvem {
            // O carteiro só para junto com o app.
            let _ = n.carteiro.send(pedido);
        }
    }

    fn so_aqui(&mut self, chaves: &[String], sim: bool) {
        for chave in chaves {
            self.ajuste(chave).so_aqui = sim;
        }
        self.jogos.iter_mut().filter(|j| chaves.contains(&j.chave)).for_each(|j| j.so_aqui = sim);
        self.gravar_config();
    }

    /// Manda para a nuvem a cópia mais nova do jogo, se ela ainda não estiver lá.
    fn mandar(&self, chave: &str, ja: bool) {
        // Quem escolheu a própria nuvem, como o Google Drive, já tem tudo lá. Nada mais sai deste computador.
        if self.config.nuvem.is_some()
            && !self.config.esperando.contains(chave)
            && config::nuvem_da_pasta(&self.config.destino).is_none()
            && let Some(jogo) = self.jogo(chave).filter(|j| !j.dispensa() && !j.so_aqui)
            && let Some(copia) = uploads::para_a_nuvem(&jogo.copias)
        {
            self.pedir_a_nuvem(Pedido::Enviar { jogo: jogo.nome.clone(), arquivo: copia.arquivo.clone(), ja });
        }
    }

    fn mandar_tudo(&self) {
        for jogo in &self.jogos {
            self.mandar(&jogo.chave, false);
        }
    }

    /// Cópias do jogo que estão na nuvem e não neste computador.
    pub fn so_na_nuvem(&self, jogo: &Jogo) -> Vec<CopiaNaNuvem> {
        let aqui = |c: &CopiaNaNuvem| {
            let mut nomes = jogo.todas_as_copias().filter_map(|a| a.arquivo.file_name());
            nomes.any(|n| uploads::mesma_copia(&n.to_string_lossy(), &c.nome))
        };
        let copias = self.nuvem.iter().flat_map(|n| &n.copias);
        copias.filter(|c| self.base.chave_do_jogo(&c.jogo) == jogo.chave && !aqui(c)).cloned().collect()
    }

    pub fn espaco_na_nuvem(&self) -> Vec<NaNuvem> {
        let copias = self.nuvem.as_ref().map(|n| n.copias.as_slice()).unwrap_or_default();
        cloud_space::ocupado(&self.base, &self.jogos, &self.config.destino, copias)
    }

    /// Jogos que saíram da nuvem sem prova de que a loja guarda o save. Só vale depois de a lista dela chegar.
    pub fn sem_nuvem(&self) -> Vec<Fora> {
        let da_conta = self.nuvem.as_ref().filter(|n| n.conta.is_some());
        let Some(n) = da_conta.filter(|_| config::nuvem_da_pasta(&self.config.destino).is_none()) else {
            return Vec::new();
        };
        let limite = n.conta.as_ref().map_or(u64::MAX, |c| c.limite_arquivo);
        cloud_space::sem_nuvem(&self.base, &self.jogos, &n.copias)
            .into_iter()
            .filter(|f| f.tamanho <= limite)
            .collect()
    }

    /// Monta a janela de reenvio marcando só os instalados por fora ou sem nuvem na loja.
    pub fn janela_de_reenvio(fora: Vec<Fora>) -> Janela {
        Janela::Reenviar(
            fora.into_iter()
                .map(|f| {
                    let marcar = !f.da_steam;
                    (f, marcar)
                })
                .collect(),
        )
    }

    /// Quando o backup mais novo do jogo chegou à nuvem do app.
    pub fn na_nuvem_desde(&self, jogo: &Jogo) -> Option<chrono::NaiveDateTime> {
        let copias = self.nuvem.iter().flat_map(|n| &n.copias);
        let criado = copias.filter(|c| c.jogo == jogo.nome).map(|c| c.criado).max()?;
        Some(chrono::DateTime::from_timestamp(criado, 0)?.with_timezone(&chrono::Local).naive_local())
    }

    fn novidade(&mut self, novidade: Novidade) {
        let Some(nuvem) = &mut self.nuvem else { return };
        match novidade {
            Novidade::Codigo { mostrar, endereco } => {
                if nuvem.entrando().is_some() {
                    nuvem.codigo = Some((mostrar, endereco.clone()));
                    self.acoes.push(Acao::AbrirSite(endereco));
                }
            }
            Novidade::Servicos(servicos) => {
                if self.config.entradas != servicos {
                    self.config.entradas = servicos;
                    self.gravar_config();
                }
            }
            Novidade::Entrou(nome) => {
                nuvem.entrando = None;
                nuvem.codigo = None;
                nuvem.problema = None;
                self.config.nuvem = Some(nome);
                self.config.convidado = false;
                self.acabou_de_entrar = true;
                self.gravar_config();
                self.recado(Ok(t!("Pronto, seus backups agora também vão para a nuvem.").into()));
            }
            Novidade::NaoEntrou(texto) => {
                nuvem.entrando = None;
                nuvem.codigo = None;
                self.recado(Err(texto));
            }
            Novidade::EmDia { copias, conta, primeira } => {
                nuvem.copias = copias;
                let nome = conta.nome.clone();
                nuvem.conta = Some(conta);
                nuvem.problema = None;
                if !nome.is_empty() && self.config.nuvem.as_ref() != Some(&nome) {
                    self.config.nuvem = Some(nome);
                    self.gravar_config();
                }
                self.usar_foto_da_conta();
                if std::mem::take(&mut self.acabou_de_entrar) {
                    self.separar_da_nuvem();
                    self.oferecer_traslado = true;
                }
                if primeira {
                    self.mandar_tudo();
                }
            }
            Novidade::Desligou(motivo) => {
                nuvem.copias.clear();
                nuvem.conta = None;
                nuvem.problema = None;
                // Quem sai da conta segue usando o app, sem voltar para a tela de entrada.
                self.config.nuvem = None;
                self.config.foto.clear();
                self.fotos.clear();
                self.config.convidado = true;
                self.gravar_config();
                let saiu = t!("Você saiu da nuvem. Os backups deste computador continuam aqui.");
                self.recado(if motivo.is_empty() { Ok(saiu.into()) } else { Err(motivo) });
            }
            Novidade::Subindo(jogo) => nuvem.subindo = jogo,
            Novidade::Nome(Ok(conta)) => {
                if !conta.nome.is_empty() {
                    self.config.nuvem = Some(conta.nome.clone());
                    self.gravar_config();
                }
                if let Some(nuvem) = &mut self.nuvem {
                    nuvem.conta = Some(conta);
                }
            }
            Novidade::Nome(Err(e)) => self.recado(Err(t!("Não consegui trocar o nick: {0}", e))),
            Novidade::Foto(Ok(conta)) => {
                nuvem.conta = Some(conta);
                self.usar_foto_da_conta();
            }
            Novidade::Foto(Err(texto)) => self.recado(Err(texto)),
            Novidade::Apagada(texto) => {
                self.ocupado = None;
                self.recado(texto);
            }
            Novidade::Baixando(feitas, total, jogo) => {
                self.ocupado = Some(t!("Baixando {0} ({1} de {2})", jogo, feitas + 1, total));
            }
            Novidade::BaixadasVarias(falhas) => self.planejar_traslado(falhas),
            Novidade::Problema(texto) => nuvem.problema = Some(texto),
            Novidade::Baixada { chave, copias, texto } => {
                self.ocupado = None;
                self.trocar_copias(&chave, copias);
                self.recado(texto);
            }
        }
    }

    fn aconteceu(&mut self, evento: Evento) {
        match evento {
            Evento::Abriu(chave) => {
                self.observar(&chave);
                self.aberto_em.entry(chave.clone()).or_insert_with(|| chrono::Utc::now().timestamp());
                self.em_jogo.insert(chave);
            }
            Evento::Suspeito { chave, copias } => {
                self.trocar_copias(&chave, copias);
                if let Some(nome) = self.jogo(&chave).map(|j| j.titulo().to_string()) {
                    let msg = t!(
                        "O save de {0} parece corrompido. O último backup bom está guardado. Abra o jogo na biblioteca para resolver.",
                        nome
                    );
                    if !self.em_foco {
                        self.bandeja.notificar(saveplus_core::NOME, &msg);
                    }
                    self.recado(Err(msg));
                }
            }
            Evento::Guardado { chave, copias, nova, ao_fechar } => {
                self.trocar_copias(&chave, copias);
                if nova {
                    self.festas.insert(chave.clone(), self.mov.agora);
                }
                self.mandar(&chave, ao_fechar);
                self.anotar_conferido(&chave);
                self.gravar_config();
                if ao_fechar
                    && self.config.avisar
                    && let Some(nome) = self.jogo(&chave).map(|j| j.titulo().to_string())
                {
                    let msg = t!("{0} fechou e o backup do save foi feito.", nome);
                    if !self.em_foco {
                        self.bandeja.notificar(saveplus_core::NOME, &msg);
                    }
                    self.recado(Ok(msg));
                }
            }
            Evento::Falhou(chave, texto) => {
                self.anotar_falha(&chave, &texto, false);
                if !self.em_foco {
                    self.bandeja.notificar(saveplus_core::NOME, &texto);
                }
                self.recado(Err(texto));
            }
            Evento::Jogou(chave, segundos) => {
                let agora = chrono::Local::now().naive_local();
                let ajuste = self.ajuste(&chave);
                ajuste.jogado += segundos;
                ajuste.jogado_em = Some(agora);
                if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
                    j.jogado = Some(j.jogado.unwrap_or(0) + segundos);
                    j.jogado_em = Some(agora);
                }
                self.so_gravar();
                self.consultar_olheiro(&chave, false);
            }
            Evento::Programa(chave, programa) => {
                // Um emulador não precisa de card para o app saber onde ele está.
                let emulador = emulators::todos().iter().any(|e| e.chave() == chave);
                let ligado = self.jogo(&chave).map_or(!emulador, |j| j.programas.contains(&programa));
                if !ligado && self.ajuste(&chave).visto.as_ref() != Some(&programa) {
                    self.ajuste(&chave).visto = Some(programa);
                    self.so_gravar();
                    self.procurar();
                }
            }
            Evento::SemPermissao { chave, .. } if self.config.jogos.get(&chave).is_some_and(|a| a.oculto) => {}
            Evento::SemPermissao { chave, nome, pasta } => {
                if self.jogo(&chave).is_none() {
                    // Sem ler a pasta, ele nunca entraria na lista sozinho, e ninguém veria o motivo.
                    let ajuste = self.ajuste(&chave);
                    ajuste.adicionado = true;
                    ajuste.nome.clone_from(&nome);
                }
                let texto = t!(
                    "O sistema não deixou o app ler {0}. Libere o acesso para fazer backup do save.",
                    pasta.display()
                );
                self.anotar_falha(&chave, &texto, true);
                self.recado(Err(format!("{nome}: {texto}")));
                self.procurar();
            }
            Evento::Grande(chave, tamanho) => {
                if let Some(nome) = self.jogo(&chave).map(|j| j.titulo().to_string()) {
                    self.recado(Err(t!(
                        "O save de {0} tem {1}. Abra o jogo na biblioteca para dizer se quer o backup.",
                        nome,
                        style::tamanho(tamanho)
                    )));
                }
            }
            Evento::SemSave(chave) if self.sugestoes.iter().any(|s| s.chave == chave) => {}
            Evento::SemSave(chave) => {
                if !self.jogo(&chave).is_some_and(|j| j.na_conta) {
                    let tinha = self.jogo(&chave).is_some_and(|j| j.ultima_boa().is_some());
                    let texto = if tinha {
                        t!("o jogo fechou e o save dele sumiu ou ficou vazio.")
                    } else {
                        t!("o jogo fechou e não encontrei nenhum save dele.")
                    };
                    self.anotar_falha(&chave, texto, false);
                }
            }
            Evento::Fechou(chave) => {
                self.em_jogo.remove(&chave);
                self.aberto_em.remove(&chave);
                self.consultar_olheiro(&chave, true);
                self.procurar();
                if self.em_jogo.is_empty() && std::mem::take(&mut self.atualizar_depois) {
                    self.atualizar(false);
                }
            }
            Evento::ForaDaLista => self.procurar(),
        }
    }

    /// Na primeira vez da conta neste computador, separa os jogos em que a nuvem tem um save que nunca passou por aqui.
    fn separar_da_nuvem(&mut self) {
        let Some(n) = &self.nuvem else { return };
        self.config.esperando = migration::sem_nada_em_comum(&self.base, &self.jogos, &n.copias);
        self.so_gravar();
    }

    /// Saves que estão na conta ou na pasta dos backups e não nos jogos deste computador.
    pub fn para_trazer(&self) -> Vec<Achado> {
        let nuvem = self.nuvem.as_ref().map(|n| n.copias.as_slice()).unwrap_or_default();
        let fora = |chave: &str| self.config.jogos.get(chave).is_some_and(|a| a.oculto);
        migration::achados(&self.base, &self.jogos, nuvem, &self.config.esperando, fora)
    }

    /// Com tudo já baixado, procura os jogos de novo e decide a pasta de cada save.
    fn planejar_traslado(&mut self, falhas: Vec<String>) {
        let trazendo = std::mem::take(&mut self.trazendo);
        self.ocupado = Some(t!("Vendo para onde cada save vai").into());
        let (base, config) = (self.base.clone(), self.config.clone());
        self.em_segundo_plano(move |envio| {
            let (amb, jogos, sugestoes) = library::procurar(&base, &config);
            let preparar = |a: &Achado| {
                let jogo = jogos.iter().find(|j| j.chave == a.chave)?;
                let copia = jogo.todas_as_copias().find(|c| c.quando == a.quando && c.origem.boa())?;
                Some(migration::preparar(jogo, &amb, copia))
            };
            let prontos = trazendo.iter().filter_map(preparar).collect();
            let _ = envio.send(Aviso::Lista(amb, jogos, sugestoes));
            Aviso::Traslado(prontos, falhas)
        });
    }

    fn trazer(&mut self, saves: Vec<Preparado>) {
        let mut trabalhos = Vec::new();
        let mut abertos = Vec::new();
        for save in saves.into_iter().filter(|s| s.marcado) {
            let (Ok(plano), Some(jogo)) = (save.plano, self.jogo(&save.chave).cloned()) else { continue };
            if !plano.pronto() {
                continue;
            }
            // Um jogo aberto gravaria por cima, ou leria o save pela metade.
            if self.esta_aberto(&save.chave) {
                abertos.push(save.nome);
                continue;
            }
            self.adotar_pastas(&jogo, &plano);
            trabalhos.push((jogo, plano));
        }
        self.gravar_config();
        if !abertos.is_empty() {
            self.recado(Err(t!("Feche o jogo e tente de novo: {0}.", abertos.join(", "))));
        }
        if trabalhos.is_empty() {
            return;
        }
        let (destino, amb, ctx) = (self.config.destino.clone(), self.amb.clone(), self.ctx.clone());
        self.ocupado = Some(t!("Colocando os saves nos jogos").into());
        self.em_segundo_plano(move |envio| {
            let (mut feitos, mut falhas, mut copias) = (0, Vec::new(), Vec::new());
            for (i, (jogo, plano)) in trabalhos.iter().enumerate() {
                let andamento = t!("Restaurando {0} ({1} de {2})", jogo.nome, i + 1, trabalhos.len());
                let _ = envio.send(Aviso::Andamento(andamento));
                ctx.request_repaint();
                let feito = backups::aplicar(&destino, &jogo.alvo(), &jogo.saves, &amb, plano);
                if feito.is_ok() {
                    let _ = envio.send(Aviso::Perfil(jogo.chave.clone(), plano.perfil.clone()));
                }
                copias.push((jogo.chave.clone(), backups::listar(&destino, &jogo.nome), feito.is_ok()));
                match feito {
                    Ok(_) => feitos += 1,
                    Err(e) => falhas.push(format!("{}: {e}", jogo.nome)),
                }
            }
            let resumo = t!("Saves colocados nos jogos: {0}.", feitos);
            let texto = match falhas.first() {
                None => Ok(resumo),
                Some(f) => Err(t!("{0} Falharam: {1}. {2}", resumo, falhas.len(), f)),
            };
            Aviso::Todos { copias, texto }
        });
    }

    /// Depois da troca, a nuvem da Steam pode querer trazer o save antigo de volta.
    fn aviso_da_steam(&self, jogo: &Jogo) -> String {
        let usa = jogo.loja == Some("Steam")
            && self
                .amb
                .steam
                .first()
                .zip(jogo.steam)
                .is_some_and(|(p, id)| detection::na_nuvem_da_steam(p).contains(&id));
        if usa {
            " ".to_string()
                + &t!(
                    "Este jogo usa a nuvem da Steam. Se ela perguntar, escolha os arquivos deste {0}.",
                    style::APARELHO
                )
        } else {
            String::new()
        }
    }

    /// Trocar com o jogo aberto misturaria os dois saves.
    fn pode_trocar(&mut self, chave: &str) -> Option<Jogo> {
        let jogo = self.jogo(chave).cloned()?;
        if self.ocupado.is_some() {
            return None;
        }
        if self.esta_aberto(chave) {
            self.recado(Err(t!("Feche o jogo e tente de novo: {0}.", jogo.titulo())));
            return None;
        }
        Some(jogo)
    }

    fn trocar_de_save(&mut self, chave: &str, nome: String) {
        let Some(jogo) = self.pode_trocar(chave) else { return };
        let Some(outro) = jogo.outros.iter().find(|o| o.nome == nome).cloned() else { return };
        let mostrar = style::nome_do_save(&nome).to_string();
        let texto = t!("Agora {0} está com o save \"{1}\".", jogo.titulo(), mostrar) + &self.aviso_da_steam(&jogo);
        let (destino, amb, chave) = (self.config.destino.clone(), self.amb.clone(), chave.to_string());
        self.ocupado = Some(t!("Trocando para \"{0}\"", mostrar));
        self.em_segundo_plano(move |envio| {
            let plano = outro.ultima().map(|c| {
                backups::planejar(&c.arquivo, &amb, jogo.pasta.as_deref(), &jogo.saves, |p| jogo.aceita(&amb, p))
            });
            let plano = match plano.transpose() {
                // Sem certeza da pasta, ou com programas dentro, a pessoa confere antes.
                Ok(Some(p)) if !p.pronto() || !p.executaveis.is_empty() => return Aviso::Plano(chave, Ok(p)),
                Ok(p) => p,
                Err(e) => return Aviso::Plano(chave, Err(e)),
            };
            let feito = backups::trocar_de_save(&destino, &jogo.alvo(), &jogo.saves, &amb, plano.as_ref());
            if feito.is_ok() {
                let _ = envio.send(Aviso::Perfil(chave.clone(), nome));
            }
            Aviso::Copias {
                chave,
                conferido: feito.is_ok(),
                copias: backups::listar(&destino, &jogo.nome),
                texto: feito.map(|_| texto),
            }
        });
    }

    fn criar_save(&mut self, chave: String, nome: &str, do_zero: bool) {
        let Some(jogo) = self.pode_trocar(&chave) else { return };
        let Some(nome) = backups::nome_de_perfil(nome) else { return };
        let igual = |p: &str| p.to_lowercase() == nome.to_lowercase();
        if igual(style::nome_do_save(&jogo.perfil)) || jogo.outros.iter().any(|o| igual(style::nome_do_save(&o.nome)))
        {
            return self.recado(Err(t!("Já existe um save com o nome \"{0}\".", nome)));
        }
        let texto = t!("Agora {0} está com o save \"{1}\".", jogo.titulo(), nome)
            + &if do_zero { self.aviso_da_steam(&jogo) } else { String::new() };
        let (destino, amb) = (self.config.destino.clone(), self.amb.clone());
        self.ocupado = Some(t!("Criando \"{0}\"", nome));
        self.em_segundo_plano(move |envio| {
            let feito = if do_zero {
                backups::trocar_de_save(&destino, &jogo.alvo(), &jogo.saves, &amb, None).map(drop)
            } else if jogo.saves.is_empty() {
                Ok(())
            } else {
                let copiar = |perfil: &str| {
                    let alvo = backups::Alvo { perfil, ..jogo.alvo() };
                    backups::guardar(&destino, &alvo, &jogo.saves, &amb, Origem::Normal).map(drop)
                };
                copiar(&jogo.perfil).and_then(|()| copiar(&nome))
            };
            if feito.is_ok() {
                let _ = envio.send(Aviso::Perfil(chave.clone(), nome));
            }
            Aviso::Copias {
                chave,
                conferido: feito.is_ok(),
                copias: backups::listar(&destino, &jogo.nome),
                texto: feito.map(|()| texto),
            }
        });
    }

    /// Um jogo sem pasta conhecida passa a usar a que a pessoa acabou de escolher.
    fn adotar_pastas(&mut self, jogo: &Jogo, plano: &Plano) {
        if jogo.saves.is_empty() && jogo.modelos.is_empty() {
            let pastas = plano.passos.iter().filter_map(|p| p.pasta.clone());
            let pastas = pastas.filter(|p| !self.amb.ampla_demais(p)).collect();
            self.ajuste(&jogo.chave).saves = pastas;
            self.gravar_config();
        }
    }

    /// Abre sozinho os primeiros passos e, depois, os saves que a conta ou a pasta nova trouxe.
    fn oferecer(&mut self) {
        let livre = self.lista_pronta && self.abertura.is_none() && !self.na_entrada();
        if !livre || !self.vazio_de_janelas() || self.ocupado.is_some() {
            return;
        }
        if !self.config.apresentado && !self.config.destino_confirmado {
            // Fechar com Esc vale como "agora não". Os botões cuidam do resto.
            self.config.apresentado = true;
            self.so_gravar();
            self.abrir_janela(Janela::PrimeirosPassos);
        } else if self.oferecer_traslado && !self.procurando {
            self.oferecer_traslado = false;
            if !self.para_trazer().is_empty() {
                self.executar(Acao::VerTraslado);
            }
        } else if !self.config.reenvio_oferecido
            && !self.procurando
            && self.nuvem.as_ref().is_some_and(|n| n.conta.is_some())
        {
            // Uma vez só. Depois, a mesma lista fica nas configurações da conta.
            self.config.reenvio_oferecido = true;
            self.so_gravar();
            let fora = self.sem_nuvem();
            if fora.iter().any(|f| !f.da_steam) {
                self.abrir_janela(Self::janela_de_reenvio(fora));
            }
        }
    }

    /// Endereço da capa do jogo, na melhor resolução. Fora do catálogo, procura em segundo plano na primeira vez.
    fn capa_publica(&mut self, chave: &str) -> Option<String> {
        let jogo = self.jogo(chave)?;
        let steam = jogo.steam.or(jogo.capa_da_steam);
        if let Some(ficha) = steam.and_then(|id| self.catalogo.por_steam(id)) {
            return Some(covers::endereco_da_capa(ficha.steam, &ficha.enderecos));
        }
        if let Some(achada) = self.capas_publicas.get(chave) {
            return achada.clone();
        }
        let microsoft = self.base.por_nome(&jogo.nome).and_then(|e| e.microsoft.as_deref().map(String::from));
        let console = jogo
            .capa_do_console
            .clone()
            .or_else(|| self.base.por_nome(&jogo.nome).and_then(|e| e.console.as_deref().map(String::from)));
        if self.config.baixar_capas && (steam.is_some() || microsoft.is_some() || console.is_some()) {
            self.capas_publicas.insert(chave.to_string(), None);
            let chave = chave.to_string();
            self.em_segundo_plano(move |_| {
                let agente = covers::agente();
                let capa = covers::procurar_endereco(&agente, steam, microsoft.as_deref());
                Aviso::CapaPublica(chave, capa.or_else(|| covers::procurar_no_gametdb(&agente, &console?)))
            });
        }
        None
    }

    /// Conta ao Discord o que está aberto, só quando muda.
    fn atualizar_discord(&mut self) {
        let modo = self.config.discord;
        let aberto = self.em_jogo.iter().filter_map(|c| Some((self.aberto_em.get(c)?, self.jogo(c)?)));
        let aberto = aberto.max_by_key(|(desde, _)| **desde).map(|(desde, jogo)| (*desde, jogo.clone()));
        let atividade = match aberto {
            _ if modo == NoDiscord::Nunca || !self.lista_pronta || self.na_entrada() => None,
            Some((desde, jogo)) => {
                let horas = style::tempo_de_jogo(jogo.jogado).map(|h| t!("{0} de jogo", h));
                let agora = chrono::Local::now().naive_local();
                let backup = jogo.copias.iter().find(|c| c.origem.boa()).map(|c| match agora - c.quando {
                    faz if faz.num_minutes() < 1 => t!("Backup feito agora").to_string(),
                    _ => t!("Último backup {0}", style::ha_quanto_tempo(c.quando)),
                });
                let mut linhas: Vec<String> = horas.into_iter().chain(backup).collect();
                if linhas.is_empty() {
                    linhas.push(t!("Jogando agora").into());
                }
                // As linhas mudam com o tempo, mesmo com a janela parada.
                self.ctx.request_repaint_after(Duration::from_secs(60));
                Some(Atividade {
                    jogo: Some(jogo.titulo().to_string()),
                    linhas,
                    imagem: self.capa_publica(&jogo.chave),
                    desde: Some(desde),
                })
            }
            None if modo == NoDiscord::SoComJogo => None,
            None => Some(Atividade {
                jogo: None,
                linhas: vec![
                    t!("Cuidando dos saves").into(),
                    t!("Na biblioteca: {0}", style::contar_jogos(self.jogos.len())),
                ],
                imagem: None,
                desde: None,
            }),
        };
        if atividade != self.no_discord {
            self.no_discord.clone_from(&atividade);
            // A conversa com o Discord só para junto com o app.
            let _ = self.discord.send(atividade);
        }
    }

    /// Começa a observar o que um jogo sem save conhecido grava.
    fn observar(&mut self, chave: &str) {
        let Some(jogo) = self.jogo(chave).filter(|j| j.saves.is_empty() && !j.dispensa() && !j.pausado).cloned() else {
            return;
        };
        let (amb, base, desde) = (self.amb.clone(), self.base.clone(), SystemTime::now());
        self.em_segundo_plano(move |_| {
            let olheiro = Olheiro::novo(&amb, &base, &jogo, desde);
            Aviso::Olheiro(jogo.chave, olheiro)
        });
    }

    fn consultar_olheiro(&mut self, chave: &str, fim: bool) {
        let achado = self.jogo(chave).is_some_and(|j| !j.saves.is_empty());
        let olheiro = if fim || achado { self.olheiros.remove(chave) } else { self.olheiros.get(chave).cloned() };
        let Some((olheiro, vezes)) = olheiro.filter(|_| !achado) else { return };
        if let Some((_, v)) = self.olheiros.get_mut(chave) {
            *v += 1;
        }
        // Ao fechar, uma olhada nas datas pega o que o aviso do sistema tiver perdido.
        let varrer = fim || olheiro.precisa_varrer() && vezes % VARRER_A_CADA == VARRER_A_CADA - 1;
        let (amb, chave) = (self.amb.clone(), chave.to_string());
        self.em_segundo_plano(move |_| {
            if varrer {
                olheiro.varrer();
            }
            Aviso::Pistas { chave, pistas: olheiro.pistas(&amb), fim }
        });
    }

    /// Usa sozinho o que não deixa dúvida e pergunta o resto.
    fn seguir_pistas(&mut self, chave: String, mut pistas: Vec<Pista>, fim: bool) {
        let Some(jogo) = self.jogo(&chave).filter(|j| j.saves.is_empty()) else { return };
        let nome = jogo.titulo().to_string();
        let recusadas = self.config.jogos.get(&chave).map(|a| a.recusadas.clone()).unwrap_or_default();
        let de_outro =
            |p: &Path| self.jogos.iter().any(|j| j.saves.iter().any(|s| p.starts_with(s) || s.starts_with(p)));
        pistas.retain(|p| !recusadas.contains(&p.pasta) && !de_outro(&p.pasta));
        let Some(primeira) = pistas.first() else { return };
        if primeira.forte {
            self.ajuste(&chave).descoberta = Some(primeira.pasta.clone());
            self.gravar_config();
            self.palpites.remove(&chave);
            self.config.sugestoes_vistas.insert(chave.clone());
            self.recado(Ok(t!(
                "Achei o save de {0} e já incluí nos backups. Dá para trocar a pasta na página do jogo.",
                nome
            )));
            if fim && self.vigiando() {
                self.guardar_ao_achar.insert(chave);
            }
            self.procurar();
        } else {
            let novas: Vec<PathBuf> = pistas.into_iter().map(|p| p.pasta).collect();
            if self.palpites.insert(chave, novas).is_none() {
                self.recado(Ok(t!(
                    "Acho que sei onde fica o save de {0}. Abra o jogo na biblioteca para conferir.",
                    nome
                )));
            }
        }
    }

    /// Conta uma vez que apareceram jogos com save achado pelo app.
    fn avisar_descobertos(&mut self) {
        if self.na_entrada() {
            return;
        }
        let novos: Vec<(String, String)> = self
            .jogos
            .iter()
            .filter(|j| j.descoberto && !self.config.sugestoes_vistas.contains(&j.chave))
            .map(|j| (j.chave.clone(), j.titulo().to_string()))
            .collect();
        let texto = match novos.as_slice() {
            [] => return,
            [(_, nome)] => t!("Achei o save de {0}.", nome),
            _ => t!("Achei saves de mais {0} jogos. Eles já estão na biblioteca.", novos.len()),
        };
        self.config.sugestoes_vistas.extend(novos.into_iter().map(|(c, _)| c));
        self.so_gravar();
        self.recado(Ok(texto));
    }

    /// Fechar a janela não encerra o app se ele estiver cuidando dos saves.
    fn cuidar_do_fechamento(&mut self, ctx: &egui::Context) {
        let cuida = self.config.automatico && self.config.destino_confirmado;
        if self.saindo || !cuida || !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        match self.config.continuar_aberto {
            Some(true) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.recolher(ctx);
            }
            Some(false) => {}
            None => {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.abrir_janela(Janela::AoFechar);
            }
        }
    }

    fn procurar(&mut self) {
        if self.procurando {
            self.procurar_de_novo = true;
            return;
        }
        self.procurando = true;
        self.procurou_em = self.mov.agora;
        let (base, config) = (self.base.clone(), self.config.clone());
        self.em_segundo_plano(move |envio| {
            let _ = envio.send(Aviso::Nuvens(config::nuvens(), config::espaco_livre(&config.destino)));
            let (amb, jogos, sugestoes) = library::procurar(&base, &config);
            Aviso::Lista(amb, jogos, sugestoes)
        });
    }

    pub fn pedir_imagem(&mut self, indice: usize, tipo: Tipo) {
        let jogo = self.jogos[indice].clone();
        self.pedir_imagem_de(&jogo, tipo);
    }

    /// Com um jogo aberto, o computador é dele.
    pub fn leve(&self) -> bool {
        self.config.modo_leve && !self.em_jogo.is_empty()
    }

    /// Aumenta ou diminui tudo conforme a tela e a escolha da pessoa. Só mexe quando o resultado muda, para o Ctrl com
    /// mais e menos continuar valendo.
    fn cuidar_do_tamanho(&mut self, ctx: &egui::Context) -> f32 {
        let antes = ctx.zoom_factor();
        // O tamanho da tela vem na medida do app, que já conta o aumento de agora.
        let altura = ctx.input(|i| i.viewport().monitor_size).map(|m| m.y * antes).filter(|a| *a > 0.0);
        let quer = match (self.config.tamanho, altura) {
            (Some(t), _) => f32::from(t.clamp(80, 200)) / 100.0,
            (None, Some(altura)) => style::aumento_da_tela(altura),
            (None, None) => return antes,
        };
        if (quer - self.aumento).abs() > 0.01 {
            self.aumento = quer;
            ctx.set_zoom_factor(quer);
            return quer;
        }
        antes
    }

    /// Ajusta o gasto do app ao momento: com jogo aberto, minimizado ou em uso.
    fn cuidar_do_gasto(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let (minimizado, escala) =
            ctx.input(|i| (i.viewport().minimized == Some(true), i.viewport().native_pixels_per_point.unwrap_or(1.0)));
        let escala = escala * self.cuidar_do_tamanho(ctx);
        let ritmo = Ritmo { leve: self.leve(), minimizado, escala };
        crate::glass::simplificar(ritmo.leve || ritmo.minimizado || !self.config.animacoes);
        if (ritmo.escala < 1.5) != (self.ritmo.escala < 1.5) {
            style::ajustar_letras(ctx, escala);
        }
        if ritmo != self.ritmo {
            self.ritmo = ritmo;
            // As imagens voltam do disco, no tamanho certo para agora.
            self.soltar_tudo();
            if ritmo.leve || ritmo.minimizado {
                crate::glass::limpar(frame.gl());
                system::devolver_memoria();
            }
        }
        if let Some(quando) = self.devolver_em {
            let falta = quando - self.mov.agora;
            if falta <= 0.0 {
                self.devolver_em = None;
                system::devolver_memoria();
            } else if !(self.ritmo.leve || self.ritmo.minimizado) {
                ctx.request_repaint_after(Duration::from_secs_f64(falta));
            }
        }
    }

    fn soltar_tudo(&mut self) {
        self.imagens.retain(|_, i| matches!(i, Imagem::Buscando));
        self.vistas.clear();
        self.ambiente = FundoDaJanela::default();
        self.destaque.anterior = None;
        self.devolver_em = Some(self.mov.agora + DEVOLVER_EM);
    }

    /// Pede a imagem uma vez por jogo, só quando ela aparece na tela.
    pub fn pedir_imagem_de(&mut self, jogo: &Jogo, tipo: Tipo) {
        if self.ritmo.minimizado || (matches!(tipo, Tipo::Fundo | Tipo::Logo) && self.ritmo.leve) {
            // Minimizado não carrega nada; no modo jogo, a capa desfocada faz o papel do fundo largo.
            return;
        }
        let chave = (jogo.chave.clone(), tipo);
        self.vistas.insert(chave.clone(), self.mov.agora);
        if self.imagens.contains_key(&chave) {
            return;
        }
        let steam = jogo.steam.or(jogo.capa_da_steam);
        let ficha = match steam {
            Some(id) => self.catalogo.por_steam(id),
            None => self.catalogo.por_chave(&jogo.chave),
        };
        let pedido = covers::Pedido {
            chave: jogo.chave.clone(),
            nome: jogo.nome.clone(),
            tipo,
            steam: steam.or(ficha.map(|f| f.steam)),
            microsoft: self.base.por_nome(&jogo.nome).and_then(|e| e.microsoft.as_deref().map(String::from)),
            console: jogo
                .capa_do_console
                .clone()
                .or_else(|| self.base.por_nome(&jogo.nome).and_then(|e| e.console.as_deref().map(String::from))),
            propria: jogo.capa.clone(),
            enderecos: ficha.map(|f| f.enderecos.clone()).unwrap_or_default(),
            largura: (LARGURA_DA_CAPA * self.ritmo.escala * if self.ritmo.leve { 0.6 } else { 1.0 }) as u32,
            guardar: tipo != Tipo::Mini && self.jogo(&jogo.chave).is_some(),
        };
        self.imagens.insert(chave, Imagem::Buscando);
        let (fila, sinal) = &*self.fila_imagens;
        let mut fila = fila.lock().expect("buscar capas não entra em pânico");
        fila.push((pedido, self.amb.steam.clone(), self.config.baixar_capas));
        // Quem passou rápido pela tela sai da fila. Se voltar a aparecer, é pedido de novo.
        if fila.len() > PEDIDOS_NA_FILA {
            let (velho, ..) = fila.remove(0);
            self.imagens.remove(&(velho.chave, velho.tipo));
        }
        sinal.notify_one();
    }

    /// Solta as imagens que não estão na tela e limita fundos largos na placa de vídeo.
    fn soltar_imagens(&mut self) {
        let mut fundos: Vec<((String, Tipo), f64)> = self
            .imagens
            .iter()
            .filter(|((_, tipo), img)| *tipo == Tipo::Fundo && !matches!(img, Imagem::Buscando))
            .map(|(k, _)| (k.clone(), self.vistas.get(k).copied().unwrap_or(0.0)))
            .collect();
        if fundos.len() > FUNDOS_NA_MEMORIA {
            fundos.sort_by(|a, b| a.1.total_cmp(&b.1));
            let remover = fundos.len() - FUNDOS_NA_MEMORIA;
            for (k, _) in fundos.into_iter().take(remover) {
                self.imagens.remove(&k);
                self.vistas.remove(&k);
            }
            self.devolver_em = Some(self.mov.agora + DEVOLVER_EM);
        }
        if self.imagens.len() > IMAGENS_NA_MEMORIA {
            let limite = self.mov.agora - 4.0;
            let vistas = &self.vistas;
            self.imagens.retain(|c, i| matches!(i, Imagem::Buscando) || vistas.get(c).is_some_and(|v| *v > limite));
            self.vistas.retain(|_, v| *v > limite);
            self.devolver_em = Some(self.mov.agora + DEVOLVER_EM);
        }
    }

    /// Apaga do disco capas que não são de nenhum jogo da biblioteca e mantém o cache dentro do limite.
    fn limpar_cache_de_capas(&self) {
        let mut manter: std::collections::HashSet<String> = std::collections::HashSet::new();
        for jogo in &self.jogos {
            let steam = jogo.steam.or(jogo.capa_da_steam);
            let ficha = match steam {
                Some(id) => self.catalogo.por_steam(id),
                None => self.catalogo.por_chave(&jogo.chave),
            };
            let steam = steam.or(ficha.map(|f| f.steam));
            let entrada = self.base.por_nome(&jogo.nome);
            let microsoft = entrada.and_then(|e| e.microsoft.as_deref());
            let console = jogo.capa_do_console.as_deref().or_else(|| entrada.and_then(|e| e.console.as_deref()));
            manter.extend(covers::nomes_no_cache(&jogo.chave, steam, microsoft, console));
        }
        std::thread::spawn(move || covers::limpar_cache(&covers::pasta_cache(), &manter, covers::LIMITE_CACHE));
    }

    pub fn vazio_de_janelas(&self) -> bool {
        matches!(self.janela, Janela::Nenhuma)
    }

    fn abrir_janela(&mut self, janela: Janela) {
        if matches!(janela, Janela::Adicionar { .. }) {
            self.limpar_procura();
        }
        self.janela = janela;
        self.janela_desde = self.mov.agora;
    }

    fn ir(&mut self, pagina: Pagina) {
        if self.pagina != pagina {
            if matches!(pagina, Pagina::Jogo(_)) && matches!(self.pagina, Pagina::Inicio | Pagina::Biblioteca) {
                self.voltar_para = self.pagina.clone();
            }
            self.pagina = pagina;
            self.selecao.clear();
            self.menu_perfil_inicio = false;
            self.pagina_desde = self.mov.agora;
            self.grade_desde = self.mov.agora;
            self.voo = None;
        }
    }

    /// Anota que o save deste PC está igual ao que foi guardado ou restaurado agora.
    fn anotar_conferido(&mut self, chave: &str) {
        let agora = chrono::Local::now().naive_local();
        let ajuste = self.ajuste(chave);
        ajuste.conferido = Some(agora);
        ajuste.falha = None;
        if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
            j.conferido = Some(agora);
            j.falha = None;
        }
        self.festas.insert(chave.to_string(), self.mov.agora);
    }

    fn receber(&mut self) {
        while let Ok(aviso) = self.avisos.try_recv() {
            match aviso {
                Aviso::Lista(amb, jogos, sugestoes) => {
                    self.sugestoes = sugestoes;
                    self.amb = amb;
                    if self.jogos.is_empty() {
                        self.grade_desde = self.mov.agora;
                        self.destaque.desde = self.mov.agora;
                        self.destaque.espera = self.mov.agora;
                    }
                    let mut jogos = jogos;
                    // Reaplica ajustes feitos enquanto a busca rodava em segundo plano.
                    for jogo in &mut jogos {
                        if let Some(ajuste) = self.config.jogos.get(&jogo.chave) {
                            jogo.so_aqui = ajuste.so_aqui;
                            jogo.pausado = ajuste.pausado;
                            jogo.favorito = ajuste.favorito;
                            jogo.fixadas.clone_from(&ajuste.fixadas);
                            jogo.ignorados.clone_from(&ajuste.ignorados);
                            jogo.mesmo_assim =
                                ajuste.mesmo_assim || self.config.tambem_com_a_loja && jogo.com_a_loja.is_some();
                        }
                    }
                    self.jogos = jogos;
                    self.lista_pronta = true;
                    self.procurando = false;
                    self.limpar_cache_de_capas();
                    self.avisar_vigia();
                    self.mandar_tudo();
                    self.avisar_descobertos();
                    self.guardar_achados();
                    self.devolver_em = Some(self.mov.agora + DEVOLVER_EM);
                    if std::mem::take(&mut self.procurar_de_novo) {
                        self.procurar();
                    }
                }
                Aviso::Imagem { chave, tipo, imagem, desfocada } => {
                    let opcoes = if tipo == Tipo::Logo {
                        TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
                    } else {
                        TextureOptions::LINEAR
                    };
                    let carregar = |i| self.ctx.load_texture(format!("{chave} {tipo:?}"), i, opcoes);
                    let pronta = imagem.map_or(Imagem::Nenhuma, |i| Imagem::Pronta {
                        textura: carregar(i),
                        desfocada: desfocada.map(carregar),
                        desde: self.mov.agora,
                    });
                    self.imagens.insert((chave, tipo), pronta);
                    self.soltar_imagens();
                    if self.abertura.is_some() {
                        // Uma imagem por quadro, para a abertura não engasgar.
                        break;
                    }
                }
                Aviso::Copias { chave, copias, conferido, texto } => {
                    self.ocupado = None;
                    self.trocar_copias(&chave, copias);
                    if conferido {
                        self.mandar(&chave, true);
                        self.anotar_conferido(&chave);
                        self.gravar_config();
                    }
                    self.recado(texto);
                    // Uma busca que já estava rodando traria a lista de antes.
                    self.procurar();
                }
                Aviso::Todos { copias, texto } => {
                    self.ocupado = None;
                    for (chave, lista, conferido) in copias {
                        self.trocar_copias(&chave, lista);
                        if conferido {
                            self.mandar(&chave, true);
                            self.anotar_conferido(&chave);
                        }
                    }
                    self.gravar_config();
                    self.recado(texto);
                    self.procurar();
                }
                Aviso::HoraDeAtualizar => self.atualizar(false),
                Aviso::Versao(versao, pedida) => self.mudou_a_versao(versao, pedida),
                Aviso::Andamento(texto) => self.ocupado = Some(texto),
                Aviso::Plano(chave, plano) => {
                    self.ocupado = None;
                    match plano {
                        Ok(p) => self.abrir_janela(Janela::Restaurar(chave, p)),
                        Err(e) => self.recado(Err(e)),
                    }
                }
                Aviso::Pasta(escolha, Some(caminho)) => self.escolhido(escolha, caminho),
                Aviso::Pasta(_, None) => {}
                Aviso::Vigia(evento) => self.aconteceu(evento),
                Aviso::Olheiro(chave, olheiro) => {
                    if self.em_jogo.contains(&chave) {
                        self.olheiros.insert(chave, (Arc::new(olheiro), 0));
                    }
                }
                Aviso::Pistas { chave, pistas, fim } => self.seguir_pistas(chave, pistas, fim),
                Aviso::Nuvem(novidade) => self.novidade(novidade),
                Aviso::Destino(trocar, feito) => self.destino_testado(trocar, feito),
                Aviso::Nuvens(nuvens, livre) => {
                    (self.nuvens, self.espaco_livre) = (nuvens, livre);
                    let pedida = self.nuvem_pedida.and_then(|n| self.nuvens.iter().find(|(nome, _)| nome == n));
                    if let Some((_, raiz)) = pedida.filter(|_| self.ocupado.is_none()) {
                        self.acoes.push(Acao::UsarDestino(config::pasta_das_copias(raiz)));
                        self.nuvem_pedida = None;
                    }
                }
                Aviso::CapaPublica(chave, endereco) => {
                    self.capas_publicas.insert(chave, endereco);
                }
                Aviso::Foto(endereco, foto) => {
                    // No menu ela aparece bem menor, e sem isto a borda dos traços fica serrilhada.
                    let reduzida = TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
                    self.fotos.insert(endereco, foto.map(|i| self.ctx.load_texture("foto", i, reduzida)));
                }
                Aviso::Perfil(chave, perfil) => {
                    if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
                        j.perfil.clone_from(&perfil);
                    }
                    let ajuste = self.ajuste(&chave);
                    // O que sai de uso continua na lista, mesmo que nunca tenha tido um save.
                    let anterior = std::mem::replace(&mut ajuste.perfil, perfil.clone());
                    for nome in [anterior, perfil] {
                        if !ajuste.perfis.contains(&nome) {
                            ajuste.perfis.push(nome);
                        }
                    }
                }
                Aviso::Traslado(saves, falhas) => {
                    self.ocupado = None;
                    // Baixados, eles passam a fazer parte do histórico daqui, e a espera acaba.
                    for save in &saves {
                        self.config.esperando.remove(&save.chave);
                    }
                    self.so_gravar();
                    if let Some(falha) = falhas.first() {
                        self.recado(Err(t!("Não consegui baixar {0} saves. {1}", falhas.len(), falha)));
                    }
                    if !saves.is_empty() {
                        self.abrir_janela(Janela::ConferirTraslado(saves));
                    }
                }
                Aviso::Feito(texto) => {
                    self.ocupado = None;
                    self.recado(texto);
                }
                Aviso::Integridade(relatorio) => {
                    self.ocupado = None;
                    self.abrir_janela(Janela::Integridade(relatorio));
                }
                Aviso::Recarregar(texto) => {
                    self.ocupado = None;
                    let ok = texto.is_ok();
                    self.recado(texto);
                    if ok {
                        self.procurar();
                    }
                }
            }
        }
    }

    fn destino_testado(&mut self, trocar: Option<PathBuf>, feito: Result<(), String>) {
        let Some(caminho) = trocar else {
            if let Err(e) = feito {
                self.recado(Err(e));
            }
            return;
        };
        self.ocupado = None;
        let proteger = std::mem::take(&mut self.proteger_depois);
        if let Err(e) = feito {
            return self.recado(Err(e));
        }
        let mudou = self.config.destino != caminho;
        let antiga = std::mem::replace(&mut self.config.destino, caminho);
        self.config.destino_confirmado = true;
        self.nuvem_pedida = None;
        self.oferecer_traslado |= mudou || proteger;
        self.ajustar_e_procurar();
        if proteger {
            // Um backup novo esconderia o que outro computador deixou aqui. Desses jogos, a pessoa escolhe antes.
            let de_antes: BTreeSet<String> = backups::jogos_guardados(&self.config.destino)
                .iter()
                .map(|(nome, _)| self.base.chave_do_jogo(nome))
                .collect();
            let com_save = self.jogos.iter().filter(|j| !j.saves.is_empty() || j.tem_registro_aqui);
            let livres: Vec<String> = com_save.map(|j| j.chave.clone()).filter(|c| !de_antes.contains(c)).collect();
            if !livres.is_empty() {
                return self.guardar_varios(livres);
            }
        }
        let nuvem = config::nuvem_da_pasta(&self.config.destino);
        self.recado(Ok(match nuvem {
            Some(nuvem) if mudou => t!("Conectado ao {0}. Os próximos backups vão para lá.", nuvem),
            None if mudou => t!("Os próximos backups vão para a nova pasta. Os antigos ficaram onde estavam.").into(),
            _ => t!("Testei a pasta, e ela está pronta para os backups.").into(),
        }));
        if mudou
            && !backups::jogos_guardados(&antiga).is_empty()
            && let Some(recado) = self.recados.last_mut()
        {
            recado.botao = Some(Acao::LevarBackups(antiga));
            recado.ate += 15.0;
        }
    }

    fn abrir_no_sistema(&mut self, alvo: &Path) {
        let programa = match std::env::consts::OS {
            "windows" => "explorer",
            "macos" => "open",
            _ => "xdg-open",
        };
        if let Err(e) = std::process::Command::new(programa).arg(alvo).spawn() {
            self.recado(Err(t!("Não consegui abrir {0}: {1}", alvo.display(), e)));
        }
    }

    /// Deixa na página do jogo por que ele não foi guardado, até uma cópia dar certo.
    fn anotar_falha(&mut self, chave: &str, texto: &str, permissao: bool) {
        let quando = chrono::Local::now().naive_local();
        let falha = Some(Falha { quando, texto: texto.to_string(), permissao });
        self.ajuste(chave).falha.clone_from(&falha);
        if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
            j.falha = falha;
        }
        self.gravar_config();
    }

    fn trocar_copias(&mut self, chave: &str, copias: Vec<Copia>) {
        if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
            let criados = self.config.jogos.get(chave).map(|a| a.perfis.as_slice()).unwrap_or_default();
            j.por_copias(copias, criados);
        }
    }

    fn ajuste(&mut self, chave: &str) -> &mut AjusteJogo {
        let nome = self.jogo(chave).map(|j| j.nome.clone());
        let ajuste = self.config.jogos.entry(chave.to_string()).or_default();
        if let Some(nome) = nome {
            ajuste.nome = nome;
        }
        ajuste
    }

    fn trocar_programas(&mut self, chave: &str) {
        let programas = self.ajuste(chave).programas.clone();
        if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
            j.programas = programas;
        }
        self.gravar_config();
    }

    fn ajustar_e_procurar(&mut self) {
        self.gravar_config();
        self.procurar();
    }

    fn escolher(&mut self, escolha: Escolha) {
        // O Mac só deixa abrir a janela a partir da tela; a espera é que vai para segundo plano.
        let d = rfd::AsyncFileDialog::new();
        let zip = |d: rfd::AsyncFileDialog| d.add_filter(t!("Backup em .zip"), &["zip"]);
        let janela: Pin<Box<dyn Future<Output = Option<rfd::FileHandle>> + Send>> = match &escolha {
            Escolha::PastaDeSave(_) | Escolha::PassoDoPlano(_) | Escolha::PassoDoTraslado(..) => {
                Box::pin(d.set_title(t!("Escolha a pasta do save")).pick_folder())
            }
            Escolha::Programa(_) => {
                let d = d.set_title(t!("Escolha o jogo"));
                Box::pin(match std::env::consts::OS {
                    "windows" => d.add_filter(t!("Programa"), &["exe", "bat", "lnk"]).pick_file(),
                    "macos" => d.set_directory("/Applications").pick_file(),
                    _ => d.pick_file(),
                })
            }
            Escolha::ArquivoDeSave(_) => Box::pin(d.set_title(t!("Escolha o arquivo do save")).pick_file()),
            Escolha::Capa(_) => Box::pin(
                d.set_title(t!("Escolha a capa")).add_filter(t!("Imagem"), &["png", "jpg", "jpeg", "webp"]).pick_file(),
            ),
            Escolha::FotoPerfil => Box::pin(
                d.set_title(t!("Escolha a foto de perfil"))
                    .add_filter(t!("Imagem"), &["png", "jpg", "jpeg", "webp"])
                    .pick_file(),
            ),
            Escolha::ImportarZip(_) => Box::pin(
                d.add_filter(t!("Save compactado"), &["zip", "7z", "rar"])
                    .set_title(t!("Escolha o save (.zip, .7z ou .rar)"))
                    .pick_file(),
            ),
            Escolha::ImportarPasta(_) => Box::pin(d.set_title(t!("Escolha a pasta com o save")).pick_folder()),
            Escolha::Exportar(origem) => {
                let jogo = origem.parent().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy();
                let data = origem.file_name().unwrap_or_default().to_string_lossy();
                let nome = format!("{jogo} {data}");
                Box::pin(zip(d).set_title(t!("Exportar backup para")).set_file_name(nome).save_file())
            }
            Escolha::ExportarTudo => Box::pin(d.set_title(t!("Exportar todos os backups para")).pick_folder()),
            Escolha::ExportarVarios(_) => Box::pin(d.set_title(t!("Exportar backups selecionados para")).pick_folder()),
            Escolha::ImportarTudo => Box::pin(d.set_title(t!("Importar backups da pasta")).pick_folder()),
            Escolha::Destino => Box::pin(d.set_title(t!("Onde salvar os backups")).pick_folder()),
            Escolha::PastaDeJogos => Box::pin(d.set_title(t!("Escolha a pasta onde ficam seus jogos")).pick_folder()),
        };
        self.em_segundo_plano(move |_| {
            let caminho = pollster::block_on(janela).map(|a| a.path().to_path_buf());
            Aviso::Pasta(escolha, caminho)
        });
    }

    fn escolhido(&mut self, escolha: Escolha, caminho: PathBuf) {
        match escolha {
            Escolha::PastaDeSave(chave) | Escolha::ArquivoDeSave(chave) => {
                if self.amb.ampla_demais(&caminho) {
                    self.recado(Err(t!(
                        "{0} tem coisas de muitos programas. Escolha a pasta do save, dentro dela.",
                        caminho.display()
                    )));
                    return;
                }
                // A pasta que o app achou sozinho dá lugar à que a pessoa mostrou.
                let atuais = self.jogo(&chave).filter(|j| !j.descoberto).map(|j| j.saves.clone()).unwrap_or_default();
                let ajuste = self.ajuste(&chave);
                if ajuste.saves.is_empty() {
                    ajuste.saves = atuais;
                }
                if !ajuste.saves.contains(&caminho) {
                    ajuste.saves.push(caminho);
                }
                self.ajustar_e_procurar();
            }
            Escolha::Programa(chave) => {
                if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
                    j.abrir = Some(caminho.clone());
                }
                self.ajuste(&chave).abrir = Some(caminho);
                self.gravar_config();
                self.executar(Acao::Jogar(chave));
            }
            Escolha::Capa(chave) => {
                self.ajuste(&chave).capa = Some(caminho);
                self.imagens.retain(|(c, _), _| *c != chave);
                if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
                    j.capa.clone_from(&self.config.jogos[&chave].capa);
                }
                self.ajustar_e_procurar();
            }
            Escolha::FotoPerfil => {
                self.config.foto_local = Some(caminho);
                self.gravar_config();
                self.buscar_fotos();
            }
            Escolha::ImportarZip(chave) | Escolha::ImportarPasta(chave) => {
                let Some(jogo) = self.jogo(&chave).cloned() else { return };
                let destino = self.config.destino.clone();
                self.ocupado = Some(t!("Importando para {0}", jogo.nome));
                self.em_segundo_plano(move |_| {
                    let texto = backups::importar(&destino, &jogo.alvo(), &caminho)
                        .map(|_| t!("Save importado. Clique em Restaurar para usar no jogo.").to_string());
                    Aviso::Copias { chave, conferido: false, copias: backups::listar(&destino, &jogo.nome), texto }
                });
            }
            Escolha::Exportar(origem) => self.em_segundo_plano(move |_| {
                Aviso::Feito(
                    std::fs::copy(&origem, &caminho)
                        .map(|_| t!("Backup exportado para {0}", caminho.display()))
                        .map_err(|e| t!("Não consegui exportar para {0}: {1}", caminho.display(), e)),
                )
            }),
            Escolha::ExportarTudo => {
                let origem = self.config.destino.clone();
                self.ocupado = Some(t!("Exportando todos os backups").into());
                self.em_segundo_plano(move |_| {
                    let feito = backups::exportar_tudo(&origem, &caminho).map(|(jogos, bytes)| {
                        if jogos == 0 {
                            t!("Ainda não há backups para exportar.").into()
                        } else {
                            t!(
                                "Exportados {0} ({1}) para {2}",
                                style::contar_jogos(jogos),
                                style::tamanho(bytes),
                                caminho.display()
                            )
                        }
                    });
                    Aviso::Feito(feito)
                });
            }
            Escolha::ExportarVarios(chaves) => {
                let origem = self.config.destino.clone();
                let nomes: Vec<String> = chaves.iter().filter_map(|c| self.jogo(c).map(|j| j.nome.clone())).collect();
                self.ocupado = Some(t!("Exportando backups selecionados").into());
                self.em_segundo_plano(move |_| {
                    let feito = backups::exportar_selecionados(&origem, &caminho, &nomes).map(|(jogos, bytes)| {
                        if jogos == 0 {
                            t!("Ainda não há backups para exportar.").into()
                        } else {
                            t!(
                                "Exportados {0} ({1}) para {2}",
                                style::contar_jogos(jogos),
                                style::tamanho(bytes),
                                caminho.display()
                            )
                        }
                    });
                    Aviso::Feito(feito)
                });
            }
            Escolha::ImportarTudo => {
                let destino = self.config.destino.clone();
                self.ocupado = Some(t!("Importando pacote de backups").into());
                self.em_segundo_plano(move |_| {
                    let feito = backups::importar_tudo(&caminho, &destino).map(|(jogos, importados, ignorados)| {
                        if importados == 0 {
                            if ignorados > 0 {
                                t!("Todos os backups desta pasta já estavam salvos aqui.").into()
                            } else {
                                t!("Nenhum backup compatível encontrado nesta pasta.").into()
                            }
                        } else {
                            t!(
                                "Importados {0} backups de {1}.",
                                importados,
                                style::contar_jogos(jogos)
                            )
                        }
                    });
                    Aviso::Recarregar(feito)
                });
            }
            Escolha::Destino => self.acoes.push(Acao::UsarDestino(caminho)),
            Escolha::PastaDeJogos => {
                if !self.config.pastas_de_jogos.contains(&caminho) {
                    self.config.pastas_de_jogos.push(caminho);
                }
                self.ajustar_e_procurar();
            }
            Escolha::PassoDoPlano(i) => {
                if let Janela::Restaurar(_, plano) = &mut self.janela
                    && let Some(passo) = plano.passos.get_mut(i)
                {
                    passo.pasta = Some(caminho);
                }
            }
            Escolha::PassoDoTraslado(chave, i) => {
                if self.amb.ampla_demais(&caminho) {
                    self.recado(Err(t!(
                        "{0} tem coisas de muitos programas. Escolha a pasta do save, dentro dela.",
                        caminho.display()
                    )));
                } else if let Janela::ConferirTraslado(saves) = &mut self.janela
                    && let Some(save) = saves.iter_mut().find(|s| s.chave == chave)
                {
                    save.escolher(i, caminho);
                }
            }
        }
    }

    fn executar(&mut self, acao: Acao) {
        match acao {
            Acao::Ir(pagina) => self.ir(pagina),
            Acao::AbrirJogo(chave, origem) => {
                self.ir(Pagina::Jogo(chave));
                self.voo = origem;
            }
            Acao::Filtrar(filtro) => {
                if self.filtro != filtro {
                    self.filtro = filtro;
                    self.grade_desde = self.mov.agora;
                }
                self.ir(Pagina::Biblioteca);
            }
            Acao::Ordenar(ordem) => {
                self.config.ordem = ordem;
                self.grade_desde = self.mov.agora;
                self.so_gravar();
            }
            Acao::EscolherFoto(servico) => {
                self.config.foto_local = None;
                self.gravar_config();
                self.pedir_a_nuvem(Pedido::Foto(servico));
            }
            Acao::EscolherNome(nome) => self.pedir_a_nuvem(Pedido::Nome(nome)),
            Acao::LimparFotoLocal => {
                self.config.foto_local = None;
                self.gravar_config();
                self.buscar_fotos();
            }
            Acao::SalvarSgdb(chave) => {
                let chave = chave.trim().to_string();
                if chave.is_empty() {
                    return;
                }
                match saveplus_core::vault::guardar(covers::CHAVE_SGDB, &chave) {
                    Ok(()) => {
                        self.config.usar_sgdb = true;
                        covers::definir_chave_sgdb(Some(chave));
                        self.imagens.retain(|_, i| matches!(i, Imagem::Pronta { .. }));
                        self.so_gravar();
                        self.recado(Ok(t!("Chave do SteamGridDB salva.").into()));
                    }
                    Err(e) => self.recado(Err(e)),
                }
            }
            Acao::RemoverSgdb => match saveplus_core::vault::apagar(covers::CHAVE_SGDB) {
                Ok(()) => {
                    self.config.usar_sgdb = false;
                    covers::definir_chave_sgdb(None);
                    self.so_gravar();
                    self.recado(Ok(t!("Chave do SteamGridDB removida.").into()));
                }
                Err(e) => self.recado(Err(e)),
            },
            Acao::ModoLeve(sim) => {
                self.config.modo_leve = sim;
                self.gravar_config();
            }
            Acao::Animar(sim) => {
                self.config.animacoes = sim;
                self.gravar_config();
            }
            Acao::Tema(tema) => {
                self.config.tema = tema;
                self.gravar_config();
            }
            Acao::VerProgramas(chave) => {
                self.abrir_janela(Janela::Programas(chave, processes::escolhas(processes::abertos())));
            }
            Acao::LigarPrograma(chave, programa) => {
                let programas = &mut self.ajuste(&chave).programas;
                if !programas.contains(&programa) {
                    programas.push(programa);
                }
                self.trocar_programas(&chave);
            }
            Acao::DesligarPrograma(chave, programa) => {
                self.ajuste(&chave).programas.retain(|p| *p != programa);
                self.trocar_programas(&chave);
            }
            Acao::Automatico(como) => {
                self.config.automatico = como != Automatico::Desligado;
                let daqui_a_pouco = chrono::Local::now().naive_local() + chrono::TimeDelta::hours(1);
                self.config.pausado_ate = (como == Automatico::UmaHora).then_some(daqui_a_pouco);
                self.gravar_config();
            }
            Acao::Manter(quantas) => {
                self.config.manter = quantas;
                self.gravar_config();
            }
            Acao::Avisar(sim) => {
                self.config.avisar = sim;
                self.so_gravar();
            }
            Acao::AbrirComOComputador(sim) => {
                if let Err(e) = system::com_o_computador::ligar(sim) {
                    self.recado(Err(e));
                }
                self.com_o_computador = system::com_o_computador::ligado();
            }
            Acao::Intervalo(minutos) => {
                self.config.intervalo = minutos;
                self.gravar_config();
            }
            Acao::ContinuarAberto(sim) => {
                self.config.continuar_aberto = sim;
                self.gravar_config();
            }
            Acao::Falar(idioma) => {
                self.config.idioma = idioma;
                self.config.aplicar_idioma();
                #[cfg(target_os = "macos")]
                crate::macos::traduzir_menu();
                self.gravar_config();
            }
            Acao::EntrarNaNuvem(servico) => {
                let desistiu = Arc::new(AtomicBool::new(false));
                if let Some(n) = &mut self.nuvem {
                    n.entrando = Some((servico, desistiu.clone()));
                }
                self.pedir_a_nuvem(Pedido::Entrar(servico, desistiu));
                // O convidado só fala com a nuvem quando pede para entrar, então a lista dele se atualiza aqui.
                self.pedir_a_nuvem(Pedido::Servicos);
            }
            Acao::SerConvidado => {
                self.executar(Acao::DesistirDaNuvem);
                self.config.convidado = true;
                self.gravar_config();
                self.pagina_desde = self.mov.agora;
                self.grade_desde = self.mov.agora;
            }
            Acao::AbrirEntrada => {
                self.config.convidado = false;
                self.pagina_desde = self.mov.agora;
                self.pedir_a_nuvem(Pedido::Servicos);
            }
            Acao::LigarServico => {
                if let Some(nuvem) = cloud::endereco() {
                    self.ligando_servico = true;
                    let idioma = saveplus_core::translations::atual().codigo();
                    self.executar(Acao::AbrirSite(format!("{nuvem}/ligar?lingua={idioma}")));
                }
            }
            Acao::DesistirDaNuvem => {
                if let Some(n) = &mut self.nuvem {
                    n.codigo = None;
                    if let Some((_, desistiu)) = n.entrando.take() {
                        desistiu.store(true, Ordering::Relaxed);
                    }
                }
            }
            Acao::SairDaNuvem => self.pedir_a_nuvem(Pedido::Sair),
            Acao::BaixarDaNuvem(chave, copia) => {
                let Some(jogo) = self.jogo(&chave) else { return };
                let (jogo, steam) = (jogo.nome.clone(), jogo.steam);
                self.ocupado = Some(t!("Baixando {0} da nuvem", jogo));
                self.pedir_a_nuvem(Pedido::Baixar { chave, jogo, steam, copia, destino: self.config.destino.clone() });
            }
            Acao::ApagarDaNuvem(copia) => {
                self.ocupado = Some(t!("Apagando da nuvem").into());
                self.pedir_a_nuvem(Pedido::Apagar(copia));
            }
            Acao::AtualizarSozinho(sim) => {
                self.config.atualizar = sim;
                self.so_gravar();
                if sim {
                    self.atualizar(false);
                }
            }
            Acao::BuscarVersao => self.atualizar(true),
            Acao::TrocarDeVersao => {
                let subindo = self.nuvem.as_ref().is_some_and(|n| n.subindo.is_some());
                if !self.em_jogo.is_empty() || self.ocupado.is_some() || subindo {
                    let texto = t!("Feche o jogo e espere o backup terminar para atualizar.");
                    return self.recado(Err(texto.into()));
                }
                REABRIR.store(true, Ordering::Relaxed);
                self.executar(Acao::Sair);
            }
            Acao::AbrirPagina(endereco) => self.ctx.open_url(egui::OpenUrl::new_tab(endereco)),
            Acao::TirarDaNuvem(chaves) => {
                let copias = self.nuvem.iter().flat_map(|n| &n.copias);
                let saem = copias.filter(|c| chaves.contains(&self.base.chave_do_jogo(&c.jogo))).cloned().collect();
                self.so_aqui(&chaves, true);
                self.ocupado = Some(t!("Apagando da nuvem").into());
                self.pedir_a_nuvem(Pedido::ApagarVarias(saem));
            }
            Acao::SoAqui(chaves, sim) => {
                self.so_aqui(&chaves, sim);
                self.selecao.clear();
                if !sim {
                    chaves.iter().for_each(|c| self.mandar(c, true));
                }
            }
            Acao::Tamanho(tamanho) => {
                self.config.tamanho = tamanho;
                self.so_gravar();
            }
            Acao::TambemComALoja(sim) => {
                self.config.tambem_com_a_loja = sim;
                self.ajustar_e_procurar();
            }
            Acao::MesmoAssim(chaves, sim) => {
                for chave in &chaves {
                    self.ajuste(chave).mesmo_assim = sim;
                }
                self.jogos.iter_mut().filter(|j| chaves.contains(&j.chave)).for_each(|j| j.mesmo_assim = sim);
                self.selecao.clear();
                self.gravar_config();
            }
            Acao::ReligarNuvem => {
                if let Some(n) = &mut self.nuvem {
                    n.problema = None;
                }
                self.pedir_a_nuvem(Pedido::Ligar);
            }
            Acao::UsarOsDaqui => {
                // Só os que têm save aqui. Os outros continuam protegidos até ganharem um.
                let chaves: Vec<String> = self.em_duvida().iter().map(|j| j.chave.clone()).collect();
                for chave in &chaves {
                    self.config.esperando.remove(chave);
                }
                self.so_gravar();
                for chave in &chaves {
                    self.mandar(chave, true);
                }
            }
            Acao::UsarOsDaNuvem => {
                let chaves: Vec<String> = self.em_duvida().iter().map(|j| j.chave.clone()).collect();
                let achados = self.para_trazer().into_iter().filter(|a| chaves.contains(&a.chave));
                let marcados: Vec<_> = achados.map(|a| (a, true)).collect();
                if marcados.is_empty() {
                    return self.recado(Err(t!("Não achei esses saves na nuvem agora. Tente de novo em instantes.").into()));
                }
                self.abrir_janela(Janela::Traslado(marcados));
            }
            Acao::Jogar(chave) => {
                let Some(jogo) = self.jogo(&chave) else { return };
                let nome = jogo.titulo().to_string();
                match launcher::jeito(jogo) {
                    None => self.escolher(Escolha::Programa(chave)),
                    Some(jeito) => match launcher::abrir(&jeito) {
                        Ok(()) => self.recado(Ok(t!("Abrindo {0}", nome))),
                        Err(e) => self.recado(Err(t!("Não consegui abrir {0}: {1}", nome, e))),
                    },
                }
            }
            Acao::TrocarSave(chave, nome) => self.trocar_de_save(&chave, nome),
            Acao::CriarSave { chave, nome, do_zero } => self.criar_save(chave, &nome, do_zero),
            Acao::ApagarSave(chave, nome) => {
                let Some(outro) = self.jogo(&chave).and_then(|j| j.outros.iter().find(|o| o.nome == nome)).cloned()
                else {
                    return;
                };
                let falhas = outro.copias.iter().filter(|c| std::fs::remove_file(&c.arquivo).is_err()).count();
                if falhas == 0 {
                    self.ajuste(&chave).perfis.retain(|p| *p != nome);
                    self.gravar_config();
                } else {
                    self.recado(Err(t!("Não consegui apagar {0} backups.", falhas)));
                }
                if let Some(jogo) = self.jogo(&chave).map(|j| j.nome.clone()) {
                    self.trocar_copias(&chave, backups::listar(&self.config.destino, &jogo));
                }
            }
            Acao::VerTraslado => {
                let achados = self.para_trazer();
                if achados.is_empty() {
                    return self.recado(Ok(t!("Os saves daqui já estão em dia.").into()));
                }
                // Onde já há um save, a pessoa decide. Nada é trocado sem ela marcar.
                let sem_save = |a: &Achado| self.jogo(&a.chave).is_none_or(|j| j.saves.is_empty());
                let marcados = achados.into_iter().map(|a| (sem_save(&a), a)).map(|(sim, a)| (a, sim)).collect();
                self.abrir_janela(Janela::Traslado(marcados));
            }
            Acao::PrepararTraslado(escolhidos) => {
                let na_nuvem = |a: &Achado| match &a.fonte {
                    Fonte::Nuvem(c) => Some(c.clone()),
                    Fonte::Aqui(_) => None,
                };
                let copias: Vec<CopiaNaNuvem> = escolhidos.iter().filter_map(na_nuvem).collect();
                self.trazendo = escolhidos;
                if copias.is_empty() {
                    self.planejar_traslado(Vec::new());
                } else {
                    self.ocupado = Some(t!("Baixando seus saves").into());
                    self.pedir_a_nuvem(Pedido::BaixarVarias { copias, destino: self.config.destino.clone() });
                }
            }
            Acao::Trazer => {
                if let Janela::ConferirTraslado(saves) = std::mem::replace(&mut self.janela, Janela::Nenhuma) {
                    self.trazer(saves);
                }
            }
            Acao::Apresentado(proteger) => {
                self.config.apresentado = true;
                self.so_gravar();
                if proteger {
                    self.proteger_depois = true;
                    self.executar(Acao::UsarDestino(self.config.destino.clone()));
                }
            }
            Acao::Confiar(chave) => {
                let feito = match self.jogo(&chave).and_then(|j| j.suspeita()) {
                    Some(copia) => backups::confiar(copia),
                    None => Ok(()),
                };
                if let Some(nome) = self.jogo(&chave).map(|j| j.nome.clone()) {
                    self.trocar_copias(&chave, backups::listar(&self.config.destino, &nome));
                }
                match feito {
                    Ok(()) => {
                        self.anotar_conferido(&chave);
                        self.gravar_config();
                        self.mandar(&chave, true);
                    }
                    Err(e) => self.recado(Err(e)),
                }
            }
            Acao::NoDiscord(quando) => {
                self.config.discord = quando;
                self.so_gravar();
            }
            Acao::Relatar(assunto) => self.executar(Acao::AbrirSite(saveplus_core::bug_report::endereco(assunto))),
            Acao::AbrirSite(endereco) => {
                let (programa, antes): (_, &[&str]) = match std::env::consts::OS {
                    "windows" => ("rundll32", &["url.dll,FileProtocolHandler"]),
                    "macos" => ("open", &[]),
                    _ => ("xdg-open", &[]),
                };
                if std::process::Command::new(programa).args(antes).arg(&endereco).spawn().is_err() {
                    self.recado(Err(t!("Não consegui abrir o navegador. Abra {0}", endereco)));
                }
            }
            Acao::Sair => {
                self.saindo = true;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Acao::Janela(j) => self.abrir_janela(j),
            Acao::Procurar => self.procurar(),
            Acao::Escolher(e) => self.escolher(e),
            Acao::Guardar(chave) => {
                let Some(jogo) = self.jogo(&chave).cloned() else { return };
                if jogo.pede_licenca() {
                    return self.abrir_janela(Janela::Grandes(vec![chave.clone()], vec![chave]));
                }
                let (destino, amb) = (self.config.destino.clone(), self.amb.clone());
                self.ocupado = Some(t!("Salvando {0}", jogo.nome));
                self.em_segundo_plano(move |_| {
                    let feito = backups::guardar(&destino, &jogo.alvo(), &jogo.saves, &amb, Origem::Normal);
                    let conferido = feito.as_ref().is_ok_and(|g| !matches!(g, Guardado::Suspeito(_)));
                    let texto = feito.and_then(|g| match g {
                        Guardado::Novo(_) => Ok(t!("Backup de {0} feito.", jogo.nome)),
                        Guardado::SemMudanca | Guardado::Mudando => Ok(t!("{0} já estava em dia.", jogo.nome)),
                        Guardado::Suspeito(_) => {
                            Err(t!("O save de {0} parece corrompido. Confira na página do jogo.", jogo.nome))
                        }
                    });
                    Aviso::Copias { chave, conferido, copias: backups::listar(&destino, &jogo.nome), texto }
                });
            }
            Acao::GuardarTodos => {
                let todos = self.jogos.iter().filter(|j| !j.dispensa()).map(|j| j.chave.clone()).collect();
                self.guardar_varios(todos);
            }
            Acao::GuardarVarios(chaves) => self.guardar_varios(chaves),
            Acao::GuardarGrandes(chaves, grandes) => {
                self.aceitar_grandes(&grandes);
                self.guardar_varios(chaves);
            }
            Acao::AceitarGrande(chave) => {
                self.aceitar_grandes(std::slice::from_ref(&chave));
                self.executar(Acao::Guardar(chave));
            }
            Acao::UsarSugestoes(escolhidas) => {
                for s in &escolhidas {
                    let ajuste = self.config.jogos.entry(s.chave.clone()).or_default();
                    ajuste.nome.clone_from(&s.nome);
                    ajuste.steam = ajuste.steam.or(s.steam);
                    ajuste.saves = vec![s.pasta.clone()];
                    self.palpites.remove(&s.chave);
                }
                self.dispensar_sugestoes();
                self.sugestoes.retain(|s| !escolhidas.contains(s));
                self.recado(Ok(t!("Saves adicionados à biblioteca: {0}.", escolhidas.len())));
                self.ajustar_e_procurar();
            }
            Acao::DispensarSugestoes => self.dispensar_sugestoes(),
            Acao::UsarPalpite(chave, pasta) => {
                self.palpites.remove(&chave);
                self.escolhido(Escolha::PastaDeSave(chave), pasta);
            }
            Acao::EsquecerPalpites(chave) => {
                let mut recusadas = self.palpites.remove(&chave).unwrap_or_default();
                if let Some(i) = self.sugestoes.iter().position(|s| s.chave == chave) {
                    recusadas.push(self.sugestoes.remove(i).pasta);
                }
                self.recusar(&chave, recusadas);
            }
            Acao::TirarSave(chave, caminho) => {
                if self.jogo(&chave).is_some_and(|j| j.descoberto) {
                    self.recusar(&chave, vec![caminho]);
                    return self.procurar();
                }
                let restantes: Vec<PathBuf> = self
                    .jogo(&chave)
                    .map(|j| j.saves.iter().filter(|s| **s != caminho).cloned().collect())
                    .unwrap_or_default();
                self.ajuste(&chave).saves = restantes;
                self.ajustar_e_procurar();
            }
            Acao::LiberarPastas => {
                let ajustes = "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders";
                self.abrir_no_sistema(Path::new(ajustes));
            }
            Acao::VerRegistro => self.abrir_no_sistema(&activity_log::arquivo()),
            Acao::CapaOriginal(chave) => {
                self.ajuste(&chave).capa = None;
                self.imagens.retain(|(c, _), _| *c != chave);
                if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
                    j.capa = None;
                }
                self.ajustar_e_procurar();
            }
            Acao::VoltarAoAutomatico(chave) => {
                self.ajuste(&chave).saves.clear();
                // Sem isto, um jogo que só existia pela pasta manual sumiria da lista.
                self.ajuste(&chave).adicionado = true;
                self.ajustar_e_procurar();
            }
            Acao::PlanejarRestauracao(chave, arquivo) => {
                let Some(jogo) = self.jogo(&chave).cloned() else { return };
                let amb = self.amb.clone();
                self.ocupado = Some(t!("Lendo o backup").into());
                self.em_segundo_plano(move |_| {
                    let plano =
                        backups::planejar(&arquivo, &amb, jogo.pasta.as_deref(), &jogo.saves, |p| jogo.aceita(&amb, p));
                    Aviso::Plano(chave, plano)
                });
            }
            Acao::Restaurar => {
                let Janela::Restaurar(chave, plano) = std::mem::replace(&mut self.janela, Janela::Nenhuma) else {
                    return;
                };
                let Some(jogo) = self.jogo(&chave).cloned() else { return };
                let (destino, amb) = (self.config.destino.clone(), self.amb.clone());
                self.ocupado = Some(t!("Restaurando {0}", jogo.nome));
                self.adotar_pastas(&jogo, &plano);
                self.em_segundo_plano(move |envio| {
                    let feito = backups::aplicar(&destino, &jogo.alvo(), &jogo.saves, &amb, &plano);
                    if feito.is_ok() {
                        let _ = envio.send(Aviso::Perfil(chave.clone(), plano.perfil.clone()));
                    }
                    let texto = feito.map(|n| {
                        let arquivos = if n == 1 { t!("1 arquivo").to_string() } else { t!("{0} arquivos", n) };
                        t!("Save de {0} restaurado ({1}).", jogo.nome, arquivos)
                    });
                    Aviso::Copias {
                        chave,
                        conferido: texto.is_ok(),
                        copias: backups::listar(&destino, &jogo.nome),
                        texto,
                    }
                });
            }
            Acao::ExcluirCopia(chave, arquivo) => {
                let feito = std::fs::remove_file(&arquivo)
                    .map(|()| t!("Backup excluído.").to_string())
                    .map_err(|e| t!("Não consegui excluir: {0}", e));
                if feito.is_ok()
                    && let Some(arq) = arquivo.file_name().and_then(|n| n.to_str()).map(String::from)
                {
                    let ajuste = self.ajuste(&chave);
                    let mudou = ajuste.notas_copias.remove(&arq).is_some() | ajuste.fixadas.remove(&arq);
                    if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
                        j.fixadas.remove(&arq);
                    }
                    if mudou {
                        self.so_gravar();
                    }
                }
                if let Some(nome) = self.jogo(&chave).map(|j| j.nome.clone()) {
                    let copias = backups::listar(&self.config.destino, &nome);
                    self.trocar_copias(&chave, copias);
                }
                self.recado(feito);
            }
            Acao::Adicionar(nome) => {
                let sw = self
                    .base
                    .por_nome(&nome)
                    .is_none()
                    .then(|| {
                        saveplus_core::emulators::switch_por_nome(&nome)
                            .or_else(|| saveplus_core::emulators::wii_por_nome(&nome))
                    })
                    .flatten();
                let nome = self
                    .base
                    .por_nome(&nome)
                    .map(|e| e.nome.to_string())
                    .or_else(|| sw.as_ref().map(|s| s.nome.clone()))
                    .unwrap_or_else(|| nome.trim().to_string());
                let chave = self.base.chave_do_jogo(&nome);
                let ajuste = self.config.jogos.entry(chave.clone()).or_default();
                ajuste.nome = nome.clone();
                ajuste.adicionado = true;
                ajuste.pela_pessoa = true;
                ajuste.oculto = false;
                // Entra na lista já, enquanto a busca completa roda.
                if self.jogo(&chave).is_none() {
                    let entrada = self.base.por_nome(&nome);
                    let steam = entrada.and_then(|e| e.steam);
                    let capa_da_steam = sw.as_ref().and_then(|s| s.steam);
                    let capa_do_console = entrada
                        .and_then(|e| e.console.as_deref().map(String::from))
                        .or_else(|| sw.and_then(|s| s.capa));
                    self.jogos.push(Jogo {
                        chave: chave.clone(),
                        nome,
                        steam,
                        capa_da_steam,
                        capa_do_console,
                        ..Default::default()
                    });
                    self.jogos.sort_by_key(|j| j.nome.to_lowercase());
                }
                self.busca.clear();
                self.filtro = Filtro::Todos;
                self.janela = Janela::Nenhuma;
                self.ir(Pagina::Jogo(chave));
                self.ajustar_e_procurar();
            }
            Acao::Remover(chaves) => {
                for chave in &chaves {
                    self.ajuste(chave).oculto = true;
                }
                let (tirados, ficam) =
                    std::mem::take(&mut self.jogos).into_iter().partition(|j: &Jogo| chaves.contains(&j.chave));
                self.jogos = ficam;
                self.selecao.clear();
                self.ir(Pagina::Biblioteca);
                self.gravar_config();
                self.recado(Ok(if chaves.len() == 1 {
                    t!("Jogo removido da biblioteca. O save e os backups dele continuam salvos.").into()
                } else {
                    t!("{0} jogos removidos da biblioteca. Os saves e os backups continuam salvos.", chaves.len())
                }));
                if let Some(recado) = self.recados.last_mut() {
                    recado.desfazer = tirados;
                    recado.ate += 4.0;
                }
            }
            Acao::TrazerDeVolta(chaves) => {
                for chave in &chaves {
                    if let Some(ajuste) = self.config.jogos.get_mut(chave) {
                        ajuste.oculto = false;
                    }
                }
                // Volta para a tela já. A busca completa confere o resto.
                for recado in &mut self.recados {
                    let voltam: Vec<Jogo> = recado.desfazer.extract_if(.., |j| chaves.contains(&j.chave)).collect();
                    if !voltam.is_empty() {
                        recado.ate = self.mov.agora;
                    }
                    self.jogos.extend(voltam);
                }
                self.jogos.sort_by_key(|j| j.titulo().to_lowercase());
                self.ajustar_e_procurar();
            }
            Acao::Pausar(chaves, sim) => {
                for chave in &chaves {
                    self.ajuste(chave).pausado = sim;
                }
                self.jogos.iter_mut().filter(|j| chaves.contains(&j.chave)).for_each(|j| j.pausado = sim);
                self.selecao.clear();
                self.gravar_config();
            }
            Acao::ApagarCopias(chaves) => {
                let mut falha = None;
                let mut limpou_meta = false;
                let destino = self.config.destino.clone();
                let mut apagados: Vec<(String, Vec<String>)> = Vec::new();
                for jogo in self.jogos.iter_mut().filter(|j| chaves.contains(&j.chave)) {
                    let mut nomes = Vec::new();
                    for copia in &jogo.copias {
                        match std::fs::remove_file(&copia.arquivo) {
                            Ok(()) => {
                                if let Some(n) = copia.arquivo.file_name().and_then(|n| n.to_str()) {
                                    jogo.fixadas.remove(n);
                                    nomes.push(n.to_string());
                                }
                            }
                            Err(e) => falha = Some(t!("Não consegui excluir: {0}", e)),
                        }
                    }
                    if !nomes.is_empty() {
                        apagados.push((jogo.chave.clone(), nomes));
                    }
                    jogo.copias = backups::do_perfil(&destino, &jogo.nome, &jogo.perfil);
                }
                for (chave, nomes) in apagados {
                    if let Some(ajuste) = self.config.jogos.get_mut(&chave) {
                        for n in nomes {
                            limpou_meta |= ajuste.notas_copias.remove(&n).is_some() | ajuste.fixadas.remove(&n);
                        }
                    }
                }
                if limpou_meta {
                    self.so_gravar();
                }
                self.selecao.clear();
                self.avisar_vigia();
                self.recado(falha.map_or(Ok(t!("Backups apagados.").into()), Err));
            }
            Acao::Renomear(chave, nome) => {
                let nome = nome.trim().to_string();
                let Some(jogo) = self.jogos.iter_mut().find(|j| j.chave == chave) else { return };
                jogo.apelido = if nome == jogo.nome { String::new() } else { nome };
                let apelido = jogo.apelido.clone();
                self.ajuste(&chave).apelido = apelido;
                self.jogos.sort_by_key(|j| j.titulo().to_lowercase());
                self.gravar_config();
            }
            Acao::BaixarNuvem(nome, site) => {
                self.nuvem_pedida = Some(nome);
                self.recado(Ok(t!("Instale o {0} e entre na sua conta. Quando você voltar, eu conecto.", nome)));
                self.executar(Acao::AbrirSite(site.into()));
            }
            Acao::LevarBackups(antiga) => self.escolhido(Escolha::ImportarTudo, antiga),
            Acao::UsarDestino(caminho) => {
                self.ocupado = Some(t!("Testando a pasta").into());
                self.em_segundo_plano(move |_| {
                    let feito = config::preparar_destino(&caminho);
                    Aviso::Destino(Some(caminho), feito)
                });
            }
            Acao::TirarPastaDeJogos(i) => {
                self.config.pastas_de_jogos.remove(i);
                self.ajustar_e_procurar();
            }
            Acao::BaixarCapas(sim) => {
                self.config.baixar_capas = sim;
                self.imagens.retain(|_, i| matches!(i, Imagem::Pronta { .. }));
                self.gravar_config();
            }
            Acao::AdicionarIgnorado(chave, texto) => {
                let novas: Vec<String> = texto
                    .split([',', ';'])
                    .filter_map(backups::normalizar_regra)
                    .collect();
                if novas.is_empty() {
                    return;
                }
                let ajuste = self.ajuste(&chave);
                for regra in novas {
                    if !ajuste.ignorados.contains(&regra) {
                        ajuste.ignorados.push(regra);
                    }
                }
                let lista = ajuste.ignorados.clone();
                if let Some(jogo) = self.jogos.iter_mut().find(|j| j.chave == chave) {
                    jogo.ignorados = lista;
                    (jogo.tamanho, jogo.mexido) = backups::medir_com(&jogo.saves, &jogo.ignorados);
                }
                self.gravar_config();
                self.avisar_vigia();
            }
            Acao::RemoverIgnorado(chave, indice) => {
                let ajuste = self.ajuste(&chave);
                if indice < ajuste.ignorados.len() {
                    ajuste.ignorados.remove(indice);
                }
                let lista = ajuste.ignorados.clone();
                if let Some(jogo) = self.jogos.iter_mut().find(|j| j.chave == chave) {
                    jogo.ignorados = lista;
                    (jogo.tamanho, jogo.mexido) = backups::medir_com(&jogo.saves, &jogo.ignorados);
                }
                self.gravar_config();
                self.avisar_vigia();
            }
            Acao::NotaCopia(chave, arquivo, texto) => {
                let limpo = texto.trim().to_string();
                let ajuste = self.ajuste(&chave);
                if limpo.is_empty() {
                    ajuste.notas_copias.remove(&arquivo);
                } else {
                    ajuste.notas_copias.insert(arquivo, limpo);
                }
                self.gravar_config();
            }
            Acao::FixarCopia(chave, arquivo, sim) => {
                let ajuste = self.ajuste(&chave);
                if sim {
                    ajuste.fixadas.insert(arquivo);
                } else {
                    ajuste.fixadas.remove(&arquivo);
                }
                let fixadas = ajuste.fixadas.clone();
                if let Some(jogo) = self.jogos.iter_mut().find(|j| j.chave == chave) {
                    jogo.fixadas = fixadas;
                }
                self.gravar_config();
                self.avisar_vigia();
            }
            Acao::VerArquivosCopia(jogo, data, caminho) => match backups::listar_arquivos(&caminho) {
                Ok(arquivos) => self.abrir_janela(Janela::ArquivosCopia { jogo, data, arquivos }),
                Err(e) => self.recado(Err(e)),
            },
            Acao::SincronizarNuvem => {
                if self.nuvem.is_some() && self.config.nuvem.is_some() {
                    self.pedir_a_nuvem(Pedido::Sincronizar);
                    self.recado(Ok(t!("Sincronizando com a nuvem.").into()));
                }
            }
            Acao::ModoLista(sim) => {
                self.config.em_lista = sim;
                self.so_gravar();
            }
            Acao::PeriodoInicio(sim) => {
                self.config.periodo_30d = sim;
                self.so_gravar();
            }
            Acao::ImportarCaminho(chave, caminho) => {
                self.escolhido(Escolha::ImportarZip(chave), caminho);
            }
            Acao::TrocarCapaCaminho(chave, caminho) => {
                self.escolhido(Escolha::Capa(chave), caminho);
            }
            Acao::Favoritar(chave, sim) => {
                self.ajuste(&chave).favorito = sim;
                if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == chave) {
                    j.favorito = sim;
                }
                self.so_gravar();
            }
            Acao::FavoritarVarios(chaves, sim) => {
                for chave in &chaves {
                    self.ajuste(chave).favorito = sim;
                    if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == *chave) {
                        j.favorito = sim;
                    }
                }
                self.so_gravar();
            }
            Acao::VerificarIntegridade => {
                if self.ocupado.is_some() {
                    return;
                }
                let destino = self.config.destino.clone();
                let ctx = self.ctx.clone();
                self.ocupado = Some(t!("Verificando integridade dos backups").into());
                self.em_segundo_plano(move |envio| {
                    let rel = backups::verificar_tudo(&destino, |jogo, atual, total| {
                        let _ = envio.send(Aviso::Andamento(t!(
                            "Verificando {0} ({1} de {2})",
                            jogo,
                            atual,
                            total
                        )));
                        ctx.request_repaint();
                    });
                    Aviso::Integridade(rel)
                });
            }
            Acao::EnxugarAntigos(chaves) => {
                if self.ocupado.is_some() || chaves.is_empty() {
                    return;
                }
                let destino = self.config.destino.clone();
                let alvos: Vec<(String, BTreeSet<String>)> = chaves
                    .iter()
                    .filter_map(|c| {
                        let jogo = self.jogo(c)?;
                        Some((jogo.nome.clone(), jogo.fixadas.clone()))
                    })
                    .collect();
                if alvos.is_empty() {
                    return;
                }
                self.ocupado = Some(t!("Limpando backups antigos").into());
                self.em_segundo_plano(move |_| {
                    let mut removidos = 0usize;
                    let mut bytes = 0u64;
                    for (nome, fixadas) in alvos {
                        let (r, b) = backups::enxugar_antigos(&destino, &nome, &fixadas);
                        removidos += r;
                        bytes += b;
                    }
                    let msg = if removidos == 0 {
                        t!("Nenhum backup antigo para remover. Os recentes, manuais e fixados foram mantidos.").into()
                    } else {
                        t!("Removidos {0} backups antigos ({1} liberados).", removidos, style::tamanho(bytes))
                    };
                    Aviso::Recarregar(Ok(msg))
                });
            }
            Acao::CompararCopias { jogo, de, para, novo, anterior } => match backups::comparar_backups(&novo, &anterior) {
                Ok(diff) => self.abrir_janela(Janela::DiferencaCopia { jogo, de, para, diff }),
                Err(e) => self.recado(Err(e)),
            },
            Acao::CompararComAtual { chave, de, backup } => {
                let Some(jogo) = self.jogo(&chave).cloned() else { return };
                match backups::comparar_com_atual(&backup, &jogo.alvo(), &jogo.saves, &self.amb, &self.config.destino) {
                    Ok(diff) => self.abrir_janela(Janela::DiferencaCopia {
                        jogo: jogo.titulo().to_string(),
                        de,
                        para: t!("Save atual").into(),
                        diff,
                    }),
                    Err(e) => self.recado(Err(e)),
                }
            }
            Acao::Abrir(caminho) => {
                let pasta = if caminho.is_dir() { caminho } else { caminho.parent().unwrap_or(&caminho).into() };
                self.abrir_no_sistema(&pasta);
            }
        }
    }

    fn aceitar_grandes(&mut self, chaves: &[String]) {
        for chave in chaves {
            self.ajuste(chave).aceita_grande = true;
            if let Some(j) = self.jogos.iter_mut().find(|j| j.chave == *chave) {
                j.aceita_grande = true;
            }
        }
        self.gravar_config();
    }

    /// Sugestões que a biblioteca ainda não mostrou.
    pub fn sugestoes_novas(&self) -> usize {
        self.sugestoes.iter().filter(|s| !self.config.sugestoes_vistas.contains(&s.chave)).count()
    }

    /// Jogos com um save aqui e outro na nuvem, sem nada em comum. Os que esperam mas não têm save neste computador não
    /// pedem escolha nenhuma: não há o que enviar.
    pub fn em_duvida(&self) -> Vec<&Jogo> {
        let tem_save = |j: &&Jogo| !j.saves.is_empty() || j.tem_registro_aqui;
        self.jogos.iter().filter(tem_save).filter(|j| self.config.esperando.contains(&j.chave)).collect()
    }

    /// A pessoa disse que estas pastas não são o save, então elas não voltam.
    fn recusar(&mut self, chave: &str, pastas: Vec<PathBuf>) {
        let ajuste = self.ajuste(chave);
        ajuste.descoberta = ajuste.descoberta.take().filter(|d| !pastas.contains(d));
        ajuste.recusadas.extend(pastas);
        self.gravar_config();
    }

    /// Backup dos jogos que fecharam antes de o save deles entrar na lista.
    fn guardar_achados(&mut self) {
        if self.ocupado.is_some() {
            return;
        }
        let pronto = |c: &&String| self.jogo(c).is_some_and(|j| !j.saves.is_empty() && !j.pede_licenca());
        if let Some(chave) = self.guardar_ao_achar.iter().find(pronto).cloned() {
            self.guardar_ao_achar.remove(&chave);
            self.executar(Acao::Guardar(chave));
        }
    }

    fn dispensar_sugestoes(&mut self) {
        self.config.sugestoes_vistas.extend(self.sugestoes.iter().map(|s| s.chave.clone()));
        self.so_gravar();
    }

    fn guardar_varios(&mut self, chaves: Vec<String>) {
        let escolhidos = self
            .jogos
            .iter()
            .filter(|j| (!j.saves.is_empty() || j.tem_registro_aqui) && chaves.contains(&j.chave));
        let jogos: Vec<Jogo> = escolhidos.cloned().collect();
        if jogos.is_empty() {
            return self.recado(Err(t!("Não encontrei o save de nenhum desses jogos.").into()));
        }
        let grandes: Vec<String> = jogos.iter().filter(|j| j.pede_licenca()).map(|j| j.chave.clone()).collect();
        if !grandes.is_empty() {
            return self.abrir_janela(Janela::Grandes(chaves, grandes));
        }
        let (destino, amb, ctx) = (self.config.destino.clone(), self.amb.clone(), self.ctx.clone());
        self.janela = Janela::Nenhuma;
        self.ocupado = Some(t!("Salvando seus jogos").into());
        self.em_segundo_plano(move |envio| {
            let (mut novos, mut em_dia, mut falhas) = (0, 0, Vec::new());
            let mut copias = Vec::new();
            for (i, jogo) in jogos.iter().enumerate() {
                let _ = envio.send(Aviso::Andamento(t!("Salvando {0} ({1} de {2})", jogo.nome, i + 1, jogos.len())));
                ctx.request_repaint();
                let feito = backups::guardar(&destino, &jogo.alvo(), &jogo.saves, &amb, Origem::Normal);
                let conferido = feito.as_ref().is_ok_and(|g| !matches!(g, Guardado::Suspeito(_)));
                match feito {
                    Ok(Guardado::Suspeito(_)) => falhas.push(t!("{0}: o save parece corrompido.", jogo.nome)),
                    Ok(Guardado::Novo(_)) => novos += 1,
                    Ok(Guardado::SemMudanca | Guardado::Mudando) => em_dia += 1,
                    Err(e) => falhas.push(format!("{}: {e}", jogo.nome)),
                }
                copias.push((jogo.chave.clone(), backups::listar(&destino, &jogo.nome), conferido));
            }
            let resumo = t!("Backups novos: {0}. Já em dia: {1}.", novos, em_dia);
            let texto = match falhas.first() {
                None => Ok(resumo),
                Some(f) => Err(t!("{0} Falharam: {1}. {2}", resumo, falhas.len(), f)),
            };
            Aviso::Todos { copias, texto }
        });
    }
}

/// Um código curto ao acaso. Não diz nada sobre o computador nem sobre a pessoa.
fn codigo_novo() -> String {
    use std::hash::{BuildHasher, RandomState};
    format!("{:08x}", RandomState::new().hash_one(std::process::id()) as u32)
}

/// Liga o carteiro da nuvem, se este app já tiver uma.
fn abrir_nuvem(envio: &Sender<Aviso>, ctx: &egui::Context) -> Option<NuvemDoApp> {
    let (envio, ctx) = (envio.clone(), ctx.clone());
    let carteiro = uploads::contratar(&cloud::endereco()?, "SavePlus", move |novidade| {
        let _ = envio.send(Aviso::Nuvem(novidade));
        ctx.request_repaint();
    });
    Some(NuvemDoApp {
        carteiro,
        entrando: None,
        codigo: None,
        copias: Vec::new(),
        conta: None,
        problema: None,
        subindo: None,
    })
}

fn para_textura(i: image::RgbaImage) -> ColorImage {
    let lados = [i.width() as usize, i.height() as usize];
    ColorImage::from_rgba_unmultiplied(lados, i.as_raw())
}

/// Quatro buscadores dividem a fila, para muitas capas não travarem umas às outras.
fn buscadores_de_imagens(envio: &Sender<Aviso>, ctx: &egui::Context) -> FilaDeImagens {
    let fila = FilaDeImagens::default();
    let agente = covers::agente();
    for _ in 0..4 {
        let (fila, envio, ctx, agente) = (fila.clone(), envio.clone(), ctx.clone(), agente.clone());
        std::thread::spawn(move || {
            loop {
                let (pedidos, sinal) = &*fila;
                let trava = pedidos.lock().expect("buscar capas não entra em pânico");
                let mut trava = sinal.wait_while(trava, |p| p.is_empty()).expect("buscar capas não entra em pânico");
                let Some((pedido, steam, baixar)) = trava.pop() else { continue };
                drop(trava);
                let imagem = covers::buscar(&pedido, &steam, baixar.then_some(&agente));
                let desfocada = imagem.as_ref().filter(|_| pedido.tipo == Tipo::Capa).map(covers::desfocar);
                let aviso = Aviso::Imagem {
                    chave: pedido.chave,
                    tipo: pedido.tipo,
                    imagem: imagem.map(para_textura),
                    desfocada: desfocada.map(para_textura),
                };
                if envio.send(aviso).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
    }
    fila
}

/// Tira a janela da frente e deixa o app cuidando dos saves.
pub fn minimizar(ctx: &egui::Context) {
    #[cfg(target_os = "macos")]
    {
        let _ = ctx;
        crate::macos::minimizar();
    }
    #[cfg(not(target_os = "macos"))]
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
}

impl App {
    /// Recolhe o app para a bandeja (no Windows) ou minimiza (no Mac/Linux).
    pub fn recolher(&self, ctx: &egui::Context) {
        #[cfg(windows)]
        if self.bandeja.ativa() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            return;
        }
        minimizar(ctx);
    }

    fn mostrar_janela(&self, ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
        {
            let _ = ctx;
            crate::macos::mostrar();
        }
        #[cfg(not(target_os = "macos"))]
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        ctx.request_repaint();
    }

    fn atender_bandeja(&mut self, ctx: &egui::Context) {
        while let Ok(acao) = self.bandeja_rx.try_recv() {
            match acao {
                AcaoBandeja::Abrir => self.mostrar_janela(ctx),
                AcaoBandeja::AlternarPausa => {
                    let novo = if self.salvamento() == Automatico::Ligado {
                        Automatico::UmaHora
                    } else {
                        Automatico::Ligado
                    };
                    self.executar(Acao::Automatico(novo));
                }
                AcaoBandeja::BackupTodos => {
                    if self.ocupado.is_none() {
                        self.executar(Acao::GuardarTodos);
                    }
                }
                AcaoBandeja::Sair => self.executar(Acao::Sair),
            }
        }
    }

    fn atualizar_bandeja(&mut self) {
        let status = if let Some(t) = &self.ocupado {
            t.clone()
        } else if let Some(jogo) = self.em_jogo.iter().next().and_then(|c| self.jogo(c)) {
            t!("Jogando {0}", jogo.titulo())
        } else if self.salvamento() != Automatico::Ligado {
            t!("Backup pausado").into()
        } else {
            t!("Tudo em dia").into()
        };
        let pausa = if self.salvamento() == Automatico::Ligado {
            t!("Pausar por 1 hora").into()
        } else {
            t!("Retomar backup automático").into()
        };
        self.bandeja.atualizar(EstadoBandeja {
            status,
            abrir: t!("Abrir {0}", saveplus_core::NOME),
            pausa,
            backup: t!("Backup de todos").into(),
            sair: t!("Sair do {0}", saveplus_core::NOME),
        });
    }
}

impl eframe::App for App {
    /// Roda também com a janela minimizada, quando não há tela para desenhar.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.mov = Movimento::novo(ctx, self.config.animacoes && !self.leve());
        self.receber();
        self.atender_bandeja(ctx);
        self.atualizar_bandeja();
        self.cuidar_do_gasto(ctx, frame);
        self.atualizar_discord();
        if let Some(ate) = self.config.pausado_ate {
            match (ate - chrono::Local::now().naive_local()).to_std() {
                Ok(falta) => ctx.request_repaint_after(falta + Duration::from_millis(50)),
                Err(_) => {
                    self.config.pausado_ate = None;
                    self.gravar_config();
                }
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.avancar_abertura(ui.ctx());
        self.cuidar_do_fechamento(ui.ctx());
        // Um aviso do sistema logo na abertura deixa a janela marcada como em foco sem nunca ter sido usada. Nesse caso, só
        // vale o que o sistema avisou ou o mouse em cima.
        let em_foco =
            ui.input(|i| i.viewport().focused.unwrap_or(true) && (i.focused || i.pointer.latest_pos().is_some()));
        if em_foco && !self.em_foco && !self.leve() && self.mov.agora - self.procurou_em > 10.0 {
            self.procurar();
        }
        if em_foco && !self.em_foco && std::mem::take(&mut self.ligando_servico) {
            self.pedir_a_nuvem(Pedido::Ligar);
        }
        self.em_foco = em_foco;
        if ui.input(|i| !i.events.is_empty()) {
            self.mexeu_em = self.mov.agora;
        }
        if let Some(faltam) = self.minimizar_em {
            // Nos primeiros quadros, a janela ainda não está na tela.
            self.minimizar_em = faltam.checked_sub(1);
            ui.ctx().request_repaint();
            if faltam == 0 {
                self.recolher(ui.ctx());
            }
        }
        self.recados.retain(|r| r.ate > self.mov.agora);
        if let Some(proximo) = self.recados.iter().map(|r| r.ate - 0.25).reduce(f64::min) {
            ui.ctx().request_repaint_after(Duration::from_secs_f64((proximo - self.mov.agora).max(0.02)));
        }
        self.oferecer();
        if self.tema_aplicado != self.config.tema {
            self.tema_aplicado = self.config.tema;
            style::usar_tema(ui.ctx(), self.config.tema);
        }
        self.pintar_ambiente(ui);
        #[cfg(target_os = "macos")]
        self.arrastar_pela_barra(ui);
        if self.na_entrada() {
            self.desenhar_entrada(ui);
        } else {
            self.soltar_parede();
            match self.pagina.clone() {
                Pagina::Inicio => self.desenhar_inicio(ui),
                Pagina::Biblioteca => self.desenhar_biblioteca(ui),
                Pagina::Jogo(chave) => self.desenhar_jogo(ui, &chave),
                Pagina::Ajustes => self.desenhar_ajustes(ui),
            }
            self.desenhar_selecao(ui);
            self.desenhar_lateral(ui);
        }
        // Encaixar nos pixels deixa tudo nítido parado, mas faz movimentos lentos tremerem em telas 100%/125%.
        let em_cena = self.abertura.is_some() || self.nome_em_movimento();
        let parado = self.abertura.is_none()
            && self.menu.parada()
            && !self.nome_em_movimento()
            && !self.mov.animando();
        ui.ctx().tessellation_options_mut(|o| {
            // As letras ficam sempre encaixadas: sem isso, a tela toda borra enquanto o menu abre.
            o.round_text_to_pixels = parado || !em_cena;
            o.round_rects_to_pixels = parado;
        });
        self.desenhar_janela(ui.ctx());
        self.desenhar_recados(ui.ctx());
        self.desenhar_abertura(ui.ctx());
        self.cuidar_dos_atalhos(ui.ctx());
        self.cuidar_do_arrastar(ui.ctx());
        #[cfg(windows)]
        self.desenhar_barra(ui.ctx());
        let acoes = std::mem::take(&mut self.acoes);
        if !acoes.is_empty() {
            ui.ctx().request_repaint();
        }
        for acao in acoes {
            self.executar(acao);
        }
    }
}

impl App {
    /// Atalhos globais: Cmd/Ctrl+K (paleta rápida), Cmd/Ctrl+1/2/3 (abas) e Cmd/Ctrl+S (backup do jogo aberto).
    fn cuidar_dos_atalhos(&mut self, ctx: &egui::Context) {
        if self.na_entrada() {
            return;
        }
        let k = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K));
        if k {
            if matches!(self.janela, Janela::Paleta { .. }) {
                self.janela = Janela::Nenhuma;
            } else if self.vazio_de_janelas() {
                self.abrir_janela(Janela::Paleta { texto: String::new(), selecionado: 0, focar: true });
            }
            return;
        }
        if !self.vazio_de_janelas() {
            return;
        }
        let (n1, n2, n3, f, s, shift_b) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;
            (
                cmd && i.key_pressed(egui::Key::Num1),
                cmd && i.key_pressed(egui::Key::Num2),
                cmd && i.key_pressed(egui::Key::Num3),
                cmd && i.key_pressed(egui::Key::F),
                cmd && !shift && i.key_pressed(egui::Key::S),
                cmd && shift && i.key_pressed(egui::Key::B),
            )
        });
        let digitando = ctx.egui_wants_keyboard_input();
        if n1 {
            self.acoes.push(Acao::Ir(Pagina::Inicio));
        } else if n2 {
            self.acoes.push(Acao::Ir(Pagina::Biblioteca));
        } else if n3 {
            self.acoes.push(Acao::Ir(Pagina::Ajustes));
        } else if f {
            self.acoes.push(Acao::Ir(Pagina::Biblioteca));
            self.focar_busca = true;
        } else if shift_b
            && !digitando
            && self.ocupado.is_none()
            && self.jogos.iter().any(|j| !j.saves.is_empty() || j.tem_registro_aqui)
        {
            self.acoes.push(Acao::Janela(Janela::GuardarTodos));
        } else if s
            && !digitando
            && self.ocupado.is_none()
            && let Pagina::Jogo(ref chave) = self.pagina
            && self.jogo(chave).is_some_and(|j| !j.saves.is_empty() || j.tem_registro_aqui)
        {
            self.acoes.push(Acao::Guardar(chave.clone()));
        }
    }

    /// Arrastar e soltar na página de um jogo: importa `.zip`/`.7z`/`.rar`/pasta ou troca a capa por imagem.
    fn cuidar_do_arrastar(&mut self, ctx: &egui::Context) {
        let Pagina::Jogo(chave) = self.pagina.clone() else { return };
        if !self.vazio_de_janelas() {
            return;
        }
        let (passando, soltos) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone()));
        if passando {
            let nome = self.jogo(&chave).map(|j| j.titulo().to_string()).unwrap_or_default();
            let tela = ctx.content_rect();
            egui::Area::new(egui::Id::unique("soltar_arquivo"))
                .order(egui::Order::Foreground)
                .fixed_pos(tela.min)
                .interactable(false)
                .show(ctx, |ui| {
                    let pintor = ui.painter();
                    pintor.rect_filled(tela, 0.0, egui::Color32::from_black_alpha(150));
                    let caixa = Rect::from_center_size(tela.center(), egui::vec2(420.0, 124.0));
                    crate::glass::Vidro::painel(24.0).pintar(pintor, caixa);
                    style::pintar_icone(
                        pintor,
                        egui::pos2(caixa.center().x, caixa.center().y - 20.0),
                        icone::IMPORTAR,
                        28.0,
                        style::texto(),
                    );
                    pintor.text(
                        egui::pos2(caixa.center().x, caixa.center().y + 18.0),
                        egui::Align2::CENTER_CENTER,
                        t!("Solte para importar save ou trocar a capa de {0}", nome),
                        egui::FontId::new(14.5, style::forte()),
                        style::texto(),
                    );
                });
        }
        for arquivo in soltos {
            let caminho = arquivo.path().to_path_buf();
            if caminho.as_os_str().is_empty() {
                continue;
            }
            let ext = caminho.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
            match ext.as_deref() {
                Some("png" | "jpg" | "jpeg" | "webp") => {
                    self.acoes.push(Acao::TrocarCapaCaminho(chave.clone(), caminho));
                    break;
                }
                Some("zip" | "7z" | "rar") => {
                    self.acoes.push(Acao::ImportarCaminho(chave.clone(), caminho));
                    break;
                }
                _ if caminho.is_dir() => {
                    self.acoes.push(Acao::ImportarCaminho(chave.clone(), caminho));
                    break;
                }
                _ => {}
            }
        }
    }
}

/// Olha os programas abertos em segundo plano. Desligado, fica parado até a próxima ordem.
fn vigiar(envio: &Sender<Aviso>, ctx: &egui::Context) -> Posto {
    let posto: Posto = Arc::new((Mutex::new(Comando::Nova(None)), Condvar::new()));
    let (envio, ctx, meu) = (envio.clone(), ctx.clone(), posto.clone());
    std::thread::spawn(move || {
        let (ordem, sinal) = &*meu;
        let mut vigia = Vigia::default();
        let mut cena: Option<Box<Cena>> = None;
        loop {
            let mut guarda = ordem.lock().expect("a tela não entra em pânico com a trava");
            if let Comando::Nova(nova) = std::mem::replace(&mut *guarda, Comando::Seguir) {
                match nova {
                    Some(_) => vigia.cena_nova(),
                    None => vigia = Vigia::default(),
                }
                cena = nova;
            }
            let Some(cena) = &cena else {
                drop(sinal.wait_while(guarda, |o| matches!(o, Comando::Seguir)));
                continue;
            };
            drop(guarda);
            for evento in vigia.olhar(Instant::now(), &processes::abertos(), cena) {
                // O tempo de jogo sai todo minuto e encheria o registro.
                if !matches!(evento, Evento::Jogou(..)) {
                    activity_log::anotar(&activity_log::arquivo(), &evento.resumo(cena));
                }
                if envio.send(Aviso::Vigia(evento)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            // Sem acordar com ordens novas: elas valem na próxima olhada, e o ritmo fica sempre o mesmo.
            std::thread::sleep(watcher::PASSO);
        }
    });
    posto
}
