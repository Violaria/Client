//! The caller's identity, principals and keys, model calls and Recipe runs.
use super::{Invocation, requestFile};
use crate::{
    App::{
        Arguments::controlValues,
        Observe::{terminal, watch},
    },
    Messages::Message as M,
    Ports::{ClientApiCommand, Command},
    Transport::{Failure, Result},
    Wire::{items, text},
};
use ArmillaryProtocol::{
    AttentionItem, AttentionList, KeyCreate, LimitRequestBytes, ModelCallRequest,
    PrincipalAccess, PrincipalCreate, PrincipalStatus, RecipeRunRequest, ResourceGrant,
    ResourceGrantAll, ResourceGrantList, ResourceGrants,
};
use serde_json::{Value, json};

pub(super) async fn execute(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let verb = invocation.command.verb;
    let command = match (invocation.command.noun, verb) {
        ("auth", "whoami") => ClientApiCommand::Identity,
        ("principal", "list") => ClientApiCommand::Principals {
            after: owned(invocation, "after"),
        },
        ("principal", "get") => ClientApiCommand::Principal(principal(invocation)?),
        ("principal", "create") => ClientApiCommand::CreatePrincipal(PrincipalCreate {
            id: invocation.text("id")?.into(),
            name: invocation.text("name")?.into(),
            access: access(invocation, None)?,
        }),
        ("principal", "access") => {
            let current = principalView(invocation).await?;
            ClientApiCommand::SetAccess {
                principal: principal(invocation)?,
                access: access(invocation, Some(&current.access))?,
            }
        }
        ("principal", "disable" | "enable") => ClientApiCommand::SetStatus {
            principal: principal(invocation)?,
            status: if verb == "disable" {
                PrincipalStatus::Disabled
            } else {
                PrincipalStatus::Active
            },
        },
        ("key", "list") => ClientApiCommand::Keys {
            principal: principal(invocation)?,
            after: owned(invocation, "after"),
        },
        ("key", "get" | "revoke") => {
            let key = invocation.text("keyId")?.into();
            let principal = principal(invocation)?;
            if verb == "get" {
                ClientApiCommand::Key { principal, key }
            } else {
                ClientApiCommand::RevokeKey { principal, key }
            }
        }
        ("key", "create") => {
            // A key without access options carries its principal's access.
            let current = principalView(invocation).await?;
            ClientApiCommand::CreateKey {
                principal: principal(invocation)?,
                request: KeyCreate {
                    name: invocation.text("name")?.into(),
                    access: access(invocation, Some(&current.access))?,
                    expiresAt: owned(invocation, "expiresAt"),
                },
            }
        }
        ("model", "list") => ClientApiCommand::Models {
            after: owned(invocation, "after"),
        },
        ("model", "get") => ClientApiCommand::Model(invocation.text("model")?.into()),
        ("call", "create") => return create(invocation).await,
        ("call", "preview") => ClientApiCommand::PreviewCall {
            model: invocation.text("model")?.into(),
            request: Box::new(callRequest(invocation).await?),
        },
        ("call", "list") => ClientApiCommand::Calls {
            after: owned(invocation, "after"),
        },
        ("call", "get") => ClientApiCommand::Call(invocation.text("call")?.into()),
        ("call", "cancel") => ClientApiCommand::CancelCall(invocation.text("call")?.into()),
        ("call", "watch") => return follow(invocation, invocation.text("call")?).await,
        ("recipe", "save") => {
            let family = crate::App::Configuration::publish(
                invocation.client,
                invocation.submissionScope,
                Some(("recipeFamilies", invocation.text("file")?)),
            )
            .await?;
            if invocation.jsonMode {
                return Ok(Some(family));
            }
            crate::Output::line(invocation.locale.t(M::RecipeFamilySaved));
            return Ok(None);
        }
        ("recipe", "list") => ClientApiCommand::Recipes {
            after: owned(invocation, "after"),
        },
        ("attention", "list") => ClientApiCommand::Attention {
            after: owned(invocation, "after"),
        },
        ("attention", "watch") => return watchAttention(invocation).await,
        ("attention", "seen") => ClientApiCommand::MarkSeen {
            session: invocation.text("session")?.into(),
            cursor: invocation.text("cursor")?.into(),
        },
        ("recipe", "get") => ClientApiCommand::Recipe(invocation.text("recipe")?.into()),
        ("recipe", "run") => return runRecipe(invocation).await,
        ("worktree", "list") => ClientApiCommand::Worktrees {
            workspace: invocation.text("workspace")?.into(),
        },
        ("worktree", "remove") => ClientApiCommand::RemoveWorktree {
            worktree: invocation.text("worktree")?.into(),
            request: ArmillaryProtocol::WorktreeRemoveRequest {
                discardChanges: Some(invocation.arguments.get_flag("discard")),
            },
        },
        _ => return Err(Failure::new("argument.command", "Unknown command")),
    };
    let response = invocation
        .client
        .request(Command::ClientApi(Box::new(command)))
        .await?;
    if invocation.jsonMode {
        return Ok(Some(response));
    }
    match (invocation.command.noun, verb) {
        ("auth", "whoami") => identity(invocation, &response),
        ("key", "create") => issued(invocation, &response),
        ("attention", "list") => attention(invocation, &response),
        ("attention", "seen") => {
            crate::Output::line(invocation.locale.t(M::AttentionSeenThrough {
                session: text(&response, "sessionId")?,
                cursor: text(&response, "cursor")?,
            }));
            Ok(None)
        }
        ("principal" | "key" | "call" | "recipe", "list" | "models") => list(invocation, &response),
        ("worktree", "list") => {
            crate::Output::show(&crate::Views::worktrees(
                invocation.locale,
                &response,
                crate::Output::columns(),
            )?);
            Ok(None)
        }
        ("worktree", "remove") => {
            crate::Worktrees::printRemoval(invocation.locale, &response)?;
            Ok(None)
        }
        _ => Ok(Some(response)),
    }
}
fn owned(invocation: &Invocation<'_>, name: &str) -> Option<String> {
    invocation.optional(name).map(str::to_owned)
}
fn principal(invocation: &Invocation<'_>) -> Result<String> {
    Ok(invocation.text("principal")?.into())
}
async fn principalView(invocation: &Invocation<'_>) -> Result<ArmillaryProtocol::PrincipalView> {
    let view = invocation
        .client
        .request(Command::ClientApi(Box::new(ClientApiCommand::Principal(
            principal(invocation)?,
        ))))
        .await?;
    crate::Wire::decode(&view)
}
/// A resource grant: `all`, or comma-separated IDs; `none` grants nothing.
fn grant(text: &str) -> ResourceGrant {
    match text {
        "all" => ResourceGrant::All(ResourceGrantAll { kind: "all".into() }),
        "none" | "" => ResourceGrant::Ids(ResourceGrantList {
            kind: "ids".into(),
            ids: Vec::new(),
        }),
        ids => ResourceGrant::Ids(ResourceGrantList {
            kind: "ids".into(),
            ids: ids.split(',').map(|id| id.trim().to_owned()).collect(),
        }),
    }
}
/// The access the options name; an option left out keeps `base`, and
/// grants nothing without one.
fn access(invocation: &Invocation<'_>, base: Option<&PrincipalAccess>) -> Result<PrincipalAccess> {
    let named = invocation.arguments.get_many::<String>("scope");
    let scopes = match (named, base) {
        (Some(scopes), _) => scopes
            .map(|scope| crate::Wire::decode(&json!(scope)))
            .collect::<Result<Vec<_>>>()?,
        (None, Some(base)) => base.scopes.clone(),
        (None, None) => Vec::new(),
    };
    let resource =
        |name: &str, kept: Option<&ResourceGrant>| match (invocation.optional(name), kept) {
            (Some(text), _) => grant(text),
            (None, Some(kept)) => kept.clone(),
            (None, None) => grant("none"),
        };
    Ok(PrincipalAccess {
        scopes,
        grants: ResourceGrants {
            models: resource("models", base.map(|base| &base.grants.models)),
            recipes: resource("recipes", base.map(|base| &base.grants.recipes)),
            workspaces: resource("workspaces", base.map(|base| &base.grants.workspaces)),
        },
    })
}
fn identity(invocation: &Invocation<'_>, response: &Value) -> Result<Option<Value>> {
    let locale = invocation.locale;
    let credential = &response["credential"];
    if credential["kind"] == "localOwner" {
        crate::Output::line(locale.t(M::IdentityLocalOwner));
        return Ok(None);
    }
    crate::Output::line(locale.t(M::IdentityPrincipal {
        principal: text(&response["principal"], "id")?,
        name: text(&response["principal"], "name")?,
    }));
    crate::Output::line(locale.t(M::IdentityCredential {
        kind: text(credential, "kind")?,
        key: text(credential, "keyId")?,
    }));
    let scopes: Vec<_> = items(&response["access"], "scopes")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    crate::Output::line(locale.t(M::IdentityScopes {
        scopes: &scopes.join(", "),
    }));
    Ok(None)
}
fn issued(invocation: &Invocation<'_>, response: &Value) -> Result<Option<Value>> {
    crate::Output::notice(invocation.locale.t(M::KeyIssuedOnce {
        key: text(&response["key"], "keyId")?,
    }));
    crate::Output::line(text(response, "secret")?);
    Ok(None)
}
/// The attention items, those that need the person first, then the cursor the list was read at.
fn attention(invocation: &Invocation<'_>, response: &Value) -> Result<Option<Value>> {
    crate::Output::show(&crate::Views::attention(
        invocation.locale,
        response,
        crate::Output::columns(),
    )?);
    Ok(None)
}
/// One attention event row: the cells of its item under no header.
fn attentionRow(
    locale: &crate::Locale,
    mark: &str,
    item: &AttentionItem,
) -> Result<crate::Present::Text> {
    let mut row = vec![crate::Present::dim(format!("{mark} "))];
    for cell in crate::Views::attentionCells(locale, item)? {
        row.extend(cell);
        row.push(crate::Present::plain("  "));
    }
    let mut text = crate::Present::Text::default();
    text.row(row);
    Ok(text)
}
/// Follows the attention events after `--after`, else after the current list, until the stream ends.
async fn watchAttention(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let after = match invocation.optional("after") {
        Some(_) => invocation.number("after", 0)?,
        None => {
            let response = invocation
                .client
                .request(Command::ClientApi(Box::new(ClientApiCommand::Attention {
                    after: None,
                })))
                .await?;
            let list: AttentionList = crate::Wire::decode(&response)?;
            list.cursor
                .parse()
                .map_err(|_| Failure::new("protocol.invalid", "Invalid attention cursor"))?
        }
    };
    let mut events = invocation.client.attentionEvents(after).await?;
    while let Some(event) = events.next().await? {
        if invocation.jsonMode {
            crate::Output::line(json!(event));
            continue;
        }
        match &event.item {
            Some(item) if event.kind == "attention.upserted" => {
                crate::Output::show(&attentionRow(invocation.locale, "+", item)?)
            }
            _ => crate::Output::line(format!("- {}", event.itemId)),
        }
    }
    Err(Failure::new(
        "connection.stream",
        "Attention event stream ended",
    ))
}
/// A page as a table, then the cursor of the next page.
fn list(invocation: &Invocation<'_>, response: &Value) -> Result<Option<Value>> {
    crate::Output::show(&crate::Views::page(
        invocation.locale,
        invocation.command,
        response,
        crate::Output::columns(),
    )?);
    Ok(None)
}

