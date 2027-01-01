//! Local display stream and optional verified accessibility control points.
use super::Registry::{HasDisplay, Item, Query};
use super::*;
use crate::Screens::{
    Capabilities, Discovery, Missing, Offer, PictureSource, TargetExtras, VideoFrame,
};
use ArmillaryProtocol::ScreenComponent;
pub(super) struct Picture;
impl Discovery<Binding> for Picture {
    fn Id(&self) -> &'static str {
        "Scrcpy"
    }
    fn Discover<'a>(&'a self, B: &'a Binding) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            if !HasDisplay(B, &[]) {
                return vec![];
            }
            let mut Source = Item(
                B,
                "scrcpy",
                Capabilities {
                    CalibrationFeedback: true,
                    ..Default::default()
                },
            );
            Source.Parameters.push(ArmillaryProtocol::ScreenParameter {
                Name: "FrameRetention".into(),
                Default: "Session".into(),
                Choices: vec!["Session".into(), "Transient".into()],
            });
            Source.Parameters.push(ArmillaryProtocol::ScreenParameter {
                Name: "GuideColor".into(),
                Default: "Amber".into(),
                Choices: vec!["Amber".into(), "Blue".into(), "Crimson".into()],
            });
            vec![Source]
        })
    }
}
impl PictureSource<Binding, Query> for Picture {
    type Image = Value;
    fn Sample<'a>(
        &'a self,
        _: Option<&'a ScreenComponent>,
        Q: Query,
    ) -> BoxFuture<'a, std::result::Result<VideoFrame<Value>, Missing>> {
        Box::pin(async move {
            let Data = match Q.Marker {
                Some((Challenge,Count))=> Visual::ReadFeed(&Q.Display,json!({"Mode":"Calibration","Challenge":Challenge,"Count":Count,"Transport":Q.Transport})).await,
                None=> Visual::Sample(&Q.Display, Q.Index, &Q.Transport).await,
            }
                .map_err(|_| Missing::Source)?;
            let Dimension = |Name: &str| {
                Data[Name]
                    .as_u64()
                    .filter(|N| (1..=16384).contains(N))
                    .map(|N| N as u32)
                    .ok_or(Missing::Source)
            };
            Ok(VideoFrame {
                Number: Q.Number,
                Width: Dimension("Width")?,
                Height: Dimension("Height")?,
                Rotation: Q.Rotation,
                Picture: Data,
                Audio: None,
            })
        })
    }
}
pub(super) struct Tree;
impl Discovery<Binding> for Tree {
    fn Id(&self) -> &'static str {
        "ControlTree"
    }
    fn Discover<'a>(&'a self, B: &'a Binding) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            if !HasDisplay(B, &[]) {
                return vec![];
            }
            vec![Item(
                B,
                "ControlTree",
                Capabilities {
                    ControlTree: true,
                    ..Default::default()
                },
            )]
        })
    }
}
impl TargetExtras<Binding, Value> for Tree {
    type Answer = Option<Registry::Attachment>;
    type Error = Missing;
    fn Read<'a>(
        &'a self,
        _: Option<&'a ScreenComponent>,
        Query: Value,
    ) -> BoxFuture<'a, std::result::Result<Self::Answer, Missing>> {
        Box::pin(async move {
            Ok(Query
                .get("ControlPoint")
                .cloned()
                .map(Registry::Attachment::Point))
        })
    }
}
