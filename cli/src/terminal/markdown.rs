//! CommonMark events become presentation rows before the transcript is reflowed.
use super::style::shown;
use crate::present::{Role, Row, Text};
use pulldown_cmark::{CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};
use ratatui::style::Modifier;
use std::mem;

mod table;
use table::Grid;

pub(crate) fn render(target: &mut Text, body: &str) {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_DEFINITION_LIST;
    let mut writer = Writer {
        formats: vec![Format::default()],
        ..Writer::default()
    };
    for event in Parser::new_ext(body, options) {
        writer.event(event);
    }
    writer.flush();
    target.append(writer.document);
}

#[derive(Clone, Copy, Default)]
struct Format {
    modifiers: Modifier,
    accent: bool,
}

impl Format {
    fn role(self) -> Role {
        Role::Markup {
            modifiers: self.modifiers,
            accent: self.accent,
        }
    }
}

struct Prefix {
    first: Option<String>,
    rest: String,
}

#[derive(Default)]
struct Writer {
    document: Text,
    line: Row,
    prefixes: Vec<Prefix>,
    lists: Vec<Option<u64>>,
    formats: Vec<Format>,
    destinations: Vec<Option<String>>,
    table: Option<Grid>,
    gap: bool,
    code: bool,
}

impl Writer {
    fn format(&self) -> Format {
        *self.formats.last().expect("base format")
    }
    fn enter(&mut self, modifier: Modifier, accent: bool) {
        let mut format = self.format();
        format.modifiers.insert(modifier);
        format.accent |= accent;
        self.formats.push(format);
    }
    fn flush(&mut self) {
        if !self.line.is_empty() {
            self.finishLine();
        }
    }
    fn finishLine(&mut self) {
        if self.gap && !self.document.rows.is_empty() {
            self.document.blank();
        }
        self.gap = false;
        let mut first = Vec::new();
        let mut rest = Vec::new();
        for prefix in &mut self.prefixes {
            rest.push(shown(&prefix.rest, Role::Dim));
            first.push(match prefix.first.take() {
                Some(marker) => shown(marker, Role::Dim),
                None => shown(&prefix.rest, Role::Dim),
            });
        }
        self.document
            .prefixed(first, rest, mem::take(&mut self.line));
    }
    fn add(&mut self, text: &str, role: Role) {
        for part in text.split_inclusive('\n') {
            let value = part.trim_end_matches('\n');
            if !value.is_empty() {
                self.line.push(shown(value, role));
            }
            if part.ends_with('\n') {
                self.finishLine();
            }
        }
    }
    fn indent(&mut self, first: Option<String>, rest: String) {
        self.flush();
        self.prefixes.push(Prefix { first, rest });
    }
    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) if self.code => {
                self.add(&text.replace('\t', "    "), self.format().role())
            }
            Event::Text(text)
            | Event::Html(text)
            | Event::InlineHtml(text)
            | Event::InlineMath(text)
            | Event::DisplayMath(text) => self.add(&text, self.format().role()),
            Event::Code(text) => {
                let code = Format {
                    accent: true,
                    ..self.format()
                };
                self.add(&text, code.role());
            }
            Event::SoftBreak | Event::HardBreak => self.finishLine(),
            Event::FootnoteReference(name) => self.add(&format!("[{name}]"), Role::Accent),
            Event::TaskListMarker(checked) => {
                self.add(if checked { "☑ " } else { "☐ " }, Role::Accent)
            }
            Event::Rule => {
                self.flush();
                self.add("────────", Role::Dim);
                self.flush();
            }
        }
    }
    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Strong | Tag::Heading { .. } | Tag::TableHead | Tag::DefinitionListTitle => {
                self.enter(Modifier::BOLD, false);
            }
            Tag::Emphasis => self.enter(Modifier::ITALIC, false),
            Tag::Strikethrough => self.enter(Modifier::CROSSED_OUT, false),
            Tag::Link {
                dest_url: destination,
                link_type: linkType,
                ..
            }
            | Tag::Image {
                dest_url: destination,
                link_type: linkType,
                ..
            } => {
                self.enter(Modifier::UNDERLINED, true);
                self.destinations.push(
                    (!matches!(linkType, LinkType::Autolink | LinkType::Email)
                        && !destination.is_empty())
                    .then(|| destination.into_string()),
                );
            }
            Tag::BlockQuote(_) => self.indent(None, "│ ".into()),
            Tag::List(start) => {
                self.flush();
                self.lists.push(start);
            }
            Tag::Item => {
                let marker = match self.lists.last_mut() {
                    Some(Some(number)) => {
                        let marker = format!("{number}. ");
                        *number = number.saturating_add(1);
                        marker
                    }
                    _ => "• ".to_owned(),
                };
                let rest = " ".repeat(crate::terminal::editor::displayWidth(&marker));
                self.indent(Some(marker), rest);
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                if let CodeBlockKind::Fenced(language) = kind
                    && !language.is_empty()
                {
                    self.add(&language, Role::Dim);
                    self.flush();
                }
                self.indent(None, "  ".into());
                self.enter(Modifier::empty(), true);
                self.code = true;
            }
            Tag::FootnoteDefinition(label) => self.indent(Some(format!("[{label}] ")), "  ".into()),
            Tag::DefinitionListDefinition => self.indent(Some("· ".into()), "  ".into()),
            Tag::Table(alignment) => {
                self.flush();
                self.table = Some(Grid::new(alignment));
            }
            _ => {}
        }
    }
    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough => {
                self.formats.pop();
            }
            TagEnd::Link | TagEnd::Image => {
                self.formats.pop();
                if let Some(Some(destination)) = self.destinations.pop() {
                    self.add(&format!(" ({destination})"), Role::Dim);
                }
            }
            TagEnd::Paragraph | TagEnd::HtmlBlock => {
                self.flush();
                self.gap = true;
            }
            TagEnd::Heading(_) | TagEnd::DefinitionListTitle => {
                self.formats.pop();
                self.flush();
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Item => {
                if self
                    .prefixes
                    .last()
                    .is_some_and(|prefix| prefix.first.is_some())
                {
                    self.finishLine();
                } else {
                    self.flush();
                }
                self.prefixes.pop();
            }
            TagEnd::BlockQuote(_)
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionListDefinition => {
                self.flush();
                self.prefixes.pop();
            }
            TagEnd::CodeBlock => {
                self.flush();
                self.prefixes.pop();
                self.formats.pop();
                self.code = false;
            }
            TagEnd::TableCell => self
                .table
                .as_mut()
                .expect("open table")
                .cell(mem::take(&mut self.line)),
            TagEnd::TableRow => self.table.as_mut().expect("open table").endRow(),
            TagEnd::TableHead => {
                self.formats.pop();
                self.table.as_mut().expect("open table").endRow();
            }
            TagEnd::Table => {
                for row in self.table.take().expect("open table").rows() {
                    self.line = row;
                    self.finishLine();
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
