//! An MCP server on standard input and output. What it offers is a `Toolbox`.
use super::FolderFault as Fault;
use crate::Transport::Result;
use ArmillaryProtocol::ModelCallTool;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// The revisions this server speaks, newest first.
const Revisions: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// The longest request read.
const RequestBytes: u64 = 4 * 1024 * 1024;

/// A JSON-RPC error.
pub(super) struct Refusal {
    Code: i64,
    Message: String,
}
pub(super) fn Refuse(Code: i64, Message: impl Into<String>) -> Refusal {
    Refusal {
        Code,
        Message: Message.into(),
    }
}
pub(super) trait Toolbox {
    /// How to use the tools, told to the client when it connects.
    const Instructions: Option<&'static str> = None;
    /// The client names itself when it connects.
    fn Greet(&mut self, _Client: &str) {}
    fn Tools(&self) -> Vec<ModelCallTool>;
    /// The content blocks of the answer and whether it reports an error.
    async fn Call(&mut self, Name: &str, Arguments: Value) -> (Vec<Value>, bool);
}
pub(super) fn Text(Text: impl Into<String>) -> Value {
    json!({"type":"text","text":Text.into()})
}
async fn Answer(
    Offered: &mut impl Toolbox,
    Request: &Value,
) -> std::result::Result<Value, Refusal> {
    let Params = &Request["params"];
    match Request["method"].as_str() {
        Some("initialize") => Ok(Opened(Offered, Params)),
        Some("ping") => Ok(json!({})),
        Some("tools/list") => {
            let Tools: Vec<_> = Offered
                .Tools()
                .into_iter()
                .map(|Tool| {
                    json!({"name":Tool.Name,"description":Tool.Description,
                        "inputSchema":Tool.InputSchema})
                })
                .collect();
            Ok(json!({"tools":Tools}))
        }
        Some("tools/call") => {
            let Some(Name) = Params["name"].as_str() else {
                return Err(Refuse(-32602, "The call names no tool"));
            };
            if !Offered.Tools().iter().any(|Tool| Tool.Name == Name) {
                return Err(Refuse(-32602, format!("Unknown tool: {Name}")));
            }
            let Arguments = match Params.get("arguments") {
                Some(Arguments) => Arguments.clone(),
                None => json!({}),
            };
            let (Content, IsError) = Offered.Call(Name, Arguments).await;
            Ok(json!({"content":Content,"isError":IsError}))
        }
        Some(Method) => Err(Refuse(-32601, format!("Unknown method: {Method}"))),
        None => Err(Refuse(-32600, "A request names a method")),
    }
}
fn Opened<Offered: Toolbox>(Tools: &mut Offered, Params: &Value) -> Value {
    if let Some(Name) = Params["clientInfo"]["name"].as_str() {
        Tools.Greet(Name);
    }
    let Revision = Revisions
        .into_iter()
        .find(|Revision| Params["protocolVersion"] == *Revision);
    let mut Opened = json!({"protocolVersion":Revision.map_or(Revisions[0], |Revision| Revision),
        "capabilities":{"tools":{}},
        "serverInfo":{"name":"armillary","version":env!("CARGO_PKG_VERSION")}});
    if let Some(Text) = Offered::Instructions {
        Opened["instructions"] = json!(Text);
    }
    Opened
}
/// The reply to a line, when it asks for one.
pub(super) async fn Reply(Offered: &mut impl Toolbox, Line: &[u8]) -> Option<Value> {
    let Request: Value = match serde_json::from_slice(Line) {
        Ok(Request) => Request,
        Err(Error) => {
            return Some(json!({"jsonrpc":"2.0","id":null,
                "error":{"code":-32700,"message":Error.to_string()}}));
        }
    };
    // A message without an ID is a notification.
    let Id = Request.get("id")?.clone();
    Some(match Answer(Offered, &Request).await {
        Ok(Result) => json!({"jsonrpc":"2.0","id":Id,"result":Result}),
        Err(Refusal) => json!({"jsonrpc":"2.0","id":Id,
            "error":{"code":Refusal.Code,"message":Refusal.Message}}),
    })
}
/// Answers requests until the client closes the input.
pub(super) async fn Serve(Offered: &mut impl Toolbox) -> Result<()> {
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
        if let Some(Reply) = Reply(Offered, &Line).await {
            let Reply = format!("{Reply}\n");
            Output.write_all(Reply.as_bytes()).await.map_err(Fault)?;
            Output.flush().await.map_err(Fault)?;
        }
    }
}
