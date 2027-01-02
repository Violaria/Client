//! An X11 server hands out what its root window shows.
use super::{
    Linux::{Film, Monitor},
    *,
};
use ArmillaryHid::Software::X11::Connect;
use std::path::Path;
use x11rb::{
    connection::Connection,
    protocol::{
        randr::{ConnectionExt as Randr, MonitorInfo, NotifyMask},
        xproto::{AtomEnum, ConnectionExt, ImageFormat, ImageOrder, Window},
    },
    rust_connection::RustConnection,
};

fn Failed(Cause: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(Cause)
}
pub(super) struct Desk(RustConnection, Window);
impl Desk {
    pub(super) fn Open(Display: &str, Authority: Option<&Path>) -> io::Result<Self> {
        Connect(Display, Authority).map(|(Link, Root)| Self(Link, Root))
    }
    fn Monitors(&self) -> io::Result<Vec<(String, MonitorInfo)>> {
        let Found = self.0.randr_get_monitors(self.1, true).map_err(Failed)?;
        let Found = Found.reply().map_err(Failed)?.monitors;
        Found
            .into_iter()
            .map(|Monitor| {
                let Name = self.0.get_atom_name(Monitor.name).map_err(Failed)?;
                let Name = Name.reply().map_err(Failed)?.name;
                Ok((String::from_utf8_lossy(&Name).into_owned(), Monitor))
            })
            .collect()
    }
    /// What the monitor tells about itself. A virtual one tells nothing.
    fn Described(&self, Monitor: &MonitorInfo) -> Option<Vec<u8>> {
        let Output = *Monitor.outputs.first()?;
        let Name = self.0.intern_atom(true, b"EDID").ok()?.reply().ok()?.atom;
        let Any = AtomEnum::ANY;
        let Asked = self
            .0
            .randr_get_output_property(Output, Name, Any, 0, 64, false, false);
        Some(Asked.ok()?.reply().ok()?.data).filter(|Data| !Data.is_empty())
    }
    pub(super) fn Found(&self) -> io::Result<Vec<Monitor>> {
        let Found = self.Monitors()?.into_iter();
        Ok(Found
            .map(|(Name, Seen)| {
                let Edid = self.Described(&Seen);
                Monitor {
                    Title: Edid.as_deref().and_then(Model).or(Some(Name.clone())),
                    Mark: Edid,
                    Name,
                    Area: Area(&Seen),
                }
            })
            .collect())
    }
}
fn Area(Monitor: &MonitorInfo) -> [i64; 4] {
    [
        Monitor.x.into(),
        Monitor.y.into(),
        Monitor.width.into(),
        Monitor.height.into(),
    ]
}
/// The name in one of the four descriptions of a monitor.
fn Model(Edid: &[u8]) -> Option<String> {
    let Text = Edid
        .get(54..126)?
        .chunks(18)
        .find_map(|Part| Part.strip_prefix(&[0, 0, 0, 0xfc, 0]))?;
    let Name = String::from_utf8_lossy(Text);
    let Name = Name.trim();
    (!Name.is_empty()).then(|| Name.to_owned())
}
impl Desk {
    /// Films until nobody asks any more, or the desktop changes.
    pub(super) fn Show(&self, Wanted: &str, Film: &mut Film<'_>) -> io::Result<()> {
        let (Link, Root) = (&self.0, self.1);
        Link.randr_select_input(Root, NotifyMask::SCREEN_CHANGE)
            .map_err(Failed)?;
        let Monitors = self.Monitors()?;
        let (_, Monitor) = Monitors
            .iter()
            .find(|(Name, _)| Name == Wanted)
            .ok_or(io::ErrorKind::NotConnected)?;
        let (Width, Height) = (u32::from(Monitor.width), u32::from(Monitor.height));
        let Plain = Link.setup().image_byte_order == ImageOrder::LSB_FIRST
            && Link
                .setup()
                .pixmap_formats
                .iter()
                .any(|Format| Format.depth == 24 && Format.bits_per_pixel == 32);
        if !Plain || !Valid(Width, Height) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        while Film.Next()? {
            if Link.poll_for_event().map_err(Failed)?.is_some() {
                return Err(io::ErrorKind::NotConnected.into());
            }
            let Asked = Link.get_image(
                ImageFormat::Z_PIXMAP,
                Root,
                Monitor.x,
                Monitor.y,
                Monitor.width,
                Monitor.height,
                u32::MAX,
            );
            let Bytes = Asked.map_err(Failed)?.reply().map_err(Failed)?.data;
            if Bytes.len() != (Width * Height * 4) as usize {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let Pointer = Link.query_pointer(Root).map_err(Failed)?;
            let Pointer = Pointer.reply().map_err(Failed)?;
            let At = (
                i32::from(Pointer.root_x) - i32::from(Monitor.x),
                i32::from(Pointer.root_y) - i32::from(Monitor.y),
            );
            Film.Publish((Width, Height), |Limit| {
                let mut Image = Scaled(Width, Height, Limit, |Left, Top| {
                    let At = (Top * Width + Left) as usize * 4;
                    image::Rgb([Bytes[At + 2], Bytes[At + 1], Bytes[At]])
                });
                Mark(&mut Image, At, (Width, Height));
                Image
            })?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod Tests {
    use super::*;
    use x11rb::protocol::xproto::{ChangeGCAux, CreateGCAux, Rectangle};

    #[test]
    fn AMonitorNamesItself() {
        let mut Edid = vec![0; 128];
        Edid[72..77].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
        Edid[77..90].copy_from_slice(b"Sample 27\n   ");
        assert_eq!(Model(&Edid).unwrap(), "Sample 27");
        assert_eq!(Model(&Edid[..100]), None);
        assert_eq!(Model(&[0; 128]), None);
    }
    /// Needs DISPLAY to name an empty virtual desktop of 3840 by 2160.
    #[tokio::test]
    #[ignore = "draws on the desktop that DISPLAY names"]
    async fn EachHalfOfADesktopIsAScreen() {
        let Here = Desk::Open(&std::env::var("DISPLAY").unwrap(), None).unwrap();
        let (Link, Root) = (&Here.0, Here.1);
        for (Name, Left, Color) in [("LEFT", 0i16, 0x0020_60a0), ("RIGHT", 1920, 0x00a0_2010)] {
            let Name = Link.intern_atom(false, Name.as_bytes()).unwrap();
            let mut Monitor = MonitorInfo {
                x: Left,
                width: 1920,
                height: 2160,
                ..Default::default()
            };
            Monitor.name = Name.reply().unwrap().atom;
            Link.randr_set_monitor(Root, Monitor).unwrap();
            let Brush = Link.generate_id().unwrap();
            Link.create_gc(Brush, Root, &CreateGCAux::new()).unwrap();
            Link.change_gc(Brush, &ChangeGCAux::new().foreground(Color))
                .unwrap();
            let Half = Rectangle {
                x: Left,
                y: 0,
                width: 1920,
                height: 2160,
            };
            Link.poly_fill_rectangle(Root, Brush, &[Half]).unwrap();
        }
        Link.warp_pointer(0u32, Root, 0, 0, 0, 0, 2880, 1080)
            .unwrap();
        Link.get_input_focus().unwrap().reply().unwrap();

        let Offers = Screens.Discover(&()).await;
        let Parts: Vec<_> = Offers
            .iter()
            .map(|Offer| (&*Offer.Title, Offer.Capabilities.DesktopArea.to_string()))
            .collect();
        let Half = |Left: u32| format!("{Left},0,500000,1000000");
        assert!(Parts.contains(&("LEFT", Half(0))), "{Parts:?}");
        assert!(Parts.contains(&("RIGHT", Half(500_000))), "{Parts:?}");
        for (Name, Color, Marked) in [
            ("LEFT", [32, 96, 160], false),
            ("RIGHT", [160, 32, 16], true),
        ] {
            let Offer = Offers.iter().find(|Offer| Offer.Title == Name).unwrap();
            let Choice = ScreenComponent {
                Driver: Screens.Id().into(),
                Endpoint: Offer.Endpoint.clone(),
                Settings: BTreeMap::new(),
            };
            let Shot = Screens.Sample(Some(&Choice), Detail::Readable).await;
            let Shot = Shot.unwrap();
            assert_eq!((Shot.Width, Shot.Height), (1920, 2160));
            let Jpeg = STANDARD.decode(Shot.Picture.Readable.unwrap()).unwrap();
            let Image = image::load_from_memory(&Jpeg).unwrap().to_rgb8();
            let Near = |X, Y, Color: [u8; 3]| {
                let Seen = Image.get_pixel(X, Y).0;
                let Distance = Seen
                    .iter()
                    .zip(Color)
                    .map(|(Seen, Wanted)| Seen.abs_diff(Wanted));
                Distance.max().unwrap() < 24
            };
            assert!(Near(20, 20, Color), "{Name}");
            // The pointer is in the middle of the right screen.
            let Middle = (Image.width() / 2 + 4, Image.height() / 2 + 14);
            assert_eq!(Near(Middle.0, Middle.1, [255; 3]), Marked, "{Name}");
            let (Start, mut Count) = (Instant::now(), 0);
            while Start.elapsed() < Duration::from_secs(1) {
                Screens
                    .Sample(Some(&Choice), Detail::Preview)
                    .await
                    .unwrap();
                Count += 1;
            }
            // A build for tests is too slow to tell.
            assert!(
                cfg!(debug_assertions) || Count >= 20,
                "{Name}: {Count} pictures in a second"
            );
        }
    }
}
