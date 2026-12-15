# Issue #12 — Barre des menus complète : Pause de capture et effacer l'historique

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [x]`) syntax.

**Goal:** le menu de la barre des menus propose Ouvrir pasty (⇧⌘V), Mettre en pause / Reprendre la capture, Effacer l'historique… (confirmation qui précise que les Épingles et les Collections sont conservées), Réglages… (désactivé jusqu'à #13) et Quitter pasty. En pause, rien n'est capturé et l'icône le montre ; la pause est levée au redémarrage.

**Architecture:** `platform` porte le menu (`MenuBar::install`, `MenuBar::show_paused`), l'icône normale et en pause (`icon_rgba(size, paused)`), le dialogue natif (`confirm` sur `NSAlert`) et `ClipboardWatcher::skip`. `app` garde l'état de pause en mémoire dans `History` (`paused`, `set_paused`, `clear`) et traite les nouveaux `PlatformEvent` (`ToggleCapturePause`, `ClearHistory`). `store::clear_history` existait déjà (#8) et garde Épingles et Collections (testé).

**Spec:** https://github.com/tky0065/pasty/issues/12, `docs/specs/2026-12-14-pasty-v1.md` (scénarios 10 et 11), `GLOSSARY.md` (Pause de capture).

## Global Constraints

- Contrôles : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `git diff --check`.
- Changements localisés (d'autres issues avancent en parallèle sur le Panneau).

## Décisions (autopilot, choix de l'implémenteur)

- **Pause en mémoire seulement** : le spec dit qu'elle est levée au redémarrage ; aucun stockage.
- **Copies pendant la pause** : le compteur du presse-papiers est avancé sans lecture (`skip`) ; ce qui est encore dans le presse-papiers à la reprise n'est pas capturé. Une copie faite juste avant la mise en pause, pas encore lue, est capturée (lecture juste avant la pause). Le Panneau ouvert pendant la pause ne capture rien non plus.
- **Effacement** : `Store::clear_history` (Éléments et binaires, sauf Épingles et Collections) ; les vignettes en attente sont oubliées.
- **Raccourcis affichés** : ⇧⌘V à droite d'« Ouvrir pasty » (tiré de `Shortcut::DEFAULT`), ⌘, pour Réglages, ⌘Q pour Quitter (actifs seulement menu ouvert, comme dans toute app macOS).

## Design (impeccable `shape`, mode Operate, sans tour de questions : agent sans interlocuteur, hypothèses ci-dessous)

1. **Job :** l'utilisateur va copier quelque chose qu'il ne veut pas garder (ou veut faire table rase) ; il passe par l'icône de la barre des menus, agit en un clic et doit voir d'un coup d'œil que pasty ne capture plus.
2. **Menu :** menu natif (`NSMenu` via `tray-icon`/`muda`), groupes séparés par des filets système : [Ouvrir pasty ⇧⌘V] / [Mettre en pause la capture · Effacer l'historique…] / [Réglages… ⌘, grisé] / [Quitter pasty ⌘Q]. Les points de suspension signalent les choix qui demandent une suite (HIG). Le libellé de pause bascule en « Reprendre la capture ».
3. **Icône en pause :** même presse-papiers « template » (clair/sombre gérés par macOS), deux barres de pause pleines dans la planchette, contour inchangé. Info-bulle « pasty : capture en pause ». Pas de couleur, pas de grisé (un grisé se lirait comme « app inactive »).
4. **Dialogue :** `NSAlert` natif, style avertissement, icône de l'app. Titre « Effacer l'historique ? », texte « Tout ce que pasty a gardé sera supprimé de ce Mac. Les Épingles et les Collections sont conservées. » Boutons « Annuler » (à droite, Échap) et « Effacer » (destructif : rouge système) ; aucun bouton sur ⏎ (AppKit ne donne Échap qu'à son propre « Cancel », et le premier bouton prendrait ⏎ : en français, Échap n'aurait rien annulé). L'app s'active pour que le dialogue passe au premier plan, puis rend le focus à l'app d'avant.
5. **Contraintes :** aucune couleur de DESIGN.md n'entre en jeu (surfaces système) ; textes fr/en dans `locales/*.toml`.

## Tasks

- [x] platform : `Shortcut::to_menu_accelerator` (test ⇧⌘V), `icon_rgba(size, paused)` (test des barres), `MenuLabels::capture_toggle`/`tooltip`, `MenuBar::show_paused`, `ClipboardWatcher::skip` (test sur presse-papiers privé), `confirm`.
- [x] app : chaînes fr/en (tests), `History::paused`/`set_paused`/`clear`, boucle d'événements.
- [x] Vérification, revue par un autre modèle, livraison (voir plus bas).

## Revue et livraison

- Base `origin/main` f0b935c, branche `issue-12` ; commit 5bcc9d1 (fonctionnalité), merge de `origin/main` a88e9e6 (#5) sans conflit, puis constats de revue.
- Implémentation : Claude Opus 5.5 (seul auteur). Revue : agent neuf sur Fable, « approve with fixes ».
- Constats traités : le dialogue gelait la file principale (donc la Capture et le rendu GPUI) car `runModal` tournait dans une tâche GPUI : il s'ouvre maintenant depuis `NSRunLoop::performBlock` et répond par un canal ; focus rendu à l'app d'avant ; Échap annule en fr comme en en ; reprise qui resynchronise le compteur du presse-papiers ; vignettes en attente relues après l'effacement (celles des Épingles restent) ; `NSAlertSecondButtonReturn` ; espaces de ponctuation homogènes.
- Laissés : pas de test unitaire de la pause dans `History` (couverte par le test de `ClipboardWatcher::skip`) ; un Panneau ouvert pendant l'effacement garde son contenu jusqu'à sa fermeture ; ⇧⌘V affiché même si le raccourci global n'a pas pu s'enregistrer (à revoir avec #13) ; lisibilité des barres de pause sur écran 1x.
- Essais manuels restants (scénarios 10 et 11, aucune frappe ni clic simulé autorisé) : menu et libellés en fr/en ; pause → copier → rien dans le Panneau, icône avec barres en clair et sombre ; reprise → copie suivante capturée, celle faite pendant la pause non ; relance → pause levée ; Effacer l'historique… → dialogue au premier plan, Échap annule, Effacer efface, Épingles et Collections conservées ; focus rendu ; copies pendant le dialogue capturées.
