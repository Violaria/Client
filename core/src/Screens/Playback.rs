//! A complete, finite sequence is checked before the first write. Coordinates
//! here are still pixels in the admitted frame. Drivers perform final scaling.
//! A sequence carries no authority and must stay inside the caller's effect.
use super::{Method, Missing, Motion::Pixel, MotionPolicy, Positioning};
use ArmillaryProtocol::{ScreenAction, ScreenButton, ScreenPoint};
use futures_util::future::BoxFuture;
use std::time::Duration;

pub enum Event {
    Position {
        At: Pixel,
        Mode: Positioning,
        Precision: u16,
    },
    Button(ScreenButton),
    Wheel(i8),
    Contacts(Vec<Pixel>),
    KeyName(String),
    KeyCode(u8),
    Character(char),
    Text(Method, String),
    Release,
    Open(String),
    Say(String),
    Done,
    Delay(u32),
}

pub struct Sequence {
    pub Events: Vec<Event>,
    pub Path: Vec<[u32; 2]>,
}
fn PixelOf(P: &ScreenPoint) -> Result<Pixel, Missing> {
    Ok(Pixel {
        X: P.X.try_into().map_err(|_| Missing::Target)?,
        Y: P.Y.try_into().map_err(|_| Missing::Target)?,
    })
}
pub(crate) fn Interpolate(From: Pixel, To: Pixel, Ratio: u32) -> Pixel {
    let Coord = |A: u32, B: u32| {
        ((u64::from(A) * u64::from(10000 - Ratio) + u64::from(B) * u64::from(Ratio) + 5000) / 10000)
            as u32
    };
    Pixel {
        X: Coord(From.X, To.X),
        Y: Coord(From.Y, To.Y),
    }
}
impl Sequence {
    fn Press(&mut self, Event: Event, Ms: u32) {
        self.Events
            .extend([Event, Event::Delay(Ms), Event::Release]);
    }
    fn Track(
        &mut self,
        Policy: MotionPolicy,
        Points: &[(Pixel, Pixel)],
        DurationMs: u64,
        Method: Method,
    ) -> Result<(), Missing> {
        let mut Prior = 0;
        let Pixels = Points
            .iter()
            .map(|(A, B)| A.X.abs_diff(B.X).max(A.Y.abs_diff(B.Y)))
            .max()
            .ok_or(Missing::Target)?;
        self.Path = Policy.Path(DurationMs.try_into().map_err(|_| Missing::Timeout)?, Pixels)?;
        for &[Time, Ratio] in &self.Path {
            let Positions: Vec<_> = Points
                .iter()
                .map(|&(A, B)| Interpolate(A, B, Ratio))
                .collect();
            self.Events.push(Event::Delay(Time - Prior));
            Prior = Time;
            self.Events.push(match Method {
                Method::Position(Positioning::Touch) => Event::Contacts(Positions),
                Method::Position(Mode) if Positions.len() == 1 => Event::Position {
                    At: Positions[0],
                    Mode,
                    Precision: Policy.Precision,
                },
                _ => return Err(Missing::Pointer),
            });
        }
        self.Events.push(Event::Release);
        Ok(())
    }
    pub fn Duration(&self) -> Duration {
        self.Events
            .iter()
            .map(|E| match E {
                Event::Delay(Ms) => Duration::from_millis((*Ms).into()),
                _ => Duration::ZERO,
            })
            .sum()
    }
    pub(crate) fn Prepare(
        Action: &ScreenAction,
        Method: Method,
        Policy: MotionPolicy,
    ) -> Result<Self, Missing> {
        let mut Result = Self {
            Events: Vec::new(),
            Path: vec![],
        };
        let Pointer = |Point: &ScreenPoint| -> Result<Event, Missing> {
            let Method::Position(Mode) = Method else {
                return Err(Missing::Pointer);
            };
            Ok(Event::Position {
                At: PixelOf(Point)?,
                Mode,
                Precision: Policy.Precision,
            })
        };
        let Down = |Point: &ScreenPoint, Button: &ScreenButton| -> Result<Event, Missing> {
            if Method == Method::Position(Positioning::Touch) {
                Ok(Event::Contacts(vec![PixelOf(Point)?]))
            } else {
                Ok(Event::Button(Button.clone()))
            }
        };
        let Start = |Point: &ScreenPoint, Result: &mut Self| -> Result<(), Missing> {
            if Method != Method::Position(Positioning::Touch) {
                Result.Events.push(Pointer(Point)?);
                let Pause = Policy.Random(Policy.BetweenButtons)?;
                Result.Events.push(Event::Delay(Pause.into()));
            }
            Ok(())
        };
        let Hold = || Policy.Random(Policy.Hold).map(u32::from);
        let Convert = |Ms: u64| u32::try_from(Ms).map_err(|_| Missing::Timeout);
        use ScreenAction::*;
        match Action {
            Move(A) => Result.Events.push(Pointer(&A.Point)?),
            Click(A) => {
                Start(&A.Point, &mut Result)?;
                Result.Press(Down(&A.Point, &A.Button)?, Hold()?);
            }
            DoubleClick(A) => {
                Start(&A.Point, &mut Result)?;
                Result.Press(Down(&A.Point, &A.Button)?, Hold()?);
                Result
                    .Events
                    .push(Event::Delay(Policy.Random(Policy.BetweenButtons)?.into()));
                Result.Press(Down(&A.Point, &A.Button)?, Hold()?);
            }
            Drag(A) => {
                Start(&A.Point, &mut Result)?;
                Result.Events.push(Down(&A.Point, &A.Button)?);
                Result.Track(
                    Policy,
                    &[(PixelOf(&A.Point)?, PixelOf(&A.End)?)],
                    A.DurationMs,
                    Method,
                )?;
            }
            LongPress(A) => {
                Start(&A.Point, &mut Result)?;
                Result.Press(Down(&A.Point, &ScreenButton::Left)?, Convert(A.DurationMs)?);
            }
            Scroll(A) => {
                Result.Events.push(Pointer(&A.Point)?);
                for (Ticks, Gap) in Policy.Wheel(A.Steps.try_into().map_err(|_| Missing::Wheel)?)? {
                    Result.Events.push(Event::Wheel(Ticks));
                    if Gap > 0 {
                        Result.Events.push(Event::Delay(Gap.into()));
                    }
                }
            }
            Touch(A) => {
                let Points = A
                    .Contacts
                    .iter()
                    .map(|C| {
                        let Start = PixelOf(&C.Start)?;
                        Ok((
                            Start,
                            C.End
                                .as_ref()
                                .map(PixelOf)
                                .transpose()?
                                .map_or(Start, |P| P),
                        ))
                    })
                    .collect::<Result<Vec<_>, Missing>>()?;
                Result
                    .Events
                    .push(Event::Contacts(Points.iter().map(|P| P.0).collect()));
                Result.Track(Policy, &Points, A.DurationMs, Method)?;
            }
            Key(A) => {
                let Event = match (&A.Name, A.Code) {
                    (Some(Name), None) => Event::KeyName(Name.clone()),
                    (None, Some(Code)) => {
                        Event::KeyCode(Code.try_into().map_err(|_| Missing::Keyboard)?)
                    }
                    _ => return Err(Missing::Keyboard),
                };
                Result.Press(Event, Hold()?);
            }
            Type(A) if Method == Method::Keyboard => {
                for (I, Letter) in A.Text.chars().enumerate() {
                    if I > 0 {
                        Result
                            .Events
                            .push(Event::Delay(Policy.Random(Policy.BetweenKeys)?.into()));
                    }
                    Result.Press(Event::Character(Letter), Hold()?);
                }
            }
            Type(A) => Result.Events.push(Event::Text(Method, A.Text.clone())),
            Wait(A) => Result.Events.push(Event::Delay(
                ArmillaryKernel::Screen::WaitMs(
                    A,
                    Policy.PreferShort,
                    uuid::Uuid::new_v4().as_u128() as u16,
                )?
                .into(),
            )),
            Open(A) => Result.Events.push(Event::Open(A.Application.clone())),
            Say(A) => Result.Events.push(Event::Say(A.Text.clone())),
            Done(_) => Result.Events.push(Event::Done),
        }
        Ok(Result)
    }
    // A transport translates *all* events before returning a prepared
    // command. Even the last unsupported key prevents the first write.
    pub fn Translate<T>(
        &self,
        Convert: impl Fn(&Event) -> Result<T, Missing>,
    ) -> Result<Vec<Command<T>>, Missing> {
        self.Expand(|E| Ok(vec![Command::Send(Convert(E)?)]))
    }
    /// The same for a transport that needs several reports for one event.
    pub fn Expand<T>(
        &self,
        Convert: impl Fn(&Event) -> Result<Vec<Command<T>>, Missing>,
    ) -> Result<Vec<Command<T>>, Missing> {
        let mut Commands = Vec::with_capacity(self.Events.len());
        for E in &self.Events {
            match E {
                Event::Delay(Ms) => {
                    Commands.push(Command::Delay(Duration::from_millis((*Ms).into())));
                }
                Event::Release => Commands.push(Command::Release),
                _ => Commands.extend(Convert(E)?),
            }
        }
        Ok(Commands)
    }
}

