//! The shells of this device, through the calls a Host sends it.
//! Shells live in one registry per process and a refused call ends them all,
//! so the tests run one at a time.
use ArmillaryClientCore::DeviceShells;
use ArmillaryProtocol::{DeviceReply, DeviceShellView, PtySize, PtyState, ToolCall};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

const Retained: u64 = 1 << 20;
const Page: usize = 64 << 10;

fn Serial() -> MutexGuard<'static, ()> {
    static Held: Mutex<()> = Mutex::new(());
    Held.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn Perform(Shell: &str, Operation: Value, Allowed: bool) -> DeviceReply {
    let Call = ToolCall {
        Id: format!("{Shell}-call"),
        Name: "Shell".into(),
        Arguments: json!({"Shell": Shell, "Operation": Operation}),
    };
    DeviceShells::Perform(Some(Call), Allowed).await
}
fn Shown(Reply: DeviceReply) -> DeviceShellView {
    assert!(Reply.Fault.is_none(), "{Reply:?}");
    Reply.Shell.expect("shell view")
}
fn Refused(Reply: &DeviceReply) -> &str {
    &Reply.Fault.as_ref().expect("fault").Code
}
async fn Open(Shell: &str, Directory: &std::path::Path) -> DeviceShellView {
    Shown(
        Perform(
            Shell,
            json!({"Kind": "Open", "Program": "/bin/sh", "Cwd": Directory, "Size": {"Rows": 24, "Columns": 80}}),
            true,
        )
        .await,
    )
}
async fn Input(Shell: &str, Key: &str, Text: &str) -> DeviceReply {
    Perform(
        Shell,
        json!({"Kind": "Input", "Key": Key, "Data": STANDARD.encode(Text)}),
        true,
    )
    .await
}
async fn Read(Shell: &str, After: u64) -> DeviceReply {
    Perform(
        Shell,
        json!({"Kind": "Read", "After": After.to_string(), "WaitMilliseconds": 500}),
        true,
    )
    .await
}
fn Bytes(View: &DeviceShellView) -> Vec<u8> {
    STANDARD.decode(&View.Data).unwrap()
}
fn Cursor(Text: &str) -> u64 {
    Text.parse().unwrap()
}
/// All output from the start, read page by page until `until` holds.
async fn Output(Shell: &str, Until: impl Fn(&str, &DeviceShellView) -> bool) -> String {
    let Deadline = Instant::now() + Duration::from_secs(15);
    let (mut Text, mut After) = (Vec::new(), 0);
    loop {
        let View = Shown(Read(Shell, After).await);
        assert_eq!(Cursor(&View.FirstCursor), After);
        Text.extend(Bytes(&View));
        After = Cursor(&View.NextCursor);
        let Seen = String::from_utf8_lossy(&Text).into_owned();
        if Until(&Seen, &View) {
            return Seen;
        }
        assert!(Instant::now() < Deadline, "{Shell} never showed it: {Seen}");
    }
}
async fn Ended(Shell: &str) -> DeviceShellView {
    let Deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let View = Shown(
            Perform(
                Shell,
                json!({"Kind": "Read", "After": "0", "WaitMilliseconds": 0}),
                true,
            )
            .await,
        );
        if View.State != PtyState::Running {
            return View;
        }
        assert!(Instant::now() < Deadline, "{Shell} still runs");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
async fn Listed(Allowed: bool) -> Vec<DeviceShellView> {
    let Reply = Perform("any", json!({"Kind": "List"}), Allowed).await;
    assert!(Reply.Fault.is_none(), "{Reply:?}");
    Reply.Shells.expect("shell list").Items
}

#[tokio::test]
async fn AShellThatExitsKeepsItsExitCodeAndOutput() {
    let _Serial = Serial();
    let Directory = tempfile::tempdir().unwrap();
    let Opened = Open("exit-shell", Directory.path()).await;
    assert_eq!(Opened.State, PtyState::Running);
    assert_eq!(Opened.Program, "/bin/sh");
    assert_eq!(Opened.Cwd, Directory.path().to_str().unwrap());
    assert_eq!(
        Opened.Size,
        PtySize {
            Rows: 24,
            Columns: 80
        }
    );
    assert!(Opened.Data.is_empty());
    assert_eq!(Opened.FirstCursor, Opened.NextCursor);
    // Opening the same ID again answers the shell that runs.
    let Again = Open("exit-shell", Directory.path()).await;
    assert_eq!(Again.StartedAt, Opened.StartedAt);

    Shown(Input("exit-shell", "first", "echo mark-$((40+2)); pwd\n").await);
    Output("exit-shell", |Text, _| Text.contains("mark-42")).await;
    Shown(Input("exit-shell", "second", "exit 3\n").await);
    let Exited = Ended("exit-shell").await;
    assert_eq!(Exited.State, PtyState::Exited);
    assert_eq!(Exited.ExitCode, Some(3));

    // The ended shell stays listed and readable; it takes no more input.
    assert!(
        Listed(true)
            .await
            .iter()
            .any(|Shell| Shell.Id == "exit-shell")
    );
    let Text = Output("exit-shell", |_, View| View.Data.is_empty()).await;
    assert!(Text.contains("mark-42"));
    assert!(Text.contains(Directory.path().to_str().unwrap()));
    assert_eq!(
        Refused(&Input("exit-shell", "third", "echo late\n").await),
        "Pty.Ended"
    );
    let Stopped = Shown(Perform("exit-shell", json!({"Kind": "Stop"}), true).await);
    assert_eq!(Stopped.State, PtyState::Exited);
    assert_eq!(Stopped.ExitCode, Some(3));
}

#[tokio::test]
async fn ReadsPageTheLastMebibyteByCursor() {
    let _Serial = Serial();
    let Directory = tempfile::tempdir().unwrap();
    Open("paged-shell", Directory.path()).await;
    Shown(
        Input(
            "paged-shell",
            "fill",
            "head -c 1500000 /dev/zero | tr '\\0' a; exit 0\n",
        )
        .await,
    );
    assert_eq!(Ended("paged-shell").await.State, PtyState::Exited);
    // Output written just before the end has arrived by now.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let Next = Cursor(
        &Listed(true)
            .await
            .into_iter()
            .find(|Shell| Shell.Id == "paged-shell")
            .unwrap()
            .NextCursor,
    );
    assert!(Next > 1_500_000, "{Next}");
    let First = Next - Retained;

    // A cursor before the output held starts at the first byte held.
    let Oldest = Shown(Read("paged-shell", 0).await);
    assert!(Oldest.Gap);
    assert_eq!(Cursor(&Oldest.FirstCursor), First);
    assert_eq!(Bytes(&Oldest).len(), Page);
    assert_eq!(Cursor(&Oldest.NextCursor), First + Page as u64);
    let Following = Shown(Read("paged-shell", Cursor(&Oldest.NextCursor)).await);
    assert!(!Following.Gap);
    assert_eq!(Following.FirstCursor, Oldest.NextCursor);
    assert_eq!(Bytes(&Following).len(), Page);
    // The rest, page by page, up to the end.
    let mut After = Cursor(&Following.NextCursor);
    let mut Pages = 2;
    while After < Next {
        let View = Shown(Read("paged-shell", After).await);
        assert!(Bytes(&View).len() <= Page);
        After = Cursor(&View.NextCursor);
        Pages += 1;
    }
    assert_eq!(After, Next);
    assert_eq!(Pages, Retained as usize / Page);
    let Last = Shown(Read("paged-shell", Next).await);
    assert!(Last.Data.is_empty());
    assert_eq!(Cursor(&Last.NextCursor), Next);
    assert_eq!(Refused(&Read("paged-shell", Next + 1).await), "Pty.Cursor");
    assert_eq!(
        Refused(
            &Perform(
                "paged-shell",
                json!({"Kind": "Read", "After": "start", "WaitMilliseconds": 0}),
                true,
            )
            .await
        ),
        "Pty.Cursor"
    );
}

