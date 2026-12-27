//! Banco SQLite: chaves, cópias e somas de uso. As tabelas são as mesmas da versão Cloudflare.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

const TABELAS: &str = include_str!("../schema.sql");

pub fn abrir(arquivo: &Path) -> rusqlite::Result<Connection> {
    let mut c = Connection::open(arquivo)?;
    c.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
    if c.pragma_query_value(None, "user_version", |l| l.get::<_, i64>(0))? == 0 {
        let t = c.transaction()?;
        t.execute_batch(TABELAS)?;
        t.pragma_update(None, "user_version", 1)?;
        t.commit()?;
    }
    Ok(c)
}

pub fn agora() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
