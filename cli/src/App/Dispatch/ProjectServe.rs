//! The project's tools as an MCP server on standard input and output.
use super::{
    FolderFault as Fault,
    Stdio::{Serve, Text, Toolbox},
};
use crate::Transport::Result;
use ArmillaryClientCore::Project::{Decision, Definitions, Project};
use ArmillaryProtocol::{ModelCallTool, ToolCall};
use serde_json::Value;
use std::path::PathBuf;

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
impl Toolbox for Server {
    fn Tools(&self) -> Vec<ModelCallTool> {
        Definitions()
            .into_iter()
            .filter(|Tool| {
                let Name = Tool.Name.as_str();
                Offered.contains(&Name) || (self.Changes && ChangingTools.contains(&Name))
            })
            .collect()
    }
    async fn Call(&mut self, Name: &str, Arguments: Value) -> (Vec<Value>, bool) {
        let Call = ToolCall {
            Id: uuid::Uuid::new_v4().to_string(),
            Name: Name.into(),
            Arguments,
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
        match Result {
            Ok(Value) => (vec![Text(Value.to_string())], false),
            Err(Error) => (vec![Text(Error.to_string())], true),
        }
    }
}
pub(in crate::App) async fn Run(Changes: bool) -> Result<()> {
    let Project = Project::Open(&std::env::current_dir().map_err(Fault)?).map_err(Fault)?;
    Serve(&mut Server {
        Project,
        State: crate::App::State::StateHome()?,
        Changes,
    })
    .await
}

#[cfg(test)]
mod Tests {
    use super::{super::Stdio::Reply, *};
    use serde_json::json;
    async fn Ask(Server: &mut Server, Request: Value) -> Value {
        Reply(Server, Request.to_string().as_bytes())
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
        let Listed = Ask(
            &mut Reading,
            json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}),
        )
        .await;
        let Tools = Listed["result"]["tools"].as_array().unwrap();
        assert!(Tools.iter().any(|Tool| Tool["name"] == "Read"));
        assert!(Tools.iter().all(|Tool| Tool["inputSchema"].is_object()));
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
        assert_eq!(
            Reply(&mut Server, b"{").await.unwrap()["error"]["code"],
            -32700
        );
        let Unknown = Ask(&mut Server, json!({"jsonrpc":"2.0","id":1,"method":"x"})).await;
        assert_eq!(Unknown["error"]["code"], -32601);
        let Notified = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        assert!(
            Reply(&mut Server, Notified.to_string().as_bytes())
                .await
                .is_none()
        );
    }
}
