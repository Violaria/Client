//! Native, streaming capture. Device paths and pixel formats stay on this node.
use crate::Screens::Node::{Detail, Picture};
use crate::Screens::{
    Capabilities, Discovery, Distinguish, Missing, Offer, PictureSource, VideoFrame,
};
use ArmillaryProtocol::{ScreenComponent, ScreenParameter};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::future::BoxFuture;
use image::{RgbImage, codecs::jpeg::JpegEncoder};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{Mutex, watch},
    task::JoinHandle,
    time::timeout,
};
use uuid::Uuid;
#[cfg(target_os = "linux")]
mod Linux;
#[cfg(target_os = "linux")]
use Linux::Port;
#[cfg(windows)]
mod Windows;
#[cfg(windows)]
use Windows::Port;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(crate) mod Desktop;
/// One kind of picture source: how its devices are found and filmed.
pub(crate) trait Device: Clone + Send + Sync + 'static {
    const Driver: &'static str;
    type Mode: Send + 'static;
    fn Ports() -> impl Future<Output = Vec<Self>> + Send;
    fn Endpoint(&self) -> &str;
    fn Title(&self) -> Option<String>;
    /// What tells it apart from another one with the same title.
    fn Place(&self) -> Option<String>;
    fn Describe(&self) -> Capabilities {
        Capabilities::default()
    }
    /// The modes a person picks from, with the preferred one first. None when
    /// the system has settled it.
    fn Modes(&self) -> impl Future<Output = io::Result<Option<Vec<Self::Mode>>>> + Send;
    fn Name(Mode: &Self::Mode) -> String;
    fn Present(&self) -> bool;
    /// Whether the system withholds the picture until a person has acted.
    fn Guarded() -> bool {
        false
    }
    /// The programs that record what it plays.
    fn Sound(&self) -> Option<Vec<tokio::process::Command>>;
    /// Films until nobody has asked for a picture for a while.
    fn Run(
        self,
        Mode: Option<Self::Mode>,
        Demand: watch::Receiver<Wanted>,
        Publisher: &mut Publisher,
    ) -> impl Future<Output = io::Result<()>>;
}
/// A display name is optional metadata. Unnamed sources remain distinguishable
/// by their endpoint in discovery. Never substitute a path for a public label.
fn Title(Reported: Option<String>) -> String {
    let Name: String = Reported
        .iter()
        .flat_map(|Name| Name.chars())
        .filter(|Letter| !Letter.is_control())
        .take(96)
        .collect();
    // Linux drivers often repeat the product as "Card: Card".
    let Name = match Name.trim().split_once(": ") {
        Some((Left, Right)) if Left.trim() == Right.trim() => Left.trim(),
        _ => Name.trim(),
    };
    if Name.is_empty() {
        "Video".into()
    } else {
        Name.into()
    }
}
const Idle: Duration = Duration::from_secs(2);
/// The longest side of a picture to watch, and of one a model reads text from.
const Preview: u32 = 1024;
const Readable: u32 = 1568;
/// When a picture was last asked for, and when a readable one was.
#[derive(Clone, Copy)]
pub(crate) struct Wanted {
    At: Instant,
    Readable: Option<Instant>,
}
impl Wanted {
    fn New(Detail: Detail, Prior: Option<Self>) -> Self {
        let At = Instant::now();
        Self {
            At,
            Readable: match Detail {
                Detail::Readable => Some(At),
                Detail::Preview => Prior.and_then(|Prior| Prior.Readable),
            },
        }
    }
    fn Unused(&self) -> bool {
        self.At.elapsed() >= Idle
    }
}
static Frames: AtomicU64 = AtomicU64::new(0);
#[cfg(any(target_os = "linux", windows))]
pub(crate) static Source: Camera<Port> = Camera(Mutex::const_new(BTreeMap::new()));
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(crate) static Screens: Camera<Desktop::Screen> = Camera(Mutex::const_new(BTreeMap::new()));

pub(crate) struct Camera<D: Device>(Mutex<BTreeMap<String, Active<D>>>);
impl<D: Device> Discovery<()> for Camera<D> {
    fn Id(&self) -> &'static str {
        D::Driver
    }
    fn Discover<'a>(&'a self, _: &'a ()) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            let mut Found = Vec::new();
            for Port in D::Ports().await {
                let Ok(Modes) = Port.Modes().await else {
                    continue;
                };
                let mut Parameters = vec![];
                if let Some(Modes) = Modes {
                    let Some(First) = Modes.first() else { continue };
                    Parameters.push(ScreenParameter {
                        Name: "VideoMode".into(),
                        Default: D::Name(First),
                        Choices: Modes.iter().map(D::Name).collect(),
                    });
                }
                Parameters.push(ScreenParameter {
                    Name: "FrameRetention".into(),
                    Default: "Session".into(),
                    Choices: vec!["Session".into(), "Transient".into()],
                });
                let Offer = Offer {
                    Title: Title(Port.Title()),
                    Endpoint: Port.Endpoint().into(),
                    Capabilities: Port.Describe(),
                    Parameters,
                };
                Found.push((Offer, Port.Place()));
                if Found.len() == 32 {
                    break;
                }
            }
            Distinguish(Found)
        })
    }
}

