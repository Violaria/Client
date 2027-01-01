//! Adapt the already authorized phone gesture to the shared frame gate.
//! No inverse adapter exists: a screen step cannot mint a phone permission.
use super::*;
use crate::Screens::Playback::{Event, Sequence};
use crate::Screens::{Blocked, Loop};
use ArmillaryKernel::Screen::Disposition;
use ArmillaryProtocol::{PhonePoint, ScreenFrame, ScreenSpace};

pub(super) fn Failure(Block: Blocked) -> DeviceFault {
    match Block {
        Blocked::Capability(C) => {
            Fault("Phone.Denied", format!("Missing screen capability: {C:?}"))
        }
        Blocked::Frame(Cause) => Registry::Limit(Cause),
    }
}

// Convert only original phone tools. A typed action never passes through this adapter.
fn Legacy(Op: &PhoneOperation, Frame: &ScreenFrame, Timing: MotionPolicy) -> Outcome<ScreenAction> {
    let Point = |P: &PhonePoint| ArmillaryKernel::Screen::Pixels(P, Frame);
    let A = match (&Op.Action, &Op.Gesture) {
        (PhoneAction::Tap, Some(G)) => match G.HoldMs {
            Some(Ms) => json!({"Kind":"LongPress","Point":Point(&G.Point),"DurationMs":Ms}),
            None => json!({"Kind":"Click","Point":Point(&G.Point),"Button":"Left"}),
        },
        (PhoneAction::Swipe, Some(G)) => {
            let Ms = match G.HoldMs {
                Some(M) => M,
                None => Timing.Duration(true).map_err(|_| Deny())?,
            };
            json!({"Kind":"Drag","Point":Point(&G.Point),"End":Point(G.End.as_ref().ok_or_else(Deny)?),"DurationMs":Ms,"Button":"Left"})
        }
        (PhoneAction::Key, None) => json!({"Kind":"Key","Name":Op.Key}),
        (PhoneAction::Input, Some(G)) => json!({"Kind":"Type","Text":G.Text}),
        _ => return Err(Deny()),
    };
    serde_json::from_value(A).map_err(|_| Deny())
}

impl Connected {
    pub(in crate::Phones::Control) fn Observe(
        &mut self,
        Id: &str,
        Size: (u64, u64),
    ) -> Outcome<()> {
        if Size.0 == 0 || Size.1 == 0 {
            return Err(Stale());
        }
        self.Frame = Some(ScreenFrame {
            ObservationId: Id.into(),
            Number: self.Number,
            Space: ScreenSpace::FramePixels,
            Width: Size.0,
            Height: Size.1,
        });
        Ok(())
    }

    pub(in crate::Phones::Control) fn Prepare<'a>(
        &'a mut self,
        Endpoint: Endpoint<'a>,
        Write: Write<'_>,
        Page: Option<&Page>,
    ) -> Outcome<Issue<'a>> {
        let Driver = self.Input.as_deref().ok_or_else(Deny)?;
        let Page = Page.ok_or_else(Stale)?;
        let Frame = self.Frame.take();
        if let Write::Legacy(Op) = Write
            && Page.Visual.is_none()
        {
            return ControlCommand(Driver, Endpoint, Op, Page);
        }
        let Frame = Frame.ok_or_else(Stale)?;
        let Timing = match &self.Config {
            Some(C) => MotionPolicy::Read(&C.Input),
            None => MotionPolicy::Unconfigured(),
        }
        .map_err(|_| Deny())?;
        let (Action, Gesture) = match Write {
            Write::Legacy(Op) => {
                Visual::Target(Op, Page, Endpoint.Guard.Policy)?;
                (Legacy(Op, &Frame, Timing)?, json!(Op.Gesture))
            }
            Write::Step(Package, S) => {
                if S.Frame != Frame
                    || Package != Page.Package
                    || !Page.View.Matches(Some(&Frame.ObservationId))
                {
                    return Err(Stale());
                }
                let Data = Page.Visual.as_ref().ok_or_else(Stale)?;
                (S.Action.clone(), Geometry(S, Data)?)
            }
        };
        let Display = Visual::Display(Endpoint.Guard.Policy)?;
        let Check = Page.Visual.as_ref().ok_or_else(Stale)?;
        let mut Command = json!({"Package":Page.Package,"Visual":Display.Areas,"Check":Check,
            "LabelDigest":Check["LabelDigest"],"Gesture":Gesture,"Revision":Page.View.Revision});
        let Blocks = Exclusions(&Check["Geometry"])?;
        let E = self.Equipment.as_ref().ok_or_else(Deny)?;
        let (Method, mut Batch) = if let Some(Counter) = &self.Limits {
            let mut Limits = Counter.lock().map_err(|_| Deny())?;
            let (Disposition, Method, Batch) =
                Loop::Admit(&mut Limits, E, &Action, Timing).map_err(Failure)?;
            if Disposition != Disposition::Input {
                return Err(Deny());
            }
            (Method, Batch)
        } else {
            if !matches!(Write, Write::Legacy(_)) {
                return Err(Deny());
            }
            let Missing = |M| Failure(Blocked::Capability(M));
            let Method = E.Plan(&Action).map_err(Missing)?;
            (
                Method,
                Sequence::Prepare(&Action, Method, Timing).map_err(Missing)?,
            )
        };
        let Provider = match Method {
            Method::Clipboard | Method::Application => self.Provider(Method).ok_or_else(Deny)?,
            Method::InputMethod if !E.Input.InputMethod => {
                self.Provider(Method).ok_or_else(Deny)?
            }
            _ => Driver,
        };
        Motion(&mut Batch, &mut Command, &Frame, Timing, &Blocks)?;
        Provider.Prepare(
            Endpoint,
            Intent {
                Action: Some(Action),
                Command,
                Batch: Some(Batch),
                Mapping: Some(self.Mapping.clone()),
            },
        )
    }
}

