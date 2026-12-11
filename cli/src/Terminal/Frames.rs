//! What the interface draws reaches the terminal a whole frame at a time, with
//! the cursor hidden until the frame is complete. A cursor shown while cells are
//! written follows them over the picture.
use super::IoError;
use crate::Transport::Result;
use std::{
    cell::RefCell,
    io::{self, Write},
    rc::Rc,
};

const Show: &[u8] = b"\x1b[?25h";
const Hide: &[u8] = b"\x1b[?25l";
/// The terminal shows what stands between the two at once.
const Begin: &[u8] = b"\x1b[?2026h";
const End: &[u8] = b"\x1b[?2026l";

/// Holds what is drawn until the frame is complete.
#[derive(Clone, Default)]
pub(super) struct Held(Rc<RefCell<Vec<u8>>>);
impl Write for Held {
    fn write(&mut self, Bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(Bytes);
        Ok(Bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The frames on their way to the terminal.
#[derive(Default)]
pub(super) struct Frames {
    Held: Held,
    Last: Vec<u8>,
}
impl Frames {
    pub fn Writer(&self) -> Held {
        self.Held.clone()
    }
    /// Writes the frame held, unless it repeats the one before it.
    pub fn Present(&mut self) -> Result<()> {
        let Frame = self.Held.0.take();
        if Frame == self.Last {
            return Ok(());
        }
        let mut Output = io::stdout().lock();
        Output.write_all(&Bracketed(&Frame)).map_err(IoError)?;
        Output.flush().map_err(IoError)?;
        self.Last = Frame;
        Ok(())
    }
}
/// The frame as one change, its cursor shown at the end where it shows one.
fn Bracketed(Frame: &[u8]) -> Vec<u8> {
    let mut Output = [Begin, Hide].concat();
    let mut Shown = false;
    let mut Rest = Frame;
    while !Rest.is_empty() {
        if let Some(After) = Rest.strip_prefix(Show) {
            Shown = true;
            Rest = After;
        } else {
            Output.push(Rest[0]);
            Rest = &Rest[1..];
        }
    }
    if Shown {
        Output.extend_from_slice(Show);
    }
    Output.extend_from_slice(End);
    Output
}

#[cfg(test)]
mod Tests {
    use super::*;
    use ratatui::{Terminal, TerminalOptions, Viewport, backend::CrosstermBackend, layout::Rect};
    #[test]
    fn TheCursorIsHiddenUntilTheFrameIsComplete() {
        let Frames = Frames::default();
        let mut Terminal = Terminal::with_options(
            CrosstermBackend::new(Frames.Writer()),
            TerminalOptions {
                viewport: Viewport::Fixed(Rect::new(0, 0, 20, 4)),
            },
        )
        .unwrap();
        Terminal
            .draw(|Frame| {
                Frame.render_widget("Stars", Frame.area());
                Frame.set_cursor_position((3, 2));
            })
            .unwrap();
        let Written = Bracketed(&Frames.Held.0.take());
        let Text = String::from_utf8(Written).unwrap();
        assert!(Text.starts_with("\u{1b}[?2026h\u{1b}[?25l"));
        assert!(Text.ends_with("\u{1b}[3;4H\u{1b}[?25h\u{1b}[?2026l"));
        assert_eq!(Text.matches("\u{1b}[?25h").count(), 1);
    }
}
