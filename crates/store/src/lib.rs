//! Persistance SQLite locale de l'Historique (ADR 0003).

use std::{path::Path, time::Duration};

use anyhow::{Context, Result};
use pasty_core::{AppSource, Item, ItemId, Timestamp, fingerprint, is_capturable};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

/// Version du schéma que ce code sait lire et écrire.
const SCHEMA_VERSION: u32 = 2;

/// Base locale de pasty.
pub struct Store {
    conn: Connection,
}

/// Résultat d'une Capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Captured {
    pub id: ItemId,
    /// Faux quand un Élément identique existait déjà : il est remonté en tête.
    pub is_new: bool,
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

    /// Enregistre un texte copié. Un texte identique déjà présent n'est pas dupliqué :
    /// l'Élément existant remonte en tête et ses Utilisations augmentent.
    /// Renvoie `None` pour un texte qui ne mérite pas de Capture (vide).
    pub fn capture_text(
        &mut self,
        text: &str,
        app: Option<&AppSource>,
        now: Timestamp,
    ) -> Result<Option<Captured>> {
        if !is_capturable(text) {
            return Ok(None);
        }
        let tx = self.conn.transaction()?;
        // Une copie passe toujours devant les précédentes, même si l'horloge a reculé.
        let newest: Option<i64> =
            tx.query_row("SELECT MAX(last_copied_at) FROM items", [], |row| {
                row.get(0)
            })?;
        let now = Timestamp(newest.map_or(now.0, |newest| now.0.max(newest + 1)));
        let captured = match find_by_text(&tx, text)? {
            Some(existing) => {
                let item = existing.recopied(app.cloned(), now);
                tx.execute(
                    "UPDATE items SET app_bundle_id = ?1, app_name = ?2, last_copied_at = ?3,
                     uses = ?4 WHERE id = ?5",
                    params![
                        item.app.as_ref().and_then(|a| a.bundle_id.as_deref()),
                        item.app.as_ref().map(|a| a.name.as_str()),
                        item.last_copied_at.0,
                        item.uses,
                        item.id.0,
                    ],
                )?;
                Captured {
                    id: item.id,
                    is_new: false,
                }
            }
            None => {
                tx.execute(
                    "INSERT INTO items (text, byte_size, fingerprint, app_bundle_id, app_name,
                     first_copied_at, last_copied_at, uses)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, 1)",
                    params![
                        text,
                        text.len() as i64,
                        fingerprint(text),
                        app.and_then(|a| a.bundle_id.as_deref()),
                        app.map(|a| a.name.as_str()),
                        now.0,
                    ],
                )?;
                Captured {
                    id: ItemId(tx.last_insert_rowid()),
                    is_new: true,
                }
            }
        };
        tx.commit()?;
        Ok(Some(captured))
    }

    /// Les `limit` Éléments les plus récemment copiés, du plus récent au plus ancien,
    /// avec au plus les `max_chars` premiers caractères de leur texte : le Panneau n'a
    /// pas besoin de tout lire pour s'ouvrir vite.
    pub fn recent(&self, limit: usize, max_chars: usize) -> Result<Vec<Item>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, substr(text, 1, ?2), byte_size, app_bundle_id, app_name,
             first_copied_at, last_copied_at, uses
             FROM items ORDER BY last_copied_at DESC, id DESC LIMIT ?1",
        )?;
        let items = stmt
            .query_map(params![limit as i64, max_chars as i64], read_item)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    /// Prépare le collage de l'Élément `id` : renvoie son texte complet, le remonte en
    /// tête et augmente ses Utilisations. L'App source reste celle de la dernière copie.
    /// Renvoie `None` si l'Élément n'existe plus.
    pub fn use_for_paste(&mut self, id: ItemId, now: Timestamp) -> Result<Option<String>> {
        let tx = self.conn.transaction()?;
        let item = tx
            .query_row(
                &format!("SELECT {ITEM_COLUMNS} FROM items WHERE id = ?1"),
                [id.0],
                read_item,
            )
            .optional()?;
        let Some(item) = item else {
            return Ok(None);
        };
        // Comme une copie, un collage passe devant tout, même si l'horloge a reculé.
        let newest: i64 = tx.query_row("SELECT MAX(last_copied_at) FROM items", [], |row| {
            row.get(0)
        })?;
        let now = Timestamp(now.0.max(newest + 1));
        let text = item.text.clone();
        let item = item.recopied(None, now);
        tx.execute(
            "UPDATE items SET last_copied_at = ?1, uses = ?2 WHERE id = ?3",
            params![item.last_copied_at.0, item.uses, item.id.0],
        )?;
        tx.commit()?;
        Ok(Some(text))
    }

    /// Vrai si l'icône de l'app `bundle_id` est déjà enregistrée.
    pub fn has_app_icon(&self, bundle_id: &str) -> Result<bool> {
        let found = self
            .conn
            .query_row(
                "SELECT 1 FROM app_icons WHERE bundle_id = ?1",
                [bundle_id],
                |_| Ok(()),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Enregistre (ou remplace) l'icône de l'app `bundle_id`, pour l'afficher même
    /// quand l'app n'est plus lancée.
    pub fn save_app_icon(&self, bundle_id: &str, icon: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT INTO app_icons (bundle_id, icon) VALUES (?1, ?2)
             ON CONFLICT (bundle_id) DO UPDATE SET icon = excluded.icon",
            params![bundle_id, icon],
        )?;
        Ok(())
    }

    /// Toutes les icônes d'apps enregistrées, par identifiant de bundle.
    pub fn app_icons(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT bundle_id, icon FROM app_icons ORDER BY bundle_id")?;
        let icons = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(icons)
    }

    fn init(mut conn: Connection) -> Result<Store> {
        // Une autre instance qui écrit au même moment fait attendre, pas échouer.
        conn.busy_timeout(Duration::from_secs(2))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
             INSERT OR IGNORE INTO meta (key, value) VALUES ('schema_version', 1);",
        )?;
        migrate(&mut conn)?;
        Ok(Store { conn })
    }
}

