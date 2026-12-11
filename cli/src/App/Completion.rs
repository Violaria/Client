//! Shell completion, generated from the command table.
use super::{
    Arguments::Globals,
    Commands::{Accepts, CommandSpec, Commands, Form, NounTable},
};
use std::fmt::Write;

pub(super) const Shells: [&str; 4] = ["bash", "zsh", "fish", "powershell"];

fn GlobalWords() -> Vec<String> {
    Globals
        .iter()
        .map(|Global| format!("--{}", Global.Name))
        .collect()
}
fn Options(Command: &CommandSpec) -> Vec<String> {
    Command
        .Parameters
        .iter()
        .filter(|Parameter| !matches!(Parameter.Form, Form::Positional))
        .map(|Parameter| format!("--{}", Parameter.Name))
        .collect()
}
/// The values of the positional parameters that have a fixed set of them.
fn Values(Command: &CommandSpec) -> Vec<String> {
    Command
        .Parameters
        .iter()
        .filter(|Parameter| matches!(Parameter.Form, Form::Positional))
        .flat_map(|Parameter| match Parameter.Accepts {
            Accepts::Choice(Values) => Values,
            _ => &[],
        })
        .map(|Value| (*Value).to_owned())
        .collect()
}
fn Verbs(Noun: &str) -> impl Iterator<Item = &'static CommandSpec> {
    Commands.iter().filter(move |Command| Command.Noun == Noun)
}
/// What may follow the words typed so far, by those words: none, a noun, or a noun and a verb.
fn Table() -> Vec<(String, Vec<String>)> {
    let Nouns = NounTable.iter().map(|Noun| Noun.Name.to_owned());
    let Shortcuts = super::Help::ShortcutRows.iter().map(|Row| Row.0.to_owned());
    let mut Rows = vec![(
        String::new(),
        Nouns.chain(Shortcuts).chain(GlobalWords()).collect(),
    )];
    for Noun in NounTable {
        Rows.push((
            Noun.Name.into(),
            Verbs(Noun.Name)
                .map(|Command| Command.Verb.to_owned())
                .collect(),
        ));
        for Command in Verbs(Noun.Name) {
            let mut Choices = Values(Command);
            Choices.extend(Options(Command));
            Choices.extend(GlobalWords());
            Rows.push((format!("{} {}", Command.Noun, Command.Verb), Choices));
        }
    }
    Rows
}
/// Global options that take the next word as their value.
fn Valued() -> Vec<String> {
    Globals
        .iter()
        .filter(|Global| Global.Value)
        .map(|Global| format!("--{}", Global.Name))
        .collect()
}

/// The completion script of a shell.
pub(super) fn Script(Shell: &str) -> String {
    match Shell {
        "fish" => Fish(),
        "powershell" => Powershell(),
        "zsh" => format!("autoload -U +X bashcompinit && bashcompinit\n{}", Bash()),
        _ => Bash(),
    }
}
fn Bash() -> String {
    let mut Cases = String::new();
    for (Typed, Choices) in Table() {
        writeln!(Cases, "    '{}') choices='{}' ;;", Typed.to_lowercase(), Choices.join(" "))
            .expect("Writing to a string");
    }
    format!(
        "_armillary() {{
  local current=\"${{COMP_WORDS[COMP_CWORD]}}\" typed=() choices='' index
  for ((index = 1; index < COMP_CWORD; index++)); do
    case \"${{COMP_WORDS[index]}}\" in
    {}) ((index++)) ;;
    -*) ;;
    *) typed+=(\"${{COMP_WORDS[index]}}\") ;;
    esac
  done
  case \"$(printf %s \"${{typed[*]:0:2}}\" | tr A-Z a-z)\" in
{Cases}  esac
  COMPREPLY=($(compgen -W \"$choices\" | grep -i -- \"^$current\"))
}}
complete -o default -F _armillary armillary arml
",
        Valued().join(" | ")
    )
}
fn Fish() -> String {
    let mut Script = String::from(
        "function __armillary_typed
  set -l typed
  set -l skip 0
  for word in (commandline -opc)[2..-1]
    if test $skip -eq 1
      set skip 0
      continue
    end
    switch $word
",
    );
    writeln!(Script, "      case {}", Valued().join(" ")).expect("Writing to a string");
    Script.push_str(
        "        set skip 1
      case '-*'
      case '*'
        set -a typed $word
    end
  end
  string join ' ' -- $typed[1..2]
end
for program in armillary arml
",
    );
    for (Typed, Choices) in Table() {
        writeln!(
            Script,
            "  complete -c $program -n \"test (__armillary_typed) = '{Typed}'\" -a '{}'",
            Choices.join(" ")
        )
        .expect("Writing to a string");
    }
    Script.push_str("end\n");
    Script
}
fn Powershell() -> String {
    let mut Rows = String::new();
    for (Typed, Choices) in Table() {
        writeln!(Rows, "    '{Typed}' = '{}'", Choices.join(" ")).expect("Writing to a string");
    }
    let Valued: Vec<_> = Valued().iter().map(|Name| format!("'{Name}'")).collect();
    format!(
        "Register-ArgumentCompleter -Native -CommandName armillary, arml -ScriptBlock {{
  param($word, $line, $position)
  $choices = @{{
{Rows}  }}
  $typed = @()
  $skip = $false
  foreach ($element in $line.CommandElements | Select-Object -Skip 1) {{
    $text = $element.ToString()
    if ($element.Extent.EndOffset -ge $position) {{ break }}
    if ($skip) {{ $skip = $false }}
    elseif ($text -cin @({})) {{ $skip = $true }}
    elseif (-not $text.StartsWith('-')) {{ $typed += $text }}
  }}
  $key = ($typed | Select-Object -First 2) -join ' '
  $choices[$key] -split ' ' | Where-Object {{ $_ -and $_ -like \"$word*\" }} | ForEach-Object {{
    [System.Management.Automation.CompletionResult]::new($_)
  }}
}}
",
        Valued.join(", ")
    )
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn ChoicesFollowTheTypedWords() {
        let Table = Table();
        let Of = |Typed: &str| &Table.iter().find(|Row| Row.0 == Typed).unwrap().1;
        assert!(Of("").contains(&"Project".to_owned()));
        assert!(Of("task").contains(&"Create".to_owned()));
        assert!(Of("task update").contains(&"--status".to_owned()));
        assert!(Of("language set").contains(&"zh-Hans".to_owned()));
    }
    #[cfg(unix)]
    #[test]
    fn BashCompletesTheGeneratedScript() {
        let Run = |Line: &[&str]| {
            let Words: Vec<_> = Line.iter().map(|Word| format!("'{Word}'")).collect();
            let Program = format!(
                "{}\nCOMP_WORDS=({}); COMP_CWORD={}; _armillary; echo \"${{COMPREPLY[*]}}\"",
                Script("bash"),
                Words.join(" "),
                Line.len() - 1
            );
            let Output = std::process::Command::new("/bin/bash")
                .args(["--norc", "-c", &Program])
                .output()
                .unwrap();
            assert!(Output.status.success());
            String::from_utf8(Output.stdout).unwrap().trim().to_owned()
        };
        assert_eq!(Run(&["armillary", "proj"]), "Project");
        assert_eq!(Run(&["armillary", "--lang", "en", "task", "cr"]), "Create");
        assert_eq!(Run(&["arml", "task", "Update", "--stat"]), "--status");
    }
}
