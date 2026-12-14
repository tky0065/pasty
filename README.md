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