/// Fait passer la base de sa version à [`SCHEMA_VERSION`], une étape à la fois.
fn migrate(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction()?;
    let version: u32 = tx.query_row(
        "SELECT value FROM meta WHERE key = 'schema_version'",
        [],
        |row| row.get(0),
    )?;
    if version > SCHEMA_VERSION {
        anyhow::bail!(
            "base de version {version}, plus récente que cette version de pasty ({SCHEMA_VERSION})"
        );
    }
    if version < 2 {
        tx.execute_batch(
            "CREATE TABLE items (
                 id INTEGER PRIMARY KEY,
                 text TEXT NOT NULL,
                 byte_size INTEGER NOT NULL,
                 fingerprint INTEGER NOT NULL,
                 app_bundle_id TEXT,
                 app_name TEXT,
                 first_copied_at INTEGER NOT NULL,
                 last_copied_at INTEGER NOT NULL,
                 uses INTEGER NOT NULL
             );
             CREATE INDEX items_by_fingerprint ON items (fingerprint);
             CREATE INDEX items_by_recency ON items (last_copied_at DESC, id DESC);
             CREATE TABLE app_icons (bundle_id TEXT PRIMARY KEY, icon BLOB NOT NULL);",
        )?;
    }
    tx.execute(
        "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
        [SCHEMA_VERSION],
    )?;
    tx.commit()?;
    Ok(())
}

const ITEM_COLUMNS: &str =
    "id, text, byte_size, app_bundle_id, app_name, first_copied_at, last_copied_at, uses";

fn read_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    let bundle_id: Option<String> = row.get(3)?;
    let name: Option<String> = row.get(4)?;
    Ok(Item {
        id: ItemId(row.get(0)?),
        text: row.get(1)?,
        byte_size: row.get(2)?,
        app: name.map(|name| AppSource { bundle_id, name }),
        first_copied_at: Timestamp(row.get(5)?),
        last_copied_at: Timestamp(row.get(6)?),
        uses: row.get(7)?,
    })
}

