//! Measures a screen that absolute positions do not reach. Every way out of
//! the spanned monitor is tried until the pointer shows on the screen. Then
//! the two sizes of moves are measured there, and whole walks are checked.
use super::super::Walk::{Go, Route, Stand, Whole};
use super::*;
use ArmillaryProtocol::{ScreenSide, ScreenWalk, ScreenWalkPoint, ScreenWalkStride};
use tokio::time::Instant;

/// Coarse moves between two looks while the screen is searched.
const Stretch: i32 = 3;
const Looks: u64 = 8;
/// A scale on which coarse moves from the entry stay within zero and one.
const Spacing: f64 = 400.0;

/// The pointer's steady progress along one axis, in pixels of the picture.
struct Progress {
    Start: f64,
    Step: f64,
    Across: f64,
}
impl Progress {
    /// Finds the small change that advances by one equal step a look, while
    /// its other coordinate stays. Sign is the direction it was sent in.
    fn Find(
        Seen: &[(Spot, Vec<Spot>)],
        Along: bool,
        Sign: f64,
        Size: f64,
        Least: f64,
    ) -> Option<Self> {
        let Turn = |(X, Y): Spot| if Along { (X, Y) } else { (Y, X) };
        let Points: Vec<Vec<Spot>> = Seen
            .iter()
            .map(|(_, Found)| Found.iter().copied().map(Turn).collect())
            .collect();
        let mut Best: Vec<(f64, Spot)> = vec![];
        for (First, Starts) in Points.iter().enumerate() {
            for (Second, Ends) in Points.iter().enumerate().skip(First + 1) {
                for (A, B) in Starts
                    .iter()
                    .flat_map(|A| Ends.iter().map(move |B| (*A, *B)))
                {
                    let Step = (B.0 - A.0) / (Second - First) as f64;
                    if Step * Sign < Least || (A.1 - B.1).abs() > 2.0 {
                        continue;
                    }
                    let Group: Vec<_> = Points
                        .iter()
                        .enumerate()
                        .filter_map(|(Index, Found)| {
                            let At = A.0 + Step * (Index as f64 - First as f64);
                            let Near =
                                |P: &&Spot| (P.0 - At).abs() <= 3.0 && (P.1 - A.1).abs() <= 2.0;
                            Some((Index as f64, *Found.iter().find(Near)?))
                        })
                        .collect();
                    let Expected = (0..Points.len())
                        .filter(|Index| {
                            let At = A.0 + Step * (*Index as f64 - First as f64);
                            (0.03 * Size..0.97 * Size).contains(&At)
                        })
                        .count();
                    if Group.len() > Best.len() && Group.len() * 5 >= Expected * 3 {
                        Best = Group;
                    }
                }
            }
        }
        if Best.len() < 3 {
            return None;
        }
        // A descending axis is fitted as an ascending one.
        let Line = Axis::Fit(Best.iter().map(|(Index, At)| (*Index, At.0 * Sign)))?;
        Some(Self {
            Start: Line.Start * Sign,
            Step: Line.Span * Sign,
            Across: Best.iter().map(|(_, At)| At.1).sum::<f64>() / Best.len() as f64,
        })
    }
}

/// The ways out, each from a point on that edge. Time allows for about six, so
/// the likely ones come first: monitors side by side mostly share their top or
/// bottom, and one above or below another lies near its middle.
fn Ways() -> impl Iterator<Item = (ScreenSide, ScreenWalkPoint)> {
    [(100_000, 400_000), (900_000, 900_000), (500_000, 100_000)]
        .into_iter()
        .flat_map(|(Row, Column)| {
            let At = |X, Y| ScreenWalkPoint { X, Y };
            [
                (ScreenSide::Right, At(1_000_000, Row)),
                (ScreenSide::Left, At(0, Row)),
                (ScreenSide::Down, At(Column, 1_000_000)),
                (ScreenSide::Up, At(Column, 0)),
            ]
        })
}

