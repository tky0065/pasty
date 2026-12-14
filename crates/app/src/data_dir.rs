//! Emplacement des données de pasty (ADR 0003).

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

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

/// Dossier des données de cette session.
fn current() -> Option<PathBuf> {
    data_dir(std::env::var_os(DATA_DIR_VAR), std::env::home_dir())
}

/// Chemin de la base de l'Historique pour cette session.
pub fn database_path() -> Option<PathBuf> {
    current().map(|dir| dir.join("pasty.sqlite"))
}

/// Fichier présent une fois l'Accueil du premier lancement refermé.
pub fn welcomed_marker() -> Option<PathBuf> {
    current().map(|dir| welcomed_marker_in(&dir))
}

fn welcomed_marker_in(dir: &Path) -> PathBuf {
    dir.join("welcomed")
}

/// Vrai si l'Accueil doit s'afficher : premier lancement pour ce dossier de données.
pub fn needs_welcome(marker: &Path) -> bool {
    !marker.exists()
}

/// Retient que l'Accueil a été vu, en créant le dossier des données si besoin.
pub fn mark_welcomed(marker: &Path) -> std::io::Result<()> {
    if let Some(parent) = marker.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(marker, b"")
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

    #[test]
    fn the_welcome_shows_until_it_has_been_seen() {
        let dir = tempfile::tempdir().unwrap();
        let marker = welcomed_marker_in(&dir.path().join("nouveau"));
        assert!(needs_welcome(&marker));
        mark_welcomed(&marker).unwrap();
        assert!(!needs_welcome(&marker));
    }
}
