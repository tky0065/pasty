# pasty

Gestionnaire de presse-papiers macOS : garde ce que l'utilisateur copie et lui permet de le retrouver puis de le recoller.

## Historique

**Élément**:
Une chose copiée par l'utilisateur, conservée par pasty avec toutes ses représentations d'origine.
_Avoid_: clip, entrée, item, copie

**Représentation**:
Une des formes sous lesquelles un même Élément a été copié (texte brut, texte enrichi, image, fichier…).
_Avoid_: format, flavor, saveur

**Type d'élément**:
La catégorie principale d'un Élément, déduite de ses Représentations : texte, texte enrichi, lien, image, fichier ou couleur.
_Avoid_: kind, genre

**Historique**:
L'ensemble des Éléments conservés, du plus récent au plus ancien.
_Avoid_: liste, journal, base

**App source**:
L'application au premier plan au moment où l'Élément a été copié.
_Avoid_: origine, provenance

**Capture**:
L'enregistrement automatique d'un nouvel Élément dans l'Historique quand le presse-papiers change.
_Avoid_: sauvegarde, enregistrement

**Élément sensible**:
Un Élément que macOS ou l'app source a signalé comme confidentiel (mot de passe, code à usage unique) ; il est capturé, mais masqué et soumis à une Rétention courte.
_Avoid_: secret, mot de passe, élément caché

**Pause de capture**:
État où pasty cesse temporairement toute Capture, à la demande de l'utilisateur.

## Organisation

**Utilisations**:
Le nombre de fois qu'un Élément a été copié ou collé ; il augmente quand un contenu identique est recopié au lieu de créer un doublon.
_Avoid_: compteur, hits

**Épingle**:
Marque posée par l'utilisateur sur un Élément pour le garder en tête de liste et à l'abri de la Rétention.
_Avoid_: favori, étoile

**Collection**:
Un groupe nommé d'Éléments réutilisables créé par l'utilisateur ; un Élément appartient à au plus une Collection.
_Avoid_: dossier, liste, tag

**Rétention**:
La règle qui supprime automatiquement les Éléments trop anciens ou excédant la taille maximale, hors Épingles et Collections.
_Avoid_: purge, nettoyage, expiration

## Usage

**Panneau**:
La fenêtre flottante, ouverte par le raccourci global, où l'utilisateur cherche et choisit un Élément.
_Avoid_: popup, fenêtre principale, launcher

**Menu d'actions**:
Le petit menu ouvert par ⌘K dans le Panneau, qui liste les actions possibles sur l'Élément sélectionné.
_Avoid_: menu contextuel, palette de commandes

**Filtre**:
Une restriction du Panneau à un Type d'élément, aux Épingles ou à une Collection.
_Avoid_: onglet, catégorie

**Coller**:
Remettre un Élément dans le presse-papiers puis le coller automatiquement dans l'app qui était au premier plan avant l'ouverture du Panneau.
_Avoid_: insérer, restaurer

**Coller sans mise en forme**:
Coller uniquement la Représentation texte brut d'un Élément.
_Avoid_: coller en texte, plain paste
