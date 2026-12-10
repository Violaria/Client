//! The project's tools as an MCP server on standard input and output.
use super::folderFault as fault;
use crate::transport::Result;
use armillaryProject::{Decision, Project, definitions};
use armillaryProtocol::{ModelCallTool, ToolCall};
use serde_json::{Value, json};
use std::path::PathBuf;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// The revisions this server speaks, newest first.
const REVISIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// The longest request read.
const REQUEST: u64 = 4 * 1024 * 1024;
/// What every client may call.
const OFFERED: [&str; 8] = [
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
const CHANGING: [&str; 5] = ["Write", "Edit", "NotebookEdit", "Bash", "PowerShell"];

struct Server {
    project: Project,
    state: PathBuf,
    /// Whether the operator lets clients change files and run commands.
    changes: bool,
}
/// A JSON-RPC error.
struct Refusal {
    code: i64,
    message: String,
}
fn refuse(code: i64, message: impl Into<String>) -> Refusal {
    Refusal {
        code,
        message: message.into(),
    }
}
impl Server {
    fn tools(&self) -> Vec<ModelCallTool> {
        definitions()
            .into_iter()
            .filter(|tool| {
                let name = tool.name.as_str();
                OFFERED.contains(&name) || (self.changes && CHANGING.contains(&name))
            })
            .collect()
    }
    async fn call(&mut self, params: &Value) -> std::result::Result<Value, Refusal> {
        let Some(name) = params["name"].as_str() else {
            return Err(refuse(-32602, "The call names no tool"));
        };
        if !self.tools().iter().any(|tool| tool.name == name) {
            return Err(refuse(-32602, format!("Unknown tool: {name}")));
        }
        let call = ToolCall {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            arguments: match params.get("arguments") {
                Some(arguments) => arguments.clone(),
                None => json!({}),
            },
        };
        let result = match self.project.prepare(&call) {
            Ok(action) => {
                let decision = match self.project.preview(&action) {
                    // The operator approved changes when starting the server.
                    Some(_) if self.changes => Decision::Operator,
                    Some(_) => Decision::Denied,
                    None => Decision::Unasked,
                };
                self.project
                    .resolve(&self.state, "mcp", &call.id, &call, action, decision)
                    .await
            }
            Err(error) => Err(error),
        };
        let (text, isError) = match result {
            Ok(value) => (value.to_string(), false),
            Err(error) => (error.to_string(), true),
        };
        Ok(json!({"content":[{"type":"text","text":text}],"isError":isError}))
    }
    async fn answer(&mut self, request: &Value) -> std::result::Result<Value, Refusal> {
        let params = &request["params"];
        match request["method"].as_str() {
            Some("initialize") => {
                let revision = REVISIONS
                    .into_iter()
                    .find(|revision| params["protocolVersion"] == *revision);
                Ok(
                    json!({"protocolVersion":revision.map_or(REVISIONS[0], |revision| revision),
                    "capabilities":{"tools":{}},
                    "serverInfo":{"name":"armillary","version":env!("CARGO_PKG_VERSION")}}),
                )
            }
            Some("ping") => Ok(json!({})),
            Some("tools/list") => Ok(json!({"tools":self.tools()})),
            Some("tools/call") => self.call(params).await,
            Some(method) => Err(refuse(-32601, format!("Unknown method: {method}"))),
            None => Err(refuse(-32600, "A request names a method")),
        }
    }
    /// The reply to a line, when it asks for one.
    async fn reply(&mut self, line: &[u8]) -> Option<Value> {
        let request: Value = match serde_json::from_slice(line) {
            Ok(request) => request,
            Err(error) => {
                return Some(json!({"jsonrpc":"2.0","id":null,
                    "error":{"code":-32700,"message":error.to_string()}}));
            }
        };
        // A message without an ID is a notification.
        let id = request.get("id")?.clone();
        Some(match self.answer(&request).await {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            Err(refusal) => json!({"jsonrpc":"2.0","id":id,
                "error":{"code":refusal.code,"message":refusal.message}}),
        })
    }
}
pub(in crate::app) async fn run(changes: bool) -> Result<()> {
    let project = Project::open(&std::env::current_dir().map_err(fault)?).map_err(fault)?;
    let mut server = Server {
        project,
        state: crate::app::state::stateHome()?,
        changes,
    };
    let mut input = BufReader::new(tokio::io::stdin());
    let mut output = tokio::io::stdout();
    loop {
        let mut line = Vec::new();
        let read = (&mut input)
            .take(REQUEST)
            .read_until(b'\n', &mut line)
            .await
            .map_err(fault)?;
        if read == 0 {
            return Ok(());
        }
        if read as u64 == REQUEST && !line.ends_with(b"\n") {
            return Err(fault("The request is longer than 4 MiB"));
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        if let Some(reply) = server.reply(&line).await {
            let reply = format!("{reply}\n");
            output.write_all(reply.as_bytes()).await.map_err(fault)?;
            output.flush().await.map_err(fault)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    async fn ask(server: &mut Server, request: Value) -> Value {
        server
            .reply(request.to_string().as_bytes())
            .await
            .expect("A reply")
    }
    fn server(root: &std::path::Path, state: &std::path::Path, changes: bool) -> Server {
        Server {
            project: Project::open(root).unwrap(),
            state: state.into(),
            changes,
        }
    }
    fn call(name: &str, arguments: Value) -> Value {
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}})
    }
    #[tokio::test]
    async fn readingIsOfferedAndChangingOnlyWhenAllowed() {
        let (root, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(root.path().join("a.txt"), "hello\n").unwrap();
        let write = call("Write", json!({"path":"b.txt","content":"new\n"}));

        let mut reading = server(root.path(), state.path(), false);
        let opened = ask(
            &mut reading,
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}),
        )
        .await;
        assert_eq!(opened["result"]["protocolVersion"], "2025-03-26");
        let read = ask(&mut reading, call("Read", json!({"path":"a.txt"}))).await;
        assert_eq!(read["result"]["isError"], false, "{read}");
        assert!(
            read["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("hello")
        );
        assert_eq!(
            ask(&mut reading, write.clone()).await["error"]["code"],
            -32602
        );
        assert!(!root.path().join("b.txt").exists());

        let mut changing = server(root.path(), state.path(), true);
        let wrote = ask(&mut changing, write).await;
        assert_eq!(wrote["result"]["isError"], false, "{wrote}");
        assert_eq!(
            std::fs::read_to_string(root.path().join("b.txt")).unwrap(),
            "new\n"
        );
    }
    #[tokio::test]
    async fn malformedAndUnknownRequestsAreRefused() {
        let (root, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut server = server(root.path(), state.path(), false);
        assert_eq!(server.reply(b"{").await.unwrap()["error"]["code"], -32700);
        let unknown = ask(&mut server, json!({"jsonrpc":"2.0","id":1,"method":"x"})).await;
        assert_eq!(unknown["error"]["code"], -32601);
        let notified = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        assert!(
            server
                .reply(notified.to_string().as_bytes())
                .await
                .is_none()
        );
    }
}
