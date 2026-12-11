#[path = "Support/TestExecutable.rs"]
mod TestExecutable;
use ArmillaryCli::Terminal::{
    Editor::{Editor, MaxInput, Position, Rows, Visible},
    Keys::{Action, Keys},
    Store::{Draft, DraftStore},
    View::Document,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
#[test]
fn GraphemesAreAtomicAndOriginalNormalizationIsPreserved() {
    let Text = "中e\u{301}👨‍👩‍👧‍👦";
    let mut Editor = Editor::New(Text.into());
    Editor.Backspace();
    assert_eq!(Editor.Buffer.Text, "中e\u{301}");
    Editor.Left();
    assert_eq!(Editor.Buffer.Cursor, 3);
    Editor.Delete();
    assert_eq!(Editor.Buffer.Text, "中");
    Editor.Undo();
    assert_eq!(Editor.Buffer.Text, "中e\u{301}");
    Editor.Undo();
    assert_eq!(Editor.Buffer.Text, Text);
    Editor.Redo();
    assert_eq!(Editor.Buffer.Text, "中e\u{301}");
    Editor.Home();
    Editor.Insert("A\n中文\n");
    assert!(Editor.Buffer.Text.starts_with("A\n中文\n"));
    Editor.Undo();
    assert_eq!(Editor.Buffer.Text, "中e\u{301}");
    assert_eq!(Visible("\x1b[31m\tX"), "�[31m X");
}
#[test]
fn VisualRowsHandleWideCharactersAndResizeWithoutMutatingInput() {
    let mut Editor = Editor::New("中文abc\nē★".into());
    let Before = Editor.Buffer.Text.clone();
    for Width in [1, 2, 4, 80] {
        let RowRanges = Rows(&Before, Width);
        let (Row, Col) = Position(&Before, &RowRanges, Editor.Buffer.Cursor);
        assert!(Row < RowRanges.len());
        assert!(Col <= Width.max(2));
    }
    Editor.Home();
    Editor.Vertical(false, 80);
    assert_eq!(Editor.Buffer.Cursor, 0);
    Editor.Vertical(true, 80);
    assert_eq!(Editor.Buffer.Cursor, "中文abc\n".len());
    assert_eq!(Editor.Buffer.Text, Before);
    assert!(!Editor.Insert(&"X".repeat(MaxInput)));
    assert_eq!(Editor.Buffer.Text, Before);
}
#[test]
fn PrivateDraftsAreExclusiveScopedAndCorruptionIsNotOverwritten() {
    let Temporary = tempfile::tempdir().unwrap();
    let (Store, _) = DraftStore::Open(Temporary.path(), "remote:host", "s").unwrap();
    let Draft = Draft {
        Text: "未发送 ē".into(),
        Transfer: None,
        History: vec!["Old".into()],
        RestoredInputs: vec![],
        InputWithdrawals: vec![],
    };
    Store.Save(&Draft).unwrap();
    assert!(DraftStore::Open(Temporary.path(), "remote:host", "s").is_err());
    assert!(DraftStore::Open(Temporary.path(), "local:host", "s").is_ok());
    drop(Store);
    let (Store, Restored) = DraftStore::Open(Temporary.path(), "remote:host", "s").unwrap();
    assert_eq!(Restored.Text, Draft.Text);
    drop(Store);
    let File = std::fs::read_dir(Temporary.path())
        .unwrap()
        .map(|Entry| Entry.unwrap().path())
        .find(|Path| {
            Path.extension()
                .is_some_and(|Extension| Extension == "Json")
        })
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&File).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::write(&File, "Broken").unwrap();
    assert!(DraftStore::Open(Temporary.path(), "remote:host", "s").is_err());
    assert_eq!(std::fs::read_to_string(File).unwrap(), "Broken");
}
#[test]
fn ConcurrentLobbiesRecoverDraftsAndTransferOnlyAfterTheDestinationIsSaved() {
    let Root = tempfile::tempdir().unwrap();
    let (First, mut A) = DraftStore::Lobby(Root.path(), "Host").unwrap();
    let (Second, mut B) = DraftStore::Lobby(Root.path(), "Host").unwrap();
    B.Text = "Second".into();
    Second.Save(&B).unwrap();
    A.Text = "First".into();
    First.Save(&A).unwrap();
    let (Target, mut Destination) = DraftStore::Open(Root.path(), "Host", "Session").unwrap();
    Destination.Text = "Old".into();
    // Replay the source record that would survive a crash after the target was saved.
    A.Transfer = Some("first-transfer".into());
    let mut Interrupted = A.clone();
    First.Transfer(&mut A, &Target, &mut Destination).unwrap();
    assert_eq!(Destination.Text, "old\nfirst");
    assert!(A.Text.is_empty());
    First.Save(&Interrupted).unwrap();
    First
        .Transfer(&mut Interrupted, &Target, &mut Destination)
        .unwrap();
    assert_eq!(Destination.Text, "old\nfirst");
    assert!(Interrupted.Text.is_empty());
    drop((First, Second));
    let (_, Recovered) = DraftStore::Lobby(Root.path(), "Host").unwrap();
    assert_eq!(Recovered.Text, "Second");
}
#[test]
fn KeysSeparateEditSendCancelExitAndRejectConflicts() {
    let Keys = Keys::Load(None).unwrap();
    assert_eq!(
        Keys.Action(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        Some(Action::Send)
    );
    for (Character, Action) in [
        ('s', Action::Send),
        ('u', Action::Clear),
        ('k', Action::Cancel),
        ('q', Action::Quit),
    ] {
        assert_eq!(
            Keys.Action(KeyEvent::new(
                KeyCode::Char(Character),
                KeyModifiers::CONTROL
            )),
            Some(Action)
        );
    }
    let File = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(File.path(), r#"{"send":["Ctrl+K"]}"#).unwrap();
    assert!(Keys::Load(Some(File.path())).is_err());
    std::fs::write(File.path(), r#"{"send":["F1"]}"#).unwrap();
    assert!(Keys::Load(Some(File.path())).is_err());
    std::fs::write(File.path(), r#"{"send":["Ctrl+F"]}"#).unwrap();
    assert_eq!(
        Keys::Load(Some(File.path()))
            .unwrap()
            .Action(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL)),
        Some(Action::Send)
    );
}
#[test]
fn TranscriptWindowIsBoundedForLargeHistoryAndControlSequences() {
    let mut Document = Document::default();
    // Spans built without the filter: the window itself must hold the line.
    let mut Text = ArmillaryCli::Present::Text::default();
    Text.Rows = (0..100000)
        .map(|Index| {
            vec![ArmillaryCli::Present::Span {
                Text: format!("{Index}: 中文 e\u{301} \x1b[2J"),
                Role: ArmillaryCli::Present::Role::Plain,
            }]
        })
        .collect();
    Document.Set(Text);
    Document.Reflow(40);
    assert!(Document.Len() >= 100000);
    let Window = Document.Window(99900, 15);
    assert_eq!(Window.len(), 15);
    assert!(Window.iter().all(|Line| !Line.to_string().contains('\x1b')));
    Document.Reflow(5);
    assert!(Document.Len() > 200000);
    assert_eq!(Document.Window(0, 8).len(), 8);
}
#[test]
fn RedirectedTuiFailsBeforeOpeningLocalHostAndWithoutEscapeCodes() {
    for Language in ["en", "zh-Hans", "la"] {
        let Output = std::process::Command::new(TestExecutable::Cli())
            .args([
                "--lang",
                Language,
                "--local",
                "/missing-host.json",
                "Session",
                "Open",
            ])
            .output()
            .unwrap();
        assert!(!Output.status.success());
        let Diagnostic = String::from_utf8(Output.stderr).unwrap();
        assert!(Diagnostic.contains("Terminal.Tty"));
        assert!(!Diagnostic.contains('\x1b'));
        assert!(!Output.stdout.contains(&27));
    }
}
