---
version: 1
slug: "crates-app-src-panel-rs"
primary_target: "crates/app/src/panel.rs"
related_targets: []
---

# Panneau — surface brief

Scope: the Panneau (floating window, ⌘⇧V). Mode: Operate. Native macOS app (GPUI), HIG conventions, light and dark following the system. Audience: general public who copy and paste all day; they open the Panneau mid-task, pick, close.

Job: find an Élément copied earlier in a glance and keystrokes. List of the Historique on the left grouped by day (Aujourd'hui, Hier, date), App source icon per row, ↑/↓ selection, preview on the right (content, App source, date, size, Utilisations). Top strip reserved for the search field and Filtres (issue #5/#9); bottom strip is the shortcut help bar.

Assumptions (unattended run, no decision page): direction chosen without a user round; the assigned direction is built as-is, challengers weighed in-thread.

## Direction contract

THESIS: The Panneau is a ruled notebook page where the line you are about to use is marked with a highlighter swipe. It refuses the category default: grey list, blue system selection, cards.

OWN-WORLD: Cool blue-grey paper ground (light) / blue graphite (dark), a second slightly deeper paper layer for the list, hairline 1px rules between regions, system UI font only. One committed mark colour: highlighter yellow in both appearances (slightly softened in dark), reserved for the current selection — the thing ⏎ will act on. App icons are the only other colour.

STORY: The visitor sees today's copies first, recognises the line by its app icon and first words, moves the highlighter with ↑/↓, and reads the full content and its facts on the right before acting.

FIRST VIEWPORT: 720×460. Top strip 44pt (reserved for search). Left list 300pt: day headers as notebook margin dates (11pt semibold, secondary ink), each day after the first opened by a 1px rule, rows 32pt with 16pt app icon (monogram chip when the app has no icon), one-line text, the selected row under a full-width marker band. Right preview: content in 13pt with generous margins, facts below a hairline as label/value pairs. Bottom help bar 28pt.

FORM: Highlighter on a ruled notebook (position 4 of 7 on the ordered list: cloakroom ticket, card-catalog drawer, pocket diary day tabs, highlighter on ruled notebook, letterpress date stamp, contact sheet grease pencil, kitchen ticket rail). seed:4fecf130f67f58ee
Raises: (warm consumer app, competitive) the one bright colour is only ever on what can be acted on; (timetable rack, declined) rank by weight and ink, two sizes only in the list; (centre-rail, declined) every rule is a 1px hairline; (Crouwel grid, declined) everything on a 4pt grid; (boarding pass/gate board, competitive) a re-copied Élément moves to the top keeping its identity, facts as labelled segments with tabular figures; (variable font specimen, declined) the preview gives the content room.

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
