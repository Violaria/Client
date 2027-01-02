//! Where each screen lies on the computer's desktop. The pointer is moved,
//! never pressed, and found again as the one thing that moved in the picture.
use super::{
    Missing,
    Node::{Picture, Pointer},
    Walk::{Calm, Go, Pace},
};
use ArmillaryProtocol::{ScreenArea, ScreenPlacement};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::future::BoxFuture;
use image::RgbImage;
use std::{collections::BTreeSet, time::Duration};

mod Walks;

type Result<T> = std::result::Result<T, Missing>;
type Spot = (f64, f64);
const Whole: f64 = 1_000_000.0;
/// The helper releases a pointer that goes quiet, so it is told its place
/// again while the pictures are compared.
const Alive: Duration = Duration::from_millis(500);
/// One captured screen: its picture and the size the source reports for it.
pub(super) trait View: Send + Sync {
    fn Read(&self) -> BoxFuture<'_, Result<(Picture, u32)>>;
}

/// The linear relation of one axis: pixel = Start + Span * desktop fraction.
#[derive(Clone, Copy, Debug)]
struct Axis {
    Start: f64,
    Span: f64,
}
impl Axis {
    fn Fit(Samples: impl Iterator<Item = (f64, f64)> + Clone) -> Option<Self> {
        let Count = Samples.clone().count() as f64;
        let (SumAt, SumPixel) = Samples
            .clone()
            .fold((0.0, 0.0), |(A, P), (At, Pixel)| (A + At, P + Pixel));
        let (MeanAt, MeanPixel) = (SumAt / Count, SumPixel / Count);
        let (Cross, Square) = Samples.fold((0.0, 0.0), |(C, S), (At, Pixel)| {
            let Delta = At - MeanAt;
            (C + Delta * (Pixel - MeanPixel), S + Delta * Delta)
        });
        if Count < 2.0 || Square < 1e-6 || Cross <= 0.0 {
            return None;
        }
        let Span = Cross / Square;
        Some(Self {
            Start: MeanPixel - Span * MeanAt,
            Span,
        })
    }
    fn At(self, Fraction: f64) -> f64 {
        self.Start + self.Span * Fraction
    }
    fn Through(First: (f64, f64), Second: (f64, f64)) -> Option<Self> {
        Self::Fit([First, Second].into_iter())
    }
    /// The part of the desktop that `Pixels` cover, as start and length.
    fn Extent(self, Pixels: f64) -> (f64, f64) {
        (-self.Start / self.Span, Pixels / self.Span)
    }
    /// A screen ends with the desktop. What only leans towards the pointer,
    /// like a figure that looks at it, would be far larger.
    fn Within(self, Pixels: f64, Slack: f64) -> bool {
        let (Start, Length) = self.Extent(Pixels);
        Start >= -Slack && Start + Length <= 1.0 + Slack
    }
}
#[derive(Debug)]
struct Fit {
    X: Axis,
    Y: Axis,
    Worst: f64,
}
impl Fit {
    /// Finds the screen on which most points that lie on it show a change
    /// where the pointer should be. Each point brings every change seen.
    fn Find(
        Seen: &[(Spot, Vec<Spot>)],
        (Columns, Rows): Spot,
        Limit: f64,
        Least: usize,
    ) -> Option<Self> {
        let Agreeing = |X: Axis, Y: Axis| -> Vec<(Spot, Spot)> {
            let Away = |At: Spot, Seen: Spot| (X.At(At.0) - Seen.0).hypot(Y.At(At.1) - Seen.1);
            Seen.iter()
                .filter_map(|(At, Changes)| {
                    let Nearest = Changes
                        .iter()
                        .min_by(|A, B| Away(*At, **A).total_cmp(&Away(*At, **B)))?;
                    (Away(*At, *Nearest) <= Limit).then_some((*At, *Nearest))
                })
                .collect()
        };
        let mut Best = vec![];
        for (Index, (From, Starts)) in Seen.iter().enumerate() {
            for (To, Ends) in &Seen[Index + 1..] {
                for (Start, End) in Starts
                    .iter()
                    .flat_map(|Start| Ends.iter().map(move |End| (Start, End)))
                {
                    let (Some(X), Some(Y)) = (
                        Axis::Through((From.0, Start.0), (To.0, End.0)),
                        Axis::Through((From.1, Start.1), (To.1, End.1)),
                    ) else {
                        continue;
                    };
                    if X.Within(Columns, 0.06) && Y.Within(Rows, 0.06) {
                        let Group = Agreeing(X, Y);
                        if Group.len() > Best.len() {
                            Best = Group;
                        }
                    }
                }
            }
        }
        let Found = Self::Agree(Best, Limit, Least)?;
        let On = |Axis: Axis, At: f64, Pixels: f64| {
            (0.03 * Pixels..0.97 * Pixels).contains(&Axis.At(At))
        };
        let Expected = Seen
            .iter()
            .filter(|(At, _)| On(Found.X, At.0, Columns) && On(Found.Y, At.1, Rows))
            .count();
        (Agreeing(Found.X, Found.Y).len() * 5 >= Expected * 3).then_some(Found)
    }
    /// Drops the sample that disagrees most until the rest agree within Limit.
    fn Agree(mut Samples: Vec<(Spot, Spot)>, Limit: f64, Least: usize) -> Option<Self> {
        loop {
            let Distinct = |Pick: fn(&(Spot, Spot)) -> f64| {
                Samples
                    .iter()
                    .map(|Sample| (Pick(Sample) * Whole) as u64)
                    .collect::<BTreeSet<_>>()
                    .len()
            };
            if Samples.len() < Least || Distinct(|S| S.0.0) < 2 || Distinct(|S| S.0.1) < 2 {
                return None;
            }
            let X = Axis::Fit(Samples.iter().map(|(At, Seen)| (At.0, Seen.0)))?;
            let Y = Axis::Fit(Samples.iter().map(|(At, Seen)| (At.1, Seen.1)))?;
            let (Index, Worst) = Samples
                .iter()
                .map(|(At, Seen)| (X.At(At.0) - Seen.0).hypot(Y.At(At.1) - Seen.1))
                .enumerate()
                .max_by(|A, B| A.1.total_cmp(&B.1))?;
            if Worst <= Limit {
                return Some(Self { X, Y, Worst });
            }
            Samples.swap_remove(Index);
        }
    }
}

