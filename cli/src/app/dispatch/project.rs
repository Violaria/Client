//! Foreground project conversation using the authenticated Host's model calls.
use super::Invocation;
use crate::app::state::{Settings, configHome, saveSettings};
use crate::{
    messages::Message as M,
    output,
    ports::{ClientApiCommand, Command},
    transport::{Failure, Result},
    wire,
};
use armillaryProject::{Decision, Project};
use armillaryProtocol::{
    ModelCall, ModelCallInput, ModelCallMessage, ModelCallRequest, ModelCallStatus, ModelContract,
    ModelList, ToolCall,
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{self, IsTerminal},
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, BufReader, Stdin};

pub(super) type Input = BufReader<Stdin>;
pub(super) fn input() -> Input {
    BufReader::new(tokio::io::stdin())
}
/// Model calls of one turn.
const TURN_CALLS: usize = 32;
/// How long an interrupted turn waits for the Host to confirm the cancellation.
const CANCEL_WAIT: Duration = Duration::from_secs(5);

pub(super) fn fault(error: impl std::fmt::Display) -> Failure {
    Failure::new("project.failed", error.to_string())
}
/// The server of the conversation.
fn server(inv: &Invocation<'_>) -> String {
    match inv.root.get_one::<String>("server") {
        Some(named) => named.clone(),
        None => crate::app::defaultServer(),
    }
}
/// Shows a failure after which the conversation continues.
fn report(inv: &Invocation<'_>, error: &Failure) {
    crate::app::presentFault(inv.locale, error, &server(inv));
}
/// Completes when the operator presses Ctrl+C.
async fn interruption() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

