//! Lancement de pasty à l'ouverture de session (`SMAppService`, macOS 13+).

use anyhow::{Result, anyhow};
use smappservice_rs::{AppService, ServiceManagementError, ServiceStatus, ServiceType};

/// Vrai si pasty est inscrit pour se lancer à l'ouverture de session.
pub fn launch_at_login() -> bool {
    AppService::new(ServiceType::MainApp).status() == ServiceStatus::Enabled
}

/// Inscrit (`true`) ou retire (`false`) pasty des apps ouvertes à l'ouverture de session.
/// Échoue hors d'un bundle `.app` (par exemple avec `cargo run`).
pub fn set_launch_at_login(enabled: bool) -> Result<()> {
    let service = AppService::new(ServiceType::MainApp);
    // Rien à retirer : inutile de solliciter macOS (qui échoue d'ailleurs hors bundle).
    if !enabled && !is_registered(service.status()) {
        return Ok(());
    }
    let result = if enabled {
        service.register()
    } else {
        service.unregister()
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) if already_done(&error) => Ok(()),
        Err(error) => Err(anyhow!("{error} (pasty doit être lancé depuis pasty.app)")),
    }
}

/// Vrai si pasty figure parmi les apps ouvertes à l'ouverture de session, même en
/// attente d'approbation.
fn is_registered(status: ServiceStatus) -> bool {
    matches!(
        status,
        ServiceStatus::Enabled | ServiceStatus::RequiresApproval
    )
}

/// Vrai pour une erreur qui signifie que l'état voulu est déjà en place.
fn already_done(error: &ServiceManagementError) -> bool {
    matches!(
        error,
        ServiceManagementError::AlreadyRegistered | ServiceManagementError::JobNotFound
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_registered_app_needs_removing() {
        assert!(is_registered(ServiceStatus::Enabled));
        assert!(is_registered(ServiceStatus::RequiresApproval));
        assert!(!is_registered(ServiceStatus::NotRegistered));
        assert!(!is_registered(ServiceStatus::NotFound));
    }

    #[test]
    fn registering_twice_or_removing_an_absent_item_is_not_an_error() {
        assert!(already_done(&ServiceManagementError::AlreadyRegistered));
        assert!(already_done(&ServiceManagementError::JobNotFound));
        assert!(!already_done(&ServiceManagementError::LaunchDeniedByUser));
    }
}
