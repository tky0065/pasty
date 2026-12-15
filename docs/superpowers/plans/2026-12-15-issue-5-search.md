# Issue #5 — Recherche floue instantanée et raccourcis clavier du Panneau

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** le champ de recherche, focalisé à l'ouverture du Panneau, filtre l'Historique à chaque frappe par recherche floue, correspondances surlignées. ⌘1…⌘9 collent le n-ième Élément affiché (même chemin que ⏎), ⌘⌫ supprime l'Élément sélectionné et ses binaires. La barre d'aide rappelle les raccourcis. Moins de 16 ms par frappe sur 10 000 Éléments.

**Architecture:** `core` ajoute `search::Query` (Rust pur) : `Query::new(texte)`, `rank(textes) -> indices`, `highlights(texte) -> plages d'octets`, `score`. `store` ajoute `Store::delete_item(id)` (réutilise `delete_items`, binaires compris). `app` ajoute `search_field.rs` (champ de saisie GPUI dérivé de l'exemple `input` de gpui 0.3, avec `EntityInputHandler` pour les méthodes de saisie et les accents morts), et le Panneau tient `query`, `visible` (indices des Éléments affichés) et un `Deleter` fourni par `main.rs`.

**Tech Stack:** Rust 1.100.1, gpui =0.3.0. Seul ajout : `libc` en dev-dependency de `core`, pour le temps CPU du thread dans le benchmark (seul `unsafe`, commenté).

**Spec:** https://github.com/tky0065/pasty/issues/5, `docs/specs/2026-12-14-pasty-v1.md` (Panneau, Raccourcis, scénario 6), `DESIGN.md`, ADR 0001.

## Global Constraints

- `core` reste sans GPUI ni macOS ; dépendances `app` → `store`/`platform` → `core`.
- Textes visibles dans `crates/app/locales/{fr,en}.toml` (parité testée).
- Contrôles : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo bench -p pasty-core --bench search`.

## Décisions (autopilot, choix de l'implémenteur)

0. **Recherche et Éléments sensibles (#14) :** l'index et le surlignage lisent `Item::searchable_text` ; un Élément sensible n'est jamais trouvé ni surligné (il reste visible, masqué, sans requête).
1. **Correspondance :** chaque mot de la requête doit apparaître comme sous-suite du texte (lettres dans l'ordre, éventuellement espacées). Casse et accents latins ignorés (« ete » trouve « Été », « garcon » trouve « Garçon »).
2. **Classement :** 16 points par lettre, +16 par lettre consécutive, +14 par lettre qui ouvre un mot (+8 si c'est la première du mot cherché), pénalité de trou (3 + caractères sautés, plafonnée à 20) et de début tardif (au plus 12). La meilleure occurrence exacte (16 au plus, dans les 4 096 premiers octets pour le classement) est comparée à la fenêtre espacée la plus serrée (avance puis recul) ; la mieux notée l'emporte. Trous et début tardif sont comptés en octets. À score égal, l'Élément le plus récent passe devant.
   **Vitesse :** `Index` garde chaque texte replié (une `str`, donc les recherches rapides de `str`), construit en arrière-plan à l'ouverture du Panneau ; une frappe qui prolonge la requête (`Query::narrows`) ne reclasse que les résultats précédents (`rank_among`).
3. **Liste filtrée :** sans requête, l'Historique par jour comme avant. Avec une requête, une liste à plat dans l'ordre du classement, sous un seul en-tête « 12 résultats » (même style que les en-têtes de jour). La sélection revient en tête à chaque frappe.
4. **Surlignage :** One Marker Rule — le surligneur reste à la sélection. Dans les lignes, les lettres trouvées passent en semi-gras ; dans l'aperçu, semi-gras sur fond `key`. Si la première correspondance est loin dans le texte, le résumé de la ligne commence 12 caractères avant elle, précédé de « … ».
5. **⌘1…⌘9 :** `PasteNth(n)` appelle `Panel::paste` sur le n-ième Élément affiché (résultats de la recherche compris). Liaisons `cmd-1`…`cmd-9` doublées par leur équivalent dans la disposition du lancement (`use_key_equivalents`, tables de gpui : en AZERTY, ⌘ + touche du 1 = `cmd-&`).
6. **⌘⌫ :** supprime l'Élément sélectionné en base, binaires compris, même épinglé ou rangé (action explicite de l'utilisateur, contrairement à la Rétention). Pas de confirmation ; la sélection reste à la même place (Élément suivant) et la liste garde son défilement. Échec : l'Élément reste affiché, erreur journalisée.
7. **Champ :** 28 pt dans la bande de 44 pt, fond `key`, rayon 6, texte 13 pt, placeholder en encre atténuée, filet `ink-muted` d'un point au focus, curseur d'un point à l'encre, sélection sur `thumb`. Touches propres au champ : ⌫, ⌦, ← →, ⇧← ⇧→, ⌘A, ⌘← ⌘→, début/fin, ⌘V (le texte collé est ramené à une ligne). ⌘C/⌘X non pris en charge : copier la requête créerait un Élément. Requête bornée à 200 caractères ; pendant une composition (accent mort), la recherche attend la validation. `PASTY_SEARCH` préremplit le champ pour les captures (comme `PASTY_TIMING`). ↑ ↓ ⏎ Échap restent au Panneau ; Échap ferme toujours (spec).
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
- [x] Contrôles cargo, benchmark, capture claire d'une recherche avec surlignage.
- [ ] Essais manuels au clavier (voir « Essais manuels restants »).

## Vérification (15 déc. 2026, SHA vérifié dans le reçu)

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` : verts (core 50, app 38, store 32, platform 18, packaging 6).
- `cargo bench -p pasty-core --bench search` (release, 10 000 textes, 10 244 846 caractères, 1 024 en moyenne, charge machine ≈ 9 sur 4 cœurs) : pire frappe 10,34 ms CPU, pire requête entière 11,17 ms CPU (objectif < 16 ms) ; préparation de l'index 48 ms, une fois, en arrière-plan. Sous une charge de 30 à 100 (autres agents qui compilaient), les mêmes mesures montaient à 12–18 ms : la marge dépend de la machine.
- Capture (debug, clair, `PASTY_DATA_DIR` jetable, `PASTY_SEARCH=fac`) : en-tête « 3 résultats », lettres en semi-gras dans les lignes, « Fac » en semi-gras sur fond `key` dans l'aperçu, résumé lointain précédé de « … », barre d'aide complète. Les données de l'essai ont été supprimées.

## Essais manuels restants

L'orchestrateur a interdit toute frappe ou clic simulé (la machine est utilisée) : ces essais sont à faire à la main.
- Saisie réelle dans le champ (y compris accents morts et méthode de saisie), ⌫, ← →, ⌘A, ⌘V.
- ⌘3 colle le 3e Élément visible, avec et sans recherche ; en QWERTY et en AZERTY.
- ⌘⌫ supprime l'Élément sélectionné et son binaire, dans une liste défilée (la sélection reste visible).
- État « Aucun résultat », mode sombre, barre d'aide avec l'indice ⌥ d'un Élément sensible (largeur).
- Incident : pendant un essai vers 10 h 19, une frappe simulée « fac » est partie alors que le Panneau s'était déjà fermé ; elle a pu atteindre la fenêtre au premier plan (Microsoft Authenticator/Outlook). Aucun autre événement n'a été envoyé ensuite.

## Revue (fable) et corrections

Verdict de la première passe : « Prêt après corrections ».
- **Critique corrigé :** panique de tranche dans `tightest_subsequence` quand la dernière lettre d'une correspondance espacée fait plusieurs octets (`пт` dans `привет`, `5€`, `日本`, `cœ`, `€` après 4 096 octets) : borne exclusive `stop`, tests ajoutés.
- **Importants corrigés :** ⌘1…⌘9 en AZERTY (équivalents de touches) ; après ⌘⌫ la liste ne remonte plus en tête (défilement conservé).
- **Mineurs corrigés :** occurrence exacte comparée à l'espacée (un « amdp » ne fait plus baisser « mot de passe ») ; index sans table d'offsets (seul le surlignage la construit) ; pas de recherche pendant une composition ; requête bornée et champ rogné ; benchmark qui asserte aussi la requête entière.
- **Contre-revue (fable, commit 0e16af5) :** « Prêt à intégrer », corrections confirmées, aucune régression. Remarques mineures restantes : disposition lue au lancement seulement ; champ rogné sans défilement horizontal (curseur invisible au-delà d'environ 100 caractères) ; composition tronquée au plafond de 200 caractères qui n'émet rien (sans effet visible). Essai AZERTY réel toujours requis.
- **Mineurs différés :** retour arrière sans réutilisation des résultats (classement complet, dans le budget) ; édition par point de code (pas de ⌥←/⌥⌫ ni de clic pour placer le curseur) ; texte en NFD (accents combinants non ignorés) ; ⌘⌫ sans confirmation alors que macOS l'emploie pour effacer la ligne (décision produit) ; index reconstruit sur le thread principal si la première frappe précède sa construction ; `PASTY_SEARCH` actif en release ; liaisons d'équivalents figées à la disposition du lancement.

## Fusion de #7 (images et fichiers)
- origin/main (f0b935c) fusionné dans `issue-5` : schéma 5, `ItemKind`, aperçu agrandi.
- Espace : la liaison du Panneau laisse passer la frappe (`cx.propagate()`) dès que le champ contient du texte, pour y taper une espace ; champ vide, elle agrandit l'aperçu. L'indice `espace Agrandir` disparaît alors de la barre d'aide.
- Aperçu agrandi : le champ cède la place au libellé de l'Élément, le focus passe au Panneau puis revient au champ en réduisant (Espace, Échap, ou suppression du dernier résultat).
- Lignes d'image et de fichiers : libellé de #7 sans surlignage ; texte : résumé surligné. L'aperçu texte, agrandi ou non, garde les correspondances en semi-gras sur fond `key`.
- Essais manuels restants ajoutés : Espace avec et sans texte dans le champ, composition IME suivie d'Espace, aperçu agrandi puis retour au champ avec la requête intacte.
- Revue de la fusion (fable, ed87847) : « pas prête en l'état ». Corrigé : le Panneau ne suit son focus que pendant l'aperçu agrandi (un clic sur une ligne ôtait le focus au champ) ; un champ fait seulement d'espaces n'empêche plus d'agrandir ; l'image entière quittée est libérée aussi après une frappe ou ⌘⌫ ; test `blank_items_get_a_visible_label` de main restauré. Restent, mineurs : avec une méthode de saisie CJK active, Espace va à l'IME et n'agrandit pas depuis le champ ; les fichiers et images se trouvent aussi par leur chemin ou adresse, sans surlignage visible dans la ligne.
