//! Install the extension offered by the connected Host.
use super::FolderFault as Fault;
use crate::Transport::{Failure, Result};
pub(super) use ArmillaryClient::EditorBridge::Editor;
/// Installs the extension the Host distributes in the editor that `program` starts.
pub(super) async fn Install(Server: &str, Program: &str) -> Result<()> {
    let Failed = |Error: String| Failure::New("Project.EditorInstall", Error);
    let Directory = tempfile::tempdir().map_err(Fault)?;
    let Package = crate::App::Update::FetchOffered(Server, "vscode")
        .await?
        .Fetch(Server, Directory.path())
        .await?;
    // The editor tells an extension by the ending of its name.
    let File = Directory.path().join("armillary.vsix");
    Package.persist(&File).map_err(Fault)?;
    let mut Command = if cfg!(windows) {
        let mut Command = tokio::process::Command::new("cmd");
        Command.args(["/C", Program]);
        Command
    } else {
        tokio::process::Command::new(Program)
    };
    let Said = Command
        .arg("--install-extension")
        .arg(&File)
        .output()
        .await
        .map_err(|Error| Failed(Error.to_string()))?;
    if !Said.status.success() {
        return Err(Failed(
            String::from_utf8_lossy(&Said.stderr).trim().to_owned(),
        ));
    }
    Ok(())
}
