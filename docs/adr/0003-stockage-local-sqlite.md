# Historique stocké localement en SQLite, sans synchronisation

L'Historique vit dans une base SQLite sous `~/Library/Application Support/pasty`, avec les Représentations binaires volumineuses (images) dans un dossier à côté. Il n'y a ni compte, ni serveur, ni synchronisation : la confidentialité est une promesse du produit. Une synchronisation future demanderait un ADR qui remplace celui-ci.