fn Decode(Picture: &Picture) -> Result<RgbImage> {
    let Bytes = STANDARD
        .decode(&Picture.Jpeg)
        .map_err(|_| Missing::Calibration)?;
    Ok(image::load_from_memory(&Bytes)
        .map_err(|_| Missing::Calibration)?
        .to_rgb8())
}
/// What the screen shows without the pointer: each place is free of it in
/// most frames, so the middle value of each channel is the screen itself.
fn Background(Frames: &[RgbImage]) -> Option<RgbImage> {
    let First = Frames.first()?;
    if Frames.len() < 3 || Frames.iter().any(|F| F.dimensions() != First.dimensions()) {
        return None;
    }
    let Step = Frames.len().div_ceil(9);
    let Used: Vec<&[u8]> = Frames
        .iter()
        .step_by(Step)
        .map(|F| &F.as_raw()[..])
        .collect();
    let mut Values = vec![0; Used.len()];
    let Data = (0..First.len())
        .map(|Index| {
            for (Value, Frame) in Values.iter_mut().zip(&Used) {
                *Value = Frame[Index];
            }
            let Middle = Values.len() / 2;
            *Values.select_nth_unstable(Middle).1
        })
        .collect();
    RgbImage::from_raw(First.width(), First.height(), Data)
}
/// The upper left corners of the small things that are not background, the
/// largest first. For an arrow that corner is its hot spot.
fn Changes(Background: &RgbImage, Frame: &RgbImage) -> Vec<Spot> {
    const Gap: i64 = 2;
    const Most: usize = 16;
    // An arrow on a large desktop is a few pixels of the reduced picture.
    const Least: usize = 2;
    let (Width, Height) = (i64::from(Frame.width()), i64::from(Frame.height()));
    let mut Open: BTreeSet<(i64, i64)> = Frame
        .enumerate_pixels()
        .filter(|(X, Y, Pixel)| {
            let Before = Background.get_pixel(*X, *Y);
            Pixel
                .0
                .iter()
                .zip(Before.0)
                .any(|(A, B)| A.abs_diff(B) > 56)
        })
        .map(|(X, Y, _)| (i64::from(Y), i64::from(X)))
        .collect();
    let Largest = (Width.max(Height) / 12).max(24);
    let mut Found: Vec<(usize, Spot)> = vec![];
    while let Some(Seed) = Open.pop_first() {
        let (mut Queue, mut Count) = (vec![Seed], 0);
        let (mut Top, mut Bottom, mut Left, mut Right) = (Height, 0, Width, 0);
        while let Some((Y, X)) = Queue.pop() {
            Count += 1;
            (Top, Bottom) = (Top.min(Y), Bottom.max(Y));
            (Left, Right) = (Left.min(X), Right.max(X));
            for Row in Y - Gap..=Y + Gap {
                for Column in X - Gap..=X + Gap {
                    if Open.remove(&(Row, Column)) {
                        Queue.push((Row, Column));
                    }
                }
            }
        }
        if Count >= Least && Bottom - Top < Largest && Right - Left < Largest {
            Found.push((Count, (Left as f64, Top as f64)));
        }
    }
    Found.sort_by_key(|(Count, _)| std::cmp::Reverse(*Count));
    Found.into_iter().take(Most).map(|(_, Spot)| Spot).collect()
}

