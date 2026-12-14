# Issue #3 — Capture du texte copié et Historique dans le Panneau

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** chaque texte copié devient un Élément (avec son App source) enregistré en SQLite ; un contenu identique recopié remonte en tête avec Utilisations + 1 ; le Panneau affiche l'Historique groupé par jour, ↑/↓ et aperçu à droite ; `DESIGN.md` fixe la direction visuelle.

**Architecture:** `core` porte le modèle (`Item`, `AppSource`, `Timestamp`), l'empreinte de déduplication, la règle de recopie, le regroupement par jour et la taille lisible. `store` persiste (`items`, `apps` avec l'icône) et applique la déduplication dans une transaction. `platform` lit le presse-papiers (`changeCount`, texte brut) et l'app au premier plan (nom, bundle id, icône TIFF 64 px). `app` interroge le presse-papiers toutes les 300 ms sur le thread principal, enregistre, et rend le Panneau (liste `gpui::list` à hauteurs variables, aperçu).

**Tech Stack:** Rust 1.100.1, gpui =0.3.0, rusqlite 0.37 (bundled), chrono 0.4 (`clock`) pour les dates locales, objc2-app-kit 0.3 (`NSPasteboard`, `NSImage`, `NSImageRep`), objc2-foundation 0.3.

**Spec:** issue https://github.com/tky0065/pasty/issues/3, `docs/specs/2026-12-14-pasty-v1.md` (scénarios 1 et 2), ADR 0001–0006, `.impeccable/surfaces/crates-app-src-panel-rs.md` (direction visuelle).

## Global Constraints

- `core` sans GPUI ni macOS ; dépendances `app` → `store`/`platform` → `core`.
- `unsafe_code = "deny"` : uniquement des méthodes objc2 sûres (type de presse-papiers créé par `NSString::from_str("public.utf8-plain-text")`, pas le static extern).
- Aucune chaîne visible en dur : catalogue en/fr (parité testée).
- Données : `~/Library/Application Support/pasty/pasty.sqlite`, ou `$PASTY_DATA_DIR/pasty.sqlite` si défini (tests manuels).
- Contrôles : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

## Décisions (autopilot, notées comme choix de l'implémenteur)

