# Issue #2 — Socle : workspace 4 crates, barre des menus, Panneau ⌘⇧V

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** pasty se lance comme app de barre des menus (sans Dock) ; ⌘⇧V affiche/masque un Panneau flottant vide ; « Quitter » termine ; chaînes UI traduites en/fr.

**Architecture:** Workspace Cargo `crates/{core,store,platform,app}` (paquets `pasty-core`, `pasty-store`, `pasty-platform`, `pasty-app` ; `core` seul est un nom réservé de Rust). Dépendances : `app` → `store`, `platform` → `core`. `platform` enveloppe `tray-icon` (icône de barre des menus) et `global-hotkey` (raccourci global) et publie des `PlatformEvent` sur un canal ; `app` consomme ce canal dans une tâche GPUI et ouvre/ferme la fenêtre `PopUp`.

**Tech Stack:** Rust 1.100.1 (épinglé, `rust-toolchain.toml`), gpui =0.3.0, gpui_platform =0.3.0 (features `runtime_shaders`, `font-kit`), gpui-component =1.0.0, tray-icon 0.28, global-hotkey 0.11, futures 0.3, rusqlite (bundled), sys-locale, toml, serde.

**Spec:** issue https://github.com/tky0065/pasty/issues/2, `docs/specs/2026-12-14-pasty-v1.md`, ADRs 0001–0006.

## Global Constraints

- macOS 13 minimum, Intel et Apple Silicon. Pas de compilateur Metal requis (shaders compilés à l'exécution, ADR 0006).
- `core` ne dépend ni de GPUI ni de macOS (ADR 0001).
- Aucune chaîne visible codée en dur : tout passe par le catalogue en/fr ; anglais par défaut.
- Contrôles : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

## Review Focus

1. Langue macOS non gérée (ex. `de-DE`) → anglais (test `resolve_language`).
2. Variantes de locale `fr`, `fr-FR`, `fr_CA` → français (même test).
3. Clé manquante dans un catalogue → test de parité des clés en/fr.
4. ⌘⇧V déjà pris par une autre app → `register` échoue : l'app démarre quand même, avec un message en log (pas de panique).
5. Double ⌘⇧V rapide → bascule cohérente (une seule fenêtre au plus) : l'état « fenêtre ouverte » est mis à jour avant l'await d'ouverture.

---

### Task 1 : Socle complet

**Files:**
- Create: `Cargo.toml` (workspace, `resolver = "3"`, `[workspace.dependencies]` versions épinglées ci-dessus, `[workspace.lints]`), `rust-toolchain.toml`, `.gitignore` (`/target`, `.claude/worktrees/`)
- Create: `crates/core/src/{lib.rs,language.rs}` : `pub enum Language { En, Fr }`, `pub fn resolve_language(locale: Option<&str>) -> Language`
- Create: `crates/store/src/lib.rs` : `pub struct Store`, `Store::open(path: &Path) -> Result<Store>`, `Store::open_in_memory() -> Result<Store>`, `fn schema_version(&self) -> Result<u32>` (table `meta`, version 1)
- Create: `crates/platform/src/{lib.rs,hotkey.rs,menu_bar.rs}` : `pub enum PlatformEvent { TogglePanel, Quit }`, `pub struct Shortcut { pub modifiers, pub key }` avec `Shortcut::DEFAULT` (⌘⇧V) et `Shortcut::parse(&str) -> Option<Shortcut>` (format `"cmd+shift+v"`), `pub fn install(labels: MenuLabels, tx: UnboundedSender<PlatformEvent>) -> Result<PlatformHandles>` (crée tray + hotkey, garde les handles vivants), `pub struct MenuLabels { pub open: String, pub quit: String }`
- Create: `crates/app/src/{main.rs,i18n.rs,panel.rs}`, `crates/app/locales/{en.toml,fr.toml}` : `pub struct Catalog`, `Catalog::load(Language) -> Catalog`, `fn t(&self, key: &str) -> &str` (repli anglais puis clé)
- Create: `docs/adr/0006-toolchain-et-shaders-runtime.md`, `README.md` (build/run)

**Interfaces:**
- Produces: `pasty_core::{Language, resolve_language}`, `pasty_store::Store`, `pasty_platform::{PlatformEvent, Shortcut, MenuLabels, install}`, `pasty_app::panel::Panel` (vue GPUI vide), `i18n::Catalog`.

- [ ] **Step 1 : tests en échec**
  - `core` : `resolve_language(Some("fr-FR")) == Fr`, `Some("fr_CA") == Fr`, `Some("fr") == Fr`, `Some("de-DE") == En`, `None == En`, `Some("") == En`.
  - `store` : `Store::open_in_memory()?.schema_version()? == 1` ; `open` sur un fichier temporaire deux fois → toujours 1 (idempotent).
  - `platform` : `Shortcut::parse("cmd+shift+v") == Some(Shortcut::DEFAULT)` ; `parse("shift+cmd+V")` idem ; `parse("cmd+")` et `parse("")` → `None`.
  - `app` : parité des clés `en.toml` / `fr.toml` ; `Catalog::load(Fr).t("menu.quit") == "Quitter"` ; `Catalog::load(En).t("menu.open") == "Open pasty"` ; clé inconnue → renvoie la clé.
- [ ] **Step 2 :** `cargo test --workspace` → échec (symboles absents).
- [ ] **Step 3 :** implémenter. `main.rs` : `gpui_platform::application().run`, `set_activation_policy(Accessory)`, `install(...)` (en cas d'erreur de hotkey : log et continuer), tâche `cx.spawn` qui consomme `PlatformEvent` ; bascule du Panneau `WindowKind::PopUp`, sans barre de titre, 720×460 centré ; Échap et perte de focus ferment le Panneau (`on_action`/`observe_window_activation`). Langue via `sys_locale::get_locale()`.
- [ ] **Step 4 :** `cargo test --workspace`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` → verts.
- [ ] **Step 5 :** vérification manuelle : `cargo run -p pasty-app` ; icône dans la barre des menus, pas de Dock ; ⌘⇧V ouvre/ferme ; Échap et clic extérieur ferment ; « Quitter » termine ; capture d'écran.
- [ ] **Step 6 :** commit `feat: socle workspace, barre des menus et Panneau (refs tky0065/pasty#2)`.
