//! O que a pessoa escolheu: pasta das cópias, jogos adicionados e pastas de save manuais.

use crate::database::Base;
use crate::backups;
use crate::t;
use crate::translations::{self, Idioma};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Falha {
    pub quando: NaiveDateTime,
    pub texto: String,
    /// O sistema não deixou ler a pasta do save.
    pub permissao: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AjusteJogo {
    pub nome: String,
    pub steam: Option<u32>,
    /// Aparece na lista mesmo sem estar instalado.
    pub adicionado: bool,
    pub oculto: bool,
    /// Foi a pessoa que escolheu este jogo na busca. `adicionado` também serve para o app manter um na lista.
    pub pela_pessoa: bool,
    /// Pastas ou arquivos de save escolhidos à mão. Substituem os achados sozinhos.
    pub saves: Vec<PathBuf>,
    /// Nomes de subpastas ou extensões (como `screenshots` ou `.mp4`) ignorados nos backups deste jogo.
    pub ignorados: Vec<String>,
    pub capa: Option<PathBuf>,
    /// Programas que a pessoa ligou ao jogo, para o salvamento automático.
    pub programas: Vec<PathBuf>,
    /// Por que a última tentativa de guardar sozinho não deu certo.
    pub falha: Option<Falha>,
    /// A pessoa pausou as cópias automáticas só deste jogo.
    pub pausado: bool,
    /// Nome que a pessoa prefere ver na lista. As cópias continuam na pasta com o nome original.
    pub apelido: String,
    /// O save em uso, quando a pessoa tem mais de um neste jogo. Vazio é o principal.
    pub perfil: String,
    /// Saves que a pessoa criou, para um que ainda não tem cópia não sumir da lista.
    pub perfis: Vec<String>,
    /// Programa que o botão de jogar abre, se a pessoa escolheu um.
    pub abrir: Option<PathBuf>,
    /// A pessoa concordou em fazer backup deste save, mesmo sendo grande.
    pub aceita_grande: bool,
    /// A pessoa quer o backup deste jogo mesmo com o save na nuvem da loja ou na conta do jogo.
    pub mesmo_assim: bool,
    /// Os backups deste jogo ficam só neste computador e não vão para a nuvem do app.
    pub so_aqui: bool,
    /// Pasta que o app achou sozinho com o jogo aberto.
    pub descoberta: Option<PathBuf>,
    /// Pastas que a pessoa disse que não são o save.
    pub recusadas: Vec<PathBuf>,
    /// Programa do jogo que o app viu aberto da última vez.
    pub visto: Option<PathBuf>,
    /// Segundos com o jogo aberto que o app já contou.
    pub jogado: u64,
    /// Última vez que o jogo esteve aberto.
    pub jogado_em: Option<NaiveDateTime>,
    /// Última vez que este PC guardou ou restaurou o save, mesmo sem criar cópia nova.
    pub conferido: Option<NaiveDateTime>,
    /// Notas opcionais por nome de arquivo de backup (ex.: "Antes do boss final").
    pub notas_copias: BTreeMap<String, String>,
    /// Backups automáticos fixados pela pessoa para nunca serem apagados na rotação.
    pub fixadas: BTreeSet<String>,
    /// Jogo marcado como favorito (aparece no filtro Favoritos e tem prioridade na tela Início).
    pub favorito: bool,
}

/// Em que ordem os jogos aparecem na biblioteca.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ordem {
    #[default]
    Nome,
    Recentes,
    MaisJogados,
    Maior,
}

/// Quando a atividade aparece no Discord.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoDiscord {
    #[default]
    Sempre,
    SoComJogo,
    Nunca,
}

/// Aparência do app: modo escuro, claro e paletas com cores sutis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tema {
    #[default]
    Escuro,
    Claro,
    MeiaNoite,
    Ametista,
    Esmeralda,
    Ouro,
    Papel,
}

impl Tema {
    pub const TODOS: [Self; 7] =
        [Self::Escuro, Self::Claro, Self::MeiaNoite, Self::Ametista, Self::Esmeralda, Self::Ouro, Self::Papel];

