use super::*;
use crate::{
    Agents::{AgentSubmission, Directory},
    Ports::{AgentCommand, AgentMutation},
};
impl App {
    pub(super) fn AgentPending(&self, Session: &str) -> Result<bool> {
        Ok(AgentSubmission::Open(&Directory()?, &self.Scope, Session)?
            .Pending()?
            .is_some())
    }
    pub(super) fn AgentQuery(&mut self, Operation: AgentCommand) {
        self.Dialog = Dialog::Agents;
        self.DialogScroll = 0;
        self.AgentQuery = if matches!(Operation, AgentCommand::Approve { .. }) {
            None
        } else {
            Some(Operation.clone())
        };
        if let Some(Session) = &self.Session {
            self.Spawn(
                Request::Agents(Session.clone()),
                Command::Agent(Box::new(Operation)),
            );
        }
    }
    pub(super) fn RefreshAgents(&mut self) {
        if !self.Jobs.is_empty() || !matches!(self.Dialog, Dialog::Agents) {
            return;
        }
        if let (Some(Session), Some(Query)) = (self.Session.clone(), self.AgentQuery.clone()) {
            self.Spawn(Request::Agents(Session), Command::Agent(Box::new(Query)));
        }
    }
    pub(super) fn MutateAgent(&mut self, Mutation: Option<AgentMutation>) -> Result<()> {
        let Session = self
            .Session
            .clone()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))?;
        self.Persist()?;
        let Submission = AgentSubmission::Open(&Directory()?, &self.Scope, &Session)?;
        let Original = Mutation.as_ref().map(|_| self.Editor.Buffer.Text.clone());
        let Pending = if let Some(Request) = Mutation {
            Submission.Prepare(Request, None)?
        } else {
            Submission
                .Pending()?
                .ok_or_else(|| Failure::New("Submission.Empty", "No pending Agent operation"))?
        };
        self.Pending = true;
        self.Submitting = true;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::AgentChanged(Session, Original),
                Result: Submission.Submit(&Client, &Pending).await,
            }
        });
        Ok(())
    }
    pub(super) fn AgentReply(&mut self, Request: Request, Value: Value) -> Result<()> {
        match Request {
            Request::Agents(Session) if self.Session.as_deref() == Some(&Session) => {
                self.AgentView = Some(Value)
            }
            Request::AgentChanged(Session, Original)
                if self.Session.as_deref() == Some(&Session) =>
            {
                if Original.as_deref() == Some(self.Editor.Buffer.Text.as_str()) {
                    self.Editor.Replace(String::new());
                    self.Persist()?;
                }
                self.AgentView = Some(Value);
                self.Dialog = Dialog::Agents;
                self.DialogScroll = 0;
                self.AgentQuery = Some(AgentCommand::List { Session });
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn AgentTextCommand(&mut self, Text: &str) -> Result<bool> {
        let Args: Vec<_> = Text.split_whitespace().collect();
        let Some(("/agent", Args)) = Args.split_first().map(|(Noun, Rest)| (*Noun, Rest)) else {
            return Ok(false);
        };
        let Session = self
            .Session
            .clone()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))?;
        let Cursor = |After: Option<&&str>| {
            After.map_or(Ok(0), |After| {
                After
                    .parse()
                    .map_err(|_| Failure::New("Argument.Cursor", "Invalid cursor"))
            })
        };
        let Query = match Args {
            ["List"] => AgentCommand::List { Session },
            ["Get", Agent] => AgentCommand::Get {
                Session,
                Agent: (*Agent).into(),
            },
            ["Activities", Agent, Execution] | ["Activities", Agent, Execution, _] => {
                AgentCommand::Activities {
                    Session,
                    Agent: (*Agent).into(),
                    Execution: (*Execution).into(),
                    After: Cursor(Args.get(3))?,
                }
            }
            ["Executions", Agent] | ["Executions", Agent, _] => AgentCommand::Executions {
                Session,
                Agent: (*Agent).into(),
                After: Cursor(Args.get(2))?,
            },
            ["Inbox", Agent] | ["Inbox", Agent, _] => AgentCommand::Inbox {
                Session,
                Agent: (*Agent).into(),
                After: Cursor(Args.get(2))?,
            },
            ["Transcript", Agent, Execution] | ["Transcript", Agent, Execution, _] => {
                AgentCommand::Transcript {
                    Session,
                    Agent: (*Agent).into(),
                    Execution: (*Execution).into(),
                    After: Cursor(Args.get(3))?,
                }
            }
            ["Decide", Agent, Execution, Id, Decision, ..] if Args.len() <= 6 => {
                AgentCommand::Approve {
                    Session,
                    Agent: (*Agent).into(),
                    Execution: (*Execution).into(),
                    Id: (*Id).into(),
                    Request: ArmillaryProtocol::ApprovalDecision {
                        Decision: (*Decision).into(),
                        PreviewDigest: Args.get(5).map(|Digest| (*Digest).into()),
                        Remember: None,
                        Answers: None,
                    },
                }
            }
            _ => {
                self.AgentMutationCommand(Text, Args)?;
                return Ok(true);
            }
        };
        self.AgentQuery(Query);
        self.ConsumeCommand(Text)?;
        Ok(true)
    }
    fn AgentMutationCommand(&mut self, Text: &str, Args: &[&str]) -> Result<()> {
        let Mutation = match Args {
            ["Start", ..] if Args.len() > 1 => Some(crate::Agents::Mutation(
                "Start",
                "",
                "",
                Remainder(Text, &["/agent", "Start"]).as_bytes(),
            )?),
            [Verb @ ("Continue" | "Send"), Agent, ..] if Args.len() > 2 => {
                Some(crate::Agents::Mutation(
                    Verb,
                    Agent,
                    "",
                    Remainder(Text, &["/agent", *Verb, *Agent]).as_bytes(),
                )?)
            }
            ["Stop", Agent] => Some(AgentMutation::Stop {
                Agent: (*Agent).into(),
            }),
            ["Recover", Agent, Execution] => Some(AgentMutation::Recover {
                Agent: (*Agent).into(),
                Execution: (*Execution).into(),
            }),
            ["Reconcile", Agent, Execution, ..] if Args.len() > 3 => Some(crate::Agents::Mutation(
                "Reconcile",
                Agent,
                Execution,
                Remainder(Text, &["/agent", "Reconcile", *Agent, *Execution]).as_bytes(),
            )?),
            ["Retry"] => None,
            _ => return Err(Failure::New("Argument.Command", "Invalid Agent command")),
        };
        self.MutateAgent(Mutation)
    }
}
