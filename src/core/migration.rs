//! Traz para este computador os saves que estão na conta ou na pasta das cópias, cada um para a pasta do jogo daqui.
//!
//! Vai em três passos: ver o que há para trazer, preparar (baixar e decidir para onde vai) e só então, com o sim
//! da pessoa, escrever nos jogos.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use chrono::NaiveDateTime;

use crate::database::Base;
use crate::library::Jogo;
use crate::paths::Ambiente;
use crate::uploads::mesma_copia;
use crate::backups::{self, Copia, Plano};
use crate::cloud::CopiaNaNuvem;

#[derive(Debug, Clone, PartialEq)]
pub enum Fonte {
    /// Já está na pasta das cópias, que pode ser do Google Drive.
    Aqui(PathBuf),
    Nuvem(CopiaNaNuvem),
}

/// Um save que dá para trazer.
#[derive(Debug, Clone, PartialEq)]
pub struct Achado {
    pub chave: String,
    pub nome: String,
    pub quando: NaiveDateTime,
    pub tamanho: u64,
    pub fonte: Fonte,
}

/// O save mais novo de cada jogo, quando este computador ainda não o tem no lugar. Em `esperando` ficam os jogos
/// em que a pessoa ainda não escolheu entre o save daqui e o da nuvem, então só o da nuvem é oferecido.
pub fn achados(
    base: &Base,
    jogos: &[Jogo],
    nuvem: &[CopiaNaNuvem],
    esperando: &BTreeSet<String>,
    fora: impl Fn(&str) -> bool,
) -> Vec<Achado> {
    let mut novos: BTreeMap<String, Achado> = BTreeMap::new();
    let mut juntar = |a: Achado| {
        // Com a mesma data, vale a que já está aqui, que não precisa ser baixada.
        if !fora(&a.chave) && novos.get(&a.chave).is_none_or(|b| a.quando > b.quando) {
            novos.insert(a.chave.clone(), a);
        }
    };
    for jogo in jogos.iter().filter(|j| !esperando.contains(&j.chave)) {
        if let Some(c) = jogo.todas_as_copias().filter(|c| c.origem.boa()).max_by_key(|c| c.quando) {
            juntar(Achado {
                chave: jogo.chave.clone(),
                nome: jogo.nome.clone(),
                quando: c.quando,
                tamanho: c.tamanho,
                fonte: Fonte::Aqui(c.arquivo.clone()),
            });
        }
    }
    for c in nuvem {
        if let Some(quando) = backups::data_do_nome(&c.nome) {
            juntar(Achado {
                chave: base.chave_do_jogo(&c.jogo),
                nome: c.jogo.clone(),
                quando,
                tamanho: c.tamanho,
                fonte: Fonte::Nuvem(c.clone()),
            });
        }
    }
    novos.retain(|chave, a| {
        let Some(jogo) = jogos.iter().find(|j| j.chave == *chave) else { return true };
        // Nada a fazer quando este computador já salvou ou restaurou esse mesmo save, ou um mais novo.
        esperando.contains(chave) || jogo.saves.is_empty() || jogo.conferido.is_none_or(|c| c < a.quando)
    });
    novos.into_values().collect()
}

/// Por que a pessoa precisa olhar este save antes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cuidado {
    /// Não há certeza da pasta.
    SemPasta,
    /// Já existe um save aqui. Ele ganha uma cópia antes da troca.
    JaTemSave,
    /// Veio de outro sistema, e nem todo jogo aceita.
    OutroSistema(&'static str),
    /// Traz programas, o que um save quase nunca precisa.
    Programas,
}

#[derive(Debug, Clone)]
pub struct Preparado {
    pub chave: String,
    pub nome: String,
    pub quando: NaiveDateTime,
    pub plano: Result<Plano, String>,
    pub cuidado: Option<Cuidado>,
    /// Vai ser posto no jogo.
    pub marcado: bool,
}

impl Preparado {
    /// Dá para pôr no jogo: todas as pastas são conhecidas.
    pub fn pronto(&self) -> bool {
        self.plano.as_ref().is_ok_and(Plano::pronto)
    }

    /// A pessoa mostrou a pasta de um dos passos. Com todas escolhidas, o save já fica marcado.
    pub fn escolher(&mut self, passo: usize, pasta: PathBuf) {
        if let Ok(plano) = &mut self.plano
            && let Some(p) = plano.passos.get_mut(passo)
        {
            p.pasta = Some(pasta);
            self.marcado = plano.pronto();
        }
    }
}

/// Decide para onde vai um save já baixado. Só marca sozinho o que não deixa dúvida nem troca nada.
pub fn preparar(jogo: &Jogo, amb: &Ambiente, copia: &Copia) -> Preparado {
    let plano = backups::planejar(&copia.arquivo, amb, jogo.pasta.as_deref(), &jogo.saves, |p| jogo.aceita(amb, p));
    let cuidado = plano.as_ref().ok().and_then(|p| cuidado(jogo, p));
    Preparado {
        chave: jogo.chave.clone(),
        nome: jogo.titulo().to_string(),
        quando: copia.quando,
        marcado: plano.is_ok() && cuidado.is_none(),
        plano,
        cuidado,
    }
}

fn cuidado(jogo: &Jogo, plano: &Plano) -> Option<Cuidado> {
    let troca = |passo: &backups::Passo| {
        passo.pasta.as_ref().is_some_and(|pasta| passo.arquivos.iter().any(|a| pasta.join(a).exists()))
    };
    if !plano.executaveis.is_empty() {
        Some(Cuidado::Programas)
    } else if let Some(sistema) = plano.outro_sistema {
        Some(Cuidado::OutroSistema(sistema))
    } else if !plano.pronto() {
        Some(Cuidado::SemPasta)
    } else if !jogo.saves.is_empty() || plano.passos.iter().any(troca) {
        Some(Cuidado::JaTemSave)
    } else {
        None
    }
}

/// Jogos da nuvem que não têm nenhuma cópia em comum com este computador. Mandar o save daqui sem perguntar poderia,
/// com o tempo, empurrar para fora da nuvem o progresso feito em outro computador.
pub fn sem_nada_em_comum(base: &Base, jogos: &[Jogo], nuvem: &[CopiaNaNuvem]) -> BTreeSet<String> {
    let mut separados: BTreeSet<String> = nuvem.iter().map(|c| base.chave_do_jogo(&c.jogo)).collect();
    for c in nuvem {
        let chave = base.chave_do_jogo(&c.jogo);
        let copias = jogos.iter().filter(|j| j.chave == chave).flat_map(|j| j.todas_as_copias());
        let mut nomes = copias.filter_map(|a| a.arquivo.file_name());
        if nomes.any(|n| mesma_copia(&n.to_string_lossy(), &c.nome)) {
            separados.remove(&chave);
        }
    }
    separados
}
