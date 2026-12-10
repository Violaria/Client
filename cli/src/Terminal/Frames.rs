//! What the interface draws reaches the terminal a whole frame at a time, with
//! the cursor hidden until the frame is complete. A cursor shown while cells are
//! written follows them over the picture.
use super::ioError;
use crate::Transport::Result;
use std::{
    cell::RefCell,
    io::{self, Write},
    rc::Rc,
};

const SHOW: &[u8] = b"\x1b[?25h";
const HIDE: &[u8] = b"\x1b[?25l";
/// The terminal shows what stands between the two at once.
const BEGIN: &[u8] = b"\x1b[?2026h";
const END: &[u8] = b"\x1b[?2026l";

/// Holds what is drawn until the frame is complete.
#[derive(Clone, Default)]
pub(super) struct Held(Rc<RefCell<Vec<u8>>>);
impl Write for Held {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The frames on their way to the terminal.
#[derive(Default)]
pub(super) struct Frames {
    held: Held,
    last: Vec<u8>,
}
impl Frames {
    pub fn writer(&self) -> Held {
        self.held.clone()
    }
    /// Writes the frame held, unless it repeats the one before it.
    pub fn present(&mut self) -> Result<()> {
        let frame = self.held.0.take();
        if frame == self.last {
            return Ok(());
        }
        let mut output = io::stdout().lock();
        output.write_all(&bracketed(&frame)).map_err(ioError)?;
        output.flush().map_err(ioError)?;
        self.last = frame;
        Ok(())
    }
}
/// The frame as one change, its cursor shown at the end where it shows one.
fn bracketed(frame: &[u8]) -> Vec<u8> {
    let mut output = [BEGIN, HIDE].concat();
    let mut shown = false;
    let mut rest = frame;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix(SHOW) {
            shown = true;
            rest = after;
        } else {
            output.push(rest[0]);
            rest = &rest[1..];
        }
    }
    if shown {
        output.extend_from_slice(SHOW);
    }
    output.extend_from_slice(END);
    output
}

#[cfg(test)]
mod Tests {
    use super::*;
    use ratatui::{Terminal, TerminalOptions, Viewport, backend::CrosstermBackend, layout::Rect};
    #[test]
    fn theCursorIsHiddenUntilTheFrameIsComplete() {
        let frames = Frames::default();
        let mut terminal = Terminal::with_options(
            CrosstermBackend::new(frames.writer()),
            TerminalOptions {
                viewport: Viewport::Fixed(Rect::new(0, 0, 20, 4)),
            },
        )
        .unwrap();
        terminal
            .draw(|frame| {
                frame.render_widget("stars", frame.area());
                frame.set_cursor_position((3, 2));
            })
            .unwrap();
        let written = bracketed(&frames.held.0.take());
        let text = String::from_utf8(written).unwrap();
        assert!(text.starts_with("\u{1b}[?2026h\u{1b}[?25l"));
        assert!(text.ends_with("\u{1b}[3;4H\u{1b}[?25h\u{1b}[?2026l"));
        assert_eq!(text.matches("\u{1b}[?25h").count(), 1);
    }
}
