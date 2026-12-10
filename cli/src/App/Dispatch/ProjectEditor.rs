//! Install the extension offered by the connected Host.
use super::folderFault as fault;
use crate::Transport::{Failure, Result};
pub(super) use ArmillaryClient::EditorBridge::Editor;
/// Installs the extension the Host distributes in the editor that `program` starts.
pub(super) async fn install(server: &str, program: &str) -> Result<()> {
    let failed = |error: String| Failure::new("project.editorInstall", error);
    let directory = tempfile::tempdir().map_err(fault)?;
    let package = crate::App::Update::offered(server, "vscode")
        .await?
        .fetch(server, directory.path())
        .await?;
    // The editor tells an extension by the ending of its name.
    let file = directory.path().join("armillary.vsix");
    package.persist(&file).map_err(fault)?;
    let mut command = if cfg!(windows) {
        let mut command = tokio::process::Command::new("cmd");
        command.args(["/C", program]);
        command
    } else {
        tokio::process::Command::new(program)
    };
    let said = command
        .arg("--install-extension")
        .arg(&file)
        .output()
        .await
        .map_err(|error| failed(error.to_string()))?;
    if !said.status.success() {
        return Err(failed(
            String::from_utf8_lossy(&said.stderr).trim().to_owned(),
        ));
    }
    Ok(())
}
