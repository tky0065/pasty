---
name: pasty
description: Un cahier ligné sur le Mac, où la ligne que vous allez coller est passée au surligneur.
colors:
  paper-shell-light: "#eceff3"
  paper-list-light: "#f4f6f9"
  paper-preview-light: "#fcfdfe"
  rule-light: "#d5dae2"
  ink-light: "#1b1e23"
  ink-muted-light: "#5b6270"
  hover-light: "#e6e9ef"
  key-light: "#dfe3ea"
  thumb-light: "#c3c9d2"
  marker-light: "#f7e36a"
  graphite-shell-dark: "#1a1c20"
  graphite-list-dark: "#1f2125"
  graphite-preview-dark: "#15171a"
  rule-dark: "#30343b"
  ink-dark: "#eceef2"
  ink-muted-dark: "#a1a7b2"
  hover-dark: "#2a2d33"
  key-dark: "#2e3238"
  thumb-dark: "#454a53"
  marker-dark: "#d9c24f"
  marker-ink: "#1b1e23"
typography:
  body:
    fontFamily: ".SystemUIFont"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: "20px"
  title:
    fontFamily: ".SystemUIFont"
    fontSize: "13px"
    fontWeight: 600
  facts:
    fontFamily: ".SystemUIFont"
    fontSize: "12px"
    fontWeight: 400
  label:
    fontFamily: ".SystemUIFont"
    fontSize: "11px"
    fontWeight: 600
  help:
    fontFamily: ".SystemUIFont"
    fontSize: "11px"
    fontWeight: 400
  monogram:
    fontFamily: ".SystemUIFont"
    fontSize: "10px"
    fontWeight: 600
rounded:
  xs: "2px"
  sm: "4px"
  md: "6px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "16px"
  xl: "20px"
  xxl: "24px"
components:
  row:
    backgroundColor: "{colors.paper-list-light}"
    textColor: "{colors.ink-light}"
    typography: "{typography.body}"
    rounded: "{rounded.md}"
    height: "32px"
    padding: "0 8px"
  row-hover:
    backgroundColor: "{colors.hover-light}"
  row-selected:
    backgroundColor: "{colors.marker-light}"
    textColor: "{colors.marker-ink}"
  day-header:
    textColor: "{colors.ink-muted-light}"
    typography: "{typography.label}"
    padding: "16px 16px 4px"
  keycap:
    backgroundColor: "{colors.key-light}"
    textColor: "{colors.ink-light}"
    typography: "{typography.help}"
    rounded: "{rounded.sm}"
    padding: "0 4px"
  monogram-chip:
    backgroundColor: "{colors.key-light}"
    textColor: "{colors.ink-muted-light}"
    typography: "{typography.monogram}"
    rounded: "{rounded.sm}"
    size: "16px"
  scroll-thumb:
    backgroundColor: "{colors.thumb-light}"
    rounded: "{rounded.xs}"
    width: "4px"
  help-bar:
    backgroundColor: "{colors.paper-shell-light}"
    textColor: "{colors.ink-muted-light}"
    typography: "{typography.help}"
    height: "28px"
    padding: "0 16px"
---

# Design System: pasty

## Overview

**Creative North Star: "Le surligneur sur le cahier ligné"**

Le Panneau est une page de cahier : fond papier froid (graphite bleuté en sombre), filets d'un point entre les zones, police système uniquement. La ligne que ⏎ va coller est passée au surligneur. Rien d'autre dans l'interface n'a de couleur franche.

Mode Operate : on ouvre le Panneau en plein travail, on choisit, on le referme. La densité est celle d'une liste macOS (lignes de 32 pt, texte de 13 pt) et les conventions suivent les Human Interface Guidelines. Le système refuse la liste grise, la sélection bleue système et les cartes. Il ne dépend d'aucun effet : tout passe par le papier, le filet et le surligneur.

**Key Characteristics:**
- Une seule couleur franche, le surligneur, réservée à l'Élément sélectionné.
- Trois couches de papier : cadre, liste (un peu plus profonde), aperçu (la plus claire, le contenu prime).
- Filets de 1 px entre toutes les régions, aucune ombre.
- Grille de 4 pt ; une seule famille de police (celle du système).
- Clair et sombre suivent l'apparence du système.

