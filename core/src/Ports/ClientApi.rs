//! The client API: the caller's identity, principals and their keys, the
//! models a key may call and its calls, and the Recipe catalog.
use super::*;
use ArmillaryProtocol::*;

#[derive(Clone, Debug)]
pub enum ClientApiCommand {
    Identity,
    Principals {
        After: Option<String>,
    },
    Principal(String),
    CreatePrincipal(PrincipalCreate),
    SetAccess {
        Principal: String,
        Access: PrincipalAccess,
    },
    SetStatus {
        Principal: String,
        Status: PrincipalStatus,
    },
    Keys {
        Principal: String,
        After: Option<String>,
    },
    Key {
        Principal: String,
        Key: String,
    },
    CreateKey {
        Principal: String,
        Request: KeyCreate,
    },
    RevokeKey {
        Principal: String,
        Key: String,
    },
    Models {
        After: Option<String>,
    },
    Model(String),
    CreateCall {
        Model: String,
        Key: String,
        Request: Box<ModelCallRequest>,
    },
    PreviewCall {
        Model: String,
        Request: Box<ModelCallRequest>,
    },
    Calls {
        After: Option<String>,
    },
    Call(String),
    CancelCall(String),
    Recipes {
        After: Option<String>,
    },
    Recipe(String),
    RunRecipe {
        Recipe: String,
        Key: String,
        Request: Box<RecipeRunRequest>,
    },
    Attention {
        After: Option<String>,
    },
    MarkSeen {
        Session: String,
        Cursor: String,
    },
    Worktrees {
        Workspace: String,
    },
    RemoveWorktree {
        Worktree: String,
        Request: WorktreeRemoveRequest,
    },
}
impl ClientApiCommand {
    /// The Protocol object the response is.
    pub fn Response(&self) -> &'static str {
        match self {
            Self::Identity => "AuthIdentity",
            Self::Principals { .. } => "PrincipalList",
            Self::Principal(_)
            | Self::CreatePrincipal(_)
            | Self::SetAccess { .. }
            | Self::SetStatus { .. } => "PrincipalView",
            Self::Keys { .. } => "KeyList",
            Self::Key { .. } | Self::RevokeKey { .. } => "KeyView",
            Self::CreateKey { .. } => "KeyIssued",
            Self::Models { .. } => "ModelList",
            Self::Model(_) => "ModelContract",
            Self::CreateCall { .. } | Self::Call(_) | Self::CancelCall(_) => "ModelCall",
            Self::PreviewCall { .. } => "ModelCallPreview",
            Self::Calls { .. } => "ModelCallPage",
            Self::Recipes { .. } => "RecipeList",
            Self::Recipe(_) => "RecipeContract",
            Self::RunRecipe { .. } => "RecipeRunView",
            Self::Attention { .. } => "AttentionList",
            Self::MarkSeen { .. } => "SessionSeen",
            Self::Worktrees { .. } => "WorktreeList",
            Self::RemoveWorktree { .. } => "WorktreeRemoval",
        }
    }
    pub(super) async fn Remote(self, Client: &Transport::Client) -> Result<Value> {
        let Schema = self.Response();
        let Principal =
            |Operation: Operation, Id: &str| Operation.Endpoint(&[("PrincipalId", Identifier(Id))]);
        let Key = |Operation: Operation, Id: &str, Key: &str| {
            Operation.Endpoint(&[("PrincipalId", Identifier(Id)), ("KeyId", Identifier(Key))])
        };
        let (Endpoint, Body, Idempotency) = match self {
            Self::Identity => (Operation::CurrentIdentity.Endpoint(&[])?, None, None),
            Self::Principals { After } => (
                Operation::ListPrincipals
                    .Endpoint(&[])?
                    .WithOptional("After", After),
                None,
                None,
            ),
            Self::Principal(Id) => (Principal(Operation::GetPrincipal, &Id)?, None, None),
            Self::CreatePrincipal(Request) => (
                Operation::CreatePrincipal.Endpoint(&[])?,
                Some(json!(Request)),
                None,
            ),
            Self::SetAccess {
                Principal: Id,
                Access,
            } => (
                Principal(Operation::SetPrincipalAccess, &Id)?,
                Some(json!(Access)),
                None,
            ),
            Self::SetStatus {
                Principal: Id,
                Status,
            } => (
                Principal(
                    match Status {
                        PrincipalStatus::Active => Operation::EnablePrincipal,
                        PrincipalStatus::Disabled => Operation::DisablePrincipal,
                    },
                    &Id,
                )?,
                None,
                None,
            ),
            Self::Keys {
                Principal: Id,
                After,
            } => (
                Principal(Operation::ListKeys, &Id)?.WithOptional("After", After),
                None,
                None,
            ),
            Self::Key {
                Principal: Id,
                Key: KeyId,
            } => (Key(Operation::GetKey, &Id, &KeyId)?, None, None),
            Self::CreateKey {
                Principal: Id,
                Request,
            } => (
                Principal(Operation::CreateKey, &Id)?,
                Some(json!(Request)),
                None,
            ),
            Self::RevokeKey {
                Principal: Id,
                Key: KeyId,
            } => (Key(Operation::RevokeKey, &Id, &KeyId)?, None, None),
            Self::Models { After } => (
                Operation::ListModels
                    .Endpoint(&[])?
                    .WithOptional("After", After),
                None,
                None,
            ),
            Self::Model(Model) => (
                Operation::GetModel.Endpoint(&[("Model", Identifier(&Model))])?,
                None,
                None,
            ),
            Self::CreateCall {
                Model,
                Key,
                Request,
            } => (
                Operation::CreateModelCall.Endpoint(&[("Model", Identifier(&Model))])?,
                Some(json!(Request)),
                Some(Key),
            ),
            Self::PreviewCall { Model, Request } => (
                Operation::PreviewModelCall.Endpoint(&[("Model", Identifier(&Model))])?,
                Some(json!(Request)),
                None,
            ),
            Self::Calls { After } => (
                Operation::ListModelCalls
                    .Endpoint(&[])?
                    .WithOptional("After", After),
                None,
                None,
            ),
            Self::Call(Call) => (
                Operation::GetModelCall.Endpoint(&[("CallId", Identifier(&Call))])?,
                None,
                None,
            ),
            Self::CancelCall(Call) => (
                Operation::CancelModelCall.Endpoint(&[("CallId", Identifier(&Call))])?,
                None,
                None,
            ),
            Self::Recipes { After } => (
                Operation::ListRecipes
                    .Endpoint(&[])?
                    .WithOptional("After", After),
                None,
                None,
            ),
            Self::Recipe(Recipe) => (
                Operation::GetRecipe.Endpoint(&[("Recipe", PathValue::RecipeName(&Recipe))])?,
                None,
                None,
            ),
            Self::RunRecipe {
                Recipe,
                Key,
                Request,
            } => (
                Operation::CreateRecipeRun
                    .Endpoint(&[("Recipe", PathValue::RecipeName(&Recipe))])?,
                Some(json!(Request)),
                Some(Key),
            ),
            Self::Attention { After } => (
                Operation::ListAttention
                    .Endpoint(&[])?
                    .WithOptional("After", After),
                None,
                None,
            ),
            Self::MarkSeen { Session, Cursor } => (
                Operation::MarkSessionSeen.Endpoint(&[("SessionId", Identifier(&Session))])?,
                Some(json!(MarkSeenRequest { Cursor })),
                None,
            ),
            Self::Worktrees { Workspace } => (
                Operation::ListWorktrees.Endpoint(&[("WorkspaceId", Identifier(&Workspace))])?,
                None,
                None,
            ),
            Self::RemoveWorktree { Worktree, Request } => (
                Operation::RemoveWorktree.Endpoint(&[("WorktreeId", Identifier(&Worktree))])?,
                Some(json!(Request)),
                None,
            ),
        };
        let Value = Client
            .Json(&Endpoint, Body, Idempotency.as_deref(), None)
            .await?;
        ValidateDocument(Schema, &Value)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        Ok(Value)
    }
}

