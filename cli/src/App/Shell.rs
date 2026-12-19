//! Shells on devices from this terminal: open one, attach to one, list them.
use crate::{
    Device, Locale,
    Messages::Message as M,
    Output,
    Present::{Dim, Plain, Role, Span, Text},
    Registry::{Operation, PathValue::Identifier},
    Transport::{Client, Failure, Result},
};
use ArmillaryProtocol::{DeviceShellList, DeviceShellView, DeviceView, PtyState};
use base64::{Engine, engine::general_purpose::STANDARD};
use crossterm::event::{Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use futures_util::{FutureExt, StreamExt};
use serde_json::{Value, json};
use std::io::{IsTerminal, Write};

/// How long one read waits on the device for output.
const Wait: u64 = 2000;

fn Decoded<T: serde::de::DeserializeOwned>(Value: Value) -> Result<T> {
    serde_json::from_value(Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))
}
async fn Operate(
    Client: &Client,
    Device: &str,
    Shell: &str,
    Body: Value,
) -> Result<DeviceShellView> {
    let Endpoint = Operation::OperateShell.Endpoint(&[
        ("DeviceId", Identifier(Device)),
        ("ShellId", Identifier(Shell)),
    ])?;
    Decoded(Client.Json(&Endpoint, Some(Body), None, None).await?)
}
async fn Listed(Client: &Client, Device: &str) -> Result<DeviceShellList> {
    let Endpoint = Operation::ListShells.Endpoint(&[("DeviceId", Identifier(Device))])?;
    Decoded(Client.Json(&Endpoint, None, None, None).await?)
}
fn Allows(View: &DeviceView) -> bool {
    View.Online
        && View
            .Capabilities
            .as_ref()
            .and_then(|Capabilities| Capabilities.ShellAccess)
            == Some(true)
}

/// The device a reference names, or this device without one.
async fn Chosen(Client: &Client, Reference: Option<&str>) -> Result<DeviceView> {
    let List = Device::ListDevices(Client).await?;
    let Id = match Reference {
        Some(_) => None,
        None => Device::Identity(Client)?,
    };
    List.Items
        .into_iter()
        .find(|View| match Reference {
            Some(Reference) => {
                View.Id == Reference
                    || View.Name.eq_ignore_ascii_case(Reference)
                    || Reference
                        .strip_prefix('#')
                        .and_then(|Number| Number.parse::<u64>().ok())
                        == Some(View.Number)
            }
            None => Some(&View.Id) == Id.as_ref(),
        })
        .ok_or_else(|| {
            Failure::New(
                "Device.NotFound",
                (match Reference {
                    Some(Explicit) => Explicit,
                    // An unqualified reference has no prefix.
                    None => "",
                })
                .to_owned(),
            )
        })
}

/// Lists the shells of one device, or of every device that allows them.
pub(super) async fn List(
    Client: &Client,
    Locale: &Locale,
    Reference: Option<&str>,
    JsonMode: bool,
) -> Result<()> {
    let Devices = match Reference {
        Some(_) => vec![Chosen(Client, Reference).await?],
        None => Device::ListDevices(Client)
            .await?
            .Items
            .into_iter()
            .filter(Allows)
            .collect(),
    };
    let mut Found = vec![];
    for View in &Devices {
        if let Ok(List) = Listed(Client, &View.Id).await {
            Found.push((View, List.Items));
        }
    }
    if JsonMode {
        Output::Line(json!(Found
            .iter()
            .map(|(View, Items)| json!({"Device": View.Id, "Number": View.Number, "Shells": Items}))
            .collect::<Vec<_>>()));
        return Ok(());
    }
    let mut Text = Text::default();
    for (View, Items) in &Found {
        for Shell in Items {
            let Running = Shell.State == PtyState::Running;
            Text.Row(vec![
                Dim(format!("#{} ", View.Number)),
                Span(&View.Name, Role::Strong),
                Plain(format!("  {}", Shell.Id)),
                Span(
                    format!("  {:?}", Shell.State),
                    if Running { Role::Good } else { Role::Dim },
                ),
                Plain(format!("  {}", Shell.Program)),
                Dim(format!("  {}", Shell.Cwd)),
            ]);
        }
    }
    if Found.iter().all(|(_, Items)| Items.is_empty()) {
        Text.Row(vec![Dim(Locale.T(M::DeviceShellsNone))]);
    }
    Output::Show(&Text);
    Ok(())
}