struct Active<D> {
    Port: D,
    Choice: ScreenComponent,
    Demand: watch::Sender<Wanted>,
    Preview: watch::Receiver<Shot>,
    Readable: watch::Receiver<Shot>,
    Worker: JoinHandle<()>,
}
impl<D: Device> Camera<D> {
    /// The picture that answers this request, from a stream that starts when needed.
    async fn Next(
        &self,
        Selection: Option<&ScreenComponent>,
        Detail: Detail,
    ) -> Result<VideoFrame<Picture>, Missing> {
        let Choice = Selection.ok_or(Missing::Source)?;
        let mut Streams = self.0.lock().await;
        Streams.retain(|_, Active| !Active.Worker.is_finished());
        let Key = &Choice.Endpoint;
        if Streams
            .get(Key)
            .is_none_or(|Active| Active.Choice != *Choice || !Active.Port.Present())
        {
            if let Some(Prior) = Streams.remove(Key) {
                drop(Prior.Demand);
                Prior.Worker.await.map_err(|_| Missing::Source)?;
            }
            let Port = D::Ports()
                .await
                .into_iter()
                .find(|Port| Port.Endpoint() == Key)
                .ok_or(Missing::Source)?;
            let Modes = Port.Modes().await.map_err(|_| Missing::Source)?;
            let Mode = Modes
                .map(|Modes| {
                    Modes
                        .into_iter()
                        .find(|Mode| {
                            Choice
                                .Settings
                                .get("VideoMode")
                                .is_none_or(|Value| D::Name(Mode) == *Value)
                        })
                        .ok_or(Missing::InvalidConfiguration)
                })
                .transpose()?;
            let (Demand, IdleTime) = watch::channel(Wanted::New(Detail::Preview, None));
            let mut Publisher = Publisher::New();
            let Watched = Publisher.Preview.subscribe();
            let Read = Publisher.Readable.subscribe();
            let Origin = Port.clone();
            let Worker = tokio::task::spawn_blocking(move || {
                if let Err(Error) = tokio::runtime::Handle::current().block_on(Origin.Run(
                    Mode,
                    IdleTime,
                    &mut Publisher,
                )) {
                    crate::Diagnostic(format_args!("Capture stopped ({:?})", Error.kind()));
                }
            });
            Streams.insert(
                Key.clone(),
                Active {
                    Port,
                    Choice: Choice.clone(),
                    Demand,
                    Preview: Watched,
                    Readable: Read,
                    Worker,
                },
            );
        }
        let Current = Streams.get(Key).ok_or(Missing::Source)?;
        let Prior = *Current.Demand.borrow();
        let mut Receiver = match Detail {
            Detail::Preview => Current.Preview.clone(),
            Detail::Readable => Current.Readable.clone(),
        };
        Receiver.mark_unchanged();
        let Port = Current.Port.clone();
        let Request = Wanted::New(Detail, Some(Prior));
        Current.Demand.send_replace(Request);
        drop(Streams);
        let Latest = timeout(Duration::from_secs(3), async {
            loop {
                Receiver.changed().await.map_err(|_| Missing::Source)?;
                let (Asked, Latest) = Receiver
                    .borrow_and_update()
                    .clone()
                    .ok_or(Missing::Source)?;
                // One that answers an earlier request shows an earlier screen.
                if Detail == Detail::Preview || Asked >= Some(Request.At) {
                    return Ok(Latest);
                }
            }
        })
        .await
        .map_err(|_| Missing::Timeout)??;
        if Receiver.has_changed().is_err() || !Port.Present() {
            return Err(Missing::Source);
        }
        Ok(VideoFrame {
            Number: Latest.Number,
            Width: Latest.Width,
            Height: Latest.Height,
            Rotation: Latest.Rotation,
            Audio: None,
            Picture: Latest.Picture.clone(),
        })
    }
}
impl<D: Device> PictureSource<(), Detail> for Camera<D> {
    type Image = Picture;
    fn Sample<'a>(
        &'a self,
        Selection: Option<&'a ScreenComponent>,
        Detail: Detail,
    ) -> BoxFuture<'a, Result<VideoFrame<Picture>, Missing>> {
        Box::pin(async move {
            let Missed = match self.Next(Selection, Detail).await {
                Err(Missed) => Missed,
                Taken => return Taken,
            };
            // It may ask other programs of the system.
            let Guarded = tokio::task::spawn_blocking(D::Guarded).await;
            Err(if Guarded.is_ok_and(|Guarded| Guarded) {
                Missing::Protected
            } else {
                Missed
            })
        })
    }
    fn Sound<'a>(
        &'a self,
        Selection: &'a ScreenComponent,
    ) -> BoxFuture<'a, Result<Vec<tokio::process::Command>, Missing>> {
        Box::pin(async move {
            let Ports = D::Ports().await;
            let Port = Ports
                .iter()
                .find(|Port| Port.Endpoint() == Selection.Endpoint)
                .ok_or(Missing::Source)?;
            Port.Sound().ok_or(Missing::Sound)
        })
    }
}

