//! Persistance SQLite locale de l'Historique (ADR 0003).

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::Connection;

/// Version du schéma que ce code sait lire et écrire.
const SCHEMA_VERSION: u32 = 1;

/// Base locale de pasty.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Ouvre (ou crée) la base au chemin donné, en créant les dossiers parents.
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("création du dossier {}", parent.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("ouverture de la base {}", path.display()))?;
        Self::init(conn)
    }

    /// Ouvre une base en mémoire, pour les tests.
    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    /// Version du schéma enregistrée dans la base.
    pub fn schema_version(&self) -> Result<u32> {
        let version = self.conn.query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get::<_, u32>(0),
        )?;
        Ok(version)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);",
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO meta (key, value) VALUES ('schema_version', ?1)",
            [SCHEMA_VERSION],
        )?;
        Ok(Store { conn })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_store_is_at_schema_version_1() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.schema_version().unwrap(), 1);
    }

    #[test]
    fn reopening_a_file_store_keeps_schema_version_1() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("pasty.sqlite");
        assert_eq!(Store::open(&path).unwrap().schema_version().unwrap(), 1);
        assert_eq!(Store::open(&path).unwrap().schema_version().unwrap(), 1);
    }
}
