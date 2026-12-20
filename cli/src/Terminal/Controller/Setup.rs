//! The commands that set up the interface.
use super::*;
use crate::Present::{self, Detail, Text};
use crate::Registry::Languages;
use crate::Terminal::{
    Keys,
    Preferences::{ColorModes, Colors, Preferences, StatusLine, TitleItems},
    Vim::Vim,
};
use ArmillaryClientOrchestration::Slash::Same;

impl App {
    /// Keeps changed preferences and takes them over.
    fn Prefer(&mut self, Preferences: Preferences) -> Result<()> {
        Preferences.Save(&self.Directory)?;
        self.Preferences = Preferences;
        Ok(())
    }
    /// `/vim [on|off]`
    pub(super) fn VimCommand(&mut self, Words: &[&str]) -> Result<()> {
        let Vim = match Words {
            [] => !self.Preferences.Vim,
            ["On"] => true,
            ["Off"] => false,
            _ => return Err(Failure::New("Terminal.Command", "Usage: /vim [on|off]")),
        };
        self.Prefer(Preferences {
            Vim,
            ..self.Preferences.clone()
        })?;
        self.Vim = Vim.then(Vim::default);
        self.Notice = self.Locale.T(if Vim { M::TuiVimOn } else { M::TuiVimOff });
        Ok(())
    }
    /// `/color NAME`
    pub(super) fn ColorCommand(&mut self, Words: &[&str]) -> Result<()> {
        let [Name] = Words else {
            self.Notice = Colors.join("  ");
            return Ok(());
        };
        if !Colors.contains(Name) {
            return Err(Failure::New("Terminal.Color", Colors.join(", ")));
        }
        self.Prefer(Preferences {
            InputColor: (*Name != Colors[0]).then(|| (*Name).to_owned()),
            ..self.Preferences.clone()
        })
    }
    /// `/language [NAME]`
    pub(super) fn LanguageCommand(&mut self, Words: &[&str]) -> Result<()> {
        let Of = |Name: &str| Languages.iter().position(|Language| *Language == Name);
        match Words {
            [] => {
                self.Dialog = Dialog::Language(match Of(self.Locale.Language) {
                    Some(Explicit) => Explicit,
                    // Start at the first option when no selection exists.
                    None => Default::default(),
                })
            }
            [Name] | ["Set", Name] => {
                let Index = Of(Name)
                    .ok_or_else(|| Failure::New("Terminal.Command", Languages.join(", ")))?;
                self.ChooseLanguage(Index);
            }
            _ => return Err(Failure::New("Terminal.Command", Languages.join(", "))),
        }
        Ok(())
    }
    pub(super) fn ChooseLanguage(&mut self, Index: usize) {
        self.Locale = Locale::New(Languages[Index]);
        self.Invalidate();
        self.Notice = self.Locale.T(M::LanguageSaved);
    }
    /// `/location [LATITUDE LONGITUDE]`
    pub(super) fn LocationCommand(&mut self, Words: &[&str]) -> Result<()> {
        let Words = Words.strip_prefix(&["Set"]).unwrap_or(Words);
        if Words.is_empty() {
            self.Notice = self.Locale.T(M::LocationCurrent {
                Latitude: &self.Location.Latitude.to_string(),
                Longitude: &self.Location.Longitude.to_string(),
            });
            return Ok(());
        }
        let Degrees = |Word: &str| Word.trim_end_matches([',', '，']).parse().ok();
        let Location = match Words {
            [Latitude, Longitude] => Degrees(Latitude)
                .zip(Degrees(Longitude))
                .map(|(Latitude, Longitude)| crate::Sky::Location {
                    Latitude,
                    Longitude,
                })
                .filter(crate::Sky::Location::OnEarth),
            _ => None,
        }
        .ok_or_else(|| Failure::New("Argument.Location", self.Locale.T(M::LocationInvalid)))?;
        ArmillaryClientCore::ClientSettings::UpdateSettings(&mut Default::default(), |Fresh| {
            Fresh.Location = Some(Location)
        })?;
        self.Location = Location;
        self.Sky = Default::default();
        self.Notice = self.Locale.T(M::LocationSaved);
        Ok(())
    }
    /// `/color-mode [NAME]`
    pub(super) fn ColorModeCommand(&mut self, Words: &[&str]) -> Result<()> {
        let Names = || ColorModes.map(|Mode| Mode.0).join(", ");
        match Words {
            [] => {
                let Index = ColorModes
                    .iter()
                    .position(|Mode| Mode.1 == self.Preferences.ColorMode);
                self.Dialog = Dialog::ColorMode(match Index {
                    Some(Explicit) => Explicit,
                    // Start at the first option when no selection exists.
                    None => Default::default(),
                });
            }
            [Name] => {
                let Index = ColorModes
                    .iter()
                    .position(|Mode| Mode.0 == *Name)
                    .ok_or_else(|| Failure::New("Terminal.Command", Names()))?;
                self.ChooseColorMode(Index)?;
            }
            _ => return Err(Failure::New("Terminal.Command", Names())),
        }
        Ok(())
    }
    pub(super) fn ChooseColorMode(&mut self, Index: usize) -> Result<()> {
        self.Prefer(Preferences {
            ColorMode: ColorModes[Index].1,
            ..self.Preferences.clone()
        })?;
        self.Depth = self.Preferences.Depth();
        Ok(())
    }
    /// `/statusline COMMAND` or `/statusline off`
    pub(super) fn StatusLineCommand(&mut self, Command: &str) -> Result<()> {
        if Command.is_empty() {
            self.Notice = match &self.Preferences.StatusLine {
                Some(Command) => Command.clone(),
                None => self.Locale.T(M::TuiStatusLineNone),
            };
            return Ok(());
        }
        self.Prefer(Preferences {
            StatusLine: (Command != "Off").then(|| Command.to_owned()),
            ..self.Preferences.clone()
        })?;
        self.StatusLine = StatusLine::default();
        Ok(())
    }
    /// `/title ITEM...` or `/title off`; without items, the choices.
    pub(super) fn TitleCommand(&mut self, Rest: &str) -> Result<()> {
        let Words: Vec<_> = Rest.split_whitespace().collect();
        if Words.is_empty() {
            let Presets: [&[&str]; 6] = [
                &["Session"],
                &["Session", "State"],
                &["Folder", "Session"],
                &["Folder", "State"],
                &["Session", "Folder", "State"],
                &[],
            ];
            let Rows = Presets
                .iter()
                .map(|Items| {
                    let Chosen = self
                        .Preferences
                        .Title
                        .iter()
                        .map(String::as_str)
                        .eq(Items.iter().copied());
                    let Label = if Items.is_empty() {
                        self.Locale.T(M::TitleOff)
                    } else {
                        self.TitleLabel(Items)
                    };
                    let Mark = if Chosen { " ✓" } else { "" };
                    let Command = if Items.is_empty() {
                        "/title Off".to_owned()
                    } else {
                        format!("/title {}", Items.join(" "))
                    };
                    (format!("{Label}{Mark}"), Command)
                })
                .collect();
            self.Dialog = Dialog::Picker(Box::new(Picker {
                Title: self.Locale.T(M::TitleCommand),
                Rows,
                Index: 0,
            }));
            self.DialogScroll = 0;
            return Ok(());
        }
        let Usage = || {
            Failure::New(
                "Terminal.Command",
                format!("Usage: /title [off | {}...]", TitleItems.join(" | ")),
            )
        };
        let Items = if matches!(Words.as_slice(), [Word] if Same(Word, "Off")) {
            Vec::new()
        } else {
            let mut Items = Vec::new();
            for Word in &Words {
                let Item = TitleItems
                    .iter()
                    .find(|Item| Same(Item, Word))
                    .ok_or_else(Usage)?;
                if !Items.iter().any(|Known: &String| Known == Item) {
                    Items.push((*Item).to_owned());
                }
            }
            Items
        };
        self.Notice = if Items.is_empty() {
            self.Locale.T(M::TitleOff)
        } else {
            self.TitleLabel(&Items.iter().map(String::as_str).collect::<Vec<_>>())
        };
        self.Prefer(Preferences {
            Title: Items,
            ..self.Preferences.clone()
        })
    }
    /// The names of title items, as the choices of `/title` show them.
    fn TitleLabel(&self, Items: &[&str]) -> String {
        Items
            .iter()
            .map(|Item| {
                self.Locale.T(match *Item {
                    "Session" => M::TitleSession,
                    "Folder" => M::TitleFolder,
                    "State" => M::TitleState,
                    _ => M::TitleHost,
                })
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
    /// The terminal window title the preferences ask for, when they ask for one.
    pub(super) fn WindowTitle(&self) -> Option<String> {
        if self.Preferences.Title.is_empty() {
            return None;
        }
        let Snapshot = self.Snapshot();
        let Parts: Vec<String> = self
            .Preferences
            .Title
            .iter()
            .filter_map(|Item| match Item.as_str() {
                "Session" => {
                    let Session = self.Session.as_deref()?;
                    Some(
                        self.Titles
                            .get(Session)
                            .cloned()
                            .or_else(|| {
                                Snapshot
                                    .and_then(|Snapshot| Snapshot["Session"]["Name"].as_str())
                                    .map(str::to_owned)
                            })
                            .unwrap_or_else(|| crate::Present::ShortId(Session).to_owned()),
                    )
                }
                "Folder" => match &self.Folder {
                    Some(Folder) => {
                        Some(std::path::Path::new(&Folder.Path).file_name().map_or_else(
                            || Folder.Path.clone(),
                            |Name| Name.to_string_lossy().into_owned(),
                        ))
                    }
                    None => Snapshot
                        .and_then(|Snapshot| Snapshot["Session"]["WorkspaceId"].as_str())
                        .map(str::to_owned),
                },
                "State" => {
                    self.Session.as_ref()?;
                    Some(
                        match self.ActiveRun().and_then(|Run| Run["State"].as_str()) {
                            Some(State) => self.Locale.State(State),
                            None => self.Locale.T(M::TuiIdle),
                        },
                    )
                }
                _ => Some(self.Host.clone()),
            })
            .map(|Part| Part.chars().filter(|Letter| !Letter.is_control()).collect())
            .collect();
        Some(if Parts.is_empty() {
            "Armillary".to_owned()
        } else {
            Parts.join(" · ")
        })
    }
    /// `/keybindings`: the key map file, written with the present keys when there is none.
    pub(super) fn KeysCommand(&mut self) -> Result<()> {
        let Path = crate::Terminal::KeysPath(&self.Directory);
        if !Path.is_file() {
            let Parent = Path.parent().expect("The key map is in a directory");
            std::fs::create_dir_all(Parent).map_err(IoError)?;
            crate::Durable::ReplaceFile(&Path, Keys::DefaultBindings.as_bytes())
                .map_err(IoError)?;
        }
        self.Notice = self.Locale.T(M::TuiKeysFile {
            Path: &Path.display().to_string(),
        });
        Ok(())
    }
    /// The folder of this device that the Session shown works in.
    pub(super) fn WorkingFolder(&self) -> Option<String> {
        let Folder = self.Folder.as_ref()?;
        let Here = match self.Snapshot() {
            Some(Snapshot) => Snapshot["Session"]["WorkspaceId"] == Folder.Id.as_str(),
            None => self.Session.is_none(),
        };
        Here.then(|| Folder.Path.clone())
    }
    /// Runs a command that works on the folder.
    pub(super) fn DeskCommand(&mut self, Folder: String, Line: String) {
        let Turns = crate::App::Desk::Turns(self.Snapshot());
        let Host = self.Host.clone();
        self.Jobs.spawn(async move {
            let Found = crate::App::Desk::Run(&Host, &Folder, &Line, &Turns).await;
            let Result = Found.and_then(|Found| {
                Found.ok_or_else(|| {
                    Failure::New(
                        "Skill.NotFound",
                        "Skill is not available for user invocation in this Session",
                    )
                })
            });
            Reply {
                Request: Request::Desk(Line),
                Result,
            }
        });
    }
    pub(super) fn DeskReply(&mut self, Line: &str, Found: &Value) -> Result<()> {
        if let Some(Message) = Found["Message"].as_str() {
            self.Editor.Replace(Message.to_owned());
            return self.Submit(false);
        }
        self.ConsumeCommand(Line)?;
        let Text = crate::App::Desk::Page(&self.Locale, &Found["Shown"]);
        self.OpenPage(Line.to_owned(), Text, None);
        Ok(())
    }
    pub(super) fn OpenPage(&mut self, Title: String, Text: Text, Told: Option<u64>) {
        self.Page = Some(Page { Title, Text, Told });
        self.Dialog = Dialog::Page;
        self.DialogScroll = 0;
    }
    /// Asks for the statistics of the last 30 days, or of a year.
    pub(super) fn RequestStatistics(&mut self, Year: Option<i32>) -> Result<()> {
        let Now = crate::UsageStatistics::Now();
        let (From, Until) = match Year {
            Some(Year) => crate::UsageStatistics::Year(Year, Now)?,
            None => (
                Now.saturating_sub(30 * crate::UsageStatistics::DayMilliseconds),
                Now,
            ),
        };
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            let Result = crate::UsageStatistics::Gather(&Client, From, Until)
                .await
                .map(|Found| json!(Found));
            Reply {
                Request: Request::Statistics(Year),
                Result,
            }
        });
        Ok(())
    }
    pub(super) fn StatisticsReply(&mut self, Year: Option<i32>, Value: Value) -> Result<()> {
        let Found: crate::UsageStatistics::Statistics = crate::Wire::Decode(&Value)?;
        match Year {
            Some(Year) => {
                let Told = Found.Review(&self.Locale, Year);
                self.OpenPage(self.Locale.T(M::ReviewCommand), Told, Some(self.Tick));
            }
            None => {
                let Text = Found.Text(&self.Locale);
                self.OpenPage(self.Locale.T(M::StatisticsCommand), Text, None);
            }
        }
        Ok(())
    }
    pub(super) fn ReleaseNotesCommand(&mut self) {
        let mut Text = Text::default();
        crate::Terminal::RenderMarkdown(&mut Text, crate::App::ReleaseNotes);
        self.OpenPage(self.Locale.T(M::ReleaseNotes), Text, None);
    }
    /// `/status`: this client, its Host and the selected Session.
    pub(super) fn StatusCommand(&mut self) {
        let mut Detail = Detail::default();
        Detail
            .Text(self.Locale.T(M::ClientVersion), env!("CARGO_PKG_VERSION"))
            .Text(self.Locale.T(M::Server), &self.Host);
        if let Some(Snapshot) = self.Snapshot() {
            let Session = &Snapshot["Session"];
            let State = match self.ActiveRun().and_then(|Run| Run["State"].as_str()) {
                Some(State) => Present::State(&self.Locale, State),
                None => vec![Present::Plain(self.Locale.T(M::TuiIdle))],
            };
            Detail
                .Text(
                    self.Locale.T(M::StatusSession),
                    crate::Wire::OptionalText(Session, "Id"),
                )
                .Push(self.Locale.T(M::StatusRun), State)
                .Text(
                    self.Locale.T(M::Recipe),
                    crate::Wire::OptionalText(&Session["Recipe"], "Id"),
                )
                .Text(
                    self.Locale.T(M::Workspace),
                    match crate::Views::Place(Session) {
                        Ok(Label) => Label,
                        Err(Error) => return self.Report(Error),
                    },
                );
            if let Some(Model) = Snapshot["ConfigSnapshot"]["Binding"]["Id"].as_str() {
                Detail.Text(self.Locale.T(M::StatisticsModel), Model);
            }
        }
        let mut Text = Text::default();
        Text.Rows(Detail.Rows());
        self.OpenPage(self.Locale.T(M::StatusCommand), Text, None);
    }
    pub(super) fn RefreshStatusLine(&mut self) {
        let Some(Command) = self.Preferences.StatusLine.clone() else {
            return;
        };
        let Session = self.Session.clone();
        let Workspace = self.Snapshot().map(|Value| Value["Session"].clone());
        let State = self.ActiveRun().map(|Run| Run["State"].clone());
        let Host = self.Host.clone();
        self.StatusLine.Refresh(&Command, || {
            json!({"Version":env!("CARGO_PKG_VERSION"),"Host":Host,"SessionId":Session,
                "Session":Workspace,"RunState":State})
        });
    }
}