/// A picture, and the request for a readable one that it answers.
type Shot = Option<(Option<Instant>, Arc<VideoFrame<Picture>>)>;
/// Where a capture leaves its pictures. Every frame becomes one to watch. A
/// readable one costs several times as much, so each request gets exactly one.
pub(crate) struct Publisher {
    Preview: watch::Sender<Shot>,
    Readable: watch::Sender<Shot>,
    Served: Option<Instant>,
    History: History,
}
impl Publisher {
    fn New() -> Self {
        Self {
            Preview: watch::channel(None).0,
            Readable: watch::channel(None).0,
            Served: None,
            History: History::default(),
        }
    }
    fn Publish(
        &mut self,
        GeometryId: Uuid,
        (Width, Height): (u32, u32),
        Asked: Option<Instant>,
        Draw: impl Fn(u32) -> io::Result<RgbImage>,
    ) -> io::Result<()> {
        let Drawn = |Limit| {
            let Image = Draw(Limit)?;
            let Jpeg = Encode(&Image).ok_or(io::ErrorKind::InvalidData)?;
            io::Result::Ok((Image, Jpeg))
        };
        let (Image, Jpeg) = Drawn(Preview)?;
        let (Changed, Stable) = self.History.Update(&Image, Instant::now());
        let mut Frame = VideoFrame {
            Number: Frames.fetch_add(1, Ordering::Relaxed) + 1,
            Width,
            Height,
            Rotation: 0,
            Audio: None,
            Picture: Picture {
                GeometryId: GeometryId.to_string(),
                Changed,
                Stable,
                Jpeg,
                Readable: None,
            },
        };
        self.Preview
            .send_replace(Some((None, Arc::new(Frame.clone()))));
        if Asked > self.Served {
            self.Served = Asked;
            Frame.Picture.Readable = Some(Drawn(Readable)?.1);
            self.Readable.send_replace(Some((Asked, Arc::new(Frame))));
        }
        Ok(())
    }
}
impl Drop for Publisher {
    fn drop(&mut self) {
        self.Preview.send_replace(None);
        self.Readable.send_replace(None);
    }
}
fn Valid(Width: u32, Height: u32) -> bool {
    (32..=8192).contains(&Width) && (32..=8192).contains(&Height) && Width * Height <= 16_777_216
}
#[cfg(any(test, target_os = "macos", windows))]
fn PackedPixels(Width: u32, Height: u32, Limit: u32, Bytes: &[u8]) -> io::Result<RgbImage> {
    if !Valid(Width, Height) || Bytes.len() != (Width * Height * 4) as usize {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Scaled(Width, Height, Limit, |Left, Top| {
        let Pixel = (4 * (Top * Width + Left)) as usize;
        image::Rgb([Bytes[Pixel + 2], Bytes[Pixel + 1], Bytes[Pixel]])
    }))
}
/// Makes a picture of at most Limit from the source's pixels. Watching takes
/// every so many pixels, which is quick. That drops strokes of small text, so
/// a picture to read is made from all of them.
fn Scaled(
    Width: u32,
    Height: u32,
    Limit: u32,
    Pixel: impl Fn(u32, u32) -> image::Rgb<u8>,
) -> RgbImage {
    let (Columns, Rows) = Fit(Width, Height, Limit);
    if Limit == Preview {
        return RgbImage::from_fn(Columns, Rows, |Column, Row| {
            Pixel(Column * Width / Columns, Row * Height / Rows)
        });
    }
    Reduced(RgbImage::from_fn(Width, Height, Pixel), Columns, Rows)
}
fn Reduced(Image: RgbImage, Columns: u32, Rows: u32) -> RgbImage {
    if Image.dimensions() == (Columns, Rows) {
        return Image;
    }
    image::imageops::resize(
        &Image,
        Columns,
        Rows,
        image::imageops::FilterType::CatmullRom,
    )
}
fn Fit(Width: u32, Height: u32, Limit: u32) -> (u32, u32) {
    let Long = Width.max(Height);
    let Limit = Long.min(Limit);
    (
        (Width * Limit / Long).max(1),
        (Height * Limit / Long).max(1),
    )
}

