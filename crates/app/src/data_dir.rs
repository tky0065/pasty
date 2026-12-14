//! Emplacement des données de pasty (ADR 0003).

use std::{ffi::OsString, path::PathBuf};

/// Variable d'environnement qui remplace le dossier des données (essais, tests manuels).
pub const DATA_DIR_VAR: &str = "PASTY_DATA_DIR";

/// Dossier des données : `$PASTY_DATA_DIR` s'il est défini et non vide, sinon
/// `~/Library/Application Support/pasty`.
pub fn data_dir(env: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    match env {
        Some(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
        _ => home.map(|home| home.join("Library/Application Support/pasty")),
    }
}

/// Chemin de la base de l'Historique pour cette session.
pub fn database_path() -> Option<PathBuf> {
    data_dir(std::env::var_os(DATA_DIR_VAR), std::env::home_dir())
        .map(|dir| dir.join("pasty.sqlite"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_variable_wins() {
        assert_eq!(
            data_dir(Some("/tmp/essai".into()), Some("/Users/a".into())),
            Some(PathBuf::from("/tmp/essai"))
        );
    }

    #[test]
    fn otherwise_application_support_is_used() {
        let expected = PathBuf::from("/Users/a/Library/Application Support/pasty");
        assert_eq!(
            data_dir(None, Some("/Users/a".into())),
            Some(expected.clone())
        );
        assert_eq!(
            data_dir(Some("".into()), Some("/Users/a".into())),
            Some(expected)
        );
        assert_eq!(data_dir(None, None), None);
    }
}