- Déduplication sur égalité exacte du texte (empreinte FNV-1a 64 bits indexée + comparaison du texte). Un texte vide n'est pas capturé.
- Une recopie met à jour l'App source avec celle de la dernière copie.
- Liste : `gpui::list` (hauteurs variables pour les en-têtes de jour) plutôt que gpui-component, qui entrera avec le champ de recherche (#5). Le Panneau charge les 1 000 Éléments les plus récents.
- Le Panneau n'est pas rafraîchi en direct pendant qu'il est ouvert ; il relit le presse-papiers puis l'Historique à l'ouverture, en ne chargeant que les 20 000 premiers caractères de chaque texte (colonne `byte_size` pour la taille).
- pasty lui-même n'est jamais App source ; une recopie prend toujours une date postérieure au plus récent Élément (horloge qui recule).
- Schéma : migration de la version 1 à 2 (tables `items` et `apps`).

## Review Focus

1. Recopie du même texte depuis une autre app → un seul Élément, Utilisations = 2, App source = la dernière (test store).
2. Textes différents de même empreinte (collision) → deux Éléments distincts (test store qui force la même empreinte).
3. Base de version 1 existante (issue #2) → migrée vers 2 sans perte (test store).
4. Changement de jour : un Élément d'hier copié à 23:59 et un d'aujourd'hui à 00:01 → deux groupes (test core).
5. Historique vide → état vide explicatif ; ↑/↓ sans Élément ne plante pas (test app sur la logique de sélection).

---

### Task 1 : core — modèle, déduplication, jours, taille

**Files:** Create `crates/core/src/{item.rs,day.rs,size.rs}` ; modify `crates/core/src/lib.rs`, `crates/core/Cargo.toml` (chrono).

**Interfaces (produit):**
- `pub struct Timestamp(pub i64)` (ms Unix) ; `Timestamp::now()`, `fn local_date(self) -> NaiveDate`, `fn local_time(self) -> NaiveTime`.
- `pub struct AppSource { pub bundle_id: Option<String>, pub name: String }`.
- `pub struct ItemId(pub i64)` ; `pub struct Item { id, text, app: Option<AppSource>, first_copied_at, last_copied_at, uses: u32 }` ; `fn byte_size(&self) -> u64`.
- `pub fn fingerprint(text: &str) -> i64` (FNV-1a 64, réinterprété en i64).
- `pub fn is_capturable(text: &str) -> bool` (non vide).
- `impl Item { pub fn recopied(self, app: Option<AppSource>, now: Timestamp) -> Item }` (uses + 1, last_copied_at = now, app remplacée si fournie).
- `pub enum DayBucket { Today, Yesterday, Earlier(NaiveDate) }`, `pub fn day_bucket(date, today) -> DayBucket`, `pub fn group_by_day(dates: &[NaiveDate], today) -> Vec<DayGroup>` avec `DayGroup { bucket, start: usize, len: usize }` (entrée déjà triée du plus récent au plus ancien).
- `pub enum SizeUnit { Bytes, Kilobytes, Megabytes }`, `pub fn human_size(bytes: u64) -> (f64, SizeUnit)` (base 1 000, comme le Finder).

- [ ] Tests : empreinte stable et différente pour deux textes ; `recopied` → uses 2, date mise à jour, `first_copied_at` inchangée ; groupes Aujourd'hui/Hier/date, deux jours distincts à 23:59/00:01 ; `human_size(42) == (42., Bytes)`, `1_200 → (1.2, Kilobytes)`, `3_400_000 → (3.4, Megabytes)`.
- [ ] Implémenter, tests verts.

### Task 2 : store — tables, capture dédupliquée, lecture

**Files:** modify `crates/store/src/lib.rs`, `crates/store/Cargo.toml` (pasty-core), `Cargo.toml` (`pasty-store` et `chrono` dans `[workspace.dependencies]`).

**Interfaces:** `Store::capture_text(&mut self, text: &str, app: Option<&AppSource>, now: Timestamp) -> Result<Option<Captured>>` avec `Captured { id: ItemId, is_new: bool }` ; `Store::recent(&self, limit: usize) -> Result<Vec<Item>>` (ordre `last_copied_at DESC, id DESC`) ; `Store::save_app_icon(&self, bundle_id: &str, icon: &[u8]) -> Result<()>` ; `Store::has_app_icon(&self, bundle_id) -> Result<bool>` ; `Store::app_icons(&self) -> Result<Vec<(String, Vec<u8>)>>` ; `schema_version() == 2`.

- [ ] Tests d'intégration sur fichier temporaire : capture puis réouverture → Élément présent ; recopie → 1 Élément, uses 2, en tête devant un Élément plus récent ; App source mise à jour ; texte vide refusé (`capture_text` renvoie `Ok(None)`) ; migration d'une base v1 ; icônes enregistrées puis relues.
- [ ] Implémenter, tests verts.

### Task 3 : platform — presse-papiers et App source

**Files:** Create `crates/platform/src/clipboard.rs` ; modify `lib.rs`, `focus.rs` si besoin, `Cargo.toml` (objc2-foundation, features `NSPasteboard`, `NSImage`, `NSImageRep`).

**Interfaces:** `pub struct ClipboardWatcher` : `new() -> Self` (retient le `changeCount` courant, ne capture donc pas ce qui était là avant le lancement), `poll(&mut self) -> Option<Copied>` ; `pub struct Copied { pub text: String, pub app: Option<FrontApp> }` ; `pub struct FrontApp { pub bundle_id: Option<String>, pub name: String, .. }` avec `fn icon_tiff(&self) -> Option<Vec<u8>>` (représentation la plus proche de 64 px, une seule, en TIFF). Logique pure testée : `ChangeTracker::changed(&mut self, count: isize) -> bool`.

- [ ] Tests : `ChangeTracker` (même compteur → faux, nouveau → vrai une fois) ; `icon_tiff` de Finder (`com.apple.finder`) décodable et < 100 Ko.
- [ ] Implémenter, tests verts.

### Task 4 : app — capture en tâche de fond, Panneau Historique, DESIGN.md

**Files:** Create `crates/app/src/{theme.rs,history_view.rs,format.rs,data_dir.rs}` ; modify `main.rs`, `panel.rs`, `locales/*.toml`, `Cargo.toml` ; create `DESIGN.md`.

**Interfaces:** `data_dir(env: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf>` ; `format::day_header(bucket, today, &Catalog) -> String`, `format::size(bytes, &Catalog) -> String`, `format::copied_at(ts, today, &Catalog) -> String` ; `Selection { index: Option<usize>, len }` avec `next()`, `previous()` (bornées) ; `Theme::for_appearance(WindowAppearance) -> Theme`.

- [ ] Tests : `data_dir` (variable prioritaire, sinon `~/Library/Application Support/pasty`) ; en-têtes « Aujourd'hui », « Hier », « lundi 7 décembre » / « Monday, December 7 », année ajoutée hors année courante ; tailles fr « 1,2 Ko », en « 1.2 KB », « 42 octets » ; sélection bornée et vide.
- [ ] Boucle de capture : timer 300 ms, `watcher.poll()`, `store.capture_text`, icône enregistrée si absente.
- [ ] Panneau : bande haute réservée (recherche/Filtres), liste groupée par jour avec icône, sélection surlignée, aperçu (contenu + App source, date, taille, Utilisations), barre d'aide ↑↓/Échap, état vide, clair/sombre.
- [ ] impeccable : craft-floor avant l'UI ; audit + polish après ; captures clair et sombre ; `DESIGN.md` (documenteur).
- [ ] Vérification manuelle scénarios 1 et 2 avec `PASTY_DATA_DIR` temporaire, redémarrage conservant l'Historique.
