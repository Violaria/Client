#[path = "Support/TestExecutable.rs"]
mod TestExecutable;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::{Duration, timeout},
};

async fn Inventory(Supported: bool, JsonMode: bool) -> (std::process::Output, Vec<String>) {
    Run(Supported, JsonMode, &["sandbox", "list"]).await
}
async fn Run(
    Supported: bool,
    JsonMode: bool,
    Args: &[&str],
) -> (std::process::Output, Vec<String>) {
    let Temp = tempfile::tempdir().unwrap();
    let Key = Temp.path().join("fixture");
    ArmillaryCli::Durable::ReplaceFile(&Key, b"Fixture").unwrap();
    let Listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let Url = format!("http://{}", Listener.local_addr().unwrap());
    let mut Command = TestExecutable::Command();
    Command
        .args([
            "--server",
            &Url,
            "--keyFile",
            Key.to_str().unwrap(),
            "--lang",
            "zh-Hans",
        ])
        .env("XDG_CONFIG_HOME", Temp.path())
        .env("XDG_STATE_HOME", Temp.path());
    if JsonMode {
        Command.arg("--json");
    }
    Command.args(Args);
    let mut Child = tokio::process::Command::from(Command);
    Child.kill_on_drop(true);
    let Output = Child.output();
    tokio::pin!(Output);
    let mut Paths = Vec::new();
    loop {
        let Socket = tokio::select! {
            Done=&mut Output=>return (Done.unwrap(),Paths),
            Accepted=Listener.accept()=>Accepted.unwrap().0,
        };
        let mut Request = BufReader::new(Socket);
        let mut Head = String::new();
        while !Head.ends_with("\r\n\r\n") {
            assert_ne!(Request.read_line(&mut Head).await.unwrap(), 0);
        }
        let Path = Head.split_whitespace().nth(1).unwrap();
        Paths.push(Path.to_owned());
        let Body=match Path {
            "/Api/V3/Meta"=>json!({"ServerInstanceId":"Host","SupportedProtocols":["3.0"],"Features":if Supported {vec!["SandboxInventory","SandboxControl"]}else{vec![]},"Limits":{}}),
            "/Api/V3/Sandboxes"=>json!({"Items":[{"Id":"vm","Name":"Sandbox","PrincipalId":"Guest","Connection":"Online"}]}),
            "/Api/V3/SandboxControls"=>json!({"Items":[{"Id":"vm","Generation":2,"Mode":"Resident","State":"Stopped","Online":false,"ProbeAllowed":false,"Actions":[],"Discard":true,
                "Pending":{"Id":"current","Action":"Destroy","State":"Pending","SandboxId":"vm","PrincipalId":"owner","ExpectedGeneration":2,"ParametersDigest":"a".repeat(64)}}]}),
            "/Api/V3/SandboxControls/vm/Approve"=>{
                assert!(Head.starts_with("POST "));
                let Size:usize=Head.to_ascii_lowercase().lines().find_map(|H|H.strip_prefix("content-length: ")).unwrap().parse().unwrap();
                let mut Body=vec![0;Size];
                tokio::io::AsyncReadExt::read_exact(&mut Request,&mut Body).await.unwrap();
                let Op:Value=serde_json::from_slice(&Body).unwrap();
                assert_eq!(Op["Id"],"current");
                assert_eq!(Op["ExpectedGeneration"],2);
                assert_eq!(Op["Action"],"Destroy");
                json!({"Id":"vm","Generation":2,"Mode":"Resident","State":"Destroyed","Online":false,"ProbeAllowed":false,"Actions":[],"Discard":true})
            },
            _=>panic!("unexpected route {Path}"),
        }.to_string();
        let Reply = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{Body}",
            Body.len()
        );
        Request
            .into_inner()
            .write_all(Reply.as_bytes())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn InventoryIsSeparateFromDeviceTargets() {
    for JsonMode in [true, false] {
        let (Output, Paths) = timeout(Duration::from_secs(15), Inventory(true, JsonMode))
            .await
            .unwrap();
        assert!(Output.status.success(), "{Output:?}");
        assert_eq!(Paths, ["/Api/V3/Meta", "/Api/V3/Sandboxes"]);
        if JsonMode {
            let List: Value = serde_json::from_slice(&Output.stdout).unwrap();
            assert_eq!(List["Items"][0]["Connection"], "Online");
        } else {
            let Text = String::from_utf8(Output.stdout).unwrap();
            assert!(
                Text.contains("节点在线")
                    && Text.contains("已登记的沙箱")
                    && Text.contains("Guest"),
                "{Text}"
            );
        }
    }
}

#[tokio::test]
async fn OlderHostNeverReceivesInventoryRequests() {
    let (Output, Paths) = timeout(Duration::from_secs(15), Inventory(false, true))
        .await
        .unwrap();
    assert!(!Output.status.success());
    assert_eq!(Paths, ["/Api/V3/Meta"]);
}

#[tokio::test]
async fn SandboxApprovalRequiresTheExactGenerationAndOperation() {
    for (Generation, Id, Valid) in [
        ("1", "current", false),
        ("2", "other", false),
        ("2", "current", true),
    ] {
        let (Output, Paths) = timeout(
            Duration::from_secs(15),
            Run(
                true,
                true,
                &[
                    "sandbox",
                    "manage",
                    "approve",
                    "vm",
                    "--generation",
                    Generation,
                    "--operation",
                    Id,
                ],
            ),
        )
        .await
        .unwrap();
        assert_eq!(Output.status.success(), Valid, "{Output:?}");
        assert_eq!(Paths.len(), if Valid { 3 } else { 2 }, "{Output:?}");
        if Valid {
            assert_eq!(Paths.last().unwrap(), "/Api/V3/SandboxControls/vm/Approve");
        }
    }
}
