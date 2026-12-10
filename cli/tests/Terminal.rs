#[path = "Support/TestExecutable.rs"]
mod TestExecutable;
use ArmillaryCli::Terminal::{
    Editor::{Editor, MAX_INPUT, position, rows, visible},
    Keys::{Action, Keys},
    Store::{Draft, DraftStore},
    View::Document,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
#[test]
fn graphemesAreAtomicAndOriginalNormalizationIsPreserved() {
    let text = "中e\u{301}👨‍👩‍👧‍👦";
    let mut editor = Editor::new(text.into());
    editor.backspace();
    assert_eq!(editor.buffer.text, "中e\u{301}");
    editor.left();
    assert_eq!(editor.buffer.cursor, 3);
    editor.delete();
    assert_eq!(editor.buffer.text, "中");
    editor.undo();
    assert_eq!(editor.buffer.text, "中e\u{301}");
    editor.undo();
    assert_eq!(editor.buffer.text, text);
    editor.redo();
    assert_eq!(editor.buffer.text, "中e\u{301}");
    editor.home();
    editor.insert("A\n中文\n");
    assert!(editor.buffer.text.starts_with("A\n中文\n"));
    editor.undo();
    assert_eq!(editor.buffer.text, "中e\u{301}");
    assert_eq!(visible("\x1b[31m\tX"), "�[31m X");
}
#[test]
fn visualRowsHandleWideCharactersAndResizeWithoutMutatingInput() {
    let mut editor = Editor::new("中文abc\nē★".into());
    let before = editor.buffer.text.clone();
    for width in [1, 2, 4, 80] {
        let rowRanges = rows(&before, width);
        let (row, col) = position(&before, &rowRanges, editor.buffer.cursor);
        assert!(row < rowRanges.len());
        assert!(col <= width.max(2));
    }
    editor.home();
    editor.vertical(false, 80);
    assert_eq!(editor.buffer.cursor, 0);
    editor.vertical(true, 80);
    assert_eq!(editor.buffer.cursor, "中文abc\n".len());
    assert_eq!(editor.buffer.text, before);
    assert!(!editor.insert(&"x".repeat(MAX_INPUT)));
    assert_eq!(editor.buffer.text, before);
}
#[test]
fn privateDraftsAreExclusiveScopedAndCorruptionIsNotOverwritten() {
    let temporary = tempfile::tempdir().unwrap();
    let (store, _) = DraftStore::open(temporary.path(), "remote:host", "s").unwrap();
    let draft = Draft {
        Text: "未发送 ē".into(),
        Transfer: None,
        History: vec!["old".into()],
        RestoredInputs: vec![],
        InputWithdrawals: vec![],
    };
    store.save(&draft).unwrap();
    assert!(DraftStore::open(temporary.path(), "remote:host", "s").is_err());
    assert!(DraftStore::open(temporary.path(), "local:host", "s").is_ok());
    drop(store);
    let (store, restored) = DraftStore::open(temporary.path(), "remote:host", "s").unwrap();
    assert_eq!(restored.Text, draft.Text);
    drop(store);
    let file = std::fs::read_dir(temporary.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::write(&file, "broken").unwrap();
    assert!(DraftStore::open(temporary.path(), "remote:host", "s").is_err());
    assert_eq!(std::fs::read_to_string(file).unwrap(), "broken");
}
#[test]
fn concurrentLobbiesRecoverDraftsAndTransferOnlyAfterTheDestinationIsSaved() {
    let root = tempfile::tempdir().unwrap();
    let (first, mut a) = DraftStore::lobby(root.path(), "host").unwrap();
    let (second, mut b) = DraftStore::lobby(root.path(), "host").unwrap();
    b.Text = "second".into();
    second.save(&b).unwrap();
    a.Text = "first".into();
    first.save(&a).unwrap();
    let (target, mut destination) = DraftStore::open(root.path(), "host", "session").unwrap();
    destination.Text = "old".into();
    // Replay the source record that would survive a crash after the target was saved.
    a.Transfer = Some("first-transfer".into());
    let mut interrupted = a.clone();
    first.transfer(&mut a, &target, &mut destination).unwrap();
    assert_eq!(destination.Text, "old\nfirst");
    assert!(a.Text.is_empty());
    first.save(&interrupted).unwrap();
    first
        .transfer(&mut interrupted, &target, &mut destination)
        .unwrap();
    assert_eq!(destination.Text, "old\nfirst");
    assert!(interrupted.Text.is_empty());
    drop((first, second));
    let (_, recovered) = DraftStore::lobby(root.path(), "host").unwrap();
    assert_eq!(recovered.Text, "second");
}
#[test]
fn keysSeparateEditSendCancelExitAndRejectConflicts() {
    let keys = Keys::load(None).unwrap();
    assert_eq!(
        keys.action(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        Some(Action::Send)
    );
    for (character, action) in [
        ('s', Action::Send),
        ('u', Action::Clear),
        ('k', Action::Cancel),
        ('q', Action::Quit),
    ] {
        assert_eq!(
            keys.action(KeyEvent::new(
                KeyCode::Char(character),
                KeyModifiers::CONTROL
            )),
            Some(action)
        );
    }
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), r#"{"send":["Ctrl+K"]}"#).unwrap();
    assert!(Keys::load(Some(file.path())).is_err());
    std::fs::write(file.path(), r#"{"send":["F1"]}"#).unwrap();
    assert!(Keys::load(Some(file.path())).is_err());
    std::fs::write(file.path(), r#"{"send":["Ctrl+F"]}"#).unwrap();
    assert_eq!(
        Keys::load(Some(file.path()))
            .unwrap()
            .action(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL)),
        Some(Action::Send)
    );
}
#[test]
fn transcriptWindowIsBoundedForLargeHistoryAndControlSequences() {
    let mut document = Document::default();
    // Spans built without the filter: the window itself must hold the line.
    let mut text = ArmillaryCli::Present::Text::default();
    text.rows = (0..100000)
        .map(|index| {
            vec![ArmillaryCli::Present::Span {
                text: format!("{index}: 中文 e\u{301} \x1b[2J"),
                role: ArmillaryCli::Present::Role::Plain,
            }]
        })
        .collect();
    document.set(text);
    document.reflow(40);
    assert!(document.len() >= 100000);
    let window = document.window(99900, 15);
    assert_eq!(window.len(), 15);
    assert!(window.iter().all(|line| !line.to_string().contains('\x1b')));
    document.reflow(5);
    assert!(document.len() > 200000);
    assert_eq!(document.window(0, 8).len(), 8);
}
#[test]
fn redirectedTuiFailsBeforeOpeningLocalHostAndWithoutEscapeCodes() {
    for language in ["en", "zh-Hans", "la"] {
        let output = std::process::Command::new(TestExecutable::Cli())
            .args([
                "--lang",
                language,
                "--local",
                "/missing-host.json",
                "session",
                "open",
            ])
            .output()
            .unwrap();
        assert!(!output.status.success());
        let diagnostic = String::from_utf8(output.stderr).unwrap();
        assert!(diagnostic.contains("terminal.tty"));
        assert!(!diagnostic.contains('\x1b'));
        assert!(!output.stdout.contains(&27));
    }
}
