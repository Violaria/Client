use crate::app::submission::{DurableSubmission, SubmissionRequest, stateDirectory};
use crate::{
    Locale,
    messages::Message as M,
    ports::{AgentCommand, AgentMutation, ClientPort, Command},
    transport::{Failure, Result},
};
use serde_json::{Value, json};
pub type AgentSubmission = DurableSubmission<AgentMutation>;
pub fn directory() -> Result<std::path::PathBuf> {
    Ok(stateDirectory()?.join("agents"))
}
impl SubmissionRequest for AgentMutation {
    const SCHEMA: &'static str = "AgentMutation";
    const RECEIPT: &'static str = "AgentAcceptance";
    fn command(&self, session: String, key: String) -> Command {
        Command::Agent(Box::new(AgentCommand::Mutate {
            session,
            key,
            mutation: self.clone(),
        }))
    }
    fn validateRequest(&self) -> Result<()> {
        self.validate()
    }
    fn customReceipt(&self, value: &Value, session: &str) -> Result<bool> {
        self.receipt(value, session)?;
        Ok(true)
    }
}
pub fn validateResponse(
    schema: &str,
    value: &Value,
    session: &str,
    agent: Option<&str>,
    execution: Option<&str>,
) -> Result<()> {
    armillaryProtocol::validate(schema, value)
        .map_err(|error| Failure::new("protocol.invalid", error))?;
    let identity = |item: &Value| {
        item["sessionId"] == session
            && agent.is_none_or(|agentId| item["agentId"] == agentId)
            && execution.is_none_or(|executionId| item["executionId"] == executionId)
    };
    let executionMatches = |item: &Value| {
        item["sessionId"] == session
            && agent.is_none_or(|agentId| item["agentId"] == agentId)
            && execution.is_none_or(|executionId| item["id"] == executionId)
    };
    let agentMatches = |item: &Value| {
        item["identity"]["sessionId"] == session
            && agent.is_none_or(|agentId| item["identity"]["id"] == agentId)
            && (item["execution"].is_null()
                || (item["execution"]["agentId"] == item["identity"]["id"]
                    && item["execution"]["sessionId"] == session))
    };
    let valid = match schema {
        "AgentList" => value["items"]
            .as_array()
            .is_some_and(|items| items.iter().all(agentMatches)),
        "AgentView" => agentMatches(value),
        "AgentExecution" => executionMatches(value),
        "AgentExecutionPage" => value["items"]
            .as_array()
            .is_some_and(|items| items.iter().all(executionMatches)),
        "AgentInboxMessage" | "AgentApprovalView" => identity(value),
        "AgentInboxPage" => value["items"]
            .as_array()
            .is_some_and(|items| items.iter().all(identity)),
        "AgentActivityPage" => value["items"].as_array().is_some_and(|items| {
            items.iter().all(|activity| {
                execution.is_none_or(|executionId| activity["executionId"] == executionId)
            })
        }),
        "AgentAcceptance" => agent.is_none_or(|agentId| value["agentId"] == agentId),
        "AgentTranscriptPage" => true,
        _ => false,
    };
    if !valid {
        return Err(Failure::new(
            "protocol.identity",
            "Agent response belongs to another owner",
        ));
    }
    Ok(())
}
pub fn format(value: &Value, locale: &Locale) -> Result<String> {
    Ok(crate::views::resources::agents(value, locale, None)?.unstyled())
}