## Colors

Neutres froids (le bleu domine toujours le rouge) et un unique surligneur chaud. Les valeurs sont dans l'en-tête ; elles viennent de `crates/app/src/theme.rs`, qui est la source normative.

### Primary
- **Surligneur jaune** (`marker-light`) : fond de l'Élément sélectionné, et rien d'autre. En sombre, **Marqueur ocre** (`marker-dark`), à peine adouci. Le texte posé dessus est toujours `marker-ink`, y compris en sombre, pour garder un contraste d'au moins 7:1.

### Neutral
- **Papier du cadre** (`paper-shell-*`) : bande du haut, barre d'aide, fond de la fenêtre.
- **Papier de la liste** (`paper-list-*`) : colonne gauche, un cran plus profond que l'aperçu.
- **Papier de l'aperçu** (`paper-preview-*`) : zone de lecture et états vides, la plus claire en clair et la plus sombre en sombre.
- **Filet** (`rule-*`) : tous les séparateurs de 1 px.
- **Encre** (`ink-*`) et **Encre atténuée** (`ink-muted-*`) : texte principal ; en-têtes de jour, libellés des faits, aide, indices. L'encre atténuée passe 4,5:1 sur toutes les surfaces.
- **Survol** (`hover-*`) : fond d'une ligne survolée non sélectionnée.
- **Touche** (`key-*`) : fond des keycaps et de la pastille d'initiale. **Repère** (`thumb-*`) : curseur de défilement.

### Named Rules
**The One Marker Rule.** Le surligneur ne marque que ce sur quoi ⏎ agit. Ni filtre actif, ni bouton, ni focus de champ, ni badge ne l'utilisent. Les icônes d'App, les images et la couleur d'un Élément de type couleur (du contenu, pas de l'interface) sont les seules autres couleurs à l'écran.
**The Cold Paper Rule.** Tout neutre garde b >= r. Pas de gris chaud ni de noir pur.

## Typography

**Police unique :** police système (`.SystemUIFont`), aucune autre famille. Pas de police d'affichage.

**Character:** neutre et native ; la hiérarchie vient de deux tailles dominantes (13 et 11/12) et de la graisse semi-grasse, jamais de la taille seule.

### Hierarchy
- **Body** (400, 13/20) : texte des lignes (taille 13, ligne unique tronquée) et contenu de l'aperçu (interligne 20).
- **Title** (600, 13) : titre de la bande du haut, titre des états vides.
- **Facts** (400, 12) : paires libellé/valeur sous l'aperçu et texte d'indice des états vides ; libellés en encre atténuée.
- **Label** (600, 11) : en-têtes de jour, en encre atténuée, sans capitales.
- **Help** (400, 11) : barre d'aide, encre atténuée ; le texte de la touche passe en encre pleine.
- **Monogram** (600, 10) : initiale dans la pastille de 16 pt, seule exception sous 11.

### Named Rules
**The Two Sizes Rule.** Dans la liste, deux tailles seulement : 13 pour les lignes, 11 semi-grasse pour les en-têtes de jour. Le rang se lit à l'encre et à la graisse.

## Layout

