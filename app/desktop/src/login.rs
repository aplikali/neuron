//! Registration is an explicit user action, never a side effect of startup.
use objc2_service_management::{SMAppService, SMAppServiceStatus};

pub fn option() -> Option<(&'static str, bool)> {
    if !objc2::available!(macos = 13.0) || !std::env::current_exe().ok()?.ends_with("Contents/MacOS/neuron") {
        return None;
    }
    // SAFETY: macOS 13+, on the main thread in the signed app bundle.
    let status = unsafe { SMAppService::mainAppService().status() };
    Some(if status == SMAppServiceStatus::RequiresApproval {
        ("Autoriser l’ouverture à la connexion…", false)
    } else {
        ("Ouvrir à la connexion", status == SMAppServiceStatus::Enabled)
    })
}

pub fn toggle() -> Result<(), String> {
    if option().is_none() {
        return Ok(());
    }
    // SAFETY: same availability and main-thread guarantees as option().
    unsafe {
        let app = SMAppService::mainAppService();
        match app.status() {
            SMAppServiceStatus::Enabled => return app.unregisterAndReturnError().map_err(|e| e.to_string()),
            SMAppServiceStatus::RequiresApproval => (),
            _ => app.registerAndReturnError().map_err(|e| e.to_string())?,
        }
        if app.status() == SMAppServiceStatus::RequiresApproval {
            SMAppService::openSystemSettingsLoginItems();
        }
    }
    Ok(())
}