pub(super) async fn ask(input: &mut Input, label: &str) -> Result<String> {
    output::prompt(format!("{label}> "));
    let mut line = String::new();
    input.read_line(&mut line).await.map_err(fault)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

async fn api(inv: &Invocation<'_>, cmd: ClientApiCommand) -> Result<Value> {
    inv.client.request(Command::ClientApi(Box::new(cmd))).await
}
fn usable(contract: &ModelContract) -> bool {
    contract.enabled && contract.inputs.contains(&ModelCallInput::Tools)
}

/// The name of a model the conversation can use.
pub(super) async fn named(inv: &Invocation<'_>, name: &str) -> Result<String> {
    let item: ModelContract = wire::decode(&api(inv, ClientApiCommand::Model(name.into())).await?)?;
    usable(&item).then(|| name.to_owned()).ok_or_else(|| {
        Failure::new(
            "project.model",
            format!("Model {name} is disabled or takes no tools"),
        )
    })
}
pub(super) async fn model(inv: &Invocation<'_>, input: &mut Input) -> Result<String> {
    if let Some(name) = inv.optional("model") {
        return named(inv, name).await;
    }
    let mut names = Vec::new();
    let mut after = None;
    loop {
        let page: ModelList = wire::decode(&api(inv, ClientApiCommand::Models { after }).await?)?;
        names.extend(page.items.into_iter().filter(usable).map(|m| m.model));
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    match names.as_slice() {
        [] => Err(Failure::new(
            "project.noModel",
            "The key is granted no enabled model that takes tools",
        )),
        [name] => Ok(name.clone()),
        _ => {
            if !io::stdin().is_terminal() {
                return Err(Failure::new("project.selectModel", names.join(", ")));
            }
            let places = names.len().to_string().len();
            for (index, name) in names.iter().enumerate() {
                output::notice(format!("  {:>places$}  {name}", index + 1));
            }
            let choice = ask(input, &inv.locale.t(M::ProjectModel)).await?;
            let choice = choice.trim();
            names
                .iter()
                .enumerate()
                .find(|(index, name)| {
                    (index + 1).to_string() == choice || name.eq_ignore_ascii_case(choice)
                })
                .map(|(_, name)| name.clone())
                .ok_or_else(|| {
                    Failure::new("project.model", format!("Model {choice} is not listed"))
                })
        }
    }
}

fn unfinished(status: &ModelCallStatus) -> bool {
    matches!(status, ModelCallStatus::Queued | ModelCallStatus::Running)
}
async fn result(inv: &Invocation<'_>, id: &str) -> Result<ModelCall> {
    let mut events = inv.client.callEvents(id, 0).await?;
    while let Some(event) = events.next().await? {
        if let Some(call) = event.call
            && !unfinished(&call.status)
        {
            return Ok(call);
        }
    }
    Err(Failure::new(
        "project.call",
        format!("The events of model call {id} ended before its result"),
    ))
}

pub(super) async fn approve(inv: &Invocation<'_>, input: &mut Input) -> Result<bool> {
    Ok(io::stdin().is_terminal()
        && io::stderr().is_terminal()
        && ask(input, &inv.locale.t(M::ProjectApprove))
            .await?
            .eq_ignore_ascii_case("y"))
}

async fn execute(
    inv: &Invocation<'_>,
    project: &mut Project,
    input: &mut Input,
    state: &mut Conversation<'_>,
    modelCall: &str,
    call: &ToolCall,
) -> io::Result<Value> {
    let other = |error: Failure| io::Error::other(error.details);
    if super::projectAsk::answers(&call.name) {
        return super::projectAsk::answer(inv, project, input, state, call)
            .await
            .map_err(other);
    }
    if call.name == "EditorDiagnostics" {
        let editor = state
            .editor
            .as_ref()
            .ok_or_else(|| io::Error::other("No editor is connected"))?;
        let file = call.arguments["path"]
            .as_str()
            .map(|path| project.root.join(path));
        return editor.diagnostics(file.as_deref()).await.map_err(other);
    }
    if call.name == "Workflow" {
        return workflow(inv, project, input, modelCall, call).await;
    }
    let action = project.prepare(call)?;
    let decision = match project.preview(&action) {
        None => Decision::Unasked,
        Some(preview) => {
            super::projectPreview::show(inv, &action, &preview);
            if state.auto && super::projectAuto::allows(inv, project, state, call, &preview).await {
                Decision::AutoMode
            } else if approve(inv, input).await.map_err(other)? {
                Decision::Operator
            } else {
                Decision::Denied
            }
        }
    };
    let home = crate::app::state::stateHome().map_err(other)?;
    project
        .resolve(
            &home,
            inv.submissionScope,
            modelCall,
            call,
            action,
            decision,
        )
        .await
}

/// Starts a workflow in the selected Host Session, once the operator approves.
async fn workflow(
    inv: &Invocation<'_>,
    project: &Project,
    input: &mut Input,
    modelCall: &str,
    call: &ToolCall,
) -> io::Result<Value> {
    use sha2::{Digest, Sha256};
    let other = |error: Failure| io::Error::other(error.details);
    if project.planning {
        return Err(io::Error::other("Plan mode is on"));
    }
    let session = super::projectHost::selected(inv).map_err(other)?;
    output::showNotice(&crate::present::record(
        &json!({"hostSession":session,"workflow":call.arguments}),
    ));
    if !approve(inv, input).await.map_err(other)? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "User approval not granted",
        ));
    }
    let key = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(modelCall, &call.id))?)
    );
    super::projectHost::submit(inv, &call.arguments, key)
        .await
        .map_err(other)
}

