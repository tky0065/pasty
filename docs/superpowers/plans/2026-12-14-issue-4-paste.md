# Issue #4 — Coller l'Élément choisi, Accueil et repli sans Accessibilité

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** ⏎ dans le Panneau remet l'Élément sélectionné dans le presse-papiers, ferme le Panneau, réactive l'app précédente et y simule ⌘V. Sans permission Accessibilité, ⏎ copie seulement et une mention discrète invite à appuyer sur ⌘V, avec un lien vers les Réglages Système. Au premier lancement, un Accueil explique la permission, ouvre le bon panneau des Réglages, détecte l'autorisation et active le lancement à l'ouverture de session. Coller remonte l'Élément et incrémente ses Utilisations.

**Architecture:** `store` ajoute `Store::use_for_paste(id, now)` (texte complet, remontée, Utilisations + 1, dans une transaction). `platform` ajoute `paste` (permission : `CGPreflightPostEventAccess` / `CGRequestPostEventAccess`, frappe ⌘V par `CGEvent`, ouverture du panneau Accessibilité des Réglages), `login_item` (`SMAppService.mainAppService`), `ClipboardWatcher::write_text` (écrit sans recapturer) et `PreviousApp::is_frontmost`. `app` ajoute le point d'entrée unique `Panel::paste(index, window, cx)` (réutilisé par ⌘1…⌘9 en #5), la mention (`notice.rs`, fenêtre non activante), l'Accueil (`welcome.rs`) et le marqueur de premier lancement (`data_dir::welcomed_marker`).

**Tech Stack:** Rust 1.100.1, gpui =0.3.0, objc2-core-graphics 0.3 (CGEvent, CGEventSource), smappservice-rs 0.1 (enveloppe sûre de `SMAppService`, comme tray-icon et global-hotkey : pas de code `unsafe` dans pasty), objc2-app-kit 0.3 (NSWorkspace openURL), objc2-foundation (NSURL).

**Spec:** https://github.com/tky0065/pasty/issues/4, `docs/specs/2026-12-14-pasty-v1.md` (scénarios 6 et 7), `DESIGN.md`, ADR 0001.

## Global Constraints

- `unsafe_code = "deny"` : uniquement des fonctions objc2 sûres.
- Dépendances `app` → `store`/`platform` → `core`. Logique macOS dans `platform`.
- Textes visibles dans `crates/app/locales/{fr,en}.toml` (parité testée).
- Contrôles : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `git diff --check` (avec `CARGO_TARGET_DIR=/Users/mac/dev/pasty/target`).

## Décisions (autopilot, choix de l'implémenteur)

