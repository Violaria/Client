use super::*;
use crate::{
    Locale, Messages::Message as M, Ports::ClientPort, Terminal::Keys::Keys, Workbench::View,
};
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
fn Starry(Glyph: char) -> bool {
    matches!(Glyph, '✦' | '•' | '\u{2801}'..='\u{28FF}')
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
async fn TheLobbyShowsTheSkyAtItsTopAndTheAttentionListOnceUnderIt() {
    let Temp = tempfile::tempdir().unwrap();
    for Language in ["en", "zh-Hans", "la"] {
        let mut App = Lobby(Language, Temp.path(), Depth::Full).await;
        let Locale = Locale::New(Language);
        let (Title, Clear) = (
            Squeezed(&Locale.T(M::AttentionTitle)),
            Squeezed(&Locale.T(M::AttentionClear)),
        );
        // The picture starts under the tab bar and spans the screen: nine rows of sky at 80×24,
        // the seventeen and thirty its width asks for at 110×35 and 200×50.
        for (Width, Height, HorizonRow) in [(80, 24, 11), (110, 35, 19), (200, 50, 32)] {
            let Buffer = Drawn(&mut App, Width, Height);
            let Text = Rows(&Buffer);
            assert_eq!(
                Horizon(&Buffer),
                Some((HorizonRow, 0, Width as usize - 1)),
                "{Language} {Width}"
            );
            // The picture carries no text, and stars stand over the horizon.
            let Sky = || Text[2..=HorizonRow].iter().flat_map(|Line| Line.chars());
            assert!(Sky().all(Pictured), "{Language} {Width}");
            assert!(Sky().filter(|Glyph| Starry(*Glyph)).count() > 30);
            // Under it: an empty line, the name of the list, the list, how to open a Session.
            assert_eq!(Text[HorizonRow + 1].trim(), "");
            assert_eq!(Squeezed(&Text[HorizonRow + 2]), Title);
            assert_eq!(Squeezed(&Text[HorizonRow + 3]), Clear);
            assert!(Text[HorizonRow + 5].contains("F2"));
            // The list is on the screen once: the lobby has no attention sidebar beside it.
            let Named = Text.iter().filter(|Line| Squeezed(Line).contains(&Clear));
            assert_eq!(Named.count(), 1, "{Language} {Width}");
            assert!(
                !Text
                    .iter()
                    .any(|Line| Line.contains('┌') && Squeezed(Line).contains(&Title))
            );
        }
    }
}
#[tokio::test]
async fn TheLobbyListsWhatAsksForAttentionUnderTheSky() {
    let Temp = tempfile::tempdir().unwrap();
    let mut App = Lobby("en", Temp.path(), Depth::Full).await;
    for Index in 0..3 {
        let Item = serde_json::json!({"Id":format!("completed:once{Index}"),"Sequence":Index.to_string(),"Kind":"Completed","Subject":{"Kind":"Run","SessionId":format!("once{Index}"),"RunId":"r"},"Reason":"Run.Completed","SessionSequence":"4","CreatedAt":"2026-11-13T00:00:00Z"});
        App.Attention.push(serde_json::from_value(Item).unwrap());
    }
    let Buffer = Drawn(&mut App, 110, 35);
    let Text = Rows(&Buffer);
    // Three items take two rows more than the empty list, and the screen has them to spare.
    let (Row, First, Last) = Horizon(&Buffer).expect("A horizon");
    assert_eq!((Row, First, Last), (19, 0, 109));
    assert_eq!(Text[Row + 2].trim(), "Attention");
    for (Index, Line) in Text[Row + 3..Row + 6].iter().enumerate() {
        assert!(Line.contains(&format!("✓ once{}", 2 - Index)), "{Line}");
    }
    assert!(Text[Row + 7].contains("F2"));
    // On a low screen the sky keeps its least height and the list shows the rows that remain.
    let Low = Drawn(&mut App, 80, 24);
    let Text = Rows(&Low);
    let (Row, ..) = Horizon(&Low).expect("A horizon");
    assert_eq!(Row, 9);
    assert!(Text[Row + 3].contains("once2") && Text[Row + 4].contains("once1"));
    assert!(Text[Row + 5].contains("once0"));
    assert!(Text[Row + 7].contains("F2"));
    // A Session selected beside the attention pane: the pane is no lobby and shows its list alone.
    Open(
        &mut App,
        serde_json::json!([{"Id":"m1","Role":"User","Blocks":[{"Kind":"Text","Text":"read it"}]}]),
    );
    App.Workbench.Split(
        crate::Workbench::Split::Direction::Horizontal,
        View::Attention,
    );
    let Split = Drawn(&mut App, 110, 35);
    assert_eq!(Horizon(&Split), None);
    let Listed = Rows(&Split)
        .iter()
        .filter(|Line| Line.contains("once0"))
        .count();
    assert_eq!(Listed, 1);
}
#[tokio::test]
async fn TheSkyGivesWayToTheFirstMessageAndToAnAreaTooSmallForIt() {
    let Temp = tempfile::tempdir().unwrap();
    let mut App = Lobby("en", Temp.path(), Depth::Full).await;
    // A Session without messages shows the sky at the top of its pane.
    Open(&mut App, serde_json::json!([]));
    let Buffer = Drawn(&mut App, 100, 30);
    let Text = Rows(&Buffer);
    assert!(Text[2].starts_with("┌ Session · s"), "{}", Text[2]);
    let (Row, First, Last) = Horizon(&Buffer).expect("A horizon");
    assert_eq!((First, Last), (1, 98));
    assert!(
        Text[3..=Row]
            .iter()
            .all(|Line| Line.chars().all(|Glyph| Pictured(Glyph) || Glyph == '│'))
    );
    assert!(StarryIn(&Text[3]) || Text[3..Row].iter().any(|Line| StarryIn(Line)));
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
        // The lobby still names its list.
        assert!(
            Rows(&Screen)
                .iter()
                .any(|Line| Line.contains("Nothing needs attention."))
        );
        Open(&mut Small, serde_json::json!([]));
        assert_eq!(
            Horizon(&Drawn(&mut Small, Width, Height)),
            None,
            "{Width}×{Height}"
        );
    }
}
fn StarryIn(Line: &str) -> bool {
    Line.chars().any(Starry)
}
#[tokio::test]
async fn TheStarsTwinkleWithinTheSecondWhileThePictureIsKept() {
    let Temp = tempfile::tempdir().unwrap();
    for Depth in [Depth::Full, Depth::Indexed] {
        let mut App = Lobby("en", &Temp.path().join(format!("{Depth:?}")), Depth).await;
        let First = Drawn(&mut App, 200, 50);
        App.Clock = SameSecond;
        let Later = Drawn(&mut App, 200, 50);
        // The same picture, the same characters and grounds; some stars changed their light.
        assert_eq!(App.Sky.Pictures.len(), 1);
        assert!(Still(&Later) == Still(&First));
        let Changed: Vec<&str> = First
            .content
            .iter()
            .zip(&Later.content)
            .filter(|(Before, After)| Before.fg != After.fg)
            .map(|(Before, _)| Before.symbol())
            .collect();
        assert!(Changed.len() > 20, "{Depth:?}: {}", Changed.len());
        assert!(Changed.iter().all(|Symbol| Symbol.chars().all(Starry)));
    }
}
#[tokio::test]
async fn TwilightUsesAmberAtDuskAndRoseAtDawnOnAnIndexedScreen() {
    let Temp = tempfile::tempdir().unwrap();
    let mut App = Lobby("en", Temp.path(), Depth::Indexed).await;
    // Geneva on 2026-06-21, at 19:40 and 03:35 UTC respectively.
    for (Clock, Entries, Side) in [
        ((|| 1_782_070_800.0) as fn() -> Moment, [94, 137], false),
        (|| 1_782_012_900.0, [95, 138], true),
    ] {
        App.Clock = Clock;
        let Buffer = Drawn(&mut App, 110, 38);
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
    assert!(
        Used.iter().all(|Entry| [
            94, 95, 137, 138, 180, 223, 230, 234, 235, 236, 237, 238, 254
        ]
        .contains(Entry)),
        "{Used:?}"
    );
    assert!(Used.contains(&234) && Used.contains(&223), "{Used:?}");
    // The picture stays for the minute: its characters and grounds are the same seconds later.
    App.Clock = AfterFullMoon;
    assert!(Still(&Drawn(&mut App, 80, 30)) == Still(&First));
    assert_eq!(App.Sky.Pictures.len(), 1);
    let mut App = Lobby("en", &Temp.path().join("minute"), Depth::Indexed).await;
    let First = Drawn(&mut App, 80, 30);
    App.Clock = SameMinute;
    assert!(Still(&Drawn(&mut App, 80, 30)) == Still(&First));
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
    assert_eq!((First, Last), (0, 99));
    let Text = Rows(&Buffer);
    assert_eq!(Text[Row + 2].trim(), "Attention");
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
    assert!(Text[Row + 5].contains("F2"));
    assert_eq!(Text[Row + 6].trim(), Returning);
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