/// What one view showed: its picture and source sizes, and what had changed
/// on it at each point.
struct Track {
    Columns: f64,
    Rows: f64,
    Width: f64,
    Seen: Vec<(Spot, Vec<Spot>)>,
}
impl Track {
    fn Roughly(&self) -> Option<Fit> {
        let Size = (self.Columns, self.Rows);
        Fit::Find(&self.Seen, Size, self.Columns / 40.0, 4)
    }
}
/// Moves that lead to one place, and what that place is called in a fit.
type Stop = (Vec<Go>, Spot);
fn Absolute(Points: &[Spot], Range: u32) -> Vec<Stop> {
    let Range = f64::from(Range);
    let Step = |Fraction: f64| (Fraction.clamp(0.0, 1.0) * Range).round();
    Points
        .iter()
        .map(|(X, Y)| {
            let (X, Y) = (Step(*X), Step(*Y));
            (vec![Go::To(X as u32, Y as u32)], (X / Range, Y / Range))
        })
        .collect()
}
/// Makes the stops in turn and follows the pointer on every view.
async fn Trace(
    Mouse: &mut dyn Pointer,
    Views: &[&dyn View],
    Stops: &[Stop],
    Settle: Duration,
) -> Result<Vec<Track>> {
    let mut Frames = vec![Vec::with_capacity(Stops.len()); Views.len()];
    let Sent: Vec<Spot> = Stops.iter().map(|(_, At)| *At).collect();
    let mut Resting = Go::By(0, 0);
    for (Moves, _) in Stops {
        for Move in Moves {
            match *Move {
                Go::To(X, Y) => Mouse.Move(X, Y).await?,
                Go::By(X, Y) => {
                    let Next = tokio::time::Instant::now() + Pace.min(Settle);
                    Mouse.Shift(X, Y).await?;
                    tokio::time::sleep_until(Next).await;
                }
                Go::Rest => tokio::time::sleep(Calm.min(Settle)).await,
            }
        }
        if let Some(Last) = Moves.last() {
            Resting = match Last {
                Go::To(..) => *Last,
                Go::By(..) | Go::Rest => Go::By(0, 0),
            };
        }
        tokio::time::sleep(Settle).await;
        for (View, List) in Views.iter().zip(&mut Frames) {
            List.push(View.Read().await?);
        }
    }
    let mut Work = tokio::task::spawn_blocking(move || {
        Frames
            .iter()
            .map(|List| {
                let Images = List
                    .iter()
                    .map(|(Picture, _)| Decode(Picture))
                    .collect::<Result<Vec<_>>>()?;
                let Still = Background(&Images).ok_or(Missing::Calibration)?;
                let (_, Width) = List.last().ok_or(Missing::Calibration)?;
                Ok(Track {
                    Columns: Still.width().into(),
                    Rows: Still.height().into(),
                    Width: (*Width).into(),
                    Seen: Sent
                        .iter()
                        .zip(&Images)
                        .map(|(At, Image)| (*At, Changes(&Still, Image)))
                        .collect(),
                })
            })
            .collect()
    });
    loop {
        tokio::select! {
            Found = &mut Work => return Found.map_err(|_| Missing::Calibration)?,
            () = tokio::time::sleep(Alive) => {
                match Resting {
                    Go::To(X, Y) => Mouse.Move(X, Y).await?,
                    Go::By(X, Y) => Mouse.Shift(X, Y).await?,
                    Go::Rest => {}
                }
            }
        }
    }
}

