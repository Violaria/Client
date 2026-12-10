use ArmillaryProtocol::CompactionWindowOverride;
use std::sync::OnceLock;
static Window: OnceLock<Option<CompactionWindowOverride>> = OnceLock::new();
/// The window for every Run and input this process submits; set once at start.
pub fn SetPin(pin: Option<CompactionWindowOverride>) {
    let _ = Window.set(pin);
}
pub fn Pin() -> Option<CompactionWindowOverride> {
    Window.get().cloned().flatten()
}
