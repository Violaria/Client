//! A new receiver owns an empty cache. Only a private blank surface with
//! fresh video and independent receiver evidence can populate it.
use super::*;
use crate::Screens::{
    Missing,
    Motion::{Calibration, Geometry, Measurements},
    Playback::{self, Command, Output},
};
use ArmillaryProtocol::{ScreenCapability, ScreenCatalog, ScreenComponent, ScreenRole};
use tokio::sync::Mutex;

type Result<T> = std::result::Result<T, Missing>;

pub(super) struct Feedback {
    pub Mapping: std::sync::Arc<Cache>,
    pub Source: Registry::Source,
    pub Choice: ScreenComponent,
    pub Driver: String,
    pub Range: u32,
    pub Timing: [Duration; 3],
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct View {
    Device: Geometry,
    Width: u32,
    Height: u32,
}

fn Number(Value: &Value) -> Result<u32> {
    Value
        .as_u64()
        .and_then(|V| V.try_into().ok())
        .ok_or(Missing::Calibration)
}
impl View {
    fn Read(Check: &Value, Generation: u64) -> Result<Self> {
        let Map = &Check["Geometry"];
        let Device = Geometry {
            Width: Number(&Map["Width"])?,
            Height: Number(&Map["Height"])?,
            Rotation: Number(&Check["Rotation"])?
                .try_into()
                .map_err(|_| Missing::Calibration)?,
            Generation,
        };
        Device.Bounds()?;
        let Width = Number(&Check["Width"])?;
        let Height = Number(&Check["Height"])?;
        if Check["Calibration"] != true
            || ![Width, Height, Device.Width, Device.Height]
                .iter()
                .all(|D| (2..=65535).contains(D))
            || (i64::from(Device.Width) * i64::from(Height)
                - i64::from(Device.Height) * i64::from(Width))
            .unsigned_abs()
                > u64::from(16 * Device.Width.max(Device.Height))
        {
            return Err(Missing::Calibration);
        }
        Ok(Self {
            Device,
            Width,
            Height,
        })
    }
    fn Center(self, Image: &Value) -> Result<Pixel> {
        // X2 and Y2 use twice the centre of a half-open video bounding box.
        let Convert = |Key: &str, Size: u32, Span: u32| -> Result<u32> {
            let V = Number(&Image[Key])?;
            if V == 0 || V >= 2 * Span {
                return Err(Missing::Calibration);
            }
            Ok((u64::from(V) * u64::from(Size) / (2 * u64::from(Span))) as u32)
        };
        Ok(Pixel {
            X: Convert("X2", self.Device.Width, self.Width)?,
            Y: Convert("Y2", self.Device.Height, self.Height)?,
        })
    }
}

#[derive(Default)]
pub(in crate::Phones::Control) struct Cache(Mutex<Option<(View, Calibration)>>);

impl Cache {
    /// An accepted five-point measurement without error, for driver contracts.
    #[cfg(test)]
    pub(super) fn Measured(Width: u32, Height: u32) -> Self {
        let Device = Geometry {
            Width,
            Height,
            Rotation: 0,
            Generation: 1,
        };
        let Exact = Device.Measure(Device.Points().unwrap()).unwrap();
        let Key = View {
            Device,
            Width,
            Height,
        };
        Self(Mutex::new(Some((Key, Exact))))
    }
    // Invalidate even when a rotated frame is only observed, or when the
    // picture disappears and later returns at the previous size.
    pub(in crate::Phones::Control) async fn Observe(&self, Check: Option<&Value>, Generation: u64) {
        let Current = Check.and_then(|V| View::Read(V, Generation).ok());
        let mut State = self.0.lock().await;
        if State.is_some_and(|(Key, _)| Some(Key) != Current) {
            *State = None;
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Evidence {
    Registration: String,
    Driver: String,
    Errors: [f64; 5],
    Limit: f64,
    Passed: bool,
}
pub(super) fn Describe(Base: &Path, Registration: &str, Catalog: &mut ScreenCatalog) {
    let Some(Data) = std::fs::read(Base.with_extension("calibration"))
        .ok()
        .filter(|B| B.len() <= 1024)
        .and_then(|B| serde_json::from_slice::<Evidence>(&B).ok())
    else {
        return;
    };
    if Data.Registration != Registration {
        return;
    }
    for Item in &mut Catalog.Items {
        if Item.Role != ScreenRole::Input
            || Item.Driver != Data.Driver
            || Item.Endpoint != Registration
        {
            continue;
        }
        let mut Append = |Name: &str, Value: String| {
            Item.Capabilities.push(ScreenCapability {
                Name: Name.into(),
                Value,
            })
        };
        Append(
            "CalibrationErrors",
            Data.Errors.map(|E| format!("{E:.2}")).join(" / "),
        );
        Append("CalibrationLimit", format!("{:.2}", Data.Limit));
        if !Data.Passed {
            Append("CalibrationFailed", "true".into());
        }
    }
}

pub(super) struct Surface<'a> {
    pub Endpoint: &'a Endpoint<'a>,
    pub Display: &'a Controls::Display,
    pub Query: &'a Value,
    pub Generation: u64,
    pub Feedback: &'a Feedback,
}

impl Surface<'_> {
    async fn Read(&self, View: View, Challenge: u32, Count: u8) -> Result<Value> {
        let Frame = self
            .Feedback
            .Source
            .Sample(
                Some(&self.Feedback.Choice),
                Registry::Query {
                    Display: self.Display.clone(),
                    Transport: self.Endpoint.Transport.into(),
                    Index: 0,
                    Number: u64::from(Count) + 1,
                    Rotation: View.Device.Rotation,
                    Marker: Some((Challenge, Count)),
                },
            )
            .await?;
        if (Frame.Width, Frame.Height, Frame.Rotation, Frame.Number)
            != (
                View.Width,
                View.Height,
                View.Device.Rotation,
                u64::from(Count) + 1,
            )
        {
            return Err(Missing::Calibration);
        }
        Ok(Frame.Picture)
    }
    fn Save(&self, M: Measurements, Passed: bool) -> Result<()> {
        let Evidence = Evidence {
            Registration: self.Endpoint.Guard.Registration.into(),
            Driver: self.Feedback.Driver.clone(),
            Errors: M.Errors,
            Limit: M.Limit,
            Passed,
        };
        let Data = serde_json::to_vec(&Evidence).map_err(|_| Missing::Calibration)?;
        crate::Durable::ReplaceFile(
            &self.Endpoint.Guard.Base.with_extension("calibration"),
            &Data,
        )
        .map_err(|_| Missing::Calibration)
    }
    async fn Measure<T: Sync>(
        &self,
        View: View,
        Out: &dyn Output<T>,
        Encode: impl Fn(Pixel) -> Result<T>,
    ) -> Result<Calibration> {
        let Guard = self.Endpoint.Guard;
        let Challenge = Uuid::new_v4().as_fields().0.max(1);
        let mut Query = self.Query.clone();
        Query["Action"] = json!("Calibrate");
        Query["Challenge"] = json!(Challenge);
        let Surface = Guard.Calibrate(self.Endpoint.Transport, self.Endpoint.Component, &Query);
        tokio::pin!(Surface);
        let Deadline = Instant::now() + self.Feedback.Timing[0];
        let Measure = async {
            let mut Samples = View.Device.Points()?;
            self.Read(View, Challenge, 0).await?;
            // A focused surface can already be visible in video while the
            // input dispatcher is still finishing the window transition.
            // Recheck the challenge on a new frame before the first press.
            Playback::Play(
                Out,
                &[Command::Delay(self.Feedback.Timing[1])],
                || Guard.InFlight(),
                Deadline,
            )
            .await?;
            self.Read(View, Challenge, 0).await?;
            for (Index, P) in Samples.iter_mut().enumerate() {
                let Contact = View.Device.Probe(Index, self.Feedback.Range)?;
                let Commands = [
                    Command::Send(Encode(Contact)?),
                    Command::Delay(self.Feedback.Timing[2]),
                    Command::Release,
                ];
                Playback::Play(Out, &Commands, || Guard.InFlight(), Deadline).await?;
                let Data = self.Read(View, Challenge, (Index + 1) as u8).await?;
                *P = View.Center(&Data)?;
            }
            Ok::<_, Missing>(Samples)
        };
        let Samples = tokio::select! {biased;
            _=&mut Surface=>return Err(Missing::Calibration),
            Result=Measure=>Result?,
        };
        let Actual: [[u32; 2]; 5] =
            serde_json::from_value(Surface.await.map_err(|_| Missing::Calibration)?)
                .map_err(|_| Missing::Calibration)?;
        let Measured = View.Device.Inspect(Samples)?;
        let Raw = Actual.map(|[X, Y]| Pixel { X, Y });
        let Match = Raw.iter().zip(Samples).all(|(A, B)| {
            f64::from(A.X.abs_diff(B.X)).hypot(f64::from(A.Y.abs_diff(B.Y))) <= Measured.Limit
        });
        let Accepted = View.Device.Measure(Raw).and_then(|_| Measured.Accept());
        self.Save(Measured, Match && Accepted.is_ok())?;
        if !Match {
            return Err(Missing::Calibration);
        }
        Accepted
    }

    pub async fn Calibrate<T: Sync>(
        &self,
        Out: &dyn Output<T>,
        Encode: impl Fn(Pixel) -> Result<T>,
    ) -> Outcome<()> {
        let View = View::Read(&self.Query["Check"], self.Generation).map_err(|_| Deny())?;
        let Pending = Pending::Begin(self.Endpoint.Guard.Base, self.Endpoint.Guard.CallId)?;
        let Result = self.Measure(View, Out, Encode).await;
        Pending.Finish()?;
        let Mapping=Result.map_err(|_|Fault("Phone.Denied","Screen calibration failed. Restore the blank calibration surface and observe again."))?;
        *self.Feedback.Mapping.0.lock().await = Some((View, Mapping));
        Ok(())
    }
}
impl Cache {
    pub async fn Map(&self, Range: u32) -> Result<impl Fn(Pixel) -> Result<Pixel> + use<>> {
        let (View, Accepted) = self.0.lock().await.ok_or(Missing::Calibration)?;
        Ok(move |P| Accepted.Map(View.Device, P, Range))
    }
}

impl Connected {
    pub(in crate::Phones::Control) async fn Calibrate(
        &mut self,
        Endpoint: Endpoint<'_>,
        Display: &Controls::Display,
        Query: &Value,
        Generation: u64,
    ) -> Outcome<bool> {
        let (Some(E), Some(Config), Some(Input)) = (&mut self.Equipment, &self.Config, &self.Input)
        else {
            return Ok(false);
        };
        if !E.Input.CalibrationPending && self.Mapping.0.lock().await.is_none() {
            // An accepted calibration can be invalidated by a loss of video.
            E.Input.CalibrationPending = self.Catalog.as_ref().is_some_and(|C| {
                crate::Screens::Equipment::Select(C, Config)
                    .is_ok_and(|G| G.Input.CalibrationPending)
            });
        }
        if self.Mapping.0.lock().await.is_some() || !E.Input.CalibrationPending {
            return Ok(false);
        }
        if !E.Source.CalibrationFeedback {
            return Err(Deny());
        }
        let Read = |Name: &str| -> Outcome<Duration> {
            let Value = Config
                .Input
                .Settings
                .get(Name)
                .cloned()
                .or_else(|| {
                    self.Catalog
                        .as_ref()?
                        .Items
                        .iter()
                        .find(|I| {
                            I.Role == ScreenRole::Input
                                && I.Driver == Config.Input.Driver
                                && I.Endpoint == Config.Input.Endpoint
                        })?
                        .Parameters
                        .iter()
                        .find(|P| P.Name == Name)
                        .map(|P| P.Default.clone())
                })
                .ok_or_else(Deny)?;
            Ok(Duration::from_millis(Value.parse().map_err(|_| Deny())?))
        };
        let Feedback = Feedback {
            Mapping: self.Mapping.clone(),
            Source: self.Source,
            Choice: Config.Source.clone(),
            Driver: Config.Input.Driver.clone(),
            Range: E.Input.TouchRange,
            Timing: [
                Read("CalibrationTimeoutMs")?,
                Read("SurfaceSettleMs")?,
                Read("ProbeHoldMs")?,
            ],
        };
        Input
            .Calibrate(Surface {
                Endpoint: &Endpoint,
                Display,
                Query,
                Generation,
                Feedback: &Feedback,
            })
            .await?;
        E.Input.CalibrationPending = false;
        Ok(true)
    }
}
#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn MarkerRequiresLiveDimensionsAndRegistration() {
        let mut Check = json!({"Width":320,"Height":640,"Rotation":0,"Calibration":true,"Geometry":{"Width":640,"Height":1280}});
        let Current = View::Read(&Check, 1).unwrap();
        let Center = Current.Center(&json!({"X2":319,"Y2":639})).unwrap();
        assert_eq!(Center, Pixel { X: 319, Y: 639 });
        for Bad in [json!({"X2":0,"Y2":2}), json!({"X2":640,"Y2":4}), json!({})] {
            assert_eq!(Current.Center(&Bad), Err(Missing::Calibration));
        }
        assert!(View::Read(&Check, 2).unwrap() != Current);
        Check["Width"] = json!(160);
        assert!(View::Read(&Check, 1).is_err());
        Check["Height"] = json!(320);
        assert!(View::Read(&Check, 1).unwrap() != Current);
        Check["Rotation"] = json!(180);
        assert!(View::Read(&Check, 1).unwrap().Device != Current.Device);
        Check["Calibration"] = json!(false);
        assert!(View::Read(&Check, 1).is_err());
        assert!(Current.Device.Probe(5, 100).is_err());
        let Map = Current
            .Device
            .Measure(Current.Device.Points().unwrap())
            .unwrap();
        for (I, Point) in Current.Device.Points().unwrap().into_iter().enumerate() {
            assert_eq!(
                Current.Device.Probe(I, 1000),
                Map.Map(Current.Device, Point, 1000)
            );
        }
    }