/// The middles of a grid's cells. Each step differs from the one before, so
/// a picture that is one move behind does not look like a shifted screen.
fn Scatter(Columns: usize, Rows: usize) -> impl Iterator<Item = Spot> {
    let Count = Columns * Rows;
    let Span = Count.next_power_of_two();
    // Triangular numbers reach every remainder of a power of two once.
    (0..Span)
        .map(move |Step| Step * (Step + 1) / 2 % Span)
        .filter(move |Cell| *Cell < Count)
        .map(move |Cell| {
            let Middle = |Index: usize, Parts: usize| (Index as f64 + 0.5) / Parts as f64;
            (
                Middle(Cell % Columns, Columns),
                Middle(Cell / Columns, Rows),
            )
        })
}
/// Finds each view on the desktop, then measures it with nine points of its own.
/// A view absolute positions do not reach is looked for with relative moves. A
/// view the pointer cannot be followed on yields nothing. When that is every
/// view, the computer or its picture may lag and gets more time once.
pub(super) async fn Measure(
    Mouse: &mut dyn Pointer,
    Views: &[&dyn View],
    InputRevision: u64,
    Settle: Duration,
) -> Result<Vec<Option<ScreenPlacement>>> {
    /// The whole calibration has 50 seconds, and a walk needs 20 to measure.
    const Search: Duration = Duration::from_secs(20);
    let Until = tokio::time::Instant::now() + Search;
    let mut Found = Attempt(Mouse, Views, InputRevision, Settle).await?;
    for (View, Place) in Views.iter().zip(&mut Found) {
        if Place.is_none() {
            // An input without relative moves has no other way.
            *Place = match Walks::Find(Mouse, *View, InputRevision, Settle, Until).await {
                Err(Missing::Pointer) => None,
                Walked => Walked?,
            };
        }
    }
    if Found.iter().any(Option::is_some) {
        return Ok(Found);
    }
    Attempt(Mouse, Views, InputRevision, Settle * 3).await
}
async fn Attempt(
    Mouse: &mut dyn Pointer,
    Views: &[&dyn View],
    InputRevision: u64,
    Settle: Duration,
) -> Result<Vec<Option<ScreenPlacement>>> {
    let Points: Vec<_> = Scatter(6, 4).collect();
    let Stops = Absolute(&Points, Mouse.Range());
    let Rough = Trace(Mouse, Views, &Stops, Settle).await?;
    let mut Results = Vec::with_capacity(Views.len());
    for (View, Track) in Views.iter().zip(Rough) {
        let (Columns, Rows) = (Track.Columns, Track.Rows);
        // Previews are scaled down. Errors are stated in the source's pixels.
        let Scale = Track.Width / Columns;
        let Limit = (Columns.min(Rows) * Scale * 0.005).max(6.0);
        let Some(Found) = Track.Roughly() else {
            Results.push(None);
            continue;
        };
        let ((Left, Across), (Top, Down)) = (Found.X.Extent(Columns), Found.Y.Extent(Rows));
        let Inner: Vec<_> = Scatter(3, 3)
            .map(|(X, Y)| {
                let Spread = |Part: f64| 0.5 + (Part - 0.5) * 1.2;
                (Left + Across * Spread(X), Top + Down * Spread(Y))
            })
            .collect();
        let Stops = Absolute(&Inner, Mouse.Range());
        let Fine = Trace(Mouse, &[*View], &Stops, Settle).await?.remove(0).Seen;
        Results.push(
            Fit::Find(&Fine, (Columns, Rows), Limit / Scale, 6)
                .and_then(|Fit| Place(&Fit, (Columns, Rows), Scale, Limit, InputRevision)),
        );
    }
    Ok(Results)
}
fn Place(
    Fit: &Fit,
    (Columns, Rows): Spot,
    Scale: f64,
    Limit: f64,
    InputRevision: u64,
) -> Option<ScreenPlacement> {
    // A screen ends with the desktop. Within the error of measurement an
    // edge that reaches past it is that edge.
    let Side = |Axis: Axis, Pixels: f64| {
        if !Axis.Within(Pixels, 2.0 * Limit / Scale / Axis.Span) {
            return None;
        }
        let (Start, Length) = Axis.Extent(Pixels);
        let From = (Start.clamp(0.0, 1.0) * Whole).round() as u64;
        let To = ((Start + Length).clamp(0.0, 1.0) * Whole).round() as u64;
        (From < To).then(|| (From, To - From))
    };
    let (Left, Width) = Side(Fit.X, Columns)?;
    let (Top, Height) = Side(Fit.Y, Rows)?;
    Some(ScreenPlacement {
        InputRevision,
        Area: Some(ScreenArea {
            Left,
            Top,
            Width,
            Height,
        }),
        Walk: None,
        MaximumError: (Fit.Worst * Scale * 100.0).round() as u64,
        ErrorLimit: (Limit * 100.0).round() as u64,
    })
}

