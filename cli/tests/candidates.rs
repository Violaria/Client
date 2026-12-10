use armillaryCli::{
    Locale,
    candidates::{
        CandidateMutation, CandidateSubmission, TerminalAction, terminalAction, terminalFormat,
    },
    messages::Message as M,
    ports::ClientPort,
};
use armillaryProtocol::{ModelCandidateDecision, RunCandidateRecoveryRequest};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn request(socket: &mut tokio::net::TcpStream) -> (String, Value) {
    let mut bytes = vec![];
    loop {
        let mut buffer = [0; 4096];
        let count = socket.read(&mut buffer).await.unwrap();
        assert!(count > 0);
        bytes.extend_from_slice(&buffer[..count]);
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&bytes[..end]).into_owned();
            let size = headers
                .lines()
                .find_map(|line| {
                    line.to_lowercase()
                        .strip_prefix("content-length: ")
                        .map(|value| value.parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if bytes.len() >= end + 4 + size {
                return (
                    headers,
                    serde_json::from_slice(&bytes[end + 4..end + 4 + size]).unwrap(),
                );
            }
        }
    }
}
async fn respond(socket: &mut tokio::net::TcpStream, status: &str, value: Value) {
    let body = value.to_string();
    socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
}

#[tokio::test]
async fn lostCandidateReceiptsKeepOriginalDecisionAndRecoveryAcrossRestart() {
    for recover in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let token = dir.path().join("token");
        std::fs::write(&token, "fixture").unwrap();
        std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = ClientPort::remote(
            &format!("http://{}", listener.local_addr().unwrap()),
            &token,
        )
        .await
        .unwrap();
        let digest = "a".repeat(64);
        let mutation = if recover {
            CandidateMutation::Recover {
                run: "run".into(),
                request: RunCandidateRecoveryRequest {
                    attemptId: "sampling:a:1".into(),
                    resultDigest: digest.clone(),
                },
            }
        } else {
            CandidateMutation::Choose {
                attempt: "sampling:a:1".into(),
                decision: ModelCandidateDecision {
                    resultDigest: digest.clone(),
                    candidateId: "choice-1".into(),
                },
            }
        };
        let server = tokio::spawn(async move {
            let mut calls = vec![];
            for round in 0..4 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let (headers, body) = request(&mut socket).await;
                assert!(headers.starts_with(if recover {
                    "POST /api/v2/sessions/s/runs/run/recoverCandidates "
                } else {
                    "POST /api/v2/sessions/s/modelSelections/sampling%3Aa%3A1/choose "
                }));
                let key = headers.lines().find_map(|line| {
                    line.to_lowercase()
                        .strip_prefix("idempotency-key: ")
                        .map(str::to_owned)
                });
                if recover {
                    assert!(key.is_some());
                }
                calls.push((key, body));
                if round == 0 {
                    continue;
                } // Server accepted; response was lost.
                if round == 2 {
                    respond(&mut socket,"409 Conflict",json!({"error":{"code":"candidate.conflict","class":"conflict","message":"rejected after unknown acceptance","params":{},"requestId":"request","retryable":false}})).await;
                    continue;
                }
                let owner = if round == 1 { "foreign" } else { "s" };
                let value = if recover {
                    json!({"id":"run","sessionId":owner,"state":"running","createdAt":"2026-11-10T00:00:00Z"})
                } else {
                    json!({"sequence":1,"attemptId":"sampling:a:1","resultId":"r","resultDigest":digest,"owner":{"kind":"run","sessionId":owner,"runId":"run"},"policy":{"kind":"manual"},"candidateId":"choice-1"})
                };
                respond(&mut socket, "200 OK", value).await;
            }
            assert!(calls.iter().all(|call| call == &calls[0]));
        });
        let original;
        {
            let submission = CandidateSubmission::open(dir.path(), "host", "s").unwrap();
            original = submission.prepare(mutation.clone(), None).unwrap();
            assert!(submission.submit(&client, &original).await.is_err());
        }
        let submission = CandidateSubmission::open(dir.path(), "host", "s").unwrap();
        assert_eq!(submission.pending().unwrap().unwrap().key, original.key);
        let mut changed = mutation.clone();
        match &mut changed {
            CandidateMutation::Choose { decision, .. } => decision.candidateId = "different".into(),
            CandidateMutation::Recover { run, .. } => *run = "different".into(),
        }
        assert_eq!(
            submission.prepare(changed, None).unwrap_err().code,
            "submission.pending"
        );
        assert_eq!(
            submission
                .submit(&client, &original)
                .await
                .unwrap_err()
                .code,
            "protocol.identity"
        );
        assert!(submission.submit(&client, &original).await.is_err());
        assert_eq!(submission.pending().unwrap().unwrap().attempts, 3);
        submission.submit(&client, &original).await.unwrap();
        assert!(submission.pending().unwrap().is_none());
        server.await.unwrap();
    }
}

