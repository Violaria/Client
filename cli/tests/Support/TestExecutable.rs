use std::path::PathBuf;

/// Cargo supplies the native build path. A packaged cross-target run supplies its local copy.
pub fn Cli() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_armillary")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_armillary")))
}