#[cfg(test)]
mod Tests {
    use super::*;
    use image::{Rgb, codecs::jpeg::JpegEncoder};
    use std::{
        sync::{Arc, Mutex},
        time::Instant,
    };

    /// A desktop with monitors on it. The pointer is drawn where it was moved.
    #[derive(Clone)]
    struct Desktop(Arc<Mutex<Vec<(Instant, Spot)>>>);
    struct Monitor {
        Desktop: Desktop,
        /// Left, top, width and height as fractions of the desktop.
        Area: [f64; 4],
        Shows: bool,
        /// The height of the pointer in pixels.
        Arrow: u32,
        /// Figures, larger than the pointer, that turn towards it.
        Eyes: bool,
        /// How far the picture is behind the pointer.
        Lag: Duration,
    }
    impl Pointer for Desktop {
        fn Range(&self) -> u32 {
            4095
        }
        fn Move(&mut self, X: u32, Y: u32) -> BoxFuture<'_, Result<()>> {
            let At = (f64::from(X) / 4095.0, f64::from(Y) / 4095.0);
            self.0.lock().unwrap().push((Instant::now(), At));
            Box::pin(async { Ok(()) })
        }
        fn Close(self: Box<Self>) -> BoxFuture<'static, Result<()>> {
            Box::pin(async { Ok(()) })
        }
    }
    impl View for Monitor {
        fn Read(&self) -> BoxFuture<'_, Result<(Picture, u32)>> {
            let Moves = self.Desktop.0.lock().unwrap().clone();
            let (X, Y) = Moves
                .into_iter()
                .rfind(|(Moved, _)| Moved.elapsed() >= self.Lag)
                .map_or((0.0, 0.0), |(_, At)| At);
            let [Left, Top, Width, Height] = self.Area;
            let mut Image = RgbImage::from_fn(640, 360, |X, Y| {
                Rgb([
                    (X / 4) as u8,
                    (Y / 3) as u8,
                    if X % 90 < 40 { 30 } else { 120 },
                ])
            });
            let Tip = |At: f64, From: f64, Size: f64, Pixels: f64| (At - From) / Size * Pixels;
            let (Column, Row) = (Tip(X, Left, Width, 640.0), Tip(Y, Top, Height, 360.0));
            if self.Eyes {
                for Eye in [280, 340] {
                    let (Left, Top) = (Eye + (X * 14.0) as u32, 200 + (Y * 14.0) as u32);
                    for (Across, Down) in (0..16).flat_map(|X| (0..16).map(move |Y| (X, Y))) {
                        Image.put_pixel(Left + Across, Top + Down, Rgb([250, 250, 250]));
                    }
                }
            }
            if self.Shows && (0.0..640.0).contains(&Column) && (0.0..360.0).contains(&Row) {
                for Down in 0..self.Arrow {
                    for Across in 0..=Down * 2 / 3 {
                        let (X, Y) = (Column as u32 + Across, Row as u32 + Down);
                        if X < 640 && Y < 360 {
                            Image.put_pixel(X, Y, Rgb([255, 255, 255]));
                        }
                    }
                }
            }
            let mut Bytes = vec![];
            JpegEncoder::new_with_quality(&mut Bytes, 78)
                .encode_image(&Image)
                .unwrap();
            Box::pin(async move {
                Ok((
                    Picture {
                        Readable: None,
                        GeometryId: String::new(),
                        Stable: true,
                        Changed: false,
                        Jpeg: STANDARD.encode(Bytes),
                    },
                    1280,
                ))
            })
        }
    }

    #[tokio::test]
    async fn EachMonitorIsPlacedOnTheSharedDesktop() {
        let mut Mouse = Desktop(Arc::default());
        let Areas = [[0.0, 0.0, 0.5, 1.0], [0.5, 0.25, 0.5, 0.75]];
        let Views = Areas.map(|Area| Monitor {
            Desktop: Mouse.clone(),
            Area,
            Shows: true,
            Arrow: 12,
            Eyes: false,
            Lag: Duration::ZERO,
        });
        let Blind = Monitor {
            Desktop: Mouse.clone(),
            Area: [0.0, 0.0, 1.0, 1.0],
            Shows: false,
            Arrow: 12,
            Eyes: true,
            Lag: Duration::ZERO,
        };
        let Found = Measure(
            &mut Mouse,
            &[&Views[0], &Views[1], &Blind],
            4,
            Duration::ZERO,
        )
        .await
        .unwrap();
        for (Area, Found) in Areas.iter().zip(&Found) {
            let P = Found.as_ref().unwrap();
            assert_eq!((P.InputRevision, P.ErrorLimit), (4, 600));
            assert!(P.MaximumError <= P.ErrorLimit, "{P:?}");
            let P = P.Area.as_ref().unwrap();
            for (Measured, Real) in [P.Left, P.Top, P.Width, P.Height].into_iter().zip(Area) {
                assert!((Measured as f64 / Whole - Real).abs() < 0.006, "{P:?}");
            }
        }
        assert!(Found[2].is_none());
    }

    #[tokio::test]
    async fn ALaggingPictureIsGivenMoreTime() {
        let mut Mouse = Desktop(Arc::default());
        let View = Monitor {
            Desktop: Mouse.clone(),
            Area: [0.0, 0.0, 1.0, 1.0],
            Shows: true,
            Arrow: 12,
            Eyes: false,
            Lag: Duration::from_millis(150),
        };
        let Settle = Duration::from_millis(60);
        let Found = Measure(&mut Mouse, &[&View], 1, Settle).await.unwrap();
        let P = Found[0].as_ref().unwrap();
        assert!(P.MaximumError <= P.ErrorLimit, "{P:?}");
        let P = P.Area.as_ref().unwrap();
        assert!(P.Width > 990_000 && P.Height > 990_000, "{P:?}");
    }

    #[tokio::test]
    async fn AFigureThatWatchesThePointerIsNotThePointer() {
        let mut Mouse = Desktop(Arc::default());
        let Views = [[0.0, 0.0, 1.0, 1.0], [0.5, 0.0, 0.5, 1.0]].map(|Area| Monitor {
            Desktop: Mouse.clone(),
            Area,
            Shows: true,
            Arrow: 4,
            Eyes: true,
            Lag: Duration::ZERO,
        });
        for (View, Left) in Views.iter().zip([0, 500_000]) {
            let Found = Measure(&mut Mouse, &[View], 1, Duration::ZERO)
                .await
                .unwrap();
            let P = Found[0].as_ref().unwrap();
            assert!(P.MaximumError <= P.ErrorLimit, "{P:?}");
            assert!(P.Area.as_ref().unwrap().Left.abs_diff(Left) < 6000, "{P:?}");
        }
    }

    #[test]
    fn ScatteredPointsCoverTheGridWithoutRepeatingAStep() {
        for (Columns, Rows) in [(6, 4), (3, 3)] {
            let Points: Vec<_> = Scatter(Columns, Rows).collect();
            let Cells: BTreeSet<_> = Points
                .iter()
                .map(|(X, Y)| ((X * 100.0) as u32, (Y * 100.0) as u32))
                .collect();
            assert_eq!(
                (Points.len(), Cells.len()),
                (Columns * Rows, Columns * Rows)
            );
            // Seen one move late, the points fit no screen.
            let Late: Vec<_> = Points[1..]
                .iter()
                .zip(&Points)
                .map(|(At, Prior)| (*At, vec![(Prior.0 * 1000.0, Prior.1 * 1000.0)]))
                .collect();
            assert!(Fit::Find(&Late, (1000.0, 1000.0), 25.0, 4).is_none());
        }
    }
    #[test]
    fn StraySamplesAreDroppedButTooFewAgreeingOnesAreRefused() {
        let Line = |At: Spot| (At, (10.0 + 600.0 * At.0, 5.0 + 300.0 * At.1));
        let Points = [
            (0.1, 0.1),
            (0.9, 0.1),
            (0.1, 0.9),
            (0.9, 0.9),
            (0.5, 0.5),
            (0.5, 0.1),
        ];
        let mut Samples: Vec<_> = Points.map(Line).into();
        Samples.push(((0.5, 0.9), (20.0, 200.0)));
        let Good = Fit::Agree(Samples.clone(), 3.0, 6).unwrap();
        assert!((Good.X.Span - 600.0).abs() < 1e-6 && Good.Worst < 1e-6);
        assert!(Fit::Agree(Samples, 3.0, 7).is_none());
        let Column: Vec<_> = [0.1, 0.4, 0.7, 0.9].map(|Y| Line((0.3, Y))).into();
        assert!(Fit::Agree(Column, 3.0, 4).is_none());
    }

    #[test]
    fn OnlyASmallChangeIsThePointer() {
        let Plain = RgbImage::new(480, 270);
        let Draw = |Left: u32, Top: u32, Width: u32, Height: u32| {
            let mut Image = Plain.clone();
            for Y in Top..Top + Height {
                for X in Left..Left + Width {
                    Image.put_pixel(X, Y, Rgb([250, 250, 250]));
                }
            }
            Image
        };
        assert_eq!(Changes(&Plain, &Draw(40, 60, 8, 12)), [(40.0, 60.0)]);
        assert!(Changes(&Plain, &Draw(40, 60, 200, 30)).is_empty());
        assert!(Changes(&Plain, &Draw(40, 60, 1, 1)).is_empty());
        assert!(Changes(&Plain, &Plain).is_empty());
    }
}
