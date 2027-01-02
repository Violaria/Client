//! One step on a computer's screen. Everything is checked and turned into
//! reports before the first one is sent, and released before it is answered.
use super::{
    Equipment,
    Helper::{Owner, Pipe},
    Missing,
    Motion::{Curve, Pixel, Region},
    MotionPolicy, Ownership, Playback,
    Playback::Event,
    Positioning,
    Walk::{Calm, Go, Pace, Route, Stand},
};
use crate::Interaction::Permit;
use ArmillaryHid::{Contact, Keys, Report};
use ArmillaryProtocol::{
    ScreenAction, ScreenArea, ScreenButton, ScreenOperation, ScreenPoint, ScreenWalk,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::future::BoxFuture;
use image::RgbImage;
use std::{cell::Cell, path::Path, time::Duration};
use tokio::sync::mpsc;

type Result<T> = std::result::Result<T, Missing>;
/// A step may take this long beyond its own planned time.
const Margin: Duration = Duration::from_secs(5);

pub(super) fn Decode(Jpeg: &str) -> Result<RgbImage> {
    let Bytes = STANDARD.decode(Jpeg).map_err(|_| Missing::Source)?;
    Ok(
        image::load_from_memory_with_format(&Bytes, image::ImageFormat::Jpeg)
            .map_err(|_| Missing::Source)?
            .to_rgb8(),
    )
}
/// The picture a model was given last.
pub(super) struct Observed {
    pub Id: String,
    pub Revision: u64,
    pub Image: RgbImage,
}
impl Observed {
    /// Whether the screen still shows what the step was decided on: around
    /// each point it aims at, or as a whole when it only uses the keyboard.
    pub(super) fn Holds(&self, Now: &RgbImage, Action: &ScreenAction) -> bool {
        const Reach: u32 = 24;
        let (Width, Height) = self.Image.dimensions();
        if Now.dimensions() != (Width, Height) {
            return false;
        }
        let Differs =
            |Columns: std::ops::Range<u32>, Rows: std::ops::Range<u32>, Percent: usize| {
                let Count = Columns.len() * Rows.len();
                let Changed = Rows
                    .flat_map(|Y| Columns.clone().map(move |X| (X, Y)))
                    .filter(|(X, Y)| {
                        let (Old, New) = (self.Image.get_pixel(*X, *Y), Now.get_pixel(*X, *Y));
                        (0..3).any(|Part| Old[Part].abs_diff(New[Part]) > 56)
                    })
                    .count();
                Changed * 100 > Count * Percent
            };
        let Points = Targets(Action);
        if Points.is_empty() {
            return !Differs(0..Width, 0..Height, 30);
        }
        Points.iter().all(|Point| {
            let Around = |At: u64, Limit: u32| {
                let At = u32::try_from(At).map_or(Limit, |At| At.min(Limit));
                At.saturating_sub(Reach)..(At + Reach).min(Limit)
            };
            !Differs(Around(Point.X, Width), Around(Point.Y, Height), 15)
        })
    }
}
fn Targets(Action: &ScreenAction) -> Vec<&ScreenPoint> {
    use ScreenAction::*;
    match Action {
        Move(A) => vec![&A.Point],
        Click(A) => vec![&A.Point],
        DoubleClick(A) => vec![&A.Point],
        Drag(A) => vec![&A.Point, &A.End],
        LongPress(A) => vec![&A.Point],
        Scroll(A) => vec![&A.Point],
        _ => vec![],
    }
}
/// The module's position for the middle of a pixel of the observed picture.
fn Position(
    Place: &ScreenArea,
    (Width, Height): (u64, u64),
    At: Pixel,
    Range: u32,
) -> Result<Contact> {
    let Axis = |At: u32, Size: u64, Start: u64, Length: u64| {
        let Desktop = Start as f64 + (f64::from(At) + 0.5) / Size as f64 * Length as f64;
        let Scaled = Desktop / 1_000_000.0 * f64::from(Range);
        if u64::from(At) >= Size {
            return Err(Missing::Target);
        }
        Ok(Scaled.round().clamp(0.0, f64::from(Range)) as u16)
    };
    Ok(Contact {
        X: Axis(At.X, Width, Place.Left, Place.Width)?,
        Y: Axis(At.Y, Height, Place.Top, Place.Height)?,
    })
}
fn Mask(Button: &ScreenButton) -> u8 {
    match Button {
        ScreenButton::Left => 1,
        ScreenButton::Right => 2,
        ScreenButton::Middle => 4,
        ScreenButton::X1 => 8,
        ScreenButton::X2 => 16,
    }
}
type Commands = Vec<Playback::Command<Report>>;
/// A walk to the first target, made and checked before anything is pressed.
struct Approach {
    Walk: Commands,
    /// A move off the target and the one back.
    Aside: [Commands; 2],
    Target: (u32, u32),
    /// How far from the target the pointer may be seen.
    Near: u32,
}
pub(super) struct Prepared {
    Approach: Option<Approach>,
    Commands: Commands,
    /// Where an absolute pointer is left.
    pub End: Option<Contact>,
    Planned: Duration,
}
impl Prepared {
    pub fn Walks(&self) -> bool {
        self.Approach.is_some()
    }
}
fn Shift(X: i16, Y: i16, Buttons: u8) -> Report {
    Report::Pointer {
        Buttons,
        X,
        Y,
        Wheel: 0,
    }
}
fn Steps(Moves: Vec<Go>, Buttons: u8) -> Result<Commands> {
    let mut Steps = Vec::with_capacity(Moves.len() * 2);
    for Move in Moves {
        let Report = match Move {
            Go::To(X, Y) => {
                let Axis = |Value| u16::try_from(Value).map_err(|_| Missing::Target);
                Report::AbsolutePointer {
                    Buttons,
                    Position: Contact {
                        X: Axis(X)?,
                        Y: Axis(Y)?,
                    },
                    Wheel: 0,
                }
            }
            Go::By(X, Y) => Shift(X, Y, Buttons),
            Go::Rest => {
                Steps.push(Playback::Command::Pace(Calm));
                continue;
            }
        };
        Steps.push(Playback::Command::Send(Report));
        Steps.push(Playback::Command::Pace(Pace));
    }
    Ok(Steps)
}
/// The pointer on a screen that is reached with relative moves.
struct Walker<'a> {
    Walk: &'a ScreenWalk,
    Size: (u64, u64),
    Here: Cell<Option<Stand>>,
}
impl Walker<'_> {
    /// The moves to a place. The first place belongs to the approach.
    fn To(&self, At: Pixel) -> Result<Vec<Go>> {
        let Part = |At: u32, Size: u64| {
            (u64::from(At) < Size)
                .then(|| (f64::from(At) + 0.5) / Size as f64)
                .ok_or(Missing::Target)
        };
        let At = (Part(At.X, self.Size.0)?, Part(At.Y, self.Size.1)?);
        let To = Stand::Nearest(self.Walk, At);
        Ok(self
            .Here
            .replace(Some(To))
            .map_or_else(Vec::new, |Here| Here.Onward(self.Walk, To)))
    }
    fn Approach(&self, Target: &ScreenPoint, Range: u32) -> Result<Approach> {
        let Walk = self.Walk;
        let Pixel = |At: u64| u32::try_from(At).map_err(|_| Missing::Target);
        let Target = (Pixel(Target.X)?, Pixel(Target.Y)?);
        self.To(Pixel {
            X: Target.0,
            Y: Target.1,
        })?;
        let To = self.Here.get().ok_or(Missing::Target)?;
        let Away = |At: u32, Size: u64| if u64::from(At) * 2 < Size { 2 } else { -2 };
        let Off = Stand {
            X: (To.X.0 + Away(Target.0, self.Size.0), To.X.1),
            ..To
        };
        let mut Moves = Route(&Walk.Anchor, &Walk.Toward, Walk.Back, Range);
        Moves.extend(Stand::default().Moves(To));
        Ok(Approach {
            Walk: Steps(Moves, 0)?,
            Aside: [
                Steps(To.Onward(Walk, Off), 0)?,
                Steps(Off.Onward(Walk, To), 0)?,
            ],
            Target,
            Near: 12,
        })
    }
}
/// Any means that the input takes characters as they are, not as keys.
fn Typed(Event: &Event, Any: bool) -> Result<Report> {
    match Event {
        Event::KeyName(Name) => Keys::Chord(Name).map_err(|_| Missing::Keyboard),
        Event::KeyCode(Code) => Keys::Code(*Code).map_err(|_| Missing::Keyboard),
        Event::Character('\n') if Any => Keys::Chord("Enter").map_err(|_| Missing::Keyboard),
        Event::Character('\t') if Any => Keys::Chord("Tab").map_err(|_| Missing::Keyboard),
        Event::Character(Letter) if Any && !Letter.is_control() => Ok(Report::Character(*Letter)),
        Event::Character(Letter) => Keys::Ascii(&Letter.to_string())
            .map_err(|_| Missing::Keyboard)?
            .pop()
            .ok_or(Missing::Keyboard),
        _ => Err(Missing::Input),
    }
}
/// A click lands a little beside the point that was named, as a hand does. The
/// bounds of the control are unknown here, which keeps it within three pixels.
fn Landed(Action: &ScreenAction, Timing: &MotionPolicy, Size: (u64, u64)) -> Result<ScreenAction> {
    let mut Action = Action.clone();
    let Point = match &mut Action {
        ScreenAction::Click(A) => &mut A.Point,
        ScreenAction::DoubleClick(A) => &mut A.Point,
        ScreenAction::LongPress(A) => &mut A.Point,
        _ => return Ok(Action),
    };
    let Number = |Value: u64| u32::try_from(Value).map_err(|_| Missing::Target);
    let Last = |Size: u64| Number(Size.checked_sub(1).ok_or(Missing::Target)?);
    let Picture = Region {
        First: Pixel { X: 0, Y: 0 },
        Last: Pixel {
            X: Last(Size.0)?,
            Y: Last(Size.1)?,
        },
    };
    let Named = Pixel {
        X: Number(Point.X)?,
        Y: Number(Point.Y)?,
    };
    let At = Timing.Pick(Named, None, Picture, &[])?;
    (Point.X, Point.Y) = (At.X.into(), At.Y.into());
    Ok(Action)
}
/// Turns the whole step into reports. An action that cannot be done is named
/// here. From is where the last step left an absolute pointer.
pub(super) fn Prepare(
    Request: &ScreenOperation,
    Gear: &Equipment,
    From: Option<Contact>,
) -> Result<Prepared> {
    let Step = &Request.Step;
    ArmillaryKernel::Screen::Validate(Step).map_err(|_| Missing::Target)?;
    let mut Gear = Gear.clone();
    let Range = Gear.Input.AbsoluteRange;
    // The system itself knows where its own screens are, and what it says now
    // counts more than what was recorded.
    let Located = Gear.Located(Request.Input.Revision);
    let Place = Located.as_ref().or(Request.Placement.as_ref());
    Gear.Input.CalibrationPending = Place.is_none();
    let Walk = Place.and_then(|Place| Place.Walk.as_ref());
    if Walk.is_some() {
        // The moves are measured and their end is looked up in the picture.
        Gear.Input.AbsoluteRange = 0;
        Gear.Source.PositionFeedback = true;
    }
    let Method = Gear.Plan(&Step.Action)?;
    if matches!(Method, super::Method::Passive) {
        return Err(Missing::Input);
    }
    let mut Timing = MotionPolicy::Read(&Request.Input.Input)?;
    if Walk.is_none() {
        // A mouse reports more often than a finger is followed.
        Timing.EveryMs = 10;
    } else {
        // One run to the end, with the moves that were measured.
        Timing.Curve = Curve::Absolute;
    }
    let Size = (Step.Frame.Width, Step.Frame.Height);
    let Action = Landed(&Step.Action, &Timing, Size)?;
    let mut Batch = Playback::Sequence::Prepare(&Action, Method, Timing)?;
    if Walk.is_some()
        && let [
            ..,
            Wait @ Event::Delay(_),
            Place @ Event::Position { .. },
            Event::Release,
        ] = Batch.Events.as_mut_slice()
    {
        // A drag goes first and waits at its end.
        std::mem::swap(Wait, Place);
    }
    let (Approach, (Commands, End)) = match (Walk, Targets(&Action).first()) {
        (Some(Walk), Some(Target)) => {
            let Walker = Walker {
                Walk,
                Size,
                Here: Cell::new(None),
            };
            let mut Approach = Walker.Approach(Target, Range)?;
            if Timing.Precision > 0 {
                // The tip of a pointer alone is about three pixels.
                Approach.Near = u32::from(Timing.Precision).max(3);
            }
            (Some(Approach), (Walked(&Batch, &Walker)?, None))
        }
        _ => {
            let Area = Place.and_then(|Place| Place.Area.as_ref());
            let Any = Gear.Input.UnicodeText;
            (
                None,
                Placed(&Batch, (Area, Size, Range), (From, &Timing), Any)?,
            )
        }
    };
    // A report may take longer than its pace on a slow line.
    let Time = |Steps: &Commands| -> Duration {
        let Each = |C: &Playback::Command<Report>| match C {
            Playback::Command::Send(_) => Pace * 2,
            Playback::Command::Pace(Time) => *Time,
            _ => Duration::ZERO,
        };
        Steps.iter().map(Each).sum()
    };
    let Walking = Approach
        .as_ref()
        .map_or(Duration::ZERO, |Way| Time(&Way.Walk));
    Ok(Prepared {
        Planned: Batch.Duration() + Walking + Time(&Commands),
        Approach,
        Commands,
        End,
    })
}
fn Walked(Batch: &Playback::Sequence, Walker: &Walker) -> Result<Commands> {
    let Held = Cell::new(0);
    Batch.Expand(|Event| match Event {
        Event::Position { At, .. } => Steps(Walker.To(*At)?, Held.get()),
        Event::Button(Button) => {
            Held.set(Mask(Button));
            Ok(vec![Playback::Command::Send(Shift(0, 0, Held.get()))])
        }
        Event::Wheel(Steps) => Ok(vec![Playback::Command::Send(Report::Pointer {
            Buttons: Held.get(),
            X: 0,
            Y: 0,
            Wheel: *Steps,
        })]),
        _ => Err(Missing::Input),
    })
}
fn Placed(
    Batch: &Playback::Sequence,
    (Area, Size, Range): (Option<&ScreenArea>, (u64, u64), u32),
    (From, Timing): (Option<Contact>, &MotionPolicy),
    Any: bool,
) -> Result<(Commands, Option<Contact>)> {
    // The pointer's last place and the buttons held there, as the events go by.
    let Place = Cell::new(None::<Contact>);
    let Held = Cell::new(0);
    let Pointer = |Wheel| {
        Ok(Report::AbsolutePointer {
            Buttons: Held.get(),
            Position: Place.get().ok_or(Missing::Target)?,
            Wheel,
        })
    };
    let One = |Report| vec![Playback::Command::Send(Report)];
    let Commands = Batch.Expand(|Event| match Event {
        Event::Position {
            At,
            Mode: Positioning::Absolute,
            ..
        } => {
            let Area = Area.ok_or(Missing::Calibration)?;
            let To = Position(Area, Size, *At, Range)?;
            match (Place.replace(Some(To)), From) {
                (None, Some(From)) => Glide(From, To, Timing),
                _ => Ok(One(Pointer(0)?)),
            }
        }
        Event::Button(Button) => {
            Held.set(Mask(Button));
            Ok(One(Pointer(0)?))
        }
        Event::Wheel(Steps) => Ok(One(Pointer(*Steps)?)),
        _ => Ok(One(Typed(Event, Any)?)),
    })?;
    Ok((Commands, Place.get()))
}
/// The way of a free pointer to its first target, with the chosen course.
fn Glide(From: Contact, To: Contact, Timing: &MotionPolicy) -> Result<Commands> {
    let At = |Position: Contact| {
        Playback::Command::Send(Report::AbsolutePointer {
            Buttons: 0,
            Position,
            Wheel: 0,
        })
    };
    let Distance = From.X.abs_diff(To.X).max(From.Y.abs_diff(To.Y));
    if Distance == 0 || Timing.Curve == Curve::Absolute {
        return Ok(vec![At(To)]);
    }
    let Of = |Place: Contact| Pixel {
        X: Place.X.into(),
        Y: Place.Y.into(),
    };
    let Lasting = u32::try_from(Timing.Duration(true)?).map_err(|_| Missing::Timeout)?;
    let (mut Steps, mut Prior) = (vec![], 0);
    for [Time, Ratio] in Timing.Path(Lasting, Distance.into())? {
        let Next = Playback::Interpolate(Of(From), Of(To), Ratio);
        let Axis = |Value: u32| u16::try_from(Value).map_err(|_| Missing::Target);
        Steps.push(Playback::Command::Pace(Duration::from_millis(
            (Time - Prior).into(),
        )));
        Steps.push(At(Contact {
            X: Axis(Next.X)?,
            Y: Axis(Next.Y)?,
        }));
        Prior = Time;
    }
    Ok(Steps)
}
/// Whether something the size of a pointer differs around the target.
fn Arrived((X, Y): (u32, u32), Around: u32, Before: &RgbImage, Now: &RgbImage) -> bool {
    const Least: usize = 3;
    let (Width, Height) = Now.dimensions();
    Before.dimensions() == (Width, Height)
        && (Y.saturating_sub(Around)..(Y + Around).min(Height))
            .flat_map(|Y| (X.saturating_sub(Around)..(X + Around).min(Width)).map(move |X| (X, Y)))
            .filter(|(X, Y)| {
                let (Old, New) = (Before.get_pixel(*X, *Y), Now.get_pixel(*X, *Y));
                (0..3).any(|Part| Old[Part].abs_diff(New[Part]) > 56)
            })
            .count()
            >= Least
}
/// Takes a readable picture of the screen once its last move has settled.
pub(super) type Look<'a> = dyn Fn() -> BoxFuture<'a, Result<RgbImage>> + Sync + 'a;
/// Sends the reports and gives the receiver back. Ok means every report and
/// the final release were acknowledged. On an error some input may have
/// arrived. It yields false when the pointer was not seen at its target:
/// then it has only moved and nothing was pressed.
pub(super) async fn Send(
    Step: &Prepared,
    Pipe: Pipe,
    Permit: &Permit,
    Base: &Path,
    Before: &RgbImage,
    Look: &Look<'_>,
) -> Result<bool> {
    let Ownership = Ownership::Retain(Permit, Base)?;
    let (Queue, Receiver) = mpsc::channel(2);
    let Reply = Pipe.Reply;
    let Worker = tokio::spawn(async move {
        let Result = Owner::Run(Pipe, &Ownership, Receiver).await;
        if Result.is_err() {
            Ownership.Unconfirmed();
        }
        Result
    });
    let Owner = Owner { Reply, Queue };
    let Until = tokio::time::Instant::now() + Step.Planned + Margin;
    let Play =
        async |Commands| Playback::Play(&Owner, Commands, || !Owner.Queue.is_closed(), Until).await;
    let Played = async {
        if let Some(Way) = &Step.Approach {
            Play(&Way.Walk).await?;
            let There = Look().await?;
            if !Arrived(Way.Target, Way.Near, Before, &There) {
                // The pointer may have stood there before the step.
                Play(&Way.Aside[0]).await?;
                let Without = Look().await?;
                if !Arrived(Way.Target, Way.Near, &Without, &There) {
                    return Ok(false);
                }
                Play(&Way.Aside[1]).await?;
            }
        }
        Play(&Step.Commands).await?;
        Ok(true)
    }
    .await;
    drop(Owner);
    let Released = Worker.await.map_err(|_| Missing::Input)?;
    let Pressed = Played?;
    Released.map(|()| Pressed)
}
