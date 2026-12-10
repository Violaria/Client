use super::*;
use armillaryProtocol::*;

#[derive(Clone, Debug)]
pub enum CandidateCommand {
    List {
        session: String,
        after: u64,
    },
    Get {
        session: String,
        attempt: String,
    },
    Choose {
        session: String,
        attempt: String,
        decision: ModelCandidateDecision,
    },
    Recover {
        session: String,
        run: String,
        key: String,
        request: RunCandidateRecoveryRequest,
    },
}
impl CandidateCommand {
    pub(super) async fn remote(self, client: &transport::Client) -> Result<Value> {
        let (endpoint, body, key, schema) = match &self {
            Self::List { session, after } => (
                Operation::ModelSelections
                    .endpoint(&[("sessionId", Identifier(session))])?
                    .with("after", after),
                None,
                None,
                "ModelSelectionPage",
            ),
            Self::Get { session, attempt } => (
                Operation::ModelSelection.endpoint(&[
                    ("sessionId", Identifier(session)),
                    ("attemptId", PathValue::Attempt(attempt)),
                ])?,
                None,
                None,
                "ModelSelectionDetail",
            ),
            Self::Choose {
                session,
                attempt,
                decision,
            } => (
                Operation::ChooseModelCandidate.endpoint(&[
                    ("sessionId", Identifier(session)),
                    ("attemptId", PathValue::Attempt(attempt)),
                ])?,
                Some(json!(decision)),
                None,
                "ModelSelectionSummary",
            ),
            Self::Recover {
                session,
                run,
                key,
                request,
            } => (
                Operation::RecoverRunCandidates.endpoint(&[
                    ("sessionId", Identifier(session)),
                    ("runId", Identifier(run)),
                ])?,
                Some(json!(request)),
                Some(key.as_str()),
                "RunView",
            ),
        };
        let value = client.json(&endpoint, body, key, None).await?;
        self.validateResponse(schema, &value)?;
        Ok(value)
    }
    pub(crate) fn validateResponse(&self, schema: &str, value: &Value) -> Result<()> {
        validate(schema, value).map_err(|error| Failure::new("protocol.invalid", error))?;
        let scoped = |item: &Value, session: &str, attempt: Option<&str>| {
            item["owner"]["sessionId"] == session
                && attempt.is_none_or(|attemptId| item["attemptId"] == attemptId)
        };
        let valid = match self {
            Self::List { session, after } => {
                let items = crate::wire::items(value, "items")?;
                let mut previous = *after;
                let mut ordered = true;
                for item in items {
                    let sequence = crate::wire::number(item, "sequence")?;
                    ordered &= scoped(item, session, None) && sequence > previous;
                    previous = sequence;
                }
                ordered
                    && value["nextSequence"]
                        .as_u64()
                        .is_none_or(|next| !items.is_empty() && next == previous)
            }
            Self::Get { session, attempt } => scoped(&value["selection"], session, Some(attempt)),
            Self::Choose {
                session,
                attempt,
                decision,
            } => {
                scoped(value, session, Some(attempt))
                    && value["resultDigest"] == decision.resultDigest
                    && value["candidateId"] == decision.candidateId
            }
            Self::Recover { session, run, .. } => {
                value["sessionId"] == *session && value["id"] == *run
            }
        };
        if !valid {
            return Err(Failure::new(
                "protocol.identity",
                "Candidate response differs from the requested execution or decision",
            ));
        }
        Ok(())
    }
    #[cfg(feature = "embedded")]
    pub(super) async fn embedded(
        self,
        host: &std::sync::Arc<armillaryHost::Host>,
    ) -> armillaryHost::Result<Value> {
        Ok(match self {
            Self::List { session, after } => {
                json!(
                    host.modelCandidateSelections(OWNER, &session, after)
                        .await?
                )
            }
            Self::Get { session, attempt } => {
                json!(host.modelCandidateDetail(OWNER, &session, &attempt).await?)
            }
            Self::Choose {
                session,
                attempt,
                decision,
            } => json!(
                host.decideModelCandidate(OWNER, &session, &attempt, &decision)
                    .await?
            ),
            Self::Recover {
                session,
                run,
                key,
                request,
            } => json!(
                host.recoverRunCandidates(OWNER, &session, &run, &key, &request)
                    .await?
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn remoteCandidatePathsPreserveCompositeAttemptIds() {
        let attempt = format!("sampling:{}:1", "a".repeat(64));
        let digest = "b".repeat(64);
        let summary = json!({"sequence":1,"attemptId":attempt,"resultId":"result","resultDigest":digest,"owner":{"kind":"run","sessionId":"session","runId":"run"},"policy":{"kind":"manual"},"candidateId":"choice-1"});
        let detail = json!({"selection":summary,"outputTokens":10,"candidates":[{"id":"choice-1","index":1,"blocks":[{"kind":"text","text":"selected"}]}]});
        let root = tempfile::tempdir().unwrap();
        let token = root.path().join("token");
        std::fs::write(&token, "test-token").unwrap();
        std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = transport::Client::new(
            &format!("http://{}", listener.local_addr().unwrap()),
            &token,
        )
        .await
        .unwrap();
        let encoded = attempt.replace(':', "%3A");
        let server = tokio::spawn(async move {
            for (method, suffix, value) in [("GET", "", detail), ("POST", "/choose", summary)] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut bytes = vec![];
                loop {
                    let mut buffer = [0; 4096];
                    let count = socket.read(&mut buffer).await.unwrap();
                    assert!(count > 0);
                    bytes.extend_from_slice(&buffer[..count]);
                    if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..end]);
                        assert!(headers.starts_with(&format!("{method} /api/v2/sessions/session/modelSelections/{encoded}{suffix} HTTP/1.1\r\n")));
                        let length = headers
                            .lines()
                            .find_map(|line| {
                                line.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|text| text.trim().parse::<usize>().unwrap())
                            })
                            // A request without the header has no body.
                            .unwrap_or(0);
                        if bytes.len() >= end + 4 + length {
                            break;
                        }
                    }
                }
                let body = value.to_string();
                socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            }
        });
        CandidateCommand::Get {
            session: "session".into(),
            attempt: attempt.clone(),
        }
        .remote(&client)
        .await
        .unwrap();
        CandidateCommand::Choose {
            session: "session".into(),
            attempt,
            decision: ModelCandidateDecision {
                resultDigest: digest,
                candidateId: "choice-1".into(),
            },
        }
        .remote(&client)
        .await
        .unwrap();
        server.await.unwrap();
    }
}
