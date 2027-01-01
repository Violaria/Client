//! Native, streaming capture. Device paths and pixel formats stay on this node.
use crate::Screens::Node::Picture;
use crate::Screens::{Capabilities, Discovery, Missing, Offer, PictureSource, VideoFrame};
use ArmillaryProtocol::{ScreenComponent, ScreenParameter};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::future::BoxFuture;
use image::{RgbImage, codecs::jpeg::JpegEncoder};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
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
use Linux::{Driver, Port, Ports, Run};
#[cfg(windows)]
mod Windows;
#[cfg(windows)]
use Windows::{Driver, Port, Ports, Run};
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
static Frames: AtomicU64 = AtomicU64::new(0);
pub(crate) static Source: Camera = Camera(Mutex::const_new(BTreeMap::new()));

pub(crate) struct Camera(Mutex<BTreeMap<String, Active>>);
impl Discovery<()> for Camera {
    fn Id(&self) -> &'static str {
        Driver
    }
    fn Discover<'a>(&'a self, _: &'a ()) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            let mut Found = Vec::new();
            for Port in Ports().await {
                let Ok(Modes) = Port.Modes().await else {
                    continue;
                };
                let Some(First) = Modes.first() else { continue };
                Found.push(Offer {
                    Title: Title(Port.Title),
                    Endpoint: Port.Endpoint,
                    Capabilities: Capabilities::default(),
                    Parameters: vec![ScreenParameter {
                        Name: "VideoMode".into(),
                        Default: First.Name(),
                        Choices: Modes.into_iter().map(|Mode| Mode.Name()).collect(),
                    }],
                });
                if Found.len() == 32 {
                    break;
                }
            }
            Found
        })
    }
}

struct Active {
    Port: Port,
    Choice: ScreenComponent,
    Demand: watch::Sender<Instant>,
    Pictures: watch::Receiver<Option<Arc<VideoFrame<Picture>>>>,
    Worker: JoinHandle<()>,
}
impl PictureSource<(), ()> for Camera {
    type Image = Picture;
    fn Sample<'a>(
        &'a self,
        Selection: Option<&'a ScreenComponent>,
        _: (),
    ) -> BoxFuture<'a, Result<VideoFrame<Picture>, Missing>> {
        Box::pin(async move {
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
                let Port = Ports()
                    .await
                    .into_iter()
                    .find(|Port| Port.Endpoint == *Key)
                    .ok_or(Missing::Source)?;
                let Mode = Port
                    .Modes()
                    .await
                    .map_err(|_| Missing::Source)?
                    .into_iter()
                    .find(|Mode| {
                        Choice
                            .Settings
                            .get("VideoMode")
                            .is_none_or(|Value| Mode.Name() == *Value)
                    })
                    .ok_or(Missing::InvalidConfiguration)?;
                let (Demand, IdleTime) = watch::channel(Instant::now());
                let (Sender, Pictures) = watch::channel(None);
                let Origin = Port.clone();
                let Worker = tokio::task::spawn_blocking(move || {
                    if let Err(Error) = tokio::runtime::Handle::current()
                        .block_on(Run(Origin, Mode, IdleTime, &Sender))
                    {
                        crate::Diagnostic(format_args!("Capture stopped ({:?})", Error.kind()));
                    }
                    Sender.send_replace(None);
                });
                Streams.insert(
                    Key.clone(),
                    Active {
                        Port,
                        Choice: Choice.clone(),
                        Demand,
                        Pictures,
                        Worker,
                    },
                );
            }
            let Current = Streams.get(Key).ok_or(Missing::Source)?;
            Current.Demand.send_replace(Instant::now());
            let mut Receiver = Current.Pictures.clone();
            let Port = Current.Port.clone();
            Receiver.mark_unchanged();
            drop(Streams);
            timeout(Duration::from_secs(3), Receiver.changed())
                .await
                .map_err(|_| Missing::Timeout)?
                .map_err(|_| Missing::Source)?;
            let Latest = Receiver
                .borrow_and_update()
                .clone()
                .ok_or(Missing::Source)?;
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
        })
    }
}

type Pictures = watch::Sender<Option<Arc<VideoFrame<Picture>>>>;
fn Publish(
    Sender: &Pictures,
    History: &mut History,
    GeometryId: Uuid,
    Width: u32,
    Height: u32,
    Frame: &RgbImage,
) -> io::Result<()> {
    let (Changed, Stable) = History.Update(Frame, Instant::now());
    let Jpeg = Encode(Frame).ok_or(io::ErrorKind::InvalidData)?;
    Sender.send_replace(Some(Arc::new(VideoFrame {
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
        },
    })));
    Ok(())
}
fn Valid(Width: u32, Height: u32) -> bool {
    (32..=8192).contains(&Width) && (32..=8192).contains(&Height) && Width * Height <= 16_777_216
}
#[cfg(any(test, windows))]
fn PackedPixels(Width: u32, Height: u32, Bytes: &[u8]) -> io::Result<RgbImage> {
    if !Valid(Width, Height) || Bytes.len() != (Width * Height * 4) as usize {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let (Columns, Rows) = Fit(Width, Height);
    Ok(RgbImage::from_fn(Columns, Rows, |Column, Row| {
        let Pixel = (4 * ((Row * Height / Rows) * Width + Column * Width / Columns)) as usize;
        image::Rgb([Bytes[Pixel + 2], Bytes[Pixel + 1], Bytes[Pixel]])
    }))
}
fn Fit(Width: u32, Height: u32) -> (u32, u32) {
    let Long = Width.max(Height);
    let Limit = Long.min(1024);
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
        assert!(PackedPixels(0, 52, &Bytes).is_err());
        assert!(PackedPixels(43, 52, &Bytes[1..]).is_err());
        assert!(PackedPixels(u32::MAX, u32::MAX, &Bytes).is_err());
        let Image = PackedPixels(43, 52, &Bytes).unwrap();
        assert_eq!(Image.dimensions(), (43, 52));
        assert_eq!(Image.get_pixel(42, 51).0, [93, 41, 17]);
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
        assert_eq!(Fit(119, 53), (119, 53));
        assert_eq!(Fit(2304, 4608), (512, 1024));
        let Bytes = STANDARD.decode(Encode(&Image).unwrap()).unwrap();
        assert_eq!(image::load_from_memory(&Bytes).unwrap().to_rgb8(), Image);
    }
}
