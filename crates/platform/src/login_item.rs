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
    let result = if enabled {
        service.register()
    } else {
        service.unregister()
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) if already_done(&error) => Ok(()),
        Err(error) => Err(anyhow!("{error}")),
    }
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
    fn registering_twice_or_removing_an_absent_item_is_not_an_error() {
        assert!(already_done(&ServiceManagementError::AlreadyRegistered));
        assert!(already_done(&ServiceManagementError::JobNotFound));
        assert!(!already_done(&ServiceManagementError::LaunchDeniedByUser));
    }
}
