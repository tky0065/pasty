//! Persistance SQLite locale de l'Historique (ADR 0003).

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result};
use pasty_core::{
    AppSource, Exemption, Item, ItemId, ItemType, PasteFormat, Representation, RetentionCandidate,
    RetentionPeriod, RetentionPolicy, Timestamp, content_fingerprint, detect_item_type,
    is_capturable, items_to_delete, same_representations,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

/// Version du schéma que ce code sait lire et écrire.
const SCHEMA_VERSION: u32 = 5;

/// Dossier des Représentations binaires, à côté de la base (ADR 0003).
const BINARIES_DIR: &str = "binaries";

/// Clés des préférences de Rétention.
const RETENTION_PERIOD_KEY: &str = "retention_period";
const SIZE_CAP_KEY: &str = "size_cap";

/// Base locale de pasty.
pub struct Store {
    conn: Connection,
    /// Dossier des binaires ; `None` pour une base en mémoire.
    binaries_dir: Option<PathBuf>,
}

/// Résultat d'une Capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Captured {
    pub id: ItemId,
    /// Faux quand un Élément identique existait déjà : il est remonté en tête.
    pub is_new: bool,
}

/// Ce qu'il faut remettre dans le presse-papiers pour coller un Élément.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pasted {
    /// Le texte brut complet.
    pub text: String,
    /// Les autres Représentations (RTF, HTML…) ; aucune pour Coller sans mise en forme.
    pub representations: Vec<Representation>,
    /// Élément sensible : le presse-papiers doit le signaler comme confidentiel.
    pub sensitive: bool,
}

