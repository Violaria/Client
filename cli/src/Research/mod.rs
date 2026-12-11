//! Research controls shared by the CLI and terminal. All effects use ClientPort.
mod Commands;
mod Display;
mod Mutations;
use crate::{
    Ports::{ClientPort, Command, HostCommand, SessionCommand},
    Transport::{Failure, Result, ValidateSnapshot},
};
use ArmillaryProtocol::ValidateDocument;
pub use Commands::{Action, Cli, Parse, TerminalAction};
pub use Display::{Format, Progress};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum ViewKind {
    Providers,
    Session,
    Evidence,
    Configuration,
    Collection,
    Pending,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct View {
    pub Kind: ViewKind,
    pub Value: Value,
}
fn Checked(Schema: &str, Value: &Value) -> Result<()> {
    ValidateDocument(Schema, Value).map_err(|Error| Failure::New("Protocol.Invalid", Error))
}
pub fn Evidence(Bytes: &[u8], Session: &str) -> Result<Value> {
    if Bytes.len() as u64 > ArmillaryProtocol::LimitArtifactBytes {
        return Err(Failure::New(
            "Artifact.Limit",
            "Evidence exceeds inspection limit",
        ));
    }
    let Value: Value = serde_json::from_slice(Bytes)
        .map_err(|Error| Failure::New("Research.EvidenceInvalid", Error.to_string()))?;
    Checked(
        if Value.get("OriginalUrl").is_some() {
            "ResearchPageEvidence"
        } else {
            "ResearchSearchEvidence"
        },
        &Value,
    )?;
    if Value["SessionId"] != Session {
        return Err(Failure::New(
            "Research.EvidenceInvalid",
            "Evidence belongs to another Session",
        ));
    }
    for Key in ["Raw", "TextArtifact", "Native"] {
        if let Some(Reference) = Value.get(Key)
            && Reference["Owner"] != serde_json::json!({"Kind": "Session", "Id": Session})
        {
            return Err(Failure::New(
                "Research.EvidenceInvalid",
                "Evidence references another Session",
            ));
        }
    }
    Ok(Value)
}
pub async fn Execute(Client: &ClientPort, Action: Action, Scope: &str) -> Result<View> {
    ExecuteIn(
        Client,
        Action,
        Scope,
        &crate::App::Submission::StateDirectory()?.join("research"),
    )
    .await
}
pub async fn ExecuteIn(
    Client: &ClientPort,
    Action: Action,
    Scope: &str,
    Directory: &Path,
) -> Result<View> {
    let (Kind, Value) = match Action {
        Action::Providers => (
            ViewKind::Providers,
            Client
                .Request(Command::Host(HostCommand::ResearchCapabilities))
                .await?,
        ),
        Action::Session(Session) => {
            let Value = Client
                .Request(Command::Session(SessionCommand::Snapshot(Session.clone())))
                .await?;
            ValidateSnapshot(&Value, &Session)?;
            let Snapshot = &Value["ConfigSnapshot"];
            if let Some(Research) = Snapshot.get("Research") {
                Checked("ResearchSnapshot", Research)?;
            }
            (
                ViewKind::Session,
                json!({"SessionId":Session,"Recipe":Value["Session"]["Recipe"],"Binding":Snapshot["Recipe"]["Research"],"Resolved":Snapshot["Research"]}),
            )
        }
        Action::Inspect { Session, Id } => (
            ViewKind::Evidence,
            Evidence(&Client.Artifact(&Session, &Id).await?, &Session)?,
        ),
        Action::CollectRequest(File) => (
            ViewKind::Collection,
            Mutations::CollectRequest(Client, &File).await?,
        ),
        Action::RetryPublish => (
            ViewKind::Configuration,
            crate::App::Configuration::PublishIn(Client, Scope, Directory, None).await?,
        ),
        Action::PublishConfig { Kind, File } => (
            ViewKind::Configuration,
            crate::App::Configuration::PublishIn(Client, Scope, Directory, Some((&Kind, &File)))
                .await?,
        ),
        Action::ReadConfig { Kind, Id, Revision } => (
            ViewKind::Configuration,
            crate::App::Configuration::Get(Client, &Kind, &Id, Revision).await?,
        ),
        Action::PendingPublish => (
            ViewKind::Pending,
            crate::App::Configuration::PendingIn(Scope, Directory)?,
        ),
        Action::Collect {
            Session,
            Evidence,
            Archive,
            Revision,
        } => {
            return Mutations::Collect(
                Client,
                Scope,
                Directory,
                &Session,
                Some(Mutations::Collection {
                    EvidenceArtifactId: Evidence,
                    Archive: ArmillaryProtocol::VersionRef {
                        Id: Archive,
                        Revision,
                    },
                }),
            )
            .await;
        }
        Action::Retry(Session) => {
            return Mutations::Collect(Client, Scope, Directory, &Session, None).await;
        }
        Action::Pending(Session) => (
            ViewKind::Pending,
            Mutations::PendingCollection(Scope, Directory, &Session)?,
        ),
    };
    Ok(View { Kind, Value })
}
