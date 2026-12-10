//! What a project tool will do, as the operator sees it before approving.
use super::Invocation;
use crate::{
    messages::Message as M,
    output,
    present::{self, Role, Text, dim, plain, span},
};
use armillaryProject::Action;
use serde_json::Value;

/// Unchanged lines shown around a change.
const CONTEXT: usize = 3;
/// Line pairs compared at most; a larger change shows as all removed, then all added.
const COMPARED: usize = 4_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Line<'a> {
    Same(&'a str),
    Removed(&'a str),
    Added(&'a str),
}

pub(super) fn show(inv: &Invocation<'_>, action: &Action, preview: &Value) {
    let mut text = Text::default();
    match action {
        Action::Command(script) => {
            text.row(vec![plain(inv.locale.t(M::ProjectCommand))]);
            for line in script.lines() {
                text.row(vec![plain("  "), span(line, Role::Strong)]);
            }
        }
        Action::Change(change) => {
            let path = change.path.display().to_string();
            let (title, before) = match &change.before {
                Some(before) => (M::ProjectChangeFile { path: &path }, before.as_str()),
                None => (M::ProjectNewFile { path: &path }, ""),
            };
            text.row(vec![span(inv.locale.t(title), Role::Strong)]);
            difference(&mut text, &compare(before, &change.after));
        }
        _ => {
            text.append(present::record(preview));
        }
    }
    output::showNotice(&text);
}

pub(super) fn difference(text: &mut Text, lines: &[Line<'_>]) {
    let near = |index: usize| {
        let last = lines.len().min(index + CONTEXT + 1);
        lines[index.saturating_sub(CONTEXT)..last]
            .iter()
            .any(|line| !matches!(line, Line::Same(_)))
    };
    let mut gap = false;
    for (index, line) in lines.iter().enumerate() {
        if !near(index) {
            gap = true;
            continue;
        }
        if std::mem::take(&mut gap) {
            text.row(vec![dim("  ...")]);
        }
        let shown = |line: &str| line.trim_end_matches(['\r', '\n']).to_owned();
        text.row(vec![match line {
            Line::Same(line) => dim(format!("  {}", shown(line))),
            Line::Removed(line) => span(format!("- {}", shown(line)), Role::Bad),
            Line::Added(line) => span(format!("+ {}", shown(line)), Role::Good),
        }]);
    }
    if gap {
        text.row(vec![dim("  ...")]);
    }
}

/// The lines of both texts in order, matched by their longest common subsequence.
pub(super) fn compare<'a>(before: &'a str, after: &'a str) -> Vec<Line<'a>> {
    let old: Vec<&str> = before.split_inclusive('\n').collect();
    let new: Vec<&str> = after.split_inclusive('\n').collect();
    let shorter = old.len().min(new.len());
    let head = (0..shorter).take_while(|i| old[*i] == new[*i]).count();
    let tail = (0..shorter - head)
        .take_while(|i| old[old.len() - 1 - i] == new[new.len() - 1 - i])
        .count();
    let (a, b) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let mut lines: Vec<Line<'a>> = old[..head].iter().copied().map(Line::Same).collect();
    if a.len() * b.len() > COMPARED {
        lines.extend(a.iter().copied().map(Line::Removed));
        lines.extend(b.iter().copied().map(Line::Added));
    } else {
        // common[i * width + j] is the longest common subsequence of a[i..] and b[j..].
        let width = b.len() + 1;
        let mut common = vec![0u32; (a.len() + 1) * width];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                common[i * width + j] = if a[i] == b[j] {
                    common[(i + 1) * width + j + 1] + 1
                } else {
                    common[(i + 1) * width + j].max(common[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                lines.push(Line::Same(a[i]));
                (i, j) = (i + 1, j + 1);
            } else if j == b.len()
                || (i < a.len() && common[(i + 1) * width + j] >= common[i * width + j + 1])
            {
                lines.push(Line::Removed(a[i]));
                i += 1;
            } else {
                lines.push(Line::Added(b[j]));
                j += 1;
            }
        }
    }
    lines.extend(old[old.len() - tail..].iter().copied().map(Line::Same));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changesShowRemovedAndAddedLines() {
        use Line::*;
        assert_eq!(
            compare("a\nb\nc\nd\n", "a\nx\nc\ny\nd\n"),
            [
                Same("a\n"),
                Removed("b\n"),
                Added("x\n"),
                Same("c\n"),
                Added("y\n"),
                Same("d\n")
            ]
        );
        assert_eq!(compare("", "a\n"), [Added("a\n")]);
        assert_eq!(compare("a\na\n", "a\n"), [Same("a\n"), Removed("a\n")]);
    }
    #[test]
    fn distantLinesAreLeftOut() {
        let before: String = (0..20).map(|n| format!("{n}\n")).collect();
        let after = before.replace("10\n", "ten\n");
        let mut text = Text::default();
        difference(&mut text, &compare(&before, &after));
        assert_eq!(
            text.unstyled().lines().collect::<Vec<_>>(),
            [
                "  ...", "  7", "  8", "  9", "- 10", "+ ten", "  11", "  12", "  13", "  ..."
            ]
        );
    }
}
