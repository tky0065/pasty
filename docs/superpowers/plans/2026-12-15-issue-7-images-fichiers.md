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
- **Vignette** calculée hors du thread principal après la Capture : l'image est enregistrée tout de suite (elle est donc dans le Panneau ouvert juste après), sa vignette et ses dimensions arrivent au tour suivant de la boucle de Capture (`Store::set_thumbnail`).
- **Icônes de fichiers** demandées au Finder (`NSWorkspace iconForFile`) à l'affichage, gardées par le Panneau le temps de son ouverture ; rien en base.
- **Images à l'écran** chargées par GPUI depuis le fichier, dans un cache d'images propre au Panneau, libéré à sa fermeture (mémoire au repos) ; l'image entière de l'Élément quitté est libérée à chaque changement de sélection.
- **Éléments sensibles (#14)** : le marqueur confidentiel vaut aussi pour images et fichiers (Capture, Rétention de 24 h, recollage marqué) ; masqués, ils n'affichent ni vignette, ni icône, ni dimensions, ni taille, y compris dans l'aperçu agrandi.
- **Schéma 5** (après le 4 de #14) : `items.kind`, `item_binaries.role/uti/width/height`.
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
- [x] Tests : `classify`, `keeps_binary`, `fingerprint_bytes`, `thumbnail` (PNG réduit, dimensions, données invalides), `file_paths`.
- [x] Implémenter, tests verts.

### Task 2 : store — schéma 4, images, fichiers, suppression, collage
- [x] Tests : capture d'image (contenu + vignette), déduplication, au-delà de 50 Mo, fichiers sans binaire (scénario 12), `delete_item`, Rétention, migration v3, collage.
- [x] Implémenter, tests verts.

### Task 3 : platform — lire et écrire images et fichiers
- [x] Tests sur un presse-papiers privé : aller-retour fichiers, image, texte ; icône d'un fichier.
- [x] Implémenter.

### Task 4 : app — Capture, collage, vignettes, aperçus, aperçu agrandi
- [x] Capture asynchrone des images, collage par type, Panneau (lignes, aperçu, agrandi, aide), textes fr/en.
- [x] impeccable audit + polish, captures clair/sombre.

### Task 5 : revue par un autre modèle, corrections, livraison sur `issue-7`

## Reçu de livraison

- Implémentation : Claude Opus 5.5 (seul auteur, réalisation directe sans sous-agents d'implémentation). Revue finale : agent neuf sur **Fable**, en lecture seule.
- Branche `issue-7`, partie de `d44046f` ; `origin/main` (0862b93, #14) fusionné dans la branche, conflits résolus (schéma 4 → 5, `ITEM_COLUMNS`, `Item.sensitive`, `use_for_paste` → `Pasted { content, sensitive }`, `platform` → `core`).
- Contrôles après fusion : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` verts (app 35, packaging 6, core 42, platform 24, store 45), `git diff --check` propre.

### Revue (Fable) : « à corriger avant fusion »

- Critique, collision du schéma 4 avec #14 : corrigé par la fusion (migration `< 5`, test v4 → v5 avec Éléments sensibles, test v3 → v5).
- Critique, `DESIGN.md` non commité : commité.
- Important, course à l'ouverture du Panneau (capture retenue pendant le calcul de la vignette) : l'image est enregistrée tout de suite, la vignette ensuite (`set_thumbnail`, testé).
- Important, mémoire du cache d'images : image entière libérée à chaque changement de sélection.
- Important, travail sur le thread principal : vignette hors du thread principal ; existence des fichiers lue une fois par ouverture. Restent sur le thread principal, assumés : empreinte et écriture d'une image (≤ 50 Mo) à la Capture, lecture de l'image au collage, icône Finder d'un fichier à son premier affichage.
- Important, TIFF stocké tel quel : assumé (recollage fidèle) ; une image de plus de 50 Mo est signalée dans le journal. Réencodage PNG à envisager si la taille gêne.
- Mineurs corrigés : fichier partiel supprimé si l'écriture échoue, pluriel « et 1 autre », image sans dimensions dimensionnée, commentaires (cache d'icônes, 50 Mo), DESIGN.md (texte de l'aperçu agrandi limité à 20 000 caractères).
- Mineurs différés : Utilisation comptée si l'image est illisible au collage ; jointure `recent()` sans index unique `(item_id, role)` (un seul contenu par image en pratique) ; chemin contenant `\n` ou non UTF-8 ; taille d'un dossier copié = celle de son inode ; `preview_area()` suppose des faits sur une ligne ; `public.jpeg` seul non lu.

### Contre-revue (Fable) : « bon pour fusion côté code, sous réserve de la checklist manuelle »

Aucun critique ni important. Mineurs corrigés : vignettes manquantes rattrapées au lancement (`Store::images_without_thumbnail`, testé) ; marges du masque en aperçu agrandi ; marqueur confidentiel testé pour fichiers et images. Mineurs assumés : un Panneau ouvert dans les ~300 ms qui suivent la copie montre l'image sans vignette (pastille « Image ») jusqu'à sa prochaine ouverture ; pendant le décodage d'une vignette, deux copies très rapprochées n'en font qu'une.

### Vérification manuelle (15 déc. 2026, debug, `PASTY_DATA_DIR` jetable)

- Capture réelle : PNG 2400 × 2400 (5,3 Mo) → contenu + vignette PNG 13 Ko dans `binaries/` ; deux fichiers dont une vidéo creuse de 2 Go → références, aucun binaire (scénario 12) ; texte → texte.
- Liste du Panneau (clair) vue : vignette de l'image avec « Image 2400 × 2400 », icônes Finder et noms des fichiers, barre d'aide `espace Agrandir`.
- Essai interrompu : la session macOS était en cours d'utilisation par une personne (fenêtre d'une autre app au premier plan) ; les frappes simulées de l'essai (↓ ×6, Espace) ont pu atteindre cette app. Essais GUI arrêtés.
- Restent à faire à la main : aperçu image et fichier (un, plusieurs, absent), aperçu agrandi (Espace/Échap/↑↓), mode sombre, recollage d'une capture dans Aperçu et Notes, recollage d'un fichier copié dans le Finder (URL `file:///.file/id=…`), « Copier l'image » de Safari et Chrome, mesures 50 ms / 60 Mo avec images.
- Point d'intégration avec #5 : la recherche devra laisser Espace taper un espace dans un champ non vide.
