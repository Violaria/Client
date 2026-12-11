//! CommonMark events become presentation rows before the transcript is reflowed.
use super::Style::Shown;
use crate::Present::{Role, Row, Text};
use pulldown_cmark::{CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};
use ratatui::style::Modifier;
use std::mem;

mod Table;
use Table::Grid;

pub(crate) fn Render(Target: &mut Text, Body: &str) {
    let Options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_DEFINITION_LIST;
    let mut Writer = Writer {
        Formats: vec![Format::default()],
        ..Writer::default()
    };
    for Event in Parser::new_ext(Body, Options) {
        Writer.Event(Event);
    }
    Writer.Flush();
    Target.Append(Writer.Document);
}

#[derive(Clone, Copy, Default)]
struct Format {
    Modifiers: Modifier,
    Accent: bool,
}

impl Format {
    fn Role(self) -> Role {
        Role::Markup {
            Modifiers: self.Modifiers,
            Accent: self.Accent,
        }
    }
}

struct Prefix {
    First: Option<String>,
    Rest: String,
}

#[derive(Default)]
struct Writer {
    Document: Text,
    Line: Row,
    Prefixes: Vec<Prefix>,
    Lists: Vec<Option<u64>>,
    Formats: Vec<Format>,
    Destinations: Vec<Option<String>>,
    Table: Option<Grid>,
    Gap: bool,
    Code: bool,
}

