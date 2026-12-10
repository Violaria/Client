//! The client API: the caller's identity, principals and their keys, the
//! models a key may call and its calls, and the Recipe catalog.
use super::*;
use ArmillaryProtocol::*;

#[derive(Clone, Debug)]
pub enum ClientApiCommand {
    Identity,
    Principals {
        after: Option<String>,
    },
    Principal(String),
    CreatePrincipal(PrincipalCreate),
    SetAccess {
        principal: String,
        access: PrincipalAccess,
    },
    SetStatus {
        principal: String,
        status: PrincipalStatus,
    },
    Keys {
        principal: String,
        after: Option<String>,
    },
    Key {
        principal: String,
        key: String,
    },
    CreateKey {
        principal: String,
        request: KeyCreate,
    },
    RevokeKey {
        principal: String,
        key: String,
    },
    Models {
        after: Option<String>,
    },
    Model(String),
    CreateCall {
        model: String,
        key: String,
        request: Box<ModelCallRequest>,
    },
    PreviewCall {
        model: String,
        request: Box<ModelCallRequest>,
    },
    Calls {
        after: Option<String>,
    },
    Call(String),
    CancelCall(String),
    Recipes {
        after: Option<String>,
    },
    Recipe(String),
    RunRecipe {
        recipe: String,
        key: String,
        request: Box<RecipeRunRequest>,
    },
    Attention {
        after: Option<String>,
    },
    MarkSeen {
        session: String,
        cursor: String,
    },
    Worktrees {
        workspace: String,
    },
    RemoveWorktree {
        worktree: String,
        request: WorktreeRemoveRequest,
    },
}
impl ClientApiCommand {
    /// The Protocol object the response is.
    pub fn response(&self) -> &'static str {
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
    pub(super) async fn remote(self, client: &Transport::Client) -> Result<Value> {
        let schema = self.response();
        let principal =
            |operation: Operation, id: &str| operation.endpoint(&[("principalId", Identifier(id))]);
        let key = |operation: Operation, id: &str, key: &str| {
            operation.endpoint(&[("principalId", Identifier(id)), ("keyId", Identifier(key))])
        };
        let (endpoint, body, idempotency) = match self {
            Self::Identity => (Operation::CurrentIdentity.endpoint(&[])?, None, None),
            Self::Principals { after } => (
                Operation::ListPrincipals
                    .endpoint(&[])?
                    .withOptional("after", after),
                None,
                None,
            ),
            Self::Principal(id) => (principal(Operation::GetPrincipal, &id)?, None, None),
            Self::CreatePrincipal(request) => (
                Operation::CreatePrincipal.endpoint(&[])?,
                Some(json!(request)),
                None,
            ),
            Self::SetAccess {
                principal: id,
                access,
            } => (
                principal(Operation::SetPrincipalAccess, &id)?,
                Some(json!(access)),
                None,
            ),
            Self::SetStatus {
                principal: id,
                status,
            } => (
                principal(
                    match status {
                        PrincipalStatus::Active => Operation::EnablePrincipal,
                        PrincipalStatus::Disabled => Operation::DisablePrincipal,
                    },
                    &id,
                )?,
                None,
                None,
            ),
            Self::Keys {
                principal: id,
                after,
            } => (
                principal(Operation::ListKeys, &id)?.withOptional("after", after),
                None,
                None,
            ),
            Self::Key {
                principal: id,
                key: keyId,
            } => (key(Operation::GetKey, &id, &keyId)?, None, None),
            Self::CreateKey {
                principal: id,
                request,
            } => (
                principal(Operation::CreateKey, &id)?,
                Some(json!(request)),
                None,
            ),
            Self::RevokeKey {
                principal: id,
                key: keyId,
            } => (key(Operation::RevokeKey, &id, &keyId)?, None, None),
            Self::Models { after } => (
                Operation::ListModels
                    .endpoint(&[])?
                    .withOptional("after", after),
                None,
                None,
            ),
            Self::Model(model) => (
                Operation::GetModel.endpoint(&[("model", Identifier(&model))])?,
                None,
                None,
            ),
            Self::CreateCall {
                model,
                key,
                request,
            } => (
                Operation::CreateModelCall.endpoint(&[("model", Identifier(&model))])?,
                Some(json!(request)),
                Some(key),
            ),
            Self::PreviewCall { model, request } => (
                Operation::PreviewModelCall.endpoint(&[("model", Identifier(&model))])?,
                Some(json!(request)),
                None,
            ),
            Self::Calls { after } => (
                Operation::ListModelCalls
                    .endpoint(&[])?
                    .withOptional("after", after),
                None,
                None,
            ),
            Self::Call(call) => (
                Operation::GetModelCall.endpoint(&[("callId", Identifier(&call))])?,
                None,
                None,
            ),
            Self::CancelCall(call) => (
                Operation::CancelModelCall.endpoint(&[("callId", Identifier(&call))])?,
                None,
                None,
            ),
            Self::Recipes { after } => (
                Operation::ListRecipes
                    .endpoint(&[])?
                    .withOptional("after", after),
                None,
                None,
            ),
            Self::Recipe(recipe) => (
                Operation::GetRecipe.endpoint(&[("recipe", PathValue::RecipeName(&recipe))])?,
                None,
                None,
            ),
            Self::RunRecipe {
                recipe,
                key,
                request,
            } => (
                Operation::CreateRecipeRun
                    .endpoint(&[("recipe", PathValue::RecipeName(&recipe))])?,
                Some(json!(request)),
                Some(key),
            ),
            Self::Attention { after } => (
                Operation::ListAttention
                    .endpoint(&[])?
                    .withOptional("after", after),
                None,
                None,
            ),
            Self::MarkSeen { session, cursor } => (
                Operation::MarkSessionSeen.endpoint(&[("sessionId", Identifier(&session))])?,
                Some(json!(MarkSeenRequest { cursor })),
                None,
            ),
            Self::Worktrees { workspace } => (
                Operation::ListWorktrees.endpoint(&[("workspaceId", Identifier(&workspace))])?,
                None,
                None,
            ),
            Self::RemoveWorktree { worktree, request } => (
                Operation::RemoveWorktree.endpoint(&[("worktreeId", Identifier(&worktree))])?,
                Some(json!(request)),
                None,
            ),
        };
        let value = client
            .json(&endpoint, body, idempotency.as_deref(), None)
            .await?;
        ValidateDocument(schema, &value).map_err(|error| Failure::new("protocol.invalid", error))?;
        Ok(value)
    }
    /// The embedded Host serves its local owner, whose credential is not a
    /// key; its identity names only that credential.
    #[cfg(feature = "embedded")]
    pub(super) async fn embedded(
        self,
        host: &std::sync::Arc<ArmillaryHost::Host>,
    ) -> ArmillaryHost::Result<Value> {
        const PAGE: u64 = LimitListPage;
        Ok(match self {
            Self::Identity => json!({"credential": {"kind": "localOwner"}}),
            Self::Principals { after } => json!(host.principals(after.as_deref(), PAGE).await?),
            Self::Principal(id) => json!(host.principal(&id).await?),
            Self::CreatePrincipal(request) => json!(host.createPrincipal(OWNER, request).await?),
            Self::SetAccess { principal, access } => {
                json!(host.setPrincipalAccess(OWNER, &principal, access).await?)
            }
            Self::SetStatus { principal, status } => {
                json!(
                    host.setPrincipalStatus(super::OWNER, &principal, status)
                        .await?
                )
            }
            Self::Keys { principal, after } => {
                json!(host.keys(&principal, after.as_deref(), PAGE).await?)
            }
            Self::Key { principal, key } => json!(host.key(&principal, &key).await?),
            Self::CreateKey { principal, request } => {
                json!(host.createKey(OWNER, &principal, request).await?)
            }
            Self::RevokeKey { principal, key } => {
                json!(host.revokeKey(super::OWNER, &principal, &key).await?)
            }
            Self::Models { after } => json!(host.models(OWNER, after.as_deref()).await?),
            Self::Model(model) => json!(host.model(OWNER, &model).await?),
            Self::CreateCall {
                model,
                key,
                request,
            } => json!(host.createModelCall(OWNER, &model, &key, *request).await?),
            Self::PreviewCall { model, request } => {
                json!(host.previewModelCall(OWNER, &model, *request).await?)
            }
            Self::Calls { after } => json!(host.modelCalls(OWNER, after.as_deref(), PAGE).await?),
            Self::Call(call) => json!(host.modelCall(OWNER, &call).await?),
            Self::CancelCall(call) => json!(host.cancelModelCall(OWNER, &call).await?),
            Self::Recipes { after } => json!(host.recipes(OWNER, after.as_deref()).await?),
            Self::Recipe(recipe) => json!(host.recipe(OWNER, &recipe).await?),
            Self::RunRecipe {
                recipe,
                key,
                request,
            } => json!(host.runRecipe(OWNER, &recipe, &key, *request).await?),
            Self::Attention { after } => json!(host.attention(OWNER, after.as_deref()).await?),
            Self::MarkSeen { session, cursor } => json!(
                host.markSessionSeen(OWNER, &session, &MarkSeenRequest { cursor })
                    .await?
            ),
            Self::Worktrees { workspace } => json!(host.worktrees(OWNER, &workspace).await?),
            Self::RemoveWorktree { worktree, request } => {
                json!(host.removeWorktree(OWNER, &worktree, request).await?)
            }
        })
    }
}