pub fn mutation(verb: &str, agent: &str, execution: &str, bytes: &[u8]) -> Result<AgentMutation> {
    if bytes.len() > 262144 {
        return Err(Failure::new(
            "argument.file",
            "Agent request exceeds 256 KiB",
        ));
    }
    fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
        serde_json::from_slice(bytes)
            .map_err(|error| Failure::new("argument.json", error.to_string()))
    }
    let value = match verb {
        "start" => AgentMutation::Start {
            request: decode(bytes)?,
        },
        "continue" => AgentMutation::Continue {
            agent: agent.into(),
            request: decode(bytes)?,
        },
        "send" => AgentMutation::Send {
            agent: agent.into(),
            request: armillaryProtocol::AgentMessageRequest {
                input: String::from_utf8(bytes.to_vec())
                    .map_err(|error| Failure::new("argument.input", error.to_string()))?,
            },
        },
        "stop" => AgentMutation::Stop {
            agent: agent.into(),
        },
        "recover" => AgentMutation::Recover {
            agent: agent.into(),
            execution: execution.into(),
        },
        "reconcile" => AgentMutation::Reconcile {
            agent: agent.into(),
            execution: execution.into(),
            request: decode(bytes)?,
        },
        _ => return Err(Failure::new("argument.command", "Unknown Agent operation")),
    };
    value.validate()?;
    Ok(value)
}
pub async fn execute(
    client: &ClientPort,
    noun: &clap::ArgMatches,
    session: &str,
    scope: &str,
    locale: &Locale,
    jsonMode: bool,
) -> Result<Value> {
    let (verb, arguments) = noun
        .subcommand()
        .ok_or_else(|| Failure::new("argument.command", "Agent operation required"))?;
    let session = session.to_owned();
    if verb == "pending" {
        return Ok(
            json!({"pending":AgentSubmission::open(&directory()?,scope,&session)?.pending()?}),
        );
    }
    // The value of an argument only some verbs declare, empty for a verb that
    // does not carry it. The command table makes clap require the arguments a
    // verb needs, so an empty value reaches only the verbs that leave it optional.
    let get = |name: &str| {
        arguments
            .try_get_one::<String>(name)
            .ok()
            .flatten()
            .cloned()
            .unwrap_or_default()
    };
    if matches!(
        verb,
        "start" | "continue" | "send" | "stop" | "recover" | "reconcile" | "retry"
    ) {
        let submission = AgentSubmission::open(&directory()?, scope, &session)?;
        let pending = if verb == "retry" {
            submission
                .pending()?
                .ok_or_else(|| Failure::new("submission.empty", "No pending Agent operation"))?
        } else {
            let bytes = if !get("file").is_empty() {
                tokio::fs::read(get("file"))
                    .await
                    .map_err(|error| Failure::new("argument.file", error.to_string()))?
            } else {
                get("input").into_bytes()
            };
            submission.prepare(
                mutation(verb, &get("agent"), &get("execution"), &bytes)?,
                arguments.get_one::<String>("key").cloned(),
            )?
        };
        let response = submission.submit(client, &pending).await?;
        // A local process owns background workers too. Keep this foreground
        // command alive until its execution settles or the operator interrupts it.
        if client.isLocal()
            && matches!(
                pending.request,
                AgentMutation::Start { .. }
                    | AgentMutation::Continue { .. }
                    | AgentMutation::Recover { .. }
            )
        {
            let agent = response["agentId"].as_str().expect("receipt");
            let execution = response["executionId"]
                .as_str()
                .or_else(|| response["id"].as_str())
                .expect("receipt");
            return watch(client, &session, agent, execution, locale, jsonMode).await;
        }
        return Ok(response);
    }
    let agent = get("agent");
    let execution = get("execution");
    let after = if get("after").is_empty() {
        0
    } else {
        get("after")
            .parse()
            .map_err(|_| Failure::new("argument.number", "Invalid cursor"))?
    };
    let command = match verb {
        "list" => AgentCommand::List { session },
        "get" => AgentCommand::Get { session, agent },
        "executions" => AgentCommand::Executions {
            session,
            agent,
            after,
        },
        "inbox" => AgentCommand::Inbox {
            session,
            agent,
            after,
        },
        "execution" => AgentCommand::Execution {
            session,
            agent,
            execution,
        },
        "activities" => AgentCommand::Activities {
            session,
            agent,
            execution,
            after,
        },
        "transcript" => AgentCommand::Transcript {
            session,
            agent,
            execution,
            after,
        },
        "watch" => return watch(client, &session, &agent, &execution, locale, jsonMode).await,
        "decide" => AgentCommand::Approve {
            session,
            agent,
            execution,
            id: get("approval"),
            request: armillaryProtocol::ApprovalDecision {
                decision: get("decision"),
                previewDigest: arguments.get_one::<String>("digest").cloned(),
                remember: None,
                answers: None,
            },
        },
        _ => return Err(Failure::new("argument.command", "Unknown Agent operation")),
    };
    client.request(Command::Agent(Box::new(command))).await
}
pub async fn watch(
    client: &ClientPort,
    session: &str,
    agent: &str,
    execution: &str,
    locale: &Locale,
    jsonMode: bool,
) -> Result<Value> {
    let mut seen = std::collections::HashSet::new();
    loop {
        let value = client
            .request(Command::Agent(Box::new(AgentCommand::Execution {
                session: session.into(),
                agent: agent.into(),
                execution: execution.into(),
            })))
            .await?;
        if !matches!(
            value["state"].as_str(),
            Some("queued" | "running" | "waitingApproval" | "paused")
        ) {
            return Ok(value);
        }
        let mut after = 0;
        loop {
            let page = client
                .request(Command::Agent(Box::new(AgentCommand::Activities {
                    session: session.into(),
                    agent: agent.into(),
                    execution: execution.into(),
                    after,
                })))
                .await?;
            for item in page["items"].as_array().into_iter().flatten() {
                if item["approval"]["status"] == "pending"
                    && let Some(id) = item["approval"]["id"].as_str()
                    && seen.insert(id.to_owned())
                {
                    let approval = serde_json::from_value(item["approval"].clone())
                        .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
                    handleApproval(client, locale, session, &approval, jsonMode).await?;
                }
            }
            if page["complete"] == true {
                break;
            }
            let next = page["nextCursor"]
                .as_str()
                .and_then(|cursor| cursor.parse().ok())
                .filter(|cursor| *cursor > after)
                .ok_or_else(|| {
                    Failure::new("protocol.cursor", "Agent activity cursor did not advance")
                })?;
            after = next;
        }
        tokio::select! {_=tokio::signal::ctrl_c()=>return Ok(value),_=tokio::time::sleep(std::time::Duration::from_millis(100))=>{}}
    }
}

