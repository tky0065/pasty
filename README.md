# pasty

Gestionnaire de presse-papiers pour macOS, en Rust + [GPUI](https://gpui.rs). Voir `PRODUCT.md` et `docs/specs/`.

## Prérequis

- macOS 13 ou plus récent (Intel ou Apple Silicon).
- [rustup](https://rustup.rs). La toolchain du projet (Rust 1.100.1) s'installe automatiquement grâce à `rust-toolchain.toml`.
- Les Command Line Tools d'Xcode suffisent : les shaders Metal sont compilés à l'exécution (ADR 0006).

## Lancer

```sh
cargo run -p pasty-app
```

pasty apparaît dans la barre des menus, sans icône dans le Dock. Chaque texte copié rejoint l'Historique ; ⌘⇧V ouvre ou ferme le Panneau.

L'Historique est conservé dans `~/Library/Application Support/pasty/pasty.sqlite` (ADR 0003). Pour essayer sans toucher à ses vraies données, et mesurer l'ouverture du Panneau :

```sh
PASTY_DATA_DIR=/tmp/pasty-essai PASTY_TIMING=1 cargo run -p pasty-app
```

## Installer

pasty n'est pas encore publié : construisez d'abord `pasty.dmg` (voir « Construire l'app et le DMG » ci-dessous).

1. Ouvrez `pasty.dmg`, puis glissez **pasty** sur le raccourci **Applications**.
2. pasty n'est pas signé par Apple : au premier lancement, macOS refuse de l'ouvrir par un double-clic. Dans le dossier Applications, faites **clic droit (ou Contrôle-clic) sur pasty → Ouvrir**, puis confirmez avec **Ouvrir**. Les lancements suivants se font normalement.
3. Si macOS ne propose pas « Ouvrir » (macOS 15 et plus récents) : essayez d'ouvrir pasty une fois et fermez l'alerte avec **Terminé** (pas « Placer dans la corbeille »), puis allez dans **Réglages Système → Confidentialité et sécurité** et cliquez sur **Ouvrir quand même** en face de pasty.

pasty apparaît alors dans la barre des menus (pas dans le Dock).

## Construire l'app et le DMG

```sh
xcode-select --install                                        # une seule fois, si besoin
rustup target add x86_64-apple-darwin aarch64-apple-darwin   # une seule fois
scripts/bundle.sh
```

Le script compile pasty pour Intel et Apple Silicon, assemble un binaire universel et produit, dans `target/dist/` (ou `$CARGO_TARGET_DIR/dist/`) :

- `pasty.app` : app de barre des menus (`LSUIElement`), macOS 13 minimum, identifiant `io.github.tky0065.pasty`, signée seulement ad hoc (la signature change à chaque build : après une mise à jour, macOS peut redemander les autorisations déjà accordées) ;
- `pasty.dmg` : image disque non signée contenant l'app et un raccourci vers Applications.

Les métadonnées du bundle sont dans `packaging/Info.plist` (la version vient de `Cargo.toml`). L'icône `packaging/AppIcon.icns` est **provisoire** (logo définitif : issue #16) ; elle est dessinée par `packaging/icon/make-icon.swift` et se régénère avec `scripts/make-icon.sh`.

## Contrôles

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Architecture

Quatre crates, avec des dépendances dans un seul sens (ADR 0001) :

| Crate | Rôle |
|---|---|
| `crates/core` (`pasty-core`) | Modèle et règles, en Rust pur, sans macOS ni UI |
| `crates/store` (`pasty-store`) | Base SQLite locale |
| `crates/platform` (`pasty-platform`) | macOS : barre des menus, raccourci global, presse-papiers |
| `crates/app` (`pasty-app`) | Interface GPUI et assemblage |