#[test]
fn candidateCommandsAndInertPreviewHaveThreeLanguagePresentations() {
    let digest = "a".repeat(64);
    assert!(matches!(
        terminalAction("/candidate list 32", Some("s")).unwrap(),
        Some(TerminalAction::Query(_))
    ));
    assert!(terminalAction("/candidate list 9007199254740992", Some("s")).is_err());
    assert!(terminalAction("/candidate list", None).is_err());
    assert!(
        terminalAction("//candidate choose literal", Some("s"))
            .unwrap()
            .is_none()
    );
    assert!(
        terminalAction(
            &format!("/candidate choose a {digest} choice-1 extra"),
            Some("s")
        )
        .is_err()
    );
    for attempt in ["..", "sampling:..:1", "sampling::1", "a/b"] {
        assert!(
            terminalAction(
                &format!("/candidate choose {attempt} {digest} choice-1"),
                Some("s")
            )
            .is_err()
        );
    }
    let detail = json!({"selection":{"attemptId":"a","resultDigest":digest,"owner":{"kind":"run","sessionId":"s","runId":"r"},"policy":{"kind":"manual"}},"candidates":[{"id":"choice-1","blocks":[{"kind":"toolCall","toolCall":{"id":"preview-call","name":"Exec","arguments":{"command":"do not execute\u{1b}[2J"}}}]}]});
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        let text = terminalFormat(&detail, &locale).unwrap();
        assert!(text.contains(&locale.t(M::CandidateTerminalHelp)));
        assert!(text.contains(&locale.t(M::CandidatePolicyManual)));
        assert!(text.contains("do not execute\\u001b[2J"));
        assert!(!text.contains('\u{1b}'));
        assert!(text.contains("choice-1") && text.contains(&digest));
    }
}

