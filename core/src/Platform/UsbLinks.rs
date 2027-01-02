//! Names for the devices under /dev that stay with them across restarts. A
//! serial number follows a device to any port. Many adapters have none, or
//! share one with every other of their model, and then the port names them.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Link {
    pub Path: PathBuf,
    /// The USB port the device is plugged into, such as 1-10, and which of its
    /// interfaces this is when it has several: 1-11:2.
    pub Place: Option<String>,
}
#[derive(Default)]
struct Found {
    Numbered: Option<PathBuf>,
    Placed: Option<PathBuf>,
    Usb: Option<Usb>,
}
struct Usb {
    Place: String,
    Interface: String,
    /// Maker, model and serial number. Without a number it names nothing.
    Identity: Option<String>,
}
impl Usb {
    fn Read(Node: &Path, Class: &str) -> Option<Self> {
        let Entry = Path::new("/sys/class")
            .join(Class)
            .join(Node.file_name()?)
            .join("device")
            .canonicalize()
            .ok()?;
        let Device = Entry
            .ancestors()
            .find(|Folder| Folder.join("idVendor").is_file())?;
        let Field = |Name| {
            let Text = fs::read_to_string(Device.join(Name)).ok()?;
            Some(Text.trim().to_owned()).filter(|Text| !Text.is_empty())
        };
        Some(Self {
            Place: Device.file_name()?.to_str()?.to_owned(),
            Interface: Entry
                .strip_prefix(Device)
                .ok()?
                .iter()
                .next()?
                .to_str()?
                .rsplit('.')
                .next()?
                .to_owned(),
            Identity: Field("serial").and_then(|Number| {
                Some([Field("idVendor")?, Field("idProduct")?, Number].join(":"))
            }),
        })
    }
}

/// The links of one kind: "serial" with the class "tty", or "v4l" with
/// "video4linux".
pub(crate) fn Links(Kind: &str, Class: &str) -> io::Result<Vec<Link>> {
    use std::os::unix::fs::MetadataExt;
    let mut Devices: BTreeMap<u64, Found> = BTreeMap::new();
    for Folder in ["by-id", "by-path"] {
        let Entries = match fs::read_dir(Path::new("/dev").join(Kind).join(Folder)) {
            Err(Error) if Error.kind() == io::ErrorKind::NotFound => continue,
            Entries => Entries?,
        };
        for Path in Entries.flatten().map(|Entry| Entry.path()) {
            let (Ok(Info), Ok(Node)) = (Path.metadata(), Path.canonicalize()) else {
                continue;
            };
            let Device = Devices.entry(Info.rdev()).or_insert_with(|| Found {
                Usb: Usb::Read(&Node, Class),
                ..Found::default()
            });
            let Kept = match Folder {
                "by-id" => &mut Device.Numbered,
                _ => &mut Device.Placed,
            };
            if Kept.as_ref().is_none_or(|Other| Path < *Other) {
                *Kept = Some(Path);
            }
        }
    }
    let Devices: Vec<_> = Devices.into_values().collect();
    static Turn: Mutex<()> = Mutex::new(());
    let _Turn = Turn
        .lock()
        .map_err(|_| io::Error::other("An earlier device scan failed"))?;
    let File = crate::Profile::StateHome()
        .map_err(|Error| io::Error::other(Error.Details))?
        .join("shared-serials.json");
    let mut Shared = BTreeSet::new();
    match fs::read(&File) {
        Ok(Bytes) => Shared.extend(serde_json::from_slice::<Vec<String>>(&Bytes)?),
        Err(Error) if Error.kind() == io::ErrorKind::NotFound => {}
        Err(Error) => return Err(Error),
    }
    let New: Vec<_> = Repeated(&Devices).difference(&Shared).cloned().collect();
    if !New.is_empty() {
        Shared.extend(New);
        super::Durable::ReplaceFile(&File, &serde_json::to_vec(&Shared)?)?;
    }
    Ok(Named(Devices, &Shared))
}
/// The identities more than one connected device claims.
fn Repeated(Devices: &[Found]) -> BTreeSet<String> {
    let mut Places: BTreeMap<&String, BTreeSet<&String>> = BTreeMap::new();
    for Usb in Devices.iter().filter_map(|Device| Device.Usb.as_ref()) {
        if let Some(Identity) = &Usb.Identity {
            Places.entry(Identity).or_default().insert(&Usb.Place);
        }
    }
    Places
        .into_iter()
        .filter(|(_, Places)| Places.len() > 1)
        .map(|(Identity, _)| Identity.clone())
        .collect()
}
/// An identity once seen twice stays with the port, so that unplugging one of
/// two equal adapters leaves the name of the other as it was.
fn Named(Devices: Vec<Found>, Shared: &BTreeSet<String>) -> Vec<Link> {
    let mut Interfaces: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for Usb in Devices.iter().filter_map(|Device| Device.Usb.as_ref()) {
        let Own = Interfaces.entry(Usb.Place.clone()).or_default();
        Own.insert(Usb.Interface.clone());
    }
    let mut Links: Vec<_> = Devices
        .into_iter()
        .filter_map(|Device| {
            let Own = Device.Usb.as_ref().is_none_or(|Usb| {
                let Identity = Usb.Identity.as_ref();
                Identity.is_some_and(|Identity| !Shared.contains(Identity))
            });
            let Path = if Own {
                Device.Numbered.or(Device.Placed)
            } else {
                Device.Placed
            }?;
            Some(Link {
                Path,
                Place: Device.Usb.map(|Usb| match Interfaces[&Usb.Place].len() {
                    1 => Usb.Place,
                    _ => format!("{}:{}", Usb.Place, Usb.Interface),
                }),
            })
        })
        .collect();
    Links.sort_by(|Left, Right| Left.Path.cmp(&Right.Path));
    Links
}

