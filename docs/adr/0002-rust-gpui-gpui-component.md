# Rust + GPUI, avec gpui-component pour les primitives

pasty est une app macOS native écrite en Rust avec GPUI (le framework d'UI de Zed), pour une ouverture instantanée et une faible empreinte. Les briques de base (champ de saisie, liste virtualisée, défilement) viennent de `gpui-component` plutôt que d'être réécrites. Le style visuel reste le nôtre. Choisi plutôt que SwiftUI/AppKit (pas de Rust) et Tauri/Electron (poids, latence). Contrepartie : GPUI évolue vite et documente peu, donc les versions sont épinglées.