#[cfg(feature = "embedded")]
#[tokio::test]
async fn persistentLocalPortRecoversCandidatesAndRunsOnlyTheChosenToolBranch() {
    use armillaryCli::ports::{CandidateCommand, Command, SessionCommand};
    use armillaryHost::{Host, HostConfig};
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("selected.txt"), "selected local evidence").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for round in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (_, body) = request(&mut socket).await;
            assert_eq!(body["n"], 2);
            let messages = body["messages"].as_array().unwrap();
            if round == 1 {
                let tools: Vec<_> = messages
                    .iter()
                    .filter(|message| message["role"] == "tool")
                    .collect();
                assert_eq!(tools.len(), 1);
                assert!(tools[0].to_string().contains("selected local evidence"));
                assert!(
                    !messages
                        .iter()
                        .any(|message| message.to_string().contains("unselected.txt"))
                );
            }
            let choices:Vec<_>=(0..2).map(|index|{
                let message=if round==0 {
                    json!({"role":"assistant","content":"","tool_calls":[{"id":format!("read-{index}"),"type":"function","function":{"name":"Read","arguments":json!({"path":if index==1{"selected.txt"}else{"unselected.txt"}}).to_string()}}]})
                } else {json!({"role":"assistant","content":format!("finished branch {index}")})};
                json!({"index":index,"message":message,"finish_reason":if round==0{"tool_calls"}else{"stop"}})
            }).collect();
            respond(&mut socket,"200 OK",json!({"model":"fixture","choices":choices,"usage":{"prompt_tokens":64,"completion_tokens":8}})).await;
        }
    });
    let config:HostConfig=serde_json::from_value(json!({"dataDir":dir.path().join("data"),"workspaces":{"w":dir.path()},"readDescription":"Read file."})).unwrap();
    let host = Host::open(config.clone(), armillaryHost::HostExtensions::default())
        .await
        .unwrap();
    for (kind, body) in [
        (
            "instances",
            json!({"id":"local","revision":1,"driver":"vLLM","endpoint":endpoint,"resourceGroup":"gpu","maxConcurrency":1,"parameters":{"contextMeter":"utf8Estimate"}}),
        ),
        (
            "bindings",
            json!({"id":"brain","revision":1,"instance":{"id":"local","revision":1},"providerModel":"fixture","contextTokens":32768,"maxOutputTokens":128,"capabilities":["chat","tools"],"parameters":{"n":2,"stream":false},"recipe":{"version":"1","profile":"candidates","candidateSelection":{"kind":"manual"}}}),
        ),
        (
            "recipes",
            json!({"id":"r","revision":1,"modelRoute":{"id":"chat","revision":1},"prompts":{"system":{"mode":"none"}},"permissions":{"allowedTools":["Read"],"requireApproval":[]},"budget":{"maxTurns":2,"maxOutputTokens":256,"timeoutSeconds":30}}),
        ),
    ] {
        if kind == "recipes" {
            for (kind, value) in [
                (
                    "instancePolicies",
                    json!({"id":"local","revision":1,"instance":{"id":"local","revision":1},"enabled":true,"locality":"local"}),
                ),
                (
                    "policies",
                    json!({"id":"local","revision":1,"maximumLocality":"local","retry":{"maxAttempts":1,"allowFallback":false},"maxQueueMs":1000,"maxQueued":16}),
                ),
                (
                    "routes",
                    json!({"id":"chat","revision":1,"enabled":true,"aliases":[],"strategy":"priority","policy":{"id":"local","revision":1},"requirements":{"capabilities":["chat"],"profiles":["candidates"],"continuationFormats":[]},"candidates":[{"id":"brain","target":{"kind":"model","reference":{"id":"brain","revision":1}},"priority":0,"weight":1}]}),
                ),
            ] {
                host.gatewayOperation(&armillaryHost::Caller::LocalOwner,"configurations/publish",json!({"operationId":kind,"expectedRevision":0,"configuration":{"kind":kind,"value":value}})).await.unwrap();
            }
        }
        host.publishConfig(&armillaryHost::Caller::LocalOwner, kind, 0, body)
            .await
            .unwrap();
    }
    let port = ClientPort::Embedded(host.clone());
    let session = port
        .request(Command::Session(SessionCommand::Create(
            serde_json::from_value(json!({"recipe":{"id":"r","revision":1},"workspaceId":"w"}))
                .unwrap(),
        )))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let run = port
        .request(Command::Session(SessionCommand::Start {
            session: session.clone(),
            key: "initial".into(),
            request: serde_json::from_value(json!({"input":"Read selected source"})).unwrap(),
        }))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    async fn page(port: &ClientPort, session: &str, after: u64) -> Value {
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let page = port
                    .request(Command::Candidate(CandidateCommand::List {
                        session: session.into(),
                        after,
                    }))
                    .await
                    .unwrap();
                if !page["items"].as_array().unwrap().is_empty() {
                    return page["items"][0].clone();
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap()
    }
    let first = page(&port, &session, 0).await;
    port.shutdown().await;
    drop(port);
    drop(host);
    let host = Host::open(config, armillaryHost::HostExtensions::default())
        .await
        .unwrap();
    let port = ClientPort::Embedded(host.clone());
    let state =
        CandidateSubmission::open(&dir.path().join("intent"), "local-fixture", &session).unwrap();
    let recovery = state
        .prepare(
            CandidateMutation::Recover {
                run: run.clone(),
                request: RunCandidateRecoveryRequest {
                    attemptId: first["attemptId"].as_str().unwrap().into(),
                    resultDigest: first["resultDigest"].as_str().unwrap().into(),
                },
            },
            None,
        )
        .unwrap();
    state.submit(&port, &recovery).await.unwrap();
    let firstSequence = first["sequence"].as_u64().unwrap();
    for (round, selection) in [(0, first), (1, Value::Null)] {
        let selection = if round == 0 {
            selection
        } else {
            page(&port, &session, firstSequence).await
        };
        let attempt = selection["attemptId"].as_str().unwrap().to_owned();
        let detail = port
            .request(Command::Candidate(CandidateCommand::Get {
                session: session.clone(),
                attempt: attempt.clone(),
            }))
            .await
            .unwrap();
        let selected = detail["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|candidate| candidate["index"] == 1)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let pending = state
            .prepare(
                CandidateMutation::Choose {
                    attempt,
                    decision: ModelCandidateDecision {
                        resultDigest: selection["resultDigest"].as_str().unwrap().into(),
                        candidateId: selected,
                    },
                },
                None,
            )
            .unwrap();
        state.submit(&port, &pending).await.unwrap();
    }
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let snapshot = port
                .request(Command::Session(SessionCommand::Snapshot(session.clone())))
                .await
                .unwrap();
            let current = snapshot["runs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"] == run)
                .unwrap();
            assert!(
                !matches!(
                    current["state"].as_str(),
                    Some("failed" | "cancelled" | "interrupted")
                ),
                "{current}"
            );
            if current["state"] == "completed" {
                assert!(
                    snapshot["messages"]
                        .to_string()
                        .contains("finished branch 1")
                );
                assert!(
                    !snapshot["messages"]
                        .to_string()
                        .contains("finished branch 0")
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(state.pending().unwrap().is_none());
    server.await.unwrap();
    port.shutdown().await;
}
