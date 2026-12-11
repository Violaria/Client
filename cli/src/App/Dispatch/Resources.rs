//! Nouns whose module interprets its own verbs: the module receives the
//! noun's matches and this step presents what it returns.
use super::Invocation;
use crate::{
    App::{
        Commands::Module,
        Observe::{Terminal, Watch, WatchCrons},
    },
    Ports::{Command, InputCommand, SessionCommand},
    Transport::Result,
    Views::Resources as views,
};
use serde_json::Value;

pub(super) async fn Execute(Invocation: &Invocation<'_>, Module: Module) -> Result<Option<Value>> {
    let Invocation {
        Client,
        Noun,
        Locale,
        SubmissionScope,
        JsonMode,
        ..
    } = *Invocation;
    match Module {
        Module::Draft => {
            let Response = crate::ModelEditor::Execute(
                Client,
                SubmissionScope,
                &crate::ModelEditor::Directory()?,
                crate::ModelEditor::Parse(Noun)?,
            )
            .await?;
            Invocation.Show(&Response, views::Draft)?;
        }
        Module::Candidate => Invocation.Show(
            &crate::Candidates::Execute(Client, Noun, Invocation.Text("Session")?).await?,
            views::Candidates,
        )?,
        Module::Research => {
            let mut Action = crate::Research::Parse(Noun)?;
            if let Some(Session) = Invocation.Optional("Session") {
                Action.SetSession(Session);
            }
            Research(Invocation, Action).await?;
        }
        Module::Hook => {
            Invocation.Show(&crate::Hooks::Execute(Client, Noun).await?, views::Hooks)?;
        }
        Module::Permission => Invocation.Show(
            &crate::PermissionRules::Execute(Client, Noun).await?,
            views::PermissionRules,
        )?,
        Module::Mcp => Invocation.Show(&crate::Mcp::Execute(Client, Noun).await?, views::Mcp)?,
        Module::Gateway => Invocation.Show(
            &crate::Gateway::Execute(Client, Noun).await?,
            crate::Gateway::Document,
        )?,
        Module::Credential => Invocation.Show(
            &crate::Gateway::ExecuteCredential(Client, Noun, Locale).await?,
            crate::Gateway::Document,
        )?,
        Module::Agent => Invocation.Show(
            &crate::Agents::Execute(
                Client,
                Noun,
                Invocation.Text("Session")?,
                SubmissionScope,
                Locale,
                JsonMode,
            )
            .await?,
            views::Agents,
        )?,
        Module::Trigger => return Ok(Some(crate::Triggers::Execute(Client, Noun).await?)),
        Module::Memory => return Memory(Invocation).await,
        Module::Cron => return Cron(Invocation).await,
        Module::Input => return Input(Invocation).await,
        Module::ClientApi => return super::ClientApi::Execute(Invocation).await,
    }
    Ok(None)
}
async fn Research(Invocation: &Invocation<'_>, Action: crate::Research::Action) -> Result<()> {
    let View =
        crate::Research::Execute(Invocation.Client, Action, Invocation.SubmissionScope).await?;
    if Invocation.JsonMode {
        crate::Output::Line(View.Value);
    } else {
        crate::Output::Show(&views::Research(
            &View,
            Invocation.Locale,
            crate::Output::Columns(),
        )?);
    }
    Ok(())
}
async fn Memory(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Output = crate::SourceMemory::Execute(
        Invocation.Client,
        Invocation.Noun,
        Invocation.SubmissionScope,
    )
    .await?;
    match Output {
        crate::SourceMemory::Output::Data(Data) => Invocation.Show(&Data, views::SourceMemory)?,
        crate::SourceMemory::Output::Run {
            Session,
            Run,
            Cursor,
            Detach,
        } => {
            // The Run is the receipt of a durable submission, admitted as a `RunView`.
            if Detach || Terminal(crate::Wire::Text(&Run, "State")?) {
                Invocation.Show(&Run, views::SourceMemory)?;
            } else {
                Watch(
                    Invocation.Client,
                    Invocation.Locale,
                    &Session,
                    Cursor,
                    Some(crate::Wire::Text(&Run, "Id")?),
                    Invocation.JsonMode,
                )
                .await?;
            }
        }
    }
    Ok(None)
}
/// A submission accepted by an embedded Host keeps the process observing.
fn Submits(Invocation: &Invocation<'_>, Verbs: &[&str]) -> bool {
    Invocation.Client.IsLocal() && Verbs.contains(&Invocation.Command.Verb)
}
async fn Cron(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Invocation {
        Client,
        Locale,
        JsonMode,
        ..
    } = *Invocation;
    let Response = crate::Crons::Execute(
        Client,
        Invocation.Noun,
        Invocation.Text("Session")?,
        Invocation.SubmissionScope,
    )
    .await?;
    Invocation.Show(&Response, views::Crons)?;
    if Submits(Invocation, &["Create", "Retry"]) {
        let Session = crate::Wire::Text(&Response, "SessionId")?;
        if crate::Crons::ForegroundWork(Client, Session).await? {
            WatchCrons(Client, Locale, Session, JsonMode).await?;
        }
    }
    Ok(None)
}
async fn Input(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Invocation {
        Client,
        Locale,
        JsonMode,
        ..
    } = *Invocation;
    let mut Response = crate::Inputs::Execute(
        Client,
        Invocation.Noun,
        Invocation.Text("Session")?,
        Invocation.SubmissionScope,
    )
    .await?;
    if Submits(Invocation, &["Send", "Retry"]) {
        let Session = crate::Wire::Text(&Response, "SessionId")?.to_owned();
        Response = AwaitLocalInput(Invocation, &Session, Response).await?;
        if let Some(Run) = Response["RunId"].as_str() {
            Watch(Client, Locale, &Session, 0, Some(Run), JsonMode).await?;
            return Ok(None);
        }
    }
    if !JsonMode
        && Response
            .get("Pending")
            .is_none_or(|Pending| Pending.is_array())
    {
        crate::Output::Line(crate::Inputs::Format(&Response, Locale)?);
        return Ok(None);
    }
    Ok(Some(Response))
}
/// Follows a queued input on an embedded Host until a Run takes it, the
/// queue blocks, or the Session stops being active.
async fn AwaitLocalInput(
    Invocation: &Invocation<'_>,
    Session: &str,
    mut Input: Value,
) -> Result<Value> {
    let Client = Invocation.Client;
    let Id = crate::Wire::Text(&Input, "Id")?.to_owned();
    while Input["State"] == "Pending" {
        let Queue = Client
            .Request(Command::Input(InputCommand::List {
                Session: Session.into(),
            }))
            .await?;
        if Queue.get("BlockedReason").is_some() {
            break;
        }
        let Snapshot = Client
            .Request(Command::Session(SessionCommand::Snapshot(Session.into())))
            .await?;
        if Snapshot["Session"]["State"] != "Active" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        Input = Client
            .Request(Command::Input(InputCommand::Get {
                Session: Session.into(),
                Id: Id.clone(),
            }))
            .await?;
    }
    Ok(Input)
}
