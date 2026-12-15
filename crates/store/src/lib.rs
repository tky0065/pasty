//! Persistance SQLite locale de l'Historique (ADR 0003).

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result};
use pasty_core::{
    AppSource, Collection, CollectionId, Exemption, ImageFiles, Item, ItemId, ItemKind,
    PasteFormat, Representation, RetentionCandidate, RetentionPeriod, RetentionPolicy, Thumbnail,
    Timestamp, collection_name, content_fingerprint, detect_item_type, find_by_name, fingerprint,
    fingerprint_bytes, is_capturable, items_to_delete, join_paths, keeps_binary,
    same_representations,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

/// Version du schéma que ce code sait lire et écrire.
const SCHEMA_VERSION: u32 = 7;

/// Dossier des Représentations binaires, à côté de la base (ADR 0003).
const BINARIES_DIR: &str = "binaries";

/// Rôle d'un binaire : l'image copiée, ou sa vignette.
const CONTENT_ROLE: &str = "content";
const THUMBNAIL_ROLE: &str = "thumbnail";

/// Type uniforme des vignettes, toujours en PNG.
const PNG_TYPE: &str = "public.png";

/// Clés des préférences de Rétention.
const RETENTION_PERIOD_KEY: &str = "retention_period";
const SIZE_CAP_KEY: &str = "size_cap";

/// Clé du raccourci global choisi dans les Réglages (texte `cmd+shift+v`).
const SHORTCUT_KEY: &str = "panel_shortcut";

/// Issue d'un renommage de Collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rename {
    /// La Collection porte désormais ce nom (nettoyé).
    Renamed(Collection),
    /// Le nom tapé ne contient rien.
    EmptyName,
    /// Une autre Collection porte déjà ce nom, à la casse près.
    NameTaken,
    /// La Collection n'existe plus.
    Missing,
}

/// Base locale de pasty.
pub struct Store {
    conn: Connection,
    /// Dossier des binaires ; `None` pour une base en mémoire.
    binaries_dir: Option<PathBuf>,
}

/// Une image copiée, prête à être enregistrée.
#[derive(Debug, Clone, Copy)]
pub struct NewImage<'a> {
    /// L'image telle que copiée.
    pub bytes: &'a [u8],
    /// Son type uniforme (`public.png`, `public.tiff`), pour la recoller telle quelle.
    pub uti: &'a str,
    /// Sa vignette, si elle a pu être décodée.
    pub thumbnail: Option<&'a Thumbnail>,
    /// Le texte copié avec elle (adresse de l'image), éventuellement vide.
    pub text: &'a str,
    /// Copie signalée confidentielle : Élément sensible.
    pub sensitive: bool,
}

/// Contenu d'un Élément à remettre dans le presse-papiers, selon son Type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteContent {
    /// Le texte complet.
    Text(String),
    /// Le texte complet et ses autres Représentations (RTF, HTML…) : la mise en forme
    /// d'origine.
    RichText {
        text: String,
        representations: Vec<Representation>,
    },
    /// Les fichiers référencés.
    Files(Vec<PathBuf>),
    /// L'image (fichier du dossier des binaires et son type uniforme), avec son texte.
    Image {
        path: PathBuf,
        uti: String,
        text: String,
    },
}

/// Un texte que l'utilisateur vient de copier, avec ses autres Représentations.
#[derive(Debug, Clone, Copy)]
pub struct CopiedText<'a> {
    /// La Représentation texte brut.
    pub text: &'a str,
    /// Les autres Représentations gardées (RTF, HTML, URL), sans le texte brut.
    pub representations: &'a [Representation],
    pub app: Option<&'a AppSource>,
    /// Copie signalée confidentielle : Élément sensible.
    pub sensitive: bool,
}

