//! Device screen operations travel on the paired worker, never on a separate listener.
use super::{Capabilities, Discovery, Missing, Offer, PictureSource, Registry};
use ArmillaryProtocol::{
    DeviceFault, ScreenCapture, ScreenConfiguration, ScreenFrame, ScreenPicture, ScreenProbe,
    ScreenSpace, ToolCall, ValidateDocument,
};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};
use tokio::sync::Mutex;

pub(crate) static Registration: LazyLock<String> =
    LazyLock::new(|| uuid::Uuid::new_v4().to_string());
type Source = dyn PictureSource<(), (), Image = Picture>;
type Drivers = Registry<&'static Source, &'static dyn Discovery<()>, &'static dyn Discovery<()>>;
#[derive(Clone)]
pub(crate) struct Picture {
    pub GeometryId: String,
    pub Stable: bool,
    pub Changed: bool,
    pub Jpeg: String,
}
struct ReadOnly;
impl Discovery<()> for ReadOnly {
    fn Id(&self) -> &'static str {
        "ReadOnly"
    }
    fn Discover<'a>(&'a self, _: &'a ()) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async {
            vec![Offer {
                Endpoint: "none".into(),
                Title: "Read only".into(),
                Capabilities: Capabilities::default(),
                Parameters: vec![],
            }]
        })
    }
}
struct Node {
    Drivers: Drivers,
    Selections: Mutex<BTreeMap<String, (ScreenConfiguration, &'static Source)>>,
}
static Device: LazyLock<Node> = LazyLock::new(|| Node {
    Drivers: Registry {
        Sources: vec![
            #[cfg(any(target_os = "linux", windows))]
            &crate::Platform::Video::Source,
        ],
        Inputs: vec![&ReadOnly],
        Extras: vec![],
    },
    Selections: Mutex::new(BTreeMap::new()),
});
pub(crate) fn Available() -> Option<String> {
    (!Device.Drivers.Sources.is_empty()).then(|| Registration.clone())
}
fn Invalid() -> DeviceFault {
    crate::Project::FolderWorkspace::Fault("Phone.Denied", "Invalid screen request")
}
fn Stale() -> DeviceFault {
    crate::Project::FolderWorkspace::Fault("Phone.Stale", "Screen request expired or was replaced")
}
// The category names a capability. Device paths and system errors stay local.
fn Unavailable(Cause: Missing) -> DeviceFault {
    crate::Project::FolderWorkspace::Fault(
        "Phone.Offline",
        format!("Screen unavailable: {Cause:?}"),
    )
}
pub(crate) async fn Execute(DeviceId: &str, Call: &ToolCall) -> Result<Value, DeviceFault> {
    Device.Execute(DeviceId, Call).await
}
impl Node {
    async fn Execute(&self, DeviceId: &str, Call: &ToolCall) -> Result<Value, DeviceFault> {
        let (Probe, Request) = match Call.Name.as_str() {
            "ScreenInventory" => {
                ValidateDocument("ScreenProbe", &Call.Arguments).map_err(|_| Invalid())?;
                (
                    serde_json::from_value::<ScreenProbe>(Call.Arguments.clone())
                        .map_err(|_| Invalid())?,
                    None,
                )
            }
            "ScreenCapture" => {
                ValidateDocument("ScreenCapture", &Call.Arguments).map_err(|_| Invalid())?;
                let Request: ScreenCapture =
                    serde_json::from_value(Call.Arguments.clone()).map_err(|_| Invalid())?;
                (Request.Probe, Some(Request.Configuration))
            }
            _ => return Err(Invalid()),
        };
        let Current = || {
            Probe.Device == DeviceId
                && Probe.Registration == *Registration
                && Probe.DeadlineMs > chrono::Utc::now().timestamp_millis() as u64
        };
        if !Current() {
            return Err(Stale());
        }
        let Some(Choice) = Request else {
            let Listing = self.Drivers.Scan(&()).await.map_err(Unavailable)?;
            return Ok(json!(Listing.Catalog));
        };
        if Choice.Revision == 0 {
            return Err(Invalid());
        }
        let mut Selections = self.Selections.lock().await;
        if Selections
            .get(&Choice.TargetId)
            .is_none_or(|(Prior, _)| Prior != &Choice)
        {
            if Selections
                .get(&Choice.TargetId)
                .is_some_and(|(Prior, _)| Prior.Revision >= Choice.Revision)
            {
                return Err(Stale());
            }
            let Catalog = self.Drivers.Scan(&()).await.map_err(Unavailable)?.Catalog;
            let Source = *self
                .Drivers
                .Compose::<()>(&Catalog, &Choice)
                .map_err(Unavailable)?
                .Source;
            // Only the current selection for each physical source needs to be kept.
            Selections.retain(|_, (Prior, _)| {
                Prior.Source.Driver != Choice.Source.Driver
                    || Prior.Source.Endpoint != Choice.Source.Endpoint
            });
            if Selections.len() >= 1024 {
                return Err(Unavailable(Missing::Source));
            }
            Selections.insert(Choice.TargetId.clone(), (Choice.clone(), Source));
        }
        let Source = Selections.get(&Choice.TargetId).ok_or_else(Stale)?.1;
        drop(Selections);
        let Sample = Source
            .Sample(Some(&Choice.Source), ())
            .await
            .map_err(Unavailable)?;
        let Selected = self.Selections.lock().await;
        if !Current()
            || Selected
                .get(&Choice.TargetId)
                .is_none_or(|(Latest, _)| *Latest != Choice)
        {
            return Err(Stale());
        }
        let Picture = Sample.Picture;
        Ok(json!(ScreenPicture {
            Frame: ScreenFrame {
                ObservationId: uuid::Uuid::new_v4().to_string(),
                Space: ScreenSpace::FramePixels,
                Number: Sample.Number,
                Width: Sample.Width.into(),
                Height: Sample.Height.into()
            },
            GeometryId: Picture.GeometryId,
            Stable: Picture.Stable,
            Changed: Picture.Changed,
            Jpeg: Picture.Jpeg
        }))
    }
}

#[cfg(test)]
mod Tests {
    use super::super::VideoFrame;
    use super::*;
    use ArmillaryProtocol::ScreenComponent;