#[tokio::test]
async fn AnInputKeyIsWrittenOnceAmongTheLast256() {
    let _Serial = Serial();
    let Directory = tempfile::tempdir().unwrap();
    Open("keyed-shell", Directory.path()).await;
    let Count = |Text: &str| Text.matches("dup-21").count();
    let Sent = "echo dup-$((20+1))\n";
    assert_eq!(Shown(Input("keyed-shell", "same", Sent).await).Applied, 1);
    assert_eq!(Shown(Input("keyed-shell", "same", Sent).await).Applied, 1);
    Output("keyed-shell", |Text, _| Count(Text) >= 1).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let Text = Output("keyed-shell", |_, View| View.Data.is_empty()).await;
    assert_eq!(Count(&Text), 1, "{Text}");

    for Number in 0..256 {
        Shown(Input("keyed-shell", &format!("other-{Number}"), "").await);
    }
    // The first key has left the last 256; a later one is still known.
    assert_eq!(
        Shown(Input("keyed-shell", "other-10", Sent).await).Applied,
        257
    );
    assert_eq!(Shown(Input("keyed-shell", "same", Sent).await).Applied, 258);
    Output("keyed-shell", |Text, _| Count(Text) >= 2).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let Text = Output("keyed-shell", |_, View| View.Data.is_empty()).await;
    assert_eq!(Count(&Text), 2, "{Text}");
    Shown(Perform("keyed-shell", json!({"Kind": "Stop"}), true).await);
}

