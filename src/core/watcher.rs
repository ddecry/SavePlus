//! Salvamento automático: percebe o jogo aberto, guarda o save de tempos em tempos e de novo quando ele fecha.
//!
//! De poucos em poucos segundos só se pergunta ao sistema quais programas estão abertos. O disco só é lido enquanto
//! um jogo está aberto, e o save só é copiado se mudou e se já parou de mudar.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::NaiveDateTime;

use crate::database::Base;
use crate::library::{Jogo, achar_saves, chave_do_jogo};
use crate::paths::{Ambiente, depois_de};
use crate::backups::{self, Copia, Guardado, Origem, Retrato};
use crate::emulators::{self, Emulador};
use crate::processes;
use crate::t;

/// Tempo entre uma olhada e outra.
pub const PASSO: Duration = Duration::from_secs(5);
/// Depois que o jogo fecha, quanto esperar o save parar de mudar, como quando a nuvem da Steam ainda sincroniza.
const LIMITE_AO_FECHAR: Duration = Duration::from_secs(120);

/// De quanto em quanto tempo o tempo de jogo é gravado, para uma queda de energia não perder a partida toda.
const CONTAR_A_CADA: Duration = Duration::from_secs(60);

/// De quanto em quanto tempo ver se um jogo fora da lista já criou o primeiro save.
const PASSO_FORA: Duration = Duration::from_secs(30);

/// O que o vigia precisa saber da biblioteca e dos ajustes.
#[derive(Clone)]
pub struct Cena {
    pub jogos: Arc<Vec<Jogo>>,
    pub base: Arc<Base>,
    pub amb: Ambiente,
    pub destino: PathBuf,
    pub intervalo: Duration,
    /// Quantas cópias automáticas ficam por jogo.
    pub manter: usize,
}

#[derive(Debug, PartialEq)]
pub enum Evento {
    Abriu(String),
    /// O programa do jogo que acabou de abrir, para o app saber onde ele está instalado.
    Programa(String, PathBuf),
    /// O save está em dia. `nova` diz se foi criada uma cópia.
    Guardado {
        chave: String,
        copias: Vec<Copia>,
        nova: bool,
        ao_fechar: bool,
    },
    Falhou(String, String),
    /// O save parece corrompido. A cópia dele ficou separada, e as boas continuam.
    Suspeito {
        chave: String,
        copias: Vec<Copia>,
    },
    /// Segundos com o jogo aberto, desde a última vez que este evento saiu.
    Jogou(String, u64),
    /// O sistema não deixou ler a pasta do save.
    SemPermissao {
        chave: String,
        nome: String,
        pasta: PathBuf,
    },
    /// O save é grande demais para copiar sem a pessoa concordar.
    Grande(String, u64),
    /// O jogo fechou e não havia save nenhum para guardar.
    SemSave(String),
    Fechou(String),
    /// Abriu um jogo conhecido que não está na lista, como um recém-instalado.
    ForaDaLista,
}

struct Aberto {
    /// Momento da próxima conferida do save.
    proxima: Instant,
    /// Como o save estava na última cópia.
    guardado: Option<Retrato>,
    /// Como o save estava na olhada anterior. Só se copia quando ele fica igual por duas seguidas.
    anterior: Option<Retrato>,
    /// Quando o jogo sumiu da lista de programas.
    fechou: Option<Instant>,
    ultimo_erro: Option<String>,
    /// Já avisou que o save é grande demais.
    avisou_grande: bool,
    /// Última olhada que viu o jogo aberto e o tempo ainda não contado em um evento.
    visto: Instant,
    jogado: Duration,
}

#[derive(Default)]
pub struct Vigia {
    abertos: HashMap<String, Aberto>,
    /// Que jogo é cada programa já visto, para não procurar de novo a cada olhada.
    conhecidos: HashMap<PathBuf, Vec<String>>,
    avisados: HashSet<PathBuf>,
    /// Jogos conhecidos que estão abertos e ainda não têm save, então não estão na lista.
    fora: HashMap<PathBuf, Fora>,
    /// Fecharam antes de entrar na lista. Ganham a cópia de fechamento assim que entrarem.
    pendentes: HashMap<String, Instant>,
    emuladores: HashMap<PathBuf, Sessao>,
}

/// Um emulador aberto. Ele não conta que jogo está rodando, então vale o último que gravou o save.
struct Sessao {
    emulador: &'static Emulador,
    desde: NaiveDateTime,
    proxima: Instant,
    jogando: Option<String>,
    /// Jogos que gravaram o primeiro save agora, já avisados.
    novos: HashSet<String>,
}

