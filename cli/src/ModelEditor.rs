//! Versioned model Recipe authoring. The Host remains the sole request compiler.
use crate::Registry::{ConfigurationKind, KindNames};
use crate::{
    Locale,
    Ports::{ClientPort, Command, HostCommand},
    Transport::{Failure, Result},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
mod Arguments;
mod ModelDraftStorage;
pub use Arguments::{Cli, Parse, Terminal};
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
        Kind: String,
        Id: String,
        Revision: u64,
    },
    Import {
        Kind: String,
        File: String,
    },
    Show,
    Catalog,
    Set {
        Pointer: String,
        Value: Value,
    },
    Remove(String),
    Pin(String),
    Export(String),
    Validate,
    Publish,
    Retry,
    Discard,
}
pub fn Directory() -> Result<PathBuf> {
    Ok(crate::App::State::StateHome()?.join("model-drafts"))
}
fn Fail(Code: &str) -> Failure {
    Failure::New(
        &format!("RecipeEditor.{Code}"),
        "Model Recipe editing operation could not complete",
    )
}
/// The configuration kinds the model editor drafts.
pub const Kinds: &[ConfigurationKind] = &[
    ConfigurationKind::Bindings,
    ConfigurationKind::Instances,
    ConfigurationKind::Recipes,
];
pub const KindNameTable: [&str; Kinds.len()] = KindNames(Kinds);
fn Schema(Kind: &str) -> Result<&'static str> {
    ConfigurationKind::Named(Kinds, Kind)
        .map(ConfigurationKind::Schema)
        .ok_or_else(|| Fail("Input"))
}
fn CheckIdentity(Draft: &Draft) -> Result<()> {
    Schema(&Draft.Kind)?;
    if !Draft.Body.is_object()
        || Draft.Body["Id"].as_str().is_none_or(str::is_empty)
        || Draft.Expected.checked_add(1) != Draft.Body["Revision"].as_u64()
        || (Draft.Pending && Draft.Published)
    {
        return Err(Fail("Input"));
    }
    Ok(())
}
fn Validate(Draft: &Draft) -> Result<()> {
    CheckIdentity(Draft)?;
    ArmillaryProtocol::ValidateDocument(Schema(&Draft.Kind)?, &Draft.Body)
        .map_err(|_| Fail("Input"))?;
    let Command = crate::Gateway::Publication(&Draft.Kind, Draft.Body.clone(), Draft.Expected, "")?;
    if serde_json::to_vec(&Command.Input)
        .map_err(|_| Fail("Input"))?
        .len() as u64
        > ArmillaryProtocol::LimitRequestBytes
    {
        return Err(Fail("Input"));
    }
    Ok(())
}
/// RFC 6901 paths; no implicit container conversion or silent array/object replacement.
fn Change(Body: &mut Value, Pointer: &str, Value: Option<Value>) -> Result<()> {
    if !Pointer.starts_with('/') {
        return Err(Fail("Input"));
    }
    let mut Keys = Vec::new();
    for Part in Pointer[1..].split('/') {
        let mut Chars = Part.chars();
        let mut Key = String::new();
        while let Some(Character) = Chars.next() {
            if Character == '~' {
                Key.push(match Chars.next() {
                    Some('0') => '~',
                    Some('1') => '/',
                    _ => return Err(Fail("Input")),
                });
            } else {
                Key.push(Character);
            }
        }
        Keys.push(Key);
    }
    if Keys
        .first()
        .is_some_and(|Key| Key == "Id" || Key == "Revision")
    {
        return Err(Fail("Input"));
    }
    let Last = Keys.pop().ok_or_else(|| Fail("Input"))?;
    let mut Target = Body;
    for Key in Keys {
        Target = match Target {
            Value::Object(Object) => Object.get_mut(&Key),
            Value::Array(Array) => Index(&Key)
                .ok()
                .and_then(|Position| Array.get_mut(Position)),
            _ => None,
        }
        .ok_or_else(|| Fail("Input"))?;
    }
    match Target {
        Value::Object(Object) => {
            if let Some(Replacement) = Value {
                Object.insert(Last, Replacement);
            } else if Object.remove(&Last).is_none() {
                return Err(Fail("Input"));
            }
        }
        Value::Array(Array) => {
            if Last == "-" {
                Array.push(Value.ok_or_else(|| Fail("Input"))?);
            } else {
                let Position = Index(&Last)?;
                if Position >= Array.len() {
                    return Err(Fail("Input"));
                }
                if let Some(Replacement) = Value {
                    Array[Position] = Replacement;
                } else {
                    Array.remove(Position);
                }
            }
        }
        _ => return Err(Fail("Input")),
    }
    Ok(())
}
fn Index(Text: &str) -> Result<usize> {
    if Text.is_empty()
        || Text.len() > 1 && Text.starts_with('0')
        || !Text.bytes().all(|Byte| Byte.is_ascii_digit())
    {
        return Err(Fail("Input"));
    }
    Text.parse().map_err(|_| Fail("Input"))
}
async fn Get(Port: &ClientPort, Kind: &str, Id: &str, Revision: u64) -> Result<Value> {
    Port.Request(Command::Gateway(crate::Gateway::Get(Kind, Id, Revision)?))
        .await
}
async fn Catalog(Port: &ClientPort, Draft: &Draft) -> Result<Value> {
    let Instance = if Draft.Kind == ConfigurationKind::Instances.Name() {
        Draft.Body.clone()
    } else if Draft.Kind == ConfigurationKind::Bindings.Name() {
        let Reference = &Draft.Body["Instance"];
        Get(
            Port,
            ConfigurationKind::Instances.Name(),
            Reference["Id"].as_str().ok_or_else(|| Fail("Input"))?,
            Reference["Revision"]
                .as_u64()
                .ok_or_else(|| Fail("Input"))?,
        )
        .await?["Value"]
            .clone()
    } else {
        return Err(Fail("Input"));
    };
    let Drivers = Port.Request(Command::Host(HostCommand::Drivers)).await?;
    let Driver = Drivers["Items"]
        .as_array()
        .and_then(|Items| Items.iter().find(|Item| Item["Id"] == Instance["Driver"]))
        .ok_or_else(|| Fail("Catalog"))?;
    Ok(
        json!({"Instance":{"Id":Instance["Id"],"Revision":Instance["Revision"]},"Driver":Driver,"PinnedRevision":Draft.Body[if Draft.Kind==ConfigurationKind::Instances.Name(){"ModelDefaults"}else{"Recipe"}]["CatalogRevision"]}),
    )
}
fn View(Draft: &Draft) -> Value {
    json!({"Kind":Draft.Kind,"ExpectedRevision":Draft.Expected,"Configuration":Draft.Body,"Pending":Draft.Pending,"Published":Draft.Published})
}

