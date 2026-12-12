//! The plugins of project conversations. They are this client's own; no Host is contacted.
use crate::{
    App::{Arguments::Value, Commands::PluginOperation, State::ConfigHome},
    Locale, Output,
    Present::{self, Dim, Plain, Role, Span, Text},
    Transport::{Failure, Result},
};
use ArmillaryClientCore::Project::ProjectPlugins::{self, Plugins};
use clap::ArgMatches;
use serde_json::Value;
use std::path::Path;

fn Fault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("Project.Plugin", Error.to_string())
}
/// Runs `/plugin` and gives what it leaves to see.
pub(super) async fn Command(Words: &[&str]) -> Result<Value> {
    use crate::App::Commands::PluginOperation as P;
    let (Operation, Named) = match *Words {
        [] | ["List"] => (P::List, None),
        ["Validate", Path] => (P::Validate, Some(Path)),
        ["Install", Source] => (P::Install, Some(Source)),
        ["Uninstall", Name] => (P::Uninstall, Some(Name)),
        ["Enable", Name] => (P::Enable, Some(Name)),
        ["Disable", Name] => (P::Disable, Some(Name)),
        ["Disable"] => (P::Disable, None),
        ["Update", Name] => (P::Update, Some(Name)),
        _ => {
            return Err(Fault(
                "Usage: /plugin [list | validate PATH | install SOURCE | uninstall NAME | enable NAME | disable [NAME] | update NAME]",
            ));
        }
    };
    let mut Result = Run(Operation, Named).await?;
    if Changes(Operation) {
        Result = Run(P::List, None).await?;
    }
    Ok(Result)
}
pub(in crate::App) async fn Execute(
    Operation: PluginOperation,
    Arguments: &ArgMatches,
    Locale: &Locale,
    JsonMode: bool,
) -> Result<()> {
    let Plugin = Arguments
        .try_get_one::<String>("Plugin")
        .ok()
        .flatten()
        .map(String::as_str);
    let Text = match Operation {
        PluginOperation::Install => Some(Value(Arguments, "Source")?),
        PluginOperation::Validate => Some(Value(Arguments, "Path")?),
        _ => Plugin,
    };
    let mut Result = Run(Operation, Text).await?;
    if !JsonMode && Changes(Operation) {
        Result = Run(PluginOperation::List, None).await?;
    }
    if JsonMode {
        Output::Line(serde_json::to_string_pretty(&Result).map_err(Fault)?);
    } else {
        Output::Show(&Shown(Locale, &Result));
    }
    Ok(())
}
/// Whether the list of plugins is what an operation leaves to see.
pub(super) fn Changes(Operation: PluginOperation) -> bool {
    !matches!(Operation, PluginOperation::List | PluginOperation::Validate)
}
/// Runs an operation on the plugin, source or directory named by `text`.
pub(super) async fn Run(Operation: PluginOperation, Text: Option<&str>) -> Result<Value> {
    let Plugins = Plugins::Of(&ConfigHome()?);
    let Named = || Text.ok_or_else(|| Fault("Name a plugin"));
    match Operation {
        PluginOperation::List => Plugins.List(),
        PluginOperation::Validate => ProjectPlugins::Validate(Path::new(Named()?)),
        PluginOperation::Install => Plugins.Install(Named()?).await,
        PluginOperation::Update => Plugins.Update(Named()?).await,
        PluginOperation::Uninstall => Plugins.Uninstall(Named()?),
        PluginOperation::Enable => Plugins.Enable(Some(Named()?), true),
        PluginOperation::Disable => Plugins.Enable(Text, false),
    }
    .map_err(Fault)
}
/// A list of plugins as rows; any other result as its fields.
pub(super) fn Shown(Locale: &Locale, Result: &Value) -> Text {
    let Some(Items) = Result.as_array() else {
        return Present::Record(Result);
    };
    let mut Text = Text::default();
    if Items.is_empty() {
        Text.Row(vec![Dim(Locale.T(crate::Messages::Message::PluginNone))]);
    }
    for Item in Items {
        let Part = |Name: &str| Item[Name].as_str().map_or("", |Text| Text).to_owned();
        let mut Row = vec![Span(Part("Name"), Role::Strong)];
        if Item["Version"].is_string() {
            Row.push(Dim(format!("  {}", Part("Version"))));
        }
        Row.push(Plain("  "));
        Row.extend(Present::State(
            Locale,
            if Item["Enabled"] == true {
                "Enabled"
            } else {
                "Disabled"
            },
        ));
        Row.push(Dim(format!("  {}", Part("Source"))));
        Text.Row(Row);
        let Names: Vec<_> = ["Skills", "Commands"]
            .iter()
            .filter_map(|Kind| Item[*Kind].as_array())
            .flatten()
            .filter_map(Value::as_str)
            .map(|Name| format!("/{}:{Name}", Part("Name")))
            .collect();
        Text.Row(vec![Plain("  "), Plain(Names.join("  "))]);
    }
    Text
}
