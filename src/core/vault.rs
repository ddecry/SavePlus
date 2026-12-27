//! Guarda a chave da nuvem no cofre do sistema: Chaves no Mac, Credenciais no Windows.

use crate::t;
type Resultado<T> = Result<T, String>;

#[cfg(target_os = "macos")]
mod sistema {
    use security_framework::passwords::PasswordOptions;
    use security_framework::passwords::{delete_generic_password, generic_password, set_generic_password};

    const CONTA: &str = "nuvem";
    const NAO_EXISTE: i32 = -25300;
    /// A pessoa cancelou, errou a senha ou o sistema não pôde perguntar.
    const NAO_DEIXOU: [i32; 3] = [-128, -25293, -25308];

    pub fn guardar(nome: &str, segredo: &str) -> Result<(), String> {
        set_generic_password(nome, CONTA, segredo.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn ler(nome: &str) -> Result<Option<Vec<u8>>, String> {
        match generic_password(PasswordOptions::new_generic_password(nome, CONTA)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.code() == NAO_EXISTE => Ok(None),
            // Depois de uma atualização, o Mac pergunta se o app ainda pode ler a chave.
            Err(e) if NAO_DEIXOU.contains(&e.code()) => {
                Err(crate::t!("O Mac não liberou a chave. Tente de novo e escolha Sempre Permitir.").into())
            }
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn apagar(nome: &str) -> Result<(), String> {
        match delete_generic_password(nome, CONTA) {
            Err(e) if e.code() != NAO_EXISTE => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

#[cfg(windows)]
mod sistema {
    use std::io;
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
    };

    fn largo(texto: &str) -> Vec<u16> {
        texto.encode_utf16().chain([0]).collect()
    }

    /// O último erro do Windows, ou `None` se ele só diz que a credencial não existe.
    fn falha() -> Option<String> {
        let e = io::Error::last_os_error();
        (e.raw_os_error() != Some(ERROR_NOT_FOUND.cast_signed())).then(|| e.to_string())
    }

    pub fn guardar(nome: &str, segredo: &str) -> Result<(), String> {
        let (mut alvo, mut usuario, mut dados) = (largo(nome), largo("nuvem"), segredo.as_bytes().to_vec());
        // SAFETY: todos os campos aceitam zero, e os ponteiros vivem até o fim da chamada.
        let gravou = unsafe {
            let mut c: CREDENTIALW = std::mem::zeroed();
            c.Type = CRED_TYPE_GENERIC;
            c.TargetName = alvo.as_mut_ptr();
            c.UserName = usuario.as_mut_ptr();
            c.CredentialBlobSize = u32::try_from(dados.len()).map_err(|e| e.to_string())?;
            c.CredentialBlob = dados.as_mut_ptr();
            c.Persist = CRED_PERSIST_LOCAL_MACHINE;
            CredWriteW(&raw const c, 0)
        };
        if gravou == 0 { Err(io::Error::last_os_error().to_string()) } else { Ok(()) }
    }

    pub fn ler(nome: &str) -> Result<Option<Vec<u8>>, String> {
        let alvo = largo(nome);
        let mut achada: *mut CREDENTIALW = null_mut();
        // SAFETY: `achada` só é lida se o Windows disse que deu certo, e é solta uma vez.
        unsafe {
            if CredReadW(alvo.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut achada) == 0 {
                return falha().map_or(Ok(None), Err);
            }
            let c = &*achada;
            let bytes = if c.CredentialBlob.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
            };
            CredFree(achada.cast());
            Ok(Some(bytes))
        }
    }

    pub fn apagar(nome: &str) -> Result<(), String> {
        let alvo = largo(nome);
        // SAFETY: `alvo` termina em zero e vive até o fim da chamada.
        if unsafe { CredDeleteW(alvo.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            return falha().map_or(Ok(()), Err);
        }
        Ok(())
    }
}

/// No Linux, por enquanto, um arquivo que só a própria pessoa consegue ler.
#[cfg(not(any(windows, target_os = "macos")))]
mod sistema {
    use std::fs::{self, OpenOptions};
    use std::io::{self, Write};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::PathBuf;

    fn arquivo(nome: &str) -> PathBuf {
        crate::config::arquivo_padrao().with_file_name(format!("{nome}.chave"))
    }

    pub fn guardar(nome: &str, segredo: &str) -> Result<(), String> {
        let arquivo = arquivo(nome);
        let feito = (|| {
            fs::create_dir_all(arquivo.parent().expect("o arquivo fica dentro de uma pasta"))?;
            // Apagar antes garante que o arquivo nasce com a permissão certa.
            apagar_arquivo(&arquivo)?;
            OpenOptions::new().write(true).create_new(true).mode(0o600).open(&arquivo)?.write_all(segredo.as_bytes())
        })();
        feito.map_err(|e: io::Error| e.to_string())
    }

    pub fn ler(nome: &str) -> Result<Option<Vec<u8>>, String> {
        match fs::read(arquivo(nome)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn apagar(nome: &str) -> Result<(), String> {
        apagar_arquivo(&arquivo(nome)).map_err(|e| e.to_string())
    }

    fn apagar_arquivo(arquivo: &std::path::Path) -> io::Result<()> {
        match fs::remove_file(arquivo) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

pub fn guardar(nome: &str, segredo: &str) -> Resultado<()> {
    sistema::guardar(nome, segredo).map_err(|e| t!("Não consegui salvar a chave no cofre do sistema: {0}", e))
}

pub fn ler(nome: &str) -> Resultado<Option<String>> {
    let bytes = sistema::ler(nome).map_err(|e| t!("Não consegui ler a chave no cofre do sistema: {0}", e))?;
    Ok(bytes.and_then(|b| String::from_utf8(b).ok()))
}

pub fn apagar(nome: &str) -> Resultado<()> {
    sistema::apagar(nome).map_err(|e| t!("Não consegui apagar a chave no cofre do sistema: {0}", e))
}