    pub fn nome(self) -> &'static str {
        match self {
            Self::Escuro => t!("Escuro"),
            Self::Claro => t!("Claro"),
            Self::MeiaNoite => t!("Meia-noite"),
            Self::Ametista => t!("Ametista"),
            Self::Esmeralda => t!("Esmeralda"),
            Self::Ouro => t!("Ouro"),
            Self::Papel => t!("Papel"),
        }
    }

    pub fn indice(self) -> usize {
        match self {
            Self::Escuro => 0,
            Self::Claro => 1,
            Self::MeiaNoite => 2,
            Self::Ametista => 3,
            Self::Esmeralda => 4,
            Self::Ouro => 5,
            Self::Papel => 6,
        }
    }
}

/// O tamanho dos textos e botões que a pessoa escolheu, em porcentagem. `None` acompanha a tela.
pub type TamanhoDaTela = Option<u16>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub destino: PathBuf,
    pub destino_confirmado: bool,
    pub pastas_de_jogos: Vec<PathBuf>,
    pub baixar_capas: bool,
    pub animacoes: bool,
    /// Com um jogo aberto, o app fica sem animações nem vidro e com o mínimo de memória.
    pub modo_leve: bool,
    /// Largura do menu aberto, se a pessoa ajustou.
    pub largura_do_menu: Option<f32>,
    /// Buscar e instalar versões novas do app sem perguntar.
    pub atualizar: bool,
    /// A última versão do app que abriu aqui.
    pub versao: String,
    /// Guardar sozinho enquanto um jogo está aberto.
    pub automatico: bool,
    /// Minutos entre uma cópia automática e outra.
    pub intervalo: u32,
    /// O salvamento automático volta sozinho nesta hora.
    pub pausado_ate: Option<NaiveDateTime>,
    /// Faz backup também dos jogos que a loja já guarda na nuvem dela.
    pub tambem_com_a_loja: bool,
    /// Quantas cópias automáticas ficam por jogo. As de quando o jogo fecha são o triplo.
    pub manter: u32,
    /// Mostrar um recado quando um save é guardado sozinho.
    pub avisar: bool,
    pub ordem: Ordem,
    /// Mostrar a biblioteca em modo lista compacta em vez de grade de capas.
    pub em_lista: bool,
    /// Mostrar 30 dias no gráfico de atividade do Início em vez de 7 dias.
    pub periodo_30d: bool,
    /// Ao fechar a janela, continuar aberto na barra. `None` enquanto a pessoa não escolheu.
    pub continuar_aberto: Option<bool>,
    /// `None` segue o idioma do computador.
    pub idioma: Option<Idioma>,
    /// Nome da conta ligada à nuvem. A chave dela fica no cofre do sistema, nunca aqui.
    pub nuvem: Option<String>,
    /// Endereço da nuvem dessa conta. Os pacotes públicos não trazem nenhum.
    pub endereco_da_nuvem: Option<String>,
    /// Código aleatório deste computador, para separar os backups de cada um em uma pasta que os dois usam.
    pub computador: String,
    /// Endereço da foto da conta, para mostrar já ao abrir.
    pub foto: String,
    /// Foto de perfil escolhida manualmente neste computador.
    pub foto_local: Option<PathBuf>,
    /// Usa uma chave opcional do SteamGridDB (guardada no cofre) para capas/fundos/logos extras.
    pub usar_sgdb: bool,
    /// A pessoa escolheu usar só neste computador, sem conta.
    pub convidado: bool,
    /// Jogos que já estavam na nuvem, vindos de outro computador, quando a pessoa entrou na conta aqui.
    /// Nada deles sobe até ela escolher qual save vale.
    pub esperando: BTreeSet<String>,
    /// Jogos com save achado ou sugerido que a biblioteca já avisou.
    pub sugestoes_vistas: BTreeSet<String>,
    /// Quando mostrar o jogo no perfil do Discord.
    pub discord: NoDiscord,
    pub tema: Tema,
    pub tamanho: TamanhoDaTela,
    /// Os primeiros passos já apareceram.
    pub apresentado: bool,
    /// Serviços que a nuvem aceitava para entrar na última vez que respondeu.
    pub entradas: Vec<String>,
    /// O app já ofereceu mandar de novo os jogos que saíram da nuvem sem estar na da loja.
    pub reenvio_oferecido: bool,
    /// Ajustes por jogo, com a chave do nome.
    pub jogos: BTreeMap<String, AjusteJogo>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            destino: destino_padrao(),
            destino_confirmado: false,
            convidado: false,
            pastas_de_jogos: Vec::new(),
            baixar_capas: true,
            animacoes: true,
            modo_leve: true,
            largura_do_menu: None,
            atualizar: true,
            versao: String::new(),
            automatico: true,
            intervalo: 5,
            pausado_ate: None,
            tambem_com_a_loja: false,
            manter: backups::MANTER as u32,
            avisar: true,
            ordem: Ordem::default(),
            em_lista: false,
            periodo_30d: false,
            foto: String::new(),
            foto_local: None,
            usar_sgdb: false,
            continuar_aberto: None,
            idioma: None,
            nuvem: None,
            endereco_da_nuvem: None,
            computador: String::new(),
            esperando: BTreeSet::new(),
            sugestoes_vistas: BTreeSet::new(),
            discord: NoDiscord::default(),
            tema: Tema::default(),
            tamanho: None,
            apresentado: false,
            entradas: ["discord", "google", "steam", "github"].map(String::from).to_vec(),
            reenvio_oferecido: false,
            jogos: BTreeMap::new(),
        }
    }
}

