//! Versioned model Recipe authoring. The Host remains the sole request compiler.
use crate::Registry::{ConfigurationKind, kindNames};
use crate::{
    Locale,
    Ports::{ClientPort, Command, HostCommand},
    Transport::{Failure, Result},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
mod Arguments;
mod ModelDraftStorage;
pub use Arguments::{cli, parse, terminal};
use ModelDraftStorage::{Draft, Store};
#[cfg(test)]
mod Tests;

#[derive(Debug, Clone)]
pub enum Action {
    Draft(DraftAction),
}
/// Actions that read or change the scope's stored draft.
#[derive(Debug, Clone)]
pub enum DraftAction {
    Begin {
        kind: String,
        id: String,
        revision: u64,
    },
    Import {
        kind: String,
        file: String,
    },
    Show,
    Catalog,
    Set {
        pointer: String,
        value: Value,
    },
    Remove(String),
    Pin(String),
    Export(String),
    Validate,
    Publish,
    Retry,
    Discard,
}
pub fn directory() -> Result<PathBuf> {
    Ok(crate::App::State::stateHome()?.join("model-drafts"))
}
fn fail(code: &str) -> Failure {
    Failure::new(
        &format!("recipe_editor.{code}"),
        "Model Recipe editing operation could not complete",
    )
}
/// The configuration kinds the model editor drafts.
pub const KINDS: &[ConfigurationKind] = &[
    ConfigurationKind::Bindings,
    ConfigurationKind::Instances,
    ConfigurationKind::Recipes,
];
pub const KIND_NAMES: [&str; KINDS.len()] = kindNames(KINDS);
fn schema(kind: &str) -> Result<&'static str> {
    ConfigurationKind::named(KINDS, kind)
        .map(ConfigurationKind::schema)
        .ok_or_else(|| fail("input"))
}
fn checkIdentity(draft: &Draft) -> Result<()> {
    schema(&draft.Kind)?;
    if !draft.Body.is_object()
        || draft.Body["id"].as_str().is_none_or(str::is_empty)
        || draft.Expected.checked_add(1) != draft.Body["revision"].as_u64()
        || (draft.Pending && draft.Published)
    {
        return Err(fail("input"));
    }
    Ok(())
}
fn validate(draft: &Draft) -> Result<()> {
    checkIdentity(draft)?;
    ArmillaryProtocol::ValidateDocument(schema(&draft.Kind)?, &draft.Body).map_err(|_| fail("input"))?;
    let command = crate::Gateway::publication(&draft.Kind, draft.Body.clone(), draft.Expected, "")?;
    if serde_json::to_vec(&command.input)
        .map_err(|_| fail("input"))?
        .len() as u64
        > ArmillaryProtocol::LimitRequestBytes
    {
        return Err(fail("input"));
    }
    Ok(())
}
/// RFC 6901 paths; no implicit container conversion or silent array/object replacement.
fn change(body: &mut Value, pointer: &str, value: Option<Value>) -> Result<()> {
    if !pointer.starts_with('/') {
        return Err(fail("input"));
    }
    let mut keys = Vec::new();
    for part in pointer[1..].split('/') {
        let mut chars = part.chars();
        let mut key = String::new();
        while let Some(character) = chars.next() {
            if character == '~' {
                key.push(match chars.next() {
                    Some('0') => '~',
                    Some('1') => '/',
                    _ => return Err(fail("input")),
                });
            } else {
                key.push(character);
            }
        }
        keys.push(key);
    }
    if keys
        .first()
        .is_some_and(|key| key == "id" || key == "revision")
    {
        return Err(fail("input"));
    }
    let last = keys.pop().ok_or_else(|| fail("input"))?;
    let mut target = body;
    for key in keys {
        target = match target {
            Value::Object(object) => object.get_mut(&key),
            Value::Array(array) => index(&key)
                .ok()
                .and_then(|position| array.get_mut(position)),
            _ => None,
        }
        .ok_or_else(|| fail("input"))?;
    }
    match target {
        Value::Object(object) => {
            if let Some(replacement) = value {
                object.insert(last, replacement);
            } else if object.remove(&last).is_none() {
                return Err(fail("input"));
            }
        }
        Value::Array(array) => {
            if last == "-" {
                array.push(value.ok_or_else(|| fail("input"))?);
            } else {
                let position = index(&last)?;
                if position >= array.len() {
                    return Err(fail("input"));
                }
                if let Some(replacement) = value {
                    array[position] = replacement;
                } else {
                    array.remove(position);
                }
            }
        }
        _ => return Err(fail("input")),
    }
    Ok(())
}
fn index(text: &str) -> Result<usize> {
    if text.is_empty()
        || text.len() > 1 && text.starts_with('0')
        || !text.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(fail("input"));
    }
    text.parse().map_err(|_| fail("input"))
}
async fn get(port: &ClientPort, kind: &str, id: &str, revision: u64) -> Result<Value> {
    port.request(Command::Gateway(crate::Gateway::get(kind, id, revision)?))
        .await
}
async fn catalog(port: &ClientPort, draft: &Draft) -> Result<Value> {
    let instance = if draft.Kind == ConfigurationKind::Instances.name() {
        draft.Body.clone()
    } else if draft.Kind == ConfigurationKind::Bindings.name() {
        let reference = &draft.Body["instance"];
        get(
            port,
            ConfigurationKind::Instances.name(),
            reference["id"].as_str().ok_or_else(|| fail("input"))?,
            reference["revision"]
                .as_u64()
                .ok_or_else(|| fail("input"))?,
        )
        .await?["value"]
            .clone()
    } else {
        return Err(fail("input"));
    };
    let drivers = port.request(Command::Host(HostCommand::Drivers)).await?;
    let driver = drivers["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["id"] == instance["driver"]))
        .ok_or_else(|| fail("catalog"))?;
    Ok(
        json!({"instance":{"id":instance["id"],"revision":instance["revision"]},"driver":driver,"pinnedRevision":draft.Body[if draft.Kind==ConfigurationKind::Instances.name(){"modelDefaults"}else{"recipe"}]["catalogRevision"]}),
    )
}
fn view(draft: &Draft) -> Value {
    json!({"kind":draft.Kind,"expectedRevision":draft.Expected,"configuration":draft.Body,"pending":draft.Pending,"published":draft.Published})
}

pub async fn execute(
    port: &ClientPort,
    scope: &str,
    directory: &Path,
    action: Action,
) -> Result<Value> {
    match action {
        Action::Draft(action) => edit(port, scope, directory, action).await,
    }
}
async fn edit(
    port: &ClientPort,
    scope: &str,
    directory: &Path,
    action: DraftAction,
) -> Result<Value> {
    let mut store = Store::open(directory, scope)?;
    match action {
        DraftAction::Begin { kind, id, revision } => {
            schema(&kind)?;
            store.replaceable()?;
            let mut body = get(port, &kind, &id, revision).await?["value"].clone();
            body["revision"] = json!(revision.checked_add(1).ok_or_else(|| fail("input"))?);
            let draft = Draft {
                Kind: kind,
                Expected: revision,
                Body: body,
                Pending: false,
                Published: false,
            };
            checkIdentity(&draft)?;
            store.save(Some(draft))?;
        }
        DraftAction::Import { kind, file } => {
            store.replaceable()?;
            let body = crate::Gateway::readConfiguration(&file)?;
            let expected = body["revision"]
                .as_u64()
                .and_then(|revision| revision.checked_sub(1))
                .ok_or_else(|| fail("input"))?;
            let draft = Draft {
                Kind: kind,
                Expected: expected,
                Body: body,
                Pending: false,
                Published: false,
            };
            validate(&draft)?;
            store.save(Some(draft))?;
        }
        DraftAction::Set { pointer, value } => {
            let mut draft = store.editable()?;
            change(&mut draft.Body, &pointer, Some(value))?;
            checkIdentity(&draft)?;
            store.save(Some(draft))?;
        }
        DraftAction::Remove(pointer) => {
            let mut draft = store.editable()?;
            change(&mut draft.Body, &pointer, None)?;
            checkIdentity(&draft)?;
            store.save(Some(draft))?;
        }
        DraftAction::Pin(revision) => {
            let mut draft = store.editable()?;
            let available = catalog(port, &draft).await?;
            if available["driver"]["modelRecipes"]["catalog"]["revision"].as_str()
                != Some(&revision)
            {
                return Err(fail("catalog"));
            }
            let layer = if draft.Kind == ConfigurationKind::Instances.name() {
                "modelDefaults"
            } else {
                "recipe"
            };
            let object = draft
                .Body
                .get_mut(layer)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| fail("input"))?;
            object.insert("catalogRevision".into(), json!(revision));
            store.save(Some(draft))?;
        }
        DraftAction::Catalog => return catalog(port, &store.current()?).await,
        DraftAction::Validate => validate(&store.current()?)?,
        DraftAction::Export(file) => {
            use std::io::Write;
            let body = store.current()?.Body;
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut output = options.open(file).map_err(|_| fail("storage"))?;
            output
                .write_all(&serde_json::to_vec_pretty(&body).map_err(|_| fail("input"))?)
                .and_then(|_| output.sync_all())
                .map_err(|_| fail("storage"))?;
        }
        DraftAction::Discard => {
            if store.draft.as_ref().is_some_and(|draft| draft.Pending) {
                return Err(fail("locked"));
            }
            store.save(None)?;
            return Ok(json!({"discarded":true}));
        }
        DraftAction::Publish | DraftAction::Retry => {
            publish(port, &mut store, matches!(action, DraftAction::Retry)).await?;
        }
        DraftAction::Show => {}
    }
    Ok(view(&store.current()?))
}
async fn publish(port: &ClientPort, store: &mut Store, retry: bool) -> Result<()> {
    let mut draft = store.current()?;
    if draft.Published {
        return Ok(());
    }
    if retry != draft.Pending {
        return Err(fail("locked"));
    }
    validate(&draft)?;
    if retry {
        match get(
            port,
            &draft.Kind,
            draft.Body["id"].as_str().ok_or_else(|| fail("input"))?,
            draft.Expected + 1,
        )
        .await
        {
            Ok(found) if found["value"] == draft.Body => {
                draft.Pending = false;
                draft.Published = true;
                store.save(Some(draft))?;
                return Ok(());
            }
            Ok(_) => {
                draft.Pending = false;
                store.save(Some(draft))?;
                return Err(fail("conflict"));
            }
            Err(error) if error.code == "config.missing" && error.rejected => {}
            Err(error) => return Err(error),
        }
    } else {
        draft.Pending = true;
        store.save(Some(draft.clone()))?;
    }
    let command = crate::Gateway::publication(&draft.Kind, draft.Body.clone(), draft.Expected, "")?;
    match port.request(Command::Gateway(command)).await {
        Ok(receipt) if receipt == json!({"kind":draft.Kind,"value":draft.Body}) => {
            draft.Pending = false;
            draft.Published = true;
            store.save(Some(draft))
        }
        Ok(_) => Err(fail("receipt")),
        Err(error) => {
            if error.rejected && !retry {
                draft.Pending = false;
                store.save(Some(draft))?;
            }
            Err(error)
        }
    }
}
pub fn format(value: &Value, locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::draft(value, locale, None)?.unstyled())
}
