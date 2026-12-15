//! Tool work in a conversation: one row for each call with how it ended. The
//! arguments and the result follow when the person shows the details.
use super::Style::Shown;
use crate::{
    Locale,
    Messages::Message as M,
    Present::{Role, Row, Span, Text},
    Tools::ToolCatalog,
    Transport::Result,
    Wire::OptionalText,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Tool work is indented under the message that holds it.
const IndentText: &str = "  ";
/// The rows of one result the details show.
const DetailRows: usize = 40;
/// The characters of the text that says what a call works on.
const SubjectCharacters: usize = 100;
/// The characters of a passage the details show.
const PassageCharacters: usize = 240;
/// Arguments that say what a call works on, in the order a row prefers them.
const Subjects: [&str; 11] = [
    "Path",
    "file_path",
    "FilePath",
    "Command",
    "Pattern",
    "Query",
    "Url",
    "Prompt",
    "Question",
    "Name",
    "Id",
];

pub(super) struct ToolWork<'a> {
    Locale: &'a Locale,
    Tools: &'a ToolCatalog,
    Details: bool,
    /// The calls no person approved.
    Automatic: HashSet<&'a str>,
    Results: HashMap<&'a str, &'a Value>,
    Calls: HashSet<&'a str>,
}
impl<'a> ToolWork<'a> {
    /// Pairs the calls of a snapshot with their results.
    pub(super) fn Of(
        Snapshot: &'a Value,
        Locale: &'a Locale,
        Tools: &'a ToolCatalog,
        Details: bool,
    ) -> Self {
        let mut Work = Self {
            Locale,
            Tools,
            Details,
            Automatic: Array(&Snapshot["Approvals"])
                .filter(|Approval| {
                    matches!(
                        Approval["Decider"]["Kind"].as_str(),
                        Some("ApprovalMode" | "PermissionRule" | "AutoMode")
                    )
                })
                .filter_map(|Approval| Approval["Call"]["Id"].as_str())
                .collect(),
            Results: HashMap::new(),
            Calls: HashSet::new(),
        };
        for Block in Array(&Snapshot["Messages"]).flat_map(|Message| Array(&Message["Blocks"])) {
            if let Some(Id) = Block["ToolCall"]["Id"].as_str() {
                Work.Calls.insert(Id);
            }
            if let Some(Id) = Block["ToolResult"]["CallId"].as_str() {
                Work.Results.insert(Id, &Block["ToolResult"]);
            }
        }
        Work
    }
    /// The rows of a call, with those of its result once there is one.
    pub(super) fn Call(&self, Text: &mut Text, Call: &Value) -> Result<()> {
        let Id = OptionalText(Call, "Id");
        let Result = self.Results.get(Id).copied();
        let mut Row = self.Head(crate::Wire::Text(Call, "Name")?, Result);
        if let Some(Subject) = Subject(&Call["Arguments"]) {
            Row.push(Shown(format!(" {Subject}"), Role::Dim));
        }
        if let Some(Result) = Result {
            Row.extend(Outcome(Result, self.Locale));
        }
        if self.Automatic.contains(Id) {
            Row.push(Shown(
                format!(" · {}", self.Locale.T(M::ApprovalAutomatic)),
                Role::Dim,
            ));
        }
        Text.Row(Row);
        if self.Details && Result.is_none_or(|Result| Result["Receipt"].is_null()) {
            Record(Text, &Call["Arguments"]);
        }
        match Result {
            Some(Result) => self.Ended(Text, Result),
            None => Ok(()),
        }
    }
    /// The rows of a result whose call the conversation does not hold.
    pub(super) fn Result(&self, Text: &mut Text, Result: &Value) -> Result<()> {
        if self.Calls.contains(OptionalText(Result, "CallId")) {
            return Ok(());
        }
        let mut Row = self.Head(crate::Wire::Text(Result, "Name")?, Some(Result));
        Row.extend(Outcome(Result, self.Locale));
        Text.Row(Row);
        self.Ended(Text, Result)
    }
    fn Head(&self, Name: &str, Result: Option<&Value>) -> Row {
        let Mark = match Result {
            None => Span(format!("{IndentText}→ "), Role::Accent),
            Some(Result) if Failed(Result) => Span(format!("{IndentText}✗ "), Role::Bad),
            Some(_) => Span(format!("{IndentText}✓ "), Role::Good),
        };
        vec![
            Mark,
            Shown(self.Tools.Label(Name, self.Locale), Role::Plain),
        ]
    }
    /// What a result adds under the row of its call: why it failed, and its
    /// content in the details.
    fn Ended(&self, Text: &mut Text, Result: &Value) -> Result<()> {
        if self.Details {
            self.Content(Text, Result)?;
        } else if Failed(Result)
            && let Some(Reason) = Reason(Result)
        {
            Text.Row(vec![Shown(
                format!("{IndentText}{IndentText}{Reason}"),
                Role::Dim,
            )]);
        }
        if self.Details {
            Array(&Result["Artifacts"])
                .filter(|Value| IsRecord(Value))
                .for_each(|Value| Artifact(Text, Value));
        }
        Ok(())
    }
    fn Content(&self, Text: &mut Text, Result: &Value) -> Result<()> {
        let Receipt = &Result["Receipt"];
        if Receipt["Kind"] == "Command" {
            for Stream in ["Stdout", "Stderr"] {
                Lines(Text, OptionalText(&Receipt["Command"], Stream).trim_end());
            }
            return Ok(());
        }
        if let Some(Diff) = Diff(Result) {
            Lines(Text, Diff.trim_end());
            return Ok(());
        }
        let Shown = match crate::Research::Progress("Tool.Result", Result, self.Locale, self.Tools)?
        {
            Some(Progress) => Some(Progress),
            None => crate::Effects::Receipt(Receipt, self.Locale)?,
        };
        if let Some(Passages) = Passages(Result) {
            self.Passages(Text, Passages);
            return Ok(());
        }
        if let Some(Mail) = Mail(Result) {
            self.Mail(Text, Mail);
            return Ok(());
        }
        if let Some(Read) = Read(Result) {
            if let Some(Url) = Read["Url"].as_str() {
                Lines(Text, Url);
            }
            Lines(Text, OptionalText(Read, "Text").trim_end());
            return Ok(());
        }
        match (Shown, &Result["Content"]) {
            (Some(Body), _) => Lines(Text, &Body),
            (None, Value::String(Body)) => Lines(Text, Body),
            (None, Value::Null) => {}
            (None, Content) => Record(Text, Content),
        }
        Ok(())
    }
    /// The messages a search found, a message read or a message sent.
    fn Mail(&self, Text: &mut Text, Mail: &Value) {
        if let Some(Messages) = Mail["Messages"].as_array() {
            for Message in Messages {
                let Senders: Vec<&str> = Array(&Message["From"])
                    .map(|Address| {
                        match Address["Name"].as_str().filter(|Name| !Name.is_empty()) {
                            Some(Explicit) => Explicit,
                            // An address may omit the display name.
                            None => OptionalText(Address, "Email"),
                        }
                    })
                    .collect();
                let Role = if Message["Unread"] == true {
                    Role::Plain
                } else {
                    Role::Dim
                };
                Text.Row(vec![
                    Shown(
                        format!("{IndentText}{IndentText}{}", Senders.join(", ")),
                        Role,
                    ),
                    Shown(format!(" · {}", OptionalText(Message, "Subject")), Role),
                    Shown(
                        format!(" · {}", OptionalText(Message, "ReceivedAt")),
                        Role::Dim,
                    ),
                ]);
            }
            return;
        }
        for Head in crate::Effects::MailHeads(Mail, self.Locale) {
            Lines(Text, &Head);
        }
        if let Some(Body) = Mail["Text"].as_str() {
            Lines(Text, Body.trim_end());
        }
        for Attachment in Array(&Mail["Attachments"]) {
            Lines(
                Text,
                &format!(
                    "📎 {} · {}",
                    OptionalText(Attachment, "Name"),
                    Attachment["Size"].as_u64().unwrap_or(0)
                ),
            );
        }
    }
    /// Each passage under its document.
    fn Passages(&self, Text: &mut Text, Passages: &[Value]) {
        for Passage in Passages {
            let Place = |Name: &str| Passage[Name].as_str().filter(|Value| !Value.is_empty());
            let Title = match Place("Title").or(Place("Location")) {
                Some(Explicit) => Explicit,
                // Show a dash when both location labels are absent.
                None => "—",
            };
            let mut Head = vec![Shown(
                format!("{IndentText}{IndentText}{Title}"),
                Role::Plain,
            )];
            let Source = Place("Url")
                .or(Place("Location"))
                .filter(|Source| *Source != Title);
            if let Some(Source) = Source {
                Head.push(Shown(format!(" · {Source}"), Role::Dim));
            }
            if let Some(Score) = Passage["Score"].as_f64() {
                Head.push(Shown(format!(" · {Score:.2}"), Role::Dim));
            }
            Text.Row(Head);
            let Words = OptionalText(Passage, "Text")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            // Wrapped lines of a passage keep its indent.
            let Indent = || {
                vec![Shown(
                    format!("{IndentText}{IndentText}{IndentText}"),
                    Role::Dim,
                )]
            };
            Text.Prefixed(
                Indent(),
                Indent(),
                vec![Shown(Clipped(&Words, PassageCharacters), Role::Dim)],
            );
        }
    }
}
/// The passages a search of a knowledge base found.
fn Passages(Result: &Value) -> Option<&Vec<Value>> {
    let Content = &Result["Content"];
    Content["Base"].as_str()?;
    Content["Passages"].as_array()
}
/// The result of a mail tool.
fn Mail(Result: &Value) -> Option<&Value> {
    let Content = &Result["Content"];
    Content["Mailbox"].as_str()?;
    (Content["Messages"].is_array()
        || Content["Text"].is_string()
        || Content["MessageId"].is_string())
    .then_some(Content)
}
/// The lines a read of a knowledge base returned.
fn Read(Result: &Value) -> Option<&Value> {
    let Content = &Result["Content"];
    Content["Base"].as_str()?;
    Content["Path"].as_str()?;
    Content["Text"].as_str()?;
    Content["EndLine"].as_u64()?;
    Some(Content)
}
fn Array(Value: &Value) -> impl Iterator<Item = &Value> {
    Value.as_array().into_iter().flatten()
}
/// The record a call keeps beside what it made.
fn IsRecord(Artifact: &Value) -> bool {
    Artifact["MediaType"] == "application/json"
}
/// The pictures and files of one turn. They stand under its last words.
pub(super) struct Made<'a> {
    Web: Option<&'a str>,
    Session: &'a str,
    Artifacts: Vec<&'a Value>,
}
impl<'a> Made<'a> {
    /// What the Session of a snapshot makes, linked to the console at `web`.
    pub(super) fn Of(Snapshot: &'a Value, Web: Option<&'a str>) -> Self {
        Self {
            Web,
            Session: OptionalText(&Snapshot["Session"], "Id"),
            Artifacts: Vec::new(),
        }
    }
    /// Adds what a message made.
    pub(super) fn Add(&mut self, Message: &'a Value) {
        for Block in Array(&Message["Blocks"]) {
            let Results = Array(&Block["ToolResult"]["Artifacts"]);
            for Value in Results.chain(Block.get("Artifact").filter(|Value| Value.is_object())) {
                if !IsRecord(Value)
                    && self
                        .Artifacts
                        .iter()
                        .all(|Known| Known["Id"] != Value["Id"])
                {
                    self.Artifacts.push(Value);
                }
            }
        }
    }
    /// Shows them, and begins the next turn.
    pub(super) fn Show(&mut self, Text: &mut Text) {
        if !self.Artifacts.is_empty() && Text.Rows.last().is_some_and(|Row| !Row.is_empty()) {
            Text.Blank();
        }
        for Value in self.Artifacts.drain(..) {
            Artifact(Text, Value);
            if let Some(Web) = self.Web
                && OptionalText(Value, "MediaType").starts_with("image/")
            {
                let Address = format!(
                    "{IndentText}{}/?session={}&artifact={}",
                    Web.trim_end_matches('/'),
                    self.Session,
                    OptionalText(Value, "Id")
                );
                Text.Row(vec![Shown(Address, Role::Accent)]);
            }
        }
    }
}
/// The row of something a tool made, with the identifier that saves it.
pub(super) fn Artifact(Text: &mut Text, Artifact: &Value) {
    let Kind = OptionalText(Artifact, "MediaType");
    let Kind = Kind.rsplit_once('/').map_or(Kind, |(_, Kind)| Kind);
    let mut Description = format!("{IndentText}{}", Kind.to_uppercase());
    let Metadata = &Artifact["Metadata"];
    let Size = if Metadata["Format"]["Width"].is_null() {
        Metadata
    } else {
        &Metadata["Format"]
    };
    if let (Some(Width), Some(Height)) = (Size["Width"].as_u64(), Size["Height"].as_u64()) {
        Description.push_str(&format!(" · {Width}×{Height}"));
    }
    Description.push_str(&format!(" · {}", OptionalText(Artifact, "Id")));
    Text.Row(vec![Shown(Description, Role::Dim)]);
}
/// The row of a file a person attached to a message: its type, dimensions or
/// length, size and the identifier that saves it.
pub(super) fn Attachment(Text: &mut Text, Artifact: &Value, Locale: &Locale) {
    let Kind = OptionalText(Artifact, "MediaType");
    let Kind = Kind.rsplit_once('/').map_or(Kind, |(_, Kind)| Kind);
    let Metadata = &Artifact["Metadata"];
    let mut Parts = vec![Kind.to_uppercase()];
    if let (Some(Width), Some(Height)) = (Metadata["Width"].as_u64(), Metadata["Height"].as_u64()) {
        Parts.push(format!("{Width}×{Height}"));
    }
    if let Some(Duration) = Metadata["DurationMs"].as_u64() {
        let Seconds = (Duration + 500) / 1000;
        Parts.push(format!("{}:{:02}", Seconds / 60, Seconds % 60));
    }
    if let Ok(Bytes) = OptionalText(Artifact, "Size").parse::<u64>() {
        Parts.push(ByteSize(Bytes));
    }
    Parts.push(OptionalText(Artifact, "Id").to_owned());
    Text.Row(vec![Shown(
        format!(
            "{IndentText}{} {}",
            Locale.T(M::MessageAttachment),
            Parts.join(" · ")
        ),
        Role::Dim,
    )]);
}
fn ByteSize(Bytes: u64) -> String {
    match Bytes {
        0..1024 => format!("{Bytes} B"),
        1024..1_048_576 => format!("{} KB", (Bytes + 512) / 1024),
        _ => format!("{:.1} MB", Bytes as f64 / 1_048_576.0),
    }
}
/// The name a provider tool is shown under.
fn NativeToolLabel(Tool: &str, Locale: &Locale) -> String {
    Locale.T(match Tool {
        "web_search" | "googleSearch" | "deepseek_web_search" => M::NativeToolWebSearch,
        "web_fetch" | "urlContext" | "deepseek_read_url" => M::NativeToolWebFetch,
        "file_search" => M::NativeToolFileSearch,
        "code_execution" | "CodeExecution" | "code_interpreter" => M::NativeToolCodeExecution,
        Other => return Other.to_owned(),
    })
}
/// The rows of a call the provider ran: the tool and its input. The details
/// add the sources and the first rows of its output.
pub(super) fn Native(Text: &mut Text, Activity: &Value, Locale: &Locale, Details: bool) {
    let mut Head = vec![
        Span(format!("{IndentText}◆ "), Role::Accent),
        Shown(
            NativeToolLabel(OptionalText(Activity, "Tool"), Locale),
            Role::Plain,
        ),
    ];
    if let Some(Input) = OptionalText(Activity, "Input").lines().next() {
        Head.push(Shown(format!(" {}", Short(Input)), Role::Dim));
    }
    let Sources: Vec<&Value> = Array(&Activity["Sources"]).collect();
    if !Sources.is_empty() {
        Head.push(Shown(
            format!(" · {} {}", Locale.T(M::NativeToolSources), Sources.len()),
            Role::Dim,
        ));
    }
    if Activity["Status"] == "Failed" {
        Head.push(Shown(
            format!(" · {}", Locale.T(M::NativeToolFailed)),
            Role::Bad,
        ));
    }
    Text.Row(Head);
    if !Details {
        return;
    }
    let mut Body: Vec<String> = Sources
        .iter()
        .map(|Source| {
            let Title = OptionalText(Source, "Title");
            let Url = OptionalText(Source, "Url");
            if Title.is_empty() {
                Url.to_owned()
            } else {
                format!("{Title} · {Url}")
            }
        })
        .collect();
    Body.extend(OptionalText(Activity, "Output").lines().map(String::from));
    Lines(Text, &Body.join("\n"));
}
fn Lines(Text: &mut Text, Body: &str) {
    if Body.is_empty() {
        return;
    }
    let Rows: Vec<&str> = Body.split('\n').collect();
    for Line in Rows.iter().take(DetailRows) {
        Text.Row(vec![Shown(
            format!("{IndentText}{IndentText}{}", Line.trim_end_matches('\r')),
            Role::Dim,
        )]);
    }
    Rest(Text, Rows.len());
}
fn Record(Text: &mut Text, Value: &Value) {
    let Rows = crate::Present::Record(Value).Rows;
    let Total = Rows.len();
    for Row in Rows.into_iter().take(DetailRows) {
        let mut Indented = vec![Shown(format!("{IndentText}{IndentText}"), Role::Dim)];
        Indented.extend(Row.into_iter().map(|mut Span| {
            Span.Role = Role::Dim;
            Span
        }));
        Text.Row(Indented);
    }
    Rest(Text, Total);
}
/// How many rows the details leave out.
fn Rest(Text: &mut Text, Total: usize) {
    if Total > DetailRows {
        Text.Row(vec![Shown(
            format!("{IndentText}{IndentText}… +{}", Total - DetailRows),
            Role::Dim,
        )]);
    }
}
fn ExitCode(Result: &Value) -> Option<i64> {
    Result["Receipt"]["Command"]["ExitCode"].as_i64()
}
fn Failed(Result: &Value) -> bool {
    Result["IsError"] == true || ExitCode(Result).is_some_and(|Code| Code != 0)
}
fn Diff(Result: &Value) -> Option<&str> {
    Result["Receipt"]["FileChange"]["Preview"]["FileChange"]["Diff"].as_str()
}
/// How a call ended, in the words that fit on its row.
fn Outcome(Result: &Value, Locale: &Locale) -> Option<crate::Present::Span> {
    let Text = if let Some(Diff) = Diff(Result) {
        let Changed = |Sign: &str, Heading: &str| {
            Diff.lines()
                .filter(|Line| Line.starts_with(Sign) && !Line.starts_with(Heading))
                .count()
        };
        format!("+{} -{}", Changed("+", "+++ "), Changed("-", "--- "))
    } else if let Some(Passages) = Passages(Result) {
        Locale.T(M::KnowledgeFound {
            Base: OptionalText(&Result["Content"], "Base"),
            Count: Passages.len() as u64,
        })
    } else if let Some(Mail) = Mail(Result) {
        let Mailbox = OptionalText(Mail, "Mailbox");
        match Mail["Messages"].as_array() {
            Some(Messages) => Locale.T(M::MailFound {
                Mailbox,
                Count: Messages.len() as u64,
            }),
            None if Mail["Text"].is_string() => Short(OptionalText(Mail, "Subject")),
            None => Locale.T(M::MailSent { Mailbox }),
        }
    } else if let Some(Read) = Read(Result) {
        Locale.T(M::KnowledgeRead {
            Path: OptionalText(Read, "Path"),
            Start: &crate::Present::ShownCount(&Read["StartLine"]).to_string(),
            End: &crate::Present::ShownCount(&Read["EndLine"]).to_string(),
            Total: &crate::Present::ShownCount(&Read["TotalLines"]).to_string(),
        })
    } else {
        let Code = ExitCode(Result).filter(|Code| *Code != 0)?;
        format!("{} {Code}", Locale.T(M::CommandExit))
    };
    Some(Shown(format!(" · {Text}"), Role::Dim))
}
/// One line saying why a call failed.
fn Reason(Result: &Value) -> Option<String> {
    let Content = &Result["Content"];
    let Error = &Content["Error"];
    [
        Error["Message"].as_str(),
        Error["Code"].as_str(),
        Result["Receipt"]["Command"]["Stderr"].as_str(),
        Content["Content"][0]["Text"].as_str(),
        Content["Text"].as_str(),
        Content.as_str(),
    ]
    .into_iter()
    .flatten()
    .find_map(|Text| Text.lines().find(|Line| !Line.trim().is_empty()))
    .map(Short)
}
fn Short(Text: &str) -> String {
    Clipped(
        &Text.split_whitespace().collect::<Vec<_>>().join(" "),
        SubjectCharacters,
    )
}
fn Clipped(Text: &str, Characters: usize) -> String {
    match Text.char_indices().nth(Characters) {
        Some((End, _)) => format!("{}…", &Text[..End]),
        None => Text.into(),
    }
}
/// One line naming what a call works on, such as the file it reads or the
/// command it runs.
fn Subject(Arguments: &Value) -> Option<String> {
    let Fields = Arguments.as_object()?;
    let Filled = |Name: &str| {
        Fields
            .get(Name)
            .and_then(Value::as_str)
            .filter(|Text| !Text.trim().is_empty())
    };
    if let (Some(Program), Some(List)) = (Filled("Program"), Fields.get("Arguments")) {
        let Words: Vec<&str> = Array(List).filter_map(Value::as_str).collect();
        return Some(Short(&match Words.as_slice() {
            // A shell given a script: the script is what runs.
            ["-c" | "-lc", Script, ..] => (*Script).to_owned(),
            _ => format!("{Program} {}", Words.join(" ")),
        }));
    }
    if let Some(Text) = Subjects.iter().find_map(|Name| Filled(Name)) {
        return Some(Short(Text));
    }
    // A call of a capability, a Job or an Agent names it and wraps its input.
    let Named = ["Binding", "Agent", "Kind"]
        .iter()
        .find_map(|Name| Filled(Name));
    let Inner = Fields.get("Input").and_then(Subject);
    match (Named, Inner) {
        (Some(Named), Some(Inner)) => Some(format!("{Named} · {Inner}")),
        (None, Some(Inner)) => Some(Inner),
        (Some(Named), None) => Some(Short(Named)),
        (None, None) => Fields
            .values()
            .filter_map(Value::as_str)
            .find(|Text| !Text.trim().is_empty())
            .map(Short),
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;
    fn Drawn(Details: bool) -> String {
        let Locale = Locale::New("en");
        let Tools = ToolCatalog::default();
        let Diff = "--- a/notes.txt\n+++ b/notes.txt\n@@ -1,2 +1,2 @@\n-old\n+new\n+more\n";
        let Blocks = [
            json!({"ToolCall":{"Id":"1","Name":"Write","Arguments":{"Content":"new","Path":"notes.txt"}}}),
            json!({"ToolResult":{"CallId":"1","Name":"Write","IsError":false,"Content":{"Sha256":"d1ge57"},"Receipt":{"Kind":"FileChange","FileChange":{"Preview":{"FileChange":{"Diff":Diff}}}}}}),
            json!({"ToolCall":{"Id":"2","Name":"Exec","Arguments":{"Program":"bash","Arguments":["-c","cat missing"]}}}),
            json!({"ToolResult":{"CallId":"2","Name":"Exec","IsError":false,"Content":{},"Receipt":{"Kind":"Command","Command":{"ExitCode":1,"Stdout":"","Stderr":"cat: missing: No such file\n"}}}}),
            json!({"ToolCall":{"Id":"3","Name":"CallCapability","Arguments":{"Binding":"draw","Input":{"Prompt":"A brass sphere"}}}}),
            json!({"ToolResult":{"CallId":"3","Name":"CallCapability","IsError":false,"Content":{"Model":"m"},"Artifacts":[
                {"Id":"record","MediaType":"application/json"},
                {"Id":"picture","MediaType":"image/png","Metadata":{"Format":{"Width":1024,"Height":768}}}]}}),
            json!({"ToolCall":{"Id":"4","Name":"Read","Arguments":{"Path":"next.txt"}}}),
        ];
        let Snapshot = json!({"Session":{"Id":"s"},"Messages":[{"Blocks":Blocks}]});
        let Work = ToolWork::Of(&Snapshot, &Locale, &Tools, Details);
        let mut Text = Text::default();
        let mut Made = Made::Of(&Snapshot, Some("https://host.test"));
        Made.Add(&Snapshot["Messages"][0]);
        for Block in &Blocks {
            if Block.get("ToolCall").is_some() {
                Work.Call(&mut Text, &Block["ToolCall"]).unwrap();
            } else {
                Work.Result(&mut Text, &Block["ToolResult"]).unwrap();
            }
        }
        Made.Show(&mut Text);
        let Rows = Text.Rows.iter();
        Rows.map(|Row| {
            Row.iter()
                .map(|Span| Span.Text.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
    }
    #[test]
    fn ACallIsOneRowWithHowItEnded() {
        assert_eq!(
            Drawn(false),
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
    fn TheDetailsAddWhatWasChangedAndWritten() {
        let Text = Drawn(true);
        assert!(Text.contains("\n    +more\n") && Text.contains("\n    cat: missing"));
        assert!(Text.contains("JSON · record"));
        assert!(!Text.contains("D1ge57"));
    }
    #[test]
    fn AWrappedPassageKeepsItsIndent() {
        let Locale = Locale::New("en");
        let Tools = ToolCatalog::default();
        let Words = "word ".repeat(20);
        let Call =
            json!({"Id":"1","Name":"KnowledgeSearch","Arguments":{"Base":"notes","Query":"q"}});
        let Result = json!({"CallId":"1","Name":"KnowledgeSearch","IsError":false,"Content":{"Base":"notes","Passages":[
            {"Title":"Notes","Location":"a.md","Score":0.5,"Text":Words}]}});
        let Snapshot = json!({"Session":{"Id":"s"},"Messages":[]});
        let Work = ToolWork::Of(&Snapshot, &Locale, &Tools, true);
        let mut Text = Text::default();
        Work.Call(&mut Text, &Call).unwrap();
        Work.Result(&mut Text, &Result).unwrap();
        let Rows: Vec<String> = Text
            .Reflow(30)
            .iter()
            .map(|Row| Row.iter().map(|Span| Span.Text.as_str()).collect())
            .collect();
        let Passage = Rows.iter().position(|Row| Row.contains("word")).unwrap();
        assert!(Rows.len() > Passage + 1);
        for Row in &Rows[Passage..] {
            assert!(
                Row.starts_with(&format!("{IndentText}{IndentText}{IndentText}word")),
                "{Row:?}"
            );
        }
    }
}
