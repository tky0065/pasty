# Workspace Cargo en quatre crates à dépendances unidirectionnelles

L'architecture doit rester simple à comprendre. Le code est donc un workspace Cargo de quatre crates, chacune avec une responsabilité unique : `core` (modèle, recherche, règles de rétention ; Rust pur, sans macOS ni UI), `store` (persistance SQLite), `platform` (presse-papiers macOS, raccourci global, simulation du collage, Accessibilité) et `app` (UI GPUI, assemblage). Les dépendances vont dans un seul sens : `app` → `store`/`platform` → `core`. `core` ne connaît ni GPUI ni macOS.

## Considered Options

- Une seule crate avec des modules : plus simple au départ, mais les frontières finissent par fuir (l'UI qui appelle SQLite directement).
- Hexagonal complet, avec des traits pour chaque port : trop de cérémonie pour la taille du produit.

## Noms des paquets

Les dossiers sont `crates/core`, `crates/store`, `crates/platform` et `crates/app`, mais les paquets Cargo s'appellent `pasty-core`, `pasty-store`, `pasty-platform` et `pasty-app` : un paquet nommé `core` masquerait la bibliothèque standard `core` de Rust. On lance donc l'app avec `cargo run -p pasty-app`.