struct Fora {
    jogo: Jogo,
    proxima: Instant,
}

enum Dono {
    DaLista(Vec<String>),
    ForaDaLista(Box<Jogo>),
    Emulador(&'static Emulador),
    Nenhum,
}

fn dono(programa: &Path, cena: &Cena) -> Dono {
    // O que a pessoa ligou vale mais que tudo. Um emulador pode estar ligado a vários jogos.
    let mesmo = |p: &PathBuf| depois_de(programa, p).is_some_and(|r| r.is_empty());
    let ligados: Vec<String> =
        cena.jogos.iter().filter(|j| j.programas.iter().any(mesmo)).map(|j| j.chave.clone()).collect();
    if !ligados.is_empty() {
        return Dono::DaLista(ligados);
    }
    // Com os jogos separados, o que conta é qual deles gravou. Sem isso, o emulador é tratado como um jogo.
    if let Some(e) = emulators::do_programa(programa)
        && (cena.jogos.iter().any(|j| j.emulador == Some(e.nome)) || !cena.jogos.iter().any(|j| j.chave == e.chave()))
    {
        return Dono::Emulador(e);
    }
    if processes::do_sistema(programa) || processes::ajudante(programa) {
        return Dono::Nenhum;
    }
    // Só uma loja garante que um programa com nome de navegador é um jogo.
    let comum = processes::programa_comum(programa);
    // A pasta de instalação é a resposta mais segura. A mais funda ganha, se uma estiver dentro da outra.
    let instalado = cena
        .jogos
        .iter()
        .filter(|j| !comum || matches!(j.loja, Some("Steam" | "Epic" | "GOG")))
        .filter_map(|j| Some((j, j.pasta.as_ref()?)))
        .filter(|(_, p)| !cena.amb.ampla_demais(p) && depois_de(programa, p).is_some_and(|r| !r.is_empty()))
        .max_by_key(|(_, p)| p.components().count());
    if let Some((jogo, _)) = instalado {
        return Dono::DaLista(vec![jogo.chave.clone()]);
    }
    if comum {
        return Dono::Nenhum;
    }
    // Um jogo que a pessoa adicionou com o mesmo nome do programa.
    let nome = chave_do_jogo(&processes::nome(programa));
    if cena.jogos.iter().any(|j| j.chave == nome) {
        return Dono::DaLista(vec![nome]);
    }
    // Sem isso, vale o nome das pastas em volta do programa.
    let conhecido = programa.ancestors().skip(1).filter_map(|p| p.file_name()).find_map(|nome| {
        let nome = nome.to_string_lossy();
        cena.base.por_pasta(nome.strip_suffix(".app").unwrap_or(&nome))
    });
    match conhecido.map(|e| (cena.base.chave_do_jogo(&e.nome), e)) {
        Some((chave, _)) if cena.jogos.iter().any(|j| j.chave == chave) => Dono::DaLista(vec![chave]),
        Some((chave, e)) if !e.caminhos.is_empty() => Dono::ForaDaLista(Box::new(Jogo {
            chave,
            nome: e.nome.to_string(),
            modelos: e.caminhos.clone(),
            ..Default::default()
        })),
        _ => Dono::Nenhum,
    }
}

/// O jogo está aberto agora, mesmo com o salvamento automático desligado.
pub fn esta_aberto(chave: &str, programas: &[PathBuf], cena: &Cena) -> bool {
    programas.iter().any(|p| matches!(dono(p, cena), Dono::DaLista(chaves) if chaves.iter().any(|c| c == chave)))
}

impl Vigia {
    /// A lista de jogos ou os ajustes mudaram.
    pub fn cena_nova(&mut self) {
        self.conhecidos.clear();
    }

    pub fn tem_jogo(&self) -> bool {
        !self.abertos.is_empty()
    }