#[cfg(test)]
mod Tests {
    use super::*;
    fn Adapter(Number: Option<&str>, Place: &str, Numbered: bool) -> Found {
        Found {
            Numbered: Numbered
                .then(|| format!("by-id/{}", Number.into_iter().collect::<String>()).into()),
            Placed: Some(format!("by-path/{Place}").into()),
            Usb: Some(Usb {
                Place: Place.into(),
                Interface: "0".into(),
                Identity: Number.map(|Number| format!("345f:2132:{Number}")),
            }),
        }
    }
    fn Names(Devices: Vec<Found>, Shared: &mut BTreeSet<String>) -> Vec<String> {
        Shared.extend(Repeated(&Devices));
        let Links = Named(Devices, Shared);
        Links
            .into_iter()
            .map(|Link| Link.Path.display().to_string())
            .collect()
    }
    #[test]
    fn EqualAdaptersAreNamedByTheirPortsEvenAfterOneIsUnplugged() {
        let mut Shared = BTreeSet::new();
        let One = || vec![Adapter(Some("7"), "2-5", true)];
        assert_eq!(Names(One(), &mut Shared), ["by-id/7"]);
        // The system links the shared number to whichever came up last.
        for First in [true, false] {
            let Both = vec![
                Adapter(Some("7"), "2-5", First),
                Adapter(Some("7"), "2-6", !First),
            ];
            assert_eq!(Names(Both, &mut Shared), ["by-path/2-5", "by-path/2-6"]);
        }
        assert_eq!(Names(One(), &mut Shared), ["by-path/2-5"]);
    }
    #[test]
    fn ADeviceWithoutASerialNumberIsNamedByItsPortAndNoneIsLost() {
        let Mixed = vec![
            Adapter(None, "1-3", true),
            Adapter(None, "1-4", false),
            Adapter(Some("8"), "1-5", true),
        ];
        assert_eq!(
            Names(Mixed, &mut BTreeSet::new()),
            ["by-id/8", "by-path/1-3", "by-path/1-4"]
        );
    }
    #[test]
    fn OneAdapterWithTwoNodesSharesItsNumberWithNobody() {
        let Nodes = vec![
            Adapter(Some("7"), "2-5", true),
            Adapter(Some("7"), "2-5", true),
        ];
        assert!(Repeated(&Nodes).is_empty());
        assert_eq!(
            Named(Nodes, &BTreeSet::new())[0].Place.as_deref(),
            Some("2-5")
        );
    }
    #[test]
    fn SeveralPortsOfOneDeviceNameTheirInterface() {
        let Port = |Interface: &str| {
            let mut Port = Adapter(Some(Interface), "1-11", true);
            Port.Usb.as_mut().unwrap().Interface = Interface.into();
            Port
        };
        let Links = Named(vec![Port("0"), Port("2")], &BTreeSet::new());
        let Places: Vec<_> = Links
            .iter()
            .filter_map(|Link| Link.Place.as_deref())
            .collect();
        assert_eq!(Places, ["1-11:0", "1-11:2"]);
    }
}