pub(super) async fn Find(
    Mouse: &mut dyn Pointer,
    View: &dyn View,
    InputRevision: u64,
    Settle: Duration,
    Until: Instant,
) -> Result<Option<ScreenPlacement>> {
    for (Toward, Anchor) in Ways() {
        if Instant::now() >= Until {
            break;
        }
        let Along = matches!(Toward, ScreenSide::Right | ScreenSide::Left);
        let Sign = match Toward {
            ScreenSide::Right | ScreenSide::Down => -1,
            ScreenSide::Left | ScreenSide::Up => 1,
        };
        let Range = Mouse.Range();
        let Advance = |Count: i32| {
            let To = if Along {
                Stand {
                    X: (Count, 0),
                    Y: (0, 0),
                }
            } else {
                Stand {
                    X: (0, 0),
                    Y: (Count, 0),
                }
            };
            Stand::default().Moves(To)
        };
        let Stops: Vec<_> = (0..Looks)
            .map(|Index| {
                let Moves = if Index == 0 {
                    Route(&Anchor, &Toward, Stretch as u64, Range)
                } else {
                    Advance(Sign * Stretch)
                };
                (Moves, (0.0, 0.0))
            })
            .collect();
        let Seen = Trace(Mouse, &[View], &Stops, Settle).await?.remove(0);
        let Size = if Along { Seen.Columns } else { Seen.Rows };
        let Least = Size * 0.02;
        let Some(Line) = Progress::Find(&Seen.Seen, Along, Sign.into(), Size, Least) else {
            continue;
        };
        // The look closest to the middle is where the walk enters.
        let Middle = ((Size / 2.0 - Line.Start) / Line.Step).round();
        let Look = Middle.clamp(0.0, (Looks - 1) as f64);
        let Entered = Line.Start + Line.Step * Look;
        let Gain = (Line.Step / f64::from(Sign * Stretch)).abs();
        let (Entry, Coarse) = if Along {
            ((Entered, Line.Across), (Gain, 0.0))
        } else {
            ((Line.Across, Entered), (0.0, Gain))
        };
        let Found = Search {
            Anchor,
            Toward,
            Back: (Look as u64 + 1) * Stretch as u64,
            Entry,
            Coarse,
            Size: (Seen.Columns, Seen.Rows),
            Here: None,
        };
        if let Some(Place) = Found
            .Refine(Mouse, View, InputRevision, Settle, Along, Seen.Width)
            .await?
        {
            return Ok(Some(Place));
        }
    }
    Ok(None)
}