/// Ce que l'utilisateur vient de copier.
#[derive(Debug, Clone, Copy)]
pub struct CopiedContent<'a> {
    /// La Représentation texte brut.
    pub text: &'a str,
    /// Les autres Représentations gardées (RTF, HTML, URL), sans le texte brut.
    pub representations: &'a [Representation],
    pub app: Option<&'a AppSource>,
    /// Copie signalée confidentielle : Élément sensible.
    pub sensitive: bool,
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
        let binaries_dir = path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(BINARIES_DIR);
        Self::init(conn, Some(binaries_dir))
    }

    /// Ouvre une base en mémoire, pour les tests. Elle ne peut pas garder de binaires.
    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?, None)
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

    /// Enregistre un texte copié ordinaire (voir [`Store::capture_text_marked`]).
    pub fn capture_text(
        &mut self,
        text: &str,
        app: Option<&AppSource>,
        now: Timestamp,
    ) -> Result<Option<Captured>> {
        self.capture_text_marked(text, app, false, now)
    }

    /// Enregistre un texte brut copié seul, Élément sensible si `sensitive` (voir
    /// [`Store::capture`]).
    pub fn capture_text_marked(
        &mut self,
        text: &str,
        app: Option<&AppSource>,
        sensitive: bool,
        now: Timestamp,
    ) -> Result<Option<Captured>> {
        self.capture(
            CopiedContent {
                text,
                representations: &[],
                app,
                sensitive,
            },
            now,
        )
    }

    /// Enregistre une copie et toutes ses Représentations, avec son Type d'élément. Une
    /// copie identique (texte brut et toutes les autres Représentations) déjà présente
    /// n'est pas dupliquée : l'Élément existant remonte en tête, ses Utilisations
    /// augmentent, et il devient sensible si cette copie l'est. Renvoie `None` pour une
    /// copie qui ne mérite pas de Capture (texte vide).
    pub fn capture(&mut self, copy: CopiedContent<'_>, now: Timestamp) -> Result<Option<Captured>> {
        let CopiedContent {
            text,
            representations,
            app,
            sensitive,
        } = copy;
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
        let captured = match find_identical(&tx, text, representations)? {
            Some(existing) => {
                let item = existing.recopied(app.cloned(), sensitive, now);
                tx.execute(
                    "UPDATE items SET app_bundle_id = ?1, app_name = ?2, last_copied_at = ?3,
                     uses = ?4, sensitive = ?5 WHERE id = ?6",
                    params![
                        item.app.as_ref().and_then(|a| a.bundle_id.as_deref()),
                        item.app.as_ref().map(|a| a.name.as_str()),
                        item.last_copied_at.0,
                        item.uses,
                        item.sensitive,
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
                     first_copied_at, last_copied_at, uses, sensitive, item_type)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, 1, ?7, ?8)",
                    params![
                        text,
                        text.len() as i64,
                        content_fingerprint(text, representations),
                        app.and_then(|a| a.bundle_id.as_deref()),
                        app.map(|a| a.name.as_str()),
                        now.0,
                        sensitive,
                        detect_item_type(text, representations).key(),
                    ],
                )?;
                let id = ItemId(tx.last_insert_rowid());
                {
                    let mut insert = tx.prepare_cached(
                        "INSERT OR REPLACE INTO item_representations (item_id, uti, data)
                         VALUES (?1, ?2, ?3)",
                    )?;
                    for rep in representations {
                        insert.execute(params![id.0, rep.uti, rep.data])?;
                    }
                }
                Captured { id, is_new: true }
            }
        };
        tx.commit()?;
        Ok(Some(captured))
    }

    /// Les `limit` Éléments les plus récemment copiés, du plus récent au plus ancien,
    /// avec au plus les `max_chars` premiers caractères de leur texte : le Panneau n'a
    /// pas besoin de tout lire pour s'ouvrir vite.
    pub fn recent(&self, limit: usize, max_chars: usize) -> Result<Vec<Item>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT id, substr(text, 1, ?2), byte_size, app_bundle_id, app_name,
             first_copied_at, last_copied_at, uses, sensitive, item_type, {EXTRA_SIZE}
             FROM items ORDER BY last_copied_at DESC, id DESC LIMIT ?1"
        ))?;
        let items = stmt
            .query_map(params![limit as i64, max_chars as i64], read_item)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    /// Les Représentations de l'Élément `id` autres que le texte brut (RTF, HTML…), pour
    /// l'aperçu : aucune s'il n'en a pas ou s'il n'existe plus.
    pub fn representations(&self, id: ItemId) -> Result<Vec<Representation>> {
        read_representations(&self.conn, id)
    }

    /// Prépare le collage de l'Élément `id` : renvoie son texte complet, ses autres
    /// Représentations (aucune en [`PasteFormat::Plain`]) et s'il est sensible, le
    /// remonte en tête et augmente ses Utilisations. L'App source reste celle de la
    /// dernière copie. Renvoie `None` si l'Élément n'existe plus.
    pub fn use_for_paste(
        &mut self,
        id: ItemId,
        format: PasteFormat,
        now: Timestamp,
    ) -> Result<Option<Pasted>> {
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
        let representations = match format {
            PasteFormat::Original => read_representations(&tx, id)?,
            PasteFormat::Plain => Vec::new(),
        };
        let pasted = Pasted {
            text: item.text.clone(),
            representations,
            sensitive: item.sensitive,
        };
        let item = item.recopied(None, false, now);
        tx.execute(
            "UPDATE items SET last_copied_at = ?1, uses = ?2 WHERE id = ?3",
            params![item.last_copied_at.0, item.uses, item.id.0],
        )?;
        tx.commit()?;
        Ok(Some(pasted))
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

    /// Réglages de la Rétention enregistrés ; les valeurs par défaut (1 mois, 2 Go)
    /// pour ce qui manque ou ne se lit pas.
    pub fn retention_policy(&self) -> Result<RetentionPolicy> {
        let default = RetentionPolicy::default();
        let period = self
            .preference(RETENTION_PERIOD_KEY)?
            .and_then(|key| RetentionPeriod::from_key(&key))
            .unwrap_or(default.period);
        let size_cap = self
            .preference(SIZE_CAP_KEY)?
            .and_then(|value| value.parse().ok())
            .unwrap_or(default.size_cap);
        Ok(RetentionPolicy { period, size_cap })
    }

    /// Enregistre les réglages de la Rétention (pour les Réglages, #13). Ils
    /// s'appliquent au prochain passage de [`Store::apply_retention`].
    pub fn set_retention_policy(&mut self, policy: RetentionPolicy) -> Result<()> {
        let tx = self.conn.transaction()?;
        set_preference(&tx, RETENTION_PERIOD_KEY, policy.period.key())?;
        set_preference(&tx, SIZE_CAP_KEY, &policy.size_cap.to_string())?;
        tx.commit()?;
        Ok(())
    }

    /// Enregistre une Représentation binaire de l'Élément `item` dans un fichier du
    /// dossier des binaires. Elle compte dans la taille de l'Élément et disparaît
    /// avec lui. Renvoie le chemin du fichier.
    pub fn attach_binary(&mut self, item: ItemId, bytes: &[u8]) -> Result<PathBuf> {
        let dir = self
            .binaries_dir
            .clone()
            .context("une base en mémoire ne garde pas de binaires")?;
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("création du dossier {}", dir.display()))?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO item_binaries (item_id, byte_size) VALUES (?1, ?2)",
            params![item.0, bytes.len() as i64],
        )
        .with_context(|| format!("binaire d'un Élément inconnu ({})", item.0))?;
        let path = binary_path(&dir, tx.last_insert_rowid());
        std::fs::write(&path, bytes)
            .with_context(|| format!("écriture du binaire {}", path.display()))?;
        if let Err(error) = tx.commit() {
            let _ = std::fs::remove_file(&path);
            return Err(error.into());
        }
        Ok(path)
    }

    /// Chemins des fichiers binaires de l'Élément `item`.
    pub fn binary_paths(&self, item: ItemId) -> Result<Vec<PathBuf>> {
        let Some(dir) = self.binaries_dir.as_deref() else {
            return Ok(Vec::new());
        };
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id FROM item_binaries WHERE item_id = ?1 ORDER BY id")?;
        let paths = stmt
            .query_map([item.0], |row| row.get::<_, i64>(0))?
            .map(|id| id.map(|id| binary_path(dir, id)))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(paths)
    }

    /// Taille totale de l'Historique (textes, autres Représentations et binaires), en
    /// octets.
    pub fn total_size(&self) -> Result<u64> {
        let size: i64 = self.conn.query_row(
            "SELECT COALESCE((SELECT SUM(byte_size) FROM items), 0)
                  + COALESCE((SELECT SUM(length(data)) FROM item_representations), 0)
                  + COALESCE((SELECT SUM(byte_size) FROM item_binaries), 0)",
            [],
            |row| row.get(0),
        )?;
        Ok(size.max(0) as u64)
    }

    /// Applique la Rétention enregistrée à l'instant `now` : supprime les Éléments
    /// trop anciens (Éléments sensibles de plus de 24 h compris) puis les plus anciens
    /// tant que le plafond est dépassé, avec leurs binaires. Épingles et Collections
    /// sont épargnées. Renvoie le nombre d'Éléments supprimés.
    pub fn apply_retention(&mut self, now: Timestamp) -> Result<usize> {
        let policy = self.retention_policy()?;
        let doomed = items_to_delete(&self.retention_candidates()?, policy, now);
        self.delete_items(&doomed)
    }

    /// « Effacer l'historique » : supprime tous les Éléments et leurs binaires, sauf
    /// les Épingles et les Collections. La confirmation revient à l'interface (#12).
    /// Renvoie le nombre d'Éléments supprimés.
    pub fn clear_history(&mut self) -> Result<usize> {
        let doomed: Vec<ItemId> = self
            .retention_candidates()?
            .into_iter()
            .filter(|candidate| !candidate.exemption.is_exempt())
            .map(|candidate| candidate.id)
            .collect();
        self.delete_items(&doomed)
    }

    /// Ce que la Rétention doit savoir de chaque Élément.
    fn retention_candidates(&self) -> Result<Vec<RetentionCandidate>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT id, last_copied_at,
                    byte_size + {EXTRA_SIZE} + COALESCE(
                        (SELECT SUM(b.byte_size) FROM item_binaries b WHERE b.item_id = items.id),
                        0),
                    pinned_at IS NOT NULL, collection_id IS NOT NULL, sensitive
             FROM items"
        ))?;
        let candidates = stmt
            .query_map([], |row| {
                Ok(RetentionCandidate {
                    id: ItemId(row.get(0)?),
                    last_copied_at: Timestamp(row.get(1)?),
                    size: row.get::<_, i64>(2)?.max(0) as u64,
                    exemption: Exemption {
                        pinned: row.get(3)?,
                        in_collection: row.get(4)?,
                    },
                    sensitive: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(candidates)
    }

    /// Supprime ces Éléments et leurs binaires : les lignes dans une transaction, puis
    /// les fichiers une fois la suppression validée.
    fn delete_items(&mut self, ids: &[ItemId]) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.transaction()?;
        let mut binaries = Vec::new();
        let mut deleted = 0;
        {
            let mut select =
                tx.prepare_cached("SELECT id FROM item_binaries WHERE item_id = ?1")?;
            let mut delete_binaries =
                tx.prepare_cached("DELETE FROM item_binaries WHERE item_id = ?1")?;
            let mut delete_representations =
                tx.prepare_cached("DELETE FROM item_representations WHERE item_id = ?1")?;
            let mut delete_item = tx.prepare_cached("DELETE FROM items WHERE id = ?1")?;
            for id in ids {
                for binary in select.query_map([id.0], |row| row.get::<_, i64>(0))? {
                    binaries.push(binary?);
                }
                delete_binaries.execute([id.0])?;
                delete_representations.execute([id.0])?;
                deleted += delete_item.execute([id.0])?;
            }
        }
        tx.commit()?;
        if let Some(dir) = self.binaries_dir.as_deref() {
            for binary in binaries {
                let path = binary_path(dir, binary);
                match std::fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => {
                        eprintln!("pasty : binaire {} non supprimé : {error}", path.display());
                    }
                }
            }
        }
        Ok(deleted)
    }

    fn preference(&self, key: &str) -> Result<Option<String>> {
        let value = self
            .conn
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value)
    }

    fn init(mut conn: Connection, binaries_dir: Option<PathBuf>) -> Result<Store> {
        // Une autre instance qui écrit au même moment fait attendre, pas échouer.
        conn.busy_timeout(Duration::from_secs(2))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             -- Un Élément supprimé (secret de plus de 24 h) ne reste pas dans les pages
             -- libres du fichier.
             PRAGMA secure_delete = ON;
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
             INSERT OR IGNORE INTO meta (key, value) VALUES ('schema_version', 1);",
        )?;
        migrate(&mut conn)?;
        Ok(Store { conn, binaries_dir })
    }
}