    struct Canvas;
    impl Discovery<()> for Canvas {
        fn Id(&self) -> &'static str {
            "Canvas"
        }
        fn Discover<'a>(&'a self, _: &'a ()) -> BoxFuture<'a, Vec<Offer>> {
            Box::pin(async {
                ["left", "right"]
                    .map(|Endpoint| Offer {
                        Endpoint: Endpoint.into(),
                        Title: "Canvas".into(),
                        Capabilities: Capabilities::default(),
                        Parameters: vec![],
                    })
                    .into()
            })
        }
    }
    impl PictureSource<(), ()> for Canvas {
        type Image = Picture;
        fn Sample<'a>(
            &'a self,
            Choice: Option<&'a ScreenComponent>,
            _: (),
        ) -> BoxFuture<'a, Result<VideoFrame<Picture>, Missing>> {
            Box::pin(async move {
                let Number = match Choice.ok_or(Missing::Source)?.Endpoint.as_str() {
                    "left" => 7,
                    "right" => 9,
                    _ => return Err(Missing::Source),
                };
                Ok(VideoFrame {
                    Number,
                    Width: 123,
                    Height: 456,
                    Rotation: 0,
                    Audio: None,
                    Picture: Picture {
                        GeometryId: uuid::Uuid::new_v4().to_string(),
                        Stable: false,
                        Changed: true,
                        Jpeg: "/9j/2Q==".into(),
                    },
                })
            })
        }
    }
    #[tokio::test]
    async fn TwoSourcesUseIndependentConfigurationsAndRejectExpiredOrForeignProbes() {
        let Node = Node {
            Drivers: Registry {
                Sources: vec![&Canvas],
                Inputs: vec![&ReadOnly],
                Extras: vec![],
            },
            Selections: Mutex::new(BTreeMap::new()),
        };
        let Probe = json!({"Device":"peer","Registration":*Registration,"DeadlineMs":chrono::Utc::now().timestamp_millis()+5000});
        let Inventory = ToolCall {
            Id: "scan".into(),
            Name: "ScreenInventory".into(),
            Arguments: Probe.clone(),
        };
        let Catalog = Node.Execute("peer", &Inventory).await.unwrap();
        ValidateDocument("ScreenCatalog", &Catalog).unwrap();
        assert_eq!(Catalog["Items"].as_array().unwrap().len(), 3);
        let Request = |Endpoint: &str| ToolCall {
            Id: Endpoint.into(),
            Name: "ScreenCapture".into(),
            Arguments: json!({"Probe":Probe,"Configuration":{
                "TargetId":format!("screen-{Endpoint}"),"BindingRevision":1,"Revision":1,"Name":Endpoint,
                "Source":{"Driver":"Canvas","Endpoint":Endpoint,"Settings":{}},
                "Input":{"Driver":"ReadOnly","Endpoint":"none","Settings":{}},"Extras":[]
            }}),
        };
        let mut Left = Request("left");
        let Right = Request("right");
        let (First, Second) =
            tokio::join!(Node.Execute("peer", &Left), Node.Execute("peer", &Right));
        let First = First.unwrap();
        ValidateDocument("ScreenPicture", &First).unwrap();
        assert_eq!(First["Frame"]["Number"], 7);
        assert_eq!(Second.unwrap()["Frame"]["Number"], 9);
        let Refused = |Reply: Result<Value, DeviceFault>| Reply.unwrap_err().Code;
        assert_eq!(Refused(Node.Execute("foreign", &Left).await), "Phone.Stale");
        Left.Arguments["Configuration"]["Revision"] = json!(2);
        assert!(Node.Execute("peer", &Left).await.is_ok());
        assert_eq!(
            Refused(Node.Execute("peer", &Request("left")).await),
            "Phone.Stale"
        );
        assert_eq!(
            Node.Execute("peer", &Right).await.unwrap()["Frame"]["Number"],
            9
        );
        Left.Arguments["Probe"]["DeadlineMs"] = json!(1);
        assert_eq!(Refused(Node.Execute("peer", &Left).await), "Phone.Stale");
        let mut Lost = Right;
        Lost.Arguments["Probe"]["Registration"] = json!(uuid::Uuid::new_v4().to_string());
        assert_eq!(Refused(Node.Execute("peer", &Lost).await), "Phone.Stale");
        let Absent = Node.Execute("peer", &Request("absent")).await.unwrap_err();
        assert_eq!(Absent.Code, "Phone.Offline");
        assert!(Absent.Message.starts_with("Screen unavailable: "));
    }
}
