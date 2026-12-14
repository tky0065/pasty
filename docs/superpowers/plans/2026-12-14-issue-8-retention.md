# Issue #8 — Rétention, plafond de taille et effacement de l'Historique

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** la Rétention supprime, au lancement puis toutes les heures, les Éléments plus anciens que la durée choisie (1 jour, 1 semaine, 1 mois par défaut, illimitée) puis les plus anciens tant que le plafond (2 Go par défaut) est dépassé ; leurs binaires partent avec eux. « Effacer l'historique » supprime tout sauf les Épingles et les Collections. Durée et plafond sont des préférences stockées.

**Architecture:** `core::retention` porte la règle pure (`RetentionPeriod`, `RetentionPolicy`, `Exemption`, `RetentionCandidate`, `items_to_delete`). `store` passe au schéma 3 (colonnes `pinned_at` et `collection_id` sur `items`, tables `item_binaries` et `preferences`), lit les candidats, applique la règle dans une transaction puis supprime les fichiers binaires. `app` lance la Rétention à l'ouverture de l'Historique puis toutes les heures.

**Spec:** issue https://github.com/tky0065/pasty/issues/8, `docs/specs/2026-12-14-pasty-v1.md` (scénarios 8 et 11), ADR 0003 et 0004.

## Global Constraints

- `core` sans GPUI ni macOS ; `app` → `store` → `core`.
- Toute base de version 2 existante migre vers 3 sans perte (test sur fichier v2 construit à la main).
- Pas d'UI : Réglages (#13) et barre des menus (#12) brancheront `Store::set_retention_policy` et `Store::clear_history`.
- Contrôles : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `git diff --check`.

## Décisions (autopilot, choix de l'implémenteur)

- L'âge d'un Élément se mesure depuis sa **dernière** copie (`last_copied_at`) : un contenu recopié est à nouveau récent. 1 jour = 24 h, 1 semaine = 7 j, 1 mois = 30 j ; un Élément d'exactement la durée limite est conservé (strictement plus ancien → supprimé).
- Plafond en base 1 000 comme les tailles affichées : 2 Go = 2 000 000 000 octets. La taille d'un Élément = `byte_size` du texte + tailles de ses binaires. Les Éléments exemptés comptent dans le total mais ne sont jamais supprimés ; si eux seuls dépassent le plafond, tous les autres partent et le total reste au-dessus.
- Exemption = épinglé **ou** dans une Collection (`Exemption::is_exempt`). Le schéma 3 ajoute dès maintenant `items.pinned_at` (NULL = non épinglé) et `items.collection_id` (NULL = hors Collection) pour que le prédicat soit complet et testé ; #9 et #10 rempliront ces colonnes (la table des Collections arrivera avec #10).
- Binaires : fichiers dans `binaries/` à côté de la base (ADR 0003), une ligne `item_binaries` par fichier avec clé étrangère `ON DELETE CASCADE`. Les lignes sont supprimées dans la transaction, les fichiers après validation (un fichier déjà absent n'est pas une erreur). `Store::attach_binary` sert à #7 et aux tests.
- Préférences : table `preferences (key, value TEXT)` ; valeur inconnue ou illisible → valeur par défaut.
- Périodicité : au lancement puis toutes les heures.
- « Effacer l'historique » : `Store::clear_history` (sans confirmation, qui arrive avec #12) ; pas de câblage UI dans cette issue.

## Review Focus

1. Scénario 8 : Élément de plus d'un mois supprimé avec son fichier binaire ; Élément épinglé de six mois conservé.
2. Plafond dépassé → les plus anciens non exemptés partent jusqu'à passer sous le plafond.
3. `clear_history` vide l'Historique sauf épinglés / en Collection, binaires compris.
4. Migration d'un fichier v2 réel : données intactes, version 3, Rétention fonctionnelle.

---

### Task 1 : core — règle de Rétention

**Files:** create `crates/core/src/retention.rs` ; modify `crates/core/src/lib.rs`.

- [x] Tests : durées, défaut 1 mois/2 Go, clés de préférences aller-retour, âge strict, exemption (épingle, Collection), plafond par les plus anciens, exemptés jamais supprimés, illimitée + plafond.
- [x] Implémenter, tests verts.

### Task 2 : store — schéma 3, binaires, préférences, Rétention, effacement

**Files:** modify `crates/store/src/lib.rs`.

- [x] Tests : migration v2 → v3 depuis un fichier, cascade des binaires (Rétention et effacement), préférences persistées, plafond, exemption.
- [x] Implémenter, tests verts.

### Task 3 : app — Rétention au lancement puis toutes les heures

**Files:** modify `crates/app/src/main.rs`.

- [x] `History::apply_retention`, appelé à l'ouverture et par une boucle horaire.
- [x] Contrôles complets verts.

## Revue et livraison

- Implémentation : Claude Opus 5.5 (seul auteur). Revue finale : agent neuf sur Fable, verdict « approve with fixes », aucun constat critique.
- Corrigé (important) : `item_binaries.id` en `AUTOINCREMENT`, pour qu'un nom de fichier binaire ne soit jamais réutilisé après une suppression (test `a_deleted_binary_file_name_is_never_reused`). Corrigé (mineur) : `delete_items` compte les lignes réellement supprimées ; test store « illimitée + plafond ».
- Mineurs reportés :
  - une horloge système avancée par erreur au lancement supprime l'Historique non exempté (pas de garde-fou) ;
  - fichiers orphelins de `binaries/` (crash entre validation et suppression) jamais balayés, et non comptés dans le plafond ;
  - lecture complète de `items` sur le thread principal à chaque passage (index couvrant ou thread de fond si l'Historique texte devient très gros) ;
  - migration en transaction différée (antérieur à cette issue) : `TransactionBehavior::Immediate` éviterait un échec si deux instances migrent en même temps ;
  - `collection_id` sans clé étrangère : #10 devra remettre NULL à la suppression d'une Collection ;
  - un `size_cap` de 0 supprime tout le non-exempté : #13 doit valider la saisie ;
  - Rétention de 24 h des Éléments sensibles (#14) : `RetentionCandidate` devra porter un âge maximal propre.