Fenêtre de 720 x 460, sur une grille de 4 pt. De haut en bas : bande du haut de 44 pt (champ de recherche), bande des Filtres de 32 pt dessous (masquée pendant l'aperçu agrandi), corps, barre d'aide de 28 pt. Le corps se divise en liste de 300 pt (filet de 1 px à droite) et aperçu flexible.

- **Liste :** lignes de 32 pt, marge latérale de 8 pt autour de chaque ligne, rembourrage interne de 8 pt, icône de 16 pt, écart de 8 pt entre icône et texte, 8 pt de marge en bas.
- **En-tête de jour :** 16 pt de rembourrage à gauche et en haut, 4 pt en bas. À partir du deuxième groupe, 8 pt d'espace puis un filet de 1 px ouvre le jour.
- **Aperçu :** contenu en marges de 24 x 20 pt ; en bas, sous un filet de 1 px, les faits en marges de 24 x 12 pt, lignes de 24 pt minimum, libellé sur 112 pt.
- **Rythme :** 4, 8, 12, 16, 20, 24. Un nouvel espacement s'ajoute sur ce pas.

## Elevation & Depth

Plat, sans aucune ombre. La profondeur vient de la couche de papier (cadre, liste, aperçu) et du filet de 1 px. Le survol est un changement de fond, la sélection un aplat de surligneur. Il n'y a pas d'animation d'état.

### Named Rules
**The Flat Page Rule.** Une surface se sépare d'une autre par un filet ou un cran de papier, jamais par une ombre ni un flou.

## Shapes

Angles doux et peu nombreux : lignes à 6 px, pastille d'icône et keycaps à 4 px, curseur de défilement à 2 px (rond sur 4 pt de large). Le surligneur est une bande arrondie de 6 px, inscrite dans la colonne avec 8 pt de marge ; il ne touche jamais le bord. Les séparateurs sont des filets droits de 1 px.

## Components

### Ligne d'Élément
Icône d'App, résumé sur une ligne tronquée (13 pt), 32 pt de haut.
- **Repos :** fond `paper-list`, encre pleine.
- **Survol :** fond `hover`.
- **Sélectionnée :** fond `marker`, texte `marker-ink`, sans survol.
- **Contenu :** espaces et retours à la ligne réduits à un espace ; un Élément fait seulement d'espaces affiche « Espaces seulement » (`panel.blank`).
- **Image :** après l'icône d'App, vignette de 20 pt recadrée (rayon 4, fond `key` tant qu'elle charge ou si elle manque), puis « Image 2400 × 1600 ».
- **Élément sensible masqué :** ni vignette ni icône de fichier, seulement le masque.
- **Fichiers :** après l'icône d'App, icône Finder du premier fichier à 20 pt, puis son nom (« rapport.pdf et 2 autres »). Vignette et icône occupent la même place : les libellés s'alignent.
- **Lien, texte enrichi :** à la même place, icône dessinée de 12 pt (SVG, trait 1,5 ; maillon pour le lien, lignes dont la première est grasse pour le texte enrichi), centrée dans 20 pt, en encre atténuée (`marker-ink` sur le surligneur). Puis le texte de la ligne.
- **Couleur :** à la même place, pastille de 20 pt de la couleur copiée (rayon 4, filet `rule` d'un point pour qu'un blanc reste visible sur le papier), puis la valeur copiée.
- **Texte brut :** aucune marque ; le cas courant reste silencieux.

### Élément sensible masqué
Un Élément sensible (mot de passe, code à usage unique : ADR 0004) se lit « •••••••• », huit puces quelle que soit la longueur du secret.
- **Ligne :** les puces en encre atténuée au repos, en `marker-ink` une fois sélectionnée ; l'icône d'App source reste visible pour reconnaître l'Élément.
- **Aperçu :** les mêmes puces en 13/20, puis, 8 pt dessous, l'indice 12/18 atténué « Élément sensible : survolez-le ou maintenez ⌥ pour l'afficher. » Les faits restent affichés, sauf Taille, masquée avec le contenu (elle trahirait la longueur du secret).
- **Révélation :** le survol ne compte qu'après un premier mouvement de souris dans le Panneau ; survoler la ligne montre la ligne (et l'aperçu si elle est sélectionnée) ; survoler le contenu de l'aperçu montre l'aperçu ; maintenir ⌥ seul montre l'Élément sélectionné. Quitter l'Élément (souris sortie, ⌥ relâché, sélection déplacée) le masque à nouveau, sans transition. Aucune couleur ni icône de cadenas : les puces suffisent.
- **Barre d'aide :** `⌥ Afficher` s'ajoute après `↑ ↓ Parcourir` quand l'Élément sélectionné est sensible.

### En-tête de jour
Date de marge de cahier : « Aujourd'hui », « Hier », puis « jeudi 3 mars » (année ajoutée si différente). 11 pt semi-gras, encre atténuée. Chaque groupe après le premier s'ouvre sur un filet de 1 px.

### Icône d'App et pastille d'initiale
Icône de l'App source à 16 pt. Absente : pastille de 16 pt, fond `key`, initiale de l'app en 10 pt semi-gras atténué ; si l'app est inconnue, pastille vide. Le même composant sert dans la ligne « Copié depuis » de l'aperçu.

### Aperçu et faits
Contenu en 13/20, défilable, remonte en haut à chaque changement de sélection. Les faits sont des paires libellé (encre atténuée, 112 pt) / valeur (encre pleine, 12 pt) : Copié depuis, Dernière copie, Taille, Utilisations. Les valeurs numériques sont des chiffres tabulaires dans l'intention du contrat ; le build ne les force pas (voir plus bas).

### Aperçu d'image et de fichiers
- **Image :** l'image entière, réduite pour tenir dans la zone de contenu (jamais agrandie au-delà de sa taille réelle), centrée et cernée d'un filet de 1 px `rule`. Fait supplémentaire « Dimensions » ; « Taille » est celle de l'image.
- **Un fichier :** centré, icône Finder de 64 pt, nom en 13 semi-gras, dossier en 12 atténué tronqué ; s'il n'existe plus, « Introuvable sur ce Mac » en 12 atténué. « Taille » est celle du fichier sur le disque (absente s'il n'existe plus).
- **Plusieurs fichiers :** liste défilable de lignes de 32 pt (icône 16 pt, nom 13 pt, encre atténuée pour un fichier absent), arrêtée à 200 par « et N autres ».

### Aperçu de texte enrichi, de lien et de couleur
- **Texte enrichi :** le texte en 13/20 et dans l'encre du Panneau, avec le gras, l'italique, le souligné, le barré et les paragraphes d'origine (lus dans le RTF, sinon le HTML) ; ni polices, ni tailles, ni couleurs de la source : le papier reste la seule échelle.
- **Lien :** icône du maillon de 16 pt et domaine (`apple.com`, sans `www.`) en 13 semi-gras, puis l'adresse complète en 12/18 atténuée. Pas de carte : un bloc à plat.
- **Couleur :** pastille de 64 pt (rayon 6, filet `rule`), puis la valeur copiée en 13 semi-gras et ses deux écritures (`#FF5733 · rgb(255, 87, 51)`) en 12/18 atténué. La couleur copiée est du contenu : comme les icônes d'App et les images, elle échappe à la One Marker Rule.
- **Fait « Type » :** Texte, Texte enrichi, Lien, Couleur, Image ou Fichiers, après « Copié depuis » ; masqué avec le contenu d'un Élément sensible, comme la Taille. La Taille d'un texte compte toutes ses Représentations.

### Aperçu agrandi
Espace sur l'Élément sélectionné : le corps du Panneau devient un seul aperçu sur papier d'aperçu, marges de 16 pt ; la bande du haut prend le libellé de l'Élément. Image ajustée au corps entier (même filet, jamais agrandie), fichier unique avec icône de 128 pt, texte défilable en 13/20 (les 20 000 premiers caractères, comme l'aperçu). Un Élément sensible y reste masqué comme dans l'aperçu. ↑/↓ changent d'Élément, ⏎ colle, Espace ou Échap réduisent. Ni surligneur, ni ombre, ni animation.