/// Pasta interna de ajustes e capas. Não muda com o nome do app, para ninguém perder o que já tem.
pub const PASTA_DO_APP: &str = "MeusSaves";

/// Onde as cópias ficam se a pessoa não escolher outro lugar.
pub fn destino_padrao() -> PathBuf {
    pasta_das_copias(&dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default())
}

/// Pasta das cópias dentro de `raiz`. Quem já usava o app com o primeiro nome continua na pasta que tem.
pub fn pasta_das_copias(raiz: &Path) -> PathBuf {
    let antiga = raiz.join("Meus Saves");
    if antiga.is_dir() { antiga } else { raiz.join(crate::NOME) }
}

pub fn arquivo_padrao() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join(PASTA_DO_APP).join("config.json")
}

impl Config {
    /// Passa a mostrar os textos no idioma escolhido.
    pub fn aplicar_idioma(&self) {
        translations::usar(self.idioma.unwrap_or_else(Idioma::do_sistema));
    }

    /// Lê os ajustes. Um arquivo estragado é guardado ao lado, nunca apagado.
    pub fn ler(arquivo: &Path) -> (Self, Option<String>) {
        let texto = match std::fs::read_to_string(arquivo) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Self::default(), None),
            Err(e) => return (Self::default(), Some(t!("Não consegui ler as configurações: {0}", e))),
        };
        match serde_json::from_str(&texto) {
            Ok(c) => (c, None),
            Err(_) => {
                let copia = arquivo.with_extension("estragado.json");
                let _ = std::fs::rename(arquivo, &copia);
                let aviso = t!(
                    "O arquivo de configurações estava corrompido e foi movido para {0}. Comecei com as configurações padrão.",
                    copia.display()
                );
                (Self::default(), Some(aviso))
            }
        }
    }

    /// Dá chave própria aos jogos que antes dividiam a de outro com nome quase igual. Devolve se algo mudou.
    pub fn separar_jogos(&mut self, base: &Base) -> bool {
        let trocas: Vec<(String, String)> = self
            .jogos
            .iter()
            .map(|(antiga, a)| (antiga.clone(), base.chave_do_jogo(&a.nome)))
            // Só sai da chave antiga quem estava nela por dividir as mesmas letras.
            .filter(|(antiga, nova)| nova.split_once('~').is_some_and(|(letras, _)| letras == antiga))
            .filter(|(_, nova)| !self.jogos.contains_key(nova))
            .collect();
        for (antiga, nova) in &trocas {
            if let Some(ajuste) = self.jogos.remove(antiga) {
                self.jogos.insert(nova.clone(), ajuste);
            }
            if self.esperando.remove(antiga) {
                self.esperando.insert(nova.clone());
            }
        }
        !trocas.is_empty()
    }

    pub fn gravar(&self, arquivo: &Path) -> io::Result<()> {
        if let Some(pasta) = arquivo.parent() {
            std::fs::create_dir_all(pasta)?;
        }
        let temporario = arquivo.with_extension("tmp");
        std::fs::write(&temporario, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(temporario, arquivo)
    }
}

