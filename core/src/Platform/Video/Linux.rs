//! Linux nodes enumerate and sample their own streaming interfaces.
use super::*;
use crate::Screens::Motion::Geometry;
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
pub(super) const Driver: &str = "V4L2";
use tokio_linux_video::{
    Device,
    types::{
        BufferType, CapabilityFlag, CaptureParm, ContentType, FourCc, Fract, FrmSizeDiscrete, In,
        Mmap, PixFormat,
    },
};
const CaptureType: BufferType = BufferType::VideoCapture;
#[derive(Clone, Copy, Debug)]
pub(super) struct Mode {
    Encoding: FourCc,
    Width: u32,
    Height: u32,
    Interval: Fract,
}
impl Mode {
    fn Rate(self) -> f64 {
        f64::from(self.Interval.denominator()) / f64::from(self.Interval.numerator())
    }
    /// One name per size and rate. `Rank` keeps the preferred encoding for it.
    pub(super) fn Name(self) -> String {
        format!(
            "{} × {} · {} fps",
            self.Width,
            self.Height,
            (self.Rate() * 100.0).round() / 100.0
        )
    }
    fn Geometry(self, Stream: Uuid) -> Geometry {
        Geometry {
            Width: self.Width,
            Height: self.Height,
            Rotation: 0,
            Generation: Stream.as_u64_pair().0,
        }
    }
}
#[derive(Clone)]
pub(super) struct Port {
    Link: PathBuf,
    Inode: u64,
    pub(super) Endpoint: String,
    pub(super) Title: Option<String>,
}
impl Port {
    pub(super) fn Present(&self) -> bool {
        self.Link
            .metadata()
            .is_ok_and(|Info| Info.ino() == self.Inode)
    }
    async fn Open(&self) -> io::Result<Device> {
        let Device = Device::open(&self.Link).await?;
        use std::os::fd::AsRawFd;
        let Opened = std::fs::metadata(format!("/proc/self/fd/{}", Device.as_raw_fd()))?;
        if Opened.ino() != self.Inode || !self.Present() {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(Device)
    }
    pub(super) async fn Modes(&self) -> io::Result<Vec<Mode>> {
        let Device = self.Open().await?;
        let Report = Device.capabilities().await?;
        let Flags = if Report.capabilities().contains(CapabilityFlag::DeviceCaps) {
            Report.device_capabilities()
        } else {
            Report.capabilities()
        };
        if !CaptureType.is_supported(Flags) || !Flags.contains(CapabilityFlag::Streaming) {
            return Ok(vec![]);
        }
        let mut Choices = Vec::new();
        let mut Formats = Device.formats(CaptureType);
        while let Some(Format) = Formats.fetch_next().await? {
            let Encoding = Format.pixel_format();
            if !matches!(
                Encoding,
                FourCc::Yuyv | FourCc::Nv12 | FourCc::Mjpeg | FourCc::Bgr24
            ) {
                continue;
            }
            let mut Sizes = Device.sizes(Encoding);
            while let Some(Size) = Sizes.fetch_next().await? {
                let Some(Area) = Size.try_ref::<FrmSizeDiscrete>() else {
                    continue;
                };
                let (Width, Height) = (Area.width(), Area.height());
                if !Valid(Width, Height) {
                    continue;
                }
                let mut Intervals = Device.intervals(Encoding, Width, Height);
                while let Some(Value) = Intervals.fetch_next().await? {
                    let Some(&Interval) = Value.try_ref::<Fract>() else {
                        continue;
                    };
                    let Option = Mode {
                        Encoding,
                        Width,
                        Height,
                        Interval,
                    };
                    if (1.0..=241.0).contains(&Option.Rate()) {
                        Choices.push(Option);
                    }
                }
            }
        }
        Ok(Rank(Choices))
    }
}
fn Rank(mut Modes: Vec<Mode>) -> Vec<Mode> {
    Modes.sort_by_key(|Mode| {
        let Area = Mode.Width * Mode.Height;
        (
            Area > 2_200_000,
            std::cmp::Reverse(Area),
            (Mode.Rate().round() as u32).abs_diff(60),
            Mode.Encoding != FourCc::Yuyv,
        )
    });
    let mut Seen = BTreeSet::new();
    let (mut Main, Others): (Vec<_>, Vec<_>) = Modes
        .into_iter()
        .partition(|Mode| Seen.insert((Mode.Width, Mode.Height, Mode.Encoding as u32)));
    Main.extend(Others);
    let mut Names = BTreeSet::new();
    Main.into_iter()
        .filter(|Mode| Names.insert(Mode.Name()))
        .take(64)
        .collect()
}
pub(super) async fn Ports() -> Vec<Port> {
    // Prefer a stable by-id link. A port link is useful for identical adapters.
    let Root = Path::new("/dev").join("v4l");
    let mut Seen = BTreeSet::new();
    let mut Ports = Vec::new();
    for Kind in ["by-id", "by-path"] {
        let Ok(Entries) = std::fs::read_dir(Root.join(Kind)) else {
            continue;
        };
        for Entry in Entries.flatten() {
            let Link = Entry.path();
            let Ok(Info) = Link.metadata() else { continue };
            if !Link.is_symlink() || !Seen.insert(Info.rdev()) {
                continue;
            }
            let Endpoint = format!("{:x}", Sha256::digest(Link.as_os_str().as_encoded_bytes()));
            let Title = Link.canonicalize().ok().and_then(|Node| {
                let Name = Node.file_name()?.to_owned();
                std::fs::read_to_string(Path::new("/sys/class/video4linux").join(Name).join("name"))
                    .ok()
            });
            Ports.push(Port {
                Link,
                Inode: Info.ino(),
                Endpoint,
                Title,
            });
        }
    }
    Ports.sort_by(|Left, Right| Left.Endpoint.cmp(&Right.Endpoint));
    Ports
}
pub(super) async fn Run(
    Port: Port,
    Mode: Mode,
    mut Demand: watch::Receiver<Instant>,
    Sender: &watch::Sender<Option<Arc<VideoFrame<Picture>>>>,
) -> io::Result<()> {
    let Device = Port.Open().await?;
    let mut Format = Device.format(CaptureType).await?;
    let Pixels = Format
        .try_mut::<PixFormat>()
        .ok_or(io::ErrorKind::InvalidData)?;
    Pixels
        .set_width(Mode.Width)
        .set_height(Mode.Height)
        .set_pixel_format(Mode.Encoding)
        .set_bytes_per_line(0);
    Device.set_format(&mut Format).await?;
    let Pixels = Format
        .try_ref::<PixFormat>()
        .ok_or(io::ErrorKind::InvalidData)?;
    if (Pixels.width(), Pixels.height(), Pixels.pixel_format())
        != (Mode.Width, Mode.Height, Mode.Encoding)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let Stride = Pixels.bytes_per_line() as usize;
    let mut Parameters = Device.param(CaptureType).await?;
    Parameters
        .try_mut::<CaptureParm>()
        .ok_or(io::ErrorKind::InvalidData)?
        .set_time_per_frame(Mode.Interval);
    Device.set_param(&mut Parameters).await?;
    let Stream = Device.stream::<In, Mmap>(ContentType::Video, 4)?;
    let GeometryId = Uuid::new_v4();
    let Geometry = Mode.Geometry(GeometryId);
    let mut History = History::default();
    let mut Warm = 2;
    loop {
        let Buffer = tokio::select! {
            Read=timeout(Idle,Stream.next())=>Read.map_err(|_|io::ErrorKind::TimedOut)??,
            _=Demand.wait_for(|_|false)=>break,
        };
        if Demand.borrow().elapsed() >= Idle || !Port.Present() {
            break;
        }
        if Warm > 0 {
            Warm -= 1;
            continue;
        }
        let Frame =
            Decode(Mode, Stride, Buffer.lock().as_ref()).ok_or(io::ErrorKind::InvalidData)?;
        drop(Buffer);
        Publish(
            Sender,
            &mut History,
            GeometryId,
            Geometry.Width,
            Geometry.Height,
            &Frame,
        )?;
    }
    Ok(())
}
fn Decode(Mode: Mode, Stride: usize, Bytes: &[u8]) -> Option<RgbImage> {
    let (Width, Height) = Fit(Mode.Width, Mode.Height);
    if Mode.Encoding == FourCc::Mjpeg {
        let Reader =
            image::ImageReader::with_format(std::io::Cursor::new(Bytes), image::ImageFormat::Jpeg);
        if Reader.into_dimensions().ok()? != (Mode.Width, Mode.Height) {
            return None;
        }
        let Image = image::load_from_memory_with_format(Bytes, image::ImageFormat::Jpeg).ok()?;
        return Some(Image.thumbnail_exact(Width, Height).to_rgb8());
    }
    let Rows = Mode.Height as usize;
    let Minimum = Mode.Width as usize
        * match Mode.Encoding {
            FourCc::Yuyv => 2,
            FourCc::Nv12 => 1,
            FourCc::Bgr24 => 3,
            _ => return None,
        };
    let Size = Stride.checked_mul(if Mode.Encoding == FourCc::Nv12 {
        Rows + Rows / 2
    } else {
        Rows
    })?;
    if Stride < Minimum
        || Bytes.len() < Size
        || !Mode.Width.is_multiple_of(2)
        || !Mode.Height.is_multiple_of(2)
    {
        return None;
    }
    Some(RgbImage::from_fn(Width, Height, |Column, Row| {
        let Left = (Column * Mode.Width / Width) as usize;
        let Top = (Row * Mode.Height / Height) as usize;
        let Offset = Stride * Top;
        if Mode.Encoding == FourCc::Bgr24 {
            let Index = Offset + Left * 3;
            return image::Rgb([Bytes[Index + 2], Bytes[Index + 1], Bytes[Index]]);
        }
        let (Luma, Blue, Red) = if Mode.Encoding == FourCc::Yuyv {
            let Group = Offset + (Left & !1) * 2;
            (Bytes[Offset + Left * 2], Bytes[Group + 1], Bytes[Group + 3])
        } else {
            let Group = (Rows + Top / 2) * Stride + (Left & !1);
            (Bytes[Offset + Left], Bytes[Group], Bytes[Group + 1])
        };
        let Light = 298 * (i32::from(Luma) - 16);
        let Blue = i32::from(Blue) - 128;
        let Red = i32::from(Red) - 128;
        let Channel = |Value: i32| ((Value + 128) >> 8).clamp(0, 255) as u8;
        image::Rgb([
            Channel(Light + 409 * Red),
            Channel(Light - 100 * Blue - 208 * Red),
            Channel(Light + 516 * Blue),
        ])
    }))
}
#[cfg(test)]
mod Tests {
    use super::*;
    fn Fixture(Encoding: FourCc) -> Mode {
        let mut Interval = Fract::default();
        Interval.set_numerator(1).set_denominator(60);
        Mode {
            Width: 48,
            Height: 36,
            Encoding,
            Interval,
        }
    }
    #[test]
    fn ModeChoiceKeepsThePreferredEncodingAtEachSizeAndRate() {
        let mut Slow = Fixture(FourCc::Yuyv);
        Slow.Interval.set_denominator(29);
        let Modes = Rank(vec![Fixture(FourCc::Mjpeg), Slow, Fixture(FourCc::Yuyv)]);
        assert_eq!(Modes.len(), 2);
        assert_eq!(Modes[0].Encoding, FourCc::Yuyv);
        assert_eq!(Modes[0].Name(), "48 × 36 · 60 fps");
        assert_eq!(Modes[1].Name(), "48 × 36 · 29 fps");
    }
    #[test]
    fn CompressedFramesRequireTheNegotiatedSize() {
        let mut Mode = Fixture(FourCc::Mjpeg);
        let Frame = RgbImage::new(Mode.Width, Mode.Height);
        let Bytes = STANDARD.decode(Encode(&Frame).unwrap()).unwrap();
        assert_eq!(
            Decode(Mode, 0, &Bytes).unwrap().dimensions(),
            Frame.dimensions()
        );
        assert!(Decode(Mode, 0, &Bytes[..8]).is_none());
        Mode.Width += 2;
        assert!(Decode(Mode, 0, &Bytes).is_none());
    }
    #[test]
    fn PackedAndPlanarFramesRejectTruncationAndRespectPadding() {
        for (Encoding, Stride, Rows) in [
            (FourCc::Yuyv, 104, 36),
            (FourCc::Nv12, 56, 54),
            (FourCc::Bgr24, 152, 36),
        ] {
            let Mode = Fixture(Encoding);
            let Bytes = vec![128; Stride * Rows];
            assert!(Decode(Mode, Stride, &Bytes[1..]).is_none());
            assert_eq!(Decode(Mode, Stride, &Bytes).unwrap().dimensions(), (48, 36));
        }
        let Original = RgbImage::new(48, 36);
        let Jpeg = STANDARD.decode(Encode(&Original).unwrap()).unwrap();
        let mut Mode = Fixture(FourCc::Mjpeg);
        assert_eq!(Decode(Mode, 0, &Jpeg).unwrap(), Original);
        Mode.Width += 2;
        assert!(Decode(Mode, 0, &Jpeg).is_none());
    }
    #[test]
    fn CalibrationRequiresTheSameStreamAndRaster() {
        let mut Mode = Fixture(FourCc::Yuyv);
        Mode.Width = 537;
        Mode.Height = 383;
        let Stream = Uuid::new_v4();
        let Raster = Mode.Geometry(Stream);
        let Points = Raster.Points().unwrap();
        let Calibration = Raster.Measure(Points).unwrap();
        assert!(Calibration.Map(Raster, Points[0], 999).is_ok());
        assert_eq!(
            Calibration.Map(Mode.Geometry(Uuid::new_v4()), Points[0], 999),
            Err(Missing::Calibration)
        );
        Mode.Width += 1;
        assert_eq!(
            Calibration.Map(Mode.Geometry(Stream), Points[0], 999),
            Err(Missing::Calibration)
        );
    }
    #[tokio::test]
    #[ignore = "requires a single locally approved video source"]
    async fn LiveCapture() {
        use std::io::Write;
        let Offers = Source.Discover(&()).await;
        assert_eq!(Offers.len(), 1);
        let Port = &Offers[0];
        let Parameter = &Port.Parameters[0];
        let mut Component = ScreenComponent {
            Driver: Source.Id().into(),
            Endpoint: Port.Endpoint.clone(),
            Settings: BTreeMap::new(),
        };
        let CapturePort = Ports()
            .await
            .into_iter()
            .find(|Item| Item.Endpoint == Port.Endpoint)
            .unwrap();
        let Modes = CapturePort.Modes().await.unwrap();
        assert_eq!(
            Parameter.Choices,
            Modes.iter().map(|Mode| Mode.Name()).collect::<Vec<_>>()
        );
        assert_eq!(Parameter.Default, Modes[0].Name());
        // Labels intentionally omit the transport format. Exercise a different
        // encoding when offered, otherwise use the next advertised mode.
        let Second = Modes
            .iter()
            .skip(1)
            .min_by_key(|Mode| Mode.Encoding == Modes[0].Encoding);
        for Native in Modes.first().into_iter().chain(Second) {
            let Mode = Native.Name();
            Component.Settings.insert(Parameter.Name.clone(), Mode);
            let Start = Instant::now();
            let First = Source.Sample(Some(&Component), ()).await.unwrap();
            let Startup = Start.elapsed();
            let Start = Instant::now();
            let mut Last = First.Number;
            for _ in 0..65 {
                let Next = Source.Sample(Some(&Component), ()).await.unwrap();
                assert_eq!(First.Picture.GeometryId, Next.Picture.GeometryId);
                assert!(Next.Number > Last);
                Last = Next.Number;
            }
            writeln!(
                std::io::stderr(),
                "encoding {:?} startup {:?} rate {:.2} choices {}",
                Native.Encoding,
                Startup,
                65. / Start.elapsed().as_secs_f64(),
                Parameter.Choices.len()
            )
            .unwrap();
        }
        tokio::time::sleep(Idle + Duration::from_millis(220)).await;
        assert!(
            Source
                .0
                .lock()
                .await
                .values()
                .all(|Stream| Stream.Worker.is_finished())
        );
    }
}