/// L'Élément dont le texte est exactement `text`, s'il existe. L'empreinte réduit la
/// recherche ; l'égalité du texte tranche les collisions.
fn find_by_text(tx: &Transaction<'_>, text: &str) -> Result<Option<Item>> {
    let item = tx
        .query_row(
            &format!("SELECT {ITEM_COLUMNS} FROM items WHERE fingerprint = ?1 AND text = ?2"),
            params![fingerprint(text), text],
            read_item,
        )
        .optional()?;
    Ok(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn safari() -> AppSource {
        AppSource {
            bundle_id: Some("com.apple.Safari".into()),
            name: "Safari".into(),
        }
    }

    fn notes() -> AppSource {
        AppSource {
            bundle_id: Some("com.apple.Notes".into()),
            name: "Notes".into(),
        }
    }

    #[test]
    fn in_memory_store_is_at_the_current_schema_version() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    }

    #[test]
    fn reopening_a_file_store_keeps_the_schema_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("pasty.sqlite");
        assert_eq!(Store::open(&path).unwrap().schema_version().unwrap(), 2);
        assert_eq!(Store::open(&path).unwrap().schema_version().unwrap(), 2);
    }

    #[test]
    fn a_version_1_database_is_migrated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
             INSERT INTO meta (key, value) VALUES ('schema_version', 1);",
        )
        .unwrap();
        drop(conn);
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), 2);
        store.capture_text("x", None, Timestamp(1)).unwrap();
        assert_eq!(store.recent(10, 100).unwrap().len(), 1);
    }

    #[test]
    fn a_newer_database_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        Store::open(&path).unwrap();
        Connection::open(&path)
            .unwrap()
            .execute(
                "UPDATE meta SET value = 99 WHERE key = 'schema_version'",
                [],
            )
            .unwrap();
        assert!(Store::open(&path).is_err());
    }

    #[test]
    fn captured_text_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        let captured = store
            .capture_text("Bonjour", Some(&safari()), Timestamp(1_000))
            .unwrap()
            .unwrap();
        assert!(captured.is_new);
        drop(store);

        let items = Store::open(&path).unwrap().recent(10, 100).unwrap();
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.id, captured.id);
        assert_eq!(item.text, "Bonjour");
        assert_eq!(item.app, Some(safari()));
        assert_eq!(item.first_copied_at, Timestamp(1_000));
        assert_eq!(item.last_copied_at, Timestamp(1_000));
        assert_eq!(item.uses, 1);
    }

    #[test]
    fn recopying_the_same_text_moves_it_up_without_a_duplicate() {
        let mut store = Store::open_in_memory().unwrap();
        let first = store
            .capture_text("Bonjour", Some(&safari()), Timestamp(1_000))
            .unwrap()
            .unwrap();
        store.capture_text("Autre", None, Timestamp(2_000)).unwrap();
        let again = store
            .capture_text("Bonjour", Some(&notes()), Timestamp(3_600_000))
            .unwrap()
            .unwrap();
        assert_eq!(
            again,
            Captured {
                id: first.id,
                is_new: false
            }
        );

        let items = store.recent(10, 100).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "Bonjour");
        assert_eq!(items[0].uses, 2);
        assert_eq!(items[0].app, Some(notes()));
        assert_eq!(items[0].first_copied_at, Timestamp(1_000));
        assert_eq!(items[0].last_copied_at, Timestamp(3_600_000));
        assert_eq!(items[1].text, "Autre");
        assert_eq!(items[1].app, None);
    }

    #[test]
    fn texts_differing_by_case_or_spacing_are_distinct_items() {
        let mut store = Store::open_in_memory().unwrap();
        for (i, text) in ["Bonjour", "bonjour", "Bonjour "].iter().enumerate() {
            let captured = store.capture_text(text, None, Timestamp(i as i64)).unwrap();
            assert!(captured.unwrap().is_new);
        }
        assert_eq!(store.recent(10, 100).unwrap().len(), 3);
    }

    #[test]
    fn a_fingerprint_collision_does_not_merge_different_texts() {
        let mut store = Store::open_in_memory().unwrap();
        store.capture_text("un", None, Timestamp(1)).unwrap();
        // Simule une collision : un autre texte avec la même empreinte.
        store
            .conn
            .execute("UPDATE items SET fingerprint = ?1", [fingerprint("deux")])
            .unwrap();
        let captured = store
            .capture_text("deux", None, Timestamp(2))
            .unwrap()
            .unwrap();
        assert!(captured.is_new);
        assert_eq!(store.recent(10, 100).unwrap().len(), 2);
    }

    #[test]
    fn recent_reads_only_the_start_of_long_texts_but_keeps_their_size() {
        let mut store = Store::open_in_memory().unwrap();
        let long = "é".repeat(5_000);
        store.capture_text(&long, None, Timestamp(1)).unwrap();
        let item = &store.recent(10, 100).unwrap()[0];
        assert_eq!(item.text, "é".repeat(100));
        assert_eq!(item.byte_size, 10_000);
        assert!(item.is_excerpt());
        // La déduplication compare toujours le texte complet.
        let again = store
            .capture_text(&long, None, Timestamp(2))
            .unwrap()
            .unwrap();
        assert!(!again.is_new);
    }

    #[test]
    fn a_recopy_moves_to_the_top_even_if_the_clock_went_back() {
        let mut store = Store::open_in_memory().unwrap();
        store
            .capture_text("ancien", None, Timestamp(1_000))
            .unwrap();
        store
            .capture_text("récent", None, Timestamp(5_000))
            .unwrap();
        store
            .capture_text("ancien", None, Timestamp(3_000))
            .unwrap();
        let items = store.recent(10, 100).unwrap();
        assert_eq!(items[0].text, "ancien");
        assert_eq!(items[0].last_copied_at, Timestamp(5_001));
    }

    #[test]
    fn empty_text_is_not_captured() {
        let mut store = Store::open_in_memory().unwrap();
        assert_eq!(store.capture_text("", None, Timestamp(1)).unwrap(), None);
        assert!(store.recent(10, 100).unwrap().is_empty());
    }

    #[test]
    fn recent_is_ordered_newest_first_and_limited() {
        let mut store = Store::open_in_memory().unwrap();
        for i in 0..5 {
            store
                .capture_text(&format!("t{i}"), None, Timestamp(i))
                .unwrap();
        }
        let texts: Vec<_> = store
            .recent(3, 100)
            .unwrap()
            .into_iter()
            .map(|item| item.text)
            .collect();
        assert_eq!(texts, ["t4", "t3", "t2"]);
    }

    #[test]
    fn pasting_returns_the_full_text_moves_it_up_and_counts_a_use() {
        let mut store = Store::open_in_memory().unwrap();
        let long = "é".repeat(30_000);
        let pasted = store
            .capture_text(&long, Some(&safari()), Timestamp(1_000))
            .unwrap()
            .unwrap()
            .id;
        store
            .capture_text("récent", Some(&notes()), Timestamp(2_000))
            .unwrap();
        // Horloge qui recule : le collage passe quand même en tête.
        let text = store.use_for_paste(pasted, Timestamp(500)).unwrap();
        assert_eq!(text.as_deref(), Some(long.as_str()));
        let items = store.recent(10, 10).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, pasted);
        assert_eq!(items[0].uses, 2);
        assert_eq!(items[0].app, Some(safari()));
        assert_eq!(items[0].first_copied_at, Timestamp(1_000));
        assert!(items[0].last_copied_at > items[1].last_copied_at);
    }

    #[test]
    fn pasting_a_missing_item_returns_nothing() {
        let mut store = Store::open_in_memory().unwrap();
        assert_eq!(store.use_for_paste(ItemId(42), Timestamp(1)).unwrap(), None);
    }

    #[test]
    fn app_icons_are_saved_replaced_and_listed() {
        let store = Store::open_in_memory().unwrap();
        assert!(!store.has_app_icon("com.apple.Safari").unwrap());
        store.save_app_icon("com.apple.Safari", &[1, 2]).unwrap();
        store.save_app_icon("com.apple.Safari", &[3]).unwrap();
        store.save_app_icon("com.apple.Notes", &[4]).unwrap();
        assert!(store.has_app_icon("com.apple.Safari").unwrap());
        assert_eq!(
            store.app_icons().unwrap(),
            vec![
                ("com.apple.Notes".to_string(), vec![4]),
                ("com.apple.Safari".to_string(), vec![3]),
            ]
        );
    }
}
