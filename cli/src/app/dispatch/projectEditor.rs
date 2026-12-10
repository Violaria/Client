//! The operator's editor: what is open and selected in it, and the problems it marks.
//!
//! The Armillary extension of an editor listens on this machine and leaves a file that says where.
use super::folderFault as fault;
use crate::{
    app::state::stateHome,
    transport::{Failure, Result},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// The longest answer read from an editor.
const ANSWER: usize = 1 << 20;

#[derive(Clone, Deserialize)]
pub(super) struct Editor {
    /// What the editor is called.
    pub(super) editor: String,
    port: u16,
    token: String,
    folders: Vec<PathBuf>,
}
/// Two paths of one place. An editor may write a path in another form than the system does.
fn real(path: &Path) -> PathBuf {
    match path.canonicalize() {
        Ok(path) => path,
        Err(_) => path.to_owned(),
    }
}
/// Installs the extension the Host distributes in the editor that `program` starts.
pub(super) async fn install(server: &str, program: &str) -> Result<()> {
    let failed = |error: String| Failure::new("project.editorInstall", error);
    let directory = tempfile::tempdir().map_err(fault)?;
    let package = crate::app::update::offered(server, "vscode")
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
impl Editor {
    /// The editors that hold this directory open, the one opened last first.
    pub(super) async fn around(root: &Path) -> Result<Vec<Self>> {
        let Ok(entries) = std::fs::read_dir(stateHome()?.join("editors")) else {
            return Ok(Vec::new());
        };
        let root = real(root);
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let Ok(text) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let Ok(editor) = serde_json::from_str::<Self>(&text) else {
                continue;
            };
            let holds = editor
                .folders
                .iter()
                .map(|folder| real(folder))
                .any(|folder| root.starts_with(&folder) || folder.starts_with(&root));
            // An editor that ended abruptly leaves its file behind.
            if holds && editor.request("GET", "/state", None).await.is_ok() {
                let opened = entry.metadata().and_then(|about| about.modified()).ok();
                found.push((opened, editor));
            }
        }
        found.sort_by_key(|(opened, _)| std::cmp::Reverse(*opened));
        Ok(found.into_iter().map(|(_, editor)| editor).collect())
    }
    async fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(fault)?;
        let address = format!("http://127.0.0.1:{}{path}", self.port);
        let mut request = match method {
            "POST" => client.post(address),
            _ => client.get(address),
        }
        .bearer_auth(&self.token);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.map_err(fault)?;
        let mut response = response.error_for_status().map_err(fault)?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(fault)? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > ANSWER {
                return Err(fault("The editor's answer exceeds 1 MiB"));
            }
        }
        serde_json::from_slice(&bytes).map_err(fault)
    }
    /// The problems the editor marks, in one file or in all that are open.
    pub(super) async fn diagnostics(&self, file: Option<&Path>) -> Result<Value> {
        self.request(
            "POST",
            "/diagnostics",
            Some(json!({"file":file.map(|file| file.display().to_string())})),
        )
        .await
    }
    /// Shows a file in the editor.
    pub(super) async fn open(&self, file: &Path, line: Option<u64>) -> Result<Value> {
        self.request(
            "POST",
            "/open",
            Some(json!({"file":file.display().to_string(),"line":line})),
        )
        .await
    }
}
/// The problems the editor marks in a folder of this computer, as a Session there reads them.
pub(crate) async fn diagnostics(root: &Path, arguments: &Value) -> Result<Value> {
    let editors = Editor::around(root).await?;
    let editor = editors
        .first()
        .ok_or_else(|| fault("No editor holds this folder open"))?;
    let file = arguments["path"].as_str().map(|path| root.join(path));
    editor.diagnostics(file.as_deref()).await
}
