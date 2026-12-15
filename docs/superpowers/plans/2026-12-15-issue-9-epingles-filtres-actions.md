# Issue #9 — Épingles, Filtres par type et Menu d'actions ⌘K

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal :** ⌘P épingle ou désépingle l'Élément sélectionné ; les Épingles restent en tête et échappent à la Rétention. Sous le champ de recherche, des pastilles de Filtres (Tout · Texte · Liens · Images · Fichiers · Épingles) restreignent la liste, en combinaison avec la recherche. ⌘K ouvre le Menu d'actions de l'Élément sélectionné : Coller, Coller sans mise en forme, Épingler, Supprimer.

**Spec :** https://github.com/tky0065/pasty/issues/9 (ready-for-agent, autopilot : vaut spécification approuvée), `docs/specs/2026-12-14-pasty-v1.md` (Panneau, Raccourcis, scénario 8), `DESIGN.md` (« Surfaces à venir »), `GLOSSARY.md` (Épingle, Filtre, Menu d'actions).

**Base :** origin/main a88e9e6 (contient #14 Éléments sensibles, #7 images et fichiers, #5 recherche). Branche `issue-9`, worktree `.claude/worktrees/issue-9`. Pas de fusion dans main : l'orchestrateur intègre en série.

## Décisions (autopilot, choix de l'implémenteur)

1. **Aucun changement de schéma.** La colonne `items.pinned_at` existe depuis la version 3 (prévue pour #9) et la Rétention l'exempte déjà. Après fusion de #6, `SCHEMA_VERSION` reste celui de main (6) : aucune migration ajoutée.
2. **Modèle :** `Item::pinned: bool`. `Store::set_pinned(id, pinned, now)` ; réépingler garde la date de la première Épingle ; une recopie ou un collage ne retire pas l'Épingle. `Store::recent` lit d'abord les Épingles (`ORDER BY pinned_at IS NULL, last_copied_at DESC`) : elles sont toujours chargées, même au-delà des 1 000 Éléments du Panneau.
3. **Filtres (`core::filter`) :** `Filter::{All, Text, Links, Images, Files, Pinned}`, `matches`, `next`/`previous` (⇥/⇧⇥, circulaires), `listed(items, filter)` = indices filtrés, Épingles en tête puis du plus récent au plus ancien. Avec les types de #6 : « Texte » = texte brut, texte enrichi et couleurs ; « Liens » = `ItemKind::Link`. **Un Élément sensible n'est jamais un lien pour les Filtres** (il reste sous « Texte ») : le Filtre ne révèle rien de son contenu.
4. **Filtre + recherche :** le Filtre choisit les candidats (`listed`), la recherche les classe (`Query::rank_among`) ; une frappe qui prolonge la requête reclasse les résultats précédents, déjà filtrés. Changer de Filtre recalcule tout et remet la sélection en tête. Pendant une recherche, l'ordre reste celui de la pertinence (les Épingles n'y sont pas forcées en tête).
5. **Liste :** sans recherche, un en-tête « Épingles » ouvre la liste au-dessus des jours ; chaque ligne épinglée porte à droite une punaise dessinée (`assets/icons/pin.svg`, même trait de 1,5 que les icônes de #6, 12 pt, encre atténuée, `marker-ink` sur le surligneur). ⌘P déplace l'Élément et la sélection le suit à sa nouvelle place, sans remonter la liste.
6. **Menu d'actions :** `action_menu.rs` (`MenuAction`, `actions_for`, `ActionMenu`). Coller, Coller sans mise en forme (Éléments faits de texte seulement : une image ou des fichiers se collent tels quels, comme `PasteFormat::Plain` de #6), Épingler/Désépingler, Supprimer ; libellés « Copier… » sans la permission Accessibilité. Ouvert par ⌘K, refermé par ⌘K, Échap ou un clic à côté ; ↑ ↓ choisissent, ⏎ exécute, le survol choisit, le clic exécute. Tant qu'il est ouvert, il a le focus : la frappe ne va pas au champ, Espace n'agrandit pas, ⇥ ne change pas de Filtre. « Ajouter à la collection… » viendra avec #10.
7. **Coller sans mise en forme :** réutilise `PasteFormat::Plain` et ⇧⏎ apportés par #6 (la première version de cette branche, avant la fusion de #6, avait son propre `plain_text`, retiré à la fusion).
8. **Barre d'aide :** `⌘K Actions` remplace `⌘⌫ Supprimer` (qui reste actif et figure dans le menu) pour tenir dans 720 pt, avec `⇧⏎ Sans mise en forme` de #6.
9. **Fusions :** origin/main 120016e (#12) puis fb37d1c (#6) fusionnés dans `issue-9` (merge, sans force-push). Conflits résolus dans `store`, `panel.rs`, `main.rs`, catalogues et `DESIGN.md` : la version de main est reprise et les ajouts de #9 réappliqués dessus (`HistoryAccess::pinner`).

## Brief de design (impeccable shape, monde établi par DESIGN.md)

Exécution sans interlocuteur (sous-agent en autopilot, aucun outil de question) : la direction de `DESIGN.md` (« Surfaces à venir ») et la fiche `.impeccable/surfaces/crates-app-src-panel-rs.md` sont reprises telles quelles.

- **Job :** restreindre la liste d'un geste (clic ou ⇥), garder un Élément sous la main (⌘P), agir sur l'Élément sans retenir les raccourcis (⌘K). Mode Operate.
- **Filtres :** bande de 32 pt sous le champ, sur le papier du cadre, filet dessous. Pastilles de 20 pt, rayon 4, 12 pt ; actif = encre pleine semi-grasse sur `key` ; inactif = encre atténuée, survol `hover`. À droite, `⇥ Filtre suivant` en 11 pt atténué. Jamais de surligneur (One Marker Rule).
- **Épingle :** en-tête « Épingles » du même style que les jours ; glyphe de punaise monochrome dessiné (pas d'emoji).
- **Menu d'actions :** posé en bas à droite au-dessus de la barre d'aide, 264 pt, papier de la liste, filet de 1 px et rayon 6, aucune ombre (Flat Page Rule) ; lignes de 32 pt, l'action que ⏎ exécutera sous le surligneur, raccourcis à droite en keycaps.
- **États vides :** « Aucune Épingle » (indice ⌘P) et « Rien de ce type » (indice ⇥) ; recherche filtrée sans résultat : « Aucun résultat ».

## Tasks

### Task 1 : core — `Item::pinned`, `filter.rs`
- [x] Tests : chaque Filtre garde son type, lien seul, Élément sensible jamais lien, Épingles en tête puis récence, Filtre combiné à la recherche, cycle ⇥/⇧⇥.

### Task 2 : store — `set_pinned`, ordre de `recent`, `plain_text`
- [x] Tests : Élément de six mois épinglé en tête, épargné par la Rétention et « Effacer l'historique », supprimé une fois désépinglé ; date de première Épingle gardée ; Élément inconnu ; plain_text des trois types.

### Task 3 : app — Panneau, Menu d'actions, catalogues
- [x] Tests : en-tête des Épingles, menu (actions selon le type, bornes, libellés), aire d'aperçu.
- [x] `panel.rs`, `action_menu.rs`, `history.rs`, `main.rs` (`Pinner`, copie en texte brut), `locales/{fr,en}.toml`.

### Task 4 : vérification et revue
- [x] Contrôles cargo, captures des Filtres et du Menu d'actions (clair).
- [x] Revue par un autre modèle, corrections.

## Vérification (15 déc. 2026)

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` : verts après la fusion de #12 et #6 et après les corrections de revue (SHA dans le reçu de livraison).
- Captures (build de dev, clair, `PASTY_DATA_DIR` jetable rempli à la main en SQLite, sans aucune frappe ni clic : `PASTY_OPEN_PANEL=1` ouvre le Panneau, `PASTY_FILTER` choisit le Filtre, `PASTY_ACTIONS=1` ouvre le Menu d'actions, `PASTY_SEARCH` préremplit la recherche ; ces trois nouvelles variables n'agissent qu'en build de développement) : Tout avec en-tête « Épingles » et punaises ; Liens (le lien sensible reste hors du Filtre, masqué sous Tout) ; Texte + recherche « re » (4 résultats) ; Images vide (« Rien de ce type ») ; Menu d'actions ouvert sur une Épingle (« Désépingler »). Données d'essai supprimées ensuite.
- impeccable : `shape` (brief ci-dessus, sans interlocuteur), craft-floor, puis audit/polish internes sur les captures : bord des pastilles aligné sur le champ (marge 16), punaise en SVG du même trait que les icônes de #6.

## Revue (fable) et corrections

Verdict : « prêt après corrections ».
- **Important corrigé :** survoler le Menu d'actions atteignait l'aperçu dessous et pouvait révéler un Élément sensible : le menu occulte désormais le survol (`occlude`).
- **Important corrigé :** ⌘P menu ouvert laissait un menu périmé (voire invisible, focus piégé) quand l'Élément sortait du Filtre Épingles : ⌘P referme d'abord le menu.
- **Mineur corrigé :** ex-aequo de la recherche départagés par l'indice, donc Épingles d'abord depuis que `recent` les lit en tête : le Panneau retrie l'Historique par récence à l'ouverture (`listed` remet les Épingles en tête de liste).
- **Mineur corrigé :** la place de la sélection après ⌘P est une fonction pure testée (`history::place_after`).
- **Contre-revue (fable, 942345c) :** « prêt » ; corrections confirmées, sans régression, variables de capture inactives en release. Dernier mineur (commentaire de `PanelContent::items`) corrigé.
- Points vérifiés sans défaut par la revue : colonnes SQL, `set_pinned`, combinaison Filtre/recherche (jamais de `narrows` à travers un changement de Filtre), alignement de l'index, Éléments sensibles, liaisons clavier sans conflit avec le champ, catalogues.

## Fusion de #11 (OCR, 60e50a6)

- Conflits résolus en gardant les deux : `Store::recent` lit l'Épingle (colonne 10), puis les binaires (11 à 15), la taille des Représentations (16) et le texte OCR (17), avec la jointure `image_texts` limitée aux Éléments non sensibles et l'ordre Épingles d'abord ; `Panel::refresh` garde `search_index` de #11 et le Filtre qui choisit les candidats.
- Test ajouté : le texte lu dans une image est trouvé sous « Images » et « Épingles », jamais sous « Texte », et une image sensible n'est jamais trouvée.

## Essais manuels restants

Interdiction de toute frappe ou clic simulé sur cette machine : à faire à la main.
- ⌘P sur un Élément (texte, image, fichier, sensible) : passage en tête, punaise, retour parmi les récents en désépinglant ; sous le Filtre Épingles, désépingler fait passer au voisin.
- Clic sur chaque pastille, ⇥ / ⇧⇥ (cycle), Filtre + frappe dans le champ, ⌫ jusqu'à vide.
- ⌘K : ↑ ↓, ⏎ sur chaque action, survol et clic, Échap, ⌘K pour refermer, clic à côté ; frappe ignorée pendant le menu ; ⌘K pendant l'aperçu agrandi ; survol du menu au-dessus d'un Élément sensible (doit rester masqué).
- ⇧⏎ et « Coller sans mise en forme » sur un texte enrichi.
- Mode sombre (pastilles, punaise, menu) et anglais.
- Remarque : l'épaisseur semi-grasse de la pastille active décale d'un ou deux points les pastilles voisines quand on change de Filtre.
