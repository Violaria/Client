use super::*;
use crate::{
    Locale, messages::Message as M, ports::ClientPort, terminal::keys::Keys, workbench::View,
};
use ratatui::{Terminal, backend::TestBackend};

/// 2026-12-06 03:00:00 UTC: night in Geneva, the Moon not yet risen. Local mean solar time is 03:24.
fn night() -> Moment {
    1_796_526_000.4
}
/// Half a second later, in the same second.
fn sameSecond() -> Moment {
    1_796_526_000.9
}
/// Twenty seconds later, in the same minute.
fn sameMinute() -> Moment {
    1_796_526_020.0
}
/// 2026-12-24 22:00:00 UTC: the full Moon high in the evening sky.
fn fullMoon() -> Moment {
    1_798_149_600.0
}
fn afterFullMoon() -> Moment {
    1_798_149_603.0
}
/// An interface on a remote Host that is never reached, with no Session selected.
async fn lobby(language: &str, directory: &std::path::Path, depth: Depth) -> App {
    std::fs::create_dir_all(directory).unwrap();
    let token = directory.join(format!("token-{language}"));
    std::fs::write(&token, "fixture").unwrap();
    std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let client = ClientPort::remote("http://127.0.0.1:1", &token)
        .await
        .unwrap();
    let mut app = App::newIn(
        client,
        language,
        "test",
        "http://127.0.0.1:1",
        Keys::load(None).unwrap(),
        directory.join(language),
        None,
    )
    .unwrap();
    app.depth = depth;
    app.clock = night;
    app
}
/// Opens Session `s` with these messages in a pane.
fn open(app: &mut App, messages: serde_json::Value) {
    let session = serde_json::json!({"id":"s","state":"active","recipe":{"id":"agent","revision":1},"workspaceId":"work","createdAt":"2026-12-06T01:09:00.000Z","cursor":"1","lifetime":"persistent","activity":"idle"});
    let snapshot = serde_json::json!({"session":session,"cursor":"1","messages":messages,"runs":[],"approvals":[]});
    app.session = Some("s".into());
    app.admit(snapshot, "s").unwrap();
    app.workbench.show(View::Session {
        session: "s".into(),
    });
}
fn drawn(app: &mut App, width: u16, height: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    // The interface rebuilds its transcripts before each frame.
    app.rebuild().unwrap();
    terminal
        .draw(|frame| super::super::view::draw(frame, app))
        .unwrap();
    terminal.backend().buffer().clone()
}
fn rows(buffer: &Buffer) -> Vec<String> {
    buffer
        .content
        .chunks(buffer.area.width as usize)
        .map(|row| row.iter().map(|cell| cell.symbol()).collect())
        .collect()
}
/// The row of the horizon and the columns its line runs over.
fn horizon(buffer: &Buffer) -> Option<(usize, usize, usize)> {
    rows(buffer).iter().enumerate().find_map(|(row, text)| {
        let line: Vec<usize> = text
            .chars()
            .enumerate()
            .filter_map(|(column, character)| (character == '▁').then_some(column))
            .collect();
        Some((row, *line.first()?, *line.last()?))
    })
}
/// Text without the cells a wide character leaves behind it.
fn squeezed(text: &str) -> String {
    text.chars().filter(|character| *character != ' ').collect()
}
/// Whether a character belongs to the picture: sky, stars, the Moon and the Sun, the horizon.
fn pictured(glyph: char) -> bool {
    matches!(glyph, ' ' | '✦' | '•' | '▁' | '\u{2580}'..='\u{259F}' | '\u{2801}'..='\u{28FF}')
}
fn starry(glyph: char) -> bool {
    matches!(glyph, '✦' | '•' | '\u{2801}'..='\u{28FF}')
}
/// The characters and grounds of a screen: what stays while the stars twinkle.
fn still(buffer: &Buffer) -> Vec<(String, Color)> {
    buffer
        .content
        .iter()
        .map(|cell| (cell.symbol().to_owned(), cell.bg))
        .collect()
}
#[tokio::test]
async fn theLobbyShowsTheSkyAtItsTopAndTheAttentionListOnceUnderIt() {
    let temp = tempfile::tempdir().unwrap();
    for language in ["en", "zh-Hans", "la"] {
        let mut app = lobby(language, temp.path(), Depth::Full).await;
        let locale = Locale::new(language);
        let (title, clear) = (
            squeezed(&locale.t(M::AttentionTitle)),
            squeezed(&locale.t(M::AttentionClear)),
        );
        // The picture starts under the tab bar and spans the screen: nine rows of sky at 80×24,
        // the seventeen and thirty its width asks for at 110×35 and 200×50.
        for (width, height, horizonRow) in [(80, 24, 11), (110, 35, 19), (200, 50, 32)] {
            let buffer = drawn(&mut app, width, height);
            let text = rows(&buffer);
            assert_eq!(
                horizon(&buffer),
                Some((horizonRow, 0, width as usize - 1)),
                "{language} {width}"
            );
            // The picture carries no text, and stars stand over the horizon.
            let sky = || text[2..=horizonRow].iter().flat_map(|line| line.chars());
            assert!(sky().all(pictured), "{language} {width}");
            assert!(sky().filter(|glyph| starry(*glyph)).count() > 30);
            // Under it: an empty line, the name of the list, the list, how to open a Session.
            assert_eq!(text[horizonRow + 1].trim(), "");
            assert_eq!(squeezed(&text[horizonRow + 2]), title);
            assert_eq!(squeezed(&text[horizonRow + 3]), clear);
            assert!(text[horizonRow + 5].contains("F2"));
            // The list is on the screen once: the lobby has no attention sidebar beside it.
            let named = text.iter().filter(|line| squeezed(line).contains(&clear));
            assert_eq!(named.count(), 1, "{language} {width}");
            assert!(
                !text
                    .iter()
                    .any(|line| line.contains('┌') && squeezed(line).contains(&title))
            );
        }
    }
}
#[tokio::test]
async fn theLobbyListsWhatAsksForAttentionUnderTheSky() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = lobby("en", temp.path(), Depth::Full).await;
    for index in 0..3 {
        let item = serde_json::json!({"id":format!("completed:once{index}"),"sequence":index.to_string(),"kind":"completed","subject":{"kind":"run","sessionId":format!("once{index}"),"runId":"r"},"reason":"run.completed","sessionSequence":"4","createdAt":"2026-11-13T00:00:00Z"});
        app.attention.push(serde_json::from_value(item).unwrap());
    }
    let buffer = drawn(&mut app, 110, 35);
    let text = rows(&buffer);
    // Three items take two rows more than the empty list, and the screen has them to spare.
    let (row, first, last) = horizon(&buffer).expect("A horizon");
    assert_eq!((row, first, last), (19, 0, 109));
    assert_eq!(text[row + 2].trim(), "Attention");
    for (index, line) in text[row + 3..row + 6].iter().enumerate() {
        assert!(line.contains(&format!("✓ once{}", 2 - index)), "{line}");
    }
    assert!(text[row + 7].contains("F2"));
    // On a low screen the sky keeps its least height and the list shows the rows that remain.
    let low = drawn(&mut app, 80, 24);
    let text = rows(&low);
    let (row, ..) = horizon(&low).expect("A horizon");
    assert_eq!(row, 9);
    assert!(text[row + 3].contains("once2") && text[row + 4].contains("once1"));
    assert!(text[row + 5].contains("once0"));
    assert!(text[row + 7].contains("F2"));
    // A Session selected beside the attention pane: the pane is no lobby and shows its list alone.
    open(
        &mut app,
        serde_json::json!([{"id":"m1","role":"user","blocks":[{"kind":"text","text":"read it"}]}]),
    );
    app.workbench
        .split(ratatui::layout::Direction::Horizontal, View::Attention);
    let split = drawn(&mut app, 110, 35);
    assert_eq!(horizon(&split), None);
    let listed = rows(&split)
        .iter()
        .filter(|line| line.contains("once0"))
        .count();
    assert_eq!(listed, 1);
}
#[tokio::test]
async fn theSkyGivesWayToTheFirstMessageAndToAnAreaTooSmallForIt() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = lobby("en", temp.path(), Depth::Full).await;
    // A Session without messages shows the sky at the top of its pane.
    open(&mut app, serde_json::json!([]));
    let buffer = drawn(&mut app, 100, 30);
    let text = rows(&buffer);
    assert!(text[2].starts_with("┌ Session · s"), "{}", text[2]);
    let (row, first, last) = horizon(&buffer).expect("A horizon");
    assert_eq!((first, last), (1, 98));
    assert!(
        text[3..=row]
            .iter()
            .all(|line| line.chars().all(|glyph| pictured(glyph) || glyph == '│'))
    );
    assert!(starryIn(&text[3]) || text[3..row].iter().any(|line| starryIn(line)));
    // The draft and the keys under the panes are as they are with a conversation.
    let foot = text[text.len() - 8..].join("\n");
    open(
        &mut app,
        serde_json::json!([{"id":"m1","role":"user","blocks":[{"kind":"text","text":"read it"}]}]),
    );
    let said = drawn(&mut app, 100, 30);
    assert_eq!(horizon(&said), None);
    let text = rows(&said);
    assert!(text.iter().any(|line| line.contains("read it")));
    assert_eq!(text[text.len() - 8..].join("\n"), foot);
    // An area under forty columns or eight rows shows no picture, in the lobby and in a pane.
    for (width, height) in [(39, 30), (100, 18), (30, 14)] {
        let mut small = lobby(
            "en",
            &temp.path().join(format!("{width}×{height}")),
            Depth::Full,
        )
        .await;
        let screen = drawn(&mut small, width, height);
        assert_eq!(horizon(&screen), None, "{width}×{height}");
        // The lobby still names its list.
        assert!(
            rows(&screen)
                .iter()
                .any(|line| line.contains("Nothing needs attention."))
        );
        open(&mut small, serde_json::json!([]));
        assert_eq!(
            horizon(&drawn(&mut small, width, height)),
            None,
            "{width}×{height}"
        );
    }
}
fn starryIn(line: &str) -> bool {
    line.chars().any(starry)
}
#[tokio::test]
async fn theStarsTwinkleWithinTheSecondWhileThePictureIsKept() {
    let temp = tempfile::tempdir().unwrap();
    for depth in [Depth::Full, Depth::Indexed] {
        let mut app = lobby("en", &temp.path().join(format!("{depth:?}")), depth).await;
        let first = drawn(&mut app, 200, 50);
        app.clock = sameSecond;
        let later = drawn(&mut app, 200, 50);
        // The same picture, the same characters and grounds; some stars changed their light.
        assert_eq!(app.sky.pictures.len(), 1);
        assert!(still(&later) == still(&first));
        let changed: Vec<&str> = first
            .content
            .iter()
            .zip(&later.content)
            .filter(|(before, after)| before.fg != after.fg)
            .map(|(before, _)| before.symbol())
            .collect();
        assert!(changed.len() > 20, "{depth:?}: {}", changed.len());
        assert!(changed.iter().all(|symbol| symbol.chars().all(starry)));
    }
}
#[tokio::test]
async fn twilightUsesAmberAtDuskAndRoseAtDawnOnAnIndexedScreen() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = lobby("en", temp.path(), Depth::Indexed).await;
    // Geneva on 2026-06-21, at 19:40 and 03:35 UTC respectively.
    for (clock, entries, side) in [
        ((|| 1_782_070_800.0) as fn() -> Moment, [94, 137], false),
        (|| 1_782_012_900.0, [95, 138], true),
    ] {
        app.clock = clock;
        let buffer = drawn(&mut app, 110, 38);
        let (horizon, left, right) = horizon(&buffer).expect("A horizon");
        let observed = |rows: std::ops::Range<usize>, columns: std::ops::RangeInclusive<usize>| {
            rows.flat_map(|row| {
                columns
                    .clone()
                    .map(move |column| (column as u16, row as u16))
            })
            .filter(|position| entries.map(Color::Indexed).contains(&buffer[*position].bg))
            .count()
        };
        let leftSide = left..=left + 14;
        let rightSide = right - 14..=right;
        let (warm, opposite) = if side {
            (leftSide, rightSide)
        } else {
            (rightSide, leftSide)
        };
        assert!(observed(horizon - 3..horizon, warm) > 0, "{entries:?}");
        assert_eq!(observed(horizon - 3..horizon, opposite), 0);
        assert_eq!(observed(horizon - 15..horizon - 11, left..=right), 0);
    }
}
#[tokio::test]
async fn coloursFollowTheDepthAndAPictureIsKeptUntilTheSkyMoved() {
    let temp = tempfile::tempdir().unwrap();
    // Full depth: 24-bit colours, a new picture each second, the same picture within one.
    let mut app = lobby("en", temp.path(), Depth::Full).await;
    app.clock = fullMoon;
    let first = drawn(&mut app, 80, 30);
    let (row, left, right) = horizon(&first).expect("A horizon");
    let top = row as u16 - 12;
    let sky = |buffer: &Buffer| -> Vec<(Color, Color)> {
        (top..row as u16)
            .flat_map(|y| (left as u16..=right as u16).map(move |x| (x, y)))
            .map(|place| (buffer[place].fg, buffer[place].bg))
            .collect()
    };
    assert!(
        sky(&first)
            .iter()
            .all(|(_, ground)| matches!(ground, Color::Rgb(..)))
    );
    // The Moon is gold on a ground of many blues.
    let golden = |colour: &Color| matches!(colour, Color::Rgb(red, _, blue) if *red > 180 && *red > blue + 40);
    assert!(
        sky(&first)
            .iter()
            .filter(|(_, ground)| golden(ground))
            .count()
            >= 8
    );
    let mut blues: Vec<_> = sky(&first)
        .into_iter()
        .map(|(_, ground)| format!("{ground:?}"))
        .collect();
    blues.sort();
    blues.dedup();
    assert!(blues.len() > 100, "{} grounds", blues.len());
    assert_eq!(app.sky.pictures.len(), 1);
    assert!(sky(&drawn(&mut app, 80, 30)) == sky(&first));
    assert_eq!(app.sky.pictures.len(), 1);
    app.clock = afterFullMoon;
    assert!(sky(&drawn(&mut app, 80, 30)) != sky(&first));
    assert_eq!(app.sky.pictures.len(), 1);
    // Indexed depth: quiet night entries with gold highlights, one picture a minute.
    let mut app = lobby("en", &temp.path().join("indexed"), Depth::Indexed).await;
    app.clock = fullMoon;
    let first = drawn(&mut app, 80, 30);
    let entries = |buffer: &Buffer| -> Vec<u8> {
        let mut entries: Vec<u8> = sky(buffer)
            .into_iter()
            .flat_map(|(fore, ground)| [fore, ground])
            .map(|colour| match colour {
                Color::Indexed(entry) => entry,
                other => panic!("{other:?} is not a palette entry"),
            })
            .collect();
        entries.sort_unstable();
        entries.dedup();
        entries
    };
    let used = entries(&first);
    assert!(
        used.iter().all(|entry| [
            94, 95, 137, 138, 180, 223, 230, 234, 235, 236, 237, 238, 254
        ]
        .contains(entry)),
        "{used:?}"
    );
    assert!(used.contains(&234) && used.contains(&223), "{used:?}");
    // The picture stays for the minute: its characters and grounds are the same seconds later.
    app.clock = afterFullMoon;
    assert!(still(&drawn(&mut app, 80, 30)) == still(&first));
    assert_eq!(app.sky.pictures.len(), 1);
    let mut app = lobby("en", &temp.path().join("minute"), Depth::Indexed).await;
    let first = drawn(&mut app, 80, 30);
    app.clock = sameMinute;
    assert!(still(&drawn(&mut app, 80, 30)) == still(&first));
}
#[tokio::test]
async fn theInterfaceOpensOnTheLobbyUnlessASessionIsNamed() {
    let temp = tempfile::tempdir().unwrap();
    let said =
        serde_json::json!([{"id":"m1","role":"user","blocks":[{"kind":"text","text":"read it"}]}]);
    // The saved layout shows a Session in its focused pane, as the interface was left.
    let directory = temp.path().join("left");
    {
        let mut app = lobby("en", &directory, Depth::Full).await;
        open(&mut app, said.clone());
        app.workbenchChanged().unwrap();
        app.saveLayout().unwrap();
        assert_eq!(horizon(&drawn(&mut app, 100, 30)), None);
    }
    // Opened without naming a Session: the lobby, with the sky at its top and no dialog over it.
    let mut app = lobby("en", &directory, Depth::Full).await;
    assert_eq!(app.viewing(), Some("s"));
    app.enter(None);
    app.workbenchChanged().unwrap();
    assert_eq!((app.viewing(), app.session.as_deref()), (None, None));
    // The Session the interface was left in is the one a dot returns to.
    assert_eq!(app.dotSession().unwrap(), "s");
    let buffer = drawn(&mut app, 100, 30);
    let (row, first, last) = horizon(&buffer).expect("A horizon");
    assert_eq!((first, last), (0, 99));
    let text = rows(&buffer);
    assert_eq!(text[row + 2].trim(), "Attention");
    assert!(!text.iter().any(|line| line.contains("read it")));
    // A named Session shows in the focused pane.
    let mut app = lobby("en", &temp.path().join("named"), Depth::Full).await;
    app.enter(Some("s"));
    assert_eq!(app.viewing(), Some("s"));
    // An interface opened for the first time is on the lobby as well.
    let mut app = lobby("en", &temp.path().join("first"), Depth::Full).await;
    app.enter(None);
    assert_eq!(app.viewing(), None);
    assert!(horizon(&drawn(&mut app, 100, 30)).is_some());
}
#[tokio::test]
async fn theLobbyNamesTheCommandThatReturnsToTheSessionSelectedLast() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = lobby("en", temp.path(), Depth::Full).await;
    let returning = app.locale.t(M::TuiReturnHelp);
    // No Session was selected on this Host: nothing to return to.
    assert!(
        !rows(&drawn(&mut app, 100, 30))
            .iter()
            .any(|line| line.contains(&returning))
    );
    assert_eq!(app.dotSession().unwrap_err().code, "argument.session");
    let (before, _, _) = horizon(&drawn(&mut app, 100, 30)).expect("A horizon");
    // One was: the lobby names the command under how to open a Session, and the sky gives it a row.
    app.lastSession = Some("earlier".into());
    let buffer = drawn(&mut app, 100, 30);
    let (row, _, _) = horizon(&buffer).expect("A horizon");
    assert_eq!(row + 1, before);
    let text = rows(&buffer);
    assert!(text[row + 5].contains("F2"));
    assert_eq!(text[row + 6].trim(), returning);
    assert_eq!(app.dotSession().unwrap(), "earlier");
    // With a Session shown the dot names that one.
    open(&mut app, serde_json::json!([]));
    assert_eq!(app.dotSession().unwrap(), "s");
}
#[tokio::test]
async fn herdrIsToldBlockedForWhatNeedsThePersonWorkingForAnActiveRunAndIdleOtherwise() {
    use crate::terminal::herdr::{State, standing};
    let temp = tempfile::tempdir().unwrap();
    let mut app = lobby("en", temp.path(), Depth::Full).await;
    let told = standing(&app);
    assert_eq!(
        (told.state, told.message, told.session),
        (State::Idle, None, None)
    );
    // A Session without an active Run is idle; a completion in the list does not block.
    open(&mut app, serde_json::json!([]));
    let completed = serde_json::json!({"id":"completed:s","sequence":"1","kind":"completed","subject":{"kind":"run","sessionId":"s","runId":"r"},"reason":"run.completed","sessionSequence":"4","createdAt":"2026-11-13T00:00:00Z"});
    app.attention
        .push(serde_json::from_value(completed).unwrap());
    let told = standing(&app);
    assert_eq!(
        (told.state, told.session.as_deref()),
        (State::Idle, Some("s"))
    );
    // An active Run of the selected Session.
    let session = app.snapshot().unwrap()["session"].clone();
    let running = serde_json::json!({"session":session,"cursor":"1","messages":[],"runs":[{"id":"r","sessionId":"s","state":"running","createdAt":"2026-12-06T01:10:00.000Z"}],"approvals":[]});
    app.admit(running, "s").unwrap();
    assert_eq!(standing(&app).state, State::Working);
    // An approval in the attention list needs the person, whatever runs.
    let approval = serde_json::json!({"id":"approval:a","sequence":"2","kind":"approval","subject":{"kind":"approval","sessionId":"other","approvalId":"a"},"reason":"exec","sessionSequence":"5","createdAt":"2026-11-13T00:00:00Z"});
    app.attention
        .push(serde_json::from_value(approval).unwrap());
    let told = standing(&app);
    assert_eq!(told.state, State::Blocked);
    assert_eq!(told.message.as_deref(), Some("Approval · other · exec"));
}
#[tokio::test]
async fn theStageStandsInFrontOfTheSkyAndTheHorizonLineRunsUnderIt() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = lobby("en", temp.path(), Depth::Full).await;
    app.clock = sameMinute;
    // Without a seed the sky is shown alone.
    let bare = drawn(&mut app, 110, 35);
    app.stageLimits.maxObjects = 0;
    app.stageSeed = Some(7);
    assert_eq!(drawn(&mut app, 110, 35), bare);
    app.stageLimits = crate::sky::stage::Limits::default();
    let staged = (0..40u64)
        .find_map(|seed| {
            app.stageSeed = Some(seed);
            let buffer = drawn(&mut app, 110, 35);
            (buffer != bare).then_some(buffer)
        })
        .expect("A seed whose lots put something on the stage");
    assert_eq!(horizon(&staged), horizon(&bare));
    // The stage changes cells of the picture alone, and none of them holds text.
    let (line, _, _) = horizon(&bare).expect("A horizon");
    let cells = bare.content.iter().zip(staged.content.iter()).enumerate();
    for (index, (_, stage)) in cells.filter(|(_, (sky, stage))| sky != stage) {
        assert!((2..=line).contains(&(index / 110)));
        let glyph = stage.symbol().chars().next().unwrap();
        assert!(
            matches!(glyph, ' ' | '▁' | '\u{2580}'..='\u{259F}' | '\u{2801}'..='\u{28FF}'),
            "{glyph}"
        );
    }
}