/// A way that reached the screen. Distances are in pixels of the picture.
struct Search {
    Anchor: ScreenWalkPoint,
    Toward: ScreenSide,
    Back: u64,
    Entry: Spot,
    Coarse: Spot,
    Size: Spot,
    /// Where the pointer was left. Before the first walk it is nowhere.
    Here: Option<Stand>,
}
impl Search {
    fn To(&mut self, To: Stand, Range: u32) -> Vec<Go> {
        match self.Here.replace(To) {
            Some(Here) => Here.Moves(To),
            None => {
                let mut Moves = Route(&self.Anchor, &self.Toward, self.Back, Range);
                Moves.extend(Stand::default().Moves(To));
                Moves
            }
        }
    }
    /// Follows one axis from the entry towards the roomier side. Yields the
    /// distance of one move.
    async fn Measure(
        &mut self,
        Mouse: &mut dyn Pointer,
        View: &dyn View,
        Settle: Duration,
        Along: bool,
        (Coarse, Fine): (i32, i32),
        Least: f64,
    ) -> Result<Option<f64>> {
        let (At, Size) = if Along {
            (self.Entry.0, self.Size.0)
        } else {
            (self.Entry.1, self.Size.1)
        };
        let Sign = if At < Size / 2.0 { 1 } else { -1 };
        let Stops: Vec<_> = (0..6)
            .map(|Index| {
                let Each = (Sign * Index * Coarse, Sign * Index * Fine);
                let To = if Along {
                    Stand { X: Each, Y: (0, 0) }
                } else {
                    Stand { X: (0, 0), Y: Each }
                };
                (self.To(To, Mouse.Range()), (0.0, 0.0))
            })
            .collect();
        let Seen = Trace(Mouse, &[View], &Stops, Settle).await?.remove(0);
        let Line = Progress::Find(&Seen.Seen, Along, Sign.into(), Size, Least);
        Ok(Line.map(|Line| Line.Step.abs() / f64::from(Coarse.max(Fine))))
    }
    async fn Refine(
        mut self,
        Mouse: &mut dyn Pointer,
        View: &dyn View,
        InputRevision: u64,
        Settle: Duration,
        Along: bool,
        Width: f64,
    ) -> Result<Option<ScreenPlacement>> {
        let Size = self.Size;
        let Scaled = Width / Size.0;
        let Limit = (Size.0.min(Size.1) * Scaled * 0.005).max(6.0);
        let Found = self
            .Measure(Mouse, View, Settle, !Along, (1, 0), 4.0)
            .await?;
        let Some(Gain) = Found else {
            return Ok(None);
        };
        if Along {
            self.Coarse.1 = Gain;
        } else {
            self.Coarse.0 = Gain;
        }
        if !self.Spread(Mouse, View, Settle, Limit / Scaled).await? {
            return Ok(None);
        }
        let Steps = (0, 10);
        let (Some(FineX), Some(FineY)) = (
            self.Measure(Mouse, View, Settle, true, Steps, 2.0).await?,
            self.Measure(Mouse, View, Settle, false, Steps, 2.0).await?,
        ) else {
            return Ok(None);
        };
        let Part = |Pixels: f64, Size: f64| {
            let Value = (Pixels / Size * Whole).round();
            (1.0..=Whole).contains(&Value).then_some(Value as u64)
        };
        let Pair = |At: Spot| Some((Part(At.0, Size.0)?, Part(At.1, Size.1)?));
        let (Some(Entry), Some(Coarse), Some(Fine)) =
            (Pair(self.Entry), Pair(self.Coarse), Pair((FineX, FineY)))
        else {
            return Ok(None);
        };
        let Walk = ScreenWalk {
            Entry: ScreenWalkPoint {
                X: Entry.0,
                Y: Entry.1,
            },
            Coarse: ScreenWalkStride {
                X: Coarse.0,
                Y: Coarse.1,
            },
            Fine: ScreenWalkStride {
                X: Fine.0,
                Y: Fine.1,
            },
            Anchor: self.Anchor,
            Toward: self.Toward,
            Back: self.Back,
        };
        let Worst = Check(Mouse, View, &Walk, Settle, Limit / Scaled).await?;
        Ok(Worst.map(|Worst| ScreenPlacement {
            InputRevision,
            Area: None,
            Walk: Some(Walk),
            MaximumError: (Worst * Scaled * 100.0).round() as u64,
            ErrorLimit: (Limit * 100.0).round() as u64,
        }))
    }
    /// Measures the entry and the coarse moves over the whole screen.
    async fn Spread(
        &mut self,
        Mouse: &mut dyn Pointer,
        View: &dyn View,
        Settle: Duration,
        Limit: f64,
    ) -> Result<bool> {
        let Size = self.Size;
        let Count = |At: f64, Size: f64, Entry: f64, Gain: f64| {
            (((0.5 + (At - 0.5) * 1.2) * Size - Entry) / Gain).round() as i32
        };
        let mut Stops = vec![];
        for (X, Y) in Scatter(3, 3) {
            let To = Stand {
                X: (Count(X, Size.0, self.Entry.0, self.Coarse.0), 0),
                Y: (Count(Y, Size.1, self.Entry.1, self.Coarse.1), 0),
            };
            let Moves = self.To(To, Mouse.Range());
            let Label = |Count: i32| 0.5 + f64::from(Count) / Spacing;
            Stops.push((Moves, (Label(To.X.0), Label(To.Y.0))));
        }
        let Seen = Trace(Mouse, &[View], &Stops, Settle).await?.remove(0).Seen;
        let Some(Fit) = Fit::Find(&Seen, Size, Limit, 6) else {
            return Ok(false);
        };
        self.Entry = (Fit.X.At(0.5), Fit.Y.At(0.5));
        self.Coarse = (Fit.X.Span / Spacing, Fit.Y.Span / Spacing);
        Ok(true)
    }
}
/// Walks the whole way to three places, as a step does. Yields the worst error
/// when the pointer is seen where it should be at each of them.
async fn Check(
    Mouse: &mut dyn Pointer,
    View: &dyn View,
    Walk: &ScreenWalk,
    Settle: Duration,
    Limit: f64,
) -> Result<Option<f64>> {
    let Stops: Vec<_> = [(0.1, 0.1), (0.9, 0.9), (0.5, 0.5)]
        .into_iter()
        .map(|At| {
            let mut Moves = Route(&Walk.Anchor, &Walk.Toward, Walk.Back, Mouse.Range());
            Moves.extend(Stand::default().Moves(Stand::Nearest(Walk, At)));
            (Moves, At)
        })
        .collect();
    let Seen = Trace(Mouse, &[View], &Stops, Settle).await?.remove(0);
    let Errors: Vec<f64> = Seen
        .Seen
        .iter()
        .filter_map(|((X, Y), Changes)| {
            let (X, Y) = (X * Seen.Columns, Y * Seen.Rows);
            Changes
                .iter()
                .map(|At| (At.0 - X).hypot(At.1 - Y))
                .min_by(f64::total_cmp)
                .filter(|Away| *Away <= Limit)
        })
        .collect();
    Ok((Errors.len() == Seen.Seen.len()).then(|| Errors.into_iter().fold(0.0, f64::max)))
}

#[cfg(test)]
mod Tests;
