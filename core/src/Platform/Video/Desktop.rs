//! The screens of this computer itself, as its system shows them.
use super::*;

#[cfg(windows)]
mod Windows;
#[cfg(windows)]
pub(crate) use Windows::Screen;
#[cfg(target_os = "linux")]
mod Linux;
#[cfg(target_os = "macos")]
mod Mac;
#[cfg(target_os = "macos")]
pub(crate) use Mac::Screen;
#[cfg(target_os = "linux")]
mod Portal;
#[cfg(target_os = "linux")]
pub(crate) mod Wayland;
#[cfg(target_os = "linux")]
mod X11;
#[cfg(target_os = "linux")]
pub(crate) use Linux::Screen;

/// The names of every desktop source, whatever system it is on.
const Driver: &str = "Desktop";
/// How soon a screen at rest is looked at again.
const Glance: Duration = Duration::from_millis(3);
/// No more pictures than about sixty a second.
const Pace: Duration = Duration::from_millis(16);

/// A change of the resolution or to full screen withdraws the picture briefly.
const Patience: Duration = Duration::from_secs(1);
/// Opens a screen again until it stays away. Show notes when it last saw it.
fn Persist(
    Demand: &watch::Receiver<Wanted>,
    mut Show: impl FnMut(&mut Instant) -> io::Result<()>,
) -> io::Result<()> {
    let mut Seen = Instant::now();
    loop {
        match Show(&mut Seen) {
            Err(_) if Seen.elapsed() < Patience && Demand.has_changed().is_ok() => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ended => return Ended,
        }
    }
}

/// The area that holds all the others.
pub(crate) fn Whole(Areas: &[[i64; 4]]) -> Option<[i64; 4]> {
    let Left = Areas.iter().map(|Area| Area[0]).min()?;
    let Top = Areas.iter().map(|Area| Area[1]).min()?;
    let Right = Areas.iter().map(|Area| Area[0] + Area[2]).max()?;
    let Bottom = Areas.iter().map(|Area| Area[1] + Area[3]).max()?;
    Some([Left, Top, Right - Left, Bottom - Top])
}
/// A screen without a place has to be measured.
fn Placed(Part: Option<crate::Screens::DesktopPart>) -> Capabilities {
    let mut Able = Capabilities::default();
    if let Some(Part) = Part {
        Able.DesktopArea = Part;
    }
    Able
}