// Only local page checks use these coordinates. The driver receives every
// contact, button, code, modifier, duration and wheel step in the original action.
fn Geometry(S: &ScreenStep, Data: &Value) -> Outcome<Value> {
    use ArmillaryProtocol::{ScreenAction::*, ScreenPoint};
    let Pixel = |P: &ScreenPoint| {
        let Axis = |V: u64, N: u64| (V * 1000 + (N - 1) / 2) / (N - 1).max(1);
        json!({"X":Axis(P.X,S.Frame.Width),"Y":Axis(P.Y,S.Frame.Height)})
    };
    let Tap = |P: &ScreenPoint| -> Outcome<Value> {
        let Some(Control) = Data.get("ControlPoint") else {
            return Ok(Pixel(P));
        };
        let Expected = serde_json::from_value(Control.clone()).map_err(|_| Stale())?;
        if !ArmillaryKernel::Screen::AtTarget(S, &Expected) {
            return Err(Stale());
        }
        Ok(Control.clone())
    };
    // The page check sees one point. A located target therefore has to hold
    // every stationary contact, including one beside a moving finger.
    if let Touch(A) = &S.Action
        && ArmillaryKernel::Screen::Activates(&S.Action)
    {
        Tap(&A.Contacts.first().ok_or_else(Deny)?.Start)?;
    }
    Ok(match &S.Action {
        Click(A) => json!({"Point":Tap(&A.Point)?}),
        LongPress(A) => json!({"Point":Tap(&A.Point)?}),
        DoubleClick(A) => json!({"Point":Tap(&A.Point)?}),
        Drag(A) => json!({"Point":Pixel(&A.Point),"End":Pixel(&A.End)}),
        Touch(A) => match A
            .Contacts
            .iter()
            .find_map(|C| C.End.as_ref().map(|E| (&C.Start, E)))
        {
            Some((Start, End)) => json!({"Point":Pixel(Start),"End":Pixel(End)}),
            None => json!({"Point":Tap(&A.Contacts.first().ok_or_else(Deny)?.Start)?}),
        },
        Type(A) => json!({"Point":Data.get("ControlPoint").ok_or_else(Stale)?,"Text":A.Text}),
        _ => Value::Null,
    })
}
fn CheckSegment(Blocks: &[Region], A: Pixel, B: Pixel) -> Outcome<()> {
    if Blocks.iter().any(|R| R.Intersects(A, B)) {
        return Err(Protected());
    }
    Ok(())
}
fn Exclusions(Map: &Value) -> Outcome<Vec<Region>> {
    let Some(Blocks) = Map.get("Excluded") else {
        return Ok(vec![]);
    };
    let Axis = |Key: &str| {
        Map[Key]
            .as_u64()
            .filter(|V| (1..=65535).contains(V))
            .ok_or_else(Protected)
    };
    let (W, H) = (Axis("Width")?, Axis("Height")?);
    let List: Vec<[u64; 4]> = serde_json::from_value(Blocks.clone()).map_err(|_| Protected())?;
    List.into_iter()
        .map(|[L, T, R, B]| {
            if L >= R || T >= B || R > 1000 || B > 1000 {
                return Err(Protected());
            }
            BoxPixels(&json!([
                L * W / 1000,
                T * H / 1000,
                (R * W).div_ceil(1000),
                (B * H).div_ceil(1000)
            ]))
        })
        .collect()
}
// Inclusive pixels inside a half-open rectangle measured by the target.
// Recompute from the observed crop, never from the scaled video dimensions.
pub(super) fn BoxPixels(Data: &Value) -> Outcome<Region> {
    let Values = Data.as_array().filter(|V| V.len() == 4).ok_or_else(Stale)?;
    let At = |I: usize| {
        Values[I]
            .as_u64()
            .and_then(|N| u32::try_from(N).ok())
            .filter(|N| *N <= 65535)
            .ok_or_else(Stale)
    };
    let Box = Region {
        First: Pixel {
            X: At(0)?,
            Y: At(1)?,
        },
        Last: Pixel {
            X: At(2)?.checked_sub(1).ok_or_else(Stale)?,
            Y: At(3)?.checked_sub(1).ok_or_else(Stale)?,
        },
    };
    if !Box.Contains(Box.First) {
        return Err(Stale());
    }
    Ok(Box)
}

