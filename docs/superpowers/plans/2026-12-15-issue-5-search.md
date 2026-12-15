# Issue #5 — Recherche floue instantanée et raccourcis clavier du Panneau

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** le champ de recherche, focalisé à l'ouverture du Panneau, filtre l'Historique à chaque frappe par recherche floue, correspondances surlignées. ⌘1…⌘9 collent le n-ième Élément affiché (même chemin que ⏎), ⌘⌫ supprime l'Élément sélectionné et ses binaires. La barre d'aide rappelle les raccourcis. Moins de 16 ms par frappe sur 10 000 Éléments.

**Architecture:** `core` ajoute `search::Query` (Rust pur) : `Query::new(texte)`, `rank(textes) -> indices`, `highlights(texte) -> plages d'octets`, `score`. `store` ajoute `Store::delete_item(id)` (réutilise `delete_items`, binaires compris). `app` ajoute `search_field.rs` (champ de saisie GPUI dérivé de l'exemple `input` de gpui 0.3, avec `EntityInputHandler` pour les méthodes de saisie et les accents morts), et le Panneau tient `query`, `visible` (indices des Éléments affichés) et un `Deleter` fourni par `main.rs`.

**Tech Stack:** Rust 1.100.1, gpui =0.3.0 (aucune nouvelle dépendance).

**Spec:** https://github.com/tky0065/pasty/issues/5, `docs/specs/2026-12-14-pasty-v1.md` (Panneau, Raccourcis, scénario 6), `DESIGN.md`, ADR 0001.

## Global Constraints

- `core` reste sans GPUI ni macOS ; dépendances `app` → `store`/`platform` → `core`.
- Textes visibles dans `crates/app/locales/{fr,en}.toml` (parité testée).
- Contrôles : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo bench -p pasty-core --bench search`.

## Décisions (autopilot, choix de l'implémenteur)

1. **Correspondance :** chaque mot de la requête doit apparaître comme sous-suite du texte (lettres dans l'ordre, éventuellement espacées). Casse et accents latins ignorés (« ete » trouve « Été », « garcon » trouve « Garçon »).
2. **Classement :** 16 points par lettre, +16 par lettre consécutive, +14 par lettre qui ouvre un mot (+8 si c'est la première du mot cherché), pénalité de trou (3 + caractères sautés, plafonnée à 20) et de début tardif (au plus 12). Une occurrence exacte est cherchée d'abord (meilleure de 16 au plus), sinon la fenêtre la plus serrée (avance puis recul). À score égal, l'Élément le plus récent passe devant (tri stable).
3. **Liste filtrée :** sans requête, l'Historique par jour comme avant. Avec une requête, une liste à plat dans l'ordre du classement, sous un seul en-tête « 12 résultats » (même style que les en-têtes de jour). La sélection revient en tête à chaque frappe.
4. **Surlignage :** One Marker Rule — le surligneur reste à la sélection. Dans les lignes, les lettres trouvées passent en semi-gras ; dans l'aperçu, semi-gras sur fond `key`. Si la première correspondance est loin dans le texte, le résumé de la ligne commence 12 caractères avant elle, précédé de « … ».
5. **⌘1…⌘9 :** `PasteNth(n)` appelle `Panel::paste` sur le n-ième Élément affiché (résultats de la recherche compris). Liaisons `cmd-1`…`cmd-9` : sur une disposition où ⌘ + touche du 1 ne donne pas « 1 » (AZERTY), à vérifier (voir remarques).
6. **⌘⌫ :** supprime l'Élément sélectionné en base, binaires compris, même épinglé ou rangé (action explicite de l'utilisateur, contrairement à la Rétention). Pas de confirmation ; la sélection reste à la même place (Élément suivant). Échec : l'Élément reste affiché, erreur journalisée.
7. **Champ :** 28 pt dans la bande de 44 pt, fond `key`, rayon 6, texte 13 pt, placeholder en encre atténuée, filet `ink-muted` d'un point au focus, curseur d'un point à l'encre, sélection sur `thumb`. Touches propres au champ : ⌫, ⌦, ← →, ⇧← ⇧→, ⌘A, ⌘← ⌘→, début/fin, ⌘V (le texte collé est ramené à une ligne). ⌘C/⌘X non pris en charge : copier la requête créerait un Élément. ↑ ↓ ⏎ Échap restent au Panneau ; Échap ferme toujours (spec).
8. **Aucun résultat :** état vide existant (titre 13 semi-gras, indice 12 atténué) : « Aucun résultat » / « Aucun Élément ne contient ces lettres dans cet ordre. Essayez moins de lettres ou un autre mot. » La barre d'aide n'y garde que `esc Fermer`.
9. **Barre d'aide :** `⏎ Coller`, `↑ ↓ Parcourir`, `⌘1…9 Coller par rang`, `⌘⌫ Supprimer`, `esc Fermer`.
10. **Benchmark :** `crates/core/benches/search.rs` (`harness = false`, sans dépendance), corpus reproductible de 10 000 textes (80 % courts, 15 % moyens, 5 % longs jusqu'à 20 000 caractères), chaque requête tapée lettre par lettre ; échoue si la frappe la plus lente dépasse 16 ms.
11. Implémentation directe (tâches séquentielles), revue finale déléguée à un autre modèle.

## Brief de design (impeccable shape, monde établi par DESIGN.md)

Hypothèse : exécution sans interlocuteur (sous-agent en autopilot, aucun outil de question) ; la direction de `DESIGN.md` et de la fiche `.impeccable/surfaces/crates-app-src-panel-rs.md` est reprise telle quelle, en remplissant la place réservée « Champ de recherche ».

- **Job :** retrouver en trois lettres un Élément copié plus tôt, puis ⏎ ou ⌘n. Mode Operate.
- **Hiérarchie :** le champ remplace le titre provisoire « Historique » ; c'est le seul élément de la bande du haut (les Filtres viendront à sa droite).
- **États :** Historique vide, indisponible, recherche sans résultat, résultats (en-tête de nombre), requête vide (par jour).
- **Contraintes :** aucune nouvelle couleur ; texte du placeholder en `ink-muted` sur `key` (contraste à tester) ; pas de glyphe-icône de loupe.

## Tasks

### Task 1 : core — `search::Query`
- [x] Tests de classement (ordre des lettres, casse/accents, consécutives, débuts de mot, début précoce, égalité → récence, tous les mots, occurrence exacte, fenêtre serrée, plages d'octets).
- [x] Implémenter ; benchmark `benches/search.rs`.

### Task 2 : store — `delete_item`
- [x] Test : Élément épinglé supprimé avec son binaire, l'autre intact ; deuxième appel → `false`.

### Task 3 : app — champ, filtrage, raccourcis, aide
- [x] Tests : résumé avec surlignage et fenêtre avant une correspondance lointaine, ⌘n → n-ième visible, lignes de résultats, sélection gardée après suppression, nombre de résultats fr/en, champ (une ligne, UTF-16).
- [x] `search_field.rs`, `Panel` (query, visible, `PasteNth`, `DeleteSelected`), `main.rs` (`Deleter`), catalogues.

### Task 4 : vérification
- [ ] Contrôles cargo, benchmark, captures clair/sombre d'une recherche avec surlignage, essais manuels.
