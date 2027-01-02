use super::*;
use crate::Screens::Walk::{Calm, Stand};
use image::{Rgb, codecs::jpeg::JpegEncoder};
use std::sync::{Arc, Mutex};

type Box4 = [f64; 4];
/// Monitors side by side in pixels: left, top, width and height. Absolute
/// positions span the first one only. Relative moves are accelerated, and a
/// move soon after a faster one is taken as being as fast.
struct Desktop {
    Monitors: Vec<Box4>,
    At: Mutex<Spot>,
    Speed: Mutex<(Instant, f64)>,
    Moves: Mutex<usize>,
}
impl Desktop {
    fn On(&self, (X, Y): Spot) -> Option<Box4> {
        let Inside = |[Left, Top, Width, Height]: &Box4| {
            (*Left..Left + Width).contains(&X) && (*Top..Top + Height).contains(&Y)
        };
        self.Monitors.iter().copied().find(Inside)
    }
    fn Gain(&self, Counts: f64) -> f64 {
        const Lasting: Duration = Duration::from_millis(150);
        let mut Speed = self.Speed.lock().unwrap();
        let Before = if Speed.0.elapsed() < Lasting {
            Speed.1
        } else {
            0.0
        };
        let Now = Before.max(Counts.abs());
        if Counts != 0.0 {
            *Speed = (Instant::now(), Now);
        }
        Counts * (0.7 + Now / 50.0)
    }
}
struct Hand(Arc<Desktop>);
impl Pointer for Hand {
    fn Range(&self) -> u32 {
        4095
    }
    fn Move(&mut self, X: u32, Y: u32) -> BoxFuture<'_, Result<()>> {
        let [Left, Top, Width, Height] = self.0.Monitors[0];
        let Part = |At: u32, Size: f64| f64::from(At) / 4095.0 * (Size - 1.0);
        *self.0.At.lock().unwrap() = (Left + Part(X, Width), Top + Part(Y, Height));
        Box::pin(async { Ok(()) })
    }
    fn Shift(&mut self, X: i16, Y: i16) -> BoxFuture<'_, Result<()>> {
        let mut At = self.0.At.lock().unwrap();
        let To = (At.0 + self.0.Gain(X.into()), At.1 + self.0.Gain(Y.into()));
        // A pointer that would leave every monitor stops at the edge.
        *At = self.0.On(To).map_or_else(
            || {
                let [Left, Top, Width, Height] = self.0.On(*At).unwrap();
                (
                    To.0.clamp(Left, Left + Width - 1.0),
                    To.1.clamp(Top, Top + Height - 1.0),
                )
            },
            |_| To,
        );
        drop(At);
        *self.0.Moves.lock().unwrap() += 1;
        Box::pin(async { Ok(()) })
    }
    fn Close(self: Box<Self>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}
struct Shown(Arc<Desktop>, usize);
impl View for Shown {
    fn Read(&self) -> BoxFuture<'_, Result<(Picture, u32)>> {
        let [Left, Top, Width, Height] = self.0.Monitors[self.1];
        let At = *self.0.At.lock().unwrap();
        let Scale = 640.0 / Width;
        let Rows = (Height * Scale) as u32;
        let mut Image = RgbImage::from_pixel(640, Rows, Rgb([12, 14, 20]));
        for X in 0..640 {
            Image.put_pixel(X, Rows - 10, Rgb([90, 90, 90]));
        }
        if self.0.On(At) == Some(self.0.Monitors[self.1]) {
            let (X, Y) = ((At.0 - Left) * Scale, (At.1 - Top) * Scale);
            for Down in 0..9 {
                for Across in 0..=Down * 2 / 3 {
                    let (X, Y) = (X as u32 + Across, Y as u32 + Down);
                    if X < 640 && Y < Rows {
                        Image.put_pixel(X, Y, Rgb([255, 255, 255]));
                    }
                }
            }
        }
        let mut Bytes = vec![];
        JpegEncoder::new_with_quality(&mut Bytes, 85)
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
                Width as u32,
            ))
        })
    }
}
fn Arrange(Monitors: &[Box4]) -> (Arc<Desktop>, Hand, Shown) {
    let Desk = Arc::new(Desktop {
        Monitors: Monitors.to_vec(),
        At: Mutex::new((0.0, 0.0)),
        Speed: Mutex::new((Instant::now(), 0.0)),
        Moves: Mutex::new(0),
    });
    (
        Desk.clone(),
        Hand(Desk.clone()),
        Shown(Desk, Monitors.len() - 1),
    )
}
async fn Found(Monitors: &[Box4]) -> (Arc<Desktop>, Hand, Option<ScreenPlacement>) {
    let (Desk, mut Mouse, View) = Arrange(Monitors);
    let Place = Measure(&mut Mouse, &[&View], 7, Duration::from_millis(220))
        .await
        .unwrap()
        .remove(0);
    (Desk, Mouse, Place)
}

