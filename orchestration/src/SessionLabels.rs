//! The name, the tags and the worktree of an existing Session.
use ArmillaryClientCore::{
    Ports::{ClientApiCommand, ClientPort, Command, SessionCommand},
    Transport::{Failure, Result},
    Wire::Decode,
};
use ArmillaryProtocol::{
    ModelCallRequest, ModelCallStatus, SessionHistoryPage, SessionLabels, SessionMove, SessionView,
    SessionWorktreeRequest,
};
use serde_json::{Value, json};

/// What the model that names a Session is told.
const Naming: &str = "Name the conversation below in its own language, in at most eight words or twenty characters. Answer with the name alone: no quotation marks, no full stop.";
/// Characters of a name taken from the first message.
const Excerpt: usize = 64;

async fn Snapshot(Client: &ClientPort, Session: &str) -> Result<(SessionView, Value)> {
    let mut Snapshot = Client
        .Request(Command::Session(SessionCommand::Snapshot(Session.into())))
        .await?;
    Ok((
        Decode(&Snapshot["Session"])?,
        Snapshot["ConfigSnapshot"].take(),
    ))
}
async fn Label(Client: &ClientPort, Session: String, Labels: SessionLabels) -> Result<Value> {
    let View = Client
        .Request(Command::Session(SessionCommand::Label { Session, Labels }))
        .await?;
    Decode::<SessionView>(&View)?;
    Ok(View)
}
fn Trimmed(Text: &str, Most: usize) -> String {
    Text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(Most)
        .collect()
}
/// Names a Session. Without a name its model proposes one, and failing that
/// the start of the latest message of the person is the name.
pub async fn Rename(Client: &ClientPort, Session: String, Name: Option<String>) -> Result<Value> {
    let (View, Config) = Snapshot(Client, &Session).await?;
    let Name = match Name {
        Some(Name) => Trimmed(&Name, 200),
        None => Propose(Client, &View, &Config).await?,
    };
    Label(
        Client,
        Session,
        SessionLabels {
            Name: Some(Name),
            Tags: match View.Tags {
                Some(Explicit) => Explicit,
                // An untagged session starts with an empty tag list.
                None => Default::default(),
            },
        },
    )
    .await
}
/// Adds the tags the Session lacks and removes those it has; without any,
/// removes all.
pub async fn Tag(Client: &ClientPort, Session: String, Tags: Vec<String>) -> Result<Value> {
    let (View, _) = Snapshot(Client, &Session).await?;
    let mut Held = match View.Tags {
        Some(Explicit) => Explicit,
        // An untagged session starts with an empty tag list.
        None => Default::default(),
    };
    if Tags.is_empty() {
        Held.clear();
    }
    for Tag in Tags {
        match Held.iter().position(|Other| *Other == Tag) {
            Some(Index) => drop(Held.remove(Index)),
            None => Held.push(Tag),
        }
    }
    Label(
        Client,
        Session,
        SessionLabels {
            Name: View.Name,
            Tags: Held,
        },
    )
    .await
}
/// Moves a Session to a worktree, or without one back to its workspace.
pub async fn Relocate(
    Client: &ClientPort,
    Session: String,
    Worktree: Option<String>,
) -> Result<Value> {
    let View = Client
        .Request(Command::Session(SessionCommand::Move {
            Session,
            Request: SessionMove {
                Worktree: Worktree.map(|Name| SessionWorktreeRequest { Name: Some(Name) }),
            },
        }))
        .await?;
    Decode::<SessionView>(&View)?;
    Ok(View)
}
async fn Propose(Client: &ClientPort, View: &SessionView, Config: &Value) -> Result<String> {
    let Page: SessionHistoryPage = Decode(
        &Client
            .Request(Command::Session(SessionCommand::History {
                Session: View.Id.clone(),
                Before: None,
                Text: None,
            }))
            .await?,
    )?;
    // The page holds the latest messages, the newest first.
    let Spoken: Vec<String> = Page
        .Items
        .iter()
        .rev()
        .filter(|Item| ["User", "Assistant"].contains(&Item.Role.as_str()))
        .map(|Item| format!("{}: {}", Item.Role, Trimmed(&Item.Preview, 400)))
        .collect();
    let First = Page
        .Items
        .iter()
        .rfind(|Item| Item.Role == "User")
        .map(|Item| Trimmed(&Item.Preview, Excerpt))
        .filter(|Text| !Text.is_empty())
        .ok_or_else(|| Failure::New("Argument.Session", "The session has no message to name"))?;
    let Model = View
        .Model
        .as_ref()
        .map(|Model| Model.Id.as_str())
        .or_else(|| Config["Recipe"]["ModelRoute"]["Id"].as_str());
    let Proposed = match Model {
        Some(Model) => Ask(Client, Model, Spoken.join("\n")).await.ok(),
        None => None,
    };
    Ok(match Proposed.filter(|Name| !Name.is_empty()) {
        Some(Explicit) => Explicit,
        // Use the first line when no title was proposed.
        None => First,
    })
}
async fn Ask(Client: &ClientPort, Model: &str, Conversation: String) -> Result<String> {
    let Request: ModelCallRequest = Decode(&json!({
        "System": Naming,
        "Messages": [{"Role":"User","Blocks":[{"Kind":"Text","Text":Conversation}]}],
    }))?;
    let Call = Client
        .Request(Command::ClientApi(Box::new(ClientApiCommand::CreateCall {
            Model: Model.into(),
            Key: uuid::Uuid::new_v4().to_string(),
            Request: Box::new(Request),
        })))
        .await?;
    let mut Events = Client
        .CallEvents(ArmillaryClientCore::Wire::Text(&Call, "Id")?, 0)
        .await?;
    while let Some(Event) = Events.Next().await? {
        let Some(Call) = Event.Call.filter(|Call| {
            !matches!(
                Call.Status,
                ModelCallStatus::Queued | ModelCallStatus::Running
            )
        }) else {
            continue;
        };
        let Said: String = Call
            .Output
            .iter()
            .flat_map(|Output| &Output.Blocks)
            .filter(|Block| Block.Kind == "Text")
            .filter_map(|Block| Block.Text.as_deref())
            .collect();
        let Quotes = ['"', '\'', '“', '”', '「', '」', '《', '》', '。', '.'];
        return Ok(Trimmed(Said.trim().trim_matches(Quotes), Excerpt));
    }
    Err(Failure::New("Connection.Stream", "The model call ended"))
}
