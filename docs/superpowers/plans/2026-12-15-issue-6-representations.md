# Issue #6 — Texte enrichi, liens et couleurs : Représentations multiples et Coller sans mise en forme

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [x]`) syntax.

**Goal:** la Capture garde toutes les Représentations textuelles d'une copie (texte brut, RTF, HTML, URL) et en déduit le Type d'élément (texte, texte enrichi, lien, couleur) ; ⏎ restitue toutes les Représentations, ⇧⏎ colle le texte brut seul ; l'aperçu et la liste s'adaptent au type.

**Spec:** https://github.com/tky0065/pasty/issues/6, `docs/specs/2026-12-14-pasty-v1.md` (scénario 3), `GLOSSARY.md` (Représentation, Type d'élément, Coller sans mise en forme). En autopilot, le ticket `ready-for-agent` vaut spécification approuvée.

**Architecture:** `core` porte les règles pures : `Representation`, les Types texte enrichi, lien et couleur ajoutés à `ItemKind` (#7) et `detect_item_type`, `parse_color`, `link_domain`, empreinte de toutes les Représentations, et `rich` (RTF et HTML → texte stylé pour l'aperçu). `store` passe au schéma 6 (table `item_representations`, Type dans `items.kind`), déduplique sur toutes les Représentations et rend les Représentations au collage (`PasteContent::RichText`). `platform` lit et réécrit les types textuels du presse-papiers. `app` : ⇧⏎, aperçus par type, marques de type dans la liste.

## Global Constraints

- `core` sans GPUI ni macOS ; `app` → `store` / `platform` → `core`.
- Une base v5 existante migre vers v6 sans perte ; les textes existants reçoivent leur Type (lien, couleur) à la migration.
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
2. **Liste :** marque de type à la place des vignettes d'images de #7 (entre l'icône d'App et le texte, 20 pt, pour que les libellés s'alignent) : icône dessinée de 12 pt (SVG, trait 1,5) « lien » ou « texte enrichi » en encre atténuée (`marker-ink` sur le surligneur) ; pastille de la couleur de 20 pt, rayon 4, filet d'un point. Texte brut : aucune marque (le cas courant reste silencieux). Élément sensible masqué : aucune marque.
3. **Aperçu texte enrichi :** même 13/20 et même encre, avec gras, italique, souligné, barré et paragraphes d'origine ; pas de polices ni de couleurs de la source (le papier reste la seule échelle).
4. **Aperçu lien :** icône lien 16 pt + domaine en 13 semi-gras, puis l'URL complète en 12/18 atténuée, coupée où il faut. Pas de carte (DESIGN.md refuse les cartes) : la « carte de lien » est ce bloc à plat.
5. **Aperçu couleur :** pastille de 64 pt, rayon 6, filet d'un point, puis la valeur copiée en 13 semi-gras et sa conversion (`#FF5733 · rgb(255, 87, 51)`) en 12 atténué. La couleur de l'Élément est du contenu : seule exception à la One Marker Rule, comme les icônes d'App.
6. **Faits :** une ligne « Type » (Texte, Texte enrichi, Lien, Couleur, Image, Fichiers) après « Copié depuis », masquée avec le contenu d'un Élément sensible.
7. **Barre d'aide :** `⇧⏎ Sans mise en forme` après `⏎ Coller` quand l'Élément sélectionné est un texte enrichi.

## Tasks

### Task 1 : core
- [x] `Representation`, `ItemType`, `detect_item_type`, `parse_color`, `link_domain`, `content_fingerprint` ; tests.
- [x] `rich` : `parse_rtf`, `parse_html` → `StyledText` ; tests.

### Task 2 : store
- [x] Schéma 6 + migration v5 → v6 (types recalculés) ; `capture_rich_text(CopiedText)` ; dédup sur toutes les Représentations ; `use_for_paste(id, PasteFormat, now)` ; `representations(id)` ; tailles.

### Task 3 : platform
- [x] `Copied::representations` (textes seulement) ; `write_rich(text, representations, concealed)`.

### Task 4 : app
- [x] ⇧⏎, aperçus par type, marques de type, faits, aide, chaînes fr/en, icônes SVG.
- [x] impeccable craft-floor ; `audit`/`polish` sur le code (pas de capture : aucune entrée simulée permise pour ouvrir le Panneau, voir plus bas).

## Reçu de livraison

- Issue : tky0065/pasty#6, branche `issue-6`. Elle intègre origin/main (#7 f0b935c, #5 a88e9e6, #12 120016e) par merge, sans force-push. Ni fusion dans `main` ni clôture : c'est l'orchestrateur qui intègre.
- Implémenteur : Claude Opus 5.5. Revue : Claude Sonnet (agent neuf, en lecture seule). Verdict « approve with fixes », sans point critique.
- Constats traités :
  - **Aperçu enrichi (important).** Le Panneau ne lit plus que les 512 Kio de tête de chaque Représentation (`Store::representation_heads`). Le RTF saute sans convertir les données ignorées (`\pict`). Le HTML reste linéaire quand plus aucun `>` ne suit. Un Élément sensible masqué n'est plus lu.
  - **Couleurs (important).** `#123`, `#404` et `#2024` ne sont plus des couleurs : une forme courte exige une lettre. Au-delà de 64 caractères, aucun texte n'est une couleur.
  - **Constats mineurs.** `write_rich` écrit d'abord le texte brut, et une Représentation refusée ne vide plus le presse-papiers. `&#0;` est écarté. `font-weight: bold !important` est reconnu.
- Constats mineurs acceptés :
  - Les identifiants changeants de Google Docs font deux Éléments, conformément au critère « toutes les Représentations ».
  - Seule une partie des entités HTML nommées est reconnue. Un `>` dans une valeur d'attribut n'est pas géré. Côté RTF, `\ansicpg`, `\bin` et `\v` ne le sont pas non plus. Tout cela ne touche que l'aperçu : le collage rend les octets d'origine.
  - L'analyse reste sur la file principale, mais elle est bornée.
- Contrôles sur l'arbre final :
  - `cargo fmt --check` : vert.
  - `cargo clippy --workspace --all-targets -- -D warnings` : vert.
  - `cargo test --workspace` : app 49, packaging 6, core 83, platform 32, store 54, tous verts.
  - `git diff --check` : vert.
- Essais manuels restants (aucune frappe ni aucun clic simulé n'étaient permis) :
  - Scénario 3 : coller depuis Pages dans Mail avec ⏎ pour garder la mise en forme, et avec ⇧⏎ pour obtenir le texte brut, champ de recherche vide puis rempli.
  - Captures des aperçus texte enrichi, lien et couleur, et de leurs marques dans la liste, en clair et en sombre.
  - Copie concealed d'un RTF, d'un lien ou d'une couleur : rien n'est visible tant que l'Élément est masqué, et le marqueur est remis au collage.
  - Réactivité sur un gros RTF avec image.