/// The bytes a key sends to a terminal.
fn Bytes(Key: &KeyEvent) -> Vec<u8> {
    let Control = Key.modifiers.contains(KeyModifiers::CONTROL);
    let Alt = Key.modifiers.contains(KeyModifiers::ALT);
    let mut Sent = match Key.code {
        KeyCode::Char(Character) if Control => {
            let Lower = Character.to_ascii_lowercase();
            match Lower {
                'a'..='z' => vec![Lower as u8 - b'a' + 1],
                ' ' | '@' | '2' => vec![0],
                '[' | '3' => vec![0x1b],
                '\\' | '4' => vec![0x1c],
                ']' | '5' => vec![0x1d],
                '^' | '6' => vec![0x1e],
                '_' | '7' | '/' => vec![0x1f],
                _ => Character.to_string().into_bytes(),
            }
        }
        KeyCode::Char(Character) => Character.to_string().into_bytes(),
        KeyCode::Enter => vec![b'\r'],
        KeyCode::Tab => vec![b'\t'],
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => b"\x1b[A".to_vec(),
        KeyCode::Down => b"\x1b[B".to_vec(),
        KeyCode::Right => b"\x1b[C".to_vec(),
        KeyCode::Left => b"\x1b[D".to_vec(),
        KeyCode::Home => b"\x1b[H".to_vec(),
        KeyCode::End => b"\x1b[F".to_vec(),
        KeyCode::Insert => b"\x1b[2~".to_vec(),
        KeyCode::Delete => b"\x1b[3~".to_vec(),
        KeyCode::PageUp => b"\x1b[5~".to_vec(),
        KeyCode::PageDown => b"\x1b[6~".to_vec(),
        KeyCode::F(Number) => match Number {
            1 => b"\x1bOP".to_vec(),
            2 => b"\x1bOQ".to_vec(),
            3 => b"\x1bOR".to_vec(),
            4 => b"\x1bOS".to_vec(),
            5 => b"\x1b[15~".to_vec(),
            6 => b"\x1b[17~".to_vec(),
            7 => b"\x1b[18~".to_vec(),
            8 => b"\x1b[19~".to_vec(),
            9 => b"\x1b[20~".to_vec(),
            10 => b"\x1b[21~".to_vec(),
            11 => b"\x1b[23~".to_vec(),
            12 => b"\x1b[24~".to_vec(),
            _ => vec![],
        },
        _ => vec![],
    };
    if Alt && !Sent.is_empty() {
        Sent.insert(0, 0x1b);
    }
    Sent
}

/// Leaves raw mode however the shell ends.
struct Raw;
impl Drop for Raw {
    fn drop(&mut self) {
        if crossterm::terminal::disable_raw_mode().is_err() {
            crate::Output::Notice("Terminal restoration failed");
        }
    }
}

fn Size() -> Value {
    let (Columns, Rows) = crossterm::terminal::size().unwrap_or((120, 40));
    json!({"Rows": Rows.clamp(1, 500), "Columns": Columns.clamp(1, 500)})
}