1. **Point d'entrée unique** : `Panel::paste(index, window, cx)` prend l'indice de l'Élément dans la liste affichée et enchaîne copie → fermeture → app précédente → ⌘V (ou mention). #5 l'appellera pour ⌘1…⌘9.
2. **Copie** : le Panneau reçoit un `Copier` (fermeture fournie par `main.rs`) qui lit le texte complet en base, l'écrit dans le presse-papiers et compte l'Utilisation. L'écriture recale le compteur du `ClipboardWatcher` : le collage n'est pas recapturé (sinon Utilisations + 2 et App source faussée). L'App source de l'Élément reste celle de la dernière copie.
3. **Permission** : `AXIsProcessTrusted` (suit les changements en direct ; seul bloc `unsafe` du dépôt, autorisé localement : appel C sans argument) ou `CGPreflightPostEventAccess`. Variable `PASTY_ACCESSIBILITY=off` pour forcer le repli pendant les essais manuels (comme `PASTY_DATA_DIR`).
4. **⌘V** : posté après que l'app précédente est revenue au premier plan (sondage toutes les 10 ms, au plus 1 s), touche physique `kVK_ANSI_V` (9) avec ⌘ : identique en QWERTY, AZERTY et QWERTZ. Dispositions où V est ailleurs (Dvorak) : remarque différée.
5. **Sans app précédente** (pasty seul au premier plan) : copie seulement, pas de ⌘V ni de mention.
6. **Mention** : petite fenêtre non activante (n'enlève pas le focus à l'app où l'utilisateur va appuyer sur ⌘V), à la place du Panneau, 6 s : keycap ⌘V, « Copié. Appuyez sur ⌘V pour coller. », lien « Activer le collage automatique » (ouvre le panneau Accessibilité et fait inscrire pasty dans la liste).
7. **Barre d'aide** : nouvel indice en tête, « ⏎ Coller », ou « ⏎ Copier » sans la permission.
8. **Premier lancement** : fichier marqueur `welcomed` dans le dossier des données, écrit à la fermeture de l'Accueil (Commencer, ⏎ ou fermeture de la fenêtre ; ⏎ ignoré 600 ms après l'apparition ou le retour au premier plan, Échap sans effet). Quitter pendant l'Accueil le fera réapparaître.
9. **Lancement à l'ouverture de session** : case cochée par défaut dans l'Accueil, appliquée à sa fermeture (`SMAppService.mainAppService` register/unregister). Hors bundle (`cargo run`), l'échec est seulement journalisé. Le réglage ultérieur relève de l'issue Réglages.
10. **Accueil et permission** : « Ouvrir les Réglages Système » appelle `CGRequestPostEventAccess` (inscrit pasty dans la liste) puis ouvre `x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility`. L'Accueil relit la permission toutes les secondes et bascule sur « Collage automatique activé ».
11. Implémentation directe (une seule personne, tâches séquentielles), pas de sous-agents implémenteurs ; seule la revue finale est déléguée (modèle différent).

## Brief de design (impeccable shape, monde établi par DESIGN.md)

Hypothèses : exécution sans interlocuteur (sous-agent en autopilot, aucun outil de question) ; la direction de `DESIGN.md` est reprise telle quelle.