// Transform the one admitted trajectory into the current crop. Both bridge
// and external inputs use its duration, samples and landing point.
fn Motion(
    Batch: &mut Sequence,
    Command: &mut Value,
    Frame: &ScreenFrame,
    Timing: MotionPolicy,
    Blocks: &[Region],
) -> Outcome<()> {
    let Pointing =
        Command["Gesture"].get("Point").is_some() && Command["Gesture"].get("Text").is_none();
    if Pointing {
        Command["Gesture"]["HoldMs"] = json!(Batch.Duration().as_millis());
        if Command["Gesture"].get("End").is_some() {
            Command["Path"] = json!(Batch.Path);
        }
    }
    let Some(Map) = Command["Check"].get("Geometry") else {
        return Ok(());
    };
    let Area = BoxPixels(&Map["Viewport"])?;
    let Project = |X: u64, Y: u64, Width: u64, Height: u64| {
        let Axis =
            |At: u64, Size: u64, A: u32, B: u32| A + ((u64::from(B - A) * At) / Size.max(1)) as u32;
        Pixel {
            X: Axis(X, Width, Area.First.X, Area.Last.X),
            Y: Axis(Y, Height, Area.First.Y, Area.Last.Y),
        }
    };
    let Center = if let Some(P) = Command["Gesture"].get("Point") {
        let At = |P: &Value| -> Outcome<Pixel> {
            Ok(Project(
                P["X"].as_u64().ok_or_else(Deny)?,
                P["Y"].as_u64().ok_or_else(Deny)?,
                1000,
                1000,
            ))
        };
        let From = At(P)?;
        let To = Command["Gesture"]
            .get("End")
            .map(At)
            .transpose()?
            .map_or(From, |V| V);
        CheckSegment(Blocks, From, To)?;
        Some(From)
    } else {
        None
    };
    let Landing = if Pointing && Command["Gesture"].get("End").is_none() {
        let Center = Center.ok_or_else(Deny)?;
        let Target = Map.get("Target").map(BoxPixels).transpose()?;
        let P = Timing
            .Pick(Center, Target, Area, Blocks)
            .map_err(|_| Deny())?;
        Command["Landing"] = json!({"X":P.X,"Y":P.Y});
        Some(P)
    } else {
        None
    };
    let mut Previous: Vec<Pixel> = vec![];
    for Event in &mut Batch.Events {
        let Points = match Event {
            Event::Contacts(P) => P.as_mut_slice(),
            Event::Position { At, .. } => std::slice::from_mut(At),
            _ => continue,
        };
        for (I, P) in Points.iter_mut().enumerate() {
            *P = match (I, Landing) {
                (0, Some(L)) => L,
                _ => Project(P.X.into(), P.Y.into(), Frame.Width - 1, Frame.Height - 1),
            };
            if !Area.Contains(*P) {
                return Err(Deny());
            }
            CheckSegment(Blocks, Previous.get(I).copied().map_or(*P, |V| V), *P)?;
        }
        Previous.clear();
        Previous.extend_from_slice(Points);
    }
    Ok(())
}