/// The request of `call create` and `call preview`: a request file, or one
/// user message with the options that refine it.
async fn callRequest(invocation: &Invocation<'_>) -> Result<ModelCallRequest> {
    let mut body = match invocation.optional("file") {
        Some(path) => requestFile(path, LimitRequestBytes, "Call request").await?,
        None => json!({"messages": [{"role": "user", "blocks": [
            {"kind": "text", "text": invocation.text("message")?}
        ]}]}),
    };
    for name in ["system", "after"] {
        if let Some(value) = invocation.optional(name) {
            body[name] = json!(value);
        }
    }
    if let Some(limit) = invocation.optional("maxOutputTokens") {
        body["maxOutputTokens"] = json!(
            limit
                .parse::<u64>()
                .map_err(|_| Failure::new("argument.number", "maxOutputTokens"))?
        );
    }
    if let Some(path) = invocation.optional("outputSchema") {
        body["outputSchema"] = requestFile(path, LimitRequestBytes, "Output schema").await?;
    }
    if let Some(controls) = controlValues(invocation.arguments)? {
        body["controls"] = json!(controls);
    }
    ArmillaryProtocol::ValidateDocument("ModelCallRequest", &body)
        .map_err(|error| Failure::new("argument.request", error))?;
    crate::Wire::decode(&body)
}
async fn create(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let detach = invocation.arguments.get_flag("detach");
    if detach && invocation.client.isLocal() {
        return Err(Failure::new(
            "argument.localDetach",
            "Local foreground execution cannot detach; use a server Host",
        ));
    }
    let request = callRequest(invocation).await?;
    let key = match invocation.optional("key") {
        Some(key) => key.to_owned(),
        None => {
            let key = uuid::Uuid::new_v4().to_string();
            // The key repeats this call without a second one.
            if !invocation.jsonMode {
                crate::Output::notice(invocation.locale.t(M::CallKey { key: &key }));
            }
            key
        }
    };
    let call = invocation
        .client
        .request(Command::ClientApi(Box::new(ClientApiCommand::CreateCall {
            model: invocation.text("model")?.into(),
            key,
            request: Box::new(request),
        })))
        .await?;
    if detach {
        return Ok(Some(call));
    }
    follow(invocation, text(&call, "id")?).await
}
/// Prints a call's output as it streams and ends with its outcome.
async fn follow(invocation: &Invocation<'_>, call: &str) -> Result<Option<Value>> {
    let locale = invocation.locale;
    let mut events = invocation.client.callEvents(call, 0).await?;
    let mut streamed = false;
    while let Some(event) = events.next().await? {
        if invocation.jsonMode {
            crate::Output::line(json!(event));
        }
        if let Some(delta) = &event.delta {
            if let Some(text) = delta.text.as_deref().filter(|_| delta.kind == "text") {
                if !invocation.jsonMode {
                    crate::Output::text(text);
                }
                streamed = true;
            }
            continue;
        }
        let Some(view) = event.call.filter(|_| event.kind != "call.accepted") else {
            continue;
        };
        if !invocation.jsonMode {
            if !streamed {
                for block in view.output.iter().flat_map(|output| &output.blocks) {
                    if let Some(text) = block.text.as_deref() {
                        crate::Output::text(text);
                    }
                }
            }
            crate::Output::line("");
            let state = crate::Wire::name(&view.status)?;
            crate::Output::notice(locale.t(M::CallEnded {
                call,
                state: &locale.state(&state),
            }));
        }
        return match view.status {
            ArmillaryProtocol::ModelCallStatus::Completed => Ok(None),
            _ => Err(match view.error {
                Some(error) => Failure::new(&error.code, error.message),
                None => Failure::new("call.incomplete", crate::Wire::name(&view.status)?),
            }),
        };
    }
    Err(Failure::new(
        "connection.stream",
        "Call event stream ended before the call",
    ))
}
async fn runRecipe(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let detach = invocation.arguments.get_flag("detach");
    if detach && invocation.client.isLocal() {
        return Err(Failure::new(
            "argument.localDetach",
            "Local foreground execution cannot detach; use a server Host",
        ));
    }
    let request: RecipeRunRequest = crate::Wire::decode(&json!({
        "workspaceId": invocation.text("workspace")?,
        "model": invocation.optional("model"),
        "controls": controlValues(invocation.arguments)?,
        "worktree": invocation.optional("worktree").map(|name| json!({"name": name})),
        "run": {"input": invocation.text("message")?},
    }))?;
    let key = invocation
        .optional("key")
        .map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned);
    let view = invocation
        .client
        .request(Command::ClientApi(Box::new(ClientApiCommand::RunRecipe {
            recipe: invocation.text("recipe")?.into(),
            key,
            request: Box::new(request),
        })))
        .await?;
    let run = &view["run"];
    if detach || terminal(text(run, "state")?) {
        return Ok(Some(view));
    }
    let session = text(&view, "sessionId")?;
    if !invocation.jsonMode {
        crate::Output::notice(invocation.locale.t(M::RunAccepted {
            run: text(run, "id")?,
        }));
    }
    watch(
        invocation.client,
        invocation.locale,
        session,
        0,
        Some(text(run, "id")?),
        invocation.jsonMode,
    )
    .await?;
    Ok(None)
}
