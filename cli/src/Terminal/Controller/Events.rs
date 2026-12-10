//! What the keyboard, the mouse and the clipboard send to the interface.
use super::*;
use futures_util::FutureExt;

impl App {
    /// Takes an event, with those already waiting behind it where they may belong together;
    /// returns whether the interface ends.
    pub(super) fn receive(&mut self, event: Event, waiting: &mut EventStream) -> bool {
        if !cfg!(windows) {
            return self.handle(event);
        }
        let mut events = vec![event];
        // An event the stream cannot read is met again by the next wait for one.
        while let Some(Some(Ok(next))) = waiting.next().now_or_never() {
            events.push(next);
        }
        joinPastes(events)
            .into_iter()
            .any(|event| self.handle(event))
    }
    fn handle(&mut self, event: Event) -> bool {
        let outcome = match event {
            Event::Key(key) => self.key(key),
            Event::Paste(text) => self.paste(&text).map(|()| false),
            Event::Mouse(mouse) if matches!(self.dialog, Dialog::None) => {
                self.mouse(mouse).map(|()| false)
            }
            _ => Ok(false),
        };
        match outcome {
            Ok(ends) => ends,
            Err(error) => {
                self.report(error);
                false
            }
        }
    }
    fn paste(&mut self, text: &str) -> Result<()> {
        self.pasteUntil = Some(Instant::now() + Duration::from_millis(200));
        match self.dialog {
            Dialog::GatewaySecret => self.secretPaste(text)?,
            Dialog::Dialogue(_) => self.dialoguePaste(text),
            Dialog::Terminal => self.terminalPaste(text)?,
            Dialog::Menu => {
                if self.menuQuery.len() + text.len() <= 256 && !text.chars().any(char::is_control) {
                    self.menuQuery.push_str(text);
                    self.menuSelection = None;
                }
            }
            Dialog::None => {
                self.menuSelection = None;
                self.hideSuggestions = true;
                if !self.editor.insert(text) {
                    return Err(Failure::new("terminal.limit", "Paste too large"));
                }
                self.persist()?;
                self.notice = self.locale.t(M::TuiPaste);
            }
            _ => {}
        }
        Ok(())
    }
    fn mouse(&mut self, mouse: crossterm::event::MouseEvent) -> Result<()> {
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => self.click(mouse.column, mouse.row)?,
            MouseEventKind::ScrollUp => self.scroll = self.scroll.saturating_add(3),
            MouseEventKind::ScrollDown => self.scroll = self.scroll.saturating_sub(3),
            _ => {}
        }
        Ok(())
    }
}

/// The text a key types, if it types any.
fn typed(event: &Event) -> Option<char> {
    let Event::Key(key) = event else { return None };
    let plain = (key.modifiers - KeyModifiers::SHIFT).is_empty();
    match key.code {
        KeyCode::Char(letter) if plain => Some(letter),
        KeyCode::Enter if key.modifiers.is_empty() => Some('\n'),
        KeyCode::Tab if key.modifiers.is_empty() => Some('\t'),
        _ => None,
    }
}
/// A Windows console types a paste key by key. Text that waited together and goes on after
/// the end of a line, or is longer than anyone types at once, was pasted.
fn joinPastes(events: Vec<Event>) -> Vec<Event> {
    const TYPED: usize = 32;
    let mut joined = Vec::new();
    let mut run = Vec::new();
    let settle = |run: &mut Vec<Event>, joined: &mut Vec<Event>| {
        let text: String = run.iter().filter_map(typed).collect();
        if text.trim_end_matches('\n').contains('\n') || text.chars().count() > TYPED {
            run.clear();
            joined.push(Event::Paste(text));
        } else {
            joined.append(run);
        }
    };
    for event in events {
        // A key that is let go types nothing and does not end the text.
        if matches!(&event, Event::Key(key) if key.kind != KeyEventKind::Press) {
            continue;
        }
        if typed(&event).is_none() {
            settle(&mut run, &mut joined);
            joined.push(event);
        } else {
            run.push(event);
        }
    }
    settle(&mut run, &mut joined);
    joined
}

#[cfg(test)]
mod Tests {
    use super::*;
    fn keys(text: &str) -> Vec<Event> {
        let key = |letter| match letter {
            '\n' => KeyCode::Enter,
            letter => KeyCode::Char(letter),
        };
        text.chars()
            .map(|letter| Event::Key(KeyEvent::new(key(letter), KeyModifiers::NONE)))
            .collect()
    }
    #[test]
    fn keysOfAPasteBecomeOneText() {
        for text in ["first\nsecond", "\n\nx", "a\nb\n", &"long ".repeat(10)] {
            assert_eq!(
                joinPastes(keys(text)),
                [Event::Paste(text.into())],
                "{text}"
            );
        }
        for text in ["", "\n", "fast\n", "中文输入"] {
            assert_eq!(joinPastes(keys(text)), keys(text), "{text}");
        }
        let quit = Event::Key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL));
        let mut events = keys("a\nb");
        events.push(quit.clone());
        assert_eq!(joinPastes(events), [Event::Paste("a\nb".into()), quit]);
    }
}
