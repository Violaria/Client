use crate::App::Submission::{DurableSubmission, StateDirectory};
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{AgentCommand, AgentMutation, ClientPort, Command},
    Transport::{Failure, Result},
};
use serde_json::{Value, json};
pub type AgentSubmission = DurableSubmission<AgentMutation>;
pub fn Directory() -> Result<std::path::PathBuf> {
    Ok(StateDirectory()?.join("agents"))
}

pub use ArmillaryClient::ResponseIdentity::ValidateAgentResponse as ValidateResponse;
pub fn Format(Value: &Value, Locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::Agents(Value, Locale, None)?.Unstyled())
}

pub fn Mutation(Verb: &str, Agent: &str, Execution: &str, Bytes: &[u8]) -> Result<AgentMutation> {
    if Bytes.len() > 262144 {
        return Err(Failure::New(
            "Argument.File",
            "Agent request exceeds 256 KiB",
        ));
    }
    fn Decode<T: serde::de::DeserializeOwned>(Bytes: &[u8]) -> Result<T> {
        serde_json::from_slice(Bytes)
            .map_err(|Error| Failure::New("Argument.Json", Error.to_string()))
    }
    let Value = match Verb {
        "Start" => AgentMutation::Start {
            Request: Decode(Bytes)?,
        },
        "Continue" => AgentMutation::Continue {
            Agent: Agent.into(),
            Request: Decode(Bytes)?,
        },
        "Send" => AgentMutation::Send {
            Agent: Agent.into(),
            Request: ArmillaryProtocol::AgentMessageRequest {
                Input: String::from_utf8(Bytes.to_vec())
                    .map_err(|Error| Failure::New("Argument.Input", Error.to_string()))?,
            },
        },
        "Stop" => AgentMutation::Stop {
            Agent: Agent.into(),
        },
        "Recover" => AgentMutation::Recover {
            Agent: Agent.into(),
            Execution: Execution.into(),
        },
        "Reconcile" => AgentMutation::Reconcile {
            Agent: Agent.into(),
            Execution: Execution.into(),
            Request: Decode(Bytes)?,
        },
        _ => return Err(Failure::New("Argument.Command", "Unknown Agent operation")),
    };
    Value.Validate()?;
    Ok(Value)
}
pub async fn Execute(
    Client: &ClientPort,
    Noun: &clap::ArgMatches,
    Session: &str,
    Scope: &str,
    Locale: &Locale,
    JsonMode: bool,
) -> Result<Value> {
    let (Verb, Arguments) = Noun
        .subcommand()
        .ok_or_else(|| Failure::New("Argument.Command", "Agent operation required"))?;
    let Session = Session.to_owned();
    if Verb == "Pending" {
        return Ok(
            json!({"Pending":AgentSubmission::Open(&Directory()?,Scope,&Session)?.Pending()?}),
        );
    }
    // The value of an argument only some verbs declare, empty for a verb that
    // does not carry it. The command table makes clap require the arguments a
    // verb needs, so an empty value reaches only the verbs that leave it optional.
    let Get = |Name: &str| {
        Arguments
            .try_get_one::<String>(Name)
            .ok()
            .flatten()
            .cloned()
            .unwrap_or_default()
    };
    if matches!(
        Verb,
        "Start" | "Continue" | "Send" | "Stop" | "Recover" | "Reconcile" | "Retry"
    ) {
        let Submission = AgentSubmission::Open(&Directory()?, Scope, &Session)?;
        let Pending = if Verb == "Retry" {
            Submission
                .Pending()?
                .ok_or_else(|| Failure::New("Submission.Empty", "No pending Agent operation"))?
        } else {
            let Bytes = if !Get("File").is_empty() {
                tokio::fs::read(Get("File"))
                    .await
                    .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?
            } else {
                Get("Input").into_bytes()
            };
            Submission.Prepare(
                Mutation(Verb, &Get("Agent"), &Get("Execution"), &Bytes)?,
                Arguments.get_one::<String>("Key").cloned(),
            )?
        };
        let Response = Submission.Submit(Client, &Pending).await?;
        // A local process owns background workers too. Keep this foreground
        // command alive until its execution settles or the operator interrupts it.
        if Client.IsLocal()
            && matches!(
                Pending.Request,
                AgentMutation::Start { .. }
                    | AgentMutation::Continue { .. }
                    | AgentMutation::Recover { .. }
            )
        {
            let Agent = Response["AgentId"].as_str().expect("receipt");
            let Execution = Response["ExecutionId"]
                .as_str()
                .or_else(|| Response["Id"].as_str())
                .expect("receipt");
            return Watch(Client, &Session, Agent, Execution, Locale, JsonMode).await;
        }
        return Ok(Response);
    }
    let Agent = Get("Agent");
    let Execution = Get("Execution");
    let After = if Get("After").is_empty() {
        0
    } else {
        Get("After")
            .parse()
            .map_err(|_| Failure::New("Argument.Number", "Invalid cursor"))?
    };
    let Command = match Verb {
        "List" => AgentCommand::List { Session },
        "Get" => AgentCommand::Get { Session, Agent },
        "Executions" => AgentCommand::Executions {
            Session,
            Agent,
            After,
        },
        "Inbox" => AgentCommand::Inbox {
            Session,
            Agent,
            After,
        },
        "Execution" => AgentCommand::Execution {
            Session,
            Agent,
            Execution,
        },
        "Activities" => AgentCommand::Activities {
            Session,
            Agent,
            Execution,
            After,
        },
        "Transcript" => AgentCommand::Transcript {
            Session,
            Agent,
            Execution,
            After,
        },
        "Watch" => return Watch(Client, &Session, &Agent, &Execution, Locale, JsonMode).await,
        "Decide" => AgentCommand::Approve {
            Session,
            Agent,
            Execution,
            Id: Get("Approval"),
            Request: ArmillaryProtocol::ApprovalDecision {
                Decision: Get("Decision"),
                PreviewDigest: Arguments.get_one::<String>("Digest").cloned(),
                Remember: None,
                Answers: None,
            },
        },
        _ => return Err(Failure::New("Argument.Command", "Unknown Agent operation")),
    };
    Client.Request(Command::Agent(Box::new(Command))).await
}
pub async fn Watch(
    Client: &ClientPort,
    Session: &str,
    Agent: &str,
    Execution: &str,
    Locale: &Locale,
    JsonMode: bool,
) -> Result<Value> {
    let mut Seen = std::collections::HashSet::new();
    loop {
        let Value = Client
            .Request(Command::Agent(Box::new(AgentCommand::Execution {
                Session: Session.into(),
                Agent: Agent.into(),
                Execution: Execution.into(),
            })))
            .await?;
        if !matches!(
            Value["State"].as_str(),
            Some("Queued" | "Running" | "WaitingApproval" | "Paused")
        ) {
            return Ok(Value);
        }
        let mut After = 0;
        loop {
            let Page = Client
                .Request(Command::Agent(Box::new(AgentCommand::Activities {
                    Session: Session.into(),
                    Agent: Agent.into(),
                    Execution: Execution.into(),
                    After,
                })))
                .await?;
            for Item in Page["Items"].as_array().into_iter().flatten() {
                if Item["Approval"]["Status"] == "Pending"
                    && let Some(Id) = Item["Approval"]["Id"].as_str()
                    && Seen.insert(Id.to_owned())
                {
                    let Approval = serde_json::from_value(Item["Approval"].clone())
                        .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
                    HandleApproval(Client, Locale, Session, &Approval, JsonMode).await?;
                }
            }
            if Page["Complete"] == true {
                break;
            }
            let Next = Page["NextCursor"]
                .as_str()
                .and_then(|Cursor| Cursor.parse().ok())
                .filter(|Cursor| *Cursor > After)
                .ok_or_else(|| {
                    Failure::New("Protocol.Cursor", "Agent activity cursor did not advance")
                })?;
            After = Next;
        }
        tokio::select! {_=tokio::signal::ctrl_c()=>return Ok(Value),_=tokio::time::sleep(std::time::Duration::from_millis(100))=>{}}
    }
}