### Barre d'aide
28 pt, fond du cadre, filet au-dessus. Chaque indice est un keycap (fond `key`, 4 pt de rembourrage horizontal, rayon 4, encre pleine) suivi de son libellé atténué : `⏎ Coller` (`⏎ Copier` sans la permission Accessibilité), `⇧⏎ Sans mise en forme` (seulement pour un texte enrichi affiché), `↑ ↓ Parcourir`, `⌘1…9 Coller par rang` et `⌘K Actions` (absents sans résultat ; ⌘⌫ Supprimer et ⌘P Épingler figurent dans le Menu d'actions), `espace Agrandir` (absent sans résultat ou quand le champ contient du texte, Espace y tapant alors une espace), `esc Fermer`. Pendant l'aperçu agrandi, `espace esc Réduire` remplace les deux derniers. 16 pt entre les indices.

### Curseur de défilement
4 pt de large, `thumb`, rayon 2, à 2 pt du bord droit de la liste, marge de 4 pt en haut et en bas, hauteur minimale 24 pt. Absent quand tout tient. Aucun curseur dans l'aperçu.

### Mention « Appuyez sur ⌘V »
Après ⏎ sans permission Accessibilité. Petite fenêtre non activante (elle ne prend pas le focus) de 460 x 44 pt, à la place du Panneau, 6 s : fond du cadre, filet de 1 px, 12 pt. À gauche « Copié. Appuyez sur [⌘V] pour coller. » avec le keycap ; à droite le lien « Activer le collage automatique », souligné, encre atténuée (encre pleine au survol). Aucune couleur d'alerte.

### Accueil
Fenêtre native titrée de 480 pt, papier d'aperçu, marges de 24 pt, sections séparées par des filets. Titre 13 semi-gras, texte 13/20, aides 12/18 atténuées, keycaps en 12. État de la permission par une pastille de 8 pt dessinée (creuse = à faire, pleine = accordé), jamais de couleur. Bouton secondaire : fond `key`, 28 pt, rayon 6 (survol `thumb`). Case à cocher dessinée de 14 pt (aplat d'encre et coche tracée quand elle est cochée). Bande du bas de 52 pt sur papier du cadre ; bouton principal en aplat d'encre, texte papier d'aperçu, semi-gras, suivi du glyphe ⏎ : ⏎ le déclenche (pas Échap, qui validerait sans le vouloir l'ouverture de session). Le surligneur n'y apparaît pas.

### Barre des menus
Surfaces système, sans couleur du cahier : l'icône est une image « template » que macOS teint en clair et en sombre.
- **Icône :** presse-papiers au trait (planchette au contour arrondi, pince pleine), 18 pt. **En pause :** deux barres de pause pleines dans la planchette, contour inchangé, info-bulle « pasty : capture en pause ». Jamais de grisé ni de couleur.
- **Menu :** natif, groupes séparés par les filets système : « Ouvrir pasty » (le raccourci global en vigueur, ⇧⌘V par défaut ; rien s'il n'a pas pu s'enregistrer) ; « Mettre en pause la capture » (« Reprendre la capture » en pause) et « Effacer l'historique… » ; « Réglages… » (⌘,) ; « Quitter pasty » (⌘Q). Les points de suspension marquent les choix qui demandent une suite.
- **Confirmation d'effacement :** `NSAlert` natif, style avertissement, au premier plan. Titre « Effacer l'historique ? », texte qui dit que tout part de ce Mac sauf les Épingles et les Collections. « Annuler », à droite, répond à Échap ; « Effacer » est destructif (rouge système). Aucun bouton ne répond à ⏎ : une frappe distraite n'efface rien. À la fermeture, le focus revient à l'app d'avant.

### États vides
Centrés dans la zone d'aperçu, plein cadre sans liste : titre 13 pt semi-gras, indice 12 pt atténué de 320 pt maximum, 4 pt entre les deux.
- **Vide :** « Rien de copié pour l'instant » et un indice qui dit quoi faire.
- **Indisponible :** « Historique indisponible », indice qui dit que rien n'est conservé et que relancer pasty peut aider. Même mise en page que l'état vide, sans couleur d'alerte.

## Do's and Don'ts

### Do:
- **Do** réserver `marker` à l'Élément sélectionné et à rien d'autre.
- **Do** passer chaque nouvelle surface par la même échelle de papier : cadre pour les bandes, liste pour les colonnes de choix, aperçu pour la lecture.
- **Do** séparer par un filet de 1 px (`rule`) et caler tout sur 4 pt.
- **Do** utiliser la police système, 13 pt en corps, 11 pt semi-gras pour les marges et en-têtes.
- **Do** écrire en français concis, sans jargon, avec les termes du glossaire (Élément, Panneau, Filtre, App source). Les textes passent par `crates/app/locales/*.toml` (fr/en).
- **Do** vérifier tout nouveau texte à 4,5:1 minimum sur chaque couche de papier ; le test de `theme.rs` s'en charge pour les couleurs existantes.

### Don't:
- **Don't** utiliser une sélection bleue système, une liste grise ou des cartes.
- **Don't** ajouter d'ombre, de flou ni de dégradé.
- **Don't** colorer un état (erreur, avertissement, filtre actif) avec le surligneur ; un nouvel état se distingue par le fond `hover`/`key`, la graisse ou le texte.
- **Don't** introduire une deuxième police, une taille hors de l'échelle, ni de chiffres décoratifs.

### Recherche
Champ dans la bande du haut, focalisé à l'ouverture : fond `key`, rayon 6, 13 pt, curseur d'un point en encre ; le focus se lit par un filet `ink-muted` d'un point, jamais par le surligneur. Pendant une recherche, la liste perd ses jours pour un seul en-tête « N résultats », classés par pertinence ; les correspondances sont en semi-gras dans les lignes, en semi-gras sur fond `key` dans l'aperçu (le surligneur reste à la sélection). Sans résultat : « Aucun résultat » centré, comme les états vides. L'aperçu agrandi remplace le champ par le libellé de l'Élément, puis le rend au retour.

### Filtres
Bande de 32 pt sous le champ, papier du cadre, filet de 1 px dessous ; 16 pt de marge (le bord des pastilles s'aligne sur celui du champ), 4 pt entre les pastilles. Une pastille par Filtre (Tout, Texte, Liens, Images, Fichiers, Épingles), puis, après un filet vertical de 1 × 12 pt, une par Collection dans l'ordre de création, sous son nom (tronqué à 160 pt) : 20 pt de haut, 8 pt de rembourrage, rayon 4, 12 pt. **Actif :** fond `key`, encre pleine, semi-gras. **Inactif :** encre atténuée, survol `hover` et encre pleine. Jamais de surligneur. À droite, `⇥ Filtre suivant` en 11 pt atténué, 16 pt après les pastilles : ⇥ et ⇧⇥ parcourent les Filtres et les Collections, le clic en choisit un. Trop de Collections : les pastilles défilent horizontalement sous ce rappel fixe, et la pastille choisie au clavier reste visible. Changer de Filtre ramène la sélection en tête ; Filtre et recherche se combinent. États vides propres : « Aucune Épingle » (indice ⌘P), « Collection vide » (indice ⌘K) et « Rien de ce type » (indice ⇥).

### Épingle
Sans recherche, les Épingles ouvrent la liste sous l'en-tête « Épingles » (style des en-têtes de jour), au-dessus des jours. Chaque ligne épinglée porte à droite une punaise dessinée de 12 pt (SVG monochrome, jamais d'emoji), en encre atténuée, en `marker-ink` sur le surligneur. ⌘P épingle ou désépingle ; la sélection suit l'Élément à sa nouvelle place.

### Menu d'actions
⌘K sur l'Élément sélectionné. Posé en bas à droite, 8 pt au-dessus de la barre d'aide et du bord droit, 264 pt de large ; papier de la liste, filet de 1 px, rayon 6, 4 pt de rembourrage vertical, aucune ombre. Lignes de 32 pt comme celles du Panneau (rembourrage 8, rayon 6, 13 pt) : seule l'action que ⏎ exécutera prend le surligneur ; raccourci à droite en keycap 11 pt (`⏎`, `⇧⏎`, `⌘P`, `⌘⌫`), ou chevron dessiné de 12 pt pour l'action qui ouvre un sous-menu. Actions : Coller, Coller sans mise en forme (absent pour une image sans texte), Épingler ou Désépingler, Ajouter à la collection… (« Ranger dans une autre collection… » pour un Élément déjà rangé), Supprimer ; « Copier… » sans la permission Accessibilité. ↑ ↓ et le survol choisissent, ⏎ et le clic exécutent, ⌘K, Échap ou un clic à côté referment. Tant qu'il est ouvert, la frappe ne va pas au champ. Le menu ne montre pas le contenu de l'Élément : un Élément sensible y reste masqué.

**Sélecteur de Collection :** « Ajouter à la collection… » remplace les actions dans la même boîte (pas de sous-menu en cascade, qui sortirait du Panneau). En haut, un champ au style du champ de recherche (« Nom de la collection », focalisé) ; dessous, des lignes de 32 pt : les Collections dont le nom contient la frappe (6 au plus, coche dessinée atténuée sur celle où l'Élément est rangé), puis « Créer « nom » » avec un « + » dessiné si ce nom n'existe pas (à la casse près), puis « Retirer de « nom » » quand le champ est vide et l'Élément rangé. La Collection qui porte exactement le nom tapé est choisie d'emblée. ↑ ↓ et le survol choisissent, ⏎ et le clic exécutent, Échap revient aux actions, ⌘K ou un clic à côté referment. Sans Collection ni nom tapé : « Tapez un nom pour créer votre première collection. » en 12 pt atténué. Ranger un Élément ne le déplace pas dans la liste, sauf s'il sort du Filtre en cours (la sélection passe alors au voisin). L'aperçu ajoute le fait « Collection » à un Élément rangé.

### Réglages
Fenêtre native titrée « Réglages » de 560 x 640 pt, papier d'aperçu, contenu défilable ; ⌘, dans le Panneau ou « Réglages… » dans la barre des menus l'ouvrent (une seule fenêtre, ramenée au premier plan), ⌘W la ferme. Tout s'applique aussitôt, sans bouton « Enregistrer ».
- **Sections :** Général, Historique, Collections ; 24 pt de marge latérale, 16 pt au-dessus et 20 pt sous chaque section, titre 13 semi-gras, un filet de 1 px ouvre chaque section après la première.
- **Lignes :** libellé 13 pt dans une colonne de 160 pt, 12 pt d'écart, contrôle à droite ; aide 12/18 atténuée 4 pt sous le contrôle ; 16 pt entre les lignes.
- **Contrôle segmenté** (Conservation, Taille maximale) : cadre filet `rule`, rayon 6, 24 pt de haut ; segments de 20 pt, 12 pt, rembourrage 8, rayon 4. Actif : fond `key`, encre pleine, semi-gras. Inactif : encre atténuée, survol `hover` et encre pleine. Jamais de surligneur.
- **Raccourci :** champ de 28 pt (fond `key`, rayon 6, au moins 160 pt) qui montre le raccourci en symboles macOS (`⇧⌘V`) semi-gras ; au clic, « Tapez le raccourci… » en encre atténuée, cerné d'un filet `ink-muted` (comme le focus du champ de recherche), puis les modificateurs tenus. Échap ou la perte du focus annulent. Une combinaison refusée ou prise s'explique dans l'aide, sans couleur d'alerte. « Rétablir ⇧⌘V » en lien d'action à côté quand le raccourci n'est pas celui par défaut.
- **Ouverture de session :** case à cocher de l'Accueil ; l'état affiché est celui de macOS.
- **Effacer l'historique… :** bouton secondaire de l'Accueil, même confirmation que la barre des menus.
- **Collections :** liste réglée (filet de 1 px entre les lignes de 32 pt), nom 13 pt tronqué, liens d'action « Renommer » et « Supprimer… » à droite (12 pt atténué, encre pleine et souligné au survol). Le renommage remplace la ligne par un champ au style du champ de recherche, puis les keycaps `⏎ Renommer` et `esc Annuler` en 11 pt ; un nom refusé s'explique devant eux. Supprimer passe par un `NSAlert` destructif qui dit que les Éléments restent dans l'Historique. Sans Collection, une phrase 12 pt atténuée dit comment en créer une.

### Écarts connus (non canonisés)
- Les faits n'activent pas de chiffres tabulaires malgré le contrat ; à corriger dans le build, non à inscrire comme règle.
- Aucun état de focus clavier visible (la sélection par ↑/↓ le remplace) ni de transitions ; à décider à l'arrivée des champs.
