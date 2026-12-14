# Issue #15 — Distribution : .app, DMG non signé, icône provisoire

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** une commande documentée (`scripts/bundle.sh`) produit `pasty.app` (universel x86_64 + arm64, app de barre des menus, macOS 13+) et `pasty.dmg` (non signé, avec raccourci vers Applications) ; l'app a une icône provisoire ; le README explique build et installation.

**Architecture:** script shell sans dépendance (cargo + lipo + plutil + codesign ad hoc + hdiutil). Les métadonnées du bundle vivent dans `packaging/Info.plist` (gabarit, `@VERSION@` remplacé par la version du workspace). L'icône est dessinée en vecteur par un petit programme Swift/CoreGraphics (`packaging/icon/make-icon.swift`), rendu à chaque taille puis assemblé par `iconutil` ; le `.icns` produit est versionné pour que le build n'exige pas `swiftc`. Aucune modification des sources Rust de l'app (l'issue #3 les modifie en parallèle).

**Tech Stack:** bash, outils macOS des Command Line Tools (`lipo`, `plutil`, `codesign`, `hdiutil`, `iconutil`, `swiftc`), Rust 1.100.1 avec les cibles `x86_64-apple-darwin` et `aarch64-apple-darwin`.

**Spec:** issue https://github.com/tky0065/pasty/issues/15, `docs/specs/2026-12-14-pasty-v1.md` (Distribution, Icône), ADR 0005 (pas de CI), ADR 0006 (shaders à l'exécution).

## Décisions prises (autopilot, à vérifier par l'humain)

- **Identifiant de bundle :** `io.github.tky0065.pasty`.
- **Signature :** ad hoc (`codesign --sign -`), pas d'identité Developer ID ni de notarisation : l'app reste « non signée » au sens Gatekeeper (clic droit → Ouvrir), mais le bundle est scellé, ce qu'exigent les binaires arm64 sur Apple Silicon.
- **Info.plist :** `LSUIElement` = true (pas d'icône dans le Dock, même avant que l'app ne passe en `Accessory`), `LSMinimumSystemVersion` = 13.0, `CFBundleExecutable` = `pasty`, `CFBundleIconFile` = `AppIcon`, catégorie `public.app-category.productivity`, localisations en/fr.
- **Sorties :** `$CARGO_TARGET_DIR/dist/` (par défaut `target/dist/`), jamais versionnées.
- **Pas de `cargo-bundle`** : un script de 100 lignes, lisible, sans outil à installer.

## Brief de design (impeccable `shape`, hypothèses sans réponse humaine)

- **Public et lieux :** grand public ; l'icône se voit dans le Finder, le dossier Applications, Launchpad, la fenêtre du DMG, Lire les informations, Spotlight. Jamais dans le Dock (app de barre des menus).
- **Direction :** squircle macOS standard (grille 1024 : corps 824 × 824 décalé de 100, rayon ≈ 185, ombre portée douce), fond sarcelle en léger dégradé vertical, presse-papiers crème au centre avec pince sombre en haut : reprend la silhouette du glyphe de la barre des menus (`crates/platform/src/menu_bar.rs`). Trois lignes de « texte copié » sur la feuille.
- **Lisibilité :** la silhouette planchette + pince doit rester lisible à 16 px (contraste fort crème/sarcelle).
- **Provisoire :** pas de marque ni de lettrage ; le logo définitif est l'issue #16. Le caractère provisoire est écrit dans le README et en tête du générateur.
- **Anti-objectifs :** pas d'emoji ni de glyphe Unicode, pas de texte dans l'icône, pas de halo coloré sans décalage.

## Suivi de livraison

- Revue finale : modèle `fable` (implémenteur : Claude Opus 5.5), verdict APPROVE WITH MINOR, aucun constat critique ni important.
- Corrigés après revue : contrôle de `rustup`, refus d'une version non `N.N.N` (`CFBundleVersion`), vérification de la signature de la copie mise dans le DMG, README (origine du DMG, bouton « Terminé » sur macOS 15, `xcode-select --install`, autorisations à redonner après une mise à jour signée ad hoc).
- Reportés (mineurs) : chemins de build `/Users/...` visibles dans le binaire (`--remap-path-prefix`, rebuild complet) ; `build.target-dir` de la config cargo non lu (limite documentée dans le script) ; dérive entre `make-icon.swift` et le `.icns` versionné non détectée ; signature stable (Developer ID / notarisation) hors périmètre.
- Non vérifiable ici : lancement de la tranche arm64 sur un Mac Apple Silicon (machine Intel) ; parcours Gatekeeper d'un DMG téléchargé (quarantaine) sur macOS 14/15.