fn Encode(Image: &RgbImage) -> Option<String> {
    let mut Bytes = vec![];
    for Quality in [78, 50, 30] {
        Bytes.clear();
        JpegEncoder::new_with_quality(&mut Bytes, Quality)
            .encode_image(Image)
            .ok()?;
        if Bytes.len() <= 512 * 1024 {
            return Some(STANDARD.encode(&Bytes));
        }
    }
    None
}

#[derive(Default)]
struct History {
    Anchor: Option<(Instant, Vec<u8>)>,
    Previous: Vec<u8>,
}
impl History {
    fn Update(&mut self, Frame: &RgbImage, Now: Instant) -> (bool, bool) {
        let Grid: Vec<_> = (0..48)
            .flat_map(|Row| {
                (0..96).map(move |Column| {
                    Frame.get_pixel(Column * Frame.width() / 96, Row * Frame.height() / 48)
                })
            })
            .flat_map(|Pixel| Pixel.0)
            .collect();
        let Quiet = |Old: &[u8]| {
            if Old.len() != Grid.len() {
                return false;
            }
            let mut Total = 0;
            let mut Large = 0;
            for (Current, Prior) in Grid.iter().zip(Old) {
                let Delta = Current.abs_diff(*Prior);
                Total += usize::from(Delta);
                Large += usize::from(Delta > 18);
            }
            Total <= Grid.len() * 2 && Large * 100 <= Grid.len()
        };
        let Changed =
            !Quiet(&self.Previous) || self.Anchor.as_ref().is_none_or(|(_, Old)| !Quiet(Old));
        if Changed {
            self.Anchor = Some((Now, Grid.clone()));
        }
        self.Previous = Grid;
        (
            Changed,
            self.Anchor
                .as_ref()
                .is_some_and(|(At, _)| Now.duration_since(*At) >= Duration::from_millis(300)),
        )
    }
}
#[cfg(test)]
mod Tests {
    use super::*;
    #[derive(Clone)]
    struct Locked;
    impl Device for Locked {
        const Driver: &'static str = "Locked";
        type Mode = ();
        async fn Ports() -> Vec<Self> {
            vec![Self]
        }
        fn Endpoint(&self) -> &str {
            "1"
        }
        fn Title(&self) -> Option<String> {
            None
        }
        fn Place(&self) -> Option<String> {
            None
        }
        async fn Modes(&self) -> io::Result<Option<Vec<()>>> {
            Ok(None)
        }
        fn Name((): &()) -> String {
            String::new()
        }
        fn Present(&self) -> bool {
            true
        }
        fn Guarded() -> bool {
            true
        }
        fn Sound(&self) -> Option<Vec<tokio::process::Command>> {
            None
        }
        async fn Run(
            self,
            _: Option<()>,
            _: watch::Receiver<Wanted>,
            _: &mut Publisher,
        ) -> io::Result<()> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }
    #[tokio::test]
    async fn AWithheldPictureSaysThatAPersonHasToAct() {
        let Choice = ScreenComponent {
            Driver: Locked::Driver.into(),
            Endpoint: "1".into(),
            Settings: Default::default(),
        };
        let Taken = Camera::<Locked>(Mutex::default())
            .Sample(Some(&Choice), Detail::Preview)
            .await;
        assert!(matches!(Taken, Err(Missing::Protected)));
    }
    #[test]
    fn UnnamedOrEmptyCaptureLabelsDoNotExposeDevicePaths() {
        assert_eq!(Title(None), "Video");
        assert_eq!(Title(Some(" \n\t".into())), "Video");
        assert_eq!(Title(Some(" Camera\n".into())), "Camera");
        assert_eq!(Title(Some("Camera: Camera".into())), "Camera");
        assert_eq!(Title(Some("Camera: Side".into())), "Camera: Side");
        assert_eq!(Title(Some("界".repeat(105))).chars().count(), 96);
    }
    #[test]
    fn PackedColorIsBoundedAndNeverAcceptsShortBuffers() {
        let Bytes = [17, 41, 93, 0].repeat(43 * 52);
        assert!(PackedPixels(0, 52, Preview, &Bytes).is_err());
        assert!(PackedPixels(43, 52, Preview, &Bytes[1..]).is_err());
        assert!(PackedPixels(u32::MAX, u32::MAX, Preview, &Bytes).is_err());
        let Image = PackedPixels(43, 52, Preview, &Bytes).unwrap();
        assert_eq!(Image.dimensions(), (43, 52));
        assert_eq!(Image.get_pixel(42, 51).0, [93, 41, 17]);
    }
    #[test]
    fn APictureToReadKeepsEveryThinStroke() {
        // One dark column in every eight, as in small text.
        let (Width, Height) = (1920, 40);
        let Bytes: Vec<u8> = (0..Width * Height)
            .flat_map(|Index| [if Index % Width % 8 == 0 { 0 } else { 255 }; 4])
            .collect();
        let Image = PackedPixels(Width, Height, Readable, &Bytes).unwrap();
        assert_eq!(Image.width(), Readable);
        let Row: Vec<u8> = (0..Readable).map(|X| Image.get_pixel(X, 9).0[0]).collect();
        let Strokes = (0..Width / 8).filter(|Stroke| {
            let Middle = (f64::from(Stroke * 8) + 0.5) * f64::from(Readable) / f64::from(Width);
            let At = Middle as usize;
            Row[At.saturating_sub(1)..=At + 1].iter().any(|V| *V < 160)
        });
        assert_eq!(Strokes.count(), (Width / 8) as usize);
    }
    #[test]
    fn ChangeResetsQuietTimeAndThePreviewHasABoundedSize() {
        let mut History = History::default();
        let mut Image = RgbImage::new(119, 53);
        let At = Instant::now();
        assert_eq!(History.Update(&Image, At), (true, false));
        assert_eq!(
            History.Update(&Image, At + Duration::from_millis(299)),
            (false, false)
        );
        assert_eq!(
            History.Update(&Image, At + Duration::from_millis(300)),
            (false, true)
        );
        Image.fill(255);
        assert_eq!(
            History.Update(&Image, At + Duration::from_millis(301)),
            (true, false)
        );
        assert_eq!(Fit(119, 53, Preview), (119, 53));
        assert_eq!(Fit(2304, 4608, Preview), (512, 1024));
        assert_eq!(Fit(1920, 1080, Readable), (1568, 882));
        let Bytes = STANDARD.decode(Encode(&Image).unwrap()).unwrap();
        assert_eq!(image::load_from_memory(&Bytes).unwrap().to_rgb8(), Image);
    }
    #[test]
    fn EachRequestGetsOneReadablePictureAndTheWatcherKeepsTheSmallOnes() {
        let mut Publisher = Publisher::New();
        let (Watched, Read) = (
            Publisher.Preview.subscribe(),
            Publisher.Readable.subscribe(),
        );
        let Drawn = std::cell::RefCell::new(vec![]);
        let mut Show = |Asked| {
            Publisher
                .Publish(Uuid::nil(), (1920, 1080), Asked, |Limit| {
                    Drawn.borrow_mut().push(Limit);
                    let (Columns, Rows) = Fit(1920, 1080, Limit);
                    Ok(RgbImage::new(Columns, Rows))
                })
                .unwrap();
            Drawn.take()
        };
        let Size = |Jpeg: &str| {
            let Bytes = STANDARD.decode(Jpeg).unwrap();
            image::load_from_memory(&Bytes)
                .unwrap()
                .to_rgb8()
                .dimensions()
        };
        assert_eq!(Show(None), [Preview]);
        assert!(Read.borrow().is_none());

        let First = Wanted::New(Detail::Readable, None);
        assert_eq!(Show(First.Readable), [Preview, Readable]);
        let (Asked, Both) = Read.borrow().clone().unwrap();
        assert_eq!(Asked, Some(First.At));
        assert_eq!(Size(&Both.Picture.Jpeg), (1024, 576));
        assert_eq!(Size(Both.Picture.Readable.as_ref().unwrap()), (1568, 882));

        // Watching on costs no further readable picture; a new request does.
        let Later = Wanted::New(Detail::Preview, Some(First));
        assert_eq!(Show(Later.Readable), [Preview]);
        assert!(
            Watched
                .borrow()
                .clone()
                .unwrap()
                .1
                .Picture
                .Readable
                .is_none()
        );
        std::thread::sleep(Duration::from_millis(1));
        let Again = Wanted::New(Detail::Readable, Some(Later));
        assert_eq!(Show(Again.Readable), [Preview, Readable]);

        drop(Publisher);
        assert!(Watched.borrow().is_none() && Read.borrow().is_none());
    }
}
