//! WinRT enumerates source metadata without opening a camera. Only the selected
//! color stream is initialized, with no audio or filesystem access.
use super::*;
use std::collections::BTreeSet;
use windows::{
    Foundation::TypedEventHandler,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::{
        Capture::{
            Frames::{
                MediaFrameReaderAcquisitionMode, MediaFrameReaderStartStatus,
                MediaFrameSourceGroup, MediaFrameSourceInfo, MediaFrameSourceKind,
            },
            MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference,
            MediaStreamType, StreamingCaptureMode,
        },
        MediaProperties::MediaEncodingSubtypes,
    },
    Storage::Streams::{Buffer, DataReader},
};

#[derive(Clone)]
pub(crate) struct Port {
    Endpoint: String,
    Title: Option<String>,
    Group: MediaFrameSourceGroup,
    Info: MediaFrameSourceInfo,
    Connected: Arc<std::sync::atomic::AtomicBool>,
}
pub(crate) struct Mode {
    Width: u32,
    Height: u32,
    Rate: f64,
}
impl Mode {
    fn Name(&self) -> String {
        if self.Width == 0 {
            return "Auto".into();
        }
        format!(
            "{} × {} · {} fps",
            self.Width,
            self.Height,
            (self.Rate * 100.).round() / 100.
        )
    }
}
async fn Ports() -> Vec<Port> {
    let mut Found = Vec::new();
    let Ok(Query) = MediaFrameSourceGroup::FindAllAsync() else {
        return Found;
    };
    let Ok(Groups) = Query.await else {
        return Found;
    };
    for Group in Groups {
        let (Ok(Id), Ok(Sources)) = (Group.Id(), Group.SourceInfos()) else {
            continue;
        };
        let Some(Info) = Sources
            .into_iter()
            .filter(|Info| Info.SourceKind() == Ok(MediaFrameSourceKind::Color))
            .filter_map(|Info| match Info.MediaStreamType().ok()? {
                MediaStreamType::VideoRecord => Some((0, Info)),
                MediaStreamType::VideoPreview => Some((1, Info)),
                _ => None,
            })
            .min_by_key(|(Priority, _)| *Priority)
            .map(|(_, Info)| Info)
        else {
            continue;
        };
        Found.push(Port {
            Endpoint: format!("{:x}", Sha256::digest(Id.to_string_lossy().as_bytes())),
            Title: Group.DisplayName().ok().map(|Name| Name.to_string_lossy()),
            Group,
            Info,
            Connected: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        });
    }
    Found.sort_by(|Left, Right| Left.Endpoint.cmp(&Right.Endpoint));
    Found
}
impl Port {
    async fn Offers(&self) -> io::Result<Vec<Mode>> {
        // Some USB class drivers expose profiles only after initialization.
        let mut Modes = vec![Mode {
            Width: 0,
            Height: 0,
            Rate: 0.,
        }];
        if let Ok(Descriptions) = self.Info.VideoProfileMediaDescription() {
            let mut Names = BTreeSet::new();
            for Item in Descriptions {
                let Mode = Mode {
                    Width: Item.Width()?,
                    Height: Item.Height()?,
                    Rate: Item.FrameRate()?,
                };
                if Valid(Mode.Width, Mode.Height)
                    && (1.0..=241.0).contains(&Mode.Rate)
                    && Names.insert(Mode.Name())
                {
                    Modes.push(Mode);
                    if Modes.len() == 64 {
                        break;
                    }
                }
            }
        }
        Ok(Modes)
    }
}
fn Raster(Bitmap: &SoftwareBitmap, Width: u32, Height: u32, Limit: u32) -> io::Result<RgbImage> {
    if !Valid(Width, Height) || Bitmap.BitmapPixelFormat()? != BitmapPixelFormat::Bgra8 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let Length = 4 * Width * Height;
    let Buffer = Buffer::Create(Length)?;
    Bitmap.CopyToBuffer(&Buffer)?;
    if Buffer.Length()? != Length {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut Bytes = vec![0; Length as usize];
    DataReader::FromBuffer(&Buffer)?.ReadBytes(&mut Bytes)?;
    PackedPixels(Width, Height, Limit, &Bytes)
}
impl Device for Port {
    const Driver: &'static str = "MediaCapture";
    type Mode = Mode;
    fn Ports() -> impl Future<Output = Vec<Self>> + Send {
        Ports()
    }
    fn Endpoint(&self) -> &str {
        &self.Endpoint
    }
    fn Title(&self) -> Option<String> {
        self.Title.clone()
    }
    /// The endpoint already tells equal adapters apart; the port has no short name.
    fn Place(&self) -> Option<String> {
        None
    }
    async fn Modes(&self) -> io::Result<Option<Vec<Mode>>> {
        self.Offers().await.map(Some)
    }
    fn Name(Mode: &Mode) -> String {
        Mode.Name()
    }
    fn Present(&self) -> bool {
        self.Connected.load(Ordering::Acquire)
    }
    /// A capture device on this system gives pictures only.
    fn Sound(&self) -> Option<Vec<tokio::process::Command>> {
        None
    }
    async fn Run(
        self,
        Mode: Option<Mode>,
        Demand: watch::Receiver<Wanted>,
        Publisher: &mut Publisher,
    ) -> io::Result<()> {
        let Mode = Mode.ok_or(io::ErrorKind::InvalidInput)?;
        Run(self, Mode, Demand, Publisher).await
    }
}
async fn Run(
    Port: Port,
    Mode: Mode,
    mut Demand: watch::Receiver<Wanted>,
    Publisher: &mut Publisher,
) -> io::Result<()> {
    let Settings = MediaCaptureInitializationSettings::new()?;
    Settings.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
    Settings.SetSourceGroup(&Port.Group)?;
    Settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
    let Capture = MediaCapture::new()?;
    Capture.InitializeWithSettingsAsync(&Settings)?.await?;
    let Stream = Capture.FrameSources()?.Lookup(&Port.Info.Id()?)?;
    if Mode.Width != 0 {
        let Format = Stream
            .SupportedFormats()?
            .into_iter()
            .find(|Format| {
                let (Ok(Area), Ok(Ratio)) = (Format.VideoFormat(), Format.FrameRate()) else {
                    return false;
                };
                let (Ok(Top), Ok(Bottom)) = (Ratio.Numerator(), Ratio.Denominator()) else {
                    return false;
                };
                Area.Width() == Ok(Mode.Width)
                    && Area.Height() == Ok(Mode.Height)
                    && (f64::from(Top) / f64::from(Bottom) - Mode.Rate).abs() < 0.005
            })
            .ok_or(io::ErrorKind::Unsupported)?;
        Stream.SetFormatAsync(&Format)?.await?;
    }
    let Reader = Capture
        .CreateFrameReaderWithSubtypeAsync(&Stream, &MediaEncodingSubtypes::Bgra8()?)?
        .await?;
    Reader.SetAcquisitionMode(MediaFrameReaderAcquisitionMode::Realtime)?;
    let Ready = Arc::new(tokio::sync::Notify::new());
    let Wake = Ready.clone();
    let Handler = Reader.FrameArrived(&TypedEventHandler::new(move |_, _| {
        Wake.notify_one();
        Ok(())
    }))?;
    if Reader.StartAsync()?.await? != MediaFrameReaderStartStatus::Success {
        return Err(io::ErrorKind::NotConnected.into());
    }
    let Geometry = Uuid::new_v4();
    let mut Size = None;
    let Result: io::Result<()> = async {
        loop {
            tokio::select! {
                Read=timeout(Idle, Ready.notified())=>Read.map_err(|_|io::ErrorKind::TimedOut)?,
                _=Demand.wait_for(|_|false)=>break,
            }
            if Demand.borrow().Unused() {
                break;
            }
            let Frame = Reader.TryAcquireLatestFrame()?;
            let Bitmap = Frame.VideoMediaFrame()?.SoftwareBitmap()?;
            let (Width, Height) = (Bitmap.PixelWidth()? as u32, Bitmap.PixelHeight()? as u32);
            if Size.get_or_insert((Width, Height)) != &(Width, Height)
                || (Mode.Width != 0 && (Width, Height) != (Mode.Width, Mode.Height))
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let Asked = Demand.borrow().Readable;
            Publisher.Publish(Geometry, (Width, Height), Asked, |Limit| {
                Raster(&Bitmap, Width, Height, Limit)
            })?;
            Frame.Close()?;
        }
        Ok(())
    }
    .await;
    Port.Connected.store(false, Ordering::Release);
    Reader.RemoveFrameArrived(Handler)?;
    Reader.StopAsync()?.await?;
    Reader.Close()?;
    Capture.Close()?;
    Result
}
