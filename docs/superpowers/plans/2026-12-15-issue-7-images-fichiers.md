# Issue #7 — Images et fichiers : capture, aperçu agrandi et limite de 50 Mo par Élément

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** les images copiées (captures d'écran, images du navigateur) et les fichiers copiés dans le Finder deviennent des Éléments de type image ou fichier. Vignette dans la liste, image entière ou icône et nom du fichier dans l'aperçu, Espace ouvre un aperçu agrandi. Au-delà de 50 Mo, seul le texte ou la référence est gardé. Coller une image ou un fichier marche comme pour le texte.

**Architecture:**
- `core` : `ItemKind` (texte, image, fichier), `classify` (quel Type d'élément retenir d'après les Représentations présentes), `MAX_BINARY_BYTES` / `keeps_binary`, `fingerprint_bytes`, `thumbnail` (décodage et réduction en PNG, crate `image` déjà tirée par GPUI), champs `kind` et `image` (`ImageFiles`) sur `Item`, `Item::file_paths`.
- `store` : schéma 4 (`items.kind`, `item_binaries.role/uti/width/height`), `capture_image`, `capture_files`, `delete_item`, `use_for_paste` renvoie un `PasteContent` (texte, fichiers ou binaire + type), `recent` lit le type et les chemins des binaires.
- `platform` : le presse-papiers lit fichiers (`public.file-url`), images (`public.png` puis `public.tiff`) et texte, et écrit les trois ; `file_icon_tiff` donne l'icône Finder d'un fichier.
- `app` : la Capture prépare la vignette hors du thread principal ; le Panneau montre vignettes, aperçu image/fichier, et l'aperçu agrandi (Espace).

**Spec:** https://github.com/tky0065/pasty/issues/7, `docs/specs/2026-12-14-pasty-v1.md` (scénario 12), ADR 0003.

## Global Constraints

- `core` sans GPUI ni macOS ; `app` → `store` / `platform` → `core`.
- Une base de version 3 migre vers 4 sans perte (test sur fichier v3).
- Contrôles : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `git diff --check`.

## Décisions (autopilot, choix de l'implémenteur)

- **Type d'élément** (`core::classify`) : des fichiers → fichier (le Finder ajoute aussi une icône et les noms en texte) ; sinon une image sans texte, ou dont le texte n'est qu'une adresse web (copie d'image d'un navigateur) → image ; sinon du texte → texte (Word, Excel ou Keynote joignent un rendu image au texte : l'utilisateur attend du texte) ; sinon une image seule → image.
- **Fichiers** : toujours des références (chemins), jamais leur contenu, quelle que soit la taille : le scénario 12 (vidéo de 2 Go) en découle. Le texte de l'Élément est la liste des chemins, un par ligne ; la déduplication porte sur cette liste.
- **Images** : un binaire « contenu » (PNG de préférence, sinon TIFF, avec son type) et un binaire « vignette » (PNG de 128 px de côté au plus) dans `binaries/`. Dimensions d'origine notées sur le binaire. La déduplication compare l'empreinte FNV des octets, la taille puis les octets du fichier.
- **50 Mo** = 50 000 000 octets (base 1 000, comme les tailles affichées). Au-delà, le presse-papiers ne copie pas l'image : l'Élément devient du texte s'il y en a, sinon rien n'est capturé. `Store::capture_image` applique la même règle par sécurité.
- **Vignette** préparée sur l'exécuteur d'arrière-plan pendant la Capture périodique (décoder une capture Retina prend plus d'une image) ; synchrone seulement pour la lecture faite à l'ouverture du Panneau.
- **Icônes de fichiers** demandées au Finder (`NSWorkspace iconForFile`) à l'affichage, gardées par le Panneau le temps de son ouverture ; rien en base.
- **Images à l'écran** chargées par GPUI depuis le fichier, dans un cache d'images propre au Panneau, libéré à sa fermeture (mémoire au repos).
- **Aperçu agrandi** dans le Panneau, pas une fenêtre Quick Look : il couvre tout le Panneau, Espace ou Échap le referme, ↑/↓ changent d'Élément, ⏎ colle toujours. Quand la recherche (#5) arrivera, Espace devra rester une frappe dans le champ non vide : à trancher à l'intégration.
- **Taille** affichée : celle de l'image pour une image, celle des fichiers sur le disque pour des fichiers (lue à l'affichage), celle du texte sinon.
- **Supprimer un Élément** : `Store::delete_item` (fichiers binaires compris) pour ⌘⌫ (#5) ; pas d'UI de suppression ici.

## Brief de design (impeccable shape, sans tour de questions : agent sans outil de question)

- Surface : Panneau existant, mode Operate, direction « surligneur sur cahier ligné » inchangée. Hypothèses notées, pas de nouvelle direction.
- Ligne d'image : icône d'App, vignette de 20 pt dans un cadre `key` à rayon 4, libellé « Image » suivi des dimensions en encre atténuée. Ligne de fichier : icône d'App, icône Finder 16 pt, nom du fichier (« et N autres »).
- Aperçu image : l'image entière, ajustée sans recadrage, sur le papier d'aperçu, cernée d'un filet de 1 px. Aperçu fichier : icône 64 pt, nom en 13 semi-gras, dossier en 12 atténué ; plusieurs fichiers → liste de lignes de 32 pt ; fichier absent → mention atténuée « Introuvable sur ce Mac ». Faits : Dimensions pour une image.
- Aperçu agrandi : plein Panneau sur papier d'aperçu, bande du haut de 44 pt (titre de l'Élément, keycaps `espace`/`esc` Fermer), contenu en marges de 16 pt ; texte complet défilable en 13/20. Aucun surligneur, aucune ombre, aucune animation.
- Barre d'aide : `espace Agrandir` ajouté après `↑ ↓`.

## Review Focus

1. Recollage fidèle : image dans Aperçu/Notes, fichiers dans le Finder ; le changement fait par pasty n'est pas recapturé.
2. Scénario 12 et limite de 50 Mo : aucun binaire stocké au-delà.
3. Suppression (Rétention, effacement, `delete_item`) : vignette et contenu supprimés.
4. Migration v3 → v4 sans perte ; un texte ne fusionne jamais avec un Élément fichier de même texte.

---

### Task 1 : core — Type d'élément, règles et vignettes
- [ ] Tests : `classify`, `keeps_binary`, `fingerprint_bytes`, `thumbnail` (PNG réduit, dimensions, données invalides), `file_paths`.
- [ ] Implémenter, tests verts.

### Task 2 : store — schéma 4, images, fichiers, suppression, collage
- [ ] Tests : capture d'image (contenu + vignette), déduplication, au-delà de 50 Mo, fichiers sans binaire (scénario 12), `delete_item`, Rétention, migration v3, collage.
- [ ] Implémenter, tests verts.

### Task 3 : platform — lire et écrire images et fichiers
- [ ] Tests sur un presse-papiers privé : aller-retour fichiers, image, texte ; icône d'un fichier.
- [ ] Implémenter.

### Task 4 : app — Capture, collage, vignettes, aperçus, aperçu agrandi
- [ ] Capture asynchrone des images, collage par type, Panneau (lignes, aperçu, agrandi, aide), textes fr/en.
- [ ] impeccable audit + polish, captures clair/sombre.

### Task 5 : revue par un autre modèle, corrections, livraison sur `issue-7`