/// The name of each monitor by its number, from the report of a Mac.
#[cfg(any(test, target_os = "macos"))]
fn MonitorNames(Report: &[u8]) -> BTreeMap<u32, String> {
    let Ok(Told) = serde_json::from_slice::<serde_json::Value>(Report) else {
        return BTreeMap::new();
    };
    let Cards = Told["SPDisplaysDataType"].as_array().into_iter().flatten();
    Cards
        .filter_map(|Card| Card["spdisplays_ndrvs"].as_array())
        .flatten()
        .filter_map(|Panel| {
            let Number = Panel["_spdisplays_displayID"].as_str()?;
            let Id = u32::from_str_radix(Number, 16).ok()?;
            Some((Id, Panel["_name"].as_str()?.to_owned()))
        })
        .collect()
}
/// How far the system turned the picture before it reached the panel.
#[cfg(any(test, target_os = "linux", windows))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    None,
    Quarter,
    Half,
    ThreeQuarters,
}
#[cfg(any(test, target_os = "linux", windows))]
impl Turn {
    /// The size as a person sees it.
    fn Size(self, (Width, Height): (u32, u32)) -> (u32, u32) {
        match self {
            Self::None | Self::Half => (Width, Height),
            Self::Quarter | Self::ThreeQuarters => (Height, Width),
        }
    }
    /// The pixel of the panel that a person sees at a place.
    fn From(self, (Width, Height): (u32, u32), (Left, Top): (u32, u32)) -> (u32, u32) {
        match self {
            Self::None => (Left, Top),
            Self::Quarter => (Top, Height - 1 - Left),
            Self::Half => (Width - 1 - Left, Height - 1 - Top),
            Self::ThreeQuarters => (Width - 1 - Top, Left),
        }
    }
}
/// The rows of an arrow as an outline and a fill, from the tip down.
#[cfg(any(test, target_os = "linux", windows))]
const Arrow: [&str; 19] = [
    "#",
    "##",
    "#.#",
    "#..#",
    "#...#",
    "#....#",
    "#.....#",
    "#......#",
    "#.......#",
    "#........#",
    "#.........#",
    "#..........#",
    "#......#####",
    "#...#..#",
    "#..##...#",
    "#.#  #..#",
    "##   #...#",
    "#     #..#",
    "       ##",
];
/// The system leaves the pointer out of its picture. An arrow of a readable
/// size marks where it is; At and Size are in the pixels of the whole screen.
#[cfg(any(test, target_os = "linux", windows))]
fn Mark(Image: &mut RgbImage, At: (i32, i32), (Width, Height): (u32, u32)) {
    let Scale = f64::from(Image.width()) / f64::from(Width);
    let Tall = (f64::from(Width.min(Height)) / 45.0 * Scale).max(12.0);
    let Step = Arrow.len() as f64 / Tall;
    let Tip = (f64::from(At.0) * Scale, f64::from(At.1) * Scale);
    for Row in 0..Tall.ceil() as u32 {
        let Some(Line) = Arrow.get((f64::from(Row) * Step) as usize) else {
            continue;
        };
        for Column in 0..Tall.ceil() as u32 {
            let Color = match Line.as_bytes().get((f64::from(Column) * Step) as usize) {
                Some(b'#') => image::Rgb([0; 3]),
                Some(b'.') => image::Rgb([255; 3]),
                _ => continue,
            };
            let (X, Y) = (Tip.0 + f64::from(Column), Tip.1 + f64::from(Row));
            if X >= 0.0 && Y >= 0.0 && X < Image.width().into() && Y < Image.height().into() {
                Image.put_pixel(X as u32, Y as u32, Color);
            }
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn TheDesktopSpansEveryMonitor() {
        let Pair = [[0, 0, 3840, 2160], [-1080, -200, 1080, 1920]];
        assert_eq!(Whole(&Pair), Some([-1080, -200, 4920, 2360]));
        assert_eq!(Whole(&[]), None);
    }
    #[test]
    fn AMacTellsTheNamesOfItsMonitors() {
        let Report = br#"{"SPDisplaysDataType":[{"_name":"Apple M3"},{"spdisplays_ndrvs":[
            {"_name":"Color LCD","_spdisplays_displayID":"1"},
            {"_name":"Studio Display","_spdisplays_displayID":"1a"},{"_name":"?"}]}]}"#;
        let Names = MonitorNames(Report);
        assert_eq!(Names.len(), 2);
        assert_eq!((&*Names[&1], &*Names[&26]), ("Color LCD", "Studio Display"));
        assert!(MonitorNames(b"no report").is_empty());
    }
    #[test]
    fn ATurnedPanelIsSeenUpright() {
        // The panel's own rows, three wide and two high.
        let Panel = [[1, 2, 3], [4, 5, 6]];
        let Seen = |Turn: Turn| {
            let (Width, Height) = Turn.Size((3, 2));
            (0..Height)
                .map(|Top| {
                    (0..Width)
                        .map(|Left| {
                            let (X, Y) = Turn.From((3, 2), (Left, Top));
                            Panel[Y as usize][X as usize]
                        })
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(Seen(Turn::None), [[1, 2, 3], [4, 5, 6]]);
        assert_eq!(Seen(Turn::Quarter), [[4, 1], [5, 2], [6, 3]]);
        assert_eq!(Seen(Turn::Half), [[6, 5, 4], [3, 2, 1]]);
        assert_eq!(Seen(Turn::ThreeQuarters), [[3, 6], [2, 5], [1, 4]]);
    }
    #[test]
    fn ThePointerIsMarkedWhereItsTipIs() {
        let Gray = image::Rgb([120; 3]);
        let mut Image = RgbImage::from_pixel(1024, 576, Gray);
        Mark(&mut Image, (1920, 1080), (3840, 2160));
        assert_eq!(Image.get_pixel(512, 288).0, [0; 3]);
        assert_eq!(*Image.get_pixel(511, 288), Gray);
        assert_eq!(*Image.get_pixel(512, 287), Gray);
        let Drawn = Image.pixels().filter(|Pixel| **Pixel != Gray).count();
        assert!((40..200).contains(&Drawn), "{Drawn}");
        // Partly or wholly outside the picture is fine.
        for At in [(-9, -9), (3839, 2159), (9000, 9000)] {
            Mark(&mut Image, At, (3840, 2160));
        }
    }
    /// Needs a signed-in desktop. Leaves a picture of each monitor and a
    /// report in the folder for temporary files.
    #[tokio::test]
    #[ignore = "shows this computer's own screens"]
    async fn LiveScreens() {
        use std::fmt::Write;
        let (Folder, mut Report) = (std::env::temp_dir(), String::new());
        for Offer in Screens.Discover(&()).await {
            let Choice = ScreenComponent {
                Driver: Screens.Id().into(),
                Endpoint: Offer.Endpoint.clone(),
                Settings: BTreeMap::new(),
            };
            let Start = Instant::now();
            let Read = Screens.Sample(Some(&Choice), Detail::Readable).await;
            let Opened = Start.elapsed();
            let (Start, mut Count) = (Instant::now(), 0);
            while Start.elapsed() < Duration::from_secs(2) {
                Count += i32::from(Screens.Sample(Some(&Choice), Detail::Preview).await.is_ok());
            }
            let Start = Instant::now();
            let Again = Screens.Sample(Some(&Choice), Detail::Readable).await;
            writeln!(
                Report,
                "{} {} first {Opened:?} {:?} rate {} again {:?} {:?}",
                Offer.Title,
                Offer.Capabilities.DesktopArea,
                Read.as_ref().map(|Shot| (Shot.Width, Shot.Height)),
                Count / 2,
                Start.elapsed(),
                Again.as_ref().map(|Shot| Shot.Number)
            )
            .unwrap();
            if let Some(Jpeg) = Again.ok().and_then(|Shot| Shot.Picture.Readable) {
                let Name = format!("screen-{}.jpg", &Offer.Endpoint[..6]);
                let Jpeg = STANDARD.decode(Jpeg).unwrap();
                std::fs::write(Folder.join(Name), &Jpeg).unwrap();
                let Image = image::load_from_memory(&Jpeg).unwrap().to_luma8();
                let Lit = Image.pixels().filter(|Pixel| Pixel.0[0] > 16).count();
                writeln!(Report, "lit {Lit} of {}", Image.len()).unwrap();
                assert!(Lit > Image.len() / 100, "{} is black", Offer.Title);
            }
        }
        std::fs::write(Folder.join("screens.txt"), Report).unwrap();
    }
    /// Needs a window over the first monitor that takes its color from a file
    /// named color, in the folder for temporary files.
    #[tokio::test]
    #[ignore = "shows this computer's own screens"]
    async fn LiveChanges() {
        let Folder = std::env::temp_dir();
        let Offers = Screens.Discover(&()).await;
        let First = Offers.iter().min_by_key(|Offer| {
            let Area = &Offer.Capabilities.DesktopArea;
            (Area.Left, Area.Top)
        });
        let Choice = ScreenComponent {
            Driver: Screens.Id().into(),
            Endpoint: First.unwrap().Endpoint.clone(),
            Settings: BTreeMap::new(),
        };
        let mut Delays = vec![];
        for Turn in 0..12 {
            let (Name, Lit) = [("red", 0), ("lime", 1), ("blue", 2)][Turn % 3];
            std::fs::write(Folder.join("color"), Name).unwrap();
            let Start = Instant::now();
            loop {
                let Shot = Screens
                    .Sample(Some(&Choice), Detail::Readable)
                    .await
                    .unwrap();
                let Jpeg = STANDARD.decode(Shot.Picture.Readable.unwrap()).unwrap();
                let Image = image::load_from_memory(&Jpeg).unwrap().to_rgb8();
                // The pointer rests in the middle after the desktop started.
                let Seen = Image.get_pixel(Image.width() / 4, Image.height() / 4).0;
                if (0..3).all(|Part| (Seen[Part] > 200) == (Part == Lit)) {
                    break;
                }
                assert!(Start.elapsed() < Duration::from_secs(5), "{Name} {Seen:?}");
            }
            Delays.push(Start.elapsed().as_millis());
            // At rest the picture stays as it is.
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        std::fs::write(Folder.join("changes.txt"), format!("{Delays:?}\n")).unwrap();
    }
}
