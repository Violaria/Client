//! What the keyboard, the mouse and the clipboard send to the interface.
use super::*;
use futures_util::FutureExt;

impl App {
    /// Takes an event, with those already waiting behind it where they may belong together;
    /// returns whether the interface ends.
    pub(super) fn Receive(&mut self, Event: Event, Waiting: &mut EventStream) -> bool {
        if !cfg!(windows) {
            return self.Handle(Event);
        }
        let mut Events = vec![Event];
        // An event the stream cannot read is met again by the next wait for one.
        while let Some(Some(Ok(Next))) = Waiting.next().now_or_never() {
            Events.push(Next);
        }
        JoinPastes(Events)
            .into_iter()
            .any(|Event| self.Handle(Event))
    }
    fn Handle(&mut self, Event: Event) -> bool {
        let Outcome = match Event {
            Event::Key(Key) => self.Key(Key),
            Event::Paste(Text) => self.Paste(&Text).map(|()| false),
            Event::Mouse(Mouse) if matches!(self.Dialog, Dialog::None) => {
                self.Mouse(Mouse).map(|()| false)
            }
            _ => Ok(false),
        };
        match Outcome {
            Ok(Ends) => Ends,
            Err(Error) => {
                self.Report(Error);
                false
            }
        }
    }
    fn Paste(&mut self, Text: &str) -> Result<()> {
        self.PasteUntil = Some(Instant::now() + Duration::from_millis(200));
        match self.Dialog {
            Dialog::GatewaySecret => self.SecretPaste(Text)?,
            Dialog::Dialogue(_) => self.DialoguePaste(Text),
            Dialog::Terminal => self.TerminalPaste(Text)?,
            Dialog::Menu => {
                if self.MenuQuery.len() + Text.len() <= 256 && !Text.chars().any(char::is_control) {
                    self.MenuQuery.push_str(Text);
                    self.MenuSelection = None;
                }
            }
            Dialog::Sessions => {
                if self.SessionQuery.len() + Text.len() <= 256
                    && !Text.chars().any(char::is_control)
                {
                    self.SessionQuery.push_str(Text);
                    self.Selected = 0;
                }
            }
            Dialog::None => {
                self.MenuSelection = None;
                self.HideSuggestions = true;
                if !self.Editor.Insert(Text) {
                    return Err(Failure::New("Terminal.Limit", "Paste too large"));
                }
                self.Persist()?;
                self.Notice = self.Locale.T(M::TuiPaste);
            }
            _ => {}
        }
        Ok(())
    }
    fn Mouse(&mut self, Mouse: crossterm::event::MouseEvent) -> Result<()> {
        match Mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => self.Click(Mouse.column, Mouse.row)?,
            MouseEventKind::Drag(MouseButton::Left) => self.Drag(Mouse.column),
            MouseEventKind::Up(MouseButton::Left) => self.Release(),
            MouseEventKind::ScrollUp if self.OverviewFocused() => {
                self.OverviewScroll = self.OverviewScroll.saturating_sub(3)
            }
            MouseEventKind::ScrollDown if self.OverviewFocused() => {
                self.OverviewScroll = self.OverviewScroll.saturating_add(3)
            }
            MouseEventKind::ScrollUp => self.Scroll = self.Scroll.saturating_add(3),
            MouseEventKind::ScrollDown => self.Scroll = self.Scroll.saturating_sub(3),
            _ => {}
        }
        Ok(())
    }
}

/// The text a key types, if it types any.
fn Typed(Event: &Event) -> Option<char> {
    let Event::Key(Key) = Event else { return None };
    let Plain = (Key.modifiers - KeyModifiers::SHIFT).is_empty();
    match Key.code {
        KeyCode::Char(Letter) if Plain => Some(Letter),
        KeyCode::Enter if Key.modifiers.is_empty() => Some('\n'),
        KeyCode::Tab if Key.modifiers.is_empty() => Some('\t'),
        _ => None,
    }
}
/// A Windows console types a paste key by key. Text that waited together and goes on after
/// the end of a line, or is longer than anyone types at once, was pasted.
fn JoinPastes(Events: Vec<Event>) -> Vec<Event> {
    const TypedLimit: usize = 32;
    let mut Joined = Vec::new();
    let mut Run = Vec::new();
    let Settle = |Run: &mut Vec<Event>, Joined: &mut Vec<Event>| {
        let Text: String = Run.iter().filter_map(Typed).collect();
        if Text.trim_end_matches('\n').contains('\n') || Text.chars().count() > TypedLimit {
            Run.clear();
            Joined.push(Event::Paste(Text));
        } else {
            Joined.append(Run);
        }
    };
    for Event in Events {
        // A key that is let go types nothing and does not end the text.
        if matches!(&Event, Event::Key(Key) if Key.kind != KeyEventKind::Press) {
            continue;
        }
        if Typed(&Event).is_none() {
            Settle(&mut Run, &mut Joined);
            Joined.push(Event);
        } else {
            Run.push(Event);
        }
    }
    Settle(&mut Run, &mut Joined);
    Joined
}

#[cfg(test)]
mod Tests {
    use super::*;
    fn Keys(Text: &str) -> Vec<Event> {
        let Key = |Letter| match Letter {
            '\n' => KeyCode::Enter,
            Letter => KeyCode::Char(Letter),
        };
        Text.chars()
            .map(|Letter| Event::Key(KeyEvent::new(Key(Letter), KeyModifiers::NONE)))
            .collect()
    }
    #[test]
    fn KeysOfAPasteBecomeOneText() {
        for Text in ["first\nsecond", "\n\nx", "a\nb\n", &"long ".repeat(10)] {
            assert_eq!(
                JoinPastes(Keys(Text)),
                [Event::Paste(Text.into())],
                "{Text}"
            );
        }
        for Text in ["", "\n", "fast\n", "中文输入"] {
            assert_eq!(JoinPastes(Keys(Text)), Keys(Text), "{Text}");
        }
        let Quit = Event::Key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL));
        let mut Events = Keys("a\nb");
        Events.push(Quit.clone());
        assert_eq!(JoinPastes(Events), [Event::Paste("a\nb".into()), Quit]);
    }
}
