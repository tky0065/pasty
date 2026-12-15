//! Les Collections : des groupes nommés d'Éléments réutilisables, créés par
//! l'utilisateur. Un Élément appartient à au plus une Collection ; elle le met à l'abri
//! de la Rétention.

/// Identifiant d'une Collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CollectionId(pub i64);

/// Une Collection et son nom, tel que l'utilisateur l'a tapé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub id: CollectionId,
    pub name: String,
}

/// Longueur maximale d'un nom de Collection, en caractères.
pub const MAX_COLLECTION_NAME: usize = 60;

/// Le nom d'une Collection tel qu'il sera gardé : sur une ligne, sans espaces au
/// bord, au plus [`MAX_COLLECTION_NAME`] caractères. `None` s'il ne reste rien.
pub fn collection_name(typed: &str) -> Option<String> {
    let line: String = typed
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect();
    let name: String = line
        .split(' ')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_COLLECTION_NAME)
        .collect();
    let name = name.trim_end().to_owned();
    (!name.is_empty()).then_some(name)
}

/// Deux noms désignent la même Collection s'ils ne diffèrent que par la casse ou les
/// espaces.
pub fn same_collection_name(a: &str, b: &str) -> bool {
    match (collection_name(a), collection_name(b)) {
        (Some(a), Some(b)) => a.to_lowercase() == b.to_lowercase(),
        _ => false,
    }
}

/// La Collection qui porte le nom `name` (sans tenir compte de la casse), s'il y en a
/// une.
pub fn find_by_name<'a>(collections: &'a [Collection], name: &str) -> Option<&'a Collection> {
    collections
        .iter()
        .find(|collection| same_collection_name(&collection.name, name))
}

/// Les Collections dont le nom contient `typed` (sans tenir compte de la casse), dans
/// leur ordre ; toutes si `typed` est vide.
pub fn matching<'a>(collections: &'a [Collection], typed: &str) -> Vec<&'a Collection> {
    let Some(typed) = collection_name(typed).map(|typed| typed.to_lowercase()) else {
        return collections.iter().collect();
    };
    collections
        .iter()
        .filter(|collection| collection.name.to_lowercase().contains(&typed))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collection(id: i64, name: &str) -> Collection {
        Collection {
            id: CollectionId(id),
            name: name.into(),
        }
    }

    #[test]
    fn names_are_kept_on_one_trimmed_line() {
        assert_eq!(
            collection_name("  Signatures e-mail "),
            Some("Signatures e-mail".into())
        );
        assert_eq!(
            collection_name("Réponses\ntypes\t  client"),
            Some("Réponses types client".into())
        );
        assert_eq!(collection_name("a\u{7}b"), Some("ab".into()));
        assert_eq!(collection_name("   \n "), None);
        assert_eq!(collection_name(""), None);
    }

    #[test]
    fn long_names_are_cut() {
        let long = "é".repeat(100);
        let name = collection_name(&long).unwrap();
        assert_eq!(name.chars().count(), MAX_COLLECTION_NAME);
        // Une coupure juste après un espace ne laisse pas d'espace au bout.
        let spaced = format!("{} b", "a".repeat(MAX_COLLECTION_NAME - 1));
        assert!(!collection_name(&spaced).unwrap().ends_with(' '));
    }

    #[test]
    fn names_match_whatever_the_case() {
        let collections = [collection(1, "Signatures e-mail"), collection(2, "Été")];
        assert_eq!(
            find_by_name(&collections, " signatures  E-MAIL").map(|c| c.id),
            Some(CollectionId(1))
        );
        assert_eq!(
            find_by_name(&collections, "été").map(|c| c.id),
            Some(CollectionId(2))
        );
        assert!(find_by_name(&collections, "Signatures").is_none());
        assert!(find_by_name(&collections, "  ").is_none());
    }

    #[test]
    fn typing_narrows_the_collections() {
        let collections = [
            collection(1, "Signatures e-mail"),
            collection(2, "Adresses"),
            collection(3, "Mails clients"),
        ];
        let ids = |typed: &str| -> Vec<i64> {
            matching(&collections, typed)
                .iter()
                .map(|c| c.id.0)
                .collect()
        };
        assert_eq!(ids(""), vec![1, 2, 3]);
        assert_eq!(ids("  "), vec![1, 2, 3]);
        assert_eq!(ids("MAIL"), vec![1, 3]);
        assert_eq!(ids("adr"), vec![2]);
        assert!(ids("zzz").is_empty());
    }
}
