//! Leva as cópias para a nuvem e traz de volta, sem segurar a tela. A cópia deste computador
//! é sempre feita antes e não depende de nada daqui.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use crate::vault;
use crate::backups::{self, Copia};
use crate::cloud::{Conta, CopiaNaNuvem, Entrada, Falha, Nuvem, aviso};
use crate::{t, translations};

/// Com o jogo aberto, vai no máximo uma cópia por jogo a cada meia hora.
const ENTRE_ENVIOS: Duration = Duration::from_secs(30 * 60);
/// Sem internet, espera antes de tentar de novo.
const PAUSA: Duration = Duration::from_secs(5 * 60);
const PARADO: Duration = Duration::from_secs(24 * 3600);

pub enum Pedido {
    /// Usa a chave que já está no cofre.
    Ligar,
    /// Perguntar com quais serviços dá para entrar.
    Servicos,
    /// Entrar com um serviço, como "discord". O sinal serve para desistir.
    Entrar(&'static str, Arc<AtomicBool>),
    /// Chegou uma chave nova pelo navegador.
    Chave {
        chave: String,
        nome: String,
    },
    Sair,
    /// De qual serviço vem a foto da conta. Vazio é o automático.
    Foto(String),
    /// Troca o nick da conta. Vazio volta para o automático.
    Nome(String),
    /// Força atualização imediata com a nuvem e libera a fila de envios sem esperar o intervalo.
    Sincronizar,
    /// `ja` não espera o intervalo entre envios. Serve para quando o jogo fecha.
    Enviar {
        jogo: String,
        arquivo: PathBuf,
        ja: bool,
    },
    Baixar {
        chave: String,
        jogo: String,
        steam: Option<u32>,
        copia: CopiaNaNuvem,
        destino: PathBuf,
    },
    /// Apaga uma cópia que está só na nuvem.
    Apagar(CopiaNaNuvem),
    /// Apaga várias, para liberar espaço na conta.
    ApagarVarias(Vec<CopiaNaNuvem>),
    /// Traz uma cópia de cada um destes jogos.
    BaixarVarias {
        copias: Vec<CopiaNaNuvem>,
        destino: PathBuf,
    },
}

#[derive(Debug)]
pub enum Novidade {
    /// O código que a pessoa confere no navegador.
    Codigo {
        mostrar: String,
        endereco: String,
    },
    /// Os serviços que funcionam agora para entrar.
    Servicos(Vec<String>),
    Entrou(String),
    NaoEntrou(String),
    /// Ligada e com a lista em dia. `primeira` pede as cópias que ainda não subiram.
    EmDia {
        copias: Vec<CopiaNaNuvem>,
        conta: Conta,
        primeira: bool,
    },
    /// O jogo que está subindo agora. `None` quando termina.
    Subindo(Option<String>),
    /// A chave não vale mais. O texto vazio é uma saída que a própria pessoa pediu.
    Desligou(String),
    Problema(String),
    Apagada(Result<String, String>),
    /// A conta depois de trocar a foto.
    Foto(Result<Conta, String>),
    /// A conta depois de trocar o nick, ou por que não deu.
    Nome(Result<Conta, String>),
    /// Quantas já chegaram, quantas são e o jogo que está chegando.
    Baixando(usize, usize, String),
    /// Todas as pedidas terminaram. Leva o que não deu certo.
    BaixadasVarias(Vec<String>),
    Baixada {
        chave: String,
        copias: Vec<Copia>,
        texto: Result<String, String>,
    },
}

type Avisar = Arc<dyn Fn(Novidade) + Send + Sync>;

/// A cópia que vale subir: a mais nova que veio do save deste computador.
pub fn para_a_nuvem(copias: &[Copia]) -> Option<&Copia> {
    copias.iter().find(|c| c.origem.boa())
}

/// A mesma cópia pode trocar o fim do nome, mas nunca a data.
pub fn mesma_copia(a: &str, b: &str) -> bool {
    let data = |n: &str| n.get(..backups::TAMANHO_DATA).map(str::to_string);
    data(a).is_some() && data(a) == data(b)
}

fn apagar(nuvem: &Nuvem, copia: &CopiaNaNuvem) -> Result<(), Falha> {
    match nuvem.apagar(copia) {
        // Outro computador já apagou.
        Err(f) if f.aviso().motivo == "sumiu" => Ok(()),
        outro => outro,
    }
}

struct Espera {
    arquivo: PathBuf,
    desde: Instant,
}

struct Carteiro {
    endereco: String,
    /// Nome da chave no cofre.
    cofre: String,
    eu: Sender<Pedido>,
    avisar: Avisar,
    nuvem: Option<Nuvem>,
    /// O que já está na nuvem. `None` até a primeira lista chegar.
    la: Option<Vec<CopiaNaNuvem>>,
    limite: u64,
    fila: BTreeMap<String, Espera>,
    enviados: HashMap<String, Instant>,
    pausa: Option<Instant>,
}

/// Começa a trabalhar em segundo plano. Para quando o `Sender` some.
pub fn contratar(
    endereco: &str,
    cofre: &str,
    avisar: impl Fn(Novidade) + Send + Sync + 'static,
) -> Sender<Pedido> {
    let (envio, pedidos) = channel();
    let mut carteiro = Carteiro {
        endereco: endereco.to_string(),
        cofre: cofre.to_string(),
        eu: envio.clone(),
        avisar: Arc::new(avisar),
        nuvem: None,
        la: None,
        limite: u64::MAX,
        fila: BTreeMap::new(),
        enviados: HashMap::new(),
        pausa: None,
    };
    std::thread::spawn(move || carteiro.trabalhar(&pedidos));
    envio
}

impl Carteiro {
    fn trabalhar(&mut self, pedidos: &Receiver<Pedido>) {
        loop {
            match pedidos.recv_timeout(self.folga()) {
                Ok(p) => self.atender(p),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            // Atende tudo o que já chegou, para só a cópia mais nova de cada jogo subir.
            while let Ok(p) = pedidos.try_recv() {
                self.atender(p);
            }
            if let Err(f) = self.entregar() {
                self.tropecar(f);
            }
        }
    }

    /// Quanto dá para dormir até a próxima coisa a fazer.
    fn folga(&self) -> Duration {
        if self.nuvem.is_none() {
            return PARADO;
        }
        let proximo = if self.la.is_none() { Some(Instant::now()) } else { self.fila.values().map(|e| e.desde).min() };
        let quando = proximo.map(|p| self.pausa.map_or(p, |pausa| p.max(pausa)));
        quando.map_or(PARADO, |q| q.saturating_duration_since(Instant::now()))
    }

    fn avisar(&self, novidade: Novidade) {
        (self.avisar)(novidade);
    }

    fn atender(&mut self, pedido: Pedido) {
        match pedido {
            Pedido::Ligar => match vault::ler(&self.cofre) {
                Ok(Some(chave)) => self.ligar(&chave),
                Ok(None) => self.desligar(t!("Entre de novo na nuvem para continuar enviando seus backups.")),
                Err(e) => self.avisar(Novidade::Problema(e)),
            },
            Pedido::Servicos => {
                let (endereco, avisar) = (self.endereco.clone(), self.avisar.clone());
                std::thread::spawn(move || {
                    // Sem resposta, valem os que o app já conhece.
                    if let Ok(servicos) = crate::cloud::servicos(&endereco) {
                        avisar(Novidade::Servicos(servicos));
                    }
                });
            }
            Pedido::Entrar(servico, desistiu) => {
                let (endereco, avisar, eu) = (self.endereco.clone(), self.avisar.clone(), self.eu.clone());
                std::thread::spawn(move || entrar(&endereco, servico, &desistiu, &*avisar, &eu));
            }
            Pedido::Chave { chave, nome } => match vault::guardar(&self.cofre, &chave) {
                Ok(()) => {
                    self.avisar(Novidade::Entrou(nome));
                    self.ligar(&chave);
                }
                Err(e) => self.avisar(Novidade::NaoEntrou(e)),
            },
            Pedido::Sair => {
                if let Some(nuvem) = self.nuvem.take() {
                    // Em outra linha, porque sair não pode depender da internet.
                    std::thread::spawn(move || nuvem.cancelar_chave());
                }
                self.desligar("");
            }
            Pedido::Foto(servico) => {
                let conta = match &self.nuvem {
                    Some(nuvem) => nuvem.escolher_foto(&servico).map_err(|f| f.to_string()),
                    None => Err(t!("A nuvem não está disponível agora.").into()),
                };
                self.avisar(Novidade::Foto(conta));
            }
            Pedido::Nome(nome) => {
                let conta = match &self.nuvem {
                    Some(nuvem) => nuvem.escolher_nome(&nome).map_err(|f| f.to_string()),
                    None => Err(t!("A nuvem não está disponível agora.").into()),
                };
                self.avisar(Novidade::Nome(conta));
            }
            Pedido::Sincronizar => {
                self.pausa = None;
                self.enviados.clear();
                let agora = Instant::now();
                for espera in self.fila.values_mut() {
                    espera.desde = agora;
                }
                if let Err(f) = self.atualizar(true) {
                    self.tropecar(f);
                }
            }
            Pedido::Apagar(copia) => {
                let Some(nuvem) = self.nuvem.clone() else {
                    return self.avisar(Novidade::Apagada(Err(t!("A nuvem não está disponível agora.").into())));
                };
                let feito = apagar(&nuvem, &copia).and_then(|()| self.atualizar(false));
                self.avisar(Novidade::Apagada(match feito {
                    Ok(()) => Ok(t!("Backup apagado da nuvem.").into()),
                    Err(f) => Err(f.to_string()),
                }));
            }
            Pedido::ApagarVarias(copias) => {
                let Some(nuvem) = self.nuvem.clone() else {
                    return self.avisar(Novidade::Apagada(Err(t!("A nuvem não está disponível agora.").into())));
                };
                let feito = copias.iter().try_for_each(|c| apagar(&nuvem, c));
                // Mesmo se parou no meio, a lista e o espaço usado mudaram.
                let em_dia = self.atualizar(false);
                self.avisar(Novidade::Apagada(match feito.and(em_dia) {
                    Ok(()) => Ok(t!("Espaço liberado na nuvem.").into()),
                    Err(f) => Err(f.to_string()),
                }));
            }
            Pedido::BaixarVarias { copias, destino } => {
                let Some(nuvem) = self.nuvem.clone() else {
                    let texto = t!("A nuvem não está disponível agora.").to_string();
                    return self.avisar(Novidade::BaixadasVarias(vec![texto]));
                };
                let avisar = self.avisar.clone();
                std::thread::spawn(move || {
                    let mut falhas = Vec::new();
                    for (i, copia) in copias.iter().enumerate() {
                        avisar(Novidade::Baixando(i, copias.len(), copia.jogo.clone()));
                        let alvo = backups::Alvo { nome: &copia.jogo, steam: None, pasta: None, perfil: "", ignorados: &[] };
                        if let Err(e) = baixar(&nuvem, copia, &destino, &alvo) {
                            falhas.push(format!("{}: {e}", copia.jogo));
                        }
                    }
                    avisar(Novidade::BaixadasVarias(falhas));
                });
            }
            Pedido::Enviar { jogo, arquivo, ja } => self.enfileirar(jogo, arquivo, ja),
            Pedido::Baixar { chave, jogo, steam, copia, destino } => {
                let Some(nuvem) = self.nuvem.clone() else {
                    let (copias, texto) = (backups::listar(&destino, &jogo), t!("A nuvem não está disponível agora."));
                    return self.avisar(Novidade::Baixada { chave, copias, texto: Err(texto.into()) });
                };
                let avisar = self.avisar.clone();
                // Em outra linha, para um envio grande não atrasar quem quer o save agora.
                std::thread::spawn(move || {
                    let alvo = backups::Alvo { nome: &jogo, steam, pasta: None, perfil: "", ignorados: &[] };
                    let texto = baixar(&nuvem, &copia, &destino, &alvo)
                        .map(|()| t!("Backup baixado. Clique em Restaurar para usar no jogo.").to_string());
                    avisar(Novidade::Baixada { chave, copias: backups::listar(&destino, &jogo), texto });
                });
            }
        }
    }

    fn ligar(&mut self, chave: &str) {
        match Nuvem::nova(&self.endereco, chave) {
            Ok(n) => {
                self.nuvem = Some(n);
                self.la = None;
                self.pausa = None;
            }
            Err(f) => self.avisar(Novidade::Problema(f.to_string())),
        }
    }

    fn desligar(&mut self, motivo: &str) {
        self.nuvem = None;
        self.la = None;
        self.fila.clear();
        self.enviados.clear();
        if let Err(e) = vault::apagar(&self.cofre) {
            self.avisar(Novidade::Problema(e));
        }
        self.avisar(Novidade::Desligou(motivo.to_string()));
    }

    fn enfileirar(&mut self, jogo: String, arquivo: PathBuf, ja: bool) {
        if self.nuvem.is_none() || self.ja_subiu(&jogo, &arquivo) {
            return;
        }
        let agora = Instant::now();
        let livre = self.enviados.get(&jogo).map_or(agora, |q| (*q + ENTRE_ENVIOS).max(agora));
        let desde = if ja { agora } else { livre };
        let desde = self.fila.get(&jogo).map_or(desde, |e| e.desde.min(desde));
        self.fila.insert(jogo, Espera { arquivo, desde });
    }

    fn ja_subiu(&self, jogo: &str, arquivo: &Path) -> bool {
        let nome = arquivo.file_name().unwrap_or_default().to_string_lossy();
        self.la.iter().flatten().any(|c| c.jogo == jogo && mesma_copia(&c.nome, &nome))
    }

    fn atualizar(&mut self, primeira: bool) -> Result<(), Falha> {
        let Some(nuvem) = &self.nuvem else { return Ok(()) };
        let (copias, conta) = (nuvem.listar()?, nuvem.conta()?);
        self.limite = conta.limite_arquivo;
        self.la = Some(copias.clone());
        self.avisar(Novidade::EmDia { copias, conta, primeira });
        Ok(())
    }

    fn entregar(&mut self) -> Result<(), Falha> {
        let agora = Instant::now();
        if self.nuvem.is_none() || self.pausa.is_some_and(|p| p > agora) {
            return Ok(());
        }
        self.pausa = None;
        if self.la.is_none() {
            self.atualizar(true)?;
        }
        let prontos: Vec<String> =
            self.fila.iter().filter(|(_, e)| e.desde <= agora).map(|(jogo, _)| jogo.clone()).collect();
        let mut subiu = false;
        for jogo in prontos {
            let Some(arquivo) = self.fila.get(&jogo).map(|e| e.arquivo.clone()) else { continue };
            let feito = self.enviar(&jogo, &arquivo);
            if let Err(f @ (Falha::SemRede(_) | Falha::Desligado(_))) = feito {
                return Err(f);
            }
            self.fila.remove(&jogo);
            match feito {
                Ok(true) => {
                    subiu = true;
                    self.enviados.insert(jogo, Instant::now());
                }
                Ok(false) => {}
                Err(f @ Falha::SemEspaco(_)) => {
                    self.fila.clear();
                    return Err(f);
                }
                Err(f) => self.avisar(Novidade::Problema(t!("{0} não subiu para a nuvem. {1}", jogo, f))),
            }
        }
        if subiu { self.atualizar(false) } else { Ok(()) }
    }

    /// `false` se não havia o que mandar.
    fn enviar(&mut self, jogo: &str, arquivo: &Path) -> Result<bool, Falha> {
        // A cópia pode ter dado lugar a outra enquanto esperava; a nova entra na fila sozinha.
        let Ok(dados) = arquivo.metadata() else { return Ok(false) };
        if self.ja_subiu(jogo, arquivo) {
            return Ok(false);
        }
        if dados.len() > self.limite {
            let limite = self.limite >> 20;
            return Err(Falha::Outra(aviso(
                "app",
                t!("O backup passa do limite de {0} MB e ficou só neste computador.", limite),
            )));
        }
        let Some(nuvem) = &self.nuvem else { return Ok(false) };
        self.avisar(Novidade::Subindo(Some(jogo.to_string())));
        let nova = nuvem.enviar(jogo, arquivo);
        self.avisar(Novidade::Subindo(None));
        let nova = nova?;
        self.la.get_or_insert_default().push(nova);
        Ok(true)
    }

    fn tropecar(&mut self, falha: Falha) {
        let texto = falha.to_string();
        match falha {
            Falha::Desligado(_) => self.desligar(&texto),
            Falha::SemRede(_) => {
                self.pausa = Some(Instant::now() + PAUSA);
                self.avisar(Novidade::Problema(t!(
                    "{0} Os backups continuam neste computador, e tento de novo.",
                    texto
                )));
            }
            Falha::SemEspaco(_) | Falha::Outra(_) => {
                if self.la.is_none() {
                    self.pausa = Some(Instant::now() + PAUSA);
                }
                self.avisar(Novidade::Problema(texto));
            }
        }
    }
}

fn baixar(nuvem: &Nuvem, copia: &CopiaNaNuvem, destino: &Path, alvo: &backups::Alvo) -> Result<(), String> {
    crate::config::nuvem_aberta(destino)?;
    let pasta = backups::pasta_do_jogo(destino, alvo.nome);
    std::fs::create_dir_all(&pasta).map_err(|e| t!("Não consegui criar {0}: {1}", pasta.display(), e))?;
    // O nome que veio da nuvem não vira caminho: só a data dele é aproveitada.
    let chegada = pasta.join("_da-nuvem.tmp");
    let feito = nuvem
        .baixar(copia, &chegada)
        .map_err(|f| f.to_string())
        .and_then(|()| backups::receber(destino, alvo, &chegada, &copia.nome).map(drop));
    let _ = std::fs::remove_file(&chegada);
    feito
}

/// Mostra o código, espera a pessoa confirmar no navegador e entrega a chave ao carteiro.
fn entrar(endereco: &str, servico: &str, desistiu: &AtomicBool, avisar: &dyn Fn(Novidade), eu: &Sender<Pedido>) {
    let feito = (|| {
        let entrada = Entrada::pedir(endereco, &t!("{0} com {1}", crate::NOME, sistema()))?;
        let fim = Instant::now() + Duration::from_secs(entrada.expira_em.min(3600));
        avisar(Novidade::Codigo {
            mostrar: entrada.mostrar.clone(),
            endereco: pagina_de_entrada(&entrada.endereco, servico),
        });
        while Instant::now() < fim {
            std::thread::sleep(Duration::from_secs(entrada.intervalo.clamp(1, 30)));
            if desistiu.load(Ordering::Relaxed) {
                return Ok(None);
            }
            match entrada.chave(endereco) {
                // Uma queda rápida da internet não cancela a entrada.
                Ok(None) | Err(Falha::SemRede(_)) => {}
                Ok(Some(nova)) => return Ok(Some(nova)),
                Err(f) => return Err(f),
            }
        }
        Err(Falha::Outra(aviso("app", t!("O código expirou. Entre de novo."))))
    })();
    match feito {
        Ok(Some(nova)) => {
            let _ = eu.send(Pedido::Chave { chave: nova.chave, nome: nova.nome });
        }
        Ok(None) => {}
        Err(f) if desistiu.load(Ordering::Relaxed) => drop(f),
        Err(f) => avisar(Novidade::NaoEntrou(f.to_string())),
    }
}

/// A página abre no idioma do app e já vai para o serviço escolhido. Se a nuvem não souber, ela mostra todos.
fn pagina_de_entrada(endereco: &str, servico: &str) -> String {
    let junta = if endereco.contains('?') { '&' } else { '?' };
    format!("{endereco}{junta}lingua={}&servico={servico}", translations::atual().codigo())
}

fn sistema() -> &'static str {
    match std::env::consts::OS {
        "macos" => "Mac",
        "windows" => "Windows",
        _ => "Linux",
    }
}