- **Accueil** (Operate, première minute, grand public) : fenêtre native titrée de 480 pt de large, papier d'aperçu, marges 24 pt. Titre 13 semi-gras « pasty garde ce que vous copiez », texte 13/20 avec keycap ⌘⇧V. Filet. Bloc « Coller à votre place » : explication simple (macOS demande l'autorisation Accessibilité ; pasty s'en sert seulement pour appuyer sur ⌘V à votre place), état dessiné (pastille creuse / pleine), bouton secondaire « Ouvrir les Réglages Système » (fond `key`). Filet. Case dessinée « Ouvrir pasty à l'ouverture de session » + aide 12 pt atténuée. Bande du bas sur papier du cadre, filet au-dessus, bouton principal « Commencer » (aplat encre, texte papier) et keycap ⏎. Aucun surligneur (One Marker Rule), aucune ombre, aucun glyphe Unicode comme icône (coche dessinée).
- **Mention** : 44 pt de haut, papier du cadre, filet 1 px tout autour (coins et ombre de la fenêtre laissés à macOS) : keycap ⌘V, texte 12 pt encre, lien 12 pt souligné atténué. Pas de couleur d'alerte.
- **Barre d'aide** : `⏎ Coller` / `⏎ Copier` en premier, même composant que les autres indices.
- États : permission absente / accordée (détectée en direct) ; inscription au démarrage impossible (journalisée, l'Accueil se ferme quand même) ; Historique vide (⏎ sans effet).

## Review Focus

1. ⏎ sur un long texte (> 20 000 caractères) colle le texte complet, pas l'extrait de l'aperçu.
2. Coller ne crée pas de doublon et n'ajoute qu'une Utilisation (pas de recapture).
3. Permission refusée : presse-papiers rempli, aucune frappe simulée, mention affichée sans voler le focus.
4. Accueil affiché une seule fois ; lancement à l'ouverture de session appliqué selon la case.

---

### Task 1 : store — `use_for_paste`
- [x] Test : `use_for_paste` renvoie le texte complet, Utilisations + 1, l'Élément passe en tête, App source inchangée ; identifiant inconnu → `None`.
- [x] Implémenter.

### Task 2 : platform — collage, permission, ouverture de session, écriture du presse-papiers
- [x] Tests : `accessibility_override` lit `PASTY_ACCESSIBILITY` ; `ChangeTracker::sync` évite la recapture ; URL du panneau Accessibilité.
- [x] Implémenter `paste.rs`, `login_item.rs`, `ClipboardWatcher::write_text`, `PreviousApp::{pid, is_frontmost}`.

### Task 3 : app — Panneau, mention, Accueil
- [x] Tests : marqueur de premier lancement ; libellé ⏎ selon la permission ; catalogues fr/en.
- [x] `Panel::paste`, action `Paste` (⏎), barre d'aide, `notice.rs`, `welcome.rs`, câblage `main.rs`.

### Task 4 : vérification
- [x] Contrôles cargo, captures Accueil (clair/sombre), scénarios 6 et 7 à la main, ouverture de session enregistrée puis annulée.

## Vérification manuelle (14 déc. 2026, debug, `PASTY_DATA_DIR` jetable)

- Accueil au premier lancement (dossier vide), absent ensuite (fichier `welcomed`). États « Autorisé » et « Pas encore autorisé » (`PASTY_ACCESSIBILITY=off`) capturés en clair. Case décochée/cochée au clic ; « Ouvrir les Réglages Système » ouvre Confidentialité et sécurité › Accessibilité ; ⏎ ferme l'Accueil.
- Scénario 6 : TextEdit, ⌘⇧V, ↓, ⏎ → texte collé au curseur, TextEdit reste au premier plan, Élément remonté en tête, Utilisations 1 → 2, aucun doublon.
- Scénario 7 (`PASTY_ACCESSIBILITY=off`) : ⏎ → document inchangé, presse-papiers = Élément, mention affichée sans voler le focus (TextEdit au premier plan), ⌘V colle ensuite ; Utilisations + 1. Barre d'aide « ⏎ Copier ».
- Ouverture de session : bundle ad hoc du binaire debug ; Accueil coché → `sfltool dumpbtm` montre `io.github.tky0065.pasty` « enabled » ; relancé, décoché → « disabled » (annulé).
- Non vérifié : apparence sombre (réglage système non modifié), vraie demande macOS d'Accessibilité pour pasty.app (permission non touchée).
- Observé une fois : au tout premier essai, l'Accueil s'est refermé seul (marqueur écrit) sans frappe connue ; non reproduit sur cinq lancements suivants.

## Revue (fable) et corrections

Verdict « Ready to integrate », 0 critique, 4 importants corrigés : Échap ne valide plus l'Accueil et ⏎ est ignoré 600 ms après son apparition (cause probable de la fermeture observée une fois) ; fermer le Panneau sans app à réactiver ne masque plus l'Accueil ; permission lue par `AXIsProcessTrusted` (suivi en direct) ; décision de ⏎ extraite (`after_copy`) et testée. Mineur corrigé : si l'app précédente ne revient pas au premier plan en 1 s, la mention remplace la frappe. Mineurs différés : Panneau qui reste ouvert si la copie échoue, Utilisation comptée avant l'écriture du presse-papiers, délai de 30 ms validé sur TextEdit seulement, double demande possible (alerte macOS + Réglages), poignée de mention non effacée, case décalée de 3 pt (centrage optique), contraste du glyphe ⏎ non testé, `launch_at_login()` inutilisée avant les Réglages, dispositions où V n'est pas en `kVK_ANSI_V` (Dvorak).

Contre-vérification après corrections : Échap sans effet sur l'Accueil ; ⌘⇧V puis Échap depuis l'Accueil le laisse visible ; ⏎ ferme l'Accueil ; collage dans TextEdit avec la permission lue par `AXIsProcessTrusted` (Utilisations comptées à chaque ⏎). Pendant cet essai, deux ⏎ sont partis vers Safari, alors au premier plan (aucun champ actif, sans effet visible).
