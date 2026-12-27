//! Jogos conhecidos da Steam, com a popularidade e os endereços das capas. Gerado por `scripts/build_catalog.py`.

use std::collections::HashMap;
use std::io::Read;

use serde::Deserialize;

use crate::database::chave;
use crate::covers::Enderecos;

static DADOS: &[u8] = include_bytes!("../../assets/data/catalog.json.gz");

#[derive(Deserialize)]
struct Arquivo {
    jogos: Vec<Linha>,
}

/// Id, nome, capa, fundo e capa larga. Vazio é "o endereço de sempre".
#[derive(Deserialize)]
struct Linha(u32, String, String, String, String);

#[derive(Debug, Clone)]
pub struct Ficha {
    pub steam: u32,
    pub nome: String,
    pub enderecos: Enderecos,
    chave: String,
}

/// Jogos em ordem de popularidade na Steam.
pub struct Catalogo {
    pub jogos: Vec<Ficha>,
    por_steam: HashMap<u32, usize>,
}

impl Catalogo {
    pub fn embutido() -> Self {
        let mut texto = String::new();
        flate2::read::GzDecoder::new(DADOS)
            .read_to_string(&mut texto)
            .expect("o catálogo embutido é gerado junto com o programa");
        let arquivo: Arquivo = serde_json::from_str(&texto).expect("o catálogo embutido é gerado junto com o programa");
        let texto = |t: String| (!t.is_empty()).then_some(t);
        let jogos: Vec<Ficha> = arquivo
            .jogos
            .into_iter()
            .map(|Linha(steam, nome, capa, fundo, larga)| Ficha {
                steam,
                chave: chave(&nome),
                nome,
                enderecos: Enderecos { capa: texto(capa), fundo: texto(fundo), larga: texto(larga), logo: None },
            })
            .collect();
        let por_steam = jogos.iter().enumerate().map(|(i, j)| (j.steam, i)).collect();
        Self { jogos, por_steam }
    }

    pub fn por_steam(&self, id: u32) -> Option<&Ficha> {
        self.por_steam.get(&id).map(|&i| &self.jogos[i])
    }

    /// O jogo com exatamente este nome, se houver um só. Serve para achar a capa de quem não tem número da Steam.
    pub fn por_chave(&self, chave: &str) -> Option<&Ficha> {
        let mut iguais = self.jogos.iter().filter(|j| j.chave == chave);
        iguais.next().filter(|_| chave.len() > 3 && iguais.next().is_none())
    }

    /// Lugar do jogo na ordem de popularidade.
    pub fn posicao(&self, id: u32) -> Option<usize> {
        self.por_steam.get(&id).copied()
    }
}
