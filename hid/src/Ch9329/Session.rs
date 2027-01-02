use super::*;

pub const MaximumPosition: u16 = 4095;
const Parts: [Device; 3] = [Device::Keyboard, Device::Consumer, Device::Pointer];

struct Command {
    Part: Device,
    Opcode: u8,
    Payload: Vec<u8>,
    Held: bool,
}
impl Command {
    fn Write<Stream: Read + Write>(&self, Module: &mut Module<Stream>) -> Result<()> {
        Module.Send(self.Opcode, &self.Payload)
    }
}
fn Encode(Report: Report, ButtonsMask: u8) -> Result<Command> {
    match Report {
        Report::Keyboard { .. } => {
            let (Part, Data, Held) = Report.Encode()?;
            Ok(Command {
                Part,
                Opcode: 2,
                Payload: Data,
                Held,
            })
        }
        Report::Consumer { Usage } => {
            let Mask: u16 = match Usage {
                0 => 0,
                0xe9 => 1,
                0xea => 2,
                0xe2 => 4,
                0xcd => 8,
                0xb5 => 16,
                0xb6 => 32,
                0x223 => 0x800,
                0x224 => 0x1000,
                _ => return Err(Invalid()),
            };
            let [Low, High] = Mask.to_le_bytes();
            Ok(Command {
                Part: Device::Consumer,
                Opcode: 3,
                Payload: vec![2, Low, High, 0],
                Held: Usage != 0,
            })
        }
        Report::Pointer {
            Buttons,
            X,
            Y,
            Wheel,
        } => {
            if Buttons > ButtonsMask
                || Wheel == i8::MIN
                || !(-127..=127).contains(&X)
                || !(-127..=127).contains(&Y)
            {
                return Err(Invalid());
            }
            Ok(Command {
                Part: Device::Pointer,
                Opcode: 5,
                Payload: vec![1, Buttons, X as u8, Y as u8, Wheel as u8],
                Held: Buttons != 0,
            })
        }
        Report::AbsolutePointer {
            Buttons,
            Position,
            Wheel,
        } => {
            if Buttons > ButtonsMask
                || Position.X.max(Position.Y) > MaximumPosition
                || Wheel == i8::MIN
            {
                return Err(Invalid());
            }
            // Some receivers expose both sets of axes but only the relative
            // report's buttons and wheel. Use one interface for all button edges.
            let mut Data = vec![2, 0];
            Data.extend(Position.X.to_le_bytes());
            Data.extend(Position.Y.to_le_bytes());
            Data.push(0);
            Ok(Command {
                Part: Device::Pointer,
                Opcode: 4,
                Payload: Data,
                Held: Buttons != 0,
            })
        }
        Report::Touch { .. } | Report::Character(_) => Err(ErrorKind::Unsupported.into()),
    }
}

pub struct Owner<Stream: Read + Write> {
    Module: Module<Stream>,
    Pressed: Presses,
    State: Connection,
    ButtonsMask: u8,
}

impl<Stream: Read + Write> Module<Stream> {
    pub fn ReleaseAll(&mut self) -> Result<()> {
        let mut Result = Ok(());
        for Part in Parts {
            Result = Result.and(Encode(Part.Empty(), 0)?.Write(self));
        }
        Result
    }
    pub fn Recover(mut self, Baud: u32) -> Result<()> {
        // A disconnected USB peer must not prevent resetting a live serial controller.
        self.VerifyTransport(Baud)?;
        self.ReleaseAll().and(self.Reset())
    }
    pub fn Start<Guard>(
        mut self,
        Baud: u32,
        Reserve: impl FnOnce() -> Result<Guard>,
    ) -> Result<(Owner<Stream>, Guard)> {
        let Info = self.Verify(Baud)?;
        let Guard = Reserve()?;
        self.ReleaseAll()?;
        Ok((
            Owner {
                Module: self,
                Pressed: Presses::default(),
                State: Connection::Ready,
                ButtonsMask: (1 << Info.PointerButtons()) - 1,
            },
            Guard,
        ))
    }
}

impl<Stream: Read + Write> Owner<Stream> {
    fn ReleasePart(&mut self, Part: Device, Force: bool) -> Result<()> {
        if !Force && !self.Held(Part) {
            return Ok(());
        }
        // Zero displacement leaves the absolute position unchanged.
        let Neutral = Part.Empty();
        Encode(Neutral, 0)?
            .Write(&mut self.Module)
            .inspect_err(|_| self.State = Connection::Uncertain)?;
        self.Pressed.Record(Part, Neutral, false);
        Ok(())
    }
}

impl<Stream: Read + Write> Output for Owner<Stream> {
    fn Heartbeat(&mut self) -> Result<()> {
        if self.State != Connection::Ready {
            return Err(ErrorKind::BrokenPipe.into());
        }
        let Status = self.Module.Inspect().and_then(|Info| {
            if Info.Connected {
                Ok(())
            } else {
                Err(ErrorKind::NotConnected.into())
            }
        });
        if Status.is_err() {
            self.State = Connection::Uncertain;
            let _ = self.Release();
        }
        Status
    }
    fn Send(&mut self, Report: Report) -> Result<()> {
        if self.State != Connection::Ready {
            return Err(ErrorKind::BrokenPipe.into());
        }
        let Command = Encode(Report, self.ButtonsMask)?;
        let Part = Command.Part;
        if let Some(Previous) = self.Pressed(Part)
            && std::mem::discriminant(&Previous) != std::mem::discriminant(&Report)
        {
            return Err(Invalid());
        }
        let PreviousButtons = match self.Pressed(Part) {
            Some(Report::AbsolutePointer { Buttons, .. }) => Buttons,
            _ => 0,
        };
        if Command.Held {
            self.Pressed.Record(Part, Report, true);
        }
        let Sent = Command.Write(&mut self.Module).and_then(|()| {
            if let Report::AbsolutePointer { Buttons, Wheel, .. } = Report
                && (Buttons != PreviousButtons || Wheel != 0)
            {
                self.Module.Send(5, &[1, Buttons, 0, 0, Wheel as u8])?;
            }
            Ok(())
        });
        if let Err(Reason) = Sent {
            self.State = Connection::Uncertain;
            // A missing ACK does not tell us whether the input took effect.
            // Attempt every release even if the first one fails.
            for Device in Parts {
                let _ = self.ReleasePart(Device, true);
            }
            return Err(Reason);
        }
        self.Pressed.Record(Part, Report, Command.Held);
        Ok(())
    }
    fn Pressed(&self, Part: Device) -> Option<Report> {
        self.Pressed.0[Part.Index()]
    }
    fn ReleaseDevice(&mut self, Part: Device) -> Result<()> {
        if self.State == Connection::Closed {
            return Err(ErrorKind::BrokenPipe.into());
        }
        self.ReleasePart(Part, false)
    }

    fn Status(&self) -> Status {
        let Receiver = match self.State {
            Connection::Ready => Receiver::Registered,
            Connection::Closed if !Parts.iter().any(|Part| self.Held(*Part)) => Receiver::Detached,
            _ => Receiver::Unknown,
        };
        Status {
            Connection: self.State,
            Receiver,
        }
    }
    fn Close(&mut self) -> Result<()> {
        if self.State == Connection::Closed {
            return if self.Status().Receiver == Receiver::Detached {
                Ok(())
            } else {
                Err(ErrorKind::BrokenPipe.into())
            };
        }
        let Result = self.Release();
        self.State = Connection::Closed;
        Result
    }
}
impl<Stream: Read + Write> Drop for Owner<Stream> {
    fn drop(&mut self) {
        let _ = self.Close();
    }
}