fn set_preference(tx: &Transaction<'_>, key: &str, value: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO preferences (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// Fichier du binaire d'identifiant `id`.
fn binary_path(dir: &Path, id: i64) -> PathBuf {
    dir.join(format!("{id}.bin"))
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
    if version < 3 {
        // Épingles (#9) et Collections (#10) : la Rétention les épargne déjà.
        tx.execute_batch(
            "ALTER TABLE items ADD COLUMN pinned_at INTEGER;
             ALTER TABLE items ADD COLUMN collection_id INTEGER;
             -- AUTOINCREMENT : un identifiant, donc un nom de fichier, n'est jamais
             -- réutilisé après une suppression.
             CREATE TABLE item_binaries (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 item_id INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
                 byte_size INTEGER NOT NULL
             );
             CREATE INDEX item_binaries_by_item ON item_binaries (item_id);
             CREATE TABLE preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
    }
    if version < 4 {
        // Éléments sensibles (#14, ADR 0004).
        tx.execute_batch("ALTER TABLE items ADD COLUMN sensitive INTEGER NOT NULL DEFAULT 0;")?;
    }
    if version < 5 {
        // Représentations multiples et Type d'élément (#6). Les Éléments déjà en base
        // n'ont que leur texte brut : leur Type (lien, couleur) se déduit de lui.
        tx.execute_batch(
            "ALTER TABLE items ADD COLUMN item_type TEXT NOT NULL DEFAULT 'text';
             CREATE TABLE item_representations (
                 item_id INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
                 uti TEXT NOT NULL,
                 data BLOB NOT NULL,
                 PRIMARY KEY (item_id, uti)
             );",
        )?;
        let typed: Vec<(i64, ItemType)> = {
            let mut stmt = tx.prepare("SELECT id, text FROM items")?;
            stmt.query_map([], |row| {
                Ok((
                    row.get(0)?,
                    detect_item_type(&row.get::<_, String>(1)?, &[]),
                ))
            })?
            .filter(|row| !matches!(row, Ok((_, ItemType::Text))))
            .collect::<rusqlite::Result<_>>()?
        };
        let mut update = tx.prepare("UPDATE items SET item_type = ?1 WHERE id = ?2")?;
        for (id, item_type) in typed {
            update.execute(params![item_type.key(), id])?;
        }
    }
    tx.execute(
        "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
        [SCHEMA_VERSION],
    )?;
    tx.commit()?;
    Ok(())
}

/// Taille des Représentations d'un Élément autres que le texte brut, dans une requête
/// sur `items`.
const EXTRA_SIZE: &str = "COALESCE((SELECT SUM(length(r.data)) FROM item_representations r \
     WHERE r.item_id = items.id), 0)";

const ITEM_COLUMNS: &str = "id, text, byte_size, app_bundle_id, app_name, first_copied_at, \
     last_copied_at, uses, sensitive, item_type, \
     COALESCE((SELECT SUM(length(r.data)) FROM item_representations r \
     WHERE r.item_id = items.id), 0)";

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
        sensitive: row.get(8)?,
        item_type: ItemType::from_key(&row.get::<_, String>(9)?),
        extra_size: row.get::<_, i64>(10)?.max(0) as u64,
    })
}

