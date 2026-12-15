use ArmillaryProtocol::CompactionWindowOverride;
use std::sync::OnceLock;
static Window: OnceLock<Option<CompactionWindowOverride>> = OnceLock::new();
/// The window for every Run and input this process submits; set once at start.
pub fn SetPin(Pin: Option<CompactionWindowOverride>) {
    Window.get_or_init(|| Pin);
}
pub fn Pin() -> Option<CompactionWindowOverride> {
    Window.get().cloned().flatten()
}
