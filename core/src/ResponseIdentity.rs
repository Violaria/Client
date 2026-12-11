//! Response ownership and workflow path checks shared by client views and transports.
use crate::Transport::{Failure, Result};
use ArmillaryProtocol::ValidateDocument;
use serde_json::Value;

pub fn ValidateAgentResponse(
    Schema: &str,
    Value: &Value,
    Session: &str,
    Agent: Option<&str>,
    Execution: Option<&str>,
) -> Result<()> {
    ArmillaryProtocol::ValidateDocument(Schema, Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    let Identity = |Item: &Value| {
        Item["SessionId"] == Session
            && Agent.is_none_or(|AgentId| Item["AgentId"] == AgentId)
            && Execution.is_none_or(|ExecutionId| Item["ExecutionId"] == ExecutionId)
    };
    let ExecutionMatches = |Item: &Value| {
        Item["SessionId"] == Session
            && Agent.is_none_or(|AgentId| Item["AgentId"] == AgentId)
            && Execution.is_none_or(|ExecutionId| Item["Id"] == ExecutionId)
    };
    let AgentMatches = |Item: &Value| {
        Item["Identity"]["SessionId"] == Session
            && Agent.is_none_or(|AgentId| Item["Identity"]["Id"] == AgentId)
            && (Item["Execution"].is_null()
                || (Item["Execution"]["AgentId"] == Item["Identity"]["Id"]
                    && Item["Execution"]["SessionId"] == Session))
    };
    let Valid = match Schema {
        "AgentList" => Value["Items"]
            .as_array()
            .is_some_and(|Items| Items.iter().all(AgentMatches)),
        "AgentView" => AgentMatches(Value),
        "AgentExecution" => ExecutionMatches(Value),
        "AgentExecutionPage" => Value["Items"]
            .as_array()
            .is_some_and(|Items| Items.iter().all(ExecutionMatches)),
        "AgentInboxMessage" | "AgentApprovalView" => Identity(Value),
        "AgentInboxPage" => Value["Items"]
            .as_array()
            .is_some_and(|Items| Items.iter().all(Identity)),
        "AgentActivityPage" => Value["Items"].as_array().is_some_and(|Items| {
            Items.iter().all(|Activity| {
                Execution.is_none_or(|ExecutionId| Activity["ExecutionId"] == ExecutionId)
            })
        }),
        "AgentAcceptance" => Agent.is_none_or(|AgentId| Value["AgentId"] == AgentId),
        "AgentTranscriptPage" => true,
        _ => false,
    };
    if !Valid {
        return Err(Failure::New(
            "Protocol.Identity",
            "Agent response belongs to another owner",
        ));
    }
    Ok(())
}

pub fn ValidateCronResponse(
    Schema: &str,
    Value: &Value,
    Session: &str,
    Id: Option<&str>,
) -> Result<()> {
    ValidateDocument(Schema, Value).map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    let Valid = match Schema {
        "SessionCronList" => ["Items", "Recent"].iter().all(|Key| {
            Value[Key]
                .as_array()
                .is_some_and(|Items| Items.iter().all(|Item| Item["SessionId"] == Session))
        }),
        "SessionCronFirePage" => Value["Items"].as_array().is_some_and(|Items| {
            Items.iter().all(|Fire| {
                Fire["SessionId"] == Session && Id.is_none_or(|Id| Fire["TaskId"] == Id)
            })
        }),
        _ => Value["SessionId"] == Session && Id.is_none_or(|Id| Value["Id"] == Id),
    };
    if !Valid {
        return Err(Failure::New(
            "Protocol.Identity",
            "Cron receipt belongs to another owner",
        ));
    }
    Ok(())
}

pub fn ValidateInputResponse(
    Schema: &str,
    Value: &Value,
    Session: &str,
    Id: Option<&str>,
) -> Result<()> {
    ValidateDocument(Schema, Value).map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    let Valid = if Schema == "SessionInputList" {
        ["Pending", "Recent"].iter().all(|Key| {
            Value[Key]
                .as_array()
                .is_some_and(|Items| Items.iter().all(|Item| Item["SessionId"] == Session))
        })
    } else {
        Value["SessionId"] == Session && Id.is_none_or(|Id| Value["Id"] == Id)
    };
    if !Valid {
        return Err(Failure::New(
            "Protocol.Identity",
            "Input belongs to another Session",
        ));
    }
    Ok(())
}

pub fn ValidateStepPath(Path: &str) -> Result<&str> {
    if Path.len() > 512 {
        return Err(Failure::New("Argument.Path", "Step path exceeds 512 bytes"));
    }
    for Part in Path.split('/') {
        crate::Transport::Segment(Part)?;
    }
    Ok(Path)
}
