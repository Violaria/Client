//! The pictures of GNOME and KDE. The desktop hands them out over PipeWire,
//! and GStreamer, which these desktops bring along, turns them into plain ones.
use super::{Linux::Film, *};
use crate::Platform::Portal::Enter;
use std::{
    io::{BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
    sync::Mutex,
};

/// A desktop that shows nothing for this long is gone.
const Silence: Duration = Duration::from_secs(4);
/// The longest line before a picture.
const Line: u64 = 1024;
/// No more pictures than about thirty a second are worth their conversion.
const Every: Duration = Duration::from_millis(33);

/// A picture as GStreamer writes it: brightness, then both colors, one byte
/// for every pixel each.
struct Picture {
    Width: u32,
    Height: u32,
    Bytes: Vec<u8>,
}
impl Picture {
    fn Color(&self, Left: u32, Top: u32) -> image::Rgb<u8> {
        let Count = self.Width as usize * self.Height as usize;
        let At = Top as usize * self.Width as usize + Left as usize;
        let [Light, Blue, Red] = [0, 1, 2].map(|Plane| f32::from(self.Bytes[Plane * Count + At]));
        // ITU-R BT.709 in the range of video.
        let (Light, Blue, Red) = ((Light - 16.0) * 1.164_384, Blue - 128.0, Red - 128.0);
        image::Rgb(
            [
                Light + 1.792_741 * Red,
                Light - 0.213_249 * Blue - 0.532_909 * Red,
                Light + 2.112_402 * Blue,
            ]
            .map(|Part| Part.round().clamp(0.0, 255.0) as u8),
        )
    }
}
fn Told(Flow: &mut impl BufRead) -> io::Result<String> {
    let mut Text = String::new();
    Flow.take(Line).read_line(&mut Text)?;
    Ok(Text)
}
/// The size that the first line tells.
fn Size(Head: &str) -> Option<(u32, u32)> {
    let mut Parts = Head.strip_prefix("YUV4MPEG2 ")?.split_ascii_whitespace();
    let Part = |Name: char| {
        let mut Parts = Parts.clone();
        Parts.find_map(|Part| Part.strip_prefix(Name)?.parse().ok())
    };
    let (Width, Height) = (Part('W')?, Part('H')?);
    (Parts.any(|Part| Part == "C444") && Valid(Width, Height)).then_some((Width, Height))
}
/// Reads pictures to the end and keeps the latest.
fn Follow(mut Flow: impl BufRead, Latest: &Mutex<Option<Arc<Picture>>>) -> io::Result<()> {
    let Broken = io::ErrorKind::InvalidData;
    let (Width, Height) = Size(&Told(&mut Flow)?).ok_or(Broken)?;
    let mut Spare = vec![];
    loop {
        let Start = Instant::now();
        if !Told(&mut Flow)?.starts_with("FRAME") {
            return Err(Broken.into());
        }
        Spare.resize(Width as usize * Height as usize * 3, 0);
        Flow.read_exact(&mut Spare)?;
        let Next = Arc::new(Picture {
            Width,
            Height,
            Bytes: Spare,
        });
        let Old = crate::DeviceStateLock(Latest).replace(Next);
        Spare = Old
            .and_then(Arc::into_inner)
            .map_or_else(Vec::new, |Old| Old.Bytes);
        std::thread::sleep(Every.saturating_sub(Start.elapsed()));
    }
}

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}
/// Films until nobody asks any more, or the desktop changes.
pub(super) fn Show(Area: [i64; 4], Film: &mut Film<'_>) -> io::Result<()> {
    let Desk = Enter()?;
    // The person chose which monitors to share.
    let Node = Desk.Node(Area).ok_or(io::ErrorKind::PermissionDenied)?;
    // This thread belongs to a runtime, and the connection brings its own.
    let Pictures = std::thread::scope(|Scope| Scope.spawn(|| Desk.Pictures()).join());
    let Pictures = Pictures.map_err(|_| io::ErrorKind::BrokenPipe)??;
    let Started = Command::new("gst-launch-1.0")
        .args(["-q", "pipewiresrc", "fd=0"])
        .arg(format!("path={Node}"))
        // Only the newest picture waits while the last one is read.
        .args(["!", "queue", "leaky=downstream", "max-size-buffers=1"])
        .args(["!", "videoconvert"])
        .args(["!", "video/x-raw,format=Y444,colorimetry=bt709"])
        .args(["!", "y4menc", "!", "fdsink", "fd=1"])
        .stdin(Stdio::from(Pictures))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut Running = Process(Started.inspect_err(|Cause| {
        crate::Diagnostic(format_args!("Screens need gst-launch-1.0 ({Cause})"));
    })?);
    let Flow = Running.0.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let Latest = Arc::new(Mutex::new(None::<Arc<Picture>>));
    let Kept = Latest.clone();
    let Reader = std::thread::spawn(move || Follow(BufReader::new(Flow), &Kept));
    while Film.Next()? {
        let Start = Instant::now();
        loop {
            if Desk.Ended() || Reader.is_finished() {
                return Err(io::ErrorKind::NotConnected.into());
            }
            // A screen at rest sends nothing, so its last picture still holds.
            let Held = crate::DeviceStateLock(&Latest).clone();
            if let Some(Now) = Held {
                let Size = (Now.Width, Now.Height);
                Film.Publish(Size, |Limit| {
                    Scaled(Size.0, Size.1, Limit, |Left, Top| Now.Color(Left, Top))
                })?;
                break;
            }
            if Start.elapsed() > Silence {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Glance);
        }
    }
    Ok(())
}

#[cfg(test)]
mod Tests {
    use super::*;

    #[test]
    fn TheLatestPictureIsKept() {
        let mut Stream = b"YUV4MPEG2 C444 W32 H32 Ip F30:1 A1:1\n".to_vec();
        // Red, then white with one black pixel in the second row.
        for (Light, Blue, Red) in [(63, 102, 240), (235, 128, 128)] {
            Stream.extend(b"FRAME\n");
            Stream.extend(
                [Light, Blue, Red]
                    .map(|Part| [Part; 32 * 32])
                    .as_flattened(),
            );
        }
        let Count = Stream.len();
        Stream[Count - 3 * 32 * 32 + 33] = 16;
        let Latest = Mutex::new(None::<Arc<Picture>>);
        let Seen = |Left, Top| Latest.lock().unwrap().as_ref().unwrap().Color(Left, Top).0;
        assert!(Follow(&Stream[..Count - 1], &Latest).is_err());
        assert_eq!(Seen(1, 1), [255, 1, 0]);
        assert!(Follow(Stream.as_slice(), &Latest).is_err());
        assert_eq!((Seen(1, 1), Seen(1, 0)), ([0; 3], [255; 3]));
    }
    #[test]
    fn OnlyPlainPicturesAreRead() {
        assert_eq!(Size("YUV4MPEG2 W640 H480 C444\n"), Some((640, 480)));
        for Head in ["", "P6 2 2", "YUV4MPEG2 C420 W2 H2", "YUV4MPEG2 C444 W0 H2"] {
            assert_eq!(Size(Head), None, "{Head}");
        }
    }
}