/// Nomes que o Google Drive dá à pasta principal em cada idioma do app.
const MEU_DRIVE: [&str; 7] =
    ["Meu Drive", "O meu disco", "My Drive", "Mi unidad", "Mon Drive", "Meine Ablage", "Il mio Drive"];

/// Nuvem da própria pessoa em que esta pasta fica. Olha só o caminho, para valer também com a nuvem fechada.
pub fn nuvem_da_pasta(pasta: &Path) -> Option<&'static str> {
    pasta.components().find_map(|c| {
        let nome = c.as_os_str().to_str()?;
        // "OneDrive - Empresa" e "GoogleDrive-ana@exemplo.com" também contam.
        let comeca = |marca: &str| {
            let resto = nome.strip_prefix(marca);
            resto.is_some_and(|r| r.is_empty() || r.starts_with(['-', ' ']))
        };
        if MEU_DRIVE.contains(&nome) || comeca("GoogleDrive") {
            Some("Google Drive")
        } else if comeca("OneDrive") {
            Some("OneDrive")
        } else if comeca("Dropbox") {
            Some("Dropbox")
        } else {
            None
        }
    })
}

/// Erro se a pasta é de uma nuvem que não está neste computador agora, com o programa dela fechado ou removido.
pub fn nuvem_aberta(pasta: &Path) -> Result<(), String> {
    match nuvem_da_pasta(pasta) {
        Some(nuvem) if !pasta.ancestors().skip(1).any(|p| p.is_dir() && nuvem_da_pasta(p) == Some(nuvem)) => {
            Err(t!("Não encontrei o {0} neste computador. Abra o programa dele e tente de novo.", nuvem))
        }
        _ => Ok(()),
    }
}

/// Cria a pasta das cópias e confere, com um arquivo de teste, se dá para gravar e ler nela.
pub fn preparar_destino(pasta: &Path) -> Result<(), String> {
    // Com a nuvem fechada, criar a pasta dela faria uma pasta comum, que nunca subiria.
    nuvem_aberta(pasta)?;
    let teste = pasta.join(".teste-de-gravacao");
    let feito = std::fs::create_dir_all(pasta)
        .and_then(|()| std::fs::write(&teste, crate::NOME))
        .and_then(|()| std::fs::read(&teste));
    let _ = std::fs::remove_file(&teste);
    match feito {
        Ok(lido) if lido == crate::NOME.as_bytes() => Ok(()),
        Ok(_) => Err(t!("O arquivo de teste em {0} não voltou igual. Escolha outra pasta.", pasta.display())),
        Err(e) => Err(t!("Não consigo salvar em {0}: {1}", pasta.display(), e)),
    }
}

/// Programas de nuvem que o app sabe usar e onde baixar cada um.
pub const PROGRAMAS_DE_NUVEM: [(&str, &str); 3] = [
    ("Google Drive", "https://www.google.com/drive/download/"),
    ("OneDrive", "https://www.microsoft.com/microsoft-365/onedrive/download"),
    ("Dropbox", "https://www.dropbox.com/install"),
];