#[tokio::test]
async fn ResizeChangesTheTerminalOncePerKey() {
    let _Serial = Serial();
    let Directory = tempfile::tempdir().unwrap();
    Open("sized-shell", Directory.path()).await;
    let Resize = |Key: &'static str, Rows: u64, Columns: u64| {
        Perform(
            "sized-shell",
            json!({"Kind": "Resize", "Key": Key, "Size": {"Rows": Rows, "Columns": Columns}}),
            true,
        )
    };
    let Resized = Shown(Resize("tall", 40, 100).await);
    assert_eq!(
        Resized.Size,
        PtySize {
            Rows: 40,
            Columns: 100
        }
    );
    assert_eq!(Resized.Applied, 1);
    let Repeated = Shown(Resize("tall", 50, 120).await);
    assert_eq!(Repeated.Size, Resized.Size);
    assert_eq!(Repeated.Applied, 1);
    Shown(Input("sized-shell", "size", "stty size\n").await);
    Output("sized-shell", |Text, _| Text.contains("40 100")).await;
    let Narrow = Shown(Resize("narrow", 30, 90).await);
    assert_eq!(
        Narrow.Size,
        PtySize {
            Rows: 30,
            Columns: 90
        }
    );
    Shown(Input("sized-shell", "size-again", "stty size\n").await);
    Output("sized-shell", |Text, _| Text.contains("30 90")).await;
    Shown(Perform("sized-shell", json!({"Kind": "Stop"}), true).await);
}

#[tokio::test]
async fn AStoppedShellIsCancelledAndStaysReadable() {
    let _Serial = Serial();
    let Directory = tempfile::tempdir().unwrap();
    Open("stopped-shell", Directory.path()).await;
    Shown(Input("stopped-shell", "mark", "echo before-$((1+2))\n").await);
    Output("stopped-shell", |Text, _| Text.contains("before-3")).await;
    let Stopped = Shown(Perform("stopped-shell", json!({"Kind": "Stop"}), true).await);
    assert_eq!(Stopped.State, PtyState::Cancelled);
    assert_eq!(Stopped.ExitCode, None);
    // The shell's own end, which follows, leaves it cancelled.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let Later = Ended("stopped-shell").await;
    assert_eq!(Later.State, PtyState::Cancelled);
    assert!(String::from_utf8_lossy(&Bytes(&Later)).contains("before-3"));
    assert_eq!(
        Refused(&Input("stopped-shell", "after", "echo after\n").await),
        "Pty.Ended"
    );
    assert_eq!(Refused(&Read("absent-shell", 0).await), "Shell.NotFound");
    assert_eq!(
        Refused(&Perform("absent-shell", json!({"Kind": "Stop"}), true).await),
        "Shell.NotFound"
    );
}

#[tokio::test]
async fn WithoutShellAccessOnlyReadsAndListsAreAnsweredAndShellsEnd() {
    let _Serial = Serial();
    let Directory = tempfile::tempdir().unwrap();
    Open("closed-first", Directory.path()).await;
    Open("closed-second", Directory.path()).await;
    let Refusal = Perform(
        "closed-third",
        json!({"Kind": "Open", "Program": "/bin/sh", "Size": {"Rows": 24, "Columns": 80}}),
        false,
    )
    .await;
    assert_eq!(Refused(&Refusal), "Shell.Disabled");
    let Held = Listed(false).await;
    assert!(Held.iter().all(|Shell| Shell.Id != "closed-third"));
    for Id in ["closed-first", "closed-second"] {
        let Shell = Held.iter().find(|Shell| Shell.Id == Id).unwrap();
        assert_eq!(Shell.State, PtyState::Cancelled, "{Id}");
        let Read = Shown(
            Perform(
                Id,
                json!({"Kind": "Read", "After": "0", "WaitMilliseconds": 0}),
                false,
            )
            .await,
        );
        assert_eq!(Read.State, PtyState::Cancelled);
    }
    for Operation in [
        json!({"Kind": "Input", "Key": "late", "Data": STANDARD.encode("echo late\n")}),
        json!({"Kind": "Resize", "Key": "late", "Size": {"Rows": 10, "Columns": 10}}),
        json!({"Kind": "Stop"}),
    ] {
        assert_eq!(
            Refused(&Perform("closed-first", Operation, false).await),
            "Shell.Disabled"
        );
    }
}