enum CallSource {
    Remote {
        response: reqwest::Response,
        decoder: Transport::CallDecoder,
    },
    #[cfg(feature = "embedded")]
    Embedded {
        host: std::sync::Arc<ArmillaryHost::Host>,
        call: String,
        after: u64,
        changed: ArmillaryHost::Subscription,
        deltas: Option<tokio::sync::broadcast::Receiver<ModelCallEvent>>,
    },
}
/// The events of one model call: its status events after a sequence and,
/// while it runs, its live output deltas.
pub struct CallEvents {
    source: CallSource,
    pending: VecDeque<ModelCallEvent>,
}
impl ClientPort {
    pub async fn callEvents(&self, call: &str, after: u64) -> Result<CallEvents> {
        segment(call)?;
        let source = match self {
            Self::Remote(remote) => CallSource::Remote {
                response: remote.callEvents(call, after).await?,
                decoder: Transport::CallDecoder::new(call),
            },
            #[cfg(feature = "embedded")]
            Self::Embedded(host) => {
                // Subscribed before the first read, so an event committed
                // between a read and the following wait completes that wait.
                let changed = host.subscribeModelCall(call).await.map_err(fromHost)?;
                let deltas = host.modelCallDeltas(OWNER, call).await.map_err(fromHost)?;
                CallSource::Embedded {
                    host: host.clone(),
                    call: call.into(),
                    after,
                    changed,
                    deltas,
                }
            }
        };
        Ok(CallEvents {
            source,
            pending: VecDeque::new(),
        })
    }
}
impl CallEvents {
    /// The next event, or nothing when the stream ended.
    pub async fn next(&mut self) -> Result<Option<ModelCallEvent>> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Ok(Some(event));
            }
            match &mut self.source {
                CallSource::Remote { response, decoder } => {
                    match super::streamChunk(response, STREAM_IDLE_LIMIT).await? {
                        Some(bytes) => self.pending.extend(decoder.push(bytes.as_ref())?),
                        None => return Ok(None),
                    }
                }
                #[cfg(feature = "embedded")]
                CallSource::Embedded {
                    host,
                    call,
                    after,
                    changed,
                    deltas,
                } => {
                    let events = host
                        .modelCallEvents(OWNER, call, *after)
                        .await
                        .map_err(fromHost)?;
                    if let Some(last) = events.last() {
                        *after = last.sequence.parse().map_err(|_| {
                            Failure::new("protocol.invalid", "Invalid call event sequence")
                        })?;
                        self.pending.extend(events);
                        continue;
                    }
                    let delta = async {
                        match deltas.as_mut() {
                            Some(receiver) => receiver.recv().await.ok(),
                            None => std::future::pending().await,
                        }
                    };
                    tokio::select! {
                        () = changed.changed() => {}
                        received = delta => match received {
                            Some(event) => self.pending.push_back(event),
                            // The call stopped running; its terminal event follows.
                            None => *deltas = None,
                        },
                    }
                }
            }
        }
    }
}

