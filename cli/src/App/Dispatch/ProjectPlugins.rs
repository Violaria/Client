//! The plugins of project conversations. They are this client's own; no Host is contacted.
use crate::{
    Locale,
    App::{Arguments::value, Commands::PluginOperation, State::configHome},
    Output,
    Present::{self, Role, Text, dim, plain, span},
    Transport::{Failure, Result},
};
use ArmillaryProject::ProjectPlugins::{self, Plugins};
use clap::ArgMatches;
use serde_json::Value;
use std::path::Path;

fn fault(error: impl std::fmt::Display) -> Failure {
    Failure::new("project.plugin", error.to_string())
}
/// Runs `/plugin` and gives what it leaves to see.
pub(super) async fn command(words: &[&str]) -> Result<Value> {
    use crate::App::Commands::PluginOperation as P;
    let (operation, named) = match *words {
        [] | ["list"] => (P::List, None),
        ["validate", path] => (P::Validate, Some(path)),
        ["install", source] => (P::Install, Some(source)),
        ["uninstall", name] => (P::Uninstall, Some(name)),
        ["enable", name] => (P::Enable, Some(name)),
        ["disable", name] => (P::Disable, Some(name)),
        ["disable"] => (P::Disable, None),
        ["update", name] => (P::Update, Some(name)),
        _ => {
            return Err(fault(
                "Usage: /plugin [list | validate PATH | install SOURCE | uninstall NAME | enable NAME | disable [NAME] | update NAME]",
            ));
        }
    };
    let mut result = run(operation, named).await?;
    if changes(operation) {
        result = run(P::List, None).await?;
    }
    Ok(result)
}
pub(in crate::App) async fn execute(
    operation: PluginOperation,
    arguments: &ArgMatches,
    locale: &Locale,
    jsonMode: bool,
) -> Result<()> {
    let plugin = arguments
        .try_get_one::<String>("plugin")
        .ok()
        .flatten()
        .map(String::as_str);
    let text = match operation {
        PluginOperation::Install => Some(value(arguments, "source")?),
        PluginOperation::Validate => Some(value(arguments, "path")?),
        _ => plugin,
    };
    let mut result = run(operation, text).await?;
    if !jsonMode && changes(operation) {
        result = run(PluginOperation::List, None).await?;
    }
    if jsonMode {
        Output::line(serde_json::to_string_pretty(&result).map_err(fault)?);
    } else {
        Output::show(&shown(locale, &result));
    }
    Ok(())
}
/// Whether the list of plugins is what an operation leaves to see.
pub(super) fn changes(operation: PluginOperation) -> bool {
    !matches!(operation, PluginOperation::List | PluginOperation::Validate)
}
/// Runs an operation on the plugin, source or directory named by `text`.
pub(super) async fn run(operation: PluginOperation, text: Option<&str>) -> Result<Value> {
    let plugins = Plugins::of(&configHome()?);
    let named = || text.ok_or_else(|| fault("Name a plugin"));
    match operation {
        PluginOperation::List => plugins.list(),
        PluginOperation::Validate => ProjectPlugins::validate(Path::new(named()?)),
        PluginOperation::Install => plugins.install(named()?).await,
        PluginOperation::Update => plugins.update(named()?).await,
        PluginOperation::Uninstall => plugins.uninstall(named()?),
        PluginOperation::Enable => plugins.enable(Some(named()?), true),
        PluginOperation::Disable => plugins.enable(text, false),
    }
    .map_err(fault)
}
/// A list of plugins as rows; any other result as its fields.
pub(super) fn shown(locale: &Locale, result: &Value) -> Text {
    let Some(items) = result.as_array() else {
        return Present::record(result);
    };
    let mut text = Text::default();
    if items.is_empty() {
        text.row(vec![dim(locale.t(crate::Messages::Message::PluginNone))]);
    }
    for item in items {
        let part = |name: &str| item[name].as_str().map_or("", |text| text).to_owned();
        let mut row = vec![span(part("name"), Role::Strong)];
        if item["version"].is_string() {
            row.push(dim(format!("  {}", part("version"))));
        }
        row.push(plain("  "));
        row.extend(Present::state(
            locale,
            if item["enabled"] == true {
                "enabled"
            } else {
                "disabled"
            },
        ));
        row.push(dim(format!("  {}", part("source"))));
        text.row(row);
        let names: Vec<_> = ["skills", "commands"]
            .iter()
            .filter_map(|kind| item[*kind].as_array())
            .flatten()
            .filter_map(Value::as_str)
            .map(|name| format!("/{}:{name}", part("name")))
            .collect();
        text.row(vec![plain("  "), plain(names.join("  "))]);
    }
    text
}