/// Makes a model call and waits for its reply.
pub(super) async fn complete(
    inv: &Invocation<'_>,
    model: &str,
    request: ModelCallRequest,
    active: &mut Option<String>,
) -> Result<(ModelCall, ModelCallMessage)> {
    let mut call: ModelCall = wire::decode(
        &api(
            inv,
            ClientApiCommand::CreateCall {
                model: model.into(),
                key: uuid::Uuid::new_v4().to_string(),
                request: Box::new(request),
            },
        )
        .await?,
    )?;
    if unfinished(&call.status) {
        *active = Some(call.id.clone());
        call = result(inv, &call.id).await?;
        *active = None;
    }
    if call.status != ModelCallStatus::Completed {
        return Err(match call.error {
            Some(error) => Failure {
                class: error.class,
                params: Box::new(error.params),
                ..Failure::new(&error.code, error.message)
            },
            None => Failure::new(
                "project.call",
                format!("Model call {}: {:?}", call.id, call.status),
            ),
        });
    }
    let reply = call.output.take().ok_or_else(|| {
        Failure::new(
            "project.call",
            format!("Model call {} has no output", call.id),
        )
    })?;
    Ok((call, reply))
}
/// A message of the operator. The first text is their own words.
pub(super) fn user(texts: Vec<String>) -> Result<ModelCallMessage> {
    let blocks: Vec<_> = texts
        .into_iter()
        .map(|text| json!({"kind":"text","text":text}))
        .collect();
    wire::decode(&json!({"role":"user","blocks":blocks}))
}
/// The text of a reply.
pub(super) fn spoken(reply: &ModelCallMessage) -> String {
    let texts: Vec<_> = reply
        .blocks
        .iter()
        .filter(|block| block.kind == "text")
        .filter_map(|block| block.text.as_deref())
        .collect();
    texts.join("\n\n")
}
fn offered(
    inv: &Invocation<'_>,
    state: &Conversation<'_>,
) -> Vec<armillaryProtocol::ModelCallTool> {
    let mut tools = armillaryProject::definitions();
    tools.extend(super::projectAsk::definitions(state.brief));
    if state.editor.is_some() {
        tools.push(super::projectEditor::definition());
    }
    if super::projectHost::selected(inv).is_ok() {
        tools.push(super::projectHost::definition());
    }
    tools
}

/// Runs one turn: model calls and their tools until the model answers.
async fn turn(
    inv: &Invocation<'_>,
    project: &mut Project,
    input: &mut Input,
    state: &mut Conversation<'_>,
    texts: Vec<String>,
) -> Result<()> {
    let model = state.choose(inv, input).await?;
    let mut messages = project.dialogue.start(user(texts)?);
    project.beginTurn();
    state.messaged = false;
    for _ in 0..TURN_CALLS {
        let request = ModelCallRequest {
            messages,
            after: project.dialogue.after(),
            tools: Some(offered(inv, state)),
            system: Some(state.system(project)),
            outputSchema: None,
            maxOutputTokens: None,
            controls: None,
        };
        let (call, reply) = complete(inv, &model, request, &mut state.active).await?;
        project.dialogue.advance(call.id.clone(), call.usage);
        project.dialogue.record(reply.clone());
        messages = Vec::new();
        let text = spoken(&reply);
        let calls: Vec<_> = reply
            .blocks
            .into_iter()
            .filter_map(|block| block.toolCall)
            .collect();
        // In brief mode the operator reads the messages sent to them, or a turn's last
        // words when it sent none.
        if !text.is_empty() && (!state.brief || (calls.is_empty() && !state.messaged)) {
            super::projectAsk::markdown(&text);
        }
        if calls.is_empty() {
            return project.completeTurn().map_err(fault);
        }
        let mut seen = HashSet::new();
        for tool in calls {
            if tool.id.is_empty() || !seen.insert(tool.id.clone()) {
                return Err(Failure::new(
                    "project.call",
                    format!("Model call {} repeats a tool call ID", call.id),
                ));
            }
            output::notice(&tool.name);
            let (content, isError) =
                match execute(inv, project, input, state, &call.id, &tool).await {
                    Ok(value) => {
                        if tool.name == "SendUserFile"
                            && let Some(path) = value["file"].as_str()
                        {
                            output::notice(path);
                        }
                        (value, false)
                    }
                    Err(error) => (json!({"error":error.to_string()}), true),
                };
            let message: ModelCallMessage = wire::decode(
                &json!({"role":"tool","blocks":[{"kind":"toolResult","toolResult":{"name":tool.name,"callId":tool.id,"content":content,"isError":isError,"artifacts":[]}}]}),
            )?;
            project.dialogue.record(message.clone());
            messages.push(message);
        }
    }
    Err(Failure::new(
        "project.turnLimit",
        format!("The turn reached {TURN_CALLS} model calls"),
    ))
}

