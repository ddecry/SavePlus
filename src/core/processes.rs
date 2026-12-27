//! Programas abertos agora, pelo caminho do executável. Só pergunta ao sistema, sem mexer em nenhum deles.

use std::path::{Path, PathBuf};

#[cfg(windows)]
pub fn abertos() -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    let mut saida = Vec::new();
    // SAFETY: a lista e cada processo são fechados depois do uso, e os tamanhos passados são os dos espaços reais.
    unsafe {
        let lista = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if lista == INVALID_HANDLE_VALUE {
            return saida;
        }
        let mut item = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..std::mem::zeroed() };
        let mut tem = Process32FirstW(lista, &mut item) != 0;
        while tem {
            let processo = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, item.th32ProcessID);
            if !processo.is_null() {
                let mut nome = [0u16; 1024];
                let mut tamanho = nome.len() as u32;
                if QueryFullProcessImageNameW(processo, 0, nome.as_mut_ptr(), &mut tamanho) != 0 {
                    saida.push(std::ffi::OsString::from_wide(&nome[..tamanho as usize]).into());
                }
                CloseHandle(processo);
            }
            tem = Process32NextW(lista, &mut item) != 0;
        }
        CloseHandle(lista);
    }
    saida
}

#[cfg(target_os = "macos")]
pub fn abertos() -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;

    // SAFETY: cada chamada recebe o tamanho real do espaço, e só se lê o que o sistema disse ter escrito.
    unsafe {
        let total = libc::proc_listallpids(std::ptr::null_mut(), 0).max(0) as usize;
        // Uma folga para os programas que abrirem entre as duas chamadas.
        let mut numeros = vec![0 as libc::c_int; total + 64];
        let bytes = (numeros.len() * size_of::<libc::c_int>()) as libc::c_int;
        let total = libc::proc_listallpids(numeros.as_mut_ptr().cast(), bytes).max(0) as usize;
        numeros.truncate(total);
        let mut nome = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        numeros
            .into_iter()
            .filter_map(|numero| {
                let n = libc::proc_pidpath(numero, nome.as_mut_ptr().cast(), nome.len() as u32);
                let len = usize::try_from(n).ok().filter(|n| *n > 0)?;
                Some(std::ffi::OsString::from_vec(nome[..len].to_vec()).into())
            })
            .collect()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn abertos() -> Vec<PathBuf> {
    let Ok(itens) = std::fs::read_dir("/proc") else { return Vec::new() };
    itens
        .flatten()
        .filter(|i| i.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|i| std::fs::read_link(i.path().join("exe")).ok())
        .collect()
}

/// Programas que vêm junto com os jogos e podem ficar abertos depois deles.
const AJUDANTES: &[&str] =
    &["crash", "easyanticheat", "beservice", "battleye", "unins", "redist", "setup", "updater", "reporter"];

pub fn ajudante(programa: &Path) -> bool {
    let nome = programa.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    AJUDANTES.iter().any(|a| nome.contains(a))
}

/// Navegadores, lojas e programas do dia a dia. Alguns têm o mesmo nome de um jogo, como o Brave.
const COMUNS: &[&str] = &[
    "7zfm",
    "acrobat",
    "afterburner",
    "anydesk",
    "audacity",
    "battlenet",
    "blender",
    "chatgpt",
    "claude",
    "code",
    "cursor",
    "deskflow",
    "discord",
    "docker",
    "ea",
    "eadesktop",
    "epicgameslauncher",
    "everything",
    "excel",
    "explorer",
    "figma",
    "flux",
    "galaxyclient",
    "gimp",
    "googledrivefs",
    "handbrake",
    "krita",
    "libreoffice",
    "node",
    "notepad",
    "notes",
    "notion",
    "obs",
    "obs64",
    "obsidian",
    "obsstudio",
    "onedrive",
    "origin",
    "outlook",
    "parsec",
    "photoshop",
    "playnite",
    "python",
    "qbittorrent",
    "reaper",
    "sharex",
    "signal",
    "slack",
    "soundpad",
    "spotify",
    "steam",
    "steamvr",
    "steamwebhelper",
    "synergycore",
    "synergys",
    "teams",
    "teamviewer",
    "telegram",
    "terminal",
    "thunderbird",
    "transmission",
    "ubisoftconnect",
    "utorrent",
    "vlc",
    "wallpaper32",
    "wallpaper64",
    "wallpaperengine",
    "warp",
    "whatsapp",
    "winrar",
    "winword",
    "zoom",
];

/// Navegadores. Alguns têm o nome de um jogo, como o Brave e o Chrome. Os que não têm nem precisam estar aqui, porque
/// só um nome da lista de jogos faz um programa contar como jogo.
const NAVEGADORES: &[&str] = &[
    "arc",
    "brave",
    "bravebrowser",
    "chrome",
    "chromium",
    "firefox",
    "googlechrome",
    "microsoftedge",
    "mozillafirefox",
    "msedge",
    "naverwhale",
    "opera",
    "operagx",
    "safari",
    "torbrowser",
    "vivaldi",
    "whale",
];

/// Este nome, de programa ou de pasta, é o de um programa comum, e não o de um jogo.
pub fn comum(nome: &str) -> bool {
    navegador(nome) || COMUNS.contains(&crate::database::chave(nome).as_str())
}

pub fn navegador(nome: &str) -> bool {
    NAVEGADORES.contains(&crate::database::chave(nome).as_str())
}

/// Como `comum`, pelo arquivo do programa.
pub fn programa_comum(programa: &Path) -> bool {
    comum(&nome(programa)) || programa.file_stem().is_some_and(|n| comum(&n.to_string_lossy()))
}

/// A pasta é a de um programa comum: ele está nela.
pub fn pasta_de_comum(pasta: &Path) -> bool {
    let itens = std::fs::read_dir(pasta).into_iter().flatten().flatten().map(|i| i.path());
    let programas = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    itens.filter(programas).any(|p| programa_comum(&p))
}

pub fn do_sistema(programa: &Path) -> bool {
    let inicio = programa.to_string_lossy().replace('\\', "/").to_lowercase();
    ["/system/", "/usr/", "/bin/", "/sbin/", "/library/apple/"].iter().any(|p| inicio.starts_with(p))
        || inicio.get(1..).is_some_and(|r| r.starts_with(":/windows/"))
}

/// Nome para mostrar: o do `.app` no Mac e o do arquivo nos outros.
pub fn nome(programa: &Path) -> String {
    let app = programa.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"));
    app.unwrap_or(programa).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Os programas entre `todos` que podem ser um jogo, um de cada, em ordem de nome.
pub fn escolhas(todos: Vec<PathBuf>) -> Vec<PathBuf> {
    let eu = std::env::current_exe().ok();
    // No Mac, um `.app` dentro de outro é uma parte dele, não um programa que a pessoa abriu.
    let parte = |p: &Path| p.ancestors().filter(|a| a.extension().is_some_and(|e| e == "app")).count() > 1;
    let mut saida: Vec<PathBuf> = todos
        .into_iter()
        .filter(|p| !do_sistema(p) && !ajudante(p) && !parte(p) && Some(p) != eu.as_ref())
        .filter(|p| !cfg!(target_os = "macos") || p.to_string_lossy().contains(".app/"))
        .collect();
    saida.sort_by_key(|p| (nome(p).to_lowercase(), p.clone()));
    saida.dedup();
    saida
}
