//! The name, the tags and the worktree of an existing Session.
use crate::{
    ports::{ClientApiCommand, ClientPort, Command, SessionCommand},
    transport::{Failure, Result},
    wire::decode,
};
use armillaryProtocol::{
    ModelCallRequest, ModelCallStatus, SessionHistoryPage, SessionLabels, SessionMove, SessionView,
    SessionWorktreeRequest,
};
use serde_json::{Value, json};

/// What the model that names a Session is told.
const NAMING: &str = "Name the conversation below in its own language, in at most eight words or twenty characters. Answer with the name alone: no quotation marks, no full stop.";
/// Characters of a name taken from the first message.
const EXCERPT: usize = 64;

async fn snapshot(client: &ClientPort, session: &str) -> Result<(SessionView, Value)> {
    let mut snapshot = client
        .request(Command::Session(SessionCommand::Snapshot(session.into())))
        .await?;
    Ok((
        decode(&snapshot["session"])?,
        snapshot["configSnapshot"].take(),
    ))
}
async fn label(client: &ClientPort, session: String, labels: SessionLabels) -> Result<Value> {
    let view = client
        .request(Command::Session(SessionCommand::Label { session, labels }))
        .await?;
    decode::<SessionView>(&view)?;
    Ok(view)
}
fn trimmed(text: &str, most: usize) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(most)
        .collect()
}
/// Names a Session. Without a name its model proposes one, and failing that
/// the start of the latest message of the person is the name.
pub async fn rename(client: &ClientPort, session: String, name: Option<String>) -> Result<Value> {
    let (view, config) = snapshot(client, &session).await?;
    let name = match name {
        Some(name) => trimmed(&name, 200),
        None => propose(client, &view, &config).await?,
    };
    label(
        client,
        session,
        SessionLabels {
            name: Some(name),
            tags: view.tags.unwrap_or_default(),
        },
    )
    .await
}
/// Adds the tags the Session lacks and removes those it has; without any,
/// removes all.
pub async fn tag(client: &ClientPort, session: String, tags: Vec<String>) -> Result<Value> {
    let (view, _) = snapshot(client, &session).await?;
    let mut held = view.tags.unwrap_or_default();
    if tags.is_empty() {
        held.clear();
    }
    for tag in tags {
        match held.iter().position(|other| *other == tag) {
            Some(index) => drop(held.remove(index)),
            None => held.push(tag),
        }
    }
    label(
        client,
        session,
        SessionLabels {
            name: view.name,
            tags: held,
        },
    )
    .await
}
/// Moves a Session to a worktree, or without one back to its workspace.
pub async fn relocate(
    client: &ClientPort,
    session: String,
    worktree: Option<String>,
) -> Result<Value> {
    let view = client
        .request(Command::Session(SessionCommand::Move {
            session,
            request: SessionMove {
                worktree: worktree.map(|name| SessionWorktreeRequest { name: Some(name) }),
            },
        }))
        .await?;
    decode::<SessionView>(&view)?;
    Ok(view)
}
async fn propose(client: &ClientPort, view: &SessionView, config: &Value) -> Result<String> {
    let page: SessionHistoryPage = decode(
        &client
            .request(Command::Session(SessionCommand::History {
                session: view.id.clone(),
                before: None,
                text: None,
            }))
            .await?,
    )?;
    // The page holds the latest messages, the newest first.
    let spoken: Vec<String> = page
        .items
        .iter()
        .rev()
        .filter(|item| ["user", "assistant"].contains(&item.role.as_str()))
        .filter_map(|item| Some(format!("{}: {}", item.role, trimmed(&item.preview, 400))))
        .collect();
    let first = page
        .items
        .iter()
        .rfind(|item| item.role == "user")
        .map(|item| trimmed(&item.preview, EXCERPT))
        .filter(|text| !text.is_empty())
        .ok_or_else(|| Failure::new("argument.session", "The session has no message to name"))?;
    let model = view
        .model
        .as_ref()
        .map(|model| model.id.as_str())
        .or_else(|| config["recipe"]["modelRoute"]["id"].as_str());
    let proposed = match model {
        Some(model) => ask(client, model, spoken.join("\n")).await.ok(),
        None => None,
    };
    Ok(proposed.filter(|name| !name.is_empty()).unwrap_or(first))
}
async fn ask(client: &ClientPort, model: &str, conversation: String) -> Result<String> {
    let request: ModelCallRequest = decode(&json!({
        "system": NAMING,
        "messages": [{"role":"user","blocks":[{"kind":"text","text":conversation}]}],
    }))?;
    let call = client
        .request(Command::ClientApi(Box::new(ClientApiCommand::CreateCall {
            model: model.into(),
            key: uuid::Uuid::new_v4().to_string(),
            request: Box::new(request),
        })))
        .await?;
    let mut events = client
        .callEvents(crate::wire::text(&call, "id")?, 0)
        .await?;
    while let Some(event) = events.next().await? {
        let Some(call) = event.call.filter(|call| {
            !matches!(
                call.status,
                ModelCallStatus::Queued | ModelCallStatus::Running
            )
        }) else {
            continue;
        };
        let said: String = call
            .output
            .iter()
            .flat_map(|output| &output.blocks)
            .filter(|block| block.kind == "text")
            .filter_map(|block| block.text.as_deref())
            .collect();
        let quotes = ['"', '\'', '“', '”', '「', '」', '《', '》', '。', '.'];
        return Ok(trimmed(said.trim().trim_matches(quotes), EXCERPT));
    }
    Err(Failure::new("connection.stream", "The model call ended"))
}