/// Answers a question beside the conversation, which keeps no trace of it.
async fn aside(
    inv: &Invocation<'_>,
    project: &Project,
    input: &mut Input,
    state: &mut Conversation<'_>,
    question: &str,
) -> Result<()> {
    let model = state.choose(inv, input).await?;
    let question = user(vec![format!(
        "Answer this side question from the conversation so far, without calling tools:\n{question}"
    )])?;
    let request = ModelCallRequest {
        messages: project.dialogue.aside(question),
        after: project.dialogue.after(),
        // The calls the conversation already holds need their tools defined.
        tools: Some(offered(inv, state)),
        system: Some(state.system(project)),
        outputSchema: None,
        maxOutputTokens: None,
        controls: None,
    };
    let (call, reply) = complete(inv, &model, request, &mut state.active).await?;
    let text = spoken(&reply);
    if text.is_empty() {
        return Err(Failure::new(
            "project.call",
            format!("Model call {} holds no text", call.id),
        ));
    }
    super::projectAsk::markdown(&text);
    Ok(())
}

/// What a conversation keeps beside the dialogue itself.
pub(super) struct Conversation<'a> {
    pub(super) settings: &'a mut Settings,
    pub(super) model: Option<String>,
    /// Watch events and reports the model has not received.
    pub(super) updates: Vec<Value>,
    /// The model call the Host is running.
    pub(super) active: Option<String>,
    /// Whether the operator reads only the messages the model sends them.
    pub(super) brief: bool,
    /// Whether a message was sent to the operator in this turn.
    pub(super) messaged: bool,
    /// Whether a model may approve actions in the operator's place.
    pub(super) auto: bool,
    /// Whether the model reads the project's instruction files.
    instructions: bool,
    /// The editor the conversation is connected to.
    pub(super) editor: Option<super::projectEditor::Editor>,
}
impl Conversation<'_> {
    /// The model of the conversation, chosen when it is first needed.
    async fn choose(&mut self, inv: &Invocation<'_>, input: &mut Input) -> Result<String> {
        if let Some(model) = &self.model {
            return Ok(model.clone());
        }
        // The model chosen last, while the key may still call it.
        let kept = match &self.settings.projectModel {
            Some(kept) if inv.optional("model").is_none() => named(inv, kept).await.ok(),
            _ => None,
        };
        let model = match kept {
            Some(kept) => kept,
            None => model(inv, input).await?,
        };
        if self.settings.projectModel.as_ref() != Some(&model) {
            self.settings.projectModel = Some(model.clone());
            saveSettings(self.settings)?;
        }
        self.model = Some(model.clone());
        Ok(model)
    }
    fn system(&self, project: &Project) -> String {
        systemText(project, self.instructions, self.brief)
    }
}
fn systemText(project: &Project, instructions: bool, brief: bool) -> String {
    let mut text = project.system(instructions);
    if brief {
        text.push_str("\n\nBrief mode is on: the operator reads only what SendUserMessage sends. Send every reply with it. Before work that takes a while, acknowledge in one line; during it, report decisions and surprises; then send the result.");
    }
    text
}
/// Shows what the model is told before a conversation in this directory.
pub(in crate::app) fn system(brief: bool, bare: bool) -> Result<()> {
    let mut project = Project::open(&std::env::current_dir().map_err(fault)?).map_err(fault)?;
    if !bare {
        project.loadSkills(&configHome()?);
    }
    output::line(systemText(&project, !bare, brief));
    Ok(())
}

/// Runs the operator's line: a project command, or a turn of the model.
async fn respond(
    inv: &Invocation<'_>,
    project: &mut Project,
    input: &mut Input,
    state: &mut Conversation<'_>,
    message: String,
) -> Result<()> {
    use super::projectCommands::Outcome;
    if message.trim() == "/model" {
        state.model = None;
        state.settings.projectModel = None;
        output::notice(state.choose(inv, input).await?);
        return Ok(());
    }
    let mut texts = match super::projectCommands::command(inv, project, state, &message).await? {
        Outcome::Done => return Ok(()),
        Outcome::Aside(question) => return aside(inv, project, input, state, &question).await,
        Outcome::Prompt(texts) => texts,
        Outcome::Message => vec![message],
    };
    if let Some(editor) = &state.editor {
        match editor.context().await {
            Ok(context) => texts.extend(context),
            Err(error) => {
                report(inv, &error);
                state.editor = None;
            }
        }
    }
    if !state.updates.is_empty() {
        texts.push(format!(
            "Project observations:\n{}",
            serde_json::to_string(&state.updates).map_err(fault)?
        ));
    }
    turn(inv, project, input, state, texts).await?;
    state.updates.clear();
    Ok(())
}

