use super::*;
use ArmillaryProtocol::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase", deny_unknown_fields)]
pub enum AgentMutation {
    Start {
        request: AgentStartRequest,
    },
    Continue {
        agent: String,
        request: AgentContinueRequest,
    },
    Send {
        agent: String,
        request: AgentMessageRequest,
    },
    Stop {
        agent: String,
    },
    Recover {
        agent: String,
        execution: String,
    },
    Reconcile {
        agent: String,
        execution: String,
        request: Box<AgentReconcileRequest>,
    },
}
#[derive(Clone, Debug)]
pub enum AgentCommand {
    List {
        session: String,
    },
    Get {
        session: String,
        agent: String,
    },
    Executions {
        session: String,
        agent: String,
        after: u64,
    },
    Inbox {
        session: String,
        agent: String,
        after: u64,
    },
    Execution {
        session: String,
        agent: String,
        execution: String,
    },
    Activities {
        session: String,
        agent: String,
        execution: String,
        after: u64,
    },
    Transcript {
        session: String,
        agent: String,
        execution: String,
        after: u64,
    },
    Mutate {
        session: String,
        key: String,
        mutation: AgentMutation,
    },
    Approve {
        session: String,
        agent: String,
        execution: String,
        id: String,
        request: ApprovalDecision,
    },
}
impl AgentMutation {
    pub fn schema(&self) -> &'static str {
        match self {
            Self::Start { .. } | Self::Continue { .. } => "AgentAcceptance",
            Self::Send { .. } => "AgentInboxMessage",
            Self::Stop { .. } => "AgentView",
            _ => "AgentExecution",
        }
    }
    pub fn validate(&self) -> Result<()> {
        let (schema, body) = match self {
            Self::Start { request } => ("AgentStartRequest", json!(request)),
            Self::Continue { agent, request } => {
                segment(agent)?;
                ("AgentContinueRequest", json!(request))
            }
            Self::Send { agent, request } => {
                segment(agent)?;
                ("AgentMessageRequest", json!(request))
            }
            Self::Stop { agent } => {
                segment(agent)?;
                return Ok(());
            }
            Self::Recover { agent, execution } => {
                segment(agent)?;
                segment(execution)?;
                return Ok(());
            }
            Self::Reconcile {
                agent,
                execution,
                request,
            } => {
                segment(agent)?;
                segment(execution)?;
                ("AgentReconcileRequest", json!(request))
            }
        };
        ArmillaryProtocol::ValidateDocument(schema, &body)
            .map_err(|error| Failure::new("argument.request", error))
    }
    pub fn target(&self) -> Option<&str> {
        match self {
            Self::Start { .. } => None,
            Self::Continue { agent, .. }
            | Self::Send { agent, .. }
            | Self::Stop { agent }
            | Self::Recover { agent, .. }
            | Self::Reconcile { agent, .. } => Some(agent),
        }
    }
    pub fn receipt(&self, value: &Value, session: &str) -> Result<()> {
        self.validate()?;
        crate::ResponseIdentity::ValidateAgentResponse(self.schema(), value, session, self.target(), None)?;
        // Only accepted intents carry a request digest.
        let intent = match self {
            Self::Start { request } => Some(json!({"operation":"start","request":request})),
            Self::Continue { agent, request } => {
                Some(json!({"operation":"continue","agent":agent,"request":request}))
            }
            Self::Send { .. }
            | Self::Stop { .. }
            | Self::Recover { .. }
            | Self::Reconcile { .. } => None,
        };
        if let Some(mut body) = intent {
            use sha2::{Digest, Sha256};
            // Runtime hashes sorted JSON objects, independent of optional
            // embedded-index features enabling serde_json/preserve_order.
            body.sort_all_objects();
            let digest = format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&body).expect("JSON"))
            );
            if value["requestDigest"] != digest {
                return Err(Failure::new(
                    "protocol.identity",
                    "Agent acceptance differs from submitted intent",
                ));
            }
        }
        if let Self::Send { request, .. } = self
            && value["input"] != request.input
        {
            return Err(Failure::new(
                "protocol.identity",
                "Message receipt differs from submitted input",
            ));
        }
        if let Self::Recover { execution, .. } | Self::Reconcile { execution, .. } = self
            && value["id"] != *execution
        {
            return Err(Failure::new(
                "protocol.identity",
                "Receipt belongs to another execution",
            ));
        }
        Ok(())
    }
    /// The remote call of this mutation: its route in `session` and its body.
    fn call(&self, session: &str) -> Result<(Endpoint, Option<Value>)> {
        let session = ("sessionId", Identifier(session));
        Ok(match self {
            Self::Start { request } => (
                Operation::StartAgent.endpoint(&[session])?,
                Some(json!(request)),
            ),
            Self::Continue { agent, request } => (
                Operation::ContinueAgent.endpoint(&[session, ("agentId", Identifier(agent))])?,
                Some(json!(request)),
            ),
            Self::Send { agent, request } => (
                Operation::SendAgentMessage.endpoint(&[session, ("agentId", Identifier(agent))])?,
                Some(json!(request)),
            ),
            Self::Stop { agent } => (
                Operation::StopAgent.endpoint(&[session, ("agentId", Identifier(agent))])?,
                None,
            ),
            Self::Recover { agent, execution } => (
                Operation::RecoverAgent.endpoint(&[
                    session,
                    ("agentId", Identifier(agent)),
                    ("executionId", Identifier(execution)),
                ])?,
                None,
            ),
            Self::Reconcile {
                agent,
                execution,
                request,
            } => (
                Operation::ReconcileAgent.endpoint(&[
                    session,
                    ("agentId", Identifier(agent)),
                    ("executionId", Identifier(execution)),
                ])?,
                Some(json!(request)),
            ),
        })
    }
}
/// One resolved agent request and the identity its response must carry.
struct AgentCall {
    agent: Option<String>,
    execution: Option<String>,
    endpoint: Endpoint,
    body: Option<Value>,
    key: Option<String>,
    schema: &'static str,
    mutation: Option<AgentMutation>,
}
impl AgentCommand {
    fn session(&self) -> &str {
        match self {
            Self::List { session }
            | Self::Get { session, .. }
            | Self::Executions { session, .. }
            | Self::Inbox { session, .. }
            | Self::Execution { session, .. }
            | Self::Activities { session, .. }
            | Self::Transcript { session, .. }
            | Self::Mutate { session, .. }
            | Self::Approve { session, .. } => session,
        }
    }
    fn call(self) -> Result<AgentCall> {
        let owner = self.session().to_owned();
        let session = ("sessionId", Identifier(owner.as_str()));
        let read = |agent: Option<String>,
                    execution: Option<String>,
                    endpoint: Endpoint,
                    schema: &'static str| AgentCall {
            agent,
            execution,
            endpoint,
            body: None,
            key: None,
            schema,
            mutation: None,
        };
        Ok(match self {
            Self::List { .. } => read(
                None,
                None,
                Operation::ListAgents.endpoint(&[session])?,
                "AgentList",
            ),
            Self::Get { agent, .. } => {
                let endpoint =
                    Operation::GetAgent.endpoint(&[session, ("agentId", Identifier(&agent))])?;
                read(Some(agent), None, endpoint, "AgentView")
            }
            Self::Executions { agent, after, .. } => {
                let endpoint = Operation::AgentExecutions
                    .endpoint(&[session, ("agentId", Identifier(&agent))])?
                    .with("after", after);
                read(Some(agent), None, endpoint, "AgentExecutionPage")
            }
            Self::Inbox { agent, after, .. } => {
                let endpoint = Operation::AgentInbox
                    .endpoint(&[session, ("agentId", Identifier(&agent))])?
                    .with("after", after);
                read(Some(agent), None, endpoint, "AgentInboxPage")
            }
            Self::Execution {
                agent, execution, ..
            } => {
                let endpoint = Operation::GetAgentExecution.endpoint(&[
                    session,
                    ("agentId", Identifier(&agent)),
                    ("executionId", Identifier(&execution)),
                ])?;
                read(Some(agent), Some(execution), endpoint, "AgentExecution")
            }
            Self::Activities {
                agent,
                execution,
                after,
                ..
            } => {
                let endpoint = Operation::AgentActivities
                    .endpoint(&[
                        session,
                        ("agentId", Identifier(&agent)),
                        ("executionId", Identifier(&execution)),
                    ])?
                    .with("after", after);
                read(Some(agent), Some(execution), endpoint, "AgentActivityPage")
            }
            Self::Transcript {
                agent,
                execution,
                after,
                ..
            } => {
                let endpoint = Operation::AgentTranscript
                    .endpoint(&[
                        session,
                        ("agentId", Identifier(&agent)),
                        ("executionId", Identifier(&execution)),
                    ])?
                    .with("after", after);
                read(
                    Some(agent),
                    Some(execution),
                    endpoint,
                    "AgentTranscriptPage",
                )
            }
            Self::Mutate { key, mutation, .. } => {
                mutation.validate()?;
                let (endpoint, body) = mutation.call(&owner)?;
                AgentCall {
                    agent: mutation.target().map(str::to_owned),
                    execution: None,
                    endpoint,
                    body,
                    key: Some(key),
                    schema: mutation.schema(),
                    mutation: Some(mutation),
                }
            }
            Self::Approve {
                agent,
                execution,
                id,
                request,
                ..
            } => {
                let endpoint = Operation::DecideAgentApproval.endpoint(&[
                    session,
                    ("agentId", Identifier(&agent)),
                    ("executionId", Identifier(&execution)),
                    ("approvalId", Identifier(&id)),
                ])?;
                AgentCall {
                    body: Some(json!(request)),
                    ..read(Some(agent), Some(execution), endpoint, "AgentApprovalView")
                }
            }
        })
    }
    pub(super) async fn remote(self, client: &Transport::Client) -> Result<Value> {
        let session = self.session().to_owned();
        let call = self.call()?;
        let value = client
            .json(&call.endpoint, call.body, call.key.as_deref(), None)
            .await?;
        crate::ResponseIdentity::ValidateAgentResponse(
            call.schema,
            &value,
            &session,
            call.agent.as_deref(),
            call.execution.as_deref(),
        )?;
        if let Some(mutation) = call.mutation {
            mutation.receipt(&value, &session)?;
        }
        if call.schema == "AgentAcceptance" {
            let agent = value["agentId"].as_str().expect("validated");
            let execution = value["executionId"].as_str().expect("validated");
            let owned = client
                .json(
                    &Operation::GetAgentExecution.endpoint(&[
                        ("sessionId", Identifier(&session)),
                        ("agentId", Identifier(agent)),
                        ("executionId", Identifier(execution)),
                    ])?,
                    None,
                    None,
                    None,
                )
                .await
                .map_err(|mut error| {
                    error.rejected = false;
                    error
                })?;
            crate::ResponseIdentity::ValidateAgentResponse(
                "AgentExecution",
                &owned,
                &session,
                Some(agent),
                Some(execution),
            )?;
        }
        Ok(value)
    }
    #[cfg(feature = "embedded")]
    pub(super) async fn embedded(
        self,
        host: &std::sync::Arc<ArmillaryHost::Host>,
    ) -> ArmillaryHost::Result<Value> {
        Ok(match self {
            Self::List { session } => json!(host.agents(OWNER, &session).await?),
            Self::Get { session, agent } => json!(host.agent(OWNER, &session, &agent).await?),
            Self::Executions {
                session,
                agent,
                after,
            } => json!(host.agentExecutions(OWNER, &session, &agent, after).await?),
            Self::Inbox {
                session,
                agent,
                after,
            } => json!(host.agentInbox(OWNER, &session, &agent, after).await?),
            Self::Execution {
                session,
                agent,
                execution,
            } => json!(
                host.agentExecution(OWNER, &session, &agent, &execution)
                    .await?
            ),
            Self::Activities {
                session,
                agent,
                execution,
                after,
            } => json!(
                host.agentActivities(OWNER, &session, &agent, &execution, after)
                    .await?
            ),
            Self::Transcript {
                session,
                agent,
                execution,
                after,
            } => json!(
                host.agentTranscript(OWNER, &session, &agent, &execution, after)
                    .await?
            ),
            Self::Mutate {
                session,
                key,
                mutation,
            } => match mutation {
                AgentMutation::Start { request } => {
                    json!(host.startAgent(OWNER, &session, &key, &request).await?)
                }
                AgentMutation::Continue { agent, request } => {
                    json!(
                        host.continueAgent(OWNER, &session, &agent, &key, &request)
                            .await?
                    )
                }
                AgentMutation::Send { agent, request } => json!(
                    host.sendAgentMessage(OWNER, &session, &agent, &key, &request)
                        .await?
                ),
                AgentMutation::Stop { agent } => {
                    json!(host.stopAgent(OWNER, &session, &agent, &key).await?)
                }
                AgentMutation::Recover { agent, execution } => json!(
                    host.recoverAgent(OWNER, &session, &agent, &execution, &key)
                        .await?
                ),
                AgentMutation::Reconcile {
                    agent,
                    execution,
                    request,
                } => json!(
                    host.reconcileAgent(OWNER, &session, &agent, &execution, &key, &request)
                        .await?
                ),
            },
            Self::Approve {
                session,
                agent,
                execution,
                id,
                request,
            } => json!(
                host.decideAgentApproval(OWNER, &session, &agent, &execution, &id, &request)
                    .await?
            ),
        })
    }
}
