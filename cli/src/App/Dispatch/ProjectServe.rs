//! The project's tools as an MCP server on standard input and output.
use super::FolderFault as Fault;
use crate::Transport::Result;
use ArmillaryClientCore::Project::{Decision, Definitions, Project};
use ArmillaryProtocol::{ModelCallTool, ToolCall};
use serde_json::{Value, json};
use std::path::PathBuf;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// The revisions this server speaks, newest first.
const Revisions: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// The longest request read.
const RequestBytes: u64 = 4 * 1024 * 1024;
/// What every client may call.
const Offered: [&str; 8] = [
    "Read",
    "Glob",
    "Grep",
    "TodoWrite",
    "TaskCreate",
    "TaskGet",
    "TaskUpdate",
    "TaskList",
];
/// What changes files or runs commands.
const ChangingTools: [&str; 5] = ["Write", "Edit", "NotebookEdit", "Bash", "PowerShell"];

struct Server {
    Project: Project,
    State: PathBuf,
    /// Whether the operator lets clients change files and run commands.
    Changes: bool,
}
/// A JSON-RPC error.
struct Refusal {
    Code: i64,
    Message: String,
}
fn Refuse(Code: i64, Message: impl Into<String>) -> Refusal {
    Refusal {
        Code,
        Message: Message.into(),
    }
}
impl Server {
    fn Tools(&self) -> Vec<ModelCallTool> {
        Definitions()
            .into_iter()
            .filter(|Tool| {
                let Name = Tool.Name.as_str();
                Offered.contains(&Name) || (self.Changes && ChangingTools.contains(&Name))
            })
            .collect()
    }
    async fn Call(&mut self, Params: &Value) -> std::result::Result<Value, Refusal> {
        let Some(Name) = Params["name"].as_str() else {
            return Err(Refuse(-32602, "The call names no tool"));
        };
        if !self.Tools().iter().any(|Tool| Tool.Name == Name) {
            return Err(Refuse(-32602, format!("Unknown tool: {Name}")));
        }
        let Call = ToolCall {
            Id: uuid::Uuid::new_v4().to_string(),
            Name: Name.into(),
            Arguments: match Params.get("arguments") {
                Some(Arguments) => Arguments.clone(),
                None => json!({}),
            },
        };
        let Result = match self.Project.Prepare(&Call) {
            Ok(Action) => {
                let Decision = match self.Project.Preview(&Action) {
                    // The operator approved changes when starting the server.
                    Some(_) if self.Changes => Decision::Operator,
                    Some(_) => Decision::Denied,
                    None => Decision::Unasked,
                };
                self.Project
                    .Resolve(&self.State, "mcp", &Call.Id, &Call, Action, Decision)
                    .await
            }
            Err(Error) => Err(Error),
        };
        let (Text, IsError) = match Result {
            Ok(Value) => (Value.to_string(), false),
            Err(Error) => (Error.to_string(), true),
        };
        Ok(json!({"content":[{"type":"text","text":Text}],"isError":IsError}))
    }
    async fn Answer(&mut self, Request: &Value) -> std::result::Result<Value, Refusal> {
        let Params = &Request["params"];
        match Request["method"].as_str() {
            Some("initialize") => {
                let Revision = Revisions
                    .into_iter()
                    .find(|Revision| Params["protocolVersion"] == *Revision);
                Ok(
                    json!({"protocolVersion":Revision.map_or(Revisions[0], |Revision| Revision),
                    "capabilities":{"tools":{}},
                    "serverInfo":{"name":"armillary","version":env!("CARGO_PKG_VERSION")}}),
                )
            }
            Some("ping") => Ok(json!({})),
            Some("tools/list") => Ok(json!({"tools":self.Tools()})),
            Some("tools/call") => self.Call(Params).await,
            Some(Method) => Err(Refuse(-32601, format!("Unknown method: {Method}"))),
            None => Err(Refuse(-32600, "A request names a method")),
        }
    }
    /// The reply to a line, when it asks for one.
    async fn Reply(&mut self, Line: &[u8]) -> Option<Value> {
        let Request: Value = match serde_json::from_slice(Line) {
            Ok(Request) => Request,
            Err(Error) => {
                return Some(json!({"jsonrpc":"2.0","id":null,
                    "error":{"code":-32700,"message":Error.to_string()}}));
            }
        };
        // A message without an ID is a notification.
        let Id = Request.get("id")?.clone();
        Some(match self.Answer(&Request).await {
            Ok(Result) => json!({"jsonrpc":"2.0","id":Id,"result":Result}),
            Err(Refusal) => json!({"jsonrpc":"2.0","id":Id,
                "error":{"code":Refusal.Code,"message":Refusal.Message}}),
        })
    }
}
pub(in crate::App) async fn Run(Changes: bool) -> Result<()> {
    let Project = Project::Open(&std::env::current_dir().map_err(Fault)?).map_err(Fault)?;
    let mut Server = Server {
        Project,
        State: crate::App::State::StateHome()?,
        Changes,
    };
    let mut Input = BufReader::new(tokio::io::stdin());
    let mut Output = tokio::io::stdout();
    loop {
        let mut Line = Vec::new();
        let Read = (&mut Input)
            .take(RequestBytes)
            .read_until(b'\n', &mut Line)
            .await
            .map_err(Fault)?;
        if Read == 0 {
            return Ok(());
        }
        if Read as u64 == RequestBytes && !Line.ends_with(b"\n") {
            return Err(Fault("The request is longer than 4 MiB"));
        }
        if Line.trim_ascii().is_empty() {
            continue;
        }
        if let Some(Reply) = Server.Reply(&Line).await {
            let Reply = format!("{Reply}\n");
            Output.write_all(Reply.as_bytes()).await.map_err(Fault)?;
            Output.flush().await.map_err(Fault)?;
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    async fn Ask(Server: &mut Server, Request: Value) -> Value {
        Server
            .Reply(Request.to_string().as_bytes())
            .await
            .expect("A reply")
    }
    fn Server(Root: &std::path::Path, State: &std::path::Path, Changes: bool) -> Server {
        Server {
            Project: Project::Open(Root).unwrap(),
            State: State.into(),
            Changes,
        }
    }
    fn Call(Name: &str, Arguments: Value) -> Value {
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":Name,"arguments":Arguments}})
    }
    #[tokio::test]
    async fn ReadingIsOfferedAndChangingOnlyWhenAllowed() {
        let (Root, State) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(Root.path().join("a.txt"), "hello\n").unwrap();
        let Write = Call("Write", json!({"Path":"b.txt","Content":"new\n"}));

        let mut Reading = Server(Root.path(), State.path(), false);
        let Opened = Ask(
            &mut Reading,
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}),
        )
        .await;
        assert_eq!(Opened["result"]["protocolVersion"], "2025-03-26");
        let Read = Ask(&mut Reading, Call("Read", json!({"Path":"a.txt"}))).await;
        assert_eq!(Read["result"]["isError"], false, "{Read}");
        assert!(
            Read["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("hello")
        );
        assert_eq!(
            Ask(&mut Reading, Write.clone()).await["error"]["code"],
            -32602
        );
        assert!(!Root.path().join("b.txt").exists());

        let mut Changing = Server(Root.path(), State.path(), true);
        let Wrote = Ask(&mut Changing, Write).await;
        assert_eq!(Wrote["result"]["isError"], false, "{Wrote}");
        assert_eq!(
            std::fs::read_to_string(Root.path().join("b.txt")).unwrap(),
            "new\n"
        );
    }
    #[tokio::test]
    async fn MalformedAndUnknownRequestsAreRefused() {
        let (Root, State) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut Server = Server(Root.path(), State.path(), false);
        assert_eq!(Server.Reply(b"{").await.unwrap()["error"]["code"], -32700);
        let Unknown = Ask(&mut Server, json!({"jsonrpc":"2.0","id":1,"method":"x"})).await;
        assert_eq!(Unknown["error"]["code"], -32601);
        let Notified = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        assert!(
            Server
                .Reply(Notified.to_string().as_bytes())
                .await
                .is_none()
        );
    }
}