struct CallSource {
    Response: reqwest::Response,
    Decoder: Transport::CallDecoder,
}
/// The events of one model call: its status events after a sequence and,
/// while it runs, its live output deltas.
pub struct CallEvents {
    Source: CallSource,
    Pending: VecDeque<ModelCallEvent>,
}
impl ClientPort {
    pub async fn CallEvents(&self, Call: &str, After: u64) -> Result<CallEvents> {
        Segment(Call)?;
        let Source = CallSource {
            Response: self.0.CallEvents(Call, After).await?,
            Decoder: Transport::CallDecoder::New(Call),
        };
        Ok(CallEvents {
            Source,
            Pending: VecDeque::new(),
        })
    }
}
impl CallEvents {
    /// The next event, or nothing when the stream ended.
    pub async fn Next(&mut self) -> Result<Option<ModelCallEvent>> {
        loop {
            if let Some(Event) = self.Pending.pop_front() {
                return Ok(Some(Event));
            }
            let CallSource { Response, Decoder } = &mut self.Source;
            match super::StreamChunk(Response, StreamIdleLimit).await? {
                Some(Bytes) => self.Pending.extend(Decoder.Push(Bytes.as_ref())?),
                None => return Ok(None),
            }
        }
    }
}

struct AttentionSource {
    Response: reqwest::Response,
    Decoder: Transport::AttentionDecoder,
}
/// The attention events after a sequence, then each new one as it is appended.
pub struct AttentionEvents {
    Source: AttentionSource,
    Pending: VecDeque<AttentionEvent>,
}
impl ClientPort {
    pub async fn AttentionEvents(&self, After: u64) -> Result<AttentionEvents> {
        let Source = AttentionSource {
            Response: self.0.AttentionEvents(After).await?,
            Decoder: Transport::AttentionDecoder::default(),
        };
        Ok(AttentionEvents {
            Source,
            Pending: VecDeque::new(),
        })
    }
}
impl AttentionEvents {
    /// The next event, or nothing when the stream ended.
    pub async fn Next(&mut self) -> Result<Option<AttentionEvent>> {
        loop {
            if let Some(Event) = self.Pending.pop_front() {
                return Ok(Some(Event));
            }
            let AttentionSource { Response, Decoder } = &mut self.Source;
            match super::StreamChunk(Response, StreamIdleLimit).await? {
                Some(Bytes) => self.Pending.extend(Decoder.Push(Bytes.as_ref())?),
                None => return Ok(None),
            }
        }
    }
}