/// Pastas de nuvem já instaladas neste computador, para sugerir como destino das cópias.
pub fn nuvens() -> Vec<(String, PathBuf)> {
    let mut achadas = Vec::new();
    for variavel in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Some(p) = std::env::var_os(variavel) {
            juntar_nuvem(&mut achadas, "OneDrive", p.into());
        }
    }
    // O Dropbox anota onde a pasta dele está, para quem a mudou de lugar.
    let casa_do_dropbox = dirs::home_dir().map(|h| h.join(".dropbox"));
    let no_windows = [dirs::config_dir(), dirs::data_local_dir()].map(|p| p.map(|p| p.join("Dropbox")));
    for pasta in no_windows.into_iter().chain([casa_do_dropbox]).flatten() {
        let anotado = std::fs::read(pasta.join("info.json")).unwrap_or_default();
        pastas_do_dropbox(&anotado).into_iter().for_each(|p| juntar_nuvem(&mut achadas, "Dropbox", p));
    }
    if let Some(casa) = dirs::home_dir() {
        nuvens_na_casa(&casa, &mut achadas);
    }
    if cfg!(windows) {
        for letra in 'D'..='Z' {
            for nome in MEU_DRIVE {
                juntar_nuvem(&mut achadas, "Google Drive", PathBuf::from(format!("{letra}:\\{nome}")));
            }
        }
    }
    achadas
}

fn juntar_nuvem(achadas: &mut Vec<(String, PathBuf)>, nome: &str, pasta: PathBuf) {
    // Só vale a pasta que o app também reconhece pelo caminho, para nunca criar uma comum no lugar dela.
    if pasta.is_dir() && nuvem_da_pasta(&pasta) == Some(nome) && !achadas.iter().any(|(_, p)| *p == pasta) {
        achadas.push((nome.to_string(), pasta));
    }
}

/// As pastas de nuvem que ficam na pasta da pessoa.
pub fn nuvens_na_casa(casa: &Path, achadas: &mut Vec<(String, PathBuf)>) {
    juntar_nuvem(achadas, "OneDrive", casa.join("OneDrive"));
    juntar_nuvem(achadas, "Dropbox", casa.join("Dropbox"));
    MEU_DRIVE.iter().for_each(|nome| juntar_nuvem(achadas, "Google Drive", casa.join(nome)));
    // No Mac, cada nuvem cria uma pasta com o nome e a conta, como `GoogleDrive-ana@exemplo.com`.
    for item in std::fs::read_dir(casa.join("Library/CloudStorage")).into_iter().flatten().flatten() {
        let pasta = item.path();
        match nuvem_da_pasta(Path::new(&item.file_name())) {
            Some("Google Drive") => {
                MEU_DRIVE.iter().for_each(|nome| juntar_nuvem(achadas, "Google Drive", pasta.join(nome)));
            }
            Some(nuvem) => juntar_nuvem(achadas, nuvem, pasta),
            None => {}
        }
    }
}

/// As pastas anotadas no `info.json` do Dropbox, uma da conta pessoal e outra da do trabalho.
pub fn pastas_do_dropbox(anotado: &[u8]) -> Vec<PathBuf> {
    let Ok(contas) = serde_json::from_slice::<BTreeMap<String, serde_json::Value>>(anotado) else { return Vec::new() };
    contas.values().filter_map(|c| c.get("path")?.as_str().map(PathBuf::from)).collect()
}

/// Espaço livre onde esta pasta está. Em uma nuvem, quase sempre é o do disco deste computador.
pub fn espaco_livre(pasta: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let caminho = std::ffi::CString::new(pasta.as_os_str().as_bytes()).ok()?;
        let mut dados = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        // SAFETY: o caminho termina em zero, e `dados` só é lido quando o sistema diz que o preencheu.
        let dados = unsafe {
            if libc::statvfs(caminho.as_ptr(), dados.as_mut_ptr()) != 0 {
                return None;
            }
            dados.assume_init()
        };
        #[allow(clippy::unnecessary_cast)]
        Some((dados.f_bavail as u64).saturating_mul(dados.f_frsize as u64))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let caminho: Vec<u16> = pasta.as_os_str().encode_wide().chain([0]).collect();
        let mut livre = 0u64;
        // SAFETY: o caminho termina em zero, e `livre` vive durante toda a chamada.
        let feito = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                caminho.as_ptr(),
                &mut livre,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (feito != 0).then_some(livre)
    }
}