pub async fn HandleApproval(
    Client: &ClientPort,
    Locale: &Locale,
    Session: &str,
    Approval: &ArmillaryProtocol::AgentApprovalView,
    JsonMode: bool,
) -> Result<()> {
    use std::io::IsTerminal;
    if Approval.SessionId != Session {
        return Err(Failure::New(
            "Protocol.Identity",
            "Approval belongs to another Session",
        ));
    }
    crate::Output::Notice(format_args!(
        "{}: {} · {}: {} · {}",
        Locale.T(M::AgentId),
        Approval.AgentId,
        Locale.T(M::AgentExecution),
        Approval.ExecutionId,
        Approval.Id
    ));
    if let Some(Notice) = crate::Hooks::Notice(&json!(Approval), Locale)? {
        crate::Output::Notice(Notice);
    }
    if let Some(Preview) = &Approval.Preview
        && let Some(Text) = crate::Effects::Preview(&json!(Preview), Locale)?
    {
        crate::Output::Notice(&Text);
    }
    crate::Output::Notice(format_args!(
        "{} · {}",
        Approval.Call.Name, Approval.Call.Arguments
    ));
    if !Client.IsLocal() {
        crate::Output::Notice(format_args!(
            "armillary agent approve {Session} {} {} {} approve{}",
            Approval.AgentId,
            Approval.ExecutionId,
            Approval.Id,
            // Only an approval with a preview is decided against its digest.
            Approval
                .Preview
                .as_ref()
                .map(|Preview| format!(" --digest {}", Preview.Digest()))
                .unwrap_or_default()
        ));
        return Ok(());
    }
    if JsonMode || !std::io::stdin().is_terminal() {
        return Err(Failure::New(
            "Approval.LocalInteractiveRequired",
            "Local Agent approval requires an interactive terminal",
        ));
    }
    crate::Output::Notice(Locale.T(M::LocalApproval));
    let Answer = crate::App::Observe::ApprovalInput().await?;
    Client
        .Request(Command::Agent(Box::new(AgentCommand::Approve {
            Session: Session.into(),
            Agent: Approval.AgentId.clone(),
            Execution: Approval.ExecutionId.clone(),
            Id: Approval.Id.clone(),
            Request: ArmillaryProtocol::ApprovalDecision {
                Decision: if Answer.trim().eq_ignore_ascii_case("y") {
                    "Approve"
                } else {
                    "Deny"
                }
                .into(),
                PreviewDigest: Approval
                    .Preview
                    .as_ref()
                    .map(|Preview| Preview.Digest().to_owned()),
                Remember: None,
                Answers: None,
            },
        })))
        .await?;
    Ok(())
}