const Main: Box4 = [0.0, 0.0, 3840.0, 2160.0];
async fn Reaches(Monitors: &[Box4]) {
    let (Desk, mut Mouse, Place) = Found(Monitors).await;
    let Place = Place.unwrap();
    assert!(Place.Area.is_none() && Place.InputRevision == 7);
    assert!(Place.MaximumError <= Place.ErrorLimit, "{Place:?}");
    let Walk = Place.Walk.unwrap();
    // Every corner and the middle, each with a whole walk.
    for At in [
        (0.01, 0.02),
        (0.99, 0.02),
        (0.01, 0.98),
        (0.99, 0.98),
        (0.5, 0.5),
    ] {
        let mut Moves = Route(&Walk.Anchor, &Walk.Toward, Walk.Back, 4095);
        Moves.extend(Stand::default().Moves(Stand::Nearest(&Walk, At)));
        for Move in Moves {
            match Move {
                Go::To(X, Y) => Mouse.Move(X, Y).await.unwrap(),
                Go::By(X, Y) => Mouse.Shift(X, Y).await.unwrap(),
                Go::Rest => tokio::time::sleep(Calm).await,
            }
            tokio::time::sleep(Pace).await;
        }
        let [Left, Top, Width, Height] = *Monitors.last().unwrap();
        let Here = *Desk.At.lock().unwrap();
        let Away = (Here.0 - Left - At.0 * Width).hypot(Here.1 - Top - At.1 * Height);
        assert!(Away < 8.0, "{At:?} {Away} {Walk:?}");
    }
}
#[tokio::test(start_paused = true)]
async fn AScreenBeyondAnotherOneIsReached() {
    let Between = [3840.0, 0.0, 3840.0, 2160.0];
    Reaches(&[Main, Between, [7680.0, 0.0, 1920.0, 1080.0]]).await;
}
#[tokio::test(start_paused = true)]
async fn AScreenOnTheLeftAtTheBottomIsReached() {
    Reaches(&[Main, [-1920.0, 1080.0, 1920.0, 1080.0]]).await;
}
#[tokio::test(start_paused = true)]
async fn AScreenBelowIsReached() {
    Reaches(&[Main, [0.0, 2160.0, 1920.0, 1080.0]]).await;
}
#[tokio::test(start_paused = true)]
async fn AScreenAboveIsReached() {
    Reaches(&[Main, [1000.0, -1080.0, 1920.0, 1080.0]]).await;
}
#[tokio::test(start_paused = true)]
async fn APrimaryScreenStaysWithAbsolutePositions() {
    let (Desk, _, Place) = Found(&[[0.0, 0.0, 1920.0, 1080.0]]).await;
    assert!(Place.unwrap().Area.is_some());
    assert_eq!(*Desk.Moves.lock().unwrap(), 0);
}
#[tokio::test]
async fn AScreenWithoutThePointerYieldsNothing() {
    let (Desk, mut Mouse, _) = Arrange(&[[0.0, 0.0, 1920.0, 1080.0]]);
    let Other = Arrange(&[[0.0, 0.0, 800.0, 600.0]]).2;
    let Place = Measure(&mut Mouse, &[&Other], 7, Duration::ZERO).await;
    assert_eq!(Place.unwrap(), [None]);
    assert!(*Desk.Moves.lock().unwrap() > 0);
}
