//! Nouns whose module interprets its own verbs: the module receives the
//! noun's matches and this step presents what it returns.
use super::Invocation;
use crate::{
    App::{
        Commands::Module,
        Observe::{terminal, watch, watchCrons},
    },
    Ports::{Command, InputCommand, SessionCommand},
    Transport::Result,
    Views::Resources as views,
};
use serde_json::Value;

pub(super) async fn execute(invocation: &Invocation<'_>, module: Module) -> Result<Option<Value>> {
    let Invocation {
        client,
        noun,
        locale,
        submissionScope,
        jsonMode,
        ..
    } = *invocation;
    match module {
        Module::Draft => {
            let response = crate::ModelEditor::execute(
                client,
                submissionScope,
                &crate::ModelEditor::directory()?,
                crate::ModelEditor::parse(noun)?,
            )
            .await?;
            invocation.show(&response, views::draft)?;
        }
        Module::Candidate => invocation.show(
            &crate::Candidates::execute(client, noun, invocation.text("session")?).await?,
            views::candidates,
        )?,
        Module::Research => {
            let mut action = crate::Research::parse(noun)?;
            if let Some(session) = invocation.optional("session") {
                action.setSession(session);
            }
            research(invocation, action).await?;
        }
        Module::Hook => {
            invocation.show(&crate::Hooks::execute(client, noun).await?, views::hooks)?;
        }
        Module::Permission => invocation.show(
            &crate::PermissionRules::execute(client, noun).await?,
            views::permissionRules,
        )?,
        Module::Mcp => invocation.show(&crate::Mcp::execute(client, noun).await?, views::mcp)?,
        Module::Gateway => invocation.show(
            &crate::Gateway::execute(client, noun).await?,
            crate::Gateway::document,
        )?,
        Module::Credential => invocation.show(
            &crate::Gateway::executeCredential(client, noun, locale).await?,
            crate::Gateway::document,
        )?,
        Module::Agent => invocation.show(
            &crate::Agents::execute(
                client,
                noun,
                invocation.text("session")?,
                submissionScope,
                locale,
                jsonMode,
            )
            .await?,
            views::agents,
        )?,
        Module::Trigger => return Ok(Some(crate::Triggers::execute(client, noun).await?)),
        Module::Memory => return memory(invocation).await,
        Module::Cron => return cron(invocation).await,
        Module::Input => return input(invocation).await,
        Module::ClientApi => return super::ClientApi::execute(invocation).await,
    }
    Ok(None)
}
async fn research(invocation: &Invocation<'_>, action: crate::Research::Action) -> Result<()> {
    let view =
        crate::Research::execute(invocation.client, action, invocation.submissionScope).await?;
    if invocation.jsonMode {
        crate::Output::line(view.value);
    } else {
        crate::Output::show(&views::research(
            &view,
            invocation.locale,
            crate::Output::columns(),
        )?);
    }
    Ok(())
}
async fn memory(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let output = crate::SourceMemory::execute(
        invocation.client,
        invocation.noun,
        invocation.submissionScope,
    )
    .await?;
    match output {
        crate::SourceMemory::Output::Data(data) => invocation.show(&data, views::sourceMemory)?,
        crate::SourceMemory::Output::Run {
            session,
            run,
            cursor,
            detach,
        } => {
            // The Run is the receipt of a durable submission, admitted as a `RunView`.
            if detach || terminal(crate::Wire::text(&run, "state")?) {
                invocation.show(&run, views::sourceMemory)?;
            } else {
                watch(
                    invocation.client,
                    invocation.locale,
                    &session,
                    cursor,
                    Some(crate::Wire::text(&run, "id")?),
                    invocation.jsonMode,
                )
                .await?;
            }
        }
    }
    Ok(None)
}
/// A submission accepted by an embedded Host keeps the process observing.
fn submits(invocation: &Invocation<'_>, verbs: &[&str]) -> bool {
    invocation.client.isLocal() && verbs.contains(&invocation.command.verb)
}
async fn cron(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Invocation {
        client,
        locale,
        jsonMode,
        ..
    } = *invocation;
    let response = crate::Crons::execute(
        client,
        invocation.noun,
        invocation.text("session")?,
        invocation.submissionScope,
    )
    .await?;
    invocation.show(&response, views::crons)?;
    if submits(invocation, &["create", "retry"]) {
        let session = crate::Wire::text(&response, "sessionId")?;
        if crate::Crons::foregroundWork(client, session).await? {
            watchCrons(client, locale, session, jsonMode).await?;
        }
    }
    Ok(None)
}
async fn input(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Invocation {
        client,
        locale,
        jsonMode,
        ..
    } = *invocation;
    let mut response = crate::Inputs::execute(
        client,
        invocation.noun,
        invocation.text("session")?,
        invocation.submissionScope,
    )
    .await?;
    if submits(invocation, &["send", "retry"]) {
        let session = crate::Wire::text(&response, "sessionId")?.to_owned();
        response = awaitLocalInput(invocation, &session, response).await?;
        if let Some(run) = response["runId"].as_str() {
            watch(client, locale, &session, 0, Some(run), jsonMode).await?;
            return Ok(None);
        }
    }
    if !jsonMode
        && response
            .get("pending")
            .is_none_or(|pending| pending.is_array())
    {
        crate::Output::line(crate::Inputs::format(&response, locale)?);
        return Ok(None);
    }
    Ok(Some(response))
}
/// Follows a queued input on an embedded Host until a Run takes it, the
/// queue blocks, or the Session stops being active.
async fn awaitLocalInput(
    invocation: &Invocation<'_>,
    session: &str,
    mut input: Value,
) -> Result<Value> {
    let client = invocation.client;
    let id = crate::Wire::text(&input, "id")?.to_owned();
    while input["state"] == "pending" {
        let queue = client
            .request(Command::Input(InputCommand::List {
                session: session.into(),
            }))
            .await?;
        if queue.get("blockedReason").is_some() {
            break;
        }
        let snapshot = client
            .request(Command::Session(SessionCommand::Snapshot(session.into())))
            .await?;
        if snapshot["session"]["state"] != "active" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        input = client
            .request(Command::Input(InputCommand::Get {
                session: session.into(),
                id: id.clone(),
            }))
            .await?;
    }
    Ok(input)
}
