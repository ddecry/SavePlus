//! Os textos do app em cada idioma. O português fica no código, e as traduções em `assets/translations.txt`.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

const TABELA: &str = include_str!("../../assets/translations.txt");

/// Na ordem das colunas de `assets/translations.txt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Idioma {
    Pt,
    En,
    Es,
    Fr,
    De,
    It,
}

impl Idioma {
    pub const TODOS: [Self; 6] = [Self::Pt, Self::En, Self::Es, Self::Fr, Self::De, Self::It];

    /// Nome no próprio idioma, para a pessoa achar o dela mesmo sem entender o resto da tela.
    pub fn nome(self) -> &'static str {
        match self {
            Self::Pt => "Português",
            Self::En => "English",
            Self::Es => "Español",
            Self::Fr => "Français",
            Self::De => "Deutsch",
            Self::It => "Italiano",
        }
    }

    pub fn codigo(self) -> &'static str {
        match self {
            Self::Pt => "pt",
            Self::En => "en",
            Self::Es => "es",
            Self::Fr => "fr",
            Self::De => "de",
            Self::It => "it",
        }
    }

    /// Entende códigos do sistema, como `pt-BR` e `de_DE.UTF-8`.
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        let lingua = codigo.split(['-', '_', '.']).next()?.to_lowercase();
        Self::TODOS.into_iter().find(|i| i.codigo() == lingua)
    }

    /// O idioma do computador, ou inglês se o app ainda não fala o dele.
    pub fn do_sistema() -> Self {
        sys_locale::get_locale().and_then(|c| Self::do_codigo(&c)).unwrap_or(Self::En)
    }
}

static ATUAL: AtomicU8 = AtomicU8::new(Idioma::Pt as u8);

static TRADUCOES: LazyLock<HashMap<&str, Vec<&str>>> = LazyLock::new(|| {
    let linhas = TABELA.lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
    linhas.map(|l| l.split('|').map(str::trim).collect::<Vec<_>>()).map(|c| (c[0], c)).collect()
});

pub fn usar(idioma: Idioma) {
    ATUAL.store(idioma as u8, Ordering::Relaxed);
}

pub fn atual() -> Idioma {
    Idioma::TODOS[usize::from(ATUAL.load(Ordering::Relaxed))]
}

/// O texto no idioma atual. Sem tradução, fica em português.
pub fn traduzir(texto: &str) -> &str {
    if atual() == Idioma::Pt {
        return texto;
    }
    TRADUCOES.get(texto).and_then(|c| c.get(atual() as usize)).copied().unwrap_or(texto)
}

/// Troca `{0}`, `{1}`... pelos valores. O que vem dentro de um valor não é trocado de novo.
pub fn preencher(texto: &str, valores: &[&dyn Display]) -> String {
    let mut pronto = String::with_capacity(texto.len() + 16);
    let mut resto = texto;
    while let Some(i) = resto.find('{') {
        let valor =
            resto[i..].find('}').and_then(|f| Some((f, valores.get(resto[i + 1..i + f].parse::<usize>().ok()?)?)));
        pronto.push_str(&resto[..i]);
        if let Some((f, v)) = valor {
            pronto.push_str(&v.to_string());
            resto = &resto[i + f + 1..];
        } else {
            pronto.push('{');
            resto = &resto[i + 1..];
        }
    }
    pronto + resto
}

/// `t!("Abrir")` ou `t!("Guardando {0}", nome)`: o texto no idioma atual.
#[macro_export]
macro_rules! t {
    ($texto:literal) => {
        $crate::translations::traduzir($texto)
    };
    ($texto:literal, $($valor:expr),+ $(,)?) => {
        $crate::translations::preencher($crate::translations::traduzir($texto), &[$(&$valor as &dyn ::std::fmt::Display),+])
    };
}

/// Número com o separador de milhar do idioma.
pub fn milhar(n: usize) -> String {
    let ponto = match atual() {
        Idioma::En => ",",
        Idioma::Fr => "\u{a0}",
        _ => ".",
    };
    if n < 1000 { n.to_string() } else { format!("{}{ponto}{:03}", milhar(n / 1000), n % 1000) }
}

/// Número com vírgula ou ponto decimal, como no idioma.
pub fn decimal(valor: f64, casas: usize) -> String {
    let n = format!("{valor:.casas$}");
    if atual() == Idioma::En { n } else { n.replace('.', ",") }
}
