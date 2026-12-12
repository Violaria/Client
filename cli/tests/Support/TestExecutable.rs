use std::path::PathBuf;

/// Cargo supplies the native build path. A packaged cross-target run supplies its local copy.
pub fn Cli() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_armillary")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_armillary")))
}

/// The CLI with a state directory of its own, so that a test never connects
/// this device to a Host under the identity of its operator.
pub fn Command() -> std::process::Command {
    let State = std::env::temp_dir().join(format!("armillary-test-state-{}", std::process::id()));
    let mut Command = std::process::Command::new(Cli());
    Command
        .env("XDG_STATE_HOME", &State)
        .env("LOCALAPPDATA", &State);
    Command
}
