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
        let Digest = "A".repeat(64);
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
                    "POST /Api/V3/Sessions/S/Runs/Run/RecoverCandidates "
                } else {
                    "POST /Api/V3/Sessions/S/ModelSelections/Sampling%3Aa%3A1/choose "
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
    let Digest = "A".repeat(64);
    assert!(matches!(
        ParseTerminalAction("/candidate list 32", Some("s")).unwrap(),
        Some(TerminalAction::Query(_))
    ));
    assert!(ParseTerminalAction("/candidate list 9007199254740992", Some("s")).is_err());
    assert!(ParseTerminalAction("/candidate list", None).is_err());
    assert!(
        ParseTerminalAction("//candidate choose literal", Some("s"))
            .unwrap()
            .is_none()
    );
    assert!(
        ParseTerminalAction(
            &format!("/candidate choose a {Digest} choice-1 extra"),
            Some("s")
        )
        .is_err()
    );
    for Attempt in ["..", "sampling:..:1", "Sampling::1", "a/b"] {
        assert!(
            ParseTerminalAction(
                &format!("/candidate choose {Attempt} {Digest} choice-1"),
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

#[cfg(feature = "embedded")]
#[tokio::test]
async fn PersistentLocalPortRecoversCandidatesAndRunsOnlyTheChosenToolBranch() {
    use ArmillaryCli::Ports::{CandidateCommand, Command, SessionCommand};
    use ArmillaryHost::{Host, HostConfig};
    use std::time::Duration;
    let Dir = tempfile::tempdir().unwrap();
    std::fs::write(Dir.path().join("selected.txt"), "selected local evidence").unwrap();
    let Listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let Endpoint = format!("http://{}", Listener.local_addr().unwrap());
    let Server = tokio::spawn(async move {
        for Round in 0..2 {
            let (mut Socket, _) = Listener.accept().await.unwrap();
            let (_, Body) = Request(&mut Socket).await;
            assert_eq!(Body["n"], 2);
            let Messages = Body["Messages"].as_array().unwrap();
            if Round == 1 {
                let Tools: Vec<_> = Messages
                    .iter()
                    .filter(|Message| Message["Role"] == "Tool")
                    .collect();
                assert_eq!(Tools.len(), 1);
                assert!(Tools[0].to_string().contains("selected local evidence"));
                assert!(
                    !Messages
                        .iter()
                        .any(|Message| Message.to_string().contains("unselected.txt"))
                );
            }
            let Choices:Vec<_>=(0..2).map(|Index|{
                let Message=if Round==0 {
                    json!({"role":"assistant","content":"","tool_calls":[{"id":format!("read-{Index}"),"type":"function","function":{"name":"Read","arguments":json!({"Path":if Index==1{"selected.txt"}else{"unselected.txt"}}).to_string()}}]})
                } else {json!({"Role":"Assistant","Content":format!("finished branch {Index}")})};
                json!({"index":Index,"message":Message,"finish_reason":if Round==0{"tool_calls"}else{"Stop"}})
            }).collect();
            Respond(&mut Socket,"200 OK",json!({"model":"fixture","choices":Choices,"usage":{"prompt_tokens":64,"completion_tokens":8}})).await;
        }
    });
    let Config:HostConfig=serde_json::from_value(json!({"DataDir":Dir.path().join("data"),"Workspaces":{"w":Dir.path()},"readDescription":"Read file."})).unwrap();
    let Host = Host::Open(Config.clone(), ArmillaryHost::HostExtensions::default())
        .await
        .unwrap();
    for (Kind, Body) in [
        (
            "Instances",
            json!({"Id":"local","Revision":1,"Driver":"vLLM","Endpoint":Endpoint,"ResourceGroup":"gpu","MaxConcurrency":1,"Parameters":{"contextMeter":"Utf8Estimate"}}),
        ),
        (
            "Bindings",
            json!({"Id":"brain","Revision":1,"Instance":{"Id":"local","Revision":1},"ProviderModel":"Fixture","ContextTokens":32768,"MaxOutputTokens":128,"Capabilities":["Chat","Tools"],"Parameters":{"n":2,"Stream":false},"Recipe":{"Version":"1","Profile":"Candidates","CandidateSelection":{"Kind":"Manual"}}}),
        ),
        (
            "Recipes",
            json!({"Id":"r","Revision":1,"ModelRoute":{"Id":"Chat","Revision":1},"Prompts":{"System":{"Mode":"None"}},"Permissions":{"AllowedTools":["Read"],"RequireApproval":[]},"Budget":{"MaxTurns":2,"MaxOutputTokens":256,"TimeoutSeconds":30}}),
        ),
    ] {
        if Kind == "Recipes" {
            for (Kind, Value) in [
                (
                    "InstancePolicies",
                    json!({"Id":"local","Revision":1,"Instance":{"Id":"local","Revision":1},"Enabled":true}),
                ),
                (
                    "Policies",
                    json!({"Id":"local","Revision":1,"Retry":{"MaxAttempts":1,"AllowFallback":false},"MaxQueueMs":1000,"MaxQueued":16}),
                ),
                (
                    "Routes",
                    json!({"Id":"Chat","Revision":1,"Enabled":true,"Aliases":[],"Strategy":"Priority","Policy":{"Id":"local","Revision":1},"Requirements":{"Capabilities":["Chat"],"Profiles":["Candidates"],"ContinuationFormats":[]},"Candidates":[{"Id":"brain","Target":{"Kind":"Model","Reference":{"Id":"brain","Revision":1}},"Priority":0,"Weight":1}]}),
                ),
            ] {
                Host.GatewayOperation(&ArmillaryHost::Caller::LocalOwner,"configurations/publish",json!({"OperationId":Kind,"ExpectedRevision":0,"Configuration":{"Kind":Kind,"Value":Value}})).await.unwrap();
            }
        }
        Host.PublishConfig(&ArmillaryHost::Caller::LocalOwner, Kind, 0, Body)
            .await
            .unwrap();
    }
    let Port = ClientPort::Embedded(Host.clone());
    let Session = Port
        .Request(Command::Session(SessionCommand::Create(
            serde_json::from_value(json!({"Recipe":{"Id":"r","Revision":1},"WorkspaceId":"w"}))
                .unwrap(),
        )))
        .await
        .unwrap()["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    let Run = Port
        .Request(Command::Session(SessionCommand::Start {
            Session: Session.clone(),
            Key: "Initial".into(),
            Request: serde_json::from_value(json!({"Input":"Read selected source"})).unwrap(),
        }))
        .await
        .unwrap()["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    async fn Page(Port: &ClientPort, Session: &str, After: u64) -> Value {
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let Page = Port
                    .Request(Command::Candidate(CandidateCommand::List {
                        Session: Session.into(),
                        After,
                    }))
                    .await
                    .unwrap();
                if !Page["Items"].as_array().unwrap().is_empty() {
                    return Page["Items"][0].clone();
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap()
    }
    let First = Page(&Port, &Session, 0).await;
    Port.Shutdown().await;
    drop(Port);
    drop(Host);
    let Host = Host::Open(Config, ArmillaryHost::HostExtensions::default())
        .await
        .unwrap();
    let Port = ClientPort::Embedded(Host.clone());
    let State =
        CandidateSubmission::Open(&Dir.path().join("intent"), "local-fixture", &Session).unwrap();
    let Recovery = State
        .Prepare(
            CandidateMutation::Recover {
                Run: Run.clone(),
                Request: RunCandidateRecoveryRequest {
                    AttemptId: First["AttemptId"].as_str().unwrap().into(),
                    ResultDigest: First["ResultDigest"].as_str().unwrap().into(),
                },
            },
            None,
        )
        .unwrap();
    State.Submit(&Port, &Recovery).await.unwrap();
    let FirstSequence = First["Sequence"].as_u64().unwrap();
    for (Round, Selection) in [(0, First), (1, Value::Null)] {
        let Selection = if Round == 0 {
            Selection
        } else {
            Page(&Port, &Session, FirstSequence).await
        };
        let Attempt = Selection["AttemptId"].as_str().unwrap().to_owned();
        let Detail = Port
            .Request(Command::Candidate(CandidateCommand::Get {
                Session: Session.clone(),
                Attempt: Attempt.clone(),
            }))
            .await
            .unwrap();
        let Selected = Detail["Candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|Candidate| Candidate["Index"] == 1)
            .unwrap()["Id"]
            .as_str()
            .unwrap()
            .to_owned();
        let Pending = State
            .Prepare(
                CandidateMutation::Choose {
                    Attempt,
                    Decision: ModelCandidateDecision {
                        ResultDigest: Selection["ResultDigest"].as_str().unwrap().into(),
                        CandidateId: Selected,
                    },
                },
                None,
            )
            .unwrap();
        State.Submit(&Port, &Pending).await.unwrap();
    }
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let Snapshot = Port
                .Request(Command::Session(SessionCommand::Snapshot(Session.clone())))
                .await
                .unwrap();
            let Current = Snapshot["Runs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|Item| Item["Id"] == Run)
                .unwrap();
            assert!(
                !matches!(
                    Current["State"].as_str(),
                    Some("Failed" | "Cancelled" | "Interrupted")
                ),
                "{Current}"
            );
            if Current["State"] == "Completed" {
                assert!(
                    Snapshot["Messages"]
                        .to_string()
                        .contains("finished branch 1")
                );
                assert!(
                    !Snapshot["Messages"]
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
    assert!(State.Pending().unwrap().is_none());
    Server.await.unwrap();
    Port.Shutdown().await;
}
