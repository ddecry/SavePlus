//! O que cada jogo ocupa na nuvem do app, o que pode sair dela e o que convém mandar de novo.

use std::path::Path;

use crate::database::Base;
use crate::library::{Jogo, POR_FORA};
use crate::uploads;
use crate::backups;
use crate::cloud::CopiaNaNuvem;

/// O que um jogo ocupa na nuvem do app.
#[derive(Clone, Debug)]
pub struct NaNuvem {
    pub chave: String,
    pub nome: String,
    pub tamanho: u64,
    /// O save deste computador já está em dia na nuvem desta loja.
    pub com_a_loja: Option<&'static str>,
    /// O jogo tem nuvem em alguma loja, mas nada mostra que ela guarda o save daqui.
    pub loja_tem: bool,
    /// Nenhum backup dele neste computador: tirar da nuvem perde o save.
    pub so_la: bool,
    pub sai: bool,
}

impl NaNuvem {
    /// Pode sair sem ninguém perder nada: há prova de que a loja está com o save, e o backup daqui continua.
    pub fn dispensavel(&self) -> bool {
        self.com_a_loja.is_some() && !self.so_la
    }
}

/// Do maior para o menor, com os dispensáveis já marcados para sair.
pub fn ocupado(base: &Base, jogos: &[Jogo], destino: &Path, copias: &[CopiaNaNuvem]) -> Vec<NaNuvem> {
    let mut linhas: Vec<NaNuvem> = Vec::new();
    for copia in copias {
        let chave = base.chave_do_jogo(&copia.jogo);
        if let Some(linha) = linhas.iter_mut().find(|l| l.chave == chave) {
            linha.tamanho += copia.tamanho;
            continue;
        }
        let jogo = jogos.iter().find(|j| j.chave == chave);
        // Um jogo removido da biblioteca não está em `jogos`, mas os backups dele continuam na pasta.
        let so_la = match jogo {
            Some(j) => j.todas_as_copias().next().is_none(),
            None => backups::listar(destino, &copia.jogo).is_empty(),
        };
        let mut linha = NaNuvem {
            nome: jogo.map_or(copia.jogo.as_str(), |j| j.titulo()).to_string(),
            tamanho: copia.tamanho,
            com_a_loja: jogo.filter(|j| j.demonstra()).and_then(|j| j.com_a_loja),
            // A loja não sabe do save de um jogo instalado por fora dela.
            loja_tem: jogo.is_some_and(|j| j.na_nuvem != Default::default() && j.loja != Some(POR_FORA)),
            so_la,
            sai: false,
            chave,
        };
        linha.sai = linha.dispensavel();
        linhas.push(linha);
    }
    linhas.sort_by_key(|l| std::cmp::Reverse(l.tamanho));
    linhas
}

/// Jogo que parou de ir para a nuvem e ficou só neste computador.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fora {
    pub chave: String,
    pub nome: String,
    pub tamanho: u64,
    /// Parece ser da versão Steam com nuvem lá, mesmo sem prova nos arquivos.
    pub da_steam: bool,
}

/// Os que não têm cópia em nuvem nenhuma, nem prova de que a loja guarda o save.
/// Os instalados por fora ou sem nuvem na loja vêm primeiro; depois os da Steam, do maior para o menor.
///
/// A 0.14 marcava para sair todo jogo que tem nuvem na loja, mesmo o instalado por fora dela.
pub fn sem_nuvem(base: &Base, jogos: &[Jogo], copias: &[CopiaNaNuvem]) -> Vec<Fora> {
    let la = |j: &Jogo| copias.iter().any(|c| base.chave_do_jogo(&c.jogo) == j.chave);
    let mut fora: Vec<Fora> = jogos
        .iter()
        .filter(|j| j.so_aqui && !j.dispensa() && !la(j))
        .filter_map(|j| {
            let tamanho = uploads::para_a_nuvem(&j.copias)?.tamanho;
            let da_steam = j.da_steam && j.na_nuvem.tem("Steam");
            Some(Fora { chave: j.chave.clone(), nome: j.titulo().to_string(), tamanho, da_steam })
        })
        .collect();
    fora.sort_by_key(|f| (f.da_steam, std::cmp::Reverse(f.tamanho)));
    fora
}
