# Pas de CI : contrôles locaux avant fusion

Projet solo, intégré en mode `branch`. Les contrôles qui conditionnent une fusion (`cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` sur le workspace) tournent localement dans le worktree de l'issue, avant que `gii` fusionne dans `main`. Aucune CI GitHub n'est prévue, ni maintenant ni plus tard, sauf décision contraire de l'utilisateur. Les issues UI ajoutent une checklist manuelle avec captures d'écran.
