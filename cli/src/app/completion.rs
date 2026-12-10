//! Shell completion, generated from the command table.
use super::{
    arguments::GLOBALS,
    commands::{Accepts, COMMANDS, CommandSpec, Form, NOUNS},
};
use std::fmt::Write;

pub(super) const SHELLS: [&str; 4] = ["bash", "zsh", "fish", "powershell"];

fn globals() -> Vec<String> {
    GLOBALS
        .iter()
        .map(|global| format!("--{}", global.name))
        .collect()
}
fn options(command: &CommandSpec) -> Vec<String> {
    command
        .parameters
        .iter()
        .filter(|parameter| !matches!(parameter.form, Form::Positional))
        .map(|parameter| format!("--{}", parameter.name))
        .collect()
}
/// The values of the positional parameters that have a fixed set of them.
fn values(command: &CommandSpec) -> Vec<String> {
    command
        .parameters
        .iter()
        .filter(|parameter| matches!(parameter.form, Form::Positional))
        .flat_map(|parameter| match parameter.accepts {
            Accepts::Choice(values) => values,
            _ => &[],
        })
        .map(|value| (*value).to_owned())
        .collect()
}
fn verbs(noun: &str) -> impl Iterator<Item = &'static CommandSpec> {
    COMMANDS.iter().filter(move |command| command.noun == noun)
}
/// What may follow the words typed so far, by those words: none, a noun, or a noun and a verb.
fn table() -> Vec<(String, Vec<String>)> {
    let nouns = NOUNS.iter().map(|noun| noun.name.to_owned());
    let shortcuts = super::help::SHORTCUTS.iter().map(|row| row.0.to_owned());
    let mut rows = vec![(
        String::new(),
        nouns.chain(shortcuts).chain(globals()).collect(),
    )];
    for noun in NOUNS {
        rows.push((
            noun.name.into(),
            verbs(noun.name)
                .map(|command| command.verb.to_owned())
                .collect(),
        ));
        for command in verbs(noun.name) {
            let mut choices = values(command);
            choices.extend(options(command));
            choices.extend(globals());
            rows.push((format!("{} {}", command.noun, command.verb), choices));
        }
    }
    rows
}
/// Global options that take the next word as their value.
fn valued() -> Vec<String> {
    GLOBALS
        .iter()
        .filter(|global| global.value)
        .map(|global| format!("--{}", global.name))
        .collect()
}

/// The completion script of a shell.
pub(super) fn script(shell: &str) -> String {
    match shell {
        "fish" => fish(),
        "powershell" => powershell(),
        "zsh" => format!("autoload -U +X bashcompinit && bashcompinit\n{}", bash()),
        _ => bash(),
    }
}
fn bash() -> String {
    let mut cases = String::new();
    for (typed, choices) in table() {
        writeln!(cases, "    '{typed}') choices='{}' ;;", choices.join(" "))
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
  case \"${{typed[*]:0:2}}\" in
{cases}  esac
  COMPREPLY=($(compgen -W \"$choices\" -- \"$current\"))
}}
complete -o default -F _armillary armillary arml
",
        valued().join(" | ")
    )
}
fn fish() -> String {
    let mut script = String::from(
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
    writeln!(script, "      case {}", valued().join(" ")).expect("Writing to a string");
    script.push_str(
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
    for (typed, choices) in table() {
        writeln!(
            script,
            "  complete -c $program -n \"test (__armillary_typed) = '{typed}'\" -a '{}'",
            choices.join(" ")
        )
        .expect("Writing to a string");
    }
    script.push_str("end\n");
    script
}
fn powershell() -> String {
    let mut rows = String::new();
    for (typed, choices) in table() {
        writeln!(rows, "    '{typed}' = '{}'", choices.join(" ")).expect("Writing to a string");
    }
    let valued: Vec<_> = valued().iter().map(|name| format!("'{name}'")).collect();
    format!(
        "Register-ArgumentCompleter -Native -CommandName armillary, arml -ScriptBlock {{
  param($word, $line, $position)
  $choices = @{{
{rows}  }}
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
        valued.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choicesFollowTheTypedWords() {
        let table = table();
        let of = |typed: &str| &table.iter().find(|row| row.0 == typed).unwrap().1;
        assert!(of("").contains(&"project".to_owned()));
        assert!(of("task").contains(&"create".to_owned()));
        assert!(of("task update").contains(&"--status".to_owned()));
        assert!(of("language set").contains(&"zh-Hans".to_owned()));
    }
    #[cfg(unix)]
    #[test]
    fn bashCompletesTheGeneratedScript() {
        let run = |line: &[&str]| {
            let words: Vec<_> = line.iter().map(|word| format!("'{word}'")).collect();
            let program = format!(
                "{}\nCOMP_WORDS=({}); COMP_CWORD={}; _armillary; echo \"${{COMPREPLY[*]}}\"",
                script("bash"),
                words.join(" "),
                line.len() - 1
            );
            let output = std::process::Command::new("/bin/bash")
                .args(["--norc", "-c", &program])
                .output()
                .unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        assert_eq!(run(&["armillary", "proj"]), "project");
        assert_eq!(run(&["armillary", "--lang", "en", "task", "cr"]), "create");
        assert_eq!(run(&["arml", "task", "update", "--stat"]), "--status");
    }
}
