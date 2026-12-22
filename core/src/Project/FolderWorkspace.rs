//! The tools of a Session that works in a folder of this device. They have
//! the arguments and results of the Host's tools of the same names.
mod Command;
mod History;
pub mod Processes;
pub mod Remote;
#[cfg(target_os = "linux")]
mod SandboxExport;
mod Search;
mod ToolReceipts;
pub use ToolReceipts::{Entry, Ledger};

use ArmillaryKernel::BuildFilePreview;
use ArmillaryKernel::HashBytes as Digest;
use ArmillaryProtocol::{
    DeviceFault, DeviceReply, FileChangePreview, FileChangeReceipt, FolderContext, ToolCall,
    ToolPreview, ToolResult,
};
use cap_std::{
    ambient_authority,
    fs::{Dir, File, OpenOptions},
};
use serde_json::{Value, json};
use std::{
    future::Future,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

const FileBytes: usize = 131_072;
const ReadBytes: u64 = 65_536;
const DefaultReadBytes: u64 = 32_768;
/// The largest image Read returns; the reply that carries it stays below the
/// Host's device reply limit.
const ImageBytes: u64 = 5 * 1024 * 1024;

/// The media type of an image a model can view, by its leading bytes.
fn ImageType(Head: &[u8]) -> Option<&'static str> {
    if Head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if Head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if Head.len() >= 12 && &Head[..4] == b"RIFF" && &Head[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

pub(crate) type Outcome<T> = Result<T, DeviceFault>;

pub fn Fault(Code: &str, Message: impl Into<String>) -> DeviceFault {
    DeviceFault {
        Code: Code.into(),
        Message: Message.into(),
        Unknown: None,
    }
}
/// The instructions and skills of a folder; `config` holds the operator's own skills.
pub fn Context(
    Path: &Path,
    Config: &Path,
    Request: Option<&ArmillaryProtocol::ProjectFileRequest>,
) -> io::Result<FolderContext> {
    let mut Project = crate::Project::Project::Open(Path)?;
    Project.LoadSkills(Config);
    let Instructions = match Request {
        Some(Request) => Project.Instructions(&Request.Names, Request.Ancestors == Some(true)),
        None => Project.Instructions(
            &crate::Project::Prompts::DefaultInstructions.map(String::from),
            true,
        ),
    }
    .trim()
    .to_owned();
    let Skills = Project.Library.Definitions();
    Ok(FolderContext {
        // The Host keeps 256 Ki characters.
        Instructions: (!Instructions.is_empty())
            .then(|| Instructions.chars().take(262_144).collect()),
        Skills: (!Skills.is_empty()).then_some(Skills),
    })
}
fn IoFault(Error: impl std::fmt::Display) -> DeviceFault {
    Fault("File.Io", Error.to_string())
}
fn Conflict() -> DeviceFault {
    Fault(
        "File.Conflict",
        "File version changed; inspect it again before proposing a new change",
    )
}
fn Arguments<T: serde::de::DeserializeOwned>(Call: &ToolCall) -> Outcome<T> {
    serde_json::from_value(Call.Arguments.clone())
        .map_err(|Error| Fault("Tool.InvalidArguments", Error.to_string()))
}
fn Place(Path: &str) -> Outcome<PathBuf> {
    crate::Project::Files::ProjectPath(Path)
        .map_err(|_| Fault("Workspace.PathDenied", "Path must stay inside the folder"))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArguments {
    Path: String,
    #[serde(default)]
    Offset: u64,
    #[serde(default = "ReadPage")]
    Limit: u64,
}
fn ReadPage() -> u64 {
    DefaultReadBytes
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct InspectArguments {
    Path: String,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteArguments {
    Path: String,
    ExpectedVersion: Option<String>,
    Content: String,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EditArguments {
    Path: String,
    ExpectedVersion: Option<String>,
    OldText: String,
    NewText: String,
    #[serde(default)]
    ReplaceAll: bool,
}

#[derive(serde::Deserialize)]
struct NotebookArguments {
    Path: String,
    ExpectedVersion: Option<String>,
}

struct Plan {
    Before: Option<String>,
    After: String,
    Preview: FileChangePreview,
}

/// A folder of this device.
pub struct Folder {
    Root: PathBuf,
    Directory: Arc<Dir>,
    History: Option<History::History>,
}
impl Folder {
    pub fn Open(Path: &Path) -> io::Result<Self> {
        let Root = Path.canonicalize()?;
        Ok(Self {
            Directory: Arc::new(Dir::open_ambient_dir(&Root, ambient_authority())?),
            Root,
            History: None,
        })
    }
    /// Keeps what file changes replace under the state directory of the client.
    pub fn Keeping(mut self, State: &Path) -> Self {
        self.History = Some(History::History::Of(State, &self.Root));
        self
    }
    /// The path that names this folder to the Host.
    pub fn Path(&self) -> String {
        Self::Display(&self.Root)
    }
    /// A canonical folder path as the Host and the operator see it.
    pub(crate) fn Display(Root: &Path) -> String {
        let Path = Root.to_string_lossy();
        // Windows canonical paths carry a prefix that programs do not expect.
        match Path.strip_prefix(r"\\?\UNC\") {
            Some(Share) => format!(r"\\{Share}"),
            None => crate::Platform::DisplayPath(&Path).to_owned(),
        }
    }
    fn File(&self, Path: &str) -> Outcome<File> {
        let Path = Place(Path)?;
        let File = self
            .Directory
            .open(&Path)
            .map_err(|Error| Fault("Workspace.PathDenied", Error.to_string()))?;
        if !File.metadata().map_err(IoFault)?.is_file() {
            return Err(Fault(
                "Workspace.PathDenied",
                "Path must name a regular file",
            ));
        }
        Ok(File)
    }
    fn Read(&self, Call: &ToolCall) -> Outcome<Value> {
        let Asked: ReadArguments = Arguments(Call)?;
        let Offset = Asked.Offset;
        let Limit = Asked.Limit.min(ReadBytes);
        let mut File = self.File(&Asked.Path)?;
        if Offset == 0 {
            let mut Head = Vec::new();
            (&mut File)
                .take(12)
                .read_to_end(&mut Head)
                .map_err(IoFault)?;
            if let Some(MediaType) = ImageType(&Head) {
                return Self::Image(&Asked.Path, File, MediaType);
            }
        }
        File.seek(SeekFrom::Start(Offset)).map_err(IoFault)?;
        let mut Bytes = Vec::new();
        File.take(Limit + 1)
            .read_to_end(&mut Bytes)
            .map_err(IoFault)?;
        let Truncated = Bytes.len() as u64 > Limit;
        Bytes.truncate(Limit as usize);
        // A page that ends inside a character ends before it.
        if let Err(Error) = std::str::from_utf8(&Bytes)
            && Error.error_len().is_none()
            && Truncated
        {
            Bytes.truncate(Error.valid_up_to());
        }
        let Text = String::from_utf8(Bytes).map_err(|_| {
            Fault(
                "Tool.NotText",
                "Read requires UTF-8 text; adjust offset to a character boundary",
            )
        })?;
        Ok(json!({"Path":Asked.Path,"Offset":Offset,"Text":Text,"Truncated":Truncated}))
    }
    /// An image file whole, for the Host to pass to a model that views images.
    fn Image(Path: &str, mut File: File, MediaType: &str) -> Outcome<Value> {
        use base64::Engine;
        File.seek(SeekFrom::Start(0)).map_err(IoFault)?;
        let mut Bytes = Vec::new();
        File.take(ImageBytes + 1)
            .read_to_end(&mut Bytes)
            .map_err(IoFault)?;
        if Bytes.len() as u64 > ImageBytes {
            return Err(Fault("File.Limit", "Image exceeds 5 MiB"));
        }
        Ok(json!({
            "Path": Path,
            "MediaType": MediaType,
            "Size": Bytes.len().to_string(),
            "Image": base64::engine::general_purpose::STANDARD.encode(&Bytes),
        }))
    }
    /// The text of a file to change, or nothing when there is none.
    fn Text(&self, Path: &str) -> Outcome<Option<String>> {
        let Inside = Place(Path)?;
        match self.Directory.symlink_metadata(&Inside) {
            Err(Error) if Error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(Error) => return Err(Fault("Workspace.PathDenied", Error.to_string())),
            Ok(Metadata) if !Metadata.is_file() => {
                return Err(Fault(
                    "File.Unsupported",
                    "File tools require a regular file",
                ));
            }
            Ok(_) => {}
        }
        let mut Bytes = Vec::new();
        self.File(Path)?
            .take(FileBytes as u64 + 1)
            .read_to_end(&mut Bytes)
            .map_err(IoFault)?;
        if Bytes.len() > FileBytes {
            return Err(Fault("File.Limit", "File content exceeds 128 KiB"));
        }
        let Text = String::from_utf8(Bytes)
            .map_err(|_| Fault("File.NotText", "File is not UTF-8 text"))?;
        CheckText(&Text)?;
        Ok(Some(Text))
    }
    fn Inspect(&self, Call: &ToolCall) -> Outcome<Value> {
        let Asked: InspectArguments = Arguments(Call)?;
        let Text = self.Text(&Asked.Path)?;
        let Version = Version(Text.as_deref());
        // A missing file has neither contents nor digest. An existing empty
        // file has the SHA-256 of the empty byte sequence.
        let Exists = Text.is_some();
        let (Text, Sha256) = match Text {
            Some(Text) => {
                let Sha256 = Digest(Text.as_bytes());
                (Text, Sha256)
            }
            None => (String::new(), String::new()),
        };
        Ok(
            json!({"Path":Asked.Path,"Exists":Exists,"Size":Text.len().to_string(),"Text":Text,"Version":Version,"Sha256":Sha256}),
        )
    }
    fn Plan(&self, Call: &ToolCall) -> Outcome<Plan> {
        let (Path, Before, After, Operation) = if Call.Name == "Write" {
            let Asked: WriteArguments = Arguments(Call)?;
            let Before = self.Text(&Asked.Path)?;
            if Stale(Before.as_deref(), Asked.ExpectedVersion.as_deref()) {
                return Err(Conflict());
            }
            let Operation = if Before.is_some() {
                "Replace"
            } else {
                "Create"
            };
            (Asked.Path, Before, Asked.Content, Operation)
        } else if Call.Name == "NotebookEdit" {
            let Asked: NotebookArguments = Arguments(Call)?;
            let Before = self.Text(&Asked.Path)?.ok_or_else(Conflict)?;
            if Stale(Some(&Before), Asked.ExpectedVersion.as_deref()) {
                return Err(Conflict());
            }
            let After =
                crate::Project::Notebook::Edit(Path::new(&Asked.Path), &Before, &Call.Arguments)
                    .map_err(|Error| Fault("File.Notebook", Error.to_string()))?;
            (Asked.Path, Some(Before), After, "Edit")
        } else {
            let Asked: EditArguments = Arguments(Call)?;
            let Before = self.Text(&Asked.Path)?.ok_or_else(Conflict)?;
            if Stale(Some(&Before), Asked.ExpectedVersion.as_deref()) {
                return Err(Conflict());
            }
            let Count = match Asked.OldText.as_str() {
                "" => 0,
                Old => Before.matches(Old).count(),
            };
            if Count == 0 || (Count > 1 && !Asked.ReplaceAll) {
                return Err(Fault(
                    "File.Match",
                    format!(
                        "Edit requires exactly one match unless ReplaceAll is true; found {Count}"
                    ),
                ));
            }
            let After = Before.replace(&Asked.OldText, &Asked.NewText);
            (Asked.Path, Some(Before), After, "Edit")
        };
        if After.len() > FileBytes {
            return Err(Fault("File.Limit", "File content exceeds 128 KiB"));
        }
        CheckText(&After)?;
        let Old = Before.as_ref().map_or("", String::as_str);
        Ok(Plan {
            Preview: FileChangePreview {
                Diff: UnifiedDiff(&Path, Old, &After, Before.is_some()),
                Path,
                Operation: Operation.into(),
                BeforeVersion: Version(Before.as_deref()),
                BeforeSha256: Before
                    .as_deref()
                    .map_or_else(Default::default, |Text| Digest(Text.as_bytes())),
                AfterSha256: Digest(After.as_bytes()),
                BeforeSize: Old.len().to_string(),
                AfterSize: After.len().to_string(),
            },
            Before,
            After,
        })
    }
    /// The preview of a file change.
    pub fn Prepare(&self, Call: &ToolCall) -> Outcome<ToolPreview> {
        match Call.Name.as_str() {
            "Write" | "Edit" | "NotebookEdit" => {
                self.Plan(Call).map(|Plan| BuildFilePreview(Plan.Preview))
            }
            "ApplyPatch" => self.PatchPlan(Call).map(|(_, Preview)| Preview),
            _ => Err(Fault("Tool.Unknown", "This tool has no preview")),
        }
    }
    fn Change(&self, Call: &ToolCall, Preview: &ToolPreview) -> Outcome<ToolResult> {
        let Plan = self.Plan(Call)?;
        if &BuildFilePreview(Plan.Preview.clone()) != Preview {
            return Err(Conflict());
        }
        let Path = Place(&Plan.Preview.Path)?;
        let Outcome = if Plan.Before.as_ref() == Some(&Plan.After) {
            "Unchanged"
        } else {
            let Kept = self
                .History
                .as_ref()
                .map(|History| {
                    History.Keep(
                        &Call.Id,
                        &Plan.Preview.Path,
                        Plan.Before.as_deref(),
                        Some(&Plan.After),
                    )
                })
                .transpose()
                .map_err(IoFault)?;
            if let Err(Error) = self.Store(&Path, Plan.Before.is_some(), &Plan.After) {
                if let Some(Kept) = Kept {
                    // The change was not made; its own error is the one to report.
                    if std::fs::remove_file(Kept).is_err() {
                        crate::Diagnostic(format_args!("Workspace rollback cleanup failed"));
                    }
                }
                return Err(Error);
            }
            "Applied"
        };
        let Change = Plan.Preview;
        let mut Result = Answer(
            Call,
            json!({"Path":Change.Path,"Version":Change.AfterSha256,"Sha256":Change.AfterSha256,"Size":Change.AfterSize,"Outcome":Outcome}),
        );
        Result.Receipt = Some(
            FileChangeReceipt {
                Preview: Preview.clone(),
                AfterVersion: Change.AfterSha256,
                Outcome: Outcome.into(),
            }
            .into(),
        );
        Ok(Result)
    }
    /// The files a patch changes and its preview, as the folder is now.
    fn PatchPlan(
        &self,
        Call: &ToolCall,
    ) -> Outcome<(Vec<ArmillaryKernel::Patch::PlannedFile>, ToolPreview)> {
        let Input = Call.Arguments["Input"]
            .as_str()
            .ok_or_else(|| Fault("Tool.InvalidArguments", "ApplyPatch requires Input"))?;
        let mut Failed = None;
        let Planned = ArmillaryKernel::Patch::Plan(Input, |Path| {
            self.Text(Path).map_err(|Error| {
                let Kernel = ArmillaryKernel::Fault::New(&Error.Code, Error.Message.clone());
                Failed = Some(Error);
                Kernel
            })
        });
        match (Planned, Failed) {
            (Ok(Planned), _) => {
                for File in &Planned.0 {
                    if let Some(After) = &File.After {
                        if After.len() > FileBytes {
                            return Err(Fault("File.Limit", "File content exceeds 128 KiB"));
                        }
                        CheckText(After)?;
                    }
                }
                Ok(Planned)
            }
            (Err(_), Some(Error)) => Err(Error),
            (Err(Error), None) => Err(Fault(&Error.Code, Error.Message)),
        }
    }
    /// Applies an approved patch: every file, or none when one fails.
    fn Patch(&self, Call: &ToolCall, Preview: &ToolPreview) -> Outcome<ToolResult> {
        let (Files, Planned) = self.PatchPlan(Call)?;
        if &Planned != Preview {
            return Err(Conflict());
        }
        let mut Done: Vec<&ArmillaryKernel::Patch::PlannedFile> = Vec::new();
        let mut Failure = None;
        for File in &Files {
            if let Err(Error) = self.PatchFile(Call, File) {
                Failure = Some(Error);
                break;
            }
            Done.push(File);
        }
        if let Some(Error) = Failure {
            // What was written is taken back, newest first.
            for File in Done.into_iter().rev() {
                let Back = ArmillaryKernel::Patch::PlannedFile {
                    Path: File.Path.clone(),
                    Before: File.After.clone(),
                    After: File.Before.clone(),
                };
                if self.PatchFile(Call, &Back).is_err() {
                    crate::Diagnostic(format_args!("Patch rollback failed"));
                }
            }
            return Err(Error);
        }
        let Outcomes: Vec<ArmillaryProtocol::PatchFileOutcome> = Files
            .iter()
            .map(|File| ArmillaryProtocol::PatchFileOutcome {
                Path: File.Path.clone(),
                Outcome: match (&File.Before, &File.After) {
                    (None, _) => "Created",
                    (_, None) => "Deleted",
                    _ => "Edited",
                }
                .into(),
                AfterVersion: File.After.as_deref().map(|Text| Digest(Text.as_bytes())),
            })
            .collect();
        let mut Result = Answer(Call, json!({ "Files": Outcomes }));
        Result.Receipt = Some(ArmillaryProtocol::EffectReceipt::Patch(
            ArmillaryProtocol::PatchEffectReceipt {
                Kind: "Patch".into(),
                Patch: ArmillaryProtocol::PatchReceipt {
                    Preview: Preview.clone(),
                    Files: Outcomes,
                },
            },
        ));
        Ok(Result)
    }
    fn PatchFile(
        &self,
        Call: &ToolCall,
        File: &ArmillaryKernel::Patch::PlannedFile,
    ) -> Outcome<()> {
        let Path = Place(&File.Path)?;
        if let Some(History) = &self.History {
            History
                .Keep(
                    &Call.Id,
                    &File.Path,
                    File.Before.as_deref(),
                    File.After.as_deref(),
                )
                .map_err(IoFault)?;
        }
        match &File.After {
            Some(After) => {
                if let Some(Parent) = Path
                    .parent()
                    .filter(|Parent| !Parent.as_os_str().is_empty())
                {
                    self.Directory.create_dir_all(Parent).map_err(IoFault)?;
                }
                self.Store(&Path, File.Before.is_some(), After)
            }
            None => self.Directory.remove_file(&Path).map_err(IoFault),
        }
    }
    /// Writes a file whole: a new one only where there is none.
    fn Store(&self, Path: &Path, Exists: bool, Text: &str) -> Outcome<()> {
        let Name = Path.file_name().ok_or_else(Conflict)?;
        let Parent = match Path.parent() {
            Some(Parent) if !Parent.as_os_str().is_empty() => Parent,
            _ => Path::new("."),
        };
        if !Exists {
            self.Directory.create_dir_all(Parent).map_err(IoFault)?;
        }
        let Directory = self.Directory.open_dir(Parent).map_err(IoFault)?;
        let Stage = format!(".armillary-{}.tmp", uuid::Uuid::new_v4());
        let Target = if Exists {
            Path::new(&Stage)
        } else {
            Path::new(Name)
        };
        let mut Options = OpenOptions::new();
        Options.write(true).create_new(true);
        let mut File = Directory.open_with(Target, &Options).map_err(|Error| {
            if !Exists && Error.kind() == io::ErrorKind::AlreadyExists {
                Conflict()
            } else {
                IoFault(Error)
            }
        })?;
        let Written = (|| {
            if Exists {
                File.set_permissions(Directory.metadata(Name)?.permissions())?;
            }
            File.write_all(Text.as_bytes())?;
            File.sync_all()?;
            drop(File);
            if Exists {
                Directory.rename(&Stage, &Directory, Name)?;
            }
            Ok::<_, io::Error>(())
        })();
        Written.map_err(|Error| {
            // What could not be completed is taken away; the first error is the one to report.
            if Directory.remove_file(Target).is_err() {
                crate::Diagnostic(format_args!("Workspace rollback cleanup failed"));
            }
            IoFault(Error)
        })
    }
    /// Runs a call. `cancelled` completes when the call is no longer wanted.
    pub async fn Invoke(
        self: Arc<Self>,
        Call: ToolCall,
        Preview: Option<ToolPreview>,
        Cancelled: impl Future<Output = ()> + Send,
    ) -> DeviceReply {
        let Outcome = match (Call.Name.as_str(), Preview) {
            ("Exec", Some(Preview)) => Command::Run(&self.Root, &Call, &Preview, Cancelled).await,
            ("Process", None) => Processes::Call(&Call).await,
            (Name @ ("Read" | "InspectFile" | "Glob" | "Grep"), None) => {
                let Name = Name.to_owned();
                self.Blocking(move |Folder| {
                    let Content = match Name.as_str() {
                        "Read" => Folder.Read(&Call)?,
                        "InspectFile" => Folder.Inspect(&Call)?,
                        _ => Search::Search(&Folder.Directory, &Call)?,
                    };
                    Ok(Answer(&Call, Content))
                })
                .await
            }
            ("Write" | "Edit" | "NotebookEdit", Some(Preview)) => {
                self.Blocking(move |Folder| Folder.Change(&Call, &Preview))
                    .await
            }
            ("ApplyPatch", Some(Preview)) => {
                self.Blocking(move |Folder| Folder.Patch(&Call, &Preview))
                    .await
            }
            ("WebBrowser", None) => {
                Desk(&Call, crate::Project::Desktop::Read(&Call.Arguments).await)
            }
            ("PushNotification", None) => {
                Desk(&Call, crate::Project::Desktop::Told(&Call.Arguments).await)
            }
            ("Exec" | "Write" | "Edit" | "NotebookEdit" | "ApplyPatch", None) => Err(Fault(
                "Tool.PreviewRequired",
                "A change requires its approved preview",
            )),
            (Name, _) => Err(Fault("Tool.Unknown", format!("Unknown tool: {Name}"))),
        };
        Reply(Outcome)
    }
    async fn Blocking(
        self: Arc<Self>,
        Work: impl FnOnce(&Self) -> Outcome<ToolResult> + Send + 'static,
    ) -> Outcome<ToolResult> {
        tokio::task::spawn_blocking(move || Work(&self))
            .await
            .map_err(|Error| Fault("Tool.Join", Error.to_string()))?
    }
}

fn Desk(Call: &ToolCall, Outcome: io::Result<Value>) -> Outcome<ToolResult> {
    Outcome
        .map(|Content| Answer(Call, Content))
        .map_err(|Error| Fault("Tool.Failed", Error.to_string()))
}
pub fn Reply(Outcome: Outcome<ToolResult>) -> DeviceReply {
    let (Result, Fault) = match Outcome {
        Ok(Result) => (Some(Result), None),
        Err(Fault) => (None, Some(Fault)),
    };
    DeviceReply {
        Context: None,
        Preview: None,
        Result,
        Fault,
        Running: None,
        Transfer: None,
        Shell: None,
        Shells: None,
    }
}
pub fn Answer(Call: &ToolCall, Content: Value) -> ToolResult {
    ToolResult {
        Skill: None,
        CallId: Call.Id.clone(),
        Name: Call.Name.clone(),
        Content,
        IsError: false,
        Artifacts: vec![],
        Receipt: None,
    }
}
/// Whether a change was asked against another version than the file has.
/// Without an expected version the approved preview pins the file.
fn Stale(Text: Option<&str>, Expected: Option<&str>) -> bool {
    Expected.is_some_and(|Expected| Expected != Version(Text))
}
fn Version(Text: Option<&str>) -> String {
    Text.map_or_else(|| "Missing".into(), |Text| Digest(Text.as_bytes()))
}
fn CheckText(Text: &str) -> Outcome<()> {
    if Text
        .chars()
        .any(|Character| Character.is_control() && !['\n', '\r', '\t'].contains(&Character))
    {
        return Err(Fault(
            "File.NotText",
            "File tools accept UTF-8 text without binary control characters",
        ));
    }
    Ok(())
}
fn UnifiedDiff(Path: &str, Before: &str, After: &str, Existed: bool) -> String {
    if Existed && Before == After {
        return String::new();
    }
    let Old: Vec<_> = Before.split_inclusive('\n').collect();
    let New: Vec<_> = After.split_inclusive('\n').collect();
    let Prefix = Old
        .iter()
        .zip(&New)
        .take_while(|(OldLine, NewLine)| OldLine == NewLine)
        .count();
    let Suffix = Old[Prefix..]
        .iter()
        .rev()
        .zip(New[Prefix..].iter().rev())
        .take_while(|(OldLine, NewLine)| OldLine == NewLine)
        .count();
    let Start = Prefix.saturating_sub(3);
    let OldEnd = (Old.len() - Suffix + 3).min(Old.len());
    let NewEnd = (New.len() - Suffix + 3).min(New.len());
    let OldCount = OldEnd - Start;
    let NewCount = NewEnd - Start;
    let mut Out = format!(
        "--- {}\n+++ b/{Path}\n@@ -{},{} +{},{} @@\n",
        if Existed {
            format!("a/{Path}")
        } else {
            "/dev/null".into()
        },
        if OldCount == 0 { Start } else { Start + 1 },
        OldCount,
        if NewCount == 0 { Start } else { Start + 1 },
        NewCount
    );
    let mut Line = |Prefix: char, Text: &str| {
        Out.push(Prefix);
        Out.push_str(Text);
        if !Text.ends_with('\n') {
            Out.push_str("\n\\ No newline at end of file\n");
        }
    };
    for Text in &Old[Start..Prefix] {
        Line(' ', Text);
    }
    for Text in &Old[Prefix..Old.len() - Suffix] {
        Line('-', Text);
    }
    for Text in &New[Prefix..New.len() - Suffix] {
        Line('+', Text);
    }
    for Text in &Old[Old.len() - Suffix..OldEnd] {
        Line(' ', Text);
    }
    Out
}
