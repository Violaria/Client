//! Response ownership and workflow path checks shared by client views and transports.
use crate::Transport::{Failure, Result};
use ArmillaryProtocol::ValidateDocument;
use serde_json::Value;

pub fn ValidateAgentResponse(
    schema: &str,
    value: &Value,
    session: &str,
    agent: Option<&str>,
    execution: Option<&str>,
) -> Result<()> {
    ArmillaryProtocol::ValidateDocument(schema, value)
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

pub fn ValidateCronResponse(
    schema: &str,
    value: &Value,
    session: &str,
    id: Option<&str>,
) -> Result<()> {
    ValidateDocument(schema, value).map_err(|error| Failure::new("protocol.invalid", error))?;
    let valid = match schema {
        "SessionCronList" => ["items", "recent"].iter().all(|key| {
            value[key]
                .as_array()
                .is_some_and(|items| items.iter().all(|item| item["sessionId"] == session))
        }),
        "SessionCronFirePage" => value["items"].as_array().is_some_and(|items| {
            items.iter().all(|fire| {
                fire["sessionId"] == session && id.is_none_or(|id| fire["taskId"] == id)
            })
        }),
        _ => value["sessionId"] == session && id.is_none_or(|id| value["id"] == id),
    };
    if !valid {
        return Err(Failure::new(
            "protocol.identity",
            "Cron receipt belongs to another owner",
        ));
    }
    Ok(())
}

pub fn ValidateInputResponse(
    schema: &str,
    value: &Value,
    session: &str,
    id: Option<&str>,
) -> Result<()> {
    ValidateDocument(schema, value).map_err(|error| Failure::new("protocol.invalid", error))?;
    let valid = if schema == "SessionInputList" {
        ["pending", "recent"].iter().all(|key| {
            value[key]
                .as_array()
                .is_some_and(|items| items.iter().all(|item| item["sessionId"] == session))
        })
    } else {
        value["sessionId"] == session && id.is_none_or(|id| value["id"] == id)
    };
    if !valid {
        return Err(Failure::new(
            "protocol.identity",
            "Input belongs to another Session",
        ));
    }
    Ok(())
}

pub fn ValidateStepPath(path: &str) -> Result<&str> {
    if path.len() > 512 {
        return Err(Failure::new("argument.path", "Step path exceeds 512 bytes"));
    }
    for part in path.split('/') {
        crate::Transport::segment(part)?;
    }
    Ok(path)
}
