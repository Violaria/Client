//! The operator's editor: what is open and selected in it, and the problems it marks.
//!
//! The Armillary extension of an editor listens on this machine and leaves a file that says where.
use super::project::fault;
use crate::{app::state::stateHome, transport::Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// The longest answer read from an editor.
const ANSWER: usize = 1 << 20;
/// Characters of a selection the model reads.
const SELECTED: usize = 16 * 1024;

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
    /// What the operator looks at, as the model reads it.
    pub(super) async fn context(&self) -> Result<Option<String>> {
        let state = self.request("GET", "/state", None).await?;
        let Some(file) = state["file"].as_str() else {
            return Ok(None);
        };
        let mut text = format!("The operator's editor shows {file}.");
        let selected = &state["selection"];
        if let Some(words) = selected["text"].as_str().filter(|words| !words.is_empty()) {
            let words: String = words.chars().take(SELECTED).collect();
            text.push_str(&format!(
                " Lines {} to {} are selected:\n{words}",
                selected["start"], selected["end"]
            ));
        }
        Ok(Some(text))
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
pub(super) fn definition() -> armillaryProtocol::ModelCallTool {
    armillaryProtocol::ModelCallTool {
        name: "EditorDiagnostics".into(),
        description: "Read the errors and warnings the operator's editor marks, in one project file or in every open one.".into(),
        inputSchema: json!({"type":"object","properties":{"path":{"type":"string"}},"additionalProperties":false}),
    }
}