pub enum Command<T> {
    Send(T),
    Release,
    Delay(Duration),
    /// Lets this much time pass since the last report was handed over.
    Pace(Duration),
}
pub trait Output<T>: Sync {
    fn Send<'a>(&'a self, Event: Option<&'a T>) -> BoxFuture<'a, Result<(), Missing>>;
    /// Must be non-blocking, even during task cancellation. Unconfirmed
    /// cleanup leaves the owner blocked until reconciliation.
    fn Abort(&self);
    /// Resolves on session loss or takeover, including during a blocked write.
    fn Stopped(&self) -> BoxFuture<'_, ()>;
}
struct Guard<'a, T>(&'a dyn Output<T>, bool);
impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        if self.1 {
            self.0.Abort();
        }
    }
}
pub async fn Play<T: Sync>(
    Out: &dyn Output<T>,
    Commands: &[Command<T>],
    Allowed: impl Fn() -> bool,
    Until: tokio::time::Instant,
) -> Result<(), Missing> {
    let mut Lease = Guard(Out, false);
    let Work = async {
        let mut Last = tokio::time::Instant::now();
        for Cmd in Commands {
            if tokio::time::Instant::now() >= Until {
                return Err(Missing::Timeout);
            }
            if !Allowed() {
                return Err(Missing::Target);
            }
            match Cmd {
                Command::Delay(Time) => tokio::time::sleep(*Time).await,
                Command::Send(Value) => {
                    Lease.1 = true;
                    Last = tokio::time::Instant::now();
                    Out.Send(Some(Value)).await?;
                }
                Command::Pace(Time) => tokio::time::sleep_until(Last + *Time).await,
                Command::Release => {
                    Out.Send(None).await?;
                    Lease.1 = false;
                }
            }
        }
        if Lease.1 {
            Out.Send(None).await?;
            Lease.1 = false;
        }
        Ok(())
    };
    tokio::select! {
        biased;
        () = Out.Stopped() => Err(Missing::Target),
        () = tokio::time::sleep_until(Until) => Err(Missing::Timeout),
        Result = Work => Result,
    }
}
