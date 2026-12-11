//! The caller's identity, principals and keys, model calls and Recipe runs.
use super::{Invocation, RequestFile};
use crate::{
    App::{
        Arguments::ControlValues,
        Observe::{Terminal, Watch},
    },
    Messages::Message as M,
    Ports::{ClientApiCommand, Command},
    Transport::{Failure, Result},
    Wire::{Items, Text},
};
use ArmillaryProtocol::{
    AttentionItem, AttentionList, KeyCreate, LimitRequestBytes, ModelCallRequest, PrincipalAccess,
    PrincipalCreate, PrincipalStatus, RecipeRunRequest, ResourceGrant, ResourceGrantAll,
    ResourceGrantList, ResourceGrants,
};
use serde_json::{Value, json};

pub(super) async fn Execute(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Verb = Invocation.Command.Verb;
    let Command = match (Invocation.Command.Noun, Verb) {
        ("Auth", "Whoami") => ClientApiCommand::Identity,
        ("Principal", "List") => ClientApiCommand::Principals {
            After: Owned(Invocation, "After"),
        },
        ("Principal", "Get") => ClientApiCommand::Principal(Principal(Invocation)?),
        ("Principal", "Create") => ClientApiCommand::CreatePrincipal(PrincipalCreate {
            Id: Invocation.Text("Id")?.into(),
            Name: Invocation.Text("Name")?.into(),
            Access: Access(Invocation, None)?,
        }),
        ("Principal", "Access") => {
            let Current = PrincipalView(Invocation).await?;
            ClientApiCommand::SetAccess {
                Principal: Principal(Invocation)?,
                Access: Access(Invocation, Some(&Current.Access))?,
            }
        }
        ("Principal", "Disable" | "Enable") => ClientApiCommand::SetStatus {
            Principal: Principal(Invocation)?,
            Status: if Verb == "Disable" {
                PrincipalStatus::Disabled
            } else {
                PrincipalStatus::Active
            },
        },
        ("Key", "List") => ClientApiCommand::Keys {
            Principal: Principal(Invocation)?,
            After: Owned(Invocation, "After"),
        },
        ("Key", "Get" | "Revoke") => {
            let Key = Invocation.Text("KeyId")?.into();
            let Principal = Principal(Invocation)?;
            if Verb == "Get" {
                ClientApiCommand::Key { Principal, Key }
            } else {
                ClientApiCommand::RevokeKey { Principal, Key }
            }
        }
        ("Key", "Create") => {
            // A key without access options carries its principal's access.
            let Current = PrincipalView(Invocation).await?;
            ClientApiCommand::CreateKey {
                Principal: Principal(Invocation)?,
                Request: KeyCreate {
                    Name: Invocation.Text("Name")?.into(),
                    Access: Access(Invocation, Some(&Current.Access))?,
                    ExpiresAt: Owned(Invocation, "ExpiresAt"),
                },
            }
        }
        ("Model", "List") => ClientApiCommand::Models {
            After: Owned(Invocation, "After"),
        },
        ("Model", "Get") => ClientApiCommand::Model(Invocation.Text("Model")?.into()),
        ("Call", "Create") => return Create(Invocation).await,
        ("Call", "Preview") => ClientApiCommand::PreviewCall {
            Model: Invocation.Text("Model")?.into(),
            Request: Box::new(CallRequest(Invocation).await?),
        },
        ("Call", "List") => ClientApiCommand::Calls {
            After: Owned(Invocation, "After"),
        },
        ("Call", "Get") => ClientApiCommand::Call(Invocation.Text("Call")?.into()),
        ("Call", "Cancel") => ClientApiCommand::CancelCall(Invocation.Text("Call")?.into()),
        ("Call", "Watch") => return Follow(Invocation, Invocation.Text("Call")?).await,
        ("Recipe", "Save") => {
            let Family = crate::App::Configuration::Publish(
                Invocation.Client,
                Invocation.SubmissionScope,
                Some(("RecipeFamilies", Invocation.Text("File")?)),
            )
            .await?;
            if Invocation.JsonMode {
                return Ok(Some(Family));
            }
            crate::Output::Line(Invocation.Locale.T(M::RecipeFamilySaved));
            return Ok(None);
        }
        ("Recipe", "List") => ClientApiCommand::Recipes {
            After: Owned(Invocation, "After"),
        },
        ("Attention", "List") => ClientApiCommand::Attention {
            After: Owned(Invocation, "After"),
        },
        ("Attention", "Watch") => return WatchAttention(Invocation).await,
        ("Attention", "Seen") => ClientApiCommand::MarkSeen {
            Session: Invocation.Text("Session")?.into(),
            Cursor: Invocation.Text("Cursor")?.into(),
        },
        ("Recipe", "Get") => ClientApiCommand::Recipe(Invocation.Text("Recipe")?.into()),
        ("Recipe", "Run") => return RunRecipe(Invocation).await,
        ("Worktree", "List") => ClientApiCommand::Worktrees {
            Workspace: Invocation.Text("Workspace")?.into(),
        },
        ("Worktree", "Remove") => ClientApiCommand::RemoveWorktree {
            Worktree: Invocation.Text("Worktree")?.into(),
            Request: ArmillaryProtocol::WorktreeRemoveRequest {
                DiscardChanges: Some(Invocation.Arguments.get_flag("Discard")),
            },
        },
        _ => return Err(Failure::New("Argument.Command", "Unknown command")),
    };
    let Response = Invocation
        .Client
        .Request(Command::ClientApi(Box::new(Command)))
        .await?;
    if Invocation.JsonMode {
        return Ok(Some(Response));
    }
    match (Invocation.Command.Noun, Verb) {
        ("Auth", "Whoami") => Identity(Invocation, &Response),
        ("Key", "Create") => Issued(Invocation, &Response),
        ("Attention", "List") => Attention(Invocation, &Response),
        ("Attention", "Seen") => {
            crate::Output::Line(Invocation.Locale.T(M::AttentionSeenThrough {
                Session: Text(&Response, "SessionId")?,
                Cursor: Text(&Response, "Cursor")?,
            }));
            Ok(None)
        }
        ("Principal" | "Key" | "Call" | "Recipe", "List" | "Models") => List(Invocation, &Response),
        ("Worktree", "List") => {
            crate::Output::Show(&crate::Views::Worktrees(
                Invocation.Locale,
                &Response,
                crate::Output::Columns(),
            )?);
            Ok(None)
        }
        ("Worktree", "Remove") => {
            crate::Worktrees::PrintRemoval(Invocation.Locale, &Response)?;
            Ok(None)
        }
        _ => Ok(Some(Response)),
    }
}
fn Owned(Invocation: &Invocation<'_>, Name: &str) -> Option<String> {
    Invocation.Optional(Name).map(str::to_owned)
}
fn Principal(Invocation: &Invocation<'_>) -> Result<String> {
    Ok(Invocation.Text("Principal")?.into())
}
async fn PrincipalView(Invocation: &Invocation<'_>) -> Result<ArmillaryProtocol::PrincipalView> {
    let View = Invocation
        .Client
        .Request(Command::ClientApi(Box::new(ClientApiCommand::Principal(
            Principal(Invocation)?,
        ))))
        .await?;
    crate::Wire::Decode(&View)
}
/// A resource grant: `all`, or comma-separated IDs; `none` grants nothing.
fn Grant(Text: &str) -> ResourceGrant {
    match Text {
        "All" => ResourceGrant::All(ResourceGrantAll { Kind: "All".into() }),
        "None" | "" => ResourceGrant::Ids(ResourceGrantList {
            Kind: "Ids".into(),
            Ids: Vec::new(),
        }),
        Ids => ResourceGrant::Ids(ResourceGrantList {
            Kind: "Ids".into(),
            Ids: Ids.split(',').map(|Id| Id.trim().to_owned()).collect(),
        }),
    }
}
/// The access the options name; an option left out keeps `base`, and
/// grants nothing without one.
fn Access(Invocation: &Invocation<'_>, Base: Option<&PrincipalAccess>) -> Result<PrincipalAccess> {
    let Named = Invocation.Arguments.get_many::<String>("Scope");
    let Scopes = match (Named, Base) {
        (Some(Scopes), _) => Scopes
            .map(|Scope| crate::Wire::Decode(&json!(Scope)))
            .collect::<Result<Vec<_>>>()?,
        (None, Some(Base)) => Base.Scopes.clone(),
        (None, None) => Vec::new(),
    };
    let Resource =
        |Name: &str, Kept: Option<&ResourceGrant>| match (Invocation.Optional(Name), Kept) {
            (Some(Text), _) => Grant(Text),
            (None, Some(Kept)) => Kept.clone(),
            (None, None) => Grant("None"),
        };
    Ok(PrincipalAccess {
        Scopes,
        Grants: ResourceGrants {
            Models: Resource("Models", Base.map(|Base| &Base.Grants.Models)),
            Recipes: Resource("Recipes", Base.map(|Base| &Base.Grants.Recipes)),
            Workspaces: Resource("Workspaces", Base.map(|Base| &Base.Grants.Workspaces)),
        },
    })
}
fn Identity(Invocation: &Invocation<'_>, Response: &Value) -> Result<Option<Value>> {
    let Locale = Invocation.Locale;
    let Credential = &Response["Credential"];
    if Credential["Kind"] == "LocalOwner" {
        crate::Output::Line(Locale.T(M::IdentityLocalOwner));
        return Ok(None);
    }
    crate::Output::Line(Locale.T(M::IdentityPrincipal {
        Principal: Text(&Response["Principal"], "Id")?,
        Name: Text(&Response["Principal"], "Name")?,
    }));
    crate::Output::Line(Locale.T(M::IdentityCredential {
        Kind: Text(Credential, "Kind")?,
        Key: Text(Credential, "KeyId")?,
    }));
    let Scopes: Vec<_> = Items(&Response["Access"], "Scopes")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    crate::Output::Line(Locale.T(M::IdentityScopes {
        Scopes: &Scopes.join(", "),
    }));
    Ok(None)
}
fn Issued(Invocation: &Invocation<'_>, Response: &Value) -> Result<Option<Value>> {
    crate::Output::Notice(Invocation.Locale.T(M::KeyIssuedOnce {
        Key: Text(&Response["Key"], "KeyId")?,
    }));
    crate::Output::Line(Text(Response, "Secret")?);
    Ok(None)
}
/// The attention items, those that need the person first, then the cursor the list was read at.
fn Attention(Invocation: &Invocation<'_>, Response: &Value) -> Result<Option<Value>> {
    crate::Output::Show(&crate::Views::Attention(
        Invocation.Locale,
        Response,
        crate::Output::Columns(),
    )?);
    Ok(None)
}
/// One attention event row: the cells of its item under no header.
fn AttentionRow(
    Locale: &crate::Locale,
    Mark: &str,
    Item: &AttentionItem,
) -> Result<crate::Present::Text> {
    let mut Row = vec![crate::Present::Dim(format!("{Mark} "))];
    for Cell in crate::Views::AttentionCells(Locale, Item)? {
        Row.extend(Cell);
        Row.push(crate::Present::Plain("  "));
    }
    let mut Text = crate::Present::Text::default();
    Text.Row(Row);
    Ok(Text)
}
/// Follows the attention events after `--after`, else after the current list, until the stream ends.
async fn WatchAttention(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let After = match Invocation.Optional("After") {
        Some(_) => Invocation.Number("After", 0)?,
        None => {
            let Response = Invocation
                .Client
                .Request(Command::ClientApi(Box::new(ClientApiCommand::Attention {
                    After: None,
                })))
                .await?;
            let List: AttentionList = crate::Wire::Decode(&Response)?;
            List.Cursor
                .parse()
                .map_err(|_| Failure::New("Protocol.Invalid", "Invalid attention cursor"))?
        }
    };
    let mut Events = Invocation.Client.AttentionEvents(After).await?;
    while let Some(Event) = Events.Next().await? {
        if Invocation.JsonMode {
            crate::Output::Line(json!(Event));
            continue;
        }
        match &Event.Item {
            Some(Item) if Event.Kind == "Attention.Upserted" => {
                crate::Output::Show(&AttentionRow(Invocation.Locale, "+", Item)?)
            }
            _ => crate::Output::Line(format!("- {}", Event.ItemId)),
        }
    }
    Err(Failure::New(
        "Connection.Stream",
        "Attention event stream ended",
    ))
}
/// A page as a table, then the cursor of the next page.
fn List(Invocation: &Invocation<'_>, Response: &Value) -> Result<Option<Value>> {
    crate::Output::Show(&crate::Views::Page(
        Invocation.Locale,
        Invocation.Command,
        Response,
        crate::Output::Columns(),
    )?);
    Ok(None)
}

