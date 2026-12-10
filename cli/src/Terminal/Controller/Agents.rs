use super::*;
use crate::{
    Agents::{AgentSubmission, directory},
    Ports::{AgentCommand, AgentMutation},
};
impl App {
    pub(super) fn agentPending(&self, session: &str) -> Result<bool> {
        Ok(AgentSubmission::open(&directory()?, &self.scope, session)?
            .pending()?
            .is_some())
    }
    pub(super) fn agentQuery(&mut self, operation: AgentCommand) {
        self.dialog = Dialog::Agents;
        self.dialogScroll = 0;
        self.agentQuery = if matches!(operation, AgentCommand::Approve { .. }) {
            None
        } else {
            Some(operation.clone())
        };
        if let Some(session) = &self.session {
            self.spawn(
                Request::Agents(session.clone()),
                Command::Agent(Box::new(operation)),
            );
        }
    }
    pub(super) fn refreshAgents(&mut self) {
        if !self.jobs.is_empty() || !matches!(self.dialog, Dialog::Agents) {
            return;
        }
        if let (Some(session), Some(query)) = (self.session.clone(), self.agentQuery.clone()) {
            self.spawn(Request::Agents(session), Command::Agent(Box::new(query)));
        }
    }
    pub(super) fn mutateAgent(&mut self, mutation: Option<AgentMutation>) -> Result<()> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"))?;
        self.persist()?;
        let submission = AgentSubmission::open(&directory()?, &self.scope, &session)?;
        let original = mutation.as_ref().map(|_| self.editor.buffer.text.clone());
        let pending = if let Some(request) = mutation {
            submission.prepare(request, None)?
        } else {
            submission
                .pending()?
                .ok_or_else(|| Failure::new("submission.empty", "No pending Agent operation"))?
        };
        self.pending = true;
        let client = self.client.clone();
        self.jobs.spawn(async move {
            Reply {
                request: Request::AgentChanged(session, original),
                result: submission.submit(&client, &pending).await,
            }
        });
        Ok(())
    }
    pub(super) fn agentReply(&mut self, request: Request, value: Value) -> Result<()> {
        match request {
            Request::Agents(session) if self.session.as_deref() == Some(&session) => {
                self.agentView = Some(value)
            }
            Request::AgentChanged(session, original)
                if self.session.as_deref() == Some(&session) =>
            {
                if original.as_deref() == Some(self.editor.buffer.text.as_str()) {
                    self.editor.replace(String::new());
                    self.persist()?;
                }
                self.agentView = Some(value);
                self.dialog = Dialog::Agents;
                self.dialogScroll = 0;
                self.agentQuery = Some(AgentCommand::List { session });
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn agentTextCommand(&mut self, text: &str) -> Result<bool> {
        let args: Vec<_> = text.split_whitespace().collect();
        let Some(("/agent", args)) = args.split_first().map(|(noun, rest)| (*noun, rest)) else {
            return Ok(false);
        };
        let session = self
            .session
            .clone()
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"))?;
        let cursor = |after: Option<&&str>| {
            after.map_or(Ok(0), |after| {
                after
                    .parse()
                    .map_err(|_| Failure::new("argument.cursor", "Invalid cursor"))
            })
        };
        let query = match args {
            ["list"] => AgentCommand::List { session },
            ["get", agent] => AgentCommand::Get {
                session,
                agent: (*agent).into(),
            },
            ["activities", agent, execution] | ["activities", agent, execution, _] => {
                AgentCommand::Activities {
                    session,
                    agent: (*agent).into(),
                    execution: (*execution).into(),
                    after: cursor(args.get(3))?,
                }
            }
            ["executions", agent] | ["executions", agent, _] => AgentCommand::Executions {
                session,
                agent: (*agent).into(),
                after: cursor(args.get(2))?,
            },
            ["inbox", agent] | ["inbox", agent, _] => AgentCommand::Inbox {
                session,
                agent: (*agent).into(),
                after: cursor(args.get(2))?,
            },
            ["transcript", agent, execution] | ["transcript", agent, execution, _] => {
                AgentCommand::Transcript {
                    session,
                    agent: (*agent).into(),
                    execution: (*execution).into(),
                    after: cursor(args.get(3))?,
                }
            }
            ["decide", agent, execution, id, decision, ..] if args.len() <= 6 => {
                AgentCommand::Approve {
                    session,
                    agent: (*agent).into(),
                    execution: (*execution).into(),
                    id: (*id).into(),
                    request: ArmillaryProtocol::ApprovalDecision {
                        decision: (*decision).into(),
                        previewDigest: args.get(5).map(|digest| (*digest).into()),
                        remember: None,
                        answers: None,
                    },
                }
            }
            _ => {
                self.agentMutationCommand(text, args)?;
                return Ok(true);
            }
        };
        self.agentQuery(query);
        self.consumeCommand(text)?;
        Ok(true)
    }
    fn agentMutationCommand(&mut self, text: &str, args: &[&str]) -> Result<()> {
        let mutation = match args {
            ["start", ..] if args.len() > 1 => Some(crate::Agents::mutation(
                "start",
                "",
                "",
                remainder(text, &["/agent", "start"]).as_bytes(),
            )?),
            [verb @ ("continue" | "send"), agent, ..] if args.len() > 2 => {
                Some(crate::Agents::mutation(
                    verb,
                    agent,
                    "",
                    remainder(text, &["/agent", *verb, *agent]).as_bytes(),
                )?)
            }
            ["stop", agent] => Some(AgentMutation::Stop {
                agent: (*agent).into(),
            }),
            ["recover", agent, execution] => Some(AgentMutation::Recover {
                agent: (*agent).into(),
                execution: (*execution).into(),
            }),
            ["reconcile", agent, execution, ..] if args.len() > 3 => Some(crate::Agents::mutation(
                "reconcile",
                agent,
                execution,
                remainder(text, &["/agent", "reconcile", *agent, *execution]).as_bytes(),
            )?),
            ["retry"] => None,
            _ => return Err(Failure::new("argument.command", "Invalid Agent command")),
        };
        self.mutateAgent(mutation)
    }
}