fn read_representations(conn: &Connection, id: ItemId) -> Result<Vec<Representation>> {
    let mut stmt = conn.prepare_cached(
        "SELECT uti, data FROM item_representations WHERE item_id = ?1 ORDER BY uti",
    )?;
    let reps = stmt
        .query_map([id.0], |row| {
            Ok(Representation {
                uti: row.get(0)?,
                data: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(reps)
}

/// L'Élément dont le texte brut est exactement `text` et dont les autres
/// Représentations sont exactement `representations`, s'il existe. L'empreinte réduit
/// la recherche ; la comparaison de tout le contenu tranche les collisions.
fn find_identical(
    tx: &Transaction<'_>,
    text: &str,
    representations: &[Representation],
) -> Result<Option<Item>> {
    let candidates = {
        let mut stmt = tx.prepare_cached(&format!(
            "SELECT {ITEM_COLUMNS} FROM items WHERE fingerprint = ?1 AND text = ?2"
        ))?;
        stmt.query_map(
            params![content_fingerprint(text, representations), text],
            read_item,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for item in candidates {
        if same_representations(&read_representations(tx, item.id)?, representations) {
            return Ok(Some(item));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pasty_core::{HTML, RTF, URL, fingerprint};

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
        assert_eq!(
            Store::open(&path).unwrap().schema_version().unwrap(),
            SCHEMA_VERSION
        );
        assert_eq!(
            Store::open(&path).unwrap().schema_version().unwrap(),
            SCHEMA_VERSION
        );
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
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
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
        let text = store
            .use_for_paste(pasted, PasteFormat::Original, Timestamp(500))
            .unwrap()
            .unwrap();
        assert_eq!(text.text, long);
        assert!(!text.sensitive);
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
        assert_eq!(
            store
                .use_for_paste(ItemId(42), PasteFormat::Original, Timestamp(1))
                .unwrap(),
            None
        );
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

    const DAY: i64 = 24 * 60 * 60 * 1_000;
    const NOW: Timestamp = Timestamp(1_000 * DAY);

    fn capture(store: &mut Store, text: &str, days_ago: i64) -> ItemId {
        store
            .capture_text(text, None, Timestamp(NOW.0 - days_ago * DAY))
            .unwrap()
            .unwrap()
            .id
    }

    fn texts(store: &Store) -> Vec<String> {
        store
            .recent(100, 100)
            .unwrap()
            .into_iter()
            .map(|item| item.text)
            .collect()
    }

    fn pin(store: &Store, id: ItemId) {
        store
            .conn
            .execute("UPDATE items SET pinned_at = 1 WHERE id = ?1", [id.0])
            .unwrap();
    }

    fn put_in_collection(store: &Store, id: ItemId) {
        store
            .conn
            .execute("UPDATE items SET collection_id = 7 WHERE id = ?1", [id.0])
            .unwrap();
    }

    fn binary_rows(store: &Store) -> i64 {
        store
            .conn
            .query_row("SELECT COUNT(*) FROM item_binaries", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn a_version_2_database_file_is_migrated_without_loss() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        // Schéma tel qu'écrit par la version 2 (issue #3), avec des données.
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
             INSERT INTO meta (key, value) VALUES ('schema_version', 2);
             CREATE TABLE items (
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
             CREATE TABLE app_icons (bundle_id TEXT PRIMARY KEY, icon BLOB NOT NULL);
             INSERT INTO app_icons (bundle_id, icon) VALUES ('com.apple.Safari', x'0102');",
        )
        .unwrap();
        let old = NOW.0 - 40 * DAY;
        let recent = NOW.0 - DAY;
        for (id, text, at, uses) in [(1, "vieux", old, 3), (2, "récent", recent, 1)] {
            conn.execute(
                "INSERT INTO items VALUES (?1, ?2, ?3, ?4, 'com.apple.Safari', 'Safari',
                 ?5, ?5, ?6)",
                params![id, text, text.len() as i64, fingerprint(text), at, uses],
            )
            .unwrap();
        }
        drop(conn);

        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        let items = store.recent(10, 100).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "récent");
        assert_eq!(items[1].text, "vieux");
        assert_eq!(items[1].uses, 3);
        assert_eq!(items[1].app, Some(safari()));
        assert_eq!(items[1].first_copied_at, Timestamp(old));
        assert!(store.has_app_icon("com.apple.Safari").unwrap());
        assert_eq!(
            store.retention_policy().unwrap(),
            RetentionPolicy::default()
        );
        // La déduplication marche toujours sur les anciennes lignes.
        let again = store
            .capture_text("récent", None, Timestamp(NOW.0))
            .unwrap()
            .unwrap();
        assert!(!again.is_new);
        // Et la Rétention s'applique aux Éléments migrés.
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert_eq!(texts(&store), ["récent"]);
        drop(store);
        assert_eq!(
            Store::open(&path).unwrap().schema_version().unwrap(),
            SCHEMA_VERSION
        );
    }

    #[test]
    fn retention_preferences_default_then_persist() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        assert_eq!(
            store.retention_policy().unwrap(),
            RetentionPolicy::default()
        );
        let policy = RetentionPolicy {
            period: RetentionPeriod::OneWeek,
            size_cap: 500_000_000,
        };
        store.set_retention_policy(policy).unwrap();
        drop(store);
        assert_eq!(
            Store::open(&path).unwrap().retention_policy().unwrap(),
            policy
        );
    }

    #[test]
    fn unreadable_preferences_fall_back_to_the_defaults() {
        let store = Store::open_in_memory().unwrap();
        store
            .conn
            .execute_batch(
                "INSERT INTO preferences VALUES ('retention_period', 'year'), ('size_cap', 'beaucoup');",
            )
            .unwrap();
        assert_eq!(
            store.retention_policy().unwrap(),
            RetentionPolicy::default()
        );
    }

    #[test]
    fn an_item_older_than_a_month_is_deleted_with_its_binary() {
        // Scénario 8.
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let old = capture(&mut store, "vieux", 31);
        let pinned = capture(&mut store, "épinglé", 180);
        let recent = capture(&mut store, "récent", 2);
        pin(&store, pinned);
        let old_file = store.attach_binary(old, &[0; 64]).unwrap();
        let pinned_file = store.attach_binary(pinned, &[1; 32]).unwrap();
        let recent_file = store.attach_binary(recent, &[2; 16]).unwrap();
        assert!(old_file.exists());
        assert_eq!(store.binary_paths(old).unwrap(), vec![old_file.clone()]);

        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert_eq!(texts(&store), ["récent", "épinglé"]);
        assert!(!old_file.exists());
        assert!(store.binary_paths(old).unwrap().is_empty());
        assert!(pinned_file.exists());
        assert!(recent_file.exists());
        assert_eq!(binary_rows(&store), 2);
    }

    #[test]
    fn over_the_cap_the_oldest_items_go_with_their_binaries() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        store
            .set_retention_policy(RetentionPolicy {
                period: RetentionPeriod::Unlimited,
                size_cap: 250,
            })
            .unwrap();
        let oldest = capture(&mut store, "a", 3);
        let older = capture(&mut store, "b", 2);
        let newer = capture(&mut store, "c", 1);
        let files = [oldest, older, newer].map(|id| store.attach_binary(id, &[0; 99]).unwrap());
        // 3 × (1 + 99) = 300 octets pour un plafond de 250.
        assert_eq!(store.total_size().unwrap(), 300);

        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert_eq!(texts(&store), ["c", "b"]);
        assert!(!files[0].exists());
        assert!(files[1].exists() && files[2].exists());
        assert_eq!(store.total_size().unwrap(), 200);
        // Sous le plafond : plus rien ne part.
        assert_eq!(store.apply_retention(NOW).unwrap(), 0);
    }

    #[test]
    fn pinned_and_collected_items_survive_the_cap() {
        let mut store = Store::open_in_memory().unwrap();
        store
            .set_retention_policy(RetentionPolicy {
                period: RetentionPeriod::Unlimited,
                size_cap: 2,
            })
            .unwrap();
        let pinned = capture(&mut store, "p", 9);
        let collected = capture(&mut store, "k", 8);
        capture(&mut store, "x", 1);
        pin(&store, pinned);
        put_in_collection(&store, collected);
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert_eq!(texts(&store), ["k", "p"]);
    }

    #[test]
    fn clearing_the_history_keeps_only_pins_and_collections() {
        // Scénario 11, sans la confirmation (#12).
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        // Du plus ancien au plus récent : une Capture passe toujours devant les autres.
        let collected = capture(&mut store, "rangé", 6);
        let pinned = capture(&mut store, "épinglé", 5);
        capture(&mut store, "autre", 1);
        let plain = capture(&mut store, "simple", 0);
        pin(&store, pinned);
        put_in_collection(&store, collected);
        let plain_file = store.attach_binary(plain, &[0; 8]).unwrap();
        let pinned_file = store.attach_binary(pinned, &[0; 8]).unwrap();

        assert_eq!(store.clear_history().unwrap(), 2);
        assert_eq!(texts(&store), ["épinglé", "rangé"]);
        assert!(!plain_file.exists());
        assert!(pinned_file.exists());
        assert_eq!(binary_rows(&store), 1);
        // Un Historique déjà vide (hors exemptés) le reste.
        assert_eq!(store.clear_history().unwrap(), 0);
    }

    #[test]
    fn a_binary_file_already_gone_does_not_block_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let id = capture(&mut store, "x", 0);
        let file = store.attach_binary(id, &[0; 4]).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(store.clear_history().unwrap(), 1);
        assert!(texts(&store).is_empty());
        assert_eq!(binary_rows(&store), 0);
    }

    #[test]
    fn binaries_need_a_known_item_and_a_file_store() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        assert!(store.attach_binary(ItemId(42), &[0]).is_err());
        assert_eq!(binary_rows(&store), 0);
        let mut memory = Store::open_in_memory().unwrap();
        let id = capture(&mut memory, "x", 0);
        assert!(memory.attach_binary(id, &[0]).is_err());
    }

    #[test]
    fn a_deleted_binary_file_name_is_never_reused() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let first = capture(&mut store, "a", 1);
        let gone = store.attach_binary(first, &[0; 4]).unwrap();
        assert_eq!(store.clear_history().unwrap(), 1);
        let second = capture(&mut store, "b", 0);
        let fresh = store.attach_binary(second, &[1; 4]).unwrap();
        assert_ne!(fresh, gone);
    }

    #[test]
    fn unlimited_retention_still_applies_the_cap() {
        let mut store = Store::open_in_memory().unwrap();
        store
            .set_retention_policy(RetentionPolicy {
                period: RetentionPeriod::Unlimited,
                size_cap: 1,
            })
            .unwrap();
        capture(&mut store, "a", 4_000);
        capture(&mut store, "b", 3_000);
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert_eq!(texts(&store), ["b"]);
    }

    fn capture_sensitive(store: &mut Store, text: &str, hours_ago: i64) -> ItemId {
        store
            .capture_text_marked(text, None, true, Timestamp(NOW.0 - hours_ago * DAY / 24))
            .unwrap()
            .unwrap()
            .id
    }

    #[test]
    fn a_sensitive_copy_is_kept_flagged_and_pastes_its_full_text() {
        let mut store = Store::open_in_memory().unwrap();
        let secret = capture_sensitive(&mut store, "hunter2", 1);
        capture(&mut store, "ordinaire", 0);
        let items = store.recent(10, 100).unwrap();
        assert_eq!(
            items.iter().map(|item| item.sensitive).collect::<Vec<_>>(),
            [false, true]
        );
        let pasted = store
            .use_for_paste(secret, PasteFormat::Original, NOW)
            .unwrap()
            .unwrap();
        assert_eq!(
            pasted,
            Pasted {
                text: "hunter2".into(),
                representations: Vec::new(),
                sensitive: true
            }
        );
        assert!(store.recent(1, 100).unwrap()[0].sensitive);
    }

    #[test]
    fn recopying_as_sensitive_flags_the_existing_item_for_good() {
        let mut store = Store::open_in_memory().unwrap();
        capture(&mut store, "123456", 2);
        capture_sensitive(&mut store, "123456", 1);
        capture(&mut store, "123456", 0);
        let items = store.recent(10, 100).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].sensitive);
        assert_eq!(items[0].uses, 3);
    }

    #[test]
    fn a_sensitive_item_older_than_a_day_is_deleted_unless_pinned() {
        // Scénario 4, de bout en bout.
        // Une Capture passe toujours devant les précédentes : capturer du plus ancien
        // au plus récent.
        let mut store = Store::open_in_memory().unwrap();
        capture(&mut store, "ordinaire", 2);
        let pinned = capture_sensitive(&mut store, "secret épinglé", 30);
        pin(&store, pinned);
        capture_sensitive(&mut store, "vieux secret", 25);
        capture_sensitive(&mut store, "secret récent", 23);
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert_eq!(
            texts(&store),
            ["secret récent", "secret épinglé", "ordinaire"]
        );
    }

    #[test]
    fn pasting_a_sensitive_item_counts_as_a_copy_for_its_24_hours() {
        // Décision du plan : un collage remet le secret dans le presse-papiers, comme
        // une copie ; ses 24 h repartent de là.
        let mut store = Store::open_in_memory().unwrap();
        let secret = capture_sensitive(&mut store, "secret", 30);
        store
            .use_for_paste(
                secret,
                PasteFormat::Original,
                Timestamp(NOW.0 - 2 * DAY / 24),
            )
            .unwrap()
            .unwrap();
        assert_eq!(store.apply_retention(NOW).unwrap(), 0);
        assert_eq!(store.apply_retention(Timestamp(NOW.0 + DAY)).unwrap(), 1);
    }

    #[test]
    fn a_version_3_database_file_is_migrated_to_non_sensitive_items() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        capture(&mut store, "avant", 1);
        drop(store);
        // Retour au schéma 3 : sans la colonne `sensitive`.
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "ALTER TABLE items DROP COLUMN sensitive;
             ALTER TABLE items DROP COLUMN item_type;
             DROP TABLE item_representations;
             UPDATE meta SET value = 3 WHERE key = 'schema_version';",
        )
        .unwrap();
        drop(conn);

        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        let items = store.recent(10, 100).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "avant");
        assert!(!items[0].sensitive);
        capture_sensitive(&mut store, "après", 0);
        assert!(store.recent(1, 100).unwrap()[0].sensitive);
    }

    fn rtf(body: &str) -> Representation {
        Representation::new(RTF, format!(r"{{\rtf1 {body}}}").into_bytes())
    }

    fn capture_copy(
        store: &mut Store,
        text: &str,
        representations: &[Representation],
        at: i64,
    ) -> Captured {
        store
            .capture(
                CopiedContent {
                    text,
                    representations,
                    app: Some(&safari()),
                    sensitive: false,
                },
                Timestamp(at),
            )
            .unwrap()
            .unwrap()
    }

    #[test]
    fn every_representation_is_kept_and_pasted_back_unless_plain() {
        // Scénario 3 : un paragraphe mis en forme dans Pages.
        let mut store = Store::open_in_memory().unwrap();
        let reps = [
            rtf(r"Le \b gras\b0"),
            Representation::new(HTML, b"<p>Le <b>gras</b></p>".to_vec()),
        ];
        let id = capture_copy(&mut store, "Le gras", &reps, 1_000).id;
        let item = &store.recent(10, 100).unwrap()[0];
        assert_eq!(item.item_type, ItemType::RichText);
        assert_eq!(item.byte_size, 7);
        let extra = (reps[0].data.len() + reps[1].data.len()) as u64;
        assert_eq!(item.extra_size, extra);
        assert_eq!(item.total_size(), 7 + extra);
        assert_eq!(store.total_size().unwrap(), 7 + extra);
        // Lues dans l'ordre de leur type : HTML puis RTF.
        let expected = vec![reps[1].clone(), reps[0].clone()];
        assert_eq!(store.representations(id).unwrap(), expected);

        let pasted = store
            .use_for_paste(id, PasteFormat::Original, Timestamp(2_000))
            .unwrap()
            .unwrap();
        assert_eq!(pasted.text, "Le gras");
        assert_eq!(pasted.representations, expected);
        let plain = store
            .use_for_paste(id, PasteFormat::Plain, Timestamp(3_000))
            .unwrap()
            .unwrap();
        assert_eq!(plain.text, "Le gras");
        assert!(plain.representations.is_empty());
        // Coller sans mise en forme ne retire rien à l'Élément.
        assert_eq!(store.representations(id).unwrap(), expected);
        assert_eq!(store.recent(1, 100).unwrap()[0].uses, 3);
    }

    #[test]
    fn deduplication_compares_every_representation() {
        let mut store = Store::open_in_memory().unwrap();
        let bold = rtf(r"\b x");
        let italic = rtf(r"\i x");
        let html = Representation::new(HTML, b"<b>x</b>".to_vec());
        let first = capture_copy(&mut store, "x", &[bold.clone(), html.clone()], 1_000);
        // Mêmes Représentations, autre ordre : le même Élément remonte.
        let again = capture_copy(&mut store, "x", &[html.clone(), bold.clone()], 2_000);
        assert_eq!(again.id, first.id);
        assert!(!again.is_new);
        // Même texte brut, autre mise en forme, ou sans mise en forme : autres Éléments.
        assert!(capture_copy(&mut store, "x", &[italic], 3_000).is_new);
        assert!(capture_copy(&mut store, "x", &[bold.clone()], 4_000).is_new);
        let plain = capture_copy(&mut store, "x", &[], 5_000);
        assert!(plain.is_new);
        assert_eq!(store.recent(10, 100).unwrap().len(), 4);
        // Le texte brut seul se déduplique toujours avec lui-même.
        assert_eq!(
            store
                .capture_text("x", None, Timestamp(6_000))
                .unwrap()
                .unwrap()
                .id,
            plain.id
        );
        assert_eq!(store.recent(10, 100).unwrap()[0].uses, 2);
    }

    #[test]
    fn links_and_colors_get_their_type() {
        let mut store = Store::open_in_memory().unwrap();
        let url = Representation::new(URL, b"https://www.apple.com/fr/".to_vec());
        capture_copy(&mut store, "https://www.apple.com/fr/", &[url], 1_000);
        capture_copy(&mut store, "#FF5733", &[rtf("#FF5733")], 2_000);
        capture_copy(&mut store, "Bonjour", &[], 3_000);
        let types: Vec<ItemType> = store
            .recent(10, 100)
            .unwrap()
            .iter()
            .map(|item| item.item_type)
            .collect();
        assert_eq!(types, [ItemType::Text, ItemType::Color, ItemType::Link]);
    }

    #[test]
    fn representations_go_with_their_item() {
        let mut store = Store::open_in_memory().unwrap();
        let id = capture_copy(&mut store, "vieux", &[rtf("vieux")], NOW.0 - 40 * DAY).id;
        capture_copy(&mut store, "récent", &[rtf("récent")], NOW.0);
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert!(store.representations(id).unwrap().is_empty());
        let rows: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM item_representations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn rich_representations_count_against_the_size_cap() {
        let mut store = Store::open_in_memory().unwrap();
        let big = Representation::new(HTML, vec![b'x'; 1_000]);
        capture_copy(&mut store, "a", &[big], NOW.0 - 2 * DAY);
        capture_copy(&mut store, "b", &[], NOW.0 - DAY);
        store
            .set_retention_policy(RetentionPolicy {
                period: RetentionPeriod::Unlimited,
                size_cap: 500,
            })
            .unwrap();
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert_eq!(texts(&store), ["b"]);
    }

    #[test]
    fn a_sensitive_rich_copy_pastes_all_its_representations() {
        let mut store = Store::open_in_memory().unwrap();
        let reps = [rtf("s3cret")];
        let id = store
            .capture(
                CopiedContent {
                    text: "s3cret",
                    representations: &reps,
                    app: None,
                    sensitive: true,
                },
                NOW,
            )
            .unwrap()
            .unwrap()
            .id;
        let pasted = store
            .use_for_paste(id, PasteFormat::Original, NOW)
            .unwrap()
            .unwrap();
        assert!(pasted.sensitive);
        assert_eq!(pasted.representations, reps);
        let plain = store
            .use_for_paste(id, PasteFormat::Plain, NOW)
            .unwrap()
            .unwrap();
        assert!(plain.sensitive);
    }

    #[test]
    fn a_version_4_database_file_gets_item_types() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        for (text, at) in [("https://example.com/x", 1), ("#ABC", 2), ("texte", 3)] {
            store.capture_text(text, None, Timestamp(at)).unwrap();
        }
        drop(store);
        // Retour au schéma 4 : sans Type ni Représentations.
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "ALTER TABLE items DROP COLUMN item_type;
             DROP TABLE item_representations;
             UPDATE meta SET value = 4 WHERE key = 'schema_version';",
        )
        .unwrap();
        drop(conn);

        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        let types: Vec<(String, ItemType)> = store
            .recent(10, 100)
            .unwrap()
            .into_iter()
            .map(|item| (item.text, item.item_type))
            .collect();
        assert_eq!(
            types,
            [
                ("texte".to_owned(), ItemType::Text),
                ("#ABC".to_owned(), ItemType::Color),
                ("https://example.com/x".to_owned(), ItemType::Link),
            ]
        );
        // Un texte déjà en base se déduplique toujours.
        let again = store
            .capture_text("texte", None, Timestamp(9))
            .unwrap()
            .unwrap();
        assert!(!again.is_new);
    }
}