/// The request of `call create` and `call preview`: a request file, or one
/// user message with the options that refine it.
async fn CallRequest(Invocation: &Invocation<'_>) -> Result<ModelCallRequest> {
    let mut Body = match Invocation.Optional("File") {
        Some(Path) => RequestFile(Path, LimitRequestBytes, "Call request").await?,
        None => json!({"Messages": [{"Role": "User", "Blocks": [
            {"Kind": "Text", "Text": Invocation.Text("Message")?}
        ]}]}),
    };
    for Name in ["System", "After"] {
        if let Some(Value) = Invocation.Optional(Name) {
            Body[Name] = json!(Value);
        }
    }
    if let Some(Limit) = Invocation.Optional("MaxOutputTokens") {
        Body["MaxOutputTokens"] = json!(
            Limit
                .parse::<u64>()
                .map_err(|_| Failure::New("Argument.Number", "MaxOutputTokens"))?
        );
    }
    if let Some(Path) = Invocation.Optional("OutputSchema") {
        Body["OutputSchema"] = RequestFile(Path, LimitRequestBytes, "Output schema").await?;
    }
    if let Some(Controls) = ControlValues(Invocation.Arguments)? {
        Body["Controls"] = json!(Controls);
    }
    ArmillaryProtocol::ValidateDocument("ModelCallRequest", &Body)
        .map_err(|Error| Failure::New("Argument.Request", Error))?;
    crate::Wire::Decode(&Body)
}
async fn Create(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Detach = Invocation.Arguments.get_flag("Detach");
    if Detach && Invocation.Client.IsLocal() {
        return Err(Failure::New(
            "Argument.LocalDetach",
            "Local foreground execution cannot detach; use a server Host",
        ));
    }
    let Request = CallRequest(Invocation).await?;
    let Key = match Invocation.Optional("Key") {
        Some(Key) => Key.to_owned(),
        None => {
            let Key = uuid::Uuid::new_v4().to_string();
            // The key repeats this call without a second one.
            if !Invocation.JsonMode {
                crate::Output::Notice(Invocation.Locale.T(M::CallKey { Key: &Key }));
            }
            Key
        }
    };
    let Call = Invocation
        .Client
        .Request(Command::ClientApi(Box::new(ClientApiCommand::CreateCall {
            Model: Invocation.Text("Model")?.into(),
            Key,
            Request: Box::new(Request),
        })))
        .await?;
    if Detach {
        return Ok(Some(Call));
    }
    Follow(Invocation, Text(&Call, "Id")?).await
}
/// Prints a call's output as it streams and ends with its outcome.
async fn Follow(Invocation: &Invocation<'_>, Call: &str) -> Result<Option<Value>> {
    let Locale = Invocation.Locale;
    let mut Events = Invocation.Client.CallEvents(Call, 0).await?;
    let mut Streamed = false;
    while let Some(Event) = Events.Next().await? {
        if Invocation.JsonMode {
            crate::Output::Line(json!(Event));
        }
        if let Some(Delta) = &Event.Delta {
            if let Some(Text) = Delta.Text.as_deref().filter(|_| Delta.Kind == "Text") {
                if !Invocation.JsonMode {
                    crate::Output::Text(Text);
                }
                Streamed = true;
            }
            continue;
        }
        let Some(View) = Event.Call.filter(|_| Event.Kind != "Call.Accepted") else {
            continue;
        };
        if !Invocation.JsonMode {
            if !Streamed {
                for Block in View.Output.iter().flat_map(|Output| &Output.Blocks) {
                    if let Some(Text) = Block.Text.as_deref() {
                        crate::Output::Text(Text);
                    }
                }
            }
            crate::Output::Line("");
            let State = crate::Wire::Name(&View.Status)?;
            crate::Output::Notice(Locale.T(M::CallEnded {
                Call,
                State: &Locale.State(&State),
            }));
        }
        return match View.Status {
            ArmillaryProtocol::ModelCallStatus::Completed => Ok(None),
            _ => Err(match View.Error {
                Some(Error) => Failure::New(&Error.Code, Error.Message),
                None => Failure::New("Call.Incomplete", crate::Wire::Name(&View.Status)?),
            }),
        };
    }
    Err(Failure::New(
        "Connection.Stream",
        "Call event stream ended before the call",
    ))
}
async fn RunRecipe(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Detach = Invocation.Arguments.get_flag("Detach");
    if Detach && Invocation.Client.IsLocal() {
        return Err(Failure::New(
            "Argument.LocalDetach",
            "Local foreground execution cannot detach; use a server Host",
        ));
    }
    let Request: RecipeRunRequest = crate::Wire::Decode(&json!({
        "WorkspaceId": Invocation.Text("Workspace")?,
        "Model": Invocation.Optional("Model"),
        "Controls": ControlValues(Invocation.Arguments)?,
        "Worktree": Invocation.Optional("Worktree").map(|Name| json!({"Name": Name})),
        "Run": {"Input": Invocation.Text("Message")?},
    }))?;
    let Key = Invocation
        .Optional("Key")
        .map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned);
    let View = Invocation
        .Client
        .Request(Command::ClientApi(Box::new(ClientApiCommand::RunRecipe {
            Recipe: Invocation.Text("Recipe")?.into(),
            Key,
            Request: Box::new(Request),
        })))
        .await?;
    let Run = &View["Run"];
    if Detach || Terminal(Text(Run, "State")?) {
        return Ok(Some(View));
    }
    let Session = Text(&View, "SessionId")?;
    if !Invocation.JsonMode {
        crate::Output::Notice(Invocation.Locale.T(M::RunAccepted {
            Run: Text(Run, "Id")?,
        }));
    }
    Watch(
        Invocation.Client,
        Invocation.Locale,
        Session,
        0,
        Some(Text(Run, "Id")?),
        Invocation.JsonMode,
    )
    .await?;
    Ok(None)
}