    /// Uma olhada. Recebe os programas abertos e devolve o que aconteceu.
    pub fn olhar(&mut self, agora: Instant, programas: &[PathBuf], cena: &Cena) -> Vec<Evento> {
        let mut eventos = Vec::new();
        self.conhecidos.retain(|p, _| programas.contains(p));
        let mut vivos = HashSet::new();
        let mut de_quem: HashMap<String, &PathBuf> = HashMap::new();
        for programa in programas {
            if !self.conhecidos.contains_key(programa) {
                let chaves = match dono(programa, cena) {
                    Dono::DaLista(chaves) => {
                        self.fora.remove(programa);
                        chaves
                    }
                    Dono::ForaDaLista(jogo) => {
                        self.fora.entry(programa.clone()).or_insert(Fora { jogo: *jogo, proxima: agora + PASSO_FORA });
                        if self.avisados.insert(programa.clone()) && !eventos.contains(&Evento::ForaDaLista) {
                            eventos.push(Evento::ForaDaLista);
                        }
                        Vec::new()
                    }
                    Dono::Emulador(emulador) => {
                        self.emuladores.entry(programa.clone()).or_insert_with(|| {
                            eventos.push(Evento::Programa(emulador.chave(), programa.clone()));
                            Sessao {
                                emulador,
                                desde: chrono::Local::now().naive_local(),
                                proxima: agora + PASSO_FORA,
                                jogando: None,
                                novos: HashSet::new(),
                            }
                        });
                        Vec::new()
                    }
                    Dono::Nenhum => Vec::new(),
                };
                self.conhecidos.insert(programa.clone(), chaves);
            }
            for chave in &self.conhecidos[programa] {
                vivos.insert(chave.clone());
                de_quem.entry(chave.clone()).or_insert(programa);
            }
        }

        self.olhar_os_de_fora(agora, programas, cena, &mut eventos);
        self.olhar_emuladores(agora, programas, cena, &mut vivos, &mut eventos);
        self.pendentes.retain(|chave, desde| {
            if !cena.jogos.iter().any(|j| j.chave == *chave) {
                return agora.duration_since(*desde) < LIMITE_AO_FECHAR;
            }
            if !vivos.contains(chave) {
                self.abertos
                    .entry(chave.clone())
                    .or_insert(Aberto { fechou: Some(agora), ..Aberto::novo(agora, agora) });
            }
            false
        });

        for chave in &vivos {
            let aberto = self.abertos.entry(chave.clone()).or_insert_with(|| {
                eventos.push(Evento::Abriu(chave.clone()));
                eventos.extend(de_quem.get(chave).map(|p| Evento::Programa(chave.clone(), p.to_path_buf())));
                Aberto::novo(agora + cena.intervalo, agora)
            });
            // Vale também para o jogo que fecha e abre de novo, como ao sair do iniciador dele.
            aberto.fechou = None;
            // O teto evita contar como jogo o tempo em que o computador dormiu.
            aberto.jogado += agora.duration_since(aberto.visto).min(PASSO * 3);
            aberto.visto = agora;
            if aberto.jogado >= CONTAR_A_CADA {
                eventos.extend(aberto.contar(chave));
            }
            // Se a pessoa diminuiu o intervalo, a próxima vez chega mais cedo.
            aberto.proxima = aberto.proxima.min(agora + cena.intervalo);
        }

        self.abertos.retain(|chave, aberto| {
            let Some(jogo) = cena.jogos.iter().find(|j| j.chave == *chave) else {
                // Tirado da lista com o jogo aberto.
                eventos.push(Evento::Fechou(chave.clone()));
                return false;
            };
            if !vivos.contains(chave) && aberto.fechou.is_none() {
                // Espera a próxima olhada, para ter certeza de que fechou e o save já foi gravado.
                aberto.fechou = Some(agora);
                aberto.anterior = None;
                eventos.extend(aberto.contar(chave));
                return true;
            }
            if aberto.fechou.is_none() && agora < aberto.proxima {
                return true;
            }
            if jogo.pausado || jogo.dispensa() {
                aberto.proxima = agora + cena.intervalo;
                if aberto.fechou.is_some() {
                    eventos.push(Evento::Fechou(chave.clone()));
                }
                return aberto.fechou.is_none();
            }
            let terminou = aberto.guardar(agora, jogo, cena, &mut eventos);
            if terminou {
                eventos.push(Evento::Fechou(chave.clone()));
            }
            !terminou
        });
        eventos
    }
}

impl Vigia {
    /// Um jogo recém-instalado só entra na lista quando tem save, e o primeiro pode surgir com ele já aberto.
    fn olhar_os_de_fora(&mut self, agora: Instant, programas: &[PathBuf], cena: &Cena, eventos: &mut Vec<Evento>) {
        self.fora.retain(|programa, fora| {
            let fechou = !programas.contains(programa);
            if !fechou && agora < fora.proxima {
                return true;
            }
            fora.proxima = agora + PASSO_FORA;
            let jogo = &fora.jogo;
            if !achar_saves(&cena.amb, &jogo.modelos, None).is_empty() {
                if fechou {
                    self.pendentes.insert(jogo.chave.clone(), agora);
                }
                if !eventos.contains(&Evento::ForaDaLista) {
                    eventos.push(Evento::ForaDaLista);
                }
                return false;
            }
            if fechou && let Some(pasta) = jogo.sem_permissao(&cena.amb) {
                eventos.push(Evento::SemPermissao { chave: jogo.chave.clone(), nome: jogo.nome.clone(), pasta });
            }
            !fechou
        });
    }
}

impl Vigia {
    fn olhar_emuladores(
        &mut self,
        agora: Instant,
        programas: &[PathBuf],
        cena: &Cena,
        vivos: &mut HashSet<String>,
        eventos: &mut Vec<Evento>,
    ) {
        self.emuladores.retain(|programa, sessao| {
            let fechou = !programas.contains(programa);
            if fechou || agora >= sessao.proxima {
                sessao.proxima = agora + PASSO_FORA;
                let meus = cena.jogos.iter().filter(|j| j.emulador == Some(sessao.emulador.nome));
                let mexidos = meus.filter_map(|j| Some((backups::medir_com(&j.saves, &j.ignorados).1?, &j.chave)));
                if let Some((_, chave)) = mexidos.filter(|(quando, _)| *quando > sessao.desde).max() {
                    sessao.jogando = Some(chave.clone());
                }
                let achados = sessao.emulador.jogos(&cena.base, &cena.amb, programa.parent());
                for jogo in achados.iter().filter(|j| !j.vazio) {
                    let chave = cena.base.chave_do_jogo(&jogo.nome);
                    if !cena.jogos.iter().any(|j| j.chave == chave) && sessao.novos.insert(chave.clone()) {
                        if fechou {
                            self.pendentes.insert(chave, agora);
                        }
                        if !eventos.contains(&Evento::ForaDaLista) {
                            eventos.push(Evento::ForaDaLista);
                        }
                    }
                }
            }
            if let Some(chave) = &sessao.jogando {
                if fechou {
                    // Se a última gravação foi agora, ele ainda não estava entre os abertos.
                    self.pendentes.insert(chave.clone(), agora);
                } else {
                    vivos.insert(chave.clone());
                }
            }
            !fechou
        });
    }
}

impl Evento {
    /// Uma linha para o registro local.
    pub fn resumo(&self, cena: &Cena) -> String {
        let saves = |chave: &String| match cena.jogos.iter().find(|j| j.chave == *chave) {
            Some(j) => {
                format!("saves: {:?}, sem permissão: {:?}", j.saves_de_agora(&cena.amb), j.sem_permissao(&cena.amb))
            }
            None => "fora da lista".into(),
        };
        match self {
            Self::Abriu(c) => format!("{c}: abriu, {}, destino: {:?}", saves(c), cena.destino),
            Self::Programa(c, p) => format!("{c}: é o programa {p:?}"),
            Self::Guardado { chave, nova, ao_fechar, .. } => {
                format!("{chave}: guardado, cópia nova: {nova}, ao fechar: {ao_fechar}")
            }
            Self::Suspeito { chave, .. } => format!("{chave}: o save parece corrompido, {}", saves(chave)),
            Self::Falhou(c, texto) => format!("{c}: falhou, {texto}, {}", saves(c)),
            Self::Jogou(c, segundos) => format!("{c}: mais {segundos} s de jogo"),
            Self::SemPermissao { chave, pasta, .. } => format!("{chave}: sem permissão para ler {pasta:?}"),
            Self::Grande(c, tamanho) => format!("{c}: save de {tamanho} bytes, esperando a pessoa concordar"),
            Self::SemSave(c) => format!("{c}: fechou sem save, {}", saves(c)),
            Self::Fechou(c) => format!("{c}: fechou"),
            Self::ForaDaLista => "jogo conhecido fora da lista, procurando de novo".into(),
        }
    }
}

impl Aberto {
    fn novo(proxima: Instant, agora: Instant) -> Self {
        Self {
            proxima,
            guardado: None,
            anterior: None,
            fechou: None,
            ultimo_erro: None,
            avisou_grande: false,
            visto: agora,
            jogado: Duration::ZERO,
        }
    }

