//! The operator's editor: what is open and selected in it, and the problems it marks.
//!
//! The Armillary extension of an editor listens on this machine and leaves a file that says where.
fn Fault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("Project.Failed", Error.to_string())
}
use crate::{
    Profile::StateHome,
    Transport::{Failure, Result},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// The longest answer read from an editor.
const Answer: usize = 1 << 20;

#[derive(Clone, Deserialize)]
pub struct Editor {
    /// What the editor is called.
    pub Editor: String,
    Port: u16,
    Token: String,
    Folders: Vec<PathBuf>,
}
/// Two paths of one place. An editor may write a path in another form than the system does.
fn Real(Path: &Path) -> PathBuf {
    match Path.canonicalize() {
        Ok(Path) => Path,
        Err(_) => Path.to_owned(),
    }
}
impl Editor {
    /// The editors that hold this directory open, the one opened last first.
    pub async fn Around(Root: &Path) -> Result<Vec<Self>> {
        let Ok(Entries) = std::fs::read_dir(StateHome()?.join("editors")) else {
            return Ok(Vec::new());
        };
        let Root = Real(Root);
        let mut Found = Vec::new();
        for Entry in Entries.flatten() {
            let Ok(Text) = std::fs::read_to_string(Entry.path()) else {
                continue;
            };
            let Ok(Editor) = serde_json::from_str::<Self>(&Text) else {
                continue;
            };
            let Holds = Editor
                .Folders
                .iter()
                .map(|Folder| Real(Folder))
                .any(|Folder| Root.starts_with(&Folder) || Folder.starts_with(&Root));
            // An editor that ended abruptly leaves its file behind.
            if Holds && Editor.Request("GET", "/State", None).await.is_ok() {
                let Opened = Entry.metadata().and_then(|About| About.modified()).ok();
                Found.push((Opened, Editor));
            }
        }
        Found.sort_by_key(|(Opened, _)| std::cmp::Reverse(*Opened));
        Ok(Found.into_iter().map(|(_, Editor)| Editor).collect())
    }
    async fn Request(&self, Method: &str, Path: &str, Body: Option<Value>) -> Result<Value> {
        let Client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(Fault)?;
        let Address = format!("http://127.0.0.1:{}{Path}", self.Port);
        let mut Request = match Method {
            "POST" => Client.post(Address),
            _ => Client.get(Address),
        }
        .bearer_auth(&self.Token);
        if let Some(Body) = Body {
            Request = Request.json(&Body);
        }
        let Response = Request.send().await.map_err(Fault)?;
        let mut Response = Response.error_for_status().map_err(Fault)?;
        let mut Bytes = Vec::new();
        while let Some(Chunk) = Response.chunk().await.map_err(Fault)? {
            Bytes.extend_from_slice(&Chunk);
            if Bytes.len() > Answer {
                return Err(Fault("The editor's answer exceeds 1 MiB"));
            }
        }
        serde_json::from_slice(&Bytes).map_err(Fault)
    }
    /// The problems the editor marks, in one file or in all that are open.
    pub async fn Diagnostics(&self, File: Option<&Path>) -> Result<Value> {
        self.Request(
            "POST",
            "/Diagnostics",
            Some(json!({"File":File.map(|File| File.display().to_string())})),
        )
        .await
    }
    /// Shows a file in the editor.
    pub async fn Open(&self, File: &Path, Line: Option<u64>) -> Result<Value> {
        self.Request(
            "POST",
            "/Open",
            Some(json!({"File":File.display().to_string(),"Line":Line})),
        )
        .await
    }
}
/// The problems the editor marks in a folder of this computer, as a Session there reads them.
pub async fn Diagnostics(Root: &Path, Arguments: &Value) -> Result<Value> {
    let Editors = Editor::Around(Root).await?;
    let Editor = Editors
        .first()
        .ok_or_else(|| Fault("No editor holds this folder open"))?;
    let File = Arguments["Path"].as_str().map(|Path| Root.join(Path));
    Editor.Diagnostics(File.as_deref()).await
}