impl Writer {
    fn Format(&self) -> Format {
        *self.Formats.last().expect("base format")
    }
    fn Enter(&mut self, Modifier: Modifier, Accent: bool) {
        let mut Format = self.Format();
        Format.Modifiers.insert(Modifier);
        Format.Accent |= Accent;
        self.Formats.push(Format);
    }
    fn Flush(&mut self) {
        if !self.Line.is_empty() {
            self.FinishLine();
        }
    }
    fn FinishLine(&mut self) {
        if self.Gap && !self.Document.Rows.is_empty() {
            self.Document.Blank();
        }
        self.Gap = false;
        let mut First = Vec::new();
        let mut Rest = Vec::new();
        for Prefix in &mut self.Prefixes {
            Rest.push(Shown(&Prefix.Rest, Role::Dim));
            First.push(match Prefix.First.take() {
                Some(Marker) => Shown(Marker, Role::Dim),
                None => Shown(&Prefix.Rest, Role::Dim),
            });
        }
        self.Document
            .Prefixed(First, Rest, mem::take(&mut self.Line));
    }
    fn Add(&mut self, Text: &str, Role: Role) {
        for Part in Text.split_inclusive('\n') {
            let Value = Part.trim_end_matches('\n');
            if !Value.is_empty() {
                self.Line.push(Shown(Value, Role));
            }
            if Part.ends_with('\n') {
                self.FinishLine();
            }
        }
    }
    fn Indent(&mut self, First: Option<String>, Rest: String) {
        self.Flush();
        self.Prefixes.push(Prefix { First, Rest });
    }
    fn Event(&mut self, Event: Event<'_>) {
        match Event {
            Event::Start(Tag) => self.Start(Tag),
            Event::End(Tag) => self.End(Tag),
            Event::Text(Text) if self.Code => {
                self.Add(&Text.replace('\t', "    "), self.Format().Role())
            }
            Event::Text(Text)
            | Event::Html(Text)
            | Event::InlineHtml(Text)
            | Event::InlineMath(Text)
            | Event::DisplayMath(Text) => self.Add(&Text, self.Format().Role()),
            Event::Code(Text) => {
                let Code = Format {
                    Accent: true,
                    ..self.Format()
                };
                self.Add(&Text, Code.Role());
            }
            Event::SoftBreak | Event::HardBreak => self.FinishLine(),
            Event::FootnoteReference(Name) => self.Add(&format!("[{Name}]"), Role::Accent),
            Event::TaskListMarker(Checked) => {
                self.Add(if Checked { "☑ " } else { "☐ " }, Role::Accent)
            }
            Event::Rule => {
                self.Flush();
                self.Add("────────", Role::Dim);
                self.Flush();
            }
        }
    }
    fn Start(&mut self, Tag: Tag<'_>) {
        match Tag {
            Tag::Strong | Tag::Heading { .. } | Tag::TableHead | Tag::DefinitionListTitle => {
                self.Enter(Modifier::BOLD, false);
            }
            Tag::Emphasis => self.Enter(Modifier::ITALIC, false),
            Tag::Strikethrough => self.Enter(Modifier::CROSSED_OUT, false),
            Tag::Link {
                dest_url: Destination,
                link_type: LinkType,
                ..
            }
            | Tag::Image {
                dest_url: Destination,
                link_type: LinkType,
                ..
            } => {
                self.Enter(Modifier::UNDERLINED, true);
                self.Destinations.push(
                    (!matches!(LinkType, LinkType::Autolink | LinkType::Email)
                        && !Destination.is_empty())
                    .then(|| Destination.into_string()),
                );
            }
            Tag::BlockQuote(_) => self.Indent(None, "│ ".into()),
            Tag::List(Start) => {
                self.Flush();
                self.Lists.push(Start);
            }
            Tag::Item => {
                let Marker = match self.Lists.last_mut() {
                    Some(Some(Number)) => {
                        let Marker = format!("{Number}. ");
                        *Number = Number.saturating_add(1);
                        Marker
                    }
                    _ => "• ".to_owned(),
                };
                let Rest = " ".repeat(crate::Terminal::Editor::DisplayWidth(&Marker));
                self.Indent(Some(Marker), Rest);
            }
            Tag::CodeBlock(Kind) => {
                self.Flush();
                if let CodeBlockKind::Fenced(Language) = Kind
                    && !Language.is_empty()
                {
                    self.Add(&Language, Role::Dim);
                    self.Flush();
                }
                self.Indent(None, "  ".into());
                self.Enter(Modifier::empty(), true);
                self.Code = true;
            }
            Tag::FootnoteDefinition(Label) => self.Indent(Some(format!("[{Label}] ")), "  ".into()),
            Tag::DefinitionListDefinition => self.Indent(Some("· ".into()), "  ".into()),
            Tag::Table(Alignment) => {
                self.Flush();
                self.Table = Some(Grid::New(Alignment));
            }
            _ => {}
        }
    }
    fn End(&mut self, Tag: TagEnd) {
        match Tag {
            TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough => {
                self.Formats.pop();
            }
            TagEnd::Link | TagEnd::Image => {
                self.Formats.pop();
                if let Some(Some(Destination)) = self.Destinations.pop() {
                    self.Add(&format!(" ({Destination})"), Role::Dim);
                }
            }
            TagEnd::Paragraph | TagEnd::HtmlBlock => {
                self.Flush();
                self.Gap = true;
            }
            TagEnd::Heading(_) | TagEnd::DefinitionListTitle => {
                self.Formats.pop();
                self.Flush();
            }
            TagEnd::List(_) => {
                self.Flush();
                self.Lists.pop();
            }
            TagEnd::Item => {
                if self
                    .Prefixes
                    .last()
                    .is_some_and(|Prefix| Prefix.First.is_some())
                {
                    self.FinishLine();
                } else {
                    self.Flush();
                }
                self.Prefixes.pop();
            }
            TagEnd::BlockQuote(_)
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionListDefinition => {
                self.Flush();
                self.Prefixes.pop();
            }
            TagEnd::CodeBlock => {
                self.Flush();
                self.Prefixes.pop();
                self.Formats.pop();
                self.Code = false;
            }
            TagEnd::TableCell => self
                .Table
                .as_mut()
                .expect("open table")
                .Cell(mem::take(&mut self.Line)),
            TagEnd::TableRow => self.Table.as_mut().expect("open table").EndRow(),
            TagEnd::TableHead => {
                self.Formats.pop();
                self.Table.as_mut().expect("open table").EndRow();
            }
            TagEnd::Table => {
                for Row in self.Table.take().expect("open table").Rows() {
                    self.Line = Row;
                    self.FinishLine();
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod Tests;