enum AttentionSource {
    Remote {
        response: reqwest::Response,
        decoder: Transport::AttentionDecoder,
    },
    #[cfg(feature = "embedded")]
    Embedded {
        host: std::sync::Arc<ArmillaryHost::Host>,
        after: u64,
        changed: ArmillaryHost::Subscription,
    },
}
/// The attention events after a sequence, then each new one as it is appended.
pub struct AttentionEvents {
    source: AttentionSource,
    pending: VecDeque<AttentionEvent>,
}
impl ClientPort {
    pub async fn attentionEvents(&self, after: u64) -> Result<AttentionEvents> {
        let source = match self {
            Self::Remote(remote) => AttentionSource::Remote {
                response: remote.attentionEvents(after).await?,
                decoder: Transport::AttentionDecoder::default(),
            },
            #[cfg(feature = "embedded")]
            Self::Embedded(host) => {
                // Subscribed before the first read, so an event appended
                // between a read and the following wait completes that wait.
                let changed = host.subscribeAttention().await.map_err(fromHost)?;
                host.attentionEvents(OWNER, after).await.map_err(fromHost)?;
                AttentionSource::Embedded {
                    host: host.clone(),
                    after,
                    changed,
                }
            }
        };
        Ok(AttentionEvents {
            source,
            pending: VecDeque::new(),
        })
    }
}
impl AttentionEvents {
    /// The next event, or nothing when the stream ended.
    pub async fn next(&mut self) -> Result<Option<AttentionEvent>> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Ok(Some(event));
            }
            match &mut self.source {
                AttentionSource::Remote { response, decoder } => {
                    match super::streamChunk(response, STREAM_IDLE_LIMIT).await? {
                        Some(bytes) => self.pending.extend(decoder.push(bytes.as_ref())?),
                        None => return Ok(None),
                    }
                }
                #[cfg(feature = "embedded")]
                AttentionSource::Embedded {
                    host,
                    after,
                    changed,
                } => {
                    let batch = host
                        .attentionEvents(OWNER, *after)
                        .await
                        .map_err(fromHost)?;
                    let moved = batch.through > *after;
                    *after = batch.through;
                    self.pending.extend(batch.events);
                    if !moved {
                        changed.changed().await;
                    }
                }
            }
        }
    }
}
