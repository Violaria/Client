use ArmillaryCli::{
    Candidates::{
        CandidateMutation, CandidateSubmission, ParseTerminalAction, TerminalAction, TerminalFormat,
    },
    Locale,
    Messages::Message as M,
    Ports::ClientPort,
};
use ArmillaryProtocol::{ModelCandidateDecision, RunCandidateRecoveryRequest};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn Request(Socket: &mut tokio::net::TcpStream) -> (String, Value) {
    let mut Bytes = vec![];
    loop {
        let mut Buffer = [0; 4096];
        let Count = Socket.read(&mut Buffer).await.unwrap();
        assert!(Count > 0);
        Bytes.extend_from_slice(&Buffer[..Count]);
        if let Some(End) = Bytes.windows(4).position(|Window| Window == b"\r\n\r\n") {
            let Headers = String::from_utf8_lossy(&Bytes[..End]).into_owned();
            let Size = Headers
                .lines()
                .find_map(|Line| {
                    Line.to_lowercase()
                        .strip_prefix("content-length: ")
                        .map(|Value| Value.parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if Bytes.len() >= End + 4 + Size {
                return (
                    Headers,
                    serde_json::from_slice(&Bytes[End + 4..End + 4 + Size]).unwrap(),
                );
            }
        }
    }
}
async fn Respond(Socket: &mut tokio::net::TcpStream, Status: &str, Value: Value) {
    let Body = Value.to_string();
    Socket.write_all(format!("HTTP/1.1 {Status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{Body}",Body.len()).as_bytes()).await.unwrap();
}

#[tokio::test]
async fn LostCandidateReceiptsKeepOriginalDecisionAndRecoveryAcrossRestart() {
    for Recover in [false, true] {
        let Dir = tempfile::tempdir().unwrap();
        let Token = Dir.path().join("token");
        ArmillaryCli::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
        let Listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let Client = ClientPort::ConnectRemote(
            &format!("http://{}", Listener.local_addr().unwrap()),
            &Token,
        )
        .await
        .unwrap();
        let Digest = "a".repeat(64);
        let Mutation = if Recover {
            CandidateMutation::Recover {
                Run: "Run".into(),
                Request: RunCandidateRecoveryRequest {
                    AttemptId: "sampling:a:1".into(),
                    ResultDigest: Digest.clone(),
                },
            }
        } else {
            CandidateMutation::Choose {
                Attempt: "sampling:a:1".into(),
                Decision: ModelCandidateDecision {
                    ResultDigest: Digest.clone(),
                    CandidateId: "choice-1".into(),
                },
            }
        };
        let Server = tokio::spawn(async move {
            let mut Calls = vec![];
            for Round in 0..4 {
                let (mut Socket, _) = Listener.accept().await.unwrap();
                let (Headers, Body) = Request(&mut Socket).await;
                assert!(Headers.starts_with(if Recover {
                    "POST /Api/V3/Sessions/s/Runs/Run/RecoverCandidates "
                } else {
                    "POST /Api/V3/Sessions/s/ModelSelections/sampling%3Aa%3A1/Choose "
                }));
                let Key = Headers.lines().find_map(|Line| {
                    Line.to_lowercase()
                        .strip_prefix("idempotency-key: ")
                        .map(str::to_owned)
                });
                if Recover {
                    assert!(Key.is_some());
                }
                Calls.push((Key, Body));
                if Round == 0 {
                    continue;
                } // Server accepted; response was lost.
                if Round == 2 {
                    Respond(&mut Socket,"409 Conflict",json!({"Error":{"Code":"Candidate.Conflict","Class":"Conflict","Message":"rejected after unknown acceptance","Params":{},"RequestId":"Request","Retryable":false}})).await;
                    continue;
                }
                let Owner = if Round == 1 { "Foreign" } else { "s" };
                let Value = if Recover {
                    json!({"Id":"Run","SessionId":Owner,"State":"Running","CreatedAt":"2026-11-10T00:00:00Z"})
                } else {
                    json!({"Sequence":1,"AttemptId":"sampling:a:1","ResultId":"r","ResultDigest":Digest,"Owner":{"Kind":"Run","SessionId":Owner,"RunId":"Run"},"Policy":{"Kind":"Manual"},"CandidateId":"choice-1"})
                };
                Respond(&mut Socket, "200 OK", Value).await;
            }
            assert!(Calls.iter().all(|Call| Call == &Calls[0]));
        });
        let Original;
        {
            let Submission = CandidateSubmission::Open(Dir.path(), "Host", "s").unwrap();
            Original = Submission.Prepare(Mutation.clone(), None).unwrap();
            assert!(Submission.Submit(&Client, &Original).await.is_err());
        }
        let Submission = CandidateSubmission::Open(Dir.path(), "Host", "s").unwrap();
        assert_eq!(Submission.Pending().unwrap().unwrap().Key, Original.Key);
        let mut Changed = Mutation.clone();
        match &mut Changed {
            CandidateMutation::Choose { Decision, .. } => Decision.CandidateId = "Different".into(),
            CandidateMutation::Recover { Run, .. } => *Run = "Different".into(),
        }
        assert_eq!(
            Submission.Prepare(Changed, None).unwrap_err().Code,
            "Submission.Pending"
        );
        assert_eq!(
            Submission
                .Submit(&Client, &Original)
                .await
                .unwrap_err()
                .Code,
            "Protocol.Identity"
        );
        assert!(Submission.Submit(&Client, &Original).await.is_err());
        assert_eq!(Submission.Pending().unwrap().unwrap().Attempts, 3);
        Submission.Submit(&Client, &Original).await.unwrap();
        assert!(Submission.Pending().unwrap().is_none());
        Server.await.unwrap();
    }
}

#[test]
fn CandidateCommandsAndInertPreviewHaveThreeLanguagePresentations() {
    let Digest = "a".repeat(64);
    assert!(matches!(
        ParseTerminalAction("/candidate List 32", Some("s")).unwrap(),
        Some(TerminalAction::Query(_))
    ));
    assert!(ParseTerminalAction("/candidate List 9007199254740992", Some("s")).is_err());
    assert!(ParseTerminalAction("/candidate List", None).is_err());
    assert!(
        ParseTerminalAction("//candidate Choose literal", Some("s"))
            .unwrap()
            .is_none()
    );
    assert!(
        ParseTerminalAction(
            &format!("/candidate Choose a {Digest} choice-1 extra"),
            Some("s")
        )
        .is_err()
    );
    for Attempt in ["..", "sampling:..:1", "Sampling::1", "a/b"] {
        assert!(
            ParseTerminalAction(
                &format!("/candidate Choose {Attempt} {Digest} choice-1"),
                Some("s")
            )
            .is_err()
        );
    }
    let Detail = json!({"Selection":{"AttemptId":"a","ResultDigest":Digest,"Owner":{"Kind":"Run","SessionId":"s","RunId":"r"},"Policy":{"Kind":"Manual"}},"Candidates":[{"Id":"choice-1","Blocks":[{"Kind":"ToolCall","ToolCall":{"Id":"preview-call","Name":"Exec","Arguments":{"Command":"do not execute\u{1b}[2J"}}}]}]});
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        let Text = TerminalFormat(&Detail, &Locale).unwrap();
        assert!(Text.contains(&Locale.T(M::CandidateTerminalHelp)));
        assert!(Text.contains(&Locale.T(M::CandidatePolicyManual)));
        assert!(Text.contains("do not execute\\u001b[2J"));
        assert!(!Text.contains('\u{1b}'));
        assert!(Text.contains("choice-1") && Text.contains(&Digest));
    }
}