pub async fn handleApproval(
    client: &ClientPort,
    locale: &Locale,
    session: &str,
    approval: &armillaryProtocol::AgentApprovalView,
    jsonMode: bool,
) -> Result<()> {
    use std::io::IsTerminal;
    if approval.sessionId != session {
        return Err(Failure::new(
            "protocol.identity",
            "Approval belongs to another Session",
        ));
    }
    crate::output::notice(format_args!(
        "{}: {} · {}: {} · {}",
        locale.t(M::AgentId),
        approval.agentId,
        locale.t(M::AgentExecution),
        approval.executionId,
        approval.id
    ));
    if let Some(notice) = crate::hooks::notice(&json!(approval), locale)? {
        crate::output::notice(notice);
    }
    if let Some(preview) = &approval.preview
        && let Some(text) = crate::effects::preview(&json!(preview), locale)?
    {
        crate::output::notice(&text);
    }
    crate::output::notice(format_args!(
        "{} · {}",
        approval.call.name, approval.call.arguments
    ));
    if !client.isLocal() {
        crate::output::notice(format_args!(
            "armillary agent approve {session} {} {} {} approve{}",
            approval.agentId,
            approval.executionId,
            approval.id,
            // Only an approval with a preview is decided against its digest.
            approval
                .preview
                .as_ref()
                .map(|preview| format!(" --digest {}", preview.digest()))
                .unwrap_or_default()
        ));
        return Ok(());
    }
    if jsonMode || !std::io::stdin().is_terminal() {
        return Err(Failure::new(
            "approval.localInteractiveRequired",
            "Local Agent approval requires an interactive terminal",
        ));
    }
    crate::output::notice(locale.t(M::LocalApproval));
    let answer = crate::app::observe::approvalInput().await?;
    client
        .request(Command::Agent(Box::new(AgentCommand::Approve {
            session: session.into(),
            agent: approval.agentId.clone(),
            execution: approval.executionId.clone(),
            id: approval.id.clone(),
            request: armillaryProtocol::ApprovalDecision {
                decision: if answer.trim().eq_ignore_ascii_case("y") {
                    "approve"
                } else {
                    "deny"
                }
                .into(),
                previewDigest: approval
                    .preview
                    .as_ref()
                    .map(|preview| preview.digest().to_owned()),
                remember: None,
                answers: None,
            },
        })))
        .await?;
    Ok(())
}
