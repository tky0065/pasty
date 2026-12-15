# Issue #13 — Fenêtre de Réglages

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [x]`) syntax.

**Goal:** une fenêtre de Réglages native, sur un seul écran à sections : raccourci global (enregistrement d'une nouvelle combinaison), Rétention (1 jour, 1 semaine, 1 mois, illimitée), plafond de taille, lancement à l'ouverture de session, Collections (renommer, supprimer), Effacer l'historique. Ouverte par « Réglages… » dans la barre des menus, et par ⌘, quand le Panneau est ouvert. Tout s'applique immédiatement.

**Spec:** https://github.com/tky0065/pasty/issues/13, `docs/specs/2026-12-14-pasty-v1.md` (« Réglages »), `GLOSSARY.md`, `DESIGN.md` (« Surfaces à venir : Réglages »).

## Architecture

- `core` : rien de neuf (la Rétention et ses choix existent depuis #8).
- `store` : `rename_collection` (nom nettoyé, refus du vide et d'un nom déjà pris par une autre Collection) ; préférence du raccourci (`shortcut`, `set_shortcut`, texte `cmd+shift+v`).
- `platform` :
  - `GlobalShortcut` garde un seul gestionnaire et sait changer de raccourci sans redémarrer (`change`, qui garde l'ancien si le nouveau est refusé), se suspendre pendant l'enregistrement (`suspend`/`resume`) et dire lequel est actif (`current`).
  - `Shortcut::symbols` (`⇧⌘V`, ordre macOS ⌃⌥⇧⌘) et `Shortcut::is_usable` (⌘ ou ⌃ avec une deuxième touche de modification : ⌘C, ⌘V, ⌃A appartiennent aux apps) ; position physique de la touche (`key_at`, `pressed_key`) distincte de la lettre affichée (`label`), pour AZERTY/QWERTZ.
  - `MenuBar` : « Réglages… » actif (`PlatformEvent::OpenSettings`), `show_shortcut(Option<Shortcut>)` : le raccourci affiché est celui réellement enregistré (aucun si l'enregistrement a échoué, remarque laissée par #12).
- `app` :
  - `settings.rs` : vue `Settings` (fenêtre titrée) et ses fonctions pures testées (raccourci tiré d'une frappe, choix de plafond affichés).
  - `controls.rs` : case à cocher dessinée et bouton secondaire, partagés avec l'Accueil (pas de copie).
  - `main.rs` : `SettingsBackend` implémenté sur l'Historique, le raccourci et la barre des menus ; `History::set_retention_policy` enregistre puis applique la Rétention aussitôt ; raccourci enregistré relu au lancement ; `PASTY_OPEN_SETTINGS` (build de développement) ouvre les Réglages au lancement pour les captures sans frappe.
  - Panneau : ⌘, ferme le Panneau et ouvre les Réglages.

## Décisions (autopilot, choix de l'implémenteur)

- **Raccourci :** enregistré dans la base (préférence `panel_shortcut`). Pendant l'enregistrement, le raccourci global est suspendu (sinon il ouvrirait le Panneau au lieu d'être capturé) ; Échap ou la perte du focus annulent et le rétablissent. Une combinaison refusée (pas de ⌘/⌃, une seule touche de modification, touche autre qu'une lettre ou un chiffre) ou déjà prise par une autre app laisse l'ancien raccourci et l'explique sous la ligne. « Rétablir ⇧⌘V » apparaît quand le raccourci n'est pas celui par défaut. Au lancement, un raccourci enregistré illisible retombe sur ⇧⌘V ; s'il est pris, pasty démarre sans raccourci et les Réglages le disent.
- **Rétention :** changer la durée ou le plafond enregistre et applique la Rétention immédiatement (puis toutes les heures comme avant). Rappel : Épingles et Collections toujours conservées, Éléments sensibles 24 h.
- **Plafond :** 500 Mo, 1 Go, 2 Go (défaut), 5 Go, 10 Go. Une valeur enregistrée hors liste s'affiche en plus, à sa place. La taille actuelle de l'Historique est rappelée dessous.
- **Lancement à l'ouverture de session :** l'état lu chez macOS (`SMAppService`) à l'ouverture et au retour au premier plan de la fenêtre ; un échec (hors `pasty.app`) remet la case et affiche l'explication.
- **Collections :** liste dans l'ordre de création ; « Renommer » ouvre un champ en place (⏎ valide, Échap annule ; nom vide ou déjà pris : explication) ; « Supprimer… » passe par un `NSAlert` qui dit que les Éléments restent dans l'Historique, de nouveau soumis à la Rétention. La liste est relue quand la fenêtre revient au premier plan.
- **Effacer l'historique… :** envoie le même `PlatformEvent::ClearHistory` que la barre des menus (même confirmation, aucune logique en double).
- **⌘, dans le Panneau :** le Panneau se ferme sans rendre le focus à l'app d'avant (les Réglages le prennent).
- **Une seule fenêtre :** rouvrir les Réglages ramène la fenêtre existante au premier plan. ⌘W ferme.
- **Éléments sensibles :** les Réglages n'affichent aucun Élément.

## Design (impeccable `shape`, mode Operate ; agent sans interlocuteur : hypothèses ci-dessous)

1. **Job :** l'utilisateur ouvre les Réglages rarement, pour un changement précis (raccourci en conflit, garder moins longtemps, ranger ses Collections), puis referme. Il doit trouver la ligne en un coup d'œil et voir l'effet aussitôt, sans bouton « Enregistrer ».
2. **Structure :** fenêtre native titrée « Réglages » de 560 pt, papier d'aperçu, défilable si beaucoup de Collections. Sections séparées par des filets, chacune ouverte par un titre 13 semi-gras : Général (raccourci, ouverture de session), Historique (Rétention, taille maximale, Effacer l'historique…), Collections. Lignes en deux colonnes : libellé 13 pt à gauche (160 pt), contrôle à droite, aide 12/18 atténuée sous le contrôle.
3. **Contrôles :** choix exclusifs en contrôle segmenté (filet `rule`, rayon 6, 24 pt ; segment actif fond `key` + semi-gras, inactif encre atténuée, survol `hover`) ; raccourci dans un champ keycap (fond `key`, 28 pt) qui passe en « Tapez le raccourci… » cerné d'un filet `ink-muted` pendant l'enregistrement ; case à cocher et bouton secondaire de l'Accueil ; liens d'action des Collections en 12 pt atténué (encre pleine au survol). Jamais de surligneur (One Marker Rule), aucune ombre, aucune carte.
4. **États :** raccourci absent ou refusé (texte, pas de couleur d'alerte), ouverture de session impossible hors bundle, Collections vides (« Aucune collection. ⌘K dans le Panneau en crée une. »), renommage refusé, Historique indisponible (contrôles de l'Historique masqués, message).
5. **Contraintes :** clair et sombre suivant le système ; textes fr/en dans `locales/*.toml` ; police système ; grille de 4 pt.

## Tasks

- [x] store : `rename_collection` + préférence du raccourci (TDD).
- [x] platform : `Shortcut::symbols`, `is_usable`, `GlobalShortcut::{change, suspend, resume, current}`, `MenuBar::show_shortcut`, `PlatformEvent::OpenSettings` (TDD sur le pur).
- [x] app : contrôles partagés, vue `Settings`, câblage dans `main.rs`, ⌘, du Panneau, chaînes fr/en (tests).
- [x] impeccable `audit` + `polish` avec captures clair/sombre.
- [x] Vérification, revue par un autre modèle, livraison.

## Revue et livraison

- Base `origin/main` b6f420b, branche `issue-13`. Commit b3125a3 (fonctionnalité), puis corrections de revue.
- Implémentation : Claude Opus 5.5 (seul auteur, exécution directe du plan, sans sous-agent d'implémentation). Revue : agent neuf sur Fable, « approve with fixes ».
- Constats traités :
  - (Important) le raccourci enregistré suivait la lettre tapée alors que macOS surveille une position QWERTY : en AZERTY, ⇧⌘A déclenchait sur la touche Q. La position est maintenant lue dans l'événement en cours (`pressed_key`, code virtuel → `key_at`) et la lettre portée par la touche est gardée à part (`Shortcut::label`, enregistrée `shift+cmd+q@a`) pour l'affichage et le menu.
  - (Important) ⇧ + chiffre (GPUI rend « ! » sans ⇧) : ⇧ et la position viennent de l'événement natif.
  - Aide du raccourci périmée après annulation (note effacée à l'arrêt de l'enregistrement) ; `GlobalShortcut::current` ne présente plus un raccourci non rétabli ; échec du gestionnaire distingué de « déjà pris » ; taille de l'Historique relue après « Effacer l'historique » ; ⌃ + lettre seule refusé ; échec d'enregistrement de la Rétention expliqué ; segment actif sans action ; grille 4 pt (rembourrage 8, titre et aide de section groupés).
  - En plus : deux clés de traduction manquaient (repli sur la clé) : un test vérifie maintenant que chaque clé `settings.*` de `settings.rs` existe en fr et en en.
- Deuxième passe (Fable, « approve with fixes ») : une touche dont la position n'est pas une lettre ou un chiffre QWERTY (M d'un AZERTY, plusieurs lettres en Dvorak) retombait sur la lettre tapée, donc sur une autre touche : elle est maintenant refusée (« Utilisez une lettre ou un chiffre »), comme une touche qui ne porte pas de lettre ; l'avertissement de Rétention s'efface au rechargement ; un raccourci relu au lancement passe par `is_usable`. Restent notés : l'étiquette enregistrée (`q@a`) ne suit pas un changement de disposition (le raccourci reste juste).
- Laissés : la touche M en AZERTY ne peut pas servir de raccourci (position hors de la table des lettres et chiffres) ; aucun contrôle atteignable au clavier (comme l'Accueil, écart connu de DESIGN.md) ; `force_appearance` compilé aussi en release (inerte sans `PASTY_APPEARANCE`, lu seulement en debug) ; pas de test automatisé de la vue avec un faux `SettingsBackend` ni de la machine à états de `GlobalShortcut` (elle demande le vrai gestionnaire macOS) ; chiffres de la rangée du haut en AZERTY (« & » sans ⇧) acceptés via la position physique, mais non essayés.
- Captures passives (build de développement, `PASTY_OPEN_SETTINGS`, `PASTY_APPEARANCE`, `PASTY_SETTINGS_STATE`) : clair, sombre, renommage, enregistrement du raccourci.
- Essais manuels restants (aucune frappe ni clic simulé autorisé, aucun réglage du Mac modifié) : enregistrer un nouveau raccourci puis l'essayer sans relancer, en QWERTY et en AZERTY ; Échap, perte du focus et ⌘W pendant l'enregistrement ; combinaison déjà prise par une autre app ; raccourci retenu au redémarrage ; Rétention « 1 jour » sur une base réelle (Épingles et Collections gardées) ; ouverture de session cochée/décochée depuis `pasty.app` installé ; renommer (nom vide, nom pris) et supprimer une Collection avec la confirmation ; « Effacer l'historique… » depuis les Réglages ; ⌘, depuis le Panneau ; « Réglages… » dans la barre des menus ; libellés en anglais (Mac en anglais).