    fn contar(&mut self, chave: &str) -> Option<Evento> {
        let segundos = std::mem::take(&mut self.jogado).as_secs();
        (segundos > 0).then(|| Evento::Jogou(chave.into(), segundos))
    }

    /// Tenta guardar. Devolve se o jogo já fechou e não falta mais nada.
    fn guardar(&mut self, agora: Instant, jogo: &Jogo, cena: &Cena, eventos: &mut Vec<Evento>) -> bool {
        let ao_fechar = self.fechou.is_some();
        let desistir = self.fechou.is_some_and(|f| agora.duration_since(f) >= LIMITE_AO_FECHAR);
        let saves = jogo.saves_de_agora(&cena.amb);
        let atual = backups::retratar_com(&saves, &jogo.ignorados);
        let tem_reg = jogo.tem_registro_aqui || crate::windows_registry::existe(&crate::windows_registry::chaves_do_jogo(&jogo.nome));
        if atual.iter().all(|f| f.tamanho == 0) && !tem_reg {
            // Ainda sem save, ou com ele zerado no meio de uma gravação. As cópias boas ficam como estão.
            self.proxima = agora + cena.intervalo;
            let acabou = ao_fechar && (atual.is_empty() || desistir);
            if let Some(pasta) = jogo.sem_permissao(&cena.amb).filter(|_| atual.is_empty()) {
                // Avisa uma vez, já com o jogo aberto, para dar tempo de liberar.
                let erro = pasta.display().to_string();
                if self.ultimo_erro.as_ref() != Some(&erro) {
                    let (chave, nome) = (jogo.chave.clone(), jogo.nome.clone());
                    eventos.push(Evento::SemPermissao { chave, nome, pasta });
                    self.ultimo_erro = Some(erro);
                }
            } else if acabou {
                eventos.push(Evento::SemSave(jogo.chave.clone()));
            }
            return acabou;
        }
        let tamanho = atual.iter().map(|f| f.tamanho).sum();
        if tamanho > backups::PEDE_LICENCA && !jogo.aceita_grande {
            if !std::mem::replace(&mut self.avisou_grande, true) {
                eventos.push(Evento::Grande(jogo.chave.clone(), tamanho));
            }
            self.proxima = agora + cena.intervalo;
            return ao_fechar;
        }
        if !ao_fechar && self.guardado.as_ref() == Some(&atual) {
            self.proxima = agora + cena.intervalo;
            return false;
        }
        if self.anterior.as_ref() != Some(&atual) && !desistir {
            self.anterior = Some(atual);
            return false;
        }
        let origem = if ao_fechar { Origem::AoFechar } else { Origem::Automatica };
        match backups::guardar(&cena.destino, &jogo.alvo(), &saves, &cena.amb, origem) {
            Ok(Guardado::Mudando) if !desistir => {
                self.anterior = None;
                return false;
            }
            Ok(Guardado::Mudando) => {
                eventos.push(Evento::Falhou(
                    jogo.chave.clone(),
                    t!("O save de {0} não parou de mudar, então não fiz o backup final.", jogo.nome),
                ));
            }
            Ok(Guardado::Suspeito(_)) => {
                backups::aparar_com(&cena.destino, &jogo.nome, &jogo.perfil, cena.manter, &jogo.fixadas);
                self.guardado = Some(atual);
                self.ultimo_erro = None;
                let copias = backups::listar(&cena.destino, &jogo.nome);
                eventos.push(Evento::Suspeito { chave: jogo.chave.clone(), copias });
            }
            Ok(feito) => {
                backups::aparar_com(&cena.destino, &jogo.nome, &jogo.perfil, cena.manter, &jogo.fixadas);
                self.guardado = Some(atual);
                self.ultimo_erro = None;
                eventos.push(Evento::Guardado {
                    chave: jogo.chave.clone(),
                    copias: backups::listar(&cena.destino, &jogo.nome),
                    nova: matches!(feito, Guardado::Novo(_)),
                    ao_fechar,
                });
            }
            Err(e) => {
                // Um arquivo preso pelo jogo costuma ser solto logo depois que ele fecha.
                if ao_fechar && !desistir {
                    return false;
                }
                if self.ultimo_erro.as_ref() != Some(&e) {
                    eventos.push(Evento::Falhou(jogo.chave.clone(), format!("{}: {e}", jogo.nome)));
                    self.ultimo_erro = Some(e);
                }
            }
        }
        self.proxima = agora + cena.intervalo;
        ao_fechar
    }
}
