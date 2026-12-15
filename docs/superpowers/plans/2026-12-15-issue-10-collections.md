# Issue #10 — Collections : créer, ranger, filtrer, supprimer

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal :** depuis le Menu d'actions (⌘K), « Ajouter à la collection… » range l'Élément sélectionné dans une Collection existante ou en crée une en tapant son nom. Un Élément appartient à au plus une Collection ; le ranger ailleurs le déplace. Chaque Collection devient une pastille de Filtre. Les Éléments d'une Collection échappent à la Rétention ; supprimer une Collection (opération du `store`, l'interface viendra avec les Réglages, #13) les rend à l'Historique normal.

**Spec :** https://github.com/tky0065/pasty/issues/10 (ready-for-agent, autopilot : vaut spécification approuvée), `docs/specs/2026-12-14-pasty-v1.md` (scénario 9), `DESIGN.md` (Filtres, Menu d'actions), `GLOSSARY.md` (Collection, Filtre, Rétention).

**Base :** origin/main 631d4e5 (contient #14, #7, #5, #12, #6, #11, #9). Branche `issue-10`, worktree `.claude/worktrees/issue-10`. Pas de fusion dans main : l'orchestrateur intègre.

## Décisions (autopilot, choix de l'implémenteur)

1. **Schéma 7** (depuis 6) : table `collections (id AUTOINCREMENT, name UNIQUE COLLATE NOCASE, created_at)`, index `items_by_collection`. La colonne `items.collection_id` existe depuis la version 3 ; la migration la remet à NULL (aucune Collection n'existait avant). `image_texts` reste créée à part par `init` (elle l'est déjà sur les bases existantes ; rien à gagner à la déplacer).
2. **Modèle (`core::collection`) :** `CollectionId`, `Collection { id, name }`, `collection_name` (nom nettoyé : une ligne, espaces de bord retirés, 60 caractères au plus ; `None` s'il est vide), `find_by_name` (sans tenir compte de la casse), `Item::collection: Option<CollectionId>`.
3. **Store :** `collections()` (ordre de création), `create_collection(name, now)` (renvoie la Collection de même nom si elle existe déjà), `set_collection(item, Option<CollectionId>)` (déplace, ou retire ; refuse une Collection inconnue), `delete_collection(id)` (ses Éléments reviennent à l'Historique normal, donc à la Rétention). `recent` charge Épingles et Éléments de Collections avant les autres : une Collection ne perd jamais d'Élément au-delà de la limite de lecture.
4. **Filtres :** `Filter::Collection(CollectionId)`. `Filter::ALL` reste la liste des Filtres fixes ; `filter::chips(collections)` donne toutes les pastilles (fixes puis Collections, dans l'ordre de création) et ⇥/⇧⇥ les parcourent (`next_in`/`previous_in`).
5. **Menu d'actions :** nouvelle action « Ajouter à la collection… » (« Ranger dans une autre collection… » si l'Élément en a déjà une), entre Épingler et Supprimer, avec un chevron `›` au lieu d'un raccourci. La choisir remplace le contenu du menu par le **sélecteur de Collection** (même boîte, même place) : un champ « Nom de la collection » focalisé, puis les Collections dont le nom contient ce qu'on tape (la Collection actuelle cochée), puis « Créer « … » » si le nom tapé n'existe pas, puis « Retirer de « … » » si l'Élément est rangé et que le champ est vide. ↑ ↓ et le survol choisissent, ⏎ et le clic exécutent, Échap revient aux actions, ⌘K ou un clic à côté referment. Logique pure dans `action_menu.rs` (`picker_choices`).
6. **Panneau :** après un rangement, l'Élément reste sélectionné (s'il sort du Filtre actif, la sélection passe au voisin, comme ⌘P). Une Collection créée ajoute sa pastille aussitôt. L'aperçu montre le fait « Collection » quand l'Élément est rangé. Un Élément sensible reste masqué : ni le menu ni les pastilles ne montrent de contenu.
7. **Variable de capture** (build de développement) : `PASTY_FILTER` accepte aussi le nom d'une Collection ; `PASTY_ACTIONS=collection` ouvre directement le sélecteur.

## Brief de design (impeccable shape, sans interlocuteur)

Exécution en sous-agent sans outil de question : hypothèses marquées, monde établi par `DESIGN.md` et la fiche `.impeccable/surfaces/crates-app-src-panel-rs.md` repris tels quels.

- **Job :** ranger d'un geste un Élément réutilisable (signature, adresse, modèle de réponse) et le retrouver d'un clic sur sa pastille. Mode Operate ; grand public qui ne gère pas, qui retrouve (principe 4).
- **Sélecteur :** pas de second menu flottant à côté (le Panneau fait 720 pt, un sous-menu en cascade sortirait du cadre) : le contenu du Menu d'actions est remplacé, comme une page tournée. Champ en haut au style du champ de recherche (fond `key`, rayon 6, filet `ink-muted` au focus), lignes de 32 pt, seule la ligne que ⏎ exécutera sous le surligneur. Coche `✓` atténuée pour la Collection actuelle ; « Créer « nom » » en clair (le geste de création est lisible, pas caché derrière une icône « + »). Au plus 6 Collections listées (la Collection au nom exact toujours en tête) ; la frappe filtre.
- **Pastilles :** après « Épingles », un filet vertical de 1 px sépare les Filtres fixes des Collections ; même style de pastille. Noms longs tronqués à 160 pt. Trop de pastilles : la bande défile horizontalement, `⇥ Filtre suivant` reste à droite.
- **États :** Collection sans Élément : « Collection vide » + indice « ⌘K puis Ajouter à la collection… ». Nom vide : pas de ligne « Créer ».
- **Hypothèses :** ordre des Collections = ordre de création ; ⏎ sur une Collection partiellement correspondante la choisit (la ligne « Créer » vient après) ; Échap dans le sélecteur revient aux actions (convention des sous-menus macOS).

## Tasks

### Task 1 : core — `collection.rs`, `Item::collection`, Filtre de Collection
- [x] Tests : nom nettoyé, recherche par nom sans casse, Filtre de Collection, pastilles et cycle ⇥ avec Collections.

### Task 2 : store — schéma 7, CRUD des Collections, `recent`
- [x] Tests : migration 6 → 7, création idempotente, déplacement, Collection inconnue refusée, survie à la Rétention, suppression d'une Collection puis Rétention, « Effacer l'historique », `recent` lit les Éléments rangés au-delà de la limite.

### Task 3 : app — sélecteur, pastilles, aperçu, catalogues
- [x] Tests : `picker_choices`, libellés, action du menu.

### Task 4 : vérification et revue
- [x] Contrôles cargo, captures passives, revue par un autre modèle.

## Vérification (15 déc. 2026)

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (core 102, store 71, app 65, platform 35, packaging 6) : verts, avant et après les corrections de revue.
- Captures passives (build de dev, clair, `PASTY_DATA_DIR` jetable rempli en SQLite, aucune frappe ni clic) : pastille « Signatures e-mail » active avec un Élément sensible masqué et le fait « Collection » ; sélecteur ouvert sur un Élément de « Adresses » (coche, « Retirer de « Adresses » ») ; Menu d'actions avec « Ajouter à la collection… » et son chevron. Données et captures plein écran supprimées ensuite.
- impeccable : `shape` (brief ci-dessus, sans interlocuteur), craft-floor (icônes dessinées en SVG au trait de 1,5 : chevron, coche, plus ; pas de glyphes Unicode), audit/polish sur les captures.

## Revue (sonnet) et corrections

Implémenteur : Claude Opus 5.5 ; relecteur : sonnet. Verdict : « prêt après corrections », aucun constat critique.
- **Important corrigé :** une Collection au nom exact pouvait être cachée par la limite de 6 lignes et ⏎ rangeait dans une autre : elle passe désormais en tête (test `the_exact_name_is_never_hidden_by_the_row_limit`).
- **Important corrigé :** ⌘⌫, ⌘P et ⌘1…⌘9 agissaient sur l'Élément pendant la frappe du nom : ignorés dans le sélecteur (la touche continue vers le champ).
- **Mineurs corrigés :** commentaire de `filter_label` déplacé, test de `chip_child`.
- **Mineurs notés :** `Filter::Collection` a la clé `collection` (sans usage) ; `PASTY_FILTER` choisit une Collection par son nom.
- Vérifié sans défaut : indices de colonnes décalés, idempotence de la création face à `COLLATE NOCASE` (le Rust replie plus que SQLite, la contrainte ne peut pas échouer), Rétention et effacement, cycle des pastilles, focus et Échap, masquage des Éléments sensibles, catalogues.

## Essais manuels restants

Interdiction de toute frappe ou clic simulé sur cette machine : à faire à la main.
- Scénario 9 : ⌘K → « Ajouter à la collection… » → taper « Signatures e-mail » → ⏎ : la pastille apparaît, l'Élément y est.
- Ranger dans une autre Collection (déplacement), « Retirer de », ⏎ sur la Collection actuelle (rien ne change), Échap (retour aux actions), ⌘K et clic à côté (fermeture), survol et clic des lignes.
- Espace, ⌘⌫, ⌘A, ⌘V et accents dans le champ du nom ; ⌘P et ⌘1…9 ignorés pendant la frappe.
- Sous le Filtre d'une Collection, ranger ailleurs : la sélection passe au voisin ; Collection vide (« Collection vide »).
- Beaucoup de Collections : défilement de la bande, ⇥ / ⇧⇥ qui garde la pastille visible ; nom long tronqué.
- Mode sombre et anglais.
- Remarque : une pastille coupée par le bord droit de la bande l'est net, au milieu d'un mot.