pub async fn Execute(
    Port: &ClientPort,
    Scope: &str,
    Directory: &Path,
    Action: Action,
) -> Result<Value> {
    match Action {
        Action::Draft(Action) => Edit(Port, Scope, Directory, Action).await,
    }
}
async fn Edit(
    Port: &ClientPort,
    Scope: &str,
    Directory: &Path,
    Action: DraftAction,
) -> Result<Value> {
    let mut Store = Store::Open(Directory, Scope)?;
    match Action {
        DraftAction::Begin { Kind, Id, Revision } => {
            Schema(&Kind)?;
            Store.Replaceable()?;
            let mut Body = Get(Port, &Kind, &Id, Revision).await?["Value"].clone();
            Body["Revision"] = json!(Revision.checked_add(1).ok_or_else(|| Fail("Input"))?);
            let Draft = Draft {
                Kind: Kind,
                Expected: Revision,
                Body: Body,
                Pending: false,
                Published: false,
            };
            CheckIdentity(&Draft)?;
            Store.Save(Some(Draft))?;
        }
        DraftAction::Import { Kind, File } => {
            Store.Replaceable()?;
            let Body = crate::Gateway::ReadConfiguration(&File)?;
            let Expected = Body["Revision"]
                .as_u64()
                .and_then(|Revision| Revision.checked_sub(1))
                .ok_or_else(|| Fail("Input"))?;
            let Draft = Draft {
                Kind: Kind,
                Expected: Expected,
                Body: Body,
                Pending: false,
                Published: false,
            };
            Validate(&Draft)?;
            Store.Save(Some(Draft))?;
        }
        DraftAction::Set { Pointer, Value } => {
            let mut Draft = Store.Editable()?;
            Change(&mut Draft.Body, &Pointer, Some(Value))?;
            CheckIdentity(&Draft)?;
            Store.Save(Some(Draft))?;
        }
        DraftAction::Remove(Pointer) => {
            let mut Draft = Store.Editable()?;
            Change(&mut Draft.Body, &Pointer, None)?;
            CheckIdentity(&Draft)?;
            Store.Save(Some(Draft))?;
        }
        DraftAction::Pin(Revision) => {
            let mut Draft = Store.Editable()?;
            let Available = Catalog(Port, &Draft).await?;
            if Available["Driver"]["ModelRecipes"]["Catalog"]["Revision"].as_str()
                != Some(&Revision)
            {
                return Err(Fail("Catalog"));
            }
            let Layer = if Draft.Kind == ConfigurationKind::Instances.Name() {
                "ModelDefaults"
            } else {
                "Recipe"
            };
            let Object = Draft
                .Body
                .get_mut(Layer)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| Fail("Input"))?;
            Object.insert("CatalogRevision".into(), json!(Revision));
            Store.Save(Some(Draft))?;
        }
        DraftAction::Catalog => return Catalog(Port, &Store.Current()?).await,
        DraftAction::Validate => Validate(&Store.Current()?)?,
        DraftAction::Export(File) => {
            use std::io::Write;
            let Body = Store.Current()?.Body;
            let mut Options = std::fs::OpenOptions::new();
            Options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                Options.mode(0o600);
            }
            let mut Output = Options.open(File).map_err(|_| Fail("Storage"))?;
            Output
                .write_all(&serde_json::to_vec_pretty(&Body).map_err(|_| Fail("Input"))?)
                .and_then(|_| Output.sync_all())
                .map_err(|_| Fail("Storage"))?;
        }
        DraftAction::Discard => {
            if Store.Draft.as_ref().is_some_and(|Draft| Draft.Pending) {
                return Err(Fail("Locked"));
            }
            Store.Save(None)?;
            return Ok(json!({"Discarded":true}));
        }
        DraftAction::Publish | DraftAction::Retry => {
            Publish(Port, &mut Store, matches!(Action, DraftAction::Retry)).await?;
        }
        DraftAction::Show => {}
    }
    Ok(View(&Store.Current()?))
}
async fn Publish(Port: &ClientPort, Store: &mut Store, Retry: bool) -> Result<()> {
    let mut Draft = Store.Current()?;
    if Draft.Published {
        return Ok(());
    }
    if Retry != Draft.Pending {
        return Err(Fail("Locked"));
    }
    Validate(&Draft)?;
    if Retry {
        match Get(
            Port,
            &Draft.Kind,
            Draft.Body["Id"].as_str().ok_or_else(|| Fail("Input"))?,
            Draft.Expected + 1,
        )
        .await
        {
            Ok(Found) if Found["Value"] == Draft.Body => {
                Draft.Pending = false;
                Draft.Published = true;
                Store.Save(Some(Draft))?;
                return Ok(());
            }
            Ok(_) => {
                Draft.Pending = false;
                Store.Save(Some(Draft))?;
                return Err(Fail("Conflict"));
            }
            Err(Error) if Error.Code == "Config.Missing" && Error.Rejected => {}
            Err(Error) => return Err(Error),
        }
    } else {
        Draft.Pending = true;
        Store.Save(Some(Draft.clone()))?;
    }
    let Command = crate::Gateway::Publication(&Draft.Kind, Draft.Body.clone(), Draft.Expected, "")?;
    match Port.Request(Command::Gateway(Command)).await {
        Ok(Receipt) if Receipt == json!({"Kind":Draft.Kind,"Value":Draft.Body}) => {
            Draft.Pending = false;
            Draft.Published = true;
            Store.Save(Some(Draft))
        }
        Ok(_) => Err(Fail("Receipt")),
        Err(Error) => {
            if Error.Rejected && !Retry {
                Draft.Pending = false;
                Store.Save(Some(Draft))?;
            }
            Err(Error)
        }
    }
}
pub fn Format(Value: &Value, Locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::Draft(Value, Locale, None)?.Unstyled())
}
