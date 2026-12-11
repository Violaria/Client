use super::*;
use ArmillaryProtocol::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "Operation",
    deny_unknown_fields
)]
pub enum AgentMutation {
    Start {
        Request: AgentStartRequest,
    },
    Continue {
        Agent: String,
        Request: AgentContinueRequest,
    },
    Send {
        Agent: String,
        Request: AgentMessageRequest,
    },
    Stop {
        Agent: String,
    },
    Recover {
        Agent: String,
        Execution: String,
    },
    Reconcile {
        Agent: String,
        Execution: String,
        Request: Box<AgentReconcileRequest>,
    },
}
#[derive(Clone, Debug)]
pub enum AgentCommand {
    List {
        Session: String,
    },
    Get {
        Session: String,
        Agent: String,
    },
    Executions {
        Session: String,
        Agent: String,
        After: u64,
    },
    Inbox {
        Session: String,
        Agent: String,
        After: u64,
    },
    Execution {
        Session: String,
        Agent: String,
        Execution: String,
    },
    Activities {
        Session: String,
        Agent: String,
        Execution: String,
        After: u64,
    },
    Transcript {
        Session: String,
        Agent: String,
        Execution: String,
        After: u64,
    },
    Mutate {
        Session: String,
        Key: String,
        Mutation: AgentMutation,
    },
    Approve {
        Session: String,
        Agent: String,
        Execution: String,
        Id: String,
        Request: ApprovalDecision,
    },
}
impl AgentMutation {
    pub fn Schema(&self) -> &'static str {
        match self {
            Self::Start { .. } | Self::Continue { .. } => "AgentAcceptance",
            Self::Send { .. } => "AgentInboxMessage",
            Self::Stop { .. } => "AgentView",
            _ => "AgentExecution",
        }
    }
    pub fn Validate(&self) -> Result<()> {
        let (Schema, Body) = match self {
            Self::Start { Request } => ("AgentStartRequest", json!(Request)),
            Self::Continue { Agent, Request } => {
                Segment(Agent)?;
                ("AgentContinueRequest", json!(Request))
            }
            Self::Send { Agent, Request } => {
                Segment(Agent)?;
                ("AgentMessageRequest", json!(Request))
            }
            Self::Stop { Agent } => {
                Segment(Agent)?;
                return Ok(());
            }
            Self::Recover { Agent, Execution } => {
                Segment(Agent)?;
                Segment(Execution)?;
                return Ok(());
            }
            Self::Reconcile {
                Agent,
                Execution,
                Request,
            } => {
                Segment(Agent)?;
                Segment(Execution)?;
                ("AgentReconcileRequest", json!(Request))
            }
        };
        ArmillaryProtocol::ValidateDocument(Schema, &Body)
            .map_err(|Error| Failure::New("Argument.Request", Error))
    }
    pub fn Target(&self) -> Option<&str> {
        match self {
            Self::Start { .. } => None,
            Self::Continue { Agent, .. }
            | Self::Send { Agent, .. }
            | Self::Stop { Agent }
            | Self::Recover { Agent, .. }
            | Self::Reconcile { Agent, .. } => Some(Agent),
        }
    }
    pub fn Receipt(&self, Value: &Value, Session: &str) -> Result<()> {
        self.Validate()?;
        crate::ResponseIdentity::ValidateAgentResponse(
            self.Schema(),
            Value,
            Session,
            self.Target(),
            None,
        )?;
        // Only accepted intents carry a request digest.
        let Intent = match self {
            Self::Start { Request } => Some(json!({"Operation":"Start","Request":Request})),
            Self::Continue { Agent, Request } => {
                Some(json!({"Operation":"Continue","Agent":Agent,"Request":Request}))
            }
            Self::Send { .. }
            | Self::Stop { .. }
            | Self::Recover { .. }
            | Self::Reconcile { .. } => None,
        };
        if let Some(mut Body) = Intent {
            use sha2::{Digest, Sha256};
            // Runtime hashes sorted JSON objects, independent of optional
            // embedded-index features enabling serde_json/preserve_order.
            Body.sort_all_objects();
            let Digest = format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&Body).expect("JSON"))
            );
            if Value["RequestDigest"] != Digest {
                return Err(Failure::New(
                    "Protocol.Identity",
                    "Agent acceptance differs from submitted intent",
                ));
            }
        }
        if let Self::Send { Request, .. } = self
            && Value["Input"] != Request.Input
        {
            return Err(Failure::New(
                "Protocol.Identity",
                "Message receipt differs from submitted input",
            ));
        }
        if let Self::Recover { Execution, .. } | Self::Reconcile { Execution, .. } = self
            && Value["Id"] != *Execution
        {
            return Err(Failure::New(
                "Protocol.Identity",
                "Receipt belongs to another execution",
            ));
        }
        Ok(())
    }
    /// The remote call of this mutation: its route in `session` and its body.
    fn Call(&self, Session: &str) -> Result<(Endpoint, Option<Value>)> {
        let Session = ("SessionId", Identifier(Session));
        Ok(match self {
            Self::Start { Request } => (
                Operation::StartAgent.Endpoint(&[Session])?,
                Some(json!(Request)),
            ),
            Self::Continue { Agent, Request } => (
                Operation::ContinueAgent.Endpoint(&[Session, ("AgentId", Identifier(Agent))])?,
                Some(json!(Request)),
            ),
            Self::Send { Agent, Request } => (
                Operation::SendAgentMessage.Endpoint(&[Session, ("AgentId", Identifier(Agent))])?,
                Some(json!(Request)),
            ),
            Self::Stop { Agent } => (
                Operation::StopAgent.Endpoint(&[Session, ("AgentId", Identifier(Agent))])?,
                None,
            ),
            Self::Recover { Agent, Execution } => (
                Operation::RecoverAgent.Endpoint(&[
                    Session,
                    ("AgentId", Identifier(Agent)),
                    ("ExecutionId", Identifier(Execution)),
                ])?,
                None,
            ),
            Self::Reconcile {
                Agent,
                Execution,
                Request,
            } => (
                Operation::ReconcileAgent.Endpoint(&[
                    Session,
                    ("AgentId", Identifier(Agent)),
                    ("ExecutionId", Identifier(Execution)),
                ])?,
                Some(json!(Request)),
            ),
        })
    }
}
/// One resolved agent request and the identity its response must carry.
struct AgentCall {
    Agent: Option<String>,
    Execution: Option<String>,
    Endpoint: Endpoint,
    Body: Option<Value>,
    Key: Option<String>,
    Schema: &'static str,
    Mutation: Option<AgentMutation>,
}
impl AgentCommand {
    fn Session(&self) -> &str {
        match self {
            Self::List { Session }
            | Self::Get { Session, .. }
            | Self::Executions { Session, .. }
            | Self::Inbox { Session, .. }
            | Self::Execution { Session, .. }
            | Self::Activities { Session, .. }
            | Self::Transcript { Session, .. }
            | Self::Mutate { Session, .. }
            | Self::Approve { Session, .. } => Session,
        }
    }
    fn Call(self) -> Result<AgentCall> {
        let Owner = self.Session().to_owned();
        let Session = ("SessionId", Identifier(Owner.as_str()));
        let Read = |Agent: Option<String>,
                    Execution: Option<String>,
                    Endpoint: Endpoint,
                    Schema: &'static str| AgentCall {
            Agent,
            Execution,
            Endpoint,
            Body: None,
            Key: None,
            Schema,
            Mutation: None,
        };
        Ok(match self {
            Self::List { .. } => Read(
                None,
                None,
                Operation::ListAgents.Endpoint(&[Session])?,
                "AgentList",
            ),
            Self::Get { Agent, .. } => {
                let Endpoint =
                    Operation::GetAgent.Endpoint(&[Session, ("AgentId", Identifier(&Agent))])?;
                Read(Some(Agent), None, Endpoint, "AgentView")
            }
            Self::Executions { Agent, After, .. } => {
                let Endpoint = Operation::AgentExecutions
                    .Endpoint(&[Session, ("AgentId", Identifier(&Agent))])?
                    .With("After", After);
                Read(Some(Agent), None, Endpoint, "AgentExecutionPage")
            }
            Self::Inbox { Agent, After, .. } => {
                let Endpoint = Operation::AgentInbox
                    .Endpoint(&[Session, ("AgentId", Identifier(&Agent))])?
                    .With("After", After);
                Read(Some(Agent), None, Endpoint, "AgentInboxPage")
            }
            Self::Execution {
                Agent, Execution, ..
            } => {
                let Endpoint = Operation::GetAgentExecution.Endpoint(&[
                    Session,
                    ("AgentId", Identifier(&Agent)),
                    ("ExecutionId", Identifier(&Execution)),
                ])?;
                Read(Some(Agent), Some(Execution), Endpoint, "AgentExecution")
            }
            Self::Activities {
                Agent,
                Execution,
                After,
                ..
            } => {
                let Endpoint = Operation::AgentActivities
                    .Endpoint(&[
                        Session,
                        ("AgentId", Identifier(&Agent)),
                        ("ExecutionId", Identifier(&Execution)),
                    ])?
                    .With("After", After);
                Read(Some(Agent), Some(Execution), Endpoint, "AgentActivityPage")
            }
            Self::Transcript {
                Agent,
                Execution,
                After,
                ..
            } => {
                let Endpoint = Operation::AgentTranscript
                    .Endpoint(&[
                        Session,
                        ("AgentId", Identifier(&Agent)),
                        ("ExecutionId", Identifier(&Execution)),
                    ])?
                    .With("After", After);
                Read(
                    Some(Agent),
                    Some(Execution),
                    Endpoint,
                    "AgentTranscriptPage",
                )
            }
            Self::Mutate { Key, Mutation, .. } => {
                Mutation.Validate()?;
                let (Endpoint, Body) = Mutation.Call(&Owner)?;
                AgentCall {
                    Agent: Mutation.Target().map(str::to_owned),
                    Execution: None,
                    Endpoint,
                    Body,
                    Key: Some(Key),
                    Schema: Mutation.Schema(),
                    Mutation: Some(Mutation),
                }
            }
            Self::Approve {
                Agent,
                Execution,
                Id,
                Request,
                ..
            } => {
                let Endpoint = Operation::DecideAgentApproval.Endpoint(&[
                    Session,
                    ("AgentId", Identifier(&Agent)),
                    ("ExecutionId", Identifier(&Execution)),
                    ("ApprovalId", Identifier(&Id)),
                ])?;
                AgentCall {
                    Body: Some(json!(Request)),
                    ..Read(Some(Agent), Some(Execution), Endpoint, "AgentApprovalView")
                }
            }
        })
    }
    pub(super) async fn Remote(self, Client: &Transport::Client) -> Result<Value> {
        let Session = self.Session().to_owned();
        let Call = self.Call()?;
        let Value = Client
            .Json(&Call.Endpoint, Call.Body, Call.Key.as_deref(), None)
            .await?;
        crate::ResponseIdentity::ValidateAgentResponse(
            Call.Schema,
            &Value,
            &Session,
            Call.Agent.as_deref(),
            Call.Execution.as_deref(),
        )?;
        if let Some(Mutation) = Call.Mutation {
            Mutation.Receipt(&Value, &Session)?;
        }
        if Call.Schema == "AgentAcceptance" {
            let Agent = Value["AgentId"].as_str().expect("validated");
            let Execution = Value["ExecutionId"].as_str().expect("validated");
            let Owned = Client
                .Json(
                    &Operation::GetAgentExecution.Endpoint(&[
                        ("SessionId", Identifier(&Session)),
                        ("AgentId", Identifier(Agent)),
                        ("ExecutionId", Identifier(Execution)),
                    ])?,
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|mut Error| {
                    Error.Rejected = false;
                    Error
                })?;
            crate::ResponseIdentity::ValidateAgentResponse(
                "AgentExecution",
                &Owned,
                &Session,
                Some(Agent),
                Some(Execution),
            )?;
        }
        Ok(Value)
    }
    #[cfg(feature = "embedded")]
    pub(super) async fn Embedded(
        self,
        Host: &std::sync::Arc<ArmillaryHost::Host>,
    ) -> ArmillaryHost::Result<Value> {
        Ok(match self {
            Self::List { Session } => json!(Host.Agents(LocalOwner, &Session).await?),
            Self::Get { Session, Agent } => json!(Host.Agent(LocalOwner, &Session, &Agent).await?),
            Self::Executions {
                Session,
                Agent,
                After,
            } => json!(
                Host.AgentExecutions(LocalOwner, &Session, &Agent, After)
                    .await?
            ),
            Self::Inbox {
                Session,
                Agent,
                After,
            } => json!(Host.AgentInbox(LocalOwner, &Session, &Agent, After).await?),
            Self::Execution {
                Session,
                Agent,
                Execution,
            } => json!(
                Host.AgentExecution(LocalOwner, &Session, &Agent, &Execution)
                    .await?
            ),
            Self::Activities {
                Session,
                Agent,
                Execution,
                After,
            } => json!(
                Host.AgentActivities(LocalOwner, &Session, &Agent, &Execution, After)
                    .await?
            ),
            Self::Transcript {
                Session,
                Agent,
                Execution,
                After,
            } => json!(
                Host.AgentTranscript(LocalOwner, &Session, &Agent, &Execution, After)
                    .await?
            ),
            Self::Mutate {
                Session,
                Key,
                Mutation,
            } => match Mutation {
                AgentMutation::Start { Request } => {
                    json!(
                        Host.StartAgent(LocalOwner, &Session, &Key, &Request)
                            .await?
                    )
                }
                AgentMutation::Continue { Agent, Request } => {
                    json!(
                        Host.ContinueAgent(LocalOwner, &Session, &Agent, &Key, &Request)
                            .await?
                    )
                }
                AgentMutation::Send { Agent, Request } => json!(
                    Host.SendAgentMessage(LocalOwner, &Session, &Agent, &Key, &Request)
                        .await?
                ),
                AgentMutation::Stop { Agent } => {
                    json!(Host.StopAgent(LocalOwner, &Session, &Agent, &Key).await?)
                }
                AgentMutation::Recover { Agent, Execution } => json!(
                    Host.RecoverAgent(LocalOwner, &Session, &Agent, &Execution, &Key)
                        .await?
                ),
                AgentMutation::Reconcile {
                    Agent,
                    Execution,
                    Request,
                } => json!(
                    Host.ReconcileAgent(LocalOwner, &Session, &Agent, &Execution, &Key, &Request)
                        .await?
                ),
            },
            Self::Approve {
                Session,
                Agent,
                Execution,
                Id,
                Request,
            } => json!(
                Host.DecideAgentApproval(LocalOwner, &Session, &Agent, &Execution, &Id, &Request)
                    .await?
            ),
        })
    }
}
