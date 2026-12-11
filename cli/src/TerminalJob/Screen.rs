use super::*;
use ArmillaryProtocol::{LimitTerminalRenderBytes, LimitTerminalScrollbackLines};

pub struct Screen {
    Parser: vt100::Parser,
    Filter: Filter::Filter,
    Consumed: usize,
    pub View: Option<PtyView>,
    pub Incomplete: bool,
}
impl Default for Screen {
    fn default() -> Self {
        Self {
            Parser: vt100::Parser::new(24, 80, LimitTerminalScrollbackLines as usize),
            Filter: Default::default(),
            Consumed: 0,
            View: None,
            Incomplete: false,
        }
    }
}
impl Screen {
    pub fn Cursor(&self) -> u64 {
        self.View
            .as_ref()
            .map_or(0, |View| View.NextCursor.parse().expect("Validated cursor"))
    }
    pub fn Screen(&self) -> &vt100::Screen {
        self.Parser.screen()
    }
    pub fn Accept(&mut self, Value: &Value, Session: &str, Job: &str) -> Result<()> {
        let (Next, Bytes) = Observation(Value, Session, Job)?;
        if let Some(Previous) = &self.View {
            SameIdentity(&Previous.Identity, &Next.Identity)?;
            if Next
                .AppliedSequence
                .parse::<u64>()
                .expect("Validated sequence")
                < Previous
                    .AppliedSequence
                    .parse::<u64>()
                    .expect("Validated sequence")
            {
                return Err(Identity());
            }
        }
        let First = Next.FirstCursor.parse::<u64>().expect("Validated cursor");
        if First < self.Cursor() || (First != self.Cursor()) != Next.Gap {
            return Err(Identity());
        }
        let Reset = Next.Gap || self.Consumed + Bytes.len() > LimitTerminalRenderBytes as usize;
        if self.View.is_none() || Reset {
            self.Parser = vt100::Parser::new(
                Next.Size.Rows as u16,
                Next.Size.Columns as u16,
                LimitTerminalScrollbackLines as usize,
            );
            self.Filter = Default::default();
            self.Consumed = 0;
        } else {
            self.Parser
                .screen_mut()
                .set_size(Next.Size.Rows as u16, Next.Size.Columns as u16);
        }
        self.Incomplete |= Reset;
        self.Consumed += Bytes.len();
        self.Parser.process(
            self.Filter
                .Push(&Bytes, Next.State != PtyState::Running)
                .as_bytes(),
        );
        self.View = Some(Next);
        Ok(())
    }
}