/// Une image dont le texte reste à lire (OCR), désignée par son fichier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageToRead {
    pub item: ItemId,
    /// Le fichier de l'image, dans le dossier des binaires.
    pub file: PathBuf,
    /// Identifiant du binaire, jamais réutilisé : il distingue cette image d'une
    /// nouvelle qui reprendrait l'identifiant d'Élément d'une image supprimée.
    binary: i64,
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
    /// Le contenu à remettre.
    pub content: PasteContent,
    /// Élément sensible : le presse-papiers doit le signaler comme confidentiel.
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
    /// [`Store::capture_rich_text`]).
    pub fn capture_text_marked(
        &mut self,
        text: &str,
        app: Option<&AppSource>,
        sensitive: bool,
        now: Timestamp,
    ) -> Result<Option<Captured>> {
        self.capture_rich_text(
            CopiedText {
                text,
                representations: &[],
                app,
                sensitive,
            },
            now,
        )
    }

    /// Enregistre un texte copié et toutes ses Représentations, avec son Type d'élément
    /// (texte, texte enrichi, lien, couleur). Une copie identique (texte brut et toutes
    /// les autres Représentations) déjà présente n'est pas dupliquée : l'Élément existant
    /// remonte en tête, ses Utilisations augmentent, et il devient sensible si cette
    /// copie l'est. Renvoie `None` pour un texte qui ne mérite pas de Capture (vide).
    pub fn capture_rich_text(
        &mut self,
        copied: CopiedText<'_>,
        now: Timestamp,
    ) -> Result<Option<Captured>> {
        let CopiedText {
            text,
            representations,
            app,
            sensitive,
        } = copied;
        if !is_capturable(text) {
            return Ok(None);
        }
        let kind = detect_item_type(text, representations);
        let tx = self.conn.transaction()?;
        let existing = find_identical_text(&tx, kind, text, representations)?;
        let captured = upsert(
            &tx,
            existing,
            Copy {
                kind,
                text,
                print: content_fingerprint(text, representations),
                app,
                sensitive,
            },
            now,
        )?;
        if captured.is_new {
            let mut insert = tx.prepare_cached(
                "INSERT OR REPLACE INTO item_representations (item_id, uti, data)
                 VALUES (?1, ?2, ?3)",
            )?;
            for rep in representations {
                insert.execute(params![captured.id.0, rep.uti, rep.data])?;
            }
        }
        tx.commit()?;
        Ok(Some(captured))
    }

    /// Enregistre des fichiers copiés (dans le Finder), par leurs chemins : jamais leur
    /// contenu, quelle que soit leur taille. Les mêmes fichiers recopiés font remonter
    /// l'Élément existant. Élément sensible si `sensitive`. Renvoie `None` sans fichier.
    pub fn capture_files(
        &mut self,
        paths: &[PathBuf],
        app: Option<&AppSource>,
        sensitive: bool,
        now: Timestamp,
    ) -> Result<Option<Captured>> {
        if paths.is_empty() {
            return Ok(None);
        }
        let text = join_paths(paths);
        let tx = self.conn.transaction()?;
        let existing = find_by_text(&tx, ItemKind::File, &text)?;
        let captured = upsert(
            &tx,
            existing,
            Copy {
                kind: ItemKind::File,
                text: &text,
                print: fingerprint(&text),
                app,
                sensitive,
            },
            now,
        )?;
        tx.commit()?;
        Ok(Some(captured))
    }

    /// Enregistre une image copiée : l'image et sa vignette dans le dossier des binaires.
    /// Une image identique déjà présente remonte en tête au lieu d'être dupliquée.
    ///
    /// Au-delà de 50 Mo ([`pasty_core::MAX_BINARY_BYTES`]), l'image n'est pas gardée :
    /// seul son texte l'est, comme un texte copié ; sans texte, rien n'est capturé.
    pub fn capture_image(
        &mut self,
        image: &NewImage<'_>,
        app: Option<&AppSource>,
        now: Timestamp,
    ) -> Result<Option<Captured>> {
        if !keeps_binary(image.bytes.len() as u64) {
            return self.capture_text_marked(image.text, app, image.sensitive, now);
        }
        let dir = self
            .binaries_dir
            .clone()
            .context("une base en mémoire ne garde pas de binaires")?;
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("création du dossier {}", dir.display()))?;
        let print = fingerprint_bytes(image.bytes);
        let tx = self.conn.transaction()?;
        let existing = find_image(&tx, &dir, print, image.bytes)?;
        let captured = upsert(
            &tx,
            existing,
            Copy {
                kind: ItemKind::Image,
                text: image.text,
                print,
                app,
                sensitive: image.sensitive,
            },
            now,
        )?;
        let item = captured.id;
        if !captured.is_new {
            tx.commit()?;
            return Ok(Some(captured));
        }
        let mut written = Vec::new();
        let result = (|| -> Result<()> {
            let (width, height) = image
                .thumbnail
                .map_or((None, None), |t| (Some(t.width), Some(t.height)));
            let binary = Binary {
                role: CONTENT_ROLE,
                uti: Some(image.uti),
                width,
                height,
            };
            written.push(insert_binary(&tx, &dir, item, image.bytes, binary)?);
            if let Some(thumbnail) = image.thumbnail {
                let binary = Binary {
                    role: THUMBNAIL_ROLE,
                    uti: Some(PNG_TYPE),
                    width: None,
                    height: None,
                };
                written.push(insert_binary(&tx, &dir, item, &thumbnail.png, binary)?);
            }
            Ok(())
        })()
        .and_then(|()| tx.commit().map_err(Into::into));
        if let Err(error) = result {
            for path in written {
                let _ = std::fs::remove_file(path);
            }
            return Err(error);
        }
        Ok(Some(captured))
    }

    /// Les Épingles et les Éléments des Collections, puis les Éléments les plus
    /// récemment copiés, `limit` en tout, du plus récent au plus ancien dans chaque groupe, avec au plus les `max_chars` premiers caractères de leur texte : le Panneau n'a
    /// pas besoin de tout lire pour s'ouvrir vite.
    pub fn recent(&self, limit: usize, max_chars: usize) -> Result<Vec<Item>> {
        // Les chemins d'un Élément fichier sont lus en entier : un chemin coupé ne
        // désignerait plus rien.
        let mut stmt = self.conn.prepare_cached(
            "SELECT items.id,
                    CASE WHEN items.kind = 'file' THEN items.text
                         ELSE substr(items.text, 1, ?2) END,
                    items.byte_size, app_bundle_id, app_name, first_copied_at,
                    last_copied_at, uses, items.kind, sensitive, items.pinned_at IS NOT NULL,
                    items.collection_id, c.id, c.byte_size, c.width, c.height, t.id,
                    COALESCE((SELECT SUM(length(r.data)) FROM item_representations r
                              WHERE r.item_id = items.id), 0),
                    substr(ocr.text, 1, ?2)
             FROM items
             LEFT JOIN item_binaries c
                    ON c.item_id = items.id AND c.role = 'content' AND items.kind = 'image'
             LEFT JOIN item_binaries t
                    ON t.item_id = items.id AND t.role = 'thumbnail'
             LEFT JOIN image_texts ocr ON ocr.item_id = items.id AND items.sensitive = 0
             ORDER BY items.pinned_at IS NULL AND items.collection_id IS NULL,
                      last_copied_at DESC, items.id DESC LIMIT ?1",
        )?;
        let dir = self.binaries_dir.as_deref();
        let items = stmt
            .query_map(params![limit as i64, max_chars as i64], |row| {
                let mut item = read_item(row)?;
                item.extra_size = row.get::<_, i64>(17)?.max(0) as u64;
                let content: Option<i64> = row.get(12)?;
                if let (Some(dir), Some(content)) = (dir, content) {
                    item.image = Some(ImageFiles {
                        content: binary_path(dir, content),
                        byte_size: row.get::<_, i64>(13)?.max(0) as u64,
                        thumbnail: row
                            .get::<_, Option<i64>>(16)?
                            .map(|id| binary_path(dir, id)),
                        width: row.get::<_, Option<u32>>(14)?.unwrap_or(0),
                        height: row.get::<_, Option<u32>>(15)?.unwrap_or(0),
                        recognized_text: row.get::<_, Option<String>>(18)?.unwrap_or_default(),
                    });
                }
                Ok(item)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    /// Les Représentations de l'Élément `id` autres que son texte brut (RTF, HTML…),
    /// pour l'aperçu : aucune s'il n'en a pas ou s'il n'existe plus.
    pub fn representations(&self, id: ItemId) -> Result<Vec<Representation>> {
        read_representations(&self.conn, id)
    }

    /// Le début (au plus `max_bytes` octets) de chaque Représentation enrichie de
    /// l'Élément `id`, de quoi en tirer un aperçu sans lire des mégaoctets.
    pub fn representation_heads(
        &self,
        id: ItemId,
        max_bytes: usize,
    ) -> Result<Vec<Representation>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT uti, substr(data, 1, ?2) FROM item_representations
             WHERE item_id = ?1 ORDER BY uti",
        )?;
        let reps = stmt
            .query_map(rusqlite::params![id.0, max_bytes as i64], |row| {
                Ok(Representation {
                    uti: row.get(0)?,
                    data: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(reps)
    }

    /// Prépare le collage de l'Élément `id` : renvoie ce qu'il faut remettre dans le
    /// presse-papiers (texte complet avec ou sans ses autres Représentations selon
    /// `format`, fichiers ou image, et s'il est sensible), le remonte en tête et augmente
    /// ses Utilisations. L'App source reste celle de la dernière copie. Renvoie `None` si
    /// l'Élément n'existe plus.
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
        let content = match item.kind {
            ItemKind::Text | ItemKind::RichText | ItemKind::Link | ItemKind::Color => {
                let representations = match format {
                    PasteFormat::Original => read_representations(&tx, id)?,
                    PasteFormat::Plain => Vec::new(),
                };
                if representations.is_empty() {
                    PasteContent::Text(item.text.clone())
                } else {
                    PasteContent::RichText {
                        text: item.text.clone(),
                        representations,
                    }
                }
            }
            ItemKind::File => PasteContent::Files(
                item.file_paths()
                    .into_iter()
                    .map(Path::to_path_buf)
                    .collect(),
            ),
            ItemKind::Image => {
                let binary: Option<(i64, Option<String>)> = tx
                    .query_row(
                        "SELECT id, uti FROM item_binaries
                         WHERE item_id = ?1 AND role = 'content' ORDER BY id LIMIT 1",
                        [id.0],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                match (binary, self.binaries_dir.as_deref()) {
                    (Some((binary, uti)), Some(dir)) => PasteContent::Image {
                        path: binary_path(dir, binary),
                        uti: uti.unwrap_or_else(|| PNG_TYPE.to_owned()),
                        text: item.text.clone(),
                    },
                    // Image perdue : il ne reste que son texte.
                    _ => PasteContent::Text(item.text.clone()),
                }
            }
        };
        let pasted = Pasted {
            content,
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

    /// Enregistre les réglages de la Rétention. Ils s'appliquent au prochain passage
    /// de [`Store::apply_retention`].
    pub fn set_retention_policy(&mut self, policy: RetentionPolicy) -> Result<()> {
        let tx = self.conn.transaction()?;
        set_preference(&tx, RETENTION_PERIOD_KEY, policy.period.key())?;
        set_preference(&tx, SIZE_CAP_KEY, &policy.size_cap.to_string())?;
        tx.commit()?;
        Ok(())
    }

    /// Le raccourci global enregistré, au format texte (`cmd+shift+v`) ; `None` tant
    /// que l'utilisateur n'en a pas choisi.
    pub fn shortcut(&self) -> Result<Option<String>> {
        self.preference(SHORTCUT_KEY)
    }

    /// Enregistre le raccourci global choisi dans les Réglages.
    pub fn set_shortcut(&mut self, shortcut: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        set_preference(&tx, SHORTCUT_KEY, shortcut)?;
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
        let binary = Binary {
            role: CONTENT_ROLE,
            uti: None,
            width: None,
            height: None,
        };
        let path = insert_binary(&tx, &dir, item, bytes, binary)?;
        if let Err(error) = tx.commit() {
            let _ = std::fs::remove_file(&path);
            return Err(error.into());
        }
        Ok(path)
    }

    /// Ajoute la vignette d'une image déjà enregistrée sans elle (elle se calcule hors du
    /// thread principal, après la Capture) et note les dimensions de l'image. Sans effet
    /// si l'Élément a disparu entre-temps ou a déjà sa vignette.
    pub fn set_thumbnail(&mut self, item: ItemId, thumbnail: &Thumbnail) -> Result<()> {
        let dir = self
            .binaries_dir
            .clone()
            .context("une base en mémoire ne garde pas de binaires")?;
        let tx = self.conn.transaction()?;
        let (contents, thumbnails): (i64, i64) = tx.query_row(
            "SELECT COUNT(*) FILTER (WHERE role = 'content'),
                    COUNT(*) FILTER (WHERE role = 'thumbnail')
             FROM item_binaries WHERE item_id = ?1",
            [item.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if contents == 0 || thumbnails > 0 {
            return Ok(());
        }
        tx.execute(
            "UPDATE item_binaries SET width = ?1, height = ?2
             WHERE item_id = ?3 AND role = 'content'",
            params![thumbnail.width, thumbnail.height, item.0],
        )?;
        let binary = Binary {
            role: THUMBNAIL_ROLE,
            uti: Some(PNG_TYPE),
            width: None,
            height: None,
        };
        let path = insert_binary(&tx, &dir, item, &thumbnail.png, binary)?;
        if let Err(error) = tx.commit() {
            let _ = std::fs::remove_file(&path);
            return Err(error.into());
        }
        Ok(())
    }

    /// Images encore sans vignette (pasty a quitté avant de la calculer), avec le fichier
    /// de l'image : à rattraper au lancement.
    pub fn images_without_thumbnail(&self) -> Result<Vec<(ItemId, PathBuf)>> {
        let Some(dir) = self.binaries_dir.as_deref() else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare_cached(
            "SELECT c.item_id, c.id FROM item_binaries c
             JOIN items ON items.id = c.item_id AND items.kind = 'image'
             WHERE c.role = 'content' AND NOT EXISTS (
                 SELECT 1 FROM item_binaries t
                 WHERE t.item_id = c.item_id AND t.role = 'thumbnail')
             ORDER BY c.id",
        )?;
        let images = stmt
            .query_map([], |row| {
                Ok((ItemId(row.get(0)?), binary_path(dir, row.get(1)?)))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(images)
    }

    /// La prochaine image dont il faut lire le texte (OCR) : la plus récemment copiée
    /// parmi celles jamais lues, pour que la dernière copie soit cherchable vite, même
    /// avec des images en attente depuis le lancement. Jamais un Élément sensible.
    pub fn next_image_to_read(&self) -> Result<Option<ImageToRead>> {
        let Some(dir) = self.binaries_dir.as_deref() else {
            return Ok(None);
        };
        let next = self
            .conn
            .prepare_cached(
                "SELECT c.item_id, c.id FROM item_binaries c
                 JOIN items ON items.id = c.item_id
                 WHERE c.role = 'content' AND items.kind = 'image' AND items.sensitive = 0
                   AND NOT EXISTS (SELECT 1 FROM image_texts r WHERE r.item_id = c.item_id)
                 ORDER BY items.last_copied_at DESC, items.id DESC LIMIT 1",
            )?
            .query_row([], |row| {
                let binary = row.get(1)?;
                Ok(ImageToRead {
                    item: ItemId(row.get(0)?),
                    file: binary_path(dir, binary),
                    binary,
                })
            })
            .optional()?;
        Ok(next)
    }

    /// Enregistre le texte lu dans l'image `image` (vide si elle n'en contient pas, ou si
    /// elle n'a pas pu être lue : elle ne sera pas relue). Sans effet si l'image a
    /// disparu entre-temps (même remplacée par une autre sous le même identifiant
    /// d'Élément) ou est devenue sensible pendant la lecture.
    pub fn set_recognized_text(&mut self, image: &ImageToRead, text: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO image_texts (item_id, text)
             SELECT items.id, ?3 FROM items
             JOIN item_binaries c ON c.item_id = items.id AND c.id = ?2 AND c.role = 'content'
             WHERE items.id = ?1 AND items.kind = 'image' AND items.sensitive = 0
             ON CONFLICT (item_id) DO UPDATE SET text = excluded.text",
            params![image.item.0, image.binary, text],
        )?;
        Ok(())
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

    /// Taille totale de l'Historique (textes et binaires), en octets.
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

    /// Épingle (`pinned`) ou désépingle l'Élément `id` (⌘P dans le Panneau) : épinglé,
    /// il reste en tête et échappe à la Rétention. Réépingler garde la date de la
    /// première Épingle. Renvoie `false` s'il n'existait plus.
    pub fn set_pinned(&mut self, id: ItemId, pinned: bool, now: Timestamp) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE items SET pinned_at = CASE WHEN ?2 THEN COALESCE(pinned_at, ?3) END
             WHERE id = ?1",
            params![id.0, pinned, now.0],
        )?;
        Ok(changed == 1)
    }

    /// Les Collections, dans l'ordre de leur création.
    pub fn collections(&self) -> Result<Vec<Collection>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id, name FROM collections ORDER BY created_at, id")?;
        let collections = stmt
            .query_map([], |row| {
                Ok(Collection {
                    id: CollectionId(row.get(0)?),
                    name: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(collections)
    }

    /// Crée la Collection nommée `name` (nom nettoyé par [`collection_name`]), ou
    /// renvoie celle qui porte déjà ce nom, à la casse près. Un nom vide est refusé.
    pub fn create_collection(&mut self, name: &str, now: Timestamp) -> Result<Collection> {
        let Some(name) = collection_name(name) else {
            anyhow::bail!("nom de Collection vide");
        };
        let tx = self.conn.transaction()?;
        let existing = {
            let mut stmt = tx.prepare_cached("SELECT id, name FROM collections")?;
            stmt.query_map([], |row| {
                Ok(Collection {
                    id: CollectionId(row.get(0)?),
                    name: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        if let Some(found) = find_by_name(&existing, &name) {
            return Ok(found.clone());
        }
        tx.execute(
            "INSERT INTO collections (name, created_at) VALUES (?1, ?2)",
            params![name, now.0],
        )?;
        let collection = Collection {
            id: CollectionId(tx.last_insert_rowid()),
            name,
        };
        tx.commit()?;
        Ok(collection)
    }

    /// Range l'Élément `item` dans la Collection `collection`, ce qui le retire de
    /// celle où il était, ou le retire de toute Collection (`None`). Renvoie `false`
    /// si l'Élément ou la Collection n'existent plus.
    pub fn set_collection(
        &mut self,
        item: ItemId,
        collection: Option<CollectionId>,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE items SET collection_id = ?2
             WHERE id = ?1
               AND (?2 IS NULL OR EXISTS (SELECT 1 FROM collections WHERE id = ?2))",
            params![item.0, collection.map(|id| id.0)],
        )?;
        Ok(changed == 1)
    }

    /// Renomme la Collection `id` (nom nettoyé par [`collection_name`]). Ses Éléments
    /// y restent. Refuse un nom vide ou celui d'une autre Collection, à la casse près.
    pub fn rename_collection(&mut self, id: CollectionId, name: &str) -> Result<Rename> {
        let Some(name) = collection_name(name) else {
            return Ok(Rename::EmptyName);
        };
        let others: Vec<Collection> = self
            .collections()?
            .into_iter()
            .filter(|collection| collection.id != id)
            .collect();
        if find_by_name(&others, &name).is_some() {
            return Ok(Rename::NameTaken);
        }
        let changed = self.conn.execute(
            "UPDATE collections SET name = ?2 WHERE id = ?1",
            params![id.0, name],
        )?;
        Ok(if changed == 1 {
            Rename::Renamed(Collection { id, name })
        } else {
            Rename::Missing
        })
    }

    /// Supprime la Collection `id` : ses Éléments restent dans l'Historique, de
    /// nouveau soumis à la Rétention. Renvoie `false` si elle n'existait plus.
    pub fn delete_collection(&mut self, id: CollectionId) -> Result<bool> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE items SET collection_id = NULL WHERE collection_id = ?1",
            [id.0],
        )?;
        let deleted = tx.execute("DELETE FROM collections WHERE id = ?1", [id.0])?;
        tx.commit()?;
        Ok(deleted == 1)
    }

    /// Supprime l'Élément `id` et ses binaires (⌘⌫ dans le Panneau). Renvoie `false`
    /// s'il n'existait plus.
    pub fn delete_item(&mut self, id: ItemId) -> Result<bool> {
        Ok(self.delete_items(&[id])? == 1)
    }

    /// Ce que la Rétention doit savoir de chaque Élément.
    fn retention_candidates(&self) -> Result<Vec<RetentionCandidate>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, last_copied_at,
                    byte_size + COALESCE(
                        (SELECT SUM(b.byte_size) FROM item_binaries b WHERE b.item_id = items.id),
                        0) + COALESCE(
                        (SELECT SUM(length(r.data)) FROM item_representations r
                         WHERE r.item_id = items.id),
                        0),
                    pinned_at IS NOT NULL, collection_id IS NOT NULL, sensitive
             FROM items",
        )?;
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
        // Texte lu dans les images (#11). Une table à part, créée si elle manque, plutôt
        // qu'une nouvelle version du schéma : elle ne touche à aucune table existante, et
        // une ligne n'existe que pour une image déjà lue (texte vide si elle n'en a pas).
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS image_texts (
                 item_id INTEGER PRIMARY KEY REFERENCES items (id) ON DELETE CASCADE,
                 text TEXT NOT NULL
             );",
        )?;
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

/// Description d'un binaire à enregistrer.
#[derive(Debug, Clone, Copy)]
struct Binary<'a> {
    role: &'a str,
    uti: Option<&'a str>,
    width: Option<u32>,
    height: Option<u32>,
}

/// Ajoute la ligne d'un binaire de l'Élément `item` puis écrit son fichier. La ligne
/// n'existe qu'une fois la transaction validée ; au-delà, l'appelant supprime le
/// fichier en cas d'échec.
fn insert_binary(
    tx: &Transaction<'_>,
    dir: &Path,
    item: ItemId,
    bytes: &[u8],
    binary: Binary<'_>,
) -> Result<PathBuf> {
    tx.execute(
        "INSERT INTO item_binaries (item_id, byte_size, role, uti, width, height)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            item.0,
            bytes.len() as i64,
            binary.role,
            binary.uti,
            binary.width,
            binary.height
        ],
    )
    .with_context(|| format!("binaire d'un Élément inconnu ({})", item.0))?;
    let path = binary_path(dir, tx.last_insert_rowid());
    if let Err(error) = std::fs::write(&path, bytes) {
        // Un fichier écrit à moitié ne doit pas rester orphelin.
        let _ = std::fs::remove_file(&path);
        return Err(error).with_context(|| format!("écriture du binaire {}", path.display()));
    }
    Ok(path)
}

/// Ce qu'une copie apporte à [`upsert`].
#[derive(Clone, Copy)]
struct Copy<'a> {
    kind: ItemKind,
    /// Texte de l'Élément (chemins pour des fichiers, adresse pour une image).
    text: &'a str,
    /// Empreinte qui retrouve un contenu identique.
    print: i64,
    app: Option<&'a AppSource>,
    sensitive: bool,
}

/// Fait remonter l'Élément `existing` (nouvelle copie) ou en crée un. Une copie passe
/// toujours devant les précédentes, même si l'horloge a reculé.
fn upsert(
    tx: &Transaction<'_>,
    existing: Option<Item>,
    copy: Copy<'_>,
    now: Timestamp,
) -> Result<Captured> {
    let Copy {
        kind,
        text,
        print,
        app,
        sensitive,
    } = copy;
    let newest: Option<i64> = tx.query_row("SELECT MAX(last_copied_at) FROM items", [], |row| {
        row.get(0)
    })?;
    let now = Timestamp(newest.map_or(now.0, |newest| now.0.max(newest + 1)));
    let captured = match existing {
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
            if item.sensitive {
                // Le texte lu dans une image devenue sensible ne doit plus être trouvé.
                tx.execute("DELETE FROM image_texts WHERE item_id = ?1", [item.id.0])?;
            }
            Captured {
                id: item.id,
                is_new: false,
            }
        }
        None => {
            tx.execute(
                "INSERT INTO items (kind, text, byte_size, fingerprint, app_bundle_id, app_name,
                 first_copied_at, last_copied_at, uses, sensitive)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, 1, ?8)",
                params![
                    kind.key(),
                    text,
                    text.len() as i64,
                    print,
                    app.and_then(|a| a.bundle_id.as_deref()),
                    app.map(|a| a.name.as_str()),
                    now.0,
                    sensitive,
                ],
            )?;
            Captured {
                id: ItemId(tx.last_insert_rowid()),
                is_new: true,
            }
        }
    };
    Ok(captured)
}

/// L'Élément image dont l'image est exactement `bytes`, s'il existe. L'empreinte et la
/// taille réduisent la recherche ; la comparaison des fichiers tranche.
fn find_image(tx: &Transaction<'_>, dir: &Path, print: i64, bytes: &[u8]) -> Result<Option<Item>> {
    let mut stmt = tx.prepare_cached(&format!(
        "SELECT {ITEM_COLUMNS_QUALIFIED}, b.id FROM items
         JOIN item_binaries b ON b.item_id = items.id AND b.role = 'content'
         WHERE items.kind = 'image' AND items.fingerprint = ?1 AND b.byte_size = ?2"
    ))?;
    let candidates = stmt
        .query_map(params![print, bytes.len() as i64], |row| {
            Ok((read_item(row)?, row.get::<_, i64>(12)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (item, binary) in candidates {
        let path = binary_path(dir, binary);
        if std::fs::read(&path).is_ok_and(|stored| stored == bytes) {
            return Ok(Some(item));
        }
    }
    Ok(None)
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
        // Images et fichiers (#7) : le Type d'élément, et le rôle, le type uniforme et
        // les dimensions de chaque binaire.
        tx.execute_batch(
            "ALTER TABLE items ADD COLUMN kind TEXT NOT NULL DEFAULT 'text';
             ALTER TABLE item_binaries ADD COLUMN role TEXT NOT NULL DEFAULT 'content';
             ALTER TABLE item_binaries ADD COLUMN uti TEXT;
             ALTER TABLE item_binaries ADD COLUMN width INTEGER;
             ALTER TABLE item_binaries ADD COLUMN height INTEGER;",
        )?;
    }
    if version < 6 {
        // Représentations multiples, texte enrichi, liens et couleurs (#6). Les textes
        // déjà en base n'ont que leur texte brut : leur Type (lien, couleur) se déduit
        // de lui.
        tx.execute_batch(
            "CREATE TABLE item_representations (
                 item_id INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
                 uti TEXT NOT NULL,
                 data BLOB NOT NULL,
                 PRIMARY KEY (item_id, uti)
             );",
        )?;
        let typed: Vec<(i64, ItemKind)> = {
            let mut stmt = tx.prepare("SELECT id, text FROM items WHERE kind = 'text'")?;
            stmt.query_map([], |row| {
                Ok((
                    row.get(0)?,
                    detect_item_type(&row.get::<_, String>(1)?, &[]),
                ))
            })?
            .filter(|row| !matches!(row, Ok((_, ItemKind::Text))))
            .collect::<rusqlite::Result<_>>()?
        };
        let mut update = tx.prepare("UPDATE items SET kind = ?1 WHERE id = ?2")?;
        for (id, kind) in typed {
            update.execute(params![kind.key(), id])?;
        }
    }
    if version < 7 {
        // Collections (#10). La colonne `items.collection_id` existe depuis la version
        // 3, mais aucune Collection n'existait avant celle-ci.
        tx.execute_batch(
            "CREATE TABLE collections (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 name TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 created_at INTEGER NOT NULL
             );
             UPDATE items SET collection_id = NULL;
             CREATE INDEX items_by_collection ON items (collection_id);",
        )?;
    }
    tx.execute(
        "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
        [SCHEMA_VERSION],
    )?;
    tx.commit()?;
    Ok(())
}

const ITEM_COLUMNS: &str = "id, text, byte_size, app_bundle_id, app_name, first_copied_at, \
     last_copied_at, uses, kind, sensitive, pinned_at IS NOT NULL, collection_id";
const ITEM_COLUMNS_QUALIFIED: &str = "items.id, items.text, items.byte_size, app_bundle_id, \
     app_name, first_copied_at, last_copied_at, uses, items.kind, sensitive, \
     items.pinned_at IS NOT NULL, items.collection_id";

fn read_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    let bundle_id: Option<String> = row.get(3)?;
    let name: Option<String> = row.get(4)?;
    Ok(Item {
        id: ItemId(row.get(0)?),
        kind: ItemKind::from_key(&row.get::<_, String>(8)?),
        text: row.get(1)?,
        image: None,
        byte_size: row.get(2)?,
        app: name.map(|name| AppSource { bundle_id, name }),
        first_copied_at: Timestamp(row.get(5)?),
        last_copied_at: Timestamp(row.get(6)?),
        uses: row.get(7)?,
        sensitive: row.get(9)?,
        pinned: row.get(10)?,
        collection: row.get::<_, Option<i64>>(11)?.map(CollectionId),
        extra_size: 0,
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

/// L'Élément texte de type `kind` dont le texte brut est exactement `text` et dont les
/// autres Représentations sont exactement `representations`, s'il existe. L'empreinte
/// réduit la recherche ; la comparaison de tout le contenu tranche les collisions.
fn find_identical_text(
    tx: &Transaction<'_>,
    kind: ItemKind,
    text: &str,
    representations: &[Representation],
) -> Result<Option<Item>> {
    let candidates = {
        let mut stmt = tx.prepare_cached(&format!(
            "SELECT {ITEM_COLUMNS} FROM items
             WHERE fingerprint = ?1 AND text = ?2 AND kind = ?3"
        ))?;
        stmt.query_map(
            params![content_fingerprint(text, representations), text, kind.key()],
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

/// L'Élément de type `kind` dont le texte est exactement `text`, s'il existe.
/// L'empreinte réduit la recherche ; l'égalité du texte tranche les collisions. Un texte
/// ne se confond jamais avec des fichiers de mêmes chemins.
fn find_by_text(tx: &Transaction<'_>, kind: ItemKind, text: &str) -> Result<Option<Item>> {
    let item = tx
        .query_row(
            &format!(
                "SELECT {ITEM_COLUMNS} FROM items
                 WHERE fingerprint = ?1 AND text = ?2 AND kind = ?3"
            ),
            params![fingerprint(text), text, kind.key()],
            read_item,
        )
        .optional()?;
    Ok(item)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pasty_core::{HTML, RTF, URL};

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
        assert_eq!(text.content, PasteContent::Text(long.clone()));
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

    fn put_in_collection(store: &mut Store, id: ItemId) {
        let collection = store.create_collection("Rangés", NOW).unwrap();
        assert!(store.set_collection(id, Some(collection.id)).unwrap());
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
    fn a_pinned_item_comes_first_and_survives_the_retention() {
        // ⌘P sur un Élément de six mois : il passe en tête et la Rétention l'épargne ;
        // désépinglé, il redevient un Élément ordinaire.
        let mut store = Store::open_in_memory().unwrap();
        let old = capture(&mut store, "six mois", 180);
        capture(&mut store, "récent", 1);
        capture(&mut store, "aujourd'hui", 0);
        assert!(store.set_pinned(old, true, NOW).unwrap());
        let items = store.recent(100, 100).unwrap();
        assert_eq!(items[0].text, "six mois");
        assert!(items[0].pinned);
        assert!(!items[1].pinned);
        assert_eq!(texts(&store), ["six mois", "aujourd'hui", "récent"]);

        assert_eq!(store.apply_retention(NOW).unwrap(), 0);
        assert_eq!(store.clear_history().unwrap(), 2);
        assert_eq!(texts(&store), ["six mois"]);

        assert!(store.set_pinned(old, false, NOW).unwrap());
        assert!(!store.recent(1, 10).unwrap()[0].pinned);
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert!(texts(&store).is_empty());
    }

    #[test]
    fn pinning_keeps_the_first_pin_date_and_needs_a_known_item() {
        let mut store = Store::open_in_memory().unwrap();
        let id = capture(&mut store, "a", 0);
        let pinned_at = |store: &Store| -> Option<i64> {
            store
                .conn
                .query_row("SELECT pinned_at FROM items WHERE id = ?1", [id.0], |row| {
                    row.get(0)
                })
                .unwrap()
        };
        store.set_pinned(id, true, Timestamp(5)).unwrap();
        store.set_pinned(id, true, Timestamp(9)).unwrap();
        assert_eq!(pinned_at(&store), Some(5));
        assert!(!store.set_pinned(ItemId(999), true, NOW).unwrap());
        // Une recopie ou un collage ne retire pas l'Épingle.
        store.capture_text("a", None, NOW).unwrap();
        store.use_for_paste(id, PasteFormat::Original, NOW).unwrap();
        assert!(store.recent(1, 10).unwrap()[0].pinned);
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
        assert_eq!(texts(&store), ["épinglé", "récent"]);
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
        put_in_collection(&mut store, collected);
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        // Épingles et Collections sont lues ensemble, de la plus récente à la plus ancienne.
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
        put_in_collection(&mut store, collected);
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
    fn deleting_an_item_removes_it_and_its_binaries_even_when_pinned() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let kept = capture(&mut store, "gardé", 2);
        let doomed = capture(&mut store, "à supprimer", 1);
        pin(&store, doomed);
        let doomed_file = store.attach_binary(doomed, &[0; 8]).unwrap();
        let kept_file = store.attach_binary(kept, &[1; 8]).unwrap();

        assert!(store.delete_item(doomed).unwrap());
        assert_eq!(texts(&store), ["gardé"]);
        assert!(!doomed_file.exists());
        assert!(kept_file.exists());
        assert_eq!(binary_rows(&store), 1);
        // Déjà supprimé : rien à faire, sans erreur.
        assert!(!store.delete_item(doomed).unwrap());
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

    fn png(seed: u8) -> Vec<u8> {
        // Les octets suffisent au stockage : la vignette est fournie à part.
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend(std::iter::repeat_n(seed, 64));
        bytes
    }

    fn thumb() -> Thumbnail {
        Thumbnail {
            png: vec![7; 16],
            width: 1_280,
            height: 720,
        }
    }

    fn capture_png(store: &mut Store, bytes: &[u8], at: i64) -> Captured {
        let thumbnail = thumb();
        store
            .capture_image(
                &NewImage {
                    bytes,
                    uti: "public.png",
                    thumbnail: Some(&thumbnail),
                    text: "",
                    sensitive: false,
                },
                Some(&safari()),
                Timestamp(at),
            )
            .unwrap()
            .unwrap()
    }

    fn image_text_rows(store: &Store) -> i64 {
        store
            .conn
            .query_row("SELECT COUNT(*) FROM image_texts", [], |row| row.get(0))
            .unwrap()
    }

    /// Lit la prochaine image en attente, en lui donnant ce texte.
    fn read_next(store: &mut Store, text: &str) {
        let next = store.next_image_to_read().unwrap().unwrap();
        store.set_recognized_text(&next, text).unwrap();
    }

    fn capture_sensitive_png(store: &mut Store, bytes: &[u8], at: i64) -> Captured {
        store
            .capture_image(
                &NewImage {
                    bytes,
                    uti: "public.png",
                    thumbnail: None,
                    text: "",
                    sensitive: true,
                },
                None,
                Timestamp(at),
            )
            .unwrap()
            .unwrap()
    }

    #[test]
    fn images_are_read_newest_first_then_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let older = capture_png(&mut store, &png(1), 1_000);
        let newer = capture_png(&mut store, &png(2), 2_000);
        capture(&mut store, "un texte", 0);

        let next = store.next_image_to_read().unwrap().unwrap();
        assert_eq!(next.item, newer.id);
        assert_eq!(std::fs::read(&next.file).unwrap(), png(2));
        store.set_recognized_text(&next, "Facture n° 118").unwrap();
        let next = store.next_image_to_read().unwrap().unwrap();
        assert_eq!(next.item, older.id);
        // Une image sans texte est lue une fois, pas à chaque lancement.
        store.set_recognized_text(&next, "").unwrap();
        assert_eq!(store.next_image_to_read().unwrap(), None);

        let items = store.recent(10, 100).unwrap();
        let read = items.iter().find(|item| item.id == newer.id).unwrap();
        assert_eq!(
            read.image.as_ref().unwrap().recognized_text,
            "Facture n° 118"
        );
        assert_eq!(read.searchable_text().as_deref(), Some("Facture n° 118"));
        let blank = items.iter().find(|item| item.id == older.id).unwrap();
        assert_eq!(blank.image.as_ref().unwrap().recognized_text, "");
    }

    #[test]
    fn the_text_read_survives_a_restart_and_is_cut_like_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        capture_png(&mut store, &png(1), 1_000);
        read_next(&mut store, "Facture 2026");
        drop(store);

        let store = Store::open(&path).unwrap();
        assert_eq!(store.next_image_to_read().unwrap(), None);
        let item = &store.recent(10, 7).unwrap()[0];
        assert_eq!(item.image.as_ref().unwrap().recognized_text, "Facture");
    }

    #[test]
    fn a_sensitive_image_is_never_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        capture_png(&mut store, &png(1), 1_000);
        let pending = store.next_image_to_read().unwrap().unwrap();
        capture_sensitive_png(&mut store, &png(1), 2_000);
        assert_eq!(store.next_image_to_read().unwrap(), None);
        // La lecture commencée avant qu'il devienne sensible n'est pas gardée.
        store.set_recognized_text(&pending, "Code 123456").unwrap();
        assert_eq!(image_text_rows(&store), 0);
        capture_sensitive_png(&mut store, &png(2), 3_000);
        assert_eq!(store.next_image_to_read().unwrap(), None);
        assert_eq!(store.recent(10, 100).unwrap()[0].searchable_text(), None);
    }

    #[test]
    fn an_image_recopied_as_sensitive_loses_the_text_read_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let image = capture_png(&mut store, &png(1), 1_000);
        read_next(&mut store, "Code 123456");
        let again = capture_sensitive_png(&mut store, &png(1), 2_000);
        assert_eq!(again.id, image.id);
        assert_eq!(image_text_rows(&store), 0);
        assert_eq!(store.next_image_to_read().unwrap(), None);
        let item = &store.recent(10, 100).unwrap()[0];
        assert!(item.sensitive);
        assert_eq!(item.image.as_ref().unwrap().recognized_text, "");
    }

    #[test]
    fn only_images_are_read() {
        let mut store = Store::open_in_memory().unwrap();
        capture(&mut store, "bonjour", 0);
        assert_eq!(store.next_image_to_read().unwrap(), None);
    }

    #[test]
    fn a_late_read_never_lands_on_another_image_with_the_same_id() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let erased = capture_png(&mut store, &png(1), 1_000);
        let pending = store.next_image_to_read().unwrap().unwrap();
        assert!(store.delete_item(erased.id).unwrap());
        // SQLite redonne l'identifiant de la dernière ligne supprimée.
        let other = capture_png(&mut store, &png(2), 2_000);
        assert_eq!(other.id, erased.id);
        store.set_recognized_text(&pending, "Texte effacé").unwrap();
        assert_eq!(image_text_rows(&store), 0);
        let next = store.next_image_to_read().unwrap().unwrap();
        assert_eq!(std::fs::read(&next.file).unwrap(), png(2));
    }

    #[test]
    fn deleting_or_clearing_removes_the_text_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let first = capture_png(&mut store, &png(1), 1_000);
        capture_png(&mut store, &png(2), 2_000);
        read_next(&mut store, "Devis");
        read_next(&mut store, "Facture");
        assert!(store.delete_item(first.id).unwrap());
        assert_eq!(image_text_rows(&store), 1);
        store.clear_history().unwrap();
        assert_eq!(image_text_rows(&store), 0);
    }

    #[test]
    fn images_kept_before_text_reading_existed_are_read_after_an_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        let image = capture_png(&mut store, &png(1), 1_000);
        // Une base d'avant #11 : même version de schéma, sans la table.
        store.conn.execute_batch("DROP TABLE image_texts;").unwrap();
        drop(store);

        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(store.next_image_to_read().unwrap().unwrap().item, image.id);
        assert_eq!(store.recent(10, 100).unwrap()[0].id, image.id);
    }

    #[test]
    fn a_captured_image_keeps_its_content_and_thumbnail_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let bytes = png(1);
        let captured = capture_png(&mut store, &bytes, 1_000);
        assert!(captured.is_new);

        let item = &store.recent(10, 100).unwrap()[0];
        assert_eq!(item.kind, ItemKind::Image);
        assert_eq!(item.text, "");
        let image = item.image.as_ref().unwrap();
        assert_eq!(std::fs::read(&image.content).unwrap(), bytes);
        assert_eq!(image.byte_size, bytes.len() as u64);
        assert_eq!((image.width, image.height), (1_280, 720));
        let thumbnail = image.thumbnail.as_ref().unwrap();
        assert_eq!(std::fs::read(thumbnail).unwrap(), vec![7; 16]);
        assert!(image.content.starts_with(dir.path().join(BINARIES_DIR)));
        assert_eq!(binary_rows(&store), 2);
        assert_eq!(store.total_size().unwrap(), bytes.len() as u64 + 16);
    }

    #[test]
    fn recopying_the_same_image_moves_it_up_without_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let first = capture_png(&mut store, &png(1), 1_000);
        let other = capture_png(&mut store, &png(2), 2_000);
        assert_ne!(first.id, other.id);
        let again = capture_png(&mut store, &png(1), 3_000);
        assert_eq!(
            again,
            Captured {
                id: first.id,
                is_new: false
            }
        );
        assert_eq!(binary_rows(&store), 4);
        let items = store.recent(10, 100).unwrap();
        assert_eq!(items[0].id, first.id);
        assert_eq!(items[0].uses, 2);
    }

    #[test]
    fn an_image_with_the_same_fingerprint_but_other_bytes_is_a_new_item() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let first = capture_png(&mut store, &png(1), 1_000);
        // Simule une collision : une autre image avec la même empreinte et la même taille.
        store
            .conn
            .execute(
                "UPDATE items SET fingerprint = ?1 WHERE id = ?2",
                params![fingerprint_bytes(&png(2)), first.id.0],
            )
            .unwrap();
        assert!(capture_png(&mut store, &png(2), 2_000).is_new);
    }

    #[test]
    fn an_image_never_merges_with_a_text_item() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        store
            .capture_text("https://a.fr/x.png", None, Timestamp(1))
            .unwrap();
        let thumbnail = thumb();
        let image = NewImage {
            bytes: &png(3),
            uti: "public.tiff",
            thumbnail: Some(&thumbnail),
            text: "https://a.fr/x.png",
            sensitive: false,
        };
        let captured = store
            .capture_image(&image, None, Timestamp(2))
            .unwrap()
            .unwrap();
        assert!(captured.is_new);
        assert_eq!(store.recent(10, 100).unwrap().len(), 2);
    }

    #[test]
    fn an_image_over_50_megabytes_keeps_only_its_text() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let huge = vec![0u8; pasty_core::MAX_BINARY_BYTES as usize + 1];
        let with_text = NewImage {
            bytes: &huge,
            uti: "public.tiff",
            thumbnail: None,
            text: "https://a.fr/énorme.tiff",
            sensitive: false,
        };
        let captured = store
            .capture_image(&with_text, None, Timestamp(1))
            .unwrap()
            .unwrap();
        assert!(captured.is_new);
        let item = &store.recent(10, 100).unwrap()[0];
        // Il ne reste que son adresse : un lien.
        assert_eq!(item.kind, ItemKind::Link);
        assert_eq!(item.text, "https://a.fr/énorme.tiff");
        assert_eq!(item.image, None);
        assert_eq!(binary_rows(&store), 0);
        assert!(!dir.path().join(BINARIES_DIR).exists());

        let without_text = NewImage {
            text: "",
            ..with_text
        };
        assert_eq!(
            store
                .capture_image(&without_text, None, Timestamp(2))
                .unwrap(),
            None
        );
        assert_eq!(store.recent(10, 100).unwrap().len(), 1);
    }

    #[test]
    fn a_2_gigabyte_video_keeps_its_reference_without_a_binary() {
        // Scénario 12.
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("vacances.mov");
        // Fichier creux : 2 Go annoncés sans occuper le disque.
        std::fs::File::create(&video)
            .unwrap()
            .set_len(2_000_000_000)
            .unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let captured = store
            .capture_files(std::slice::from_ref(&video), None, false, Timestamp(1))
            .unwrap()
            .unwrap();
        let item = &store.recent(10, 100).unwrap()[0];
        assert_eq!(item.id, captured.id);
        assert_eq!(item.kind, ItemKind::File);
        assert_eq!(item.file_paths(), vec![video.as_path()]);
        assert_eq!(item.image, None);
        assert_eq!(binary_rows(&store), 0);
        assert!(store.total_size().unwrap() < 1_000);
        assert_eq!(
            store
                .use_for_paste(captured.id, PasteFormat::Original, Timestamp(2))
                .unwrap()
                .map(|pasted| pasted.content),
            Some(PasteContent::Files(vec![video.clone()]))
        );
    }

    #[test]
    fn recopying_the_same_files_moves_them_up_but_text_stays_apart() {
        let mut store = Store::open_in_memory().unwrap();
        let paths = vec![PathBuf::from("/tmp/a.pdf"), PathBuf::from("/tmp/b c.txt")];
        let first = store
            .capture_files(&paths, None, false, Timestamp(1))
            .unwrap()
            .unwrap();
        let text = store
            .capture_text(&join_paths(&paths), None, Timestamp(2))
            .unwrap()
            .unwrap();
        assert!(text.is_new);
        let again = store
            .capture_files(&paths, None, false, Timestamp(3))
            .unwrap()
            .unwrap();
        assert_eq!(again.id, first.id);
        assert!(!again.is_new);
        assert_eq!(
            store.capture_files(&[], None, false, Timestamp(4)).unwrap(),
            None
        );
        // Des chemins longs ne sont jamais coupés à la lecture.
        let items = store.recent(10, 3).unwrap();
        assert_eq!(items[0].file_paths().len(), 2);
        assert_eq!(items[1].text.chars().count(), 3);
    }

    #[test]
    fn deleting_an_item_deletes_its_binaries() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let doomed = capture_png(&mut store, &png(1), 1);
        let kept = capture_png(&mut store, &png(2), 2);
        let files = store.binary_paths(doomed.id).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|file| file.exists()));

        assert!(store.delete_item(doomed.id).unwrap());
        assert!(files.iter().all(|file| !file.exists()));
        assert_eq!(binary_rows(&store), 2);
        assert!(
            store
                .binary_paths(kept.id)
                .unwrap()
                .iter()
                .all(|f| f.exists())
        );
        assert_eq!(store.recent(10, 10).unwrap().len(), 1);
        assert!(!store.delete_item(doomed.id).unwrap());
    }

    #[test]
    fn retention_deletes_an_image_with_its_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let old = capture_png(&mut store, &png(1), NOW.0 - 40 * DAY);
        let files = store.binary_paths(old.id).unwrap();
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert!(files.iter().all(|file| !file.exists()));
        assert_eq!(binary_rows(&store), 0);
    }

    #[test]
    fn pasting_an_image_gives_its_file_and_type() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let bytes = png(5);
        let captured = capture_png(&mut store, &bytes, 1);
        let Some(PasteContent::Image { path, uti, text }) = store
            .use_for_paste(captured.id, PasteFormat::Original, Timestamp(2))
            .unwrap()
            .map(|pasted| pasted.content)
        else {
            panic!("une image se colle comme une image");
        };
        assert_eq!(std::fs::read(path).unwrap(), bytes);
        assert_eq!(uti, "public.png");
        assert_eq!(text, "");
        assert_eq!(store.recent(1, 1).unwrap()[0].uses, 2);
    }

    #[test]
    fn an_image_without_a_thumbnail_is_still_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let image = NewImage {
            bytes: &png(9),
            uti: "public.tiff",
            thumbnail: None,
            text: "",
            sensitive: false,
        };
        store.capture_image(&image, None, Timestamp(1)).unwrap();
        let item = &store.recent(1, 1).unwrap()[0];
        let files = item.image.as_ref().unwrap();
        assert_eq!(files.thumbnail, None);
        assert_eq!((files.width, files.height), (0, 0));
        assert_eq!(binary_rows(&store), 1);
    }

    #[test]
    fn a_version_3_database_file_is_migrated_without_loss() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        let id = capture(&mut store, "ancien texte", 1);
        let file = store.attach_binary(id, &[1, 2, 3]).unwrap();
        // Ramène la base à la version 3 : sans les colonnes des versions 4 et 5.
        store
            .conn
            .execute_batch(
                "ALTER TABLE items DROP COLUMN kind;
                 ALTER TABLE items DROP COLUMN sensitive;
                 ALTER TABLE item_binaries DROP COLUMN role;
                 ALTER TABLE item_binaries DROP COLUMN uti;
                 ALTER TABLE item_binaries DROP COLUMN width;
                 ALTER TABLE item_binaries DROP COLUMN height;
                 DROP TABLE item_representations;
                 DROP INDEX items_by_collection;
                 DROP TABLE collections;
                 UPDATE meta SET value = 3 WHERE key = 'schema_version';",
            )
            .unwrap();
        drop(store);

        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        let item = &store.recent(10, 100).unwrap()[0];
        assert_eq!(item.kind, ItemKind::Text);
        assert_eq!(item.text, "ancien texte");
        assert_eq!(store.binary_paths(id).unwrap(), vec![file.clone()]);
        assert!(
            !store
                .capture_text("ancien texte", None, NOW)
                .unwrap()
                .unwrap()
                .is_new
        );
        assert!(store.delete_item(id).unwrap());
        assert!(!file.exists());
    }

    #[test]
    fn a_version_4_database_file_with_sensitive_items_is_migrated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        let id = capture(&mut store, "ancien texte", 1);
        let file = store.attach_binary(id, &[1, 2, 3]).unwrap();
        // Ramène la base à la version 4 (#14) : Éléments sensibles, sans images ni fichiers.
        store
            .conn
            .execute_batch(
                "ALTER TABLE items DROP COLUMN kind;
                 ALTER TABLE item_binaries DROP COLUMN role;
                 ALTER TABLE item_binaries DROP COLUMN uti;
                 ALTER TABLE item_binaries DROP COLUMN width;
                 ALTER TABLE item_binaries DROP COLUMN height;
                 UPDATE items SET sensitive = 1;
                 DROP TABLE item_representations;
                 DROP INDEX items_by_collection;
                 DROP TABLE collections;
                 UPDATE meta SET value = 4 WHERE key = 'schema_version';",
            )
            .unwrap();
        drop(store);

        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        let item = &store.recent(10, 100).unwrap()[0];
        assert_eq!(item.kind, ItemKind::Text);
        assert_eq!(item.text, "ancien texte");
        assert!(item.sensitive);
        assert_eq!(store.binary_paths(id).unwrap(), vec![file.clone()]);
        assert!(
            !store
                .capture_text("ancien texte", None, NOW)
                .unwrap()
                .unwrap()
                .is_new
        );
        assert!(store.delete_item(id).unwrap());
        assert!(!file.exists());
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
                content: PasteContent::Text("hunter2".into()),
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
            ["secret épinglé", "secret récent", "ordinaire"]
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
        // Retour au schéma 3 : sans la colonne `sensitive` (4) ni celles des images (5).
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "ALTER TABLE items DROP COLUMN sensitive;
             ALTER TABLE items DROP COLUMN kind;
             ALTER TABLE item_binaries DROP COLUMN role;
             ALTER TABLE item_binaries DROP COLUMN uti;
             ALTER TABLE item_binaries DROP COLUMN width;
             ALTER TABLE item_binaries DROP COLUMN height;
             DROP TABLE item_representations;
             DROP INDEX items_by_collection;
             DROP TABLE collections;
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

    #[test]
    fn a_thumbnail_can_be_added_after_the_capture() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("pasty.sqlite")).unwrap();
        let image = NewImage {
            bytes: &png(4),
            uti: "public.png",
            thumbnail: None,
            text: "",
            sensitive: false,
        };
        let id = store
            .capture_image(&image, None, Timestamp(1))
            .unwrap()
            .unwrap()
            .id;
        let content = store.binary_paths(id).unwrap()[0].clone();
        assert_eq!(
            store.images_without_thumbnail().unwrap(),
            vec![(id, content)]
        );
        store.set_thumbnail(id, &thumb()).unwrap();
        assert!(store.images_without_thumbnail().unwrap().is_empty());
        // Une deuxième fois, ou pour un Élément texte ou disparu : rien ne change.
        store.set_thumbnail(id, &thumb()).unwrap();
        let text = capture(&mut store, "texte", 0);
        store.set_thumbnail(text, &thumb()).unwrap();
        store.set_thumbnail(ItemId(999), &thumb()).unwrap();
        assert_eq!(binary_rows(&store), 2);

        let item = store
            .recent(10, 10)
            .unwrap()
            .into_iter()
            .find(|item| item.id == id)
            .unwrap();
        let files = item.image.unwrap();
        assert_eq!((files.width, files.height), (1_280, 720));
        assert_eq!(
            std::fs::read(files.thumbnail.unwrap()).unwrap(),
            vec![7; 16]
        );
        assert!(store.delete_item(id).unwrap());
        assert_eq!(binary_rows(&store), 0);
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
            .capture_rich_text(
                CopiedText {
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
        assert_eq!(item.kind, ItemKind::RichText);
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
        assert_eq!(
            pasted.content,
            PasteContent::RichText {
                text: "Le gras".into(),
                representations: expected.clone(),
            }
        );
        let plain = store
            .use_for_paste(id, PasteFormat::Plain, Timestamp(3_000))
            .unwrap()
            .unwrap();
        assert_eq!(plain.content, PasteContent::Text("Le gras".into()));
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
        assert!(capture_copy(&mut store, "x", std::slice::from_ref(&bold), 4_000).is_new);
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
        let types: Vec<ItemKind> = store
            .recent(10, 100)
            .unwrap()
            .iter()
            .map(|item| item.kind)
            .collect();
        assert_eq!(types, [ItemKind::Text, ItemKind::Color, ItemKind::Link]);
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
            .capture_rich_text(
                CopiedText {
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
        assert_eq!(
            pasted.content,
            PasteContent::RichText {
                text: "s3cret".into(),
                representations: reps.to_vec(),
            }
        );
        let plain = store
            .use_for_paste(id, PasteFormat::Plain, NOW)
            .unwrap()
            .unwrap();
        assert!(plain.sensitive);
    }

    #[test]
    fn a_version_5_database_file_gets_item_kinds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        for (text, at) in [("https://example.com/x", 1), ("#ABC", 2), ("texte", 3)] {
            store.capture_text(text, None, Timestamp(at)).unwrap();
        }
        drop(store);
        // Retour au schéma 5 : sans Représentations, et tout texte de type texte.
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "DROP TABLE item_representations;
             UPDATE items SET kind = 'text';
             DROP INDEX items_by_collection;
             DROP TABLE collections;
             UPDATE meta SET value = 5 WHERE key = 'schema_version';",
        )
        .unwrap();
        drop(conn);

        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        let types: Vec<(String, ItemKind)> = store
            .recent(10, 100)
            .unwrap()
            .into_iter()
            .map(|item| (item.text, item.kind))
            .collect();
        assert_eq!(
            types,
            [
                ("texte".to_owned(), ItemKind::Text),
                ("#ABC".to_owned(), ItemKind::Color),
                ("https://example.com/x".to_owned(), ItemKind::Link),
            ]
        );
        // Un texte déjà en base se déduplique toujours.
        let again = store
            .capture_text("texte", None, Timestamp(9))
            .unwrap()
            .unwrap();
        assert!(!again.is_new);
    }

    #[test]
    fn representation_heads_are_cut_to_the_asked_size() {
        let mut store = Store::open_in_memory().unwrap();
        let rtf = Representation::new(RTF, vec![b'r'; 10_000]);
        let html = Representation::new(HTML, b"<b>x</b>".to_vec());
        let id = capture_copy(&mut store, "x", &[rtf, html], 1_000).id;
        let heads = store.representation_heads(id, 100).unwrap();
        let sizes: Vec<_> = heads
            .iter()
            .map(|rep| (rep.uti.as_str(), rep.data.len()))
            .collect();
        assert_eq!(sizes, [(HTML, 8), (RTF, 100)]);
        assert_eq!(heads[1].data, vec![b'r'; 100]);
        assert_eq!(store.representations(id).unwrap()[1].data.len(), 10_000);
    }

    fn collection_of(store: &Store, id: ItemId) -> Option<CollectionId> {
        store
            .recent(100, 100)
            .unwrap()
            .into_iter()
            .find(|item| item.id == id)
            .unwrap()
            .collection
    }

    #[test]
    fn a_collection_is_created_once_per_name_and_kept() {
        // Scénario 9 : le nom tapé crée la Collection si besoin.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        assert!(store.collections().unwrap().is_empty());
        let signatures = store.create_collection("Signatures e-mail", NOW).unwrap();
        assert_eq!(signatures.name, "Signatures e-mail");
        let again = store
            .create_collection("  signatures   E-MAIL\n", Timestamp(NOW.0 + 1))
            .unwrap();
        assert_eq!(again, signatures);
        let addresses = store
            .create_collection("Adresses", Timestamp(NOW.0 + 2))
            .unwrap();
        assert_ne!(addresses.id, signatures.id);
        assert!(store.create_collection(" \n ", NOW).is_err());
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.collections().unwrap(), [signatures, addresses]);
    }

    #[test]
    fn putting_an_item_in_another_collection_moves_it() {
        let mut store = Store::open_in_memory().unwrap();
        let item = capture(&mut store, "Cordialement, Ana", 1);
        let other = capture(&mut store, "autre", 0);
        let signatures = store.create_collection("Signatures", NOW).unwrap().id;
        let replies = store.create_collection("Réponses", NOW).unwrap().id;
        assert_eq!(collection_of(&store, item), None);

        assert!(store.set_collection(item, Some(signatures)).unwrap());
        assert_eq!(collection_of(&store, item), Some(signatures));
        assert!(store.set_collection(item, Some(replies)).unwrap());
        assert_eq!(collection_of(&store, item), Some(replies));
        assert_eq!(collection_of(&store, other), None);
        // Une Collection inconnue est refusée, l'Élément reste où il était.
        assert!(!store.set_collection(item, Some(CollectionId(99))).unwrap());
        assert_eq!(collection_of(&store, item), Some(replies));
        assert!(!store.set_collection(ItemId(99), Some(replies)).unwrap());
        // Le retirer le rend à l'Historique normal.
        assert!(store.set_collection(item, None).unwrap());
        assert_eq!(collection_of(&store, item), None);
    }

    #[test]
    fn a_recopied_item_stays_in_its_collection() {
        let mut store = Store::open_in_memory().unwrap();
        let item = capture(&mut store, "signature", 3);
        let signatures = store.create_collection("Signatures", NOW).unwrap().id;
        store.set_collection(item, Some(signatures)).unwrap();
        assert_eq!(capture(&mut store, "signature", 0), item);
        assert_eq!(collection_of(&store, item), Some(signatures));
    }

    #[test]
    fn an_item_in_a_collection_survives_the_retention() {
        let mut store = Store::open_in_memory().unwrap();
        let kept = capture(&mut store, "rangé depuis six mois", 180);
        capture(&mut store, "vieux", 40);
        capture(&mut store, "récent", 1);
        let signatures = store.create_collection("Signatures", NOW).unwrap().id;
        store.set_collection(kept, Some(signatures)).unwrap();
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        // Les Éléments rangés sont lus d'abord.
        assert_eq!(texts(&store), ["rangé depuis six mois", "récent"]);
        assert_eq!(collection_of(&store, kept), Some(signatures));
    }

    #[test]
    fn deleting_a_collection_returns_its_items_to_the_retention() {
        // Scénario 9 : supprimer la Collection rend ses Éléments à l'Historique normal.
        let mut store = Store::open_in_memory().unwrap();
        let old = capture(&mut store, "rangé depuis six mois", 180);
        let fresh = capture(&mut store, "rangé hier", 1);
        let signatures = store.create_collection("Signatures", NOW).unwrap().id;
        let replies = store.create_collection("Réponses", NOW).unwrap().id;
        store.set_collection(old, Some(signatures)).unwrap();
        store.set_collection(fresh, Some(signatures)).unwrap();

        assert!(store.delete_collection(signatures).unwrap());
        assert_eq!(texts(&store), ["rangé hier", "rangé depuis six mois"]);
        assert_eq!(collection_of(&store, old), None);
        assert_eq!(collection_of(&store, fresh), None);
        assert_eq!(
            store
                .collections()
                .unwrap()
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            [replies]
        );
        assert!(!store.set_collection(old, Some(signatures)).unwrap());
        // De nouveau soumis à la Rétention : le plus vieux part.
        assert_eq!(store.apply_retention(NOW).unwrap(), 1);
        assert_eq!(texts(&store), ["rangé hier"]);
        assert!(!store.delete_collection(signatures).unwrap());
        // Le nom est de nouveau libre.
        assert_ne!(
            store.create_collection("Signatures", NOW).unwrap().id,
            signatures
        );
    }

    #[test]
    fn renaming_a_collection_keeps_its_items() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        let item = capture(&mut store, "Cordialement, Ana", 1);
        let signatures = store.create_collection("Signatures", NOW).unwrap().id;
        let replies = store.create_collection("Réponses", NOW).unwrap().id;
        store.set_collection(item, Some(signatures)).unwrap();

        assert_eq!(
            store
                .rename_collection(signatures, "  Mes   signatures ")
                .unwrap(),
            Rename::Renamed(Collection {
                id: signatures,
                name: "Mes signatures".into(),
            })
        );
        // Changer seulement la casse de son propre nom est permis.
        assert_eq!(
            store
                .rename_collection(signatures, "mes signatures")
                .unwrap(),
            Rename::Renamed(Collection {
                id: signatures,
                name: "mes signatures".into(),
            })
        );
        assert_eq!(
            store.rename_collection(signatures, " \n ").unwrap(),
            Rename::EmptyName
        );
        assert_eq!(
            store.rename_collection(signatures, "RÉPONSES").unwrap(),
            Rename::NameTaken
        );
        assert_eq!(
            store.rename_collection(CollectionId(99), "Autre").unwrap(),
            Rename::Missing
        );
        drop(store);
        let store = Store::open(&path).unwrap();
        let names: Vec<_> = store
            .collections()
            .unwrap()
            .into_iter()
            .map(|c| (c.id, c.name))
            .collect();
        assert_eq!(
            names,
            [
                (signatures, "mes signatures".to_owned()),
                (replies, "Réponses".to_owned())
            ]
        );
        assert_eq!(collection_of(&store, item), Some(signatures));
    }

    #[test]
    fn the_shortcut_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.shortcut().unwrap(), None);
        store.set_shortcut("ctrl+alt+p").unwrap();
        drop(store);
        assert_eq!(
            Store::open(&path).unwrap().shortcut().unwrap().as_deref(),
            Some("ctrl+alt+p")
        );
    }

    #[test]
    fn items_of_collections_are_read_beyond_the_limit() {
        let mut store = Store::open_in_memory().unwrap();
        let old = capture(&mut store, "ancien rangé", 20);
        capture(&mut store, "b", 2);
        capture(&mut store, "c", 1);
        let signatures = store.create_collection("Signatures", NOW).unwrap().id;
        store.set_collection(old, Some(signatures)).unwrap();
        let read: Vec<String> = store
            .recent(2, 100)
            .unwrap()
            .into_iter()
            .map(|item| item.text)
            .collect();
        assert_eq!(read, ["ancien rangé", "c"]);
    }

    #[test]
    fn a_version_6_database_file_gets_collections() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasty.sqlite");
        let mut store = Store::open(&path).unwrap();
        let id = capture(&mut store, "texte", 1);
        // Ramène la base à la version 6, avec un reste de collection_id sans Collection.
        store
            .conn
            .execute_batch(
                "DROP INDEX items_by_collection;
                 DROP TABLE collections;
                 UPDATE items SET collection_id = 3;
                 UPDATE meta SET value = 6 WHERE key = 'schema_version';",
            )
            .unwrap();
        drop(store);

        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(collection_of(&store, id), None);
        assert!(store.collections().unwrap().is_empty());
        let collection = store.create_collection("Nouvelle", NOW).unwrap();
        assert!(store.set_collection(id, Some(collection.id)).unwrap());
        // Ni Rétention ni effacement ne le touchent.
        assert_eq!(store.clear_history().unwrap(), 0);
        assert_eq!(texts(&store), ["texte"]);
    }
}
