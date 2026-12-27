//! Nuvem de saves do SavePlus para uma VM: os arquivos ficam no disco e a lista no SQLite.
//! A versão para Cloudflare atende à mesma API (veja API.md).

mod database;
mod routes;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::routes::{App, Limites};

fn numero(nome: &str, padrao: i64) -> Result<i64, String> {
    match std::env::var(nome) {
        Err(_) => Ok(padrao),
        Ok(v) => v.parse().ok().filter(|n| *n > 0).ok_or_else(|| format!("Ajuste inválido: {nome}={v}")),
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    const MB: i64 = 1024 * 1024;
    let dados = std::env::var_os("DADOS").map_or_else(|| PathBuf::from("dados"), PathBuf::from);
    let segredo = std::env::var("SEGREDO").ok().filter(|s| s.len() >= 16);
    let segredo = segredo.ok_or("Defina SEGREDO com pelo menos 16 caracteres.")?;
    let limites = Limites {
        total: numero("TOTAL_MB", 50_000)? * MB,
        conta: numero("CONTA_MB", 200)? * MB,
        arquivo: numero("ARQUIVO_MB", 95)? * MB,
        copias: numero("COPIAS_POR_JOGO", 10)?,
        envios_dia: numero("ENVIOS_POR_DIA", 25_000)?,
        envios_conta: numero("ENVIOS_POR_CONTA", 300)?,
    };
    std::fs::create_dir_all(dados.join("arquivos"))?;
    let app = Arc::new(App::abrir(dados, &segredo, limites)?);

    let limpeza = app.clone();
    tokio::spawn(async move {
        let mut relogio = tokio::time::interval(Duration::from_secs(3600));
        loop {
            relogio.tick().await;
            if let Err(e) = limpeza.limpar().await {
                eprintln!("a limpeza falhou: {}", e.2);
            }
        }
    });

    let endereco = std::env::var("ENDERECO").unwrap_or_else(|_| "127.0.0.1:8090".into());
    let escuta = tokio::net::TcpListener::bind(&endereco).await?;
    println!("Nuvem aberta em http://{}", escuta.local_addr()?);
    axum::serve(escuta, routes::rotas(app))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
