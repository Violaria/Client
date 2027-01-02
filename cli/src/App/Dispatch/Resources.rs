//! Nouns whose module interprets its own verbs: the module receives the
//! noun's matches and this step presents what it returns.
use super::Invocation;
use crate::{
    App::{
        Commands::Module,
        Observe::{Terminal, Watch},
    },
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
        Module::Mcp if Invocation.Command.Verb == "Serve" => {
            super::DeviceServe::Run(
                Client,
                Invocation.Text("Recipe")?,
                Invocation.Text("Workspace")?,
            )
            .await?;
        }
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
async fn Cron(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Response = crate::Crons::Execute(
        Invocation.Client,
        Invocation.Noun,
        Invocation.Text("Session")?,
        Invocation.SubmissionScope,
    )
    .await?;
    Invocation.Show(&Response, views::Crons)?;
    Ok(None)
}
async fn Input(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Invocation {
        Client,
        Locale,
        JsonMode,
        ..
    } = *Invocation;
    let Response = crate::Inputs::Execute(
        Client,
        Invocation.Noun,
        Invocation.Text("Session")?,
        Invocation.SubmissionScope,
    )
    .await?;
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
