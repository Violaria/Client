use super::*;
use crate::{Messages::Message as M, Ports::ClientPort, Terminal::Keys::Keys, Workbench::View};
use ratatui::{Terminal, backend::TestBackend};

/// 2026-12-06 03:00:00 UTC: night in Geneva, the Moon not yet risen. Local mean solar time is 03:24.
fn Night() -> Moment {
    1_796_526_000.4
}
/// Half a second later, in the same second.
fn SameSecond() -> Moment {
    1_796_526_000.9
}
/// Twenty seconds later, in the same minute.
fn SameMinute() -> Moment {
    1_796_526_020.0
}
/// 2026-12-24 22:00:00 UTC: the full Moon high in the evening sky.
fn FullMoon() -> Moment {
    1_798_149_600.0
}
fn AfterFullMoon() -> Moment {
    1_798_149_603.0
}
/// An interface on a remote Host that is never reached, with no Session selected.
async fn Lobby(Language: &str, Directory: &std::path::Path, Depth: Depth) -> App {
    std::fs::create_dir_all(Directory).unwrap();
    let Token = Directory.join(format!("token-{Language}"));
    crate::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
    let Client = ClientPort::ConnectRemote("http://127.0.0.1:1", &Token)
        .await
        .unwrap();
    let mut App = App::NewIn(
        Client,
        Language,
        "Test",
        "http://127.0.0.1:1",
        Keys::Load(None).unwrap(),
        Directory.join(Language),
        None,
    )
    .unwrap();
    App.Depth = Depth;
    App.Clock = Night;
    App
}
/// Opens Session `s` with these messages in a pane.
fn Open(App: &mut App, Messages: serde_json::Value) {
    let Session = serde_json::json!({"Id":"s","State":"Active","Recipe":{"Id":"Agent","Revision":1},"WorkspaceId":"work","CreatedAt":"2026-12-06T01:09:00.000Z","Cursor":"1","Lifetime":"Persistent","Activity":"Idle"});
    let Snapshot = serde_json::json!({"Session":Session,"Cursor":"1","Messages":Messages,"Runs":[],"Approvals":[]});
    App.Session = Some("s".into());
    App.Admit(Snapshot, "s").unwrap();
    App.Workbench.Show(View::Session {
        Session: "s".into(),
    });
}
fn Drawn(App: &mut App, Width: u16, Height: u16) -> Buffer {
    let mut Terminal = Terminal::new(TestBackend::new(Width, Height)).unwrap();
    // The interface rebuilds its transcripts before each frame.
    App.Rebuild().unwrap();
    Terminal
        .draw(|Frame| super::super::View::Draw(Frame, App))
        .unwrap();
    Terminal.backend().buffer().clone()
}
fn Rows(Buffer: &Buffer) -> Vec<String> {
    Buffer
        .content
        .chunks(Buffer.area.width as usize)
        .map(|Row| Row.iter().map(|Cell| Cell.symbol()).collect())
        .collect()
}
/// The row of the horizon and the columns its line runs over.
fn Horizon(Buffer: &Buffer) -> Option<(usize, usize, usize)> {
    Rows(Buffer).iter().enumerate().find_map(|(Row, Text)| {
        let Line: Vec<usize> = Text
            .chars()
            .enumerate()
            .filter_map(|(Column, Character)| (Character == '▁').then_some(Column))
            .collect();
        Some((Row, *Line.first()?, *Line.last()?))
    })
}
/// Text without the cells a wide character leaves behind it.
fn Squeezed(Text: &str) -> String {
    Text.chars().filter(|Character| *Character != ' ').collect()
}
/// Whether a character belongs to the picture: sky, stars, the Moon and the Sun, the horizon.
fn Pictured(Glyph: char) -> bool {
    matches!(Glyph, ' ' | '✦' | '•' | '▁' | '\u{2580}'..='\u{259F}' | '\u{2801}'..='\u{28FF}')
}
/// Whether a colour of the screen is a star's light rather than the night air.
fn Starry(Colour: Color) -> bool {
    match Colour {
        Color::Rgb(Red, Green, Blue) => u16::from(Red) + u16::from(Green) + u16::from(Blue) > 200,
        Color::Indexed(Entry) => Entry >= 241 || [137, 179, 221, 223, 230].contains(&Entry),
        _ => false,
    }
}
/// The cells of some rows of a screen that hold a star.
fn Stars(Buffer: &Buffer, Rows: std::ops::Range<usize>) -> usize {
    let Width = Buffer.area.width as usize;
    Buffer.content[Rows.start * Width..Rows.end * Width]
        .iter()
        .filter(|Cell| Starry(Cell.fg) || Starry(Cell.bg))
        .count()
}
/// The characters and grounds of a screen: what stays while the stars twinkle.
fn Still(Buffer: &Buffer) -> Vec<(String, Color)> {
    Buffer
        .content
        .iter()
        .map(|Cell| (Cell.symbol().to_owned(), Cell.bg))
        .collect()
}
#[tokio::test]
async fn TheLobbyFillsThePaneBesideTheSidebarAndKeepsTheSessionKeysBelowIt() {
    let Temp = tempfile::tempdir().unwrap();
    for Language in ["en", "zh-Hans", "la"] {
        let mut App = Lobby(Language, Temp.path(), Depth::Full).await;
        let Hint = Squeezed(&App.Locale.T(M::TuiEmptyHelp));
        // Resizing moves the left edge with the sidebar. Tall windows cap the sky at a square.
        for (Width, Height, First, Row) in [
            (80, 24, 3, 14),
            (110, 35, 28, 25),
            (200, 50, 28, 40),
            (80, 60, 3, 40),
        ] {
            let Buffer = Drawn(&mut App, Width, Height);
            let Text = Rows(&Buffer);
            assert_eq!(
                Horizon(&Buffer),
                Some((Row, First, Width as usize - 1)),
                "{Language} {Width}"
            );
            assert!(
                Text[2..=Row]
                    .iter()
                    .all(|Line| Line.chars().skip(First).all(Pictured))
            );
            assert!(Stars(&Buffer, 2..Row) > 15);
            assert!(Text[Row + 1].chars().skip(First).all(char::is_whitespace));
            assert_eq!(
                Squeezed(&Text[Row + 2].chars().skip(First).collect::<String>()),
                Hint
            );
            assert_eq!(
                Text.iter()
                    .filter(|Line| Squeezed(Line).contains(&Hint))
                    .count(),
                1
            );
        }
    }
}
#[tokio::test]
async fn CompletedSessionsAreMarkedInTheSidebarWithoutDisplacingTheSky() {
    let Temp = tempfile::tempdir().unwrap();
    let mut App = Lobby("en", Temp.path(), Depth::Full).await;
    for Index in 0..3 {
        let Item = serde_json::json!({"Id":format!("completed:once{Index}"),"Sequence":Index.to_string(),"Kind":"Completed","Subject":{"Kind":"Run","SessionId":format!("once{Index}"),"RunId":"r"},"Reason":"Run.Completed","SessionSequence":"4","CreatedAt":format!("2026-11-13T00:00:0{Index}Z")});
        App.Attention.push(serde_json::from_value(Item).unwrap());
        App.Listing.push(serde_json::json!({"Id":format!("once{Index}"),"State":"Active","WorkspaceId":"work","Activity":"Idle"}));
    }
    let Buffer = Drawn(&mut App, 110, 35);
    let Text = Rows(&Buffer);
    assert_eq!(Horizon(&Buffer), Some((25, 28, 109)));
    let Listed: Vec<_> = Text.iter().filter(|Line| Line.contains("once")).collect();
    assert_eq!(Listed.len(), 3);
    for (Index, Line) in Listed.iter().enumerate() {
        let Side: String = Line.chars().take(28).collect();
        assert!(Side.contains(&format!("● once{}", 2 - Index)), "{Side}");
    }
    // A compact sidebar keeps the marks, and a split lobby does not duplicate the list.
    let Low = Drawn(&mut App, 80, 24);
    assert_eq!(Horizon(&Low), Some((14, 3, 79)));
    assert_eq!(
        Rows(&Low)
            .iter()
            .filter(|Line| Line.chars().take(3).any(|Ch| Ch == '●'))
            .count(),
        3
    );
    Open(
        &mut App,
        serde_json::json!([{"Id":"m1","Role":"User","Blocks":[{"Kind":"Text","Text":"read it"}]}]),
    );
    App.Workbench
        .Split(crate::Workbench::Split::Direction::Horizontal, View::Lobby);
    let Split = Drawn(&mut App, 110, 35);
    let Text = Rows(&Split).join("\n");
    assert_eq!(Text.matches("once0").count(), 1);
    assert!(Text.contains("read it") && Text.contains("F2"));
}
#[tokio::test]
async fn TheSkyGivesWayToTheFirstMessageAndToAnAreaTooSmallForIt() {
    let Temp = tempfile::tempdir().unwrap();
    let mut App = Lobby("en", Temp.path(), Depth::Full).await;
    // A Session without messages shows the sky at the top of its pane.
    Open(&mut App, serde_json::json!([]));
    let Buffer = Drawn(&mut App, 100, 30);
    let Text = Rows(&Buffer);
    assert!(
        Text[2]
            .chars()
            .skip(28)
            .collect::<String>()
            .starts_with("┌ Agent · s"),
        "{}",
        Text[2]
    );
    let (Row, First, Last) = Horizon(&Buffer).expect("A horizon");
    assert_eq!((First, Last), (29, 98));
    assert!(Text[3..=Row].iter().all(|Line| {
        Line.chars()
            .skip(First)
            .take(Last - First + 1)
            .all(Pictured)
    }));
    assert!(Stars(&Buffer, 3..Row) > 0);
    assert!(Text[Row + 2..].iter().any(|Line| Line.contains("Agent")));
    // The draft and the keys under the panes are as they are with a conversation.
    let Foot = Text[Text.len() - 8..].join("\n");
    Open(
        &mut App,
        serde_json::json!([{"Id":"m1","Role":"User","Blocks":[{"Kind":"Text","Text":"read it"}]}]),
    );
    let Said = Drawn(&mut App, 100, 30);
    assert_eq!(Horizon(&Said), None);
    let Text = Rows(&Said);
    assert!(Text.iter().any(|Line| Line.contains("read it")));
    assert_eq!(Text[Text.len() - 8..].join("\n"), Foot);
    // An area under forty columns or eight rows shows no picture, in the lobby and in a pane.
    for (Width, Height) in [(39, 30), (100, 18), (30, 14)] {
        let mut Small = Lobby(
            "en",
            &Temp.path().join(format!("{Width}x{Height}")),
            Depth::Full,
        )
        .await;
        let Screen = Drawn(&mut Small, Width, Height);
        assert_eq!(Horizon(&Screen), None, "{Width}×{Height}");
        // The lobby still names the key that opens the jump list.
        assert!(Rows(&Screen).iter().any(|Line| Line.contains("F2")));
        Open(&mut Small, serde_json::json!([]));
        assert_eq!(
            Horizon(&Drawn(&mut Small, Width, Height)),
            None,
            "{Width}×{Height}"
        );
    }
}
#[tokio::test]
async fn TheStarsTwinkleWithinTheSecondWhileThePictureIsKept() {
    let Temp = tempfile::tempdir().unwrap();
    for Depth in [Depth::Full, Depth::Indexed] {
        let mut App = Lobby("en", &Temp.path().join(format!("{Depth:?}")), Depth).await;
        let First = Drawn(&mut App, 200, 50);
        App.Clock = SameSecond;
        let Later = Drawn(&mut App, 200, 50);
        // The same picture; some stars changed their light, and the rest of the sky stayed.
        assert_eq!(App.Sky.Pictures.len(), 1);
        let Changed = First
            .content
            .iter()
            .zip(&Later.content)
            .filter(|(Before, After)| Before.fg != After.fg || Before.bg != After.bg)
            .count();
        assert!((20..600).contains(&Changed), "{Depth:?}: {Changed}");
    }
}
#[tokio::test]
async fn TwilightUsesAmberAtDuskAndRoseAtDawnOnAnIndexedScreen() {
    let Temp = tempfile::tempdir().unwrap();
    let mut App = Lobby("en", Temp.path(), Depth::Indexed).await;
    // Geneva on 2026-06-21, at 19:40 and 03:35 UTC respectively.
    for (Clock, Entries, Side) in [
        ((|| 1_782_070_800.0) as fn() -> Moment, [137, 179], false),
        (|| 1_782_012_900.0, [138, 181], true),
    ] {
        App.Clock = Clock;
        // A 110-column, 16-row sky after reserving the sidebar and controls.
        let Buffer = Drawn(&mut App, 138, 28);
        let (Horizon, Left, Right) = Horizon(&Buffer).expect("A horizon");
        let Observed = |Rows: std::ops::Range<usize>, Columns: std::ops::RangeInclusive<usize>| {
            Rows.flat_map(|Row| {
                Columns
                    .clone()
                    .map(move |Column| (Column as u16, Row as u16))
            })
            .filter(|Position| Entries.map(Color::Indexed).contains(&Buffer[*Position].bg))
            .count()
        };
        let LeftSide = Left..=Left + 14;
        let RightSide = Right - 14..=Right;
        let (Warm, Opposite) = if Side {
            (LeftSide, RightSide)
        } else {
            (RightSide, LeftSide)
        };
        assert!(Observed(Horizon - 3..Horizon, Warm) > 0, "{Entries:?}");
        assert_eq!(Observed(Horizon - 3..Horizon, Opposite), 0);
        assert_eq!(Observed(Horizon - 15..Horizon - 11, Left..=Right), 0);
    }
}
#[tokio::test]
async fn ColoursFollowTheDepthAndAPictureIsKeptUntilTheSkyMoved() {
    let Temp = tempfile::tempdir().unwrap();
    // Full depth: 24-bit colours, a new picture each second, the same picture within one.
    let mut App = Lobby("en", Temp.path(), Depth::Full).await;
    App.Clock = FullMoon;
    let First = Drawn(&mut App, 80, 30);
    let (Row, Left, Right) = Horizon(&First).expect("A horizon");
    let Top = Row as u16 - 12;
    let Sky = |Buffer: &Buffer| -> Vec<(Color, Color)> {
        (Top..Row as u16)
            .flat_map(|Y| (Left as u16..=Right as u16).map(move |X| (X, Y)))
            .map(|Place| (Buffer[Place].fg, Buffer[Place].bg))
            .collect()
    };
    assert!(
        Sky(&First)
            .iter()
            .all(|(_, Ground)| matches!(Ground, Color::Rgb(..)))
    );
    // The Moon is gold on a ground of many blues.
    let Golden = |Colour: &Color| matches!(Colour, Color::Rgb(Red, _, Blue) if *Red > 180 && *Red > Blue + 40);
    assert!(
        Sky(&First)
            .iter()
            .filter(|(_, Ground)| Golden(Ground))
            .count()
            >= 8
    );
    let mut Blues: Vec<_> = Sky(&First)
        .into_iter()
        .map(|(_, Ground)| format!("{Ground:?}"))
        .collect();
    Blues.sort();
    Blues.dedup();
    assert!(Blues.len() > 100, "{} grounds", Blues.len());
    assert_eq!(App.Sky.Pictures.len(), 1);
    assert!(Sky(&Drawn(&mut App, 80, 30)) == Sky(&First));
    assert_eq!(App.Sky.Pictures.len(), 1);
    App.Clock = AfterFullMoon;
    assert!(Sky(&Drawn(&mut App, 80, 30)) != Sky(&First));
    assert_eq!(App.Sky.Pictures.len(), 1);
    // Indexed depth: quiet night entries with gold highlights, one picture a minute.
    let mut App = Lobby("en", &Temp.path().join("indexed"), Depth::Indexed).await;
    App.Clock = FullMoon;
    let First = Drawn(&mut App, 80, 30);
    let Entries = |Buffer: &Buffer| -> Vec<u8> {
        let mut Entries: Vec<u8> = Sky(Buffer)
            .into_iter()
            .flat_map(|(Fore, Ground)| [Fore, Ground])
            .map(|Colour| match Colour {
                Color::Indexed(Entry) => Entry,
                Other => panic!("{Other:?} is not a palette entry"),
            })
            .collect();
        Entries.sort_unstable();
        Entries.dedup();
        Entries
    };
    let Used = Entries(&First);
    let Quiet = |Entry: &u8| {
        *Entry == 16 || *Entry >= 232 || [137, 138, 179, 181, 221, 223, 224, 230].contains(Entry)
    };
    assert!(Used.iter().all(Quiet), "{Used:?}");
    assert!(
        Used.iter().any(|Entry| (232..=236).contains(Entry)),
        "{Used:?}"
    );
    assert!(
        Used.iter()
            .any(|Entry| [179, 221, 223, 230].contains(Entry)),
        "{Used:?}"
    );
    // The picture stays for the minute: seconds later only twinkling stars and the night's motion changed.
    let Kept = |Before: &Buffer, After: &Buffer| {
        Still(Before)
            .iter()
            .zip(Still(After))
            .filter(|(One, Two)| **One == *Two)
            .count()
            * 10
            > Still(Before).len() * 9
    };
    App.Clock = AfterFullMoon;
    assert!(Kept(&First, &Drawn(&mut App, 80, 30)));
    assert_eq!(App.Sky.Pictures.len(), 1);
    let mut App = Lobby("en", &Temp.path().join("minute"), Depth::Indexed).await;
    let First = Drawn(&mut App, 80, 30);
    App.Clock = SameMinute;
    assert!(Kept(&First, &Drawn(&mut App, 80, 30)));
}
#[tokio::test]
async fn TheInterfaceOpensOnTheLobbyUnlessASessionIsNamed() {
    let Temp = tempfile::tempdir().unwrap();
    let Said =
        serde_json::json!([{"Id":"m1","Role":"User","Blocks":[{"Kind":"Text","Text":"read it"}]}]);
    // The saved layout shows a Session in its focused pane, as the interface was left.
    let Directory = Temp.path().join("left");
    {
        let mut App = Lobby("en", &Directory, Depth::Full).await;
        Open(&mut App, Said.clone());
        App.WorkbenchChanged().unwrap();
        App.SaveLayout().unwrap();
        assert_eq!(Horizon(&Drawn(&mut App, 100, 30)), None);
    }
    // Opened without naming a Session: the lobby, with the sky at its top and no dialog over it.
    let mut App = Lobby("en", &Directory, Depth::Full).await;
    assert_eq!(App.Viewing(), Some("s"));
    App.Enter(None);
    App.WorkbenchChanged().unwrap();
    assert_eq!((App.Viewing(), App.Session.as_deref()), (None, None));
    // The Session the interface was left in is the one a dot returns to.
    assert_eq!(App.DotSession().unwrap(), "s");
    let Buffer = Drawn(&mut App, 100, 30);
    let (Row, First, Last) = Horizon(&Buffer).expect("A horizon");
    assert_eq!((First, Last), (28, 99));
    let Text = Rows(&Buffer);
    assert!(Text[Row + 2].contains("F2"));
    assert!(!Text.iter().any(|Line| Line.contains("read it")));
    // A named Session shows in the focused pane.
    let mut App = Lobby("en", &Temp.path().join("named"), Depth::Full).await;
    App.Enter(Some("s"));
    assert_eq!(App.Viewing(), Some("s"));
    // An interface opened for the first time is on the lobby as well.
    let mut App = Lobby("en", &Temp.path().join("first"), Depth::Full).await;
    App.Enter(None);
    assert_eq!(App.Viewing(), None);
    assert!(Horizon(&Drawn(&mut App, 100, 30)).is_some());
}
#[tokio::test]
async fn TheLobbyNamesTheCommandThatReturnsToTheSessionSelectedLast() {
    let Temp = tempfile::tempdir().unwrap();
    let mut App = Lobby("en", Temp.path(), Depth::Full).await;
    let Returning = App.Locale.T(M::TuiReturnHelp);
    // No Session was selected on this Host: nothing to return to.
    assert!(
        !Rows(&Drawn(&mut App, 100, 30))
            .iter()
            .any(|Line| Line.contains(&Returning))
    );
    assert_eq!(App.DotSession().unwrap_err().Code, "Argument.Session");
    let (Before, _, _) = Horizon(&Drawn(&mut App, 100, 30)).expect("A horizon");
    // One was: the lobby names the command under how to open a Session, and the sky gives it a row.
    App.LastSession = Some("Earlier".into());
    let Buffer = Drawn(&mut App, 100, 30);
    let (Row, _, _) = Horizon(&Buffer).expect("A horizon");
    assert_eq!(Row + 1, Before);
    let Text = Rows(&Buffer);
    assert!(Text[Row + 2].contains("F2"));
    assert_eq!(
        Text[Row + 3].chars().skip(28).collect::<String>().trim(),
        Returning
    );
    assert_eq!(App.DotSession().unwrap(), "Earlier");
    // With a Session shown the dot names that one.
    Open(&mut App, serde_json::json!([]));
    assert_eq!(App.DotSession().unwrap(), "s");
}
#[tokio::test]
async fn HerdrIsToldBlockedForWhatNeedsThePersonWorkingForAnActiveRunAndIdleOtherwise() {
    use crate::Terminal::Herdr::{Standing, State};
    let Temp = tempfile::tempdir().unwrap();
    let mut App = Lobby("en", Temp.path(), Depth::Full).await;
    let Told = Standing(&App);
    assert_eq!(
        (Told.State, Told.Message, Told.Session),
        (State::Idle, None, None)
    );
    // A Session without an active Run is idle; a completion in the list does not block.
    Open(&mut App, serde_json::json!([]));
    let Completed = serde_json::json!({"Id":"completed:s","Sequence":"1","Kind":"Completed","Subject":{"Kind":"Run","SessionId":"s","RunId":"r"},"Reason":"Run.Completed","SessionSequence":"4","CreatedAt":"2026-11-13T00:00:00Z"});
    App.Attention
        .push(serde_json::from_value(Completed).unwrap());
    let Told = Standing(&App);
    assert_eq!(
        (Told.State, Told.Session.as_deref()),
        (State::Idle, Some("s"))
    );
    // An active Run of the selected Session.
    let Session = App.Snapshot().unwrap()["Session"].clone();
    let Running = serde_json::json!({"Session":Session,"Cursor":"1","Messages":[],"Runs":[{"Id":"r","SessionId":"s","State":"Running","CreatedAt":"2026-12-06T01:10:00.000Z"}],"Approvals":[]});
    App.Admit(Running, "s").unwrap();
    assert_eq!(Standing(&App).State, State::Working);
    // An approval in the attention list needs the person, whatever runs.
    let Approval = serde_json::json!({"Id":"approval:a","Sequence":"2","Kind":"Approval","Subject":{"Kind":"Approval","SessionId":"other","ApprovalId":"a"},"Reason":"exec","SessionSequence":"5","CreatedAt":"2026-11-13T00:00:00Z"});
    App.Attention
        .push(serde_json::from_value(Approval).unwrap());
    let Told = Standing(&App);
    assert_eq!(Told.State, State::Blocked);
    assert_eq!(Told.Message.as_deref(), Some("Approval · other · exec"));
}
#[tokio::test]
async fn TheStageStandsInFrontOfTheSkyAndTheHorizonLineRunsUnderIt() {
    let Temp = tempfile::tempdir().unwrap();
    let mut App = Lobby("en", Temp.path(), Depth::Full).await;
    App.Clock = SameMinute;
    // Without a seed the sky is shown alone.
    let Bare = Drawn(&mut App, 110, 35);
    App.StageLimits.MaxObjects = 0;
    App.StageSeed = Some(7);
    assert_eq!(Drawn(&mut App, 110, 35), Bare);
    App.StageLimits = crate::Sky::StageRendering::Limits::default();
    let Staged = (0..40u64)
        .find_map(|Seed| {
            App.StageSeed = Some(Seed);
            let Buffer = Drawn(&mut App, 110, 35);
            (Buffer != Bare).then_some(Buffer)
        })
        .expect("A seed whose lots put something on the stage");
    assert_eq!(Horizon(&Staged), Horizon(&Bare));
    // The stage changes cells of the picture alone, and none of them holds text.
    let (Line, _, _) = Horizon(&Bare).expect("A horizon");
    let Cells = Bare.content.iter().zip(Staged.content.iter()).enumerate();
    for (Index, (_, Stage)) in Cells.filter(|(_, (Sky, Stage))| Sky != Stage) {
        assert!((2..=Line).contains(&(Index / 110)));
        let Glyph = Stage.symbol().chars().next().unwrap();
        assert!(
            matches!(Glyph, ' ' | '▁' | '\u{2580}'..='\u{259F}' | '\u{2801}'..='\u{28FF}'),
            "{Glyph}"
        );
    }
}
