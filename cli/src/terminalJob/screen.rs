use super::*;
use armillaryProtocol::{LIMIT_TERMINAL_RENDER_BYTES, LIMIT_TERMINAL_SCROLLBACK_LINES};

pub struct Screen {
    parser: vt100::Parser,
    filter: filter::Filter,
    consumed: usize,
    pub view: Option<PtyView>,
    pub incomplete: bool,
}
impl Default for Screen {
    fn default() -> Self {
        Self {
            parser: vt100::Parser::new(24, 80, LIMIT_TERMINAL_SCROLLBACK_LINES as usize),
            filter: Default::default(),
            consumed: 0,
            view: None,
            incomplete: false,
        }
    }
}
impl Screen {
    pub fn cursor(&self) -> u64 {
        self.view
            .as_ref()
            .map_or(0, |view| view.nextCursor.parse().expect("Validated cursor"))
    }
    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }
    pub fn accept(&mut self, value: &Value, session: &str, job: &str) -> Result<()> {
        let (next, bytes) = observation(value, session, job)?;
        if let Some(previous) = &self.view {
            sameIdentity(&previous.identity, &next.identity)?;
            if next
                .appliedSequence
                .parse::<u64>()
                .expect("Validated sequence")
                < previous
                    .appliedSequence
                    .parse::<u64>()
                    .expect("Validated sequence")
            {
                return Err(identity());
            }
        }
        let first = next.firstCursor.parse::<u64>().expect("Validated cursor");
        if first < self.cursor() || (first != self.cursor()) != next.gap {
            return Err(identity());
        }
        let reset = next.gap || self.consumed + bytes.len() > LIMIT_TERMINAL_RENDER_BYTES as usize;
        if self.view.is_none() || reset {
            self.parser = vt100::Parser::new(
                next.size.rows as u16,
                next.size.columns as u16,
                LIMIT_TERMINAL_SCROLLBACK_LINES as usize,
            );
            self.filter = Default::default();
            self.consumed = 0;
        } else {
            self.parser
                .screen_mut()
                .set_size(next.size.rows as u16, next.size.columns as u16);
        }
        self.incomplete |= reset;
        self.consumed += bytes.len();
        self.parser.process(
            self.filter
                .push(&bytes, next.state != PtyState::Running)
                .as_bytes(),
        );
        self.view = Some(next);
        Ok(())
    }
}
