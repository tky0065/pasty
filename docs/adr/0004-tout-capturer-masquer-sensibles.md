# Tout capturer, y compris les Éléments sensibles, mais les masquer

Maccy, Paste et Raycast ignorent par défaut les contenus que macOS marque comme confidentiels (convention `org.nspasteboard.ConcealedType`/`TransientType`). pasty les capture quand même : l'Historique est sur la machine de l'utilisateur, qui peut tout supprimer, et un mot de passe perdu du presse-papiers est une frustration réelle. Pour qu'un partage d'écran ne révèle rien, ces Éléments sensibles sont masqués (•••) dans le Panneau tant qu'on ne les survole pas, et supprimés par la Rétention au bout de 24 h, sauf s'ils sont épinglés.

## Considered Options

- Les exclure, comme les concurrents : plus sûr, mais contraire au choix de l'utilisateur.
- Les capturer sans traitement : un mot de passe devient lisible au premier partage d'écran.
