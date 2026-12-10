//! Research controls shared by the CLI and terminal. All effects use ClientPort.
mod Commands;
mod Display;
mod Mutations;
use crate::{
    Ports::{ClientPort, Command, HostCommand, SessionCommand},
    Transport::{Failure, Result, validateSnapshot},
};
use ArmillaryProtocol::ValidateDocument;
pub use Commands::{Action, cli, parse, terminalAction};
pub use Display::{format, progress};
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
    pub kind: ViewKind,
    pub value: Value,
}
fn checked(schema: &str, value: &Value) -> Result<()> {
    ValidateDocument(schema, value).map_err(|error| Failure::new("protocol.invalid", error))
}
pub fn evidence(bytes: &[u8], session: &str) -> Result<Value> {
    if bytes.len() as u64 > ArmillaryProtocol::LimitArtifactBytes {
        return Err(Failure::new(
            "artifact.limit",
            "Evidence exceeds inspection limit",
        ));
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| Failure::new("research.evidenceInvalid", error.to_string()))?;
    checked(
        if value.get("originalUrl").is_some() {
            "ResearchPageEvidence"
        } else {
            "ResearchSearchEvidence"
        },
        &value,
    )?;
    if value["sessionId"] != session {
        return Err(Failure::new(
            "research.evidenceInvalid",
            "Evidence belongs to another Session",
        ));
    }
    for key in ["raw", "textArtifact", "native"] {
        if let Some(reference) = value.get(key)
            && reference["owner"] != serde_json::json!({"kind": "session", "id": session})
        {
            return Err(Failure::new(
                "research.evidenceInvalid",
                "Evidence references another Session",
            ));
        }
    }
    Ok(value)
}
pub async fn execute(client: &ClientPort, action: Action, scope: &str) -> Result<View> {
    executeIn(
        client,
        action,
        scope,
        &crate::App::Submission::stateDirectory()?.join("research"),
    )
    .await
}
pub async fn executeIn(
    client: &ClientPort,
    action: Action,
    scope: &str,
    directory: &Path,
) -> Result<View> {
    let (kind, value) = match action {
        Action::Providers => (
            ViewKind::Providers,
            client
                .request(Command::Host(HostCommand::ResearchCapabilities))
                .await?,
        ),
        Action::Session(session) => {
            let value = client
                .request(Command::Session(SessionCommand::Snapshot(session.clone())))
                .await?;
            validateSnapshot(&value, &session)?;
            let snapshot = &value["configSnapshot"];
            if let Some(research) = snapshot.get("research") {
                checked("ResearchSnapshot", research)?;
            }
            (
                ViewKind::Session,
                json!({"sessionId":session,"recipe":value["session"]["recipe"],"binding":snapshot["recipe"]["research"],"resolved":snapshot["research"]}),
            )
        }
        Action::Inspect { session, id } => (
            ViewKind::Evidence,
            evidence(&client.artifact(&session, &id).await?, &session)?,
        ),
        Action::CollectRequest(file) => (
            ViewKind::Collection,
            Mutations::collectRequest(client, &file).await?,
        ),
        Action::RetryPublish => (
            ViewKind::Configuration,
            crate::App::Configuration::publishIn(client, scope, directory, None).await?,
        ),
        Action::PublishConfig { kind, file } => (
            ViewKind::Configuration,
            crate::App::Configuration::publishIn(client, scope, directory, Some((&kind, &file)))
                .await?,
        ),
        Action::ReadConfig { kind, id, revision } => (
            ViewKind::Configuration,
            crate::App::Configuration::get(client, &kind, &id, revision).await?,
        ),
        Action::PendingPublish => (
            ViewKind::Pending,
            crate::App::Configuration::pendingIn(scope, directory)?,
        ),
        Action::Collect {
            session,
            evidence,
            archive,
            revision,
        } => {
            return Mutations::collect(
                client,
                scope,
                directory,
                &session,
                Some(Mutations::Collection {
                    evidenceArtifactId: evidence,
                    archive: ArmillaryProtocol::VersionRef {
                        id: archive,
                        revision,
                    },
                }),
            )
            .await;
        }
        Action::Retry(session) => {
            return Mutations::collect(client, scope, directory, &session, None).await;
        }
        Action::Pending(session) => (
            ViewKind::Pending,
            Mutations::pendingCollection(scope, directory, &session)?,
        ),
    };
    Ok(View { kind, value })
}