/// Cancels the model call of an interrupted turn on the Host.
async fn cancel(inv: &Invocation<'_>, call: Option<String>) {
    let Some(call) = call else { return };
    let request = api(inv, ClientApiCommand::CancelCall(call.clone()));
    let error = match tokio::time::timeout(CANCEL_WAIT, request).await {
        Ok(Ok(_)) => return,
        Ok(Err(error)) => error.details,
        Err(_) => "The Host did not answer".into(),
    };
    report(
        inv,
        &Failure::new("project.cancel", format!("Model call {call}: {error}")),
    );
}

/// A path as a person writes it. Windows resolves one to a form that begins with `\\?\`.
fn shown(path: &std::path::Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned(),
    }
}
pub(super) async fn run(inv: &Invocation<'_>, settings: &mut Settings) -> Result<()> {
    if inv.jsonMode {
        return Err(Failure::new(
            "project.json",
            "A project conversation has no JSON form",
        ));
    }
    let mut project = Project::open(&std::env::current_dir().map_err(fault)?).map_err(fault)?;
    project
        .join(&crate::app::state::stateHome()?, inv.submissionScope)
        .map_err(fault)?;
    if !inv.arguments.get_flag("bare") {
        project.loadSkills(&configHome()?);
    }
    output::notice(inv.locale.t(M::ProjectRoot {
        path: &shown(&project.root),
    }));
    let mut update = if inv.client.isLocal() {
        None
    } else {
        crate::app::Updates::start(&server(inv), settings)
    };
    let mut input = input();
    let mut state = Conversation {
        settings,
        model: None,
        updates: Vec::new(),
        active: None,
        brief: inv.arguments.get_flag("brief"),
        messaged: false,
        auto: inv.arguments.get_flag("auto"),
        instructions: !inv.arguments.get_flag("bare"),
        editor: None,
    };
    let initial = inv.optional("message").map(str::to_owned);
    let once = initial.is_some();
    if !once
        && let Some(buddy) =
            super::projectBuddy::greeting(&crate::app::state::stateHome()?).map_err(fault)?
    {
        output::notice(buddy);
    }
    let result = converse(
        inv,
        &mut project,
        &mut input,
        &mut state,
        &mut update,
        initial,
    )
    .await;
    if let Some(worktree) = project.worktree() {
        output::notice(inv.locale.t(M::ProjectWorktreeKept {
            path: &shown(worktree.path()),
        }));
    }
    result
}
/// Takes the operator's lines until they end the conversation; with a message, that one only.
async fn converse(
    inv: &Invocation<'_>,
    project: &mut Project,
    input: &mut Input,
    state: &mut Conversation<'_>,
    update: &mut Option<crate::app::Updates>,
    mut initial: Option<String>,
) -> Result<()> {
    let once = initial.is_some();
    loop {
        match update.as_mut().and_then(crate::app::Updates::news) {
            Some(Ok(release)) => {
                output::notice(inv.locale.t(M::UpdateInstalled { release: &release }));
            }
            Some(Err(error)) => report(inv, &error),
            None => {}
        }
        let message = match initial.take() {
            Some(value) => value,
            None => tokio::select! {
                line = super::projectCommands::input(inv, input, project, &mut state.updates) => line?,
                () = interruption() => {
                    output::notice("");
                    return Ok(());
                }
            },
        };
        if message.trim().is_empty() {
            return Ok(());
        }
        let answered = tokio::select! {
            result = respond(inv, project, input, state, message) => Some(result),
            () = interruption() => None,
        };
        match answered {
            Some(Ok(())) => {}
            Some(Err(error)) => {
                project.abandonTurn();
                // A call whose events ended early may still run on the Host.
                cancel(inv, state.active.take()).await;
                if once {
                    return Err(error);
                }
                report(inv, &error);
            }
            None => {
                project.abandonTurn();
                output::notice(format!("\n{}", inv.locale.t(M::ProjectTurnStopped)));
                cancel(inv, state.active.take()).await;
            }
        }
        if once {
            return Ok(());
        }
    }
}