#[cfg(test)]
mod Boundaries {
    use super::*;
    #[test]
    fn ASecondFingerCannotTouchBesideTheLocatedTarget() {
        let (Hit, Other) = (json!({"X":10,"Y":15}), json!({"X":3,"Y":4}));
        let Located = json!({"ControlPoint":{"X":500,"Y":500}});
        for (Contacts, Accepted) in [
            (json!([{"Start":Hit}]), true),
            (json!([{"Start":Hit},{"Start":Other}]), false),
            (json!([{"Start":Other},{"Start":Hit}]), false),
            (json!([{"Start":Hit,"End":Other},{"Start":Other}]), false),
            (
                json!([{"Start":Hit,"End":Other},{"Start":Other,"End":Hit}]),
                true,
            ),
        ] {
            let Id = Uuid::new_v4().to_string();
            let Step = ArmillaryKernel::Screen::Decode(&json!({"Version":"1","TargetId":"phone",
                "ConnectionId":Id,"Generation":1,
                "Frame":{"ObservationId":Id,"Number":1,"Width":21,"Height":31,"Space":"FramePixels"},
                "Action":{"Kind":"Touch","DurationMs":80,"Contacts":Contacts}}))
            .unwrap();
            assert_eq!(Geometry(&Step, &Located).is_ok(), Accepted, "{Contacts}");
            assert!(Geometry(&Step, &json!({})).is_ok());
        }
    }
    #[test]
    fn PointerAndTouchSendThePixelsCheckedForTheCroppedFrame() {
        use crate::Screens::Positioning;
        let Frame = ScreenFrame {
            ObservationId: "sample".into(),
            Number: 1,
            Space: ScreenSpace::FramePixels,
            Width: 21,
            Height: 31,
        };
        let Policy = MotionPolicy::Unconfigured().unwrap();
        let At = |X, Y| Pixel { X, Y };
        for Mode in [
            Positioning::Absolute,
            Positioning::Relative,
            Positioning::Touch,
        ] {
            let Run = |Blocks: &[Region], Gesture: Value| {
                let mut Command =
                    json!({"Check":{"Geometry":{"Viewport":[13,17,94,78]}},"Gesture":Gesture});
                let mut Batch = Sequence {
                    Events: [At(0, 0), At(20, 30)]
                        .map(|P| match Mode {
                            Positioning::Touch => Event::Contacts(vec![P]),
                            _ => Event::Position {
                                At: P,
                                Mode,
                                Precision: 0,
                            },
                        })
                        .into(),
                    Path: vec![],
                };
                Motion(&mut Batch, &mut Command, &Frame, Policy, Blocks)?;
                let Points = Batch
                    .Events
                    .iter()
                    .map(|E| match E {
                        Event::Position { At, .. } => *At,
                        Event::Contacts(P) => P[0],
                        _ => panic!(),
                    })
                    .collect::<Vec<_>>();
                Ok::<_, DeviceFault>((Points, Command["Landing"].clone()))
            };
            assert_eq!(Run(&[], Value::Null).unwrap().0, [At(13, 17), At(93, 77)]);
            let Strip = Region {
                First: At(53, 17),
                Last: At(53, 77),
            };
            assert!(Run(&[Strip], Value::Null).is_err());
            let (Points, Landing) = Run(&[], json!({"Point":{"X":500,"Y":500}})).unwrap();
            for P in Points {
                assert_eq!(Landing, json!({"X":P.X,"Y":P.Y}));
            }
        }
    }
    #[test]
    fn ExcludedStripsGuardTheWholeTrajectory() {
        let Blocks =
            Exclusions(&json!({"Width":201,"Height":305,"Excluded":[[500,100,501,900]]})).unwrap();
        let At = |X, Y| Pixel { X, Y };
        assert!(CheckSegment(&Blocks, At(99, 90), At(102, 90)).is_err());
        assert!(CheckSegment(&Blocks, At(100, 90), At(100, 90)).is_err());
        assert!(CheckSegment(&Blocks, At(100, 1), At(100, 20)).is_ok());
        assert!(CheckSegment(&Blocks, At(99, 95), At(99, 89)).is_ok());
        assert!(Exclusions(&json!({"Excluded":[[0,1,3,2]]})).is_err());
    }
}
