# Product

<!-- impeccable:product-schema 1 -->

## Platform

macos

<!-- App de bureau macOS native (Rust + GPUI). Hors des valeurs web/ios/android/adaptive d'Impeccable : suivre les conventions macOS (Human Interface Guidelines), pas celles du web. -->

## Stack

Rust + GPUI (le framework d'UI de Zed), app de bureau macOS native. Choix imposé par l'utilisateur.

## Users

Grand public sur Mac, sans profil technique particulier. Ils copient et collent toute la journée (texte, liens, images) et veulent retrouver ce qu'ils ont copié plus tôt sans y penser.

## Product Purpose

pasty est un gestionnaire de presse-papiers : il garde l'historique de ce que l'utilisateur copie et lui permet de le retrouver puis de le recoller rapidement. C'est réussi quand récupérer un élément copié plus tôt devient un réflexe instantané, sans configuration.

## Positioning

Face à Maccy, Paste ou Raycast, pasty réunit quatre promesses :

- **Natif et léger** : Rust + GPUI, ouverture instantanée, faible empreinte mémoire.
- **Simple pour le grand public** : utilisable dès l'installation, sans réglages ni jargon.
- **Confidentiel** : 100 % local, aucun compte. Tout est capturé (c'est la machine de l'utilisateur, qui peut tout supprimer), mais les Éléments sensibles sont masqués à l'écran et effacés rapidement.
- **Organisé** : épingles, collections et recherche pour retrouver ce qui compte.

## Operating Context

S'utilise en arrière-plan sur macOS, invoqué au clavier depuis n'importe quelle application pendant le travail, puis refermé aussitôt après le collage.

## Capabilities and Constraints

- Historique du presse-papiers stocké **localement uniquement**, sans compte ni synchronisation (pour démarrer).
- Tout est capturé, y compris les contenus signalés sensibles, qui sont masqués dans le Panneau et supprimés au bout de 24 h, sauf épinglés (voir ADR 0004).
- Épingles, collections, recherche.
- Contenus : texte, texte enrichi (RTF/HTML conservés), liens, images (avec recherche par OCR local), fichiers, couleurs.
- Interface en anglais et en français, mode clair et sombre.
- Décisions ouvertes : synchronisation future, notarisation Apple, modèle de prix.

## Brand Commitments

« pasty » est un nom de travail. Il n'y a encore ni logo, ni ton, ni asset de marque.

## Evidence on Hand

Aucune pour l'instant : pas de captures, de témoignages, de benchmarks ni d'utilisateurs. Aucun ne doit être inventé, notamment les chiffres de performance face aux concurrents.

## Product Principles

1. **L'instantané d'abord** : chaque interaction doit sembler immédiate ; la vitesse fait partie du produit.
2. **Rien à configurer** : les réglages par défaut conviennent au grand public, les options restent secondaires.
3. **Les données ne quittent pas le Mac** : la confidentialité est une garantie, pas une option.
4. **Retrouver plutôt que gérer** : l'organisation (épingles, collections) sert à retrouver, elle n'impose pas de tri.