    #[tokio::test]
    async fn LostOrRotatedObservationDiscardsMappingBeforeNextAction() {
        let mut Check = json!({"Width":320,"Height":640,"Rotation":0,"Calibration":true,"Geometry":{"Width":320,"Height":640}});
        let Key = View::Read(&Check, 1).unwrap();
        let Mapping = Key.Device.Measure(Key.Device.Points().unwrap()).unwrap();
        let Stored = Cache::default();
        for Event in ["lost", "rotation", "registration"] {
            *Stored.0.lock().await = Some((Key, Mapping));
            Stored.Observe(Some(&Check), 1).await;
            assert!(Stored.0.lock().await.is_some());
            match Event {
                "lost" => Stored.Observe(None, 1).await,
                "rotation" => {
                    Check["Rotation"] = json!(180);
                    Stored.Observe(Some(&Check), 1).await;
                    Check["Rotation"] = json!(0);
                }
                _ => Stored.Observe(Some(&Check), 2).await,
            }
            Stored.Observe(Some(&Check), 1).await;
            assert!(Stored.0.lock().await.is_none());
        }
    }

    #[test]
    fn FailedMeasurementsAreVisibleOnlyOnTheOriginalBinding() {
        let Home = tempfile::tempdir().unwrap();
        let Base = Home.path().join("test");
        let M = Evidence {
            Registration: "sample".into(),
            Driver: "Pad".into(),
            Errors: [1., 2., 3., 4., 9.],
            Limit: 6.,
            Passed: false,
        };
        std::fs::write(
            Base.with_extension("calibration"),
            serde_json::to_vec(&M).unwrap(),
        )
        .unwrap();
        let mut Catalog:ScreenCatalog=serde_json::from_value(json!({"Items":[{"Role":"Input","Driver":"Pad","Endpoint":"sample","Title":"Input","Capabilities":[],"Parameters":[]}]})).unwrap();
        Describe(&Base, "other", &mut Catalog);
        assert!(Catalog.Items[0].Capabilities.is_empty());
        Describe(&Base, "sample", &mut Catalog);
        let Fields = &Catalog.Items[0].Capabilities;
        assert_eq!(Fields[0].Value, "1.00 / 2.00 / 3.00 / 4.00 / 9.00");
        assert!(
            Fields
                .iter()
                .any(|C| C.Name == "CalibrationFailed" && C.Value == "true")
        );
        ArmillaryKernel::Screen::ValidateCatalog(&Catalog).unwrap();
    }
}