## Global Constraints

- macOS 13 minimum, binaire universel `x86_64` + `arm64`.
- Ne pas toucher aux sources Rust de `crates/app/src` ni créer `DESIGN.md` (issue #3 en parallèle).
- Contrôles : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

## Review Focus

1. Cible `aarch64-apple-darwin` absente → message clair avec la commande `rustup target add`, pas une erreur cargo obscure (test : lecture du script, vérification manuelle).
2. Version du gabarit désynchronisée de `Cargo.toml` → le script injecte la version du workspace (test : `info_plist_version_is_a_placeholder`).
3. `CFBundleExecutable` différent du nom du binaire Cargo → app qui ne se lance pas (test : `bundle_executable_matches_cargo_bin`).
4. Relancer le script avec un `pasty.app`/`pasty.dmg` déjà présents → sortie remplacée proprement (vérification manuelle : deux exécutions).
5. `.icns` invalide ou sans grande taille → icône générique dans le Finder (test : `app_icon_is_a_valid_icns_with_retina_sizes`).

---

### Task 1 : empaquetage complet

**Files:**
- Create: `packaging/Info.plist`, `packaging/icon/make-icon.swift`, `packaging/AppIcon.icns`, `scripts/make-icon.sh`, `scripts/bundle.sh`
- Create (test): `crates/app/tests/packaging.rs`
- Modify: `README.md` (sections build du DMG, installation d'une app non signée)

**Interfaces:**
- `scripts/bundle.sh` : sans argument ; écrit `$CARGO_TARGET_DIR/dist/pasty.app` et `$CARGO_TARGET_DIR/dist/pasty.dmg` ; code de sortie ≠ 0 si une étape ou une vérification échoue (archs `lipo`, `plutil -lint`, `codesign --verify`).
- `scripts/make-icon.sh` : régénère `packaging/AppIcon.icns` depuis `packaging/icon/make-icon.swift`.
- `make-icon.swift` : `make-icon <taille-px> <sortie.png>`.

- [x] **Step 1 : tests qui échouent** (`crates/app/tests/packaging.rs`) : `info_plist_is_valid` (`plutil -lint`), `info_plist_declares_a_menu_bar_app_for_macos_13` (`LSUIElement` true, `LSMinimumSystemVersion` "13.0", `CFBundleIdentifier` "io.github.tky0065.pasty", `CFBundlePackageType` "APPL", `CFBundleIconFile` "AppIcon"), `bundle_executable_matches_cargo_bin` (`CFBundleExecutable` == `[[bin]] name` de `crates/app/Cargo.toml`), `info_plist_version_is_a_placeholder` (`@VERSION@`), `app_icon_is_a_valid_icns_with_retina_sizes` (magie `icns`, taille déclarée = taille du fichier, types `ic10`, `ic07` et `ic11` présents), `bundle_script_is_executable_and_parses` (bit x, `bash -n`).
- [x] **Step 2 :** `cargo test -p pasty-app --test packaging` → FAIL (fichiers absents).
- [x] **Step 3 :** écrire `Info.plist`, le générateur d'icône + `make-icon.sh`, produire `AppIcon.icns`, écrire `bundle.sh`.
- [x] **Step 4 :** `cargo test -p pasty-app --test packaging` → PASS.
- [x] **Step 5 :** `scripts/bundle.sh` → `.app` et `.dmg` ; `lipo -info` → `x86_64 arm64` ; lancer le `.app` (tranche x86_64) depuis le DMG monté : processus vivant, item de barre des menus, aucune fenêtre dans le Dock ; capture du DMG monté et de l'icône dans le Finder.
- [x] **Step 6 :** README ; `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` ; commit.
