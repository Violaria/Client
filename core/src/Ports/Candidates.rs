use super::*;
use ArmillaryProtocol::*;

#[derive(Clone, Debug)]
pub enum CandidateCommand {
    List {
        Session: String,
        After: u64,
    },
    Get {
        Session: String,
        Attempt: String,
    },
    Choose {
        Session: String,
        Attempt: String,
        Decision: ModelCandidateDecision,
    },
    Recover {
        Session: String,
        Run: String,
        Key: String,
        Request: RunCandidateRecoveryRequest,
    },
}
impl CandidateCommand {
    pub(super) async fn Remote(self, Client: &Transport::Client) -> Result<Value> {
        let (Endpoint, Body, Key, Schema) = match &self {
            Self::List { Session, After } => (
                Operation::ModelSelections
                    .Endpoint(&[("SessionId", Identifier(Session))])?
                    .With("After", After),
                None,
                None,
                "ModelSelectionPage",
            ),
            Self::Get { Session, Attempt } => (
                Operation::ModelSelection.Endpoint(&[
                    ("SessionId", Identifier(Session)),
                    ("AttemptId", PathValue::Attempt(Attempt)),
                ])?,
                None,
                None,
                "ModelSelectionDetail",
            ),
            Self::Choose {
                Session,
                Attempt,
                Decision,
            } => (
                Operation::ChooseModelCandidate.Endpoint(&[
                    ("SessionId", Identifier(Session)),
                    ("AttemptId", PathValue::Attempt(Attempt)),
                ])?,
                Some(json!(Decision)),
                None,
                "ModelSelectionSummary",
            ),
            Self::Recover {
                Session,
                Run,
                Key,
                Request,
            } => (
                Operation::RecoverRunCandidates.Endpoint(&[
                    ("SessionId", Identifier(Session)),
                    ("RunId", Identifier(Run)),
                ])?,
                Some(json!(Request)),
                Some(Key.as_str()),
                "RunView",
            ),
        };
        let Value = Client.Json(&Endpoint, Body, Key, None).await?;
        self.ValidateResponse(Schema, &Value)?;
        Ok(Value)
    }
    pub fn ValidateResponse(&self, Schema: &str, Value: &Value) -> Result<()> {
        ValidateDocument(Schema, Value).map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        let Scoped = |Item: &Value, Session: &str, Attempt: Option<&str>| {
            Item["Owner"]["SessionId"] == Session
                && Attempt.is_none_or(|AttemptId| Item["AttemptId"] == AttemptId)
        };
        let Valid = match self {
            Self::List { Session, After } => {
                let Items = crate::Wire::Items(Value, "Items")?;
                let mut Previous = *After;
                let mut Ordered = true;
                for Item in Items {
                    let Sequence = crate::Wire::Number(Item, "Sequence")?;
                    Ordered &= Scoped(Item, Session, None) && Sequence > Previous;
                    Previous = Sequence;
                }
                Ordered
                    && Value["NextSequence"]
                        .as_u64()
                        .is_none_or(|Next| !Items.is_empty() && Next == Previous)
            }
            Self::Get { Session, Attempt } => Scoped(&Value["Selection"], Session, Some(Attempt)),
            Self::Choose {
                Session,
                Attempt,
                Decision,
            } => {
                Scoped(Value, Session, Some(Attempt))
                    && Value["ResultDigest"] == Decision.ResultDigest
                    && Value["CandidateId"] == Decision.CandidateId
            }
            Self::Recover { Session, Run, .. } => {
                Value["SessionId"] == *Session && Value["Id"] == *Run
            }
        };
        if !Valid {
            return Err(Failure::New(
                "Protocol.Identity",
                "Candidate response differs from the requested execution or decision",
            ));
        }
        Ok(())
    }
    #[cfg(feature = "embedded")]
    pub(super) async fn Embedded(
        self,
        Host: &std::sync::Arc<ArmillaryHost::Host>,
    ) -> ArmillaryHost::Result<Value> {
        Ok(match self {
            Self::List { Session, After } => {
                json!(
                    Host.ModelCandidateSelections(LocalOwner, &Session, After)
                        .await?
                )
            }
            Self::Get { Session, Attempt } => {
                json!(
                    Host.ModelCandidateDetail(LocalOwner, &Session, &Attempt)
                        .await?
                )
            }
            Self::Choose {
                Session,
                Attempt,
                Decision,
            } => json!(
                Host.DecideModelCandidate(LocalOwner, &Session, &Attempt, &Decision)
                    .await?
            ),
            Self::Recover {
                Session,
                Run,
                Key,
                Request,
            } => json!(
                Host.RecoverRunCandidates(LocalOwner, &Session, &Run, &Key, &Request)
                    .await?
            ),
        })
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn RemoteCandidatePathsPreserveCompositeAttemptIds() {
        let Attempt = format!("sampling:{}:1", "A".repeat(64));
        let Digest = "B".repeat(64);
        let Summary = json!({"Sequence":1,"AttemptId":Attempt,"ResultId":"result","ResultDigest":Digest,"Owner":{"Kind":"Run","SessionId":"Session","RunId":"Run"},"Policy":{"Kind":"Manual"},"CandidateId":"choice-1"});
        let Detail = json!({"Selection":Summary,"OutputTokens":10,"Candidates":[{"Id":"choice-1","Index":1,"Blocks":[{"Kind":"Text","Text":"Selected"}]}]});
        let Root = tempfile::tempdir().unwrap();
        let Token = Root.path().join("token");
        crate::Durable::ReplaceFile(&Token, b"test-token").unwrap();
        let Listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let Client = Transport::Client::New(
            &format!("http://{}", Listener.local_addr().unwrap()),
            &Token,
        )
        .await
        .unwrap();
        let Encoded = Attempt.replace(':', "%3A");
        let Server = tokio::spawn(async move {
            for (Method, Suffix, Value) in [("GET", "", Detail), ("POST", "/choose", Summary)] {
                let (mut Socket, _) = Listener.accept().await.unwrap();
                let mut Bytes = vec![];
                loop {
                    let mut Buffer = [0; 4096];
                    let Count = Socket.read(&mut Buffer).await.unwrap();
                    assert!(Count > 0);
                    Bytes.extend_from_slice(&Buffer[..Count]);
                    if let Some(End) = Bytes.windows(4).position(|Window| Window == b"\r\n\r\n") {
                        let Headers = String::from_utf8_lossy(&Bytes[..End]);
                        assert!(Headers.starts_with(&format!("{Method} /Api/V3/Sessions/Session/ModelSelections/{Encoded}{Suffix} HTTP/1.1\r\n")));
                        let Length = Headers
                            .lines()
                            .find_map(|Line| {
                                Line.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|Text| Text.trim().parse::<usize>().unwrap())
                            })
                            // A request without the header has no body.
                            .unwrap_or(0);
                        if Bytes.len() >= End + 4 + Length {
                            break;
                        }
                    }
                }
                let Body = Value.to_string();
                Socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{Body}",Body.len()).as_bytes()).await.unwrap();
            }
        });
        CandidateCommand::Get {
            Session: "Session".into(),
            Attempt: Attempt.clone(),
        }
        .Remote(&Client)
        .await
        .unwrap();
        CandidateCommand::Choose {
            Session: "Session".into(),
            Attempt,
            Decision: ModelCandidateDecision {
                ResultDigest: Digest,
                CandidateId: "choice-1".into(),
            },
        }
        .Remote(&Client)
        .await
        .unwrap();
        Server.await.unwrap();
    }
}
