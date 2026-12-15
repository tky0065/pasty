# Issue #6 — Texte enrichi, liens et couleurs : Représentations multiples et Coller sans mise en forme

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [x]`) syntax.

**Goal:** la Capture garde toutes les Représentations textuelles d'une copie (texte brut, RTF, HTML, URL) et en déduit le Type d'élément (texte, texte enrichi, lien, couleur) ; ⏎ restitue toutes les Représentations, ⇧⏎ colle le texte brut seul ; l'aperçu et la liste s'adaptent au type.

**Spec:** https://github.com/tky0065/pasty/issues/6, `docs/specs/2026-12-14-pasty-v1.md` (scénario 3), `GLOSSARY.md` (Représentation, Type d'élément, Coller sans mise en forme). En autopilot, le ticket `ready-for-agent` vaut spécification approuvée.

**Architecture:** `core` porte les règles pures : `Representation`, `ItemType` et `detect_item_type`, `parse_color`, `link_domain`, empreinte de toutes les Représentations, et `rich` (RTF et HTML → texte stylé pour l'aperçu). `store` passe au schéma 5 (colonne `items.item_type`, table `item_representations`), déduplique sur toutes les Représentations et rend les Représentations au collage. `platform` lit et réécrit les types textuels du presse-papiers. `app` : ⇧⏎, aperçus par type, marques de type dans la liste.

## Global Constraints

- `core` sans GPUI ni macOS ; `app` → `store` / `platform` → `core`.
- Une base v4 existante migre vers v5 sans perte ; les Éléments existants reçoivent leur Type (lien, couleur) à la migration.
- Comportement des Éléments sensibles inchangé : marqueur concealed remis au collage (⏎ et ⇧⏎), contenu masqué, et rien qui trahisse le contenu (ni pastille de couleur, ni marque de type, ni Type dans les faits) tant qu'il est masqué.
- Contrôles : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `git diff --check`.

## Décisions (autopilot, choix de l'implémenteur)

- **Représentations gardées** : texte brut (`public.utf8-plain-text`, toujours, dans `items.text`) plus, s'il y en a, `public.rtf`, `public.html` et `public.url`. Les types privés des apps, RTFD (qui embarque des images) et les images restent hors périmètre (#7). Une copie sans texte brut reste ignorée. Au-delà de 50 Mo en tout, les Représentations enrichies sont abandonnées et le texte brut gardé (limite de la spec).
- **Type d'élément**, par priorité : couleur (texte entier `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`, `rgb()`/`rgba()` en virgules ou espaces, alpha en nombre ou en %), puis lien (texte entier sans espace, `http://` ou `https://` et un hôte), puis texte enrichi (RTF ou HTML présent), sinon texte. Le Type est calculé à la Capture et stocké.
- **Domaine** : hôte de l'URL en minuscules, sans `www.`, sans identifiants ni port.
- **Déduplication** : deux copies sont identiques si leur texte brut et toutes leurs autres Représentations (type et octets, ordre indifférent) sont égaux. L'empreinte couvre toutes les Représentations et vaut l'ancienne empreinte du texte quand il n'y en a pas d'autre : les Éléments déjà en base se dédupliquent toujours.
- **Taille** : les Représentations enrichies comptent dans la Taille affichée, la Rétention et la taille totale ; `byte_size` reste la taille du texte brut (sert à détecter un extrait).
- **Aperçu enrichi** : RTF de préférence (Pages, TextEdit, Mail), sinon HTML (Chrome, Google Docs), lus par des analyseurs Rust purs : gras, italique, souligné, barré, paragraphes, listes. Lus à la sélection, pas à l'ouverture du Panneau (ouverture < 50 ms).
- **⇧⏎** : colle seulement le texte brut, quel que soit le Type ; sans permission Accessibilité, copie seulement, comme ⏎.

## Design (impeccable `shape`, mode Operate, sans tour de questions : hypothèses)

1. **Job :** reconnaître d'un coup d'œil ce qu'est un Élément (lien, couleur, texte mis en forme) et choisir de coller avec ou sans mise en forme.
2. **Liste :** marque de type de 12 pt à droite de la ligne, après le résumé : icône dessinée (SVG, trait 1,5) « lien » ou « texte enrichi » en encre atténuée (`marker-ink` sur le surligneur) ; pastille de la couleur 12 pt, rayon 2, filet d'un point. Texte brut : aucune marque (le cas courant reste silencieux). Élément sensible masqué : aucune marque.
3. **Aperçu texte enrichi :** même 13/20 et même encre, avec gras, italique, souligné, barré et paragraphes d'origine ; pas de polices ni de couleurs de la source (le papier reste la seule échelle).
4. **Aperçu lien :** icône lien 16 pt + domaine en 13 semi-gras, puis l'URL complète en 12/18 atténuée, coupée où il faut. Pas de carte (DESIGN.md refuse les cartes) : la « carte de lien » est ce bloc à plat.
5. **Aperçu couleur :** pastille de 64 pt, rayon 6, filet d'un point, puis la valeur copiée en 13 semi-gras et sa conversion (`#FF5733 · rgb(255, 87, 51)`) en 12 atténué. La couleur de l'Élément est du contenu : seule exception à la One Marker Rule, comme les icônes d'App.
6. **Faits :** une ligne « Type » (Texte, Texte enrichi, Lien, Couleur) après « Copié depuis », masquée avec le contenu d'un Élément sensible.
7. **Barre d'aide :** `⇧⏎ Sans mise en forme` après `⏎ Coller` quand l'Élément sélectionné est un texte enrichi.

## Tasks

### Task 1 : core
- [x] `Representation`, `ItemType`, `detect_item_type`, `parse_color`, `link_domain`, `content_fingerprint` ; tests.
- [x] `rich` : `parse_rtf`, `parse_html` → `StyledText` ; tests.

### Task 2 : store
- [x] Schéma 5 + migration v4 → v5 (types recalculés) ; `capture(Copy)` ; dédup sur toutes les Représentations ; `use_for_paste(id, mode)` ; `representations(id)` ; tailles.

### Task 3 : platform
- [x] `Copied::representations` ; `write(representations, concealed)`.

### Task 4 : app
- [x] ⇧⏎, aperçus par type, marques de type, faits, aide, chaînes fr/en, icônes SVG.
- [x] impeccable craft-floor, `audit`/`polish`, captures.
