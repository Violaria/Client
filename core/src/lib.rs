//! Shared client transport, protocol operations and durable user profile.
#[cfg(unix)]
pub mod Browser;
pub mod ClientSettings;
pub mod CompactionWindow;
pub mod Device;
pub mod DeviceEndpoint;
mod Interaction;
pub mod Phones;
pub mod Screens;
pub use Platform::DeviceCapabilities;
pub use Platform::DeviceShells;
pub mod DeviceTransfers;
pub mod Platform;
pub use Platform::Durable;
pub mod EditorBridge;
pub mod Languages;
pub mod Observation;
pub mod Ports;
pub mod PresentedApproval;
pub use Platform::Profile;
pub mod Project;
pub mod PromptLanguages;
pub mod Registry;
pub mod ResponseIdentity;
pub mod SessionProjection;
pub mod SkillInput;
pub mod Submission;
pub mod Transport;
pub mod Wire;

/// The embedding application owns the user-visible diagnostic stream.
static Diagnostics: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

pub fn InstallDiagnostics(Report: fn(&str)) {
    Diagnostics.get_or_init(|| Report);
}

fn Diagnostic(Message: std::fmt::Arguments<'_>) {
    if let Some(Report) = Diagnostics.get() {
        Report(&Message.to_string());
    }
}

/// Device handles remain usable after a worker panic. The operation still
/// has to check its generation and receipt under the lock.
#[track_caller]
fn DeviceStateLock<T>(State: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    let Site = std::panic::Location::caller();
    State.lock().unwrap_or_else(|Poisoned| {
        crate::Diagnostic(format_args!("Device worker lock poisoned at {Site}"));
        Poisoned.into_inner()
    })
}
