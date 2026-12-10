//! Tool work in a conversation: one row for each call with how it ended. The
//! arguments and the result follow when the person shows the details.
use super::style::shown;
use crate::{
    Locale,
    messages::Message as M,
    present::{Role, Row, Text, span},
    tools::ToolCatalog,
    transport::Result,
    wire::optionalText,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Tool work is indented under the message that holds it.
const INDENT: &str = "  ";
/// The rows of one result the details show.
const DETAIL_ROWS: usize = 40;
/// The characters of the text that says what a call works on.
const SUBJECT: usize = 100;
/// The characters of a passage the details show.
const PASSAGE: usize = 240;
/// Arguments that say what a call works on, in the order a row prefers them.
const SUBJECTS: [&str; 11] = [
    "path",
    "file_path",
    "filePath",
    "command",
    "pattern",
    "query",
    "url",
    "prompt",
    "question",
    "name",
    "id",
];

pub(super) struct ToolWork<'a> {
    locale: &'a Locale,
    tools: &'a ToolCatalog,
    details: bool,
    /// The calls the Session's approval mode or a permission rule approved.
    automatic: HashSet<&'a str>,
    results: HashMap<&'a str, &'a Value>,
    calls: HashSet<&'a str>,
}
impl<'a> ToolWork<'a> {
    /// Pairs the calls of a snapshot with their results.
    pub(super) fn of(
        snapshot: &'a Value,
        locale: &'a Locale,
        tools: &'a ToolCatalog,
        details: bool,
    ) -> Self {
        let mut work = Self {
            locale,
            tools,
            details,
            automatic: array(&snapshot["approvals"])
                .filter(|approval| {
                    matches!(
                        approval["decider"]["kind"].as_str(),
                        Some("approvalMode" | "permissionRule")
                    )
                })
                .filter_map(|approval| approval["call"]["id"].as_str())
                .collect(),
            results: HashMap::new(),
            calls: HashSet::new(),
        };
        for block in array(&snapshot["messages"]).flat_map(|message| array(&message["blocks"])) {
            if let Some(id) = block["toolCall"]["id"].as_str() {
                work.calls.insert(id);
            }
            if let Some(id) = block["toolResult"]["callId"].as_str() {
                work.results.insert(id, &block["toolResult"]);
            }
        }
        work
    }
    /// The rows of a call, with those of its result once there is one.
    pub(super) fn call(&self, text: &mut Text, call: &Value) -> Result<()> {
        let id = optionalText(call, "id");
        let result = self.results.get(id).copied();
        let mut row = self.head(crate::wire::text(call, "name")?, result);
        if let Some(subject) = subject(&call["arguments"]) {
            row.push(shown(format!(" {subject}"), Role::Dim));
        }
        if let Some(result) = result {
            row.extend(outcome(result, self.locale));
        }
        if self.automatic.contains(id) {
            row.push(shown(
                format!(" · {}", self.locale.t(M::ApprovalAutomatic)),
                Role::Dim,
            ));
        }
        text.row(row);
        if self.details && result.is_none_or(|result| result["receipt"].is_null()) {
            record(text, &call["arguments"]);
        }
        match result {
            Some(result) => self.ended(text, result),
            None => Ok(()),
        }
    }
    /// The rows of a result whose call the conversation does not hold.
    pub(super) fn result(&self, text: &mut Text, result: &Value) -> Result<()> {
        if self.calls.contains(optionalText(result, "callId")) {
            return Ok(());
        }
        let mut row = self.head(crate::wire::text(result, "name")?, Some(result));
        row.extend(outcome(result, self.locale));
        text.row(row);
        self.ended(text, result)
    }
    fn head(&self, name: &str, result: Option<&Value>) -> Row {
        let mark = match result {
            None => span(format!("{INDENT}→ "), Role::Accent),
            Some(result) if failed(result) => span(format!("{INDENT}✗ "), Role::Bad),
            Some(_) => span(format!("{INDENT}✓ "), Role::Good),
        };
        vec![
            mark,
            shown(self.tools.label(name, self.locale), Role::Plain),
        ]
    }
    /// What a result adds under the row of its call: why it failed, and its
    /// content in the details.
    fn ended(&self, text: &mut Text, result: &Value) -> Result<()> {
        if self.details {
            self.content(text, result)?;
        } else if failed(result)
            && let Some(reason) = reason(result)
        {
            text.row(vec![shown(format!("{INDENT}{INDENT}{reason}"), Role::Dim)]);
        }
        if self.details {
            array(&result["artifacts"])
                .filter(|value| isRecord(value))
                .for_each(|value| artifact(text, value));
        }
        Ok(())
    }
    fn content(&self, text: &mut Text, result: &Value) -> Result<()> {
        let receipt = &result["receipt"];
        if receipt["kind"] == "command" {
            for stream in ["stdout", "stderr"] {
                lines(text, optionalText(&receipt["command"], stream).trim_end());
            }
            return Ok(());
        }
        if let Some(diff) = diff(result) {
            lines(text, diff.trim_end());
            return Ok(());
        }
        let shown = match crate::research::progress("tool.result", result, self.locale, self.tools)?
        {
            Some(progress) => Some(progress),
            None => crate::effects::receipt(receipt, self.locale)?,
        };
        if let Some(passages) = passages(result) {
            self.passages(text, passages);
            return Ok(());
        }
        match (shown, &result["content"]) {
            (Some(body), _) => lines(text, &body),
            (None, Value::String(body)) => lines(text, body),
            (None, Value::Null) => {}
            (None, content) => record(text, content),
        }
        Ok(())
    }
    /// Each passage under its document.
    fn passages(&self, text: &mut Text, passages: &[Value]) {
        for passage in passages {
            let place = |name: &str| passage[name].as_str().filter(|value| !value.is_empty());
            let title = place("title").or(place("location")).unwrap_or("—");
            let mut head = vec![shown(format!("{INDENT}{INDENT}{title}"), Role::Plain)];
            let source = place("url")
                .or(place("location"))
                .filter(|source| *source != title);
            if let Some(source) = source {
                head.push(shown(format!(" · {source}"), Role::Dim));
            }
            if let Some(score) = passage["score"].as_f64() {
                head.push(shown(format!(" · {score:.2}"), Role::Dim));
            }
            text.row(head);
            let words = optionalText(passage, "text")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            // Wrapped lines of a passage keep its indent.
            let indent = || vec![shown(format!("{INDENT}{INDENT}{INDENT}"), Role::Dim)];
            text.prefixed(
                indent(),
                indent(),
                vec![shown(clipped(&words, PASSAGE), Role::Dim)],
            );
        }
    }
}
/// The passages a search of a knowledge base found.
fn passages(result: &Value) -> Option<&Vec<Value>> {
    let content = &result["content"];
    content["base"].as_str()?;
    content["passages"].as_array()
}
fn array(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}
/// The record a call keeps beside what it made.
fn isRecord(artifact: &Value) -> bool {
    artifact["mediaType"] == "application/json"
}
/// The pictures and files of one turn. They stand under its last words.
pub(super) struct Made<'a> {
    web: Option<&'a str>,
    session: &'a str,
    artifacts: Vec<&'a Value>,
}
impl<'a> Made<'a> {
    /// What the Session of a snapshot makes, linked to the console at `web`.
    pub(super) fn of(snapshot: &'a Value, web: Option<&'a str>) -> Self {
        Self {
            web,
            session: optionalText(&snapshot["session"], "id"),
            artifacts: Vec::new(),
        }
    }
    /// Adds what a message made.
    pub(super) fn add(&mut self, message: &'a Value) {
        for block in array(&message["blocks"]) {
            let results = array(&block["toolResult"]["artifacts"]);
            for value in results.chain(block.get("artifact").filter(|value| value.is_object())) {
                if !isRecord(value)
                    && self
                        .artifacts
                        .iter()
                        .all(|known| known["id"] != value["id"])
                {
                    self.artifacts.push(value);
                }
            }
        }
    }
    /// Shows them, and begins the next turn.
    pub(super) fn show(&mut self, text: &mut Text) {
        if !self.artifacts.is_empty() && text.rows.last().is_some_and(|row| !row.is_empty()) {
            text.blank();
        }
        for value in self.artifacts.drain(..) {
            artifact(text, value);
            if let Some(web) = self.web
                && optionalText(value, "mediaType").starts_with("image/")
            {
                let address = format!(
                    "{INDENT}{}/?session={}&artifact={}",
                    web.trim_end_matches('/'),
                    self.session,
                    optionalText(value, "id")
                );
                text.row(vec![shown(address, Role::Accent)]);
            }
        }
    }
}
/// The row of something a tool made, with the identifier that saves it.
pub(super) fn artifact(text: &mut Text, artifact: &Value) {
    let kind = optionalText(artifact, "mediaType");
    let kind = kind.rsplit_once('/').map_or(kind, |(_, kind)| kind);
    let mut description = format!("{INDENT}{}", kind.to_uppercase());
    let metadata = &artifact["metadata"];
    let size = if metadata["format"]["width"].is_null() {
        metadata
    } else {
        &metadata["format"]
    };
    if let (Some(width), Some(height)) = (size["width"].as_u64(), size["height"].as_u64()) {
        description.push_str(&format!(" · {width}×{height}"));
    }
    description.push_str(&format!(" · {}", optionalText(artifact, "id")));
    text.row(vec![shown(description, Role::Dim)]);
}
/// The row of a file a person attached to a message: its type, dimensions or
/// length, size and the identifier that saves it.
pub(super) fn attachment(text: &mut Text, artifact: &Value, locale: &Locale) {
    let kind = optionalText(artifact, "mediaType");
    let kind = kind.rsplit_once('/').map_or(kind, |(_, kind)| kind);
    let metadata = &artifact["metadata"];
    let mut parts = vec![kind.to_uppercase()];
    if let (Some(width), Some(height)) = (metadata["width"].as_u64(), metadata["height"].as_u64()) {
        parts.push(format!("{width}×{height}"));
    }
    if let Some(duration) = metadata["durationMs"].as_u64() {
        let seconds = (duration + 500) / 1000;
        parts.push(format!("{}:{:02}", seconds / 60, seconds % 60));
    }
    if let Ok(bytes) = optionalText(artifact, "size").parse::<u64>() {
        parts.push(byteSize(bytes));
    }
    parts.push(optionalText(artifact, "id").to_owned());
    text.row(vec![shown(
        format!(
            "{INDENT}{} {}",
            locale.t(M::MessageAttachment),
            parts.join(" · ")
        ),
        Role::Dim,
    )]);
}
fn byteSize(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", (bytes + 512) / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}
/// The name a provider tool is shown under.
fn nativeToolLabel(tool: &str, locale: &Locale) -> String {
    locale.t(match tool {
        "web_search" | "googleSearch" | "deepseek_web_search" => M::NativeToolWebSearch,
        "web_fetch" | "urlContext" | "deepseek_read_url" => M::NativeToolWebFetch,
        "file_search" => M::NativeToolFileSearch,
        "code_execution" | "codeExecution" | "code_interpreter" => M::NativeToolCodeExecution,
        other => return other.to_owned(),
    })
}
/// The rows of a call the provider ran: the tool and its input. The details
/// add the sources and the first rows of its output.
pub(super) fn native(text: &mut Text, activity: &Value, locale: &Locale, details: bool) {
    let mut head = vec![
        span(format!("{INDENT}◆ "), Role::Accent),
        shown(
            nativeToolLabel(optionalText(activity, "tool"), locale),
            Role::Plain,
        ),
    ];
    if let Some(input) = optionalText(activity, "input").lines().next() {
        head.push(shown(format!(" {}", short(input)), Role::Dim));
    }
    let sources: Vec<&Value> = array(&activity["sources"]).collect();
    if !sources.is_empty() {
        head.push(shown(
            format!(" · {} {}", locale.t(M::NativeToolSources), sources.len()),
            Role::Dim,
        ));
    }
    if activity["status"] == "failed" {
        head.push(shown(
            format!(" · {}", locale.t(M::NativeToolFailed)),
            Role::Bad,
        ));
    }
    text.row(head);
    if !details {
        return;
    }
    let mut body: Vec<String> = sources
        .iter()
        .map(|source| {
            let title = optionalText(source, "title");
            let url = optionalText(source, "url");
            if title.is_empty() {
                url.to_owned()
            } else {
                format!("{title} · {url}")
            }
        })
        .collect();
    body.extend(optionalText(activity, "output").lines().map(String::from));
    lines(text, &body.join("\n"));
}
fn lines(text: &mut Text, body: &str) {
    if body.is_empty() {
        return;
    }
    let rows: Vec<&str> = body.split('\n').collect();
    for line in rows.iter().take(DETAIL_ROWS) {
        text.row(vec![shown(
            format!("{INDENT}{INDENT}{}", line.trim_end_matches('\r')),
            Role::Dim,
        )]);
    }
    rest(text, rows.len());
}
fn record(text: &mut Text, value: &Value) {
    let rows = crate::present::record(value).rows;
    let total = rows.len();
    for row in rows.into_iter().take(DETAIL_ROWS) {
        let mut indented = vec![shown(format!("{INDENT}{INDENT}"), Role::Dim)];
        indented.extend(row.into_iter().map(|mut span| {
            span.role = Role::Dim;
            span
        }));
        text.row(indented);
    }
    rest(text, total);
}
/// How many rows the details leave out.
fn rest(text: &mut Text, total: usize) {
    if total > DETAIL_ROWS {
        text.row(vec![shown(
            format!("{INDENT}{INDENT}… +{}", total - DETAIL_ROWS),
            Role::Dim,
        )]);
    }
}
fn exitCode(result: &Value) -> Option<i64> {
    result["receipt"]["command"]["exitCode"].as_i64()
}
fn failed(result: &Value) -> bool {
    result["isError"] == true || exitCode(result).is_some_and(|code| code != 0)
}
fn diff(result: &Value) -> Option<&str> {
    result["receipt"]["fileChange"]["preview"]["fileChange"]["diff"].as_str()
}
/// How a call ended, in the words that fit on its row.
fn outcome(result: &Value, locale: &Locale) -> Option<crate::present::Span> {
    let text = if let Some(diff) = diff(result) {
        let changed = |sign: &str, heading: &str| {
            diff.lines()
                .filter(|line| line.starts_with(sign) && !line.starts_with(heading))
                .count()
        };
        format!("+{} -{}", changed("+", "+++ "), changed("-", "--- "))
    } else if let Some(passages) = passages(result) {
        locale.t(M::KnowledgeFound {
            base: optionalText(&result["content"], "base"),
            count: passages.len() as u64,
        })
    } else {
        let code = exitCode(result).filter(|code| *code != 0)?;
        format!("{} {code}", locale.t(M::CommandExit))
    };
    Some(shown(format!(" · {text}"), Role::Dim))
}
/// One line saying why a call failed.
fn reason(result: &Value) -> Option<String> {
    let content = &result["content"];
    let error = &content["error"];
    [
        error["message"].as_str(),
        error["code"].as_str(),
        result["receipt"]["command"]["stderr"].as_str(),
        content["content"][0]["text"].as_str(),
        content["text"].as_str(),
        content.as_str(),
    ]
    .into_iter()
    .flatten()
    .find_map(|text| text.lines().find(|line| !line.trim().is_empty()))
    .map(short)
}
fn short(text: &str) -> String {
    clipped(
        &text.split_whitespace().collect::<Vec<_>>().join(" "),
        SUBJECT,
    )
}
fn clipped(text: &str, characters: usize) -> String {
    match text.char_indices().nth(characters) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}
/// One line naming what a call works on, such as the file it reads or the
/// command it runs.
fn subject(arguments: &Value) -> Option<String> {
    let fields = arguments.as_object()?;
    let filled = |name: &str| {
        fields
            .get(name)
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
    };
    if let (Some(program), Some(list)) = (filled("program"), fields.get("arguments")) {
        let words: Vec<&str> = array(list).filter_map(Value::as_str).collect();
        return Some(short(&match words.as_slice() {
            // A shell given a script: the script is what runs.
            ["-c" | "-lc", script, ..] => (*script).to_owned(),
            _ => format!("{program} {}", words.join(" ")),
        }));
    }
    if let Some(text) = SUBJECTS.iter().find_map(|name| filled(name)) {
        return Some(short(text));
    }
    // A call of a capability, a Job or an Agent names it and wraps its input.
    let named = ["binding", "agent", "kind"]
        .iter()
        .find_map(|name| filled(name));
    let inner = fields.get("input").and_then(subject);
    match (named, inner) {
        (Some(named), Some(inner)) => Some(format!("{named} · {inner}")),
        (None, Some(inner)) => Some(inner),
        (Some(named), None) => Some(short(named)),
        (None, None) => fields
            .values()
            .filter_map(Value::as_str)
            .find(|text| !text.trim().is_empty())
            .map(short),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn drawn(details: bool) -> String {
        let locale = Locale::new("en");
        let tools = ToolCatalog::default();
        let diff = "--- a/notes.txt\n+++ b/notes.txt\n@@ -1,2 +1,2 @@\n-old\n+new\n+more\n";
        let blocks = [
            json!({"toolCall":{"id":"1","name":"Write","arguments":{"content":"new","path":"notes.txt"}}}),
            json!({"toolResult":{"callId":"1","name":"Write","isError":false,"content":{"sha256":"d1ge57"},"receipt":{"kind":"fileChange","fileChange":{"preview":{"fileChange":{"diff":diff}}}}}}),
            json!({"toolCall":{"id":"2","name":"Exec","arguments":{"program":"bash","arguments":["-c","cat missing"]}}}),
            json!({"toolResult":{"callId":"2","name":"Exec","isError":false,"content":{},"receipt":{"kind":"command","command":{"exitCode":1,"stdout":"","stderr":"cat: missing: No such file\n"}}}}),
            json!({"toolCall":{"id":"3","name":"CallCapability","arguments":{"binding":"draw","input":{"prompt":"A brass sphere"}}}}),
            json!({"toolResult":{"callId":"3","name":"CallCapability","isError":false,"content":{"model":"m"},"artifacts":[
                {"id":"record","mediaType":"application/json"},
                {"id":"picture","mediaType":"image/png","metadata":{"format":{"width":1024,"height":768}}}]}}),
            json!({"toolCall":{"id":"4","name":"Read","arguments":{"path":"next.txt"}}}),
        ];
        let snapshot = json!({"session":{"id":"s"},"messages":[{"blocks":blocks}]});
        let work = ToolWork::of(&snapshot, &locale, &tools, details);
        let mut text = Text::default();
        let mut made = Made::of(&snapshot, Some("https://host.test"));
        made.add(&snapshot["messages"][0]);
        for block in &blocks {
            if block.get("toolCall").is_some() {
                work.call(&mut text, &block["toolCall"]).unwrap();
            } else {
                work.result(&mut text, &block["toolResult"]).unwrap();
            }
        }
        made.show(&mut text);
        let rows = text.rows.iter();
        rows.map(|row| {
            row.iter()
                .map(|span| span.text.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
    }
    #[test]
    fn aCallIsOneRowWithHowItEnded() {
        assert_eq!(
            drawn(false),
            [
                "  ✓ Write notes.txt · +2 -1",
                "  ✗ Exec cat missing · Exit code 1",
                "    cat: missing: No such file",
                "  ✓ CallCapability draw · A brass sphere",
                "  → Read next.txt",
                "",
                "  PNG · 1024×768 · picture",
                "  https://host.test/?session=s&artifact=picture",
            ]
            .join("\n")
        );
    }
    #[test]
    fn theDetailsAddWhatWasChangedAndWritten() {
        let text = drawn(true);
        assert!(text.contains("\n    +more\n") && text.contains("\n    cat: missing"));
        assert!(text.contains("JSON · record"));
        assert!(!text.contains("d1ge57"));
    }
    #[test]
    fn aWrappedPassageKeepsItsIndent() {
        let locale = Locale::new("en");
        let tools = ToolCatalog::default();
        let words = "word ".repeat(20);
        let call =
            json!({"id":"1","name":"KnowledgeSearch","arguments":{"base":"notes","query":"q"}});
        let result = json!({"callId":"1","name":"KnowledgeSearch","isError":false,"content":{"base":"notes","passages":[
            {"title":"Notes","location":"a.md","score":0.5,"text":words}]}});
        let snapshot = json!({"session":{"id":"s"},"messages":[]});
        let work = ToolWork::of(&snapshot, &locale, &tools, true);
        let mut text = Text::default();
        work.call(&mut text, &call).unwrap();
        work.result(&mut text, &result).unwrap();
        let rows: Vec<String> = text
            .reflow(30)
            .iter()
            .map(|row| row.iter().map(|span| span.text.as_str()).collect())
            .collect();
        let passage = rows.iter().position(|row| row.contains("word")).unwrap();
        assert!(rows.len() > passage + 1);
        for row in &rows[passage..] {
            assert!(
                row.starts_with(&format!("{INDENT}{INDENT}{INDENT}word")),
                "{row:?}"
            );
        }
    }
}