/// Opens a shell on a device, or attaches to one, and works in it until it
/// ends or the operator detaches.
pub(super) async fn Open(
    Client: &Client,
    Locale: &Locale,
    Reference: Option<&str>,
    Cwd: Option<&str>,
    Program: Option<&str>,
    Attach: Option<&str>,
) -> Result<()> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err(Failure::New(
            "Shell.Terminal",
            Locale.T(M::DeviceShellTerminal),
        ));
    }
    let (View, Shell) = match Attach {
        Some(Id) => {
            let Candidates = match Reference {
                Some(_) => vec![Chosen(Client, Reference).await?],
                None => Device::ListDevices(Client)
                    .await?
                    .Items
                    .into_iter()
                    .filter(|View| View.Online)
                    .collect(),
            };
            let mut Found = None;
            for View in Candidates {
                if let Ok(List) = Listed(Client, &View.Id).await
                    && List.Items.iter().any(|Shell| Shell.Id == Id)
                {
                    Found = Some(View);
                    break;
                }
            }
            let View = Found.ok_or_else(|| {
                Failure::New("Shell.NotFound", Locale.T(M::DeviceShellMissing { Id }))
            })?;
            (View, Id.to_owned())
        }
        None => {
            let View = Chosen(Client, Reference).await?;
            let mut Start = json!({"Size": Size()});
            if let Some(Cwd) = Cwd {
                Start["Cwd"] = json!(Cwd);
            }
            if let Some(Program) = Program {
                Start["Program"] = json!(Program);
            }
            let Endpoint = Operation::OpenShell.Endpoint(&[("DeviceId", Identifier(&View.Id))])?;
            let Opened: DeviceShellView =
                Decoded(Client.Json(&Endpoint, Some(Start), None, None).await?)?;
            (View, Opened.Id)
        }
    };
    let Number = View.Number.to_string();
    let mut Shown = Text::default();
    Shown.Row(vec![
        Span(
            Locale.T(M::DeviceShellOpened {
                Id: &Shell,
                Number: &Number,
                Name: &View.Name,
            }),
            Role::Strong,
        ),
        Dim(format!("  {}", Locale.T(M::DeviceShellKeys))),
    ]);
    Output::Show(&Shown);
    let Device = View.Id.clone();
    crossterm::terminal::enable_raw_mode()
        .map_err(|Error| Failure::New("Shell.Terminal", Error.to_string()))?;
    let Guard = Raw;
    let Tag = uuid::Uuid::new_v4().simple().to_string();
    let mut Count = 0u64;
    let mut Key = || {
        Count += 1;
        format!("Cli:{Tag}:{Count}")
    };
    // A new shell takes this terminal's size; an attached one too.
    Operate(
        Client,
        &Device,
        &Shell,
        json!({"Kind": "Resize", "Key": Key(), "Size": Size()}),
    )
    .await?;
    let Reading = async {
        let mut After = "0".to_owned();
        loop {
            match Operate(
                Client,
                &Device,
                &Shell,
                json!({"Kind": "Read", "After": After, "WaitMilliseconds": Wait}),
            )
            .await
            {
                Ok(View) => {
                    let Bytes = STANDARD.decode(&View.Data).map_err(|_| {
                        Failure::New("Protocol.Invalid", "Malformed terminal output")
                    })?;
                    if !Bytes.is_empty() {
                        let mut Out = std::io::stdout().lock();
                        Out.write_all(&Bytes)
                            .and_then(|()| Out.flush())
                            .map_err(|Error| Failure::New("Shell.Output", Error.to_string()))?;
                    }
                    let Moved = View.NextCursor != After;
                    After = View.NextCursor.clone();
                    if View.State != PtyState::Running && !Moved {
                        return Ok(View);
                    }
                }
                Err(Error) if Error.Code == "Shell.NotFound" => return Err(Error),
                Err(_) => tokio::time::sleep(std::time::Duration::from_secs(1)).await,
            }
        }
    };
    enum Leaving {
        Detached,
        Stopped,
    }
    let Typing = async {
        let mut Events = EventStream::new();
        let mut Escaped = false;
        while let Some(Event) = Events.next().await {
            let mut Pending = vec![Event];
            // What came meanwhile goes in the same input.
            while let Some(Some(More)) = Events.next().now_or_never() {
                Pending.push(More);
            }
            let mut Sent = Vec::new();
            for Event in Pending {
                match Event {
                    Ok(Event::Key(Pressed)) if Pressed.kind != KeyEventKind::Release => {
                        let Bytes = Bytes(&Pressed);
                        if Escaped {
                            Escaped = false;
                            match Pressed.code {
                                KeyCode::Char('q') => return Ok(Leaving::Detached),
                                KeyCode::Char('k') => return Ok(Leaving::Stopped),
                                _ => {
                                    Sent.push(0x1d);
                                    Sent.extend(Bytes);
                                }
                            }
                        } else if Bytes == [0x1d] {
                            Escaped = true;
                        } else {
                            Sent.extend(Bytes);
                        }
                    }
                    Ok(Event::Paste(Text)) => Sent.extend(Text.into_bytes()),
                    Ok(Event::Resize(Columns, Rows)) => {
                        Operate(
                            Client,
                            &Device,
                            &Shell,
                            json!({"Kind": "Resize", "Key": Key(),
                                   "Size": {"Rows": Rows.clamp(1, 500), "Columns": Columns.clamp(1, 500)}}),
                        )
                        .await?;
                    }
                    _ => {}
                }
            }
            for Piece in Sent.chunks(4096) {
                Operate(
                    Client,
                    &Device,
                    &Shell,
                    json!({"Kind": "Input", "Key": Key(), "Data": STANDARD.encode(Piece)}),
                )
                .await?;
            }
        }
        Ok::<_, Failure>(Leaving::Detached)
    };
    let Outcome = tokio::select! {
        Ended = Reading => Ok(Ended),
        Left = Typing => Err(Left?),
    };
    drop(Guard);
    Output::Line("");
    match Outcome {
        Ok(Ok(View)) => {
            Output::Line(match View.ExitCode {
                Some(Code) => Locale.T(M::DeviceShellEnded {
                    Code: &Code.to_string(),
                }),
                None => Locale.T(M::DeviceShellStopped),
            });
            Ok(())
        }
        Ok(Err(Error)) => Err(Error),
        Err(Leaving::Detached) => {
            Output::Line(Locale.T(M::DeviceShellDetached { Id: &Shell }));
            Ok(())
        }
        Err(Leaving::Stopped) => {
            Operate(Client, &Device, &Shell, json!({"Kind": "Stop"})).await?;
            Output::Line(Locale.T(M::DeviceShellStopped));
            Ok(())
        }
    }
}
