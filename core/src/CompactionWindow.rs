use ArmillaryProtocol::CompactionWindowOverride;
use std::sync::OnceLock;
static Window: OnceLock<Option<CompactionWindowOverride>> = OnceLock::new();
/// The window for every Run and input this process submits; set once at start.
pub fn SetPin(Pin: Option<CompactionWindowOverride>) {
    let _ = Window.set(Pin);
}
pub fn Pin() -> Option<CompactionWindowOverride> {
    Window.get().cloned().flatten()
}
