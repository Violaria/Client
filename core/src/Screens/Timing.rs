//! Motion policy is selected once per approved target. The same samples drive
//! touch, pointer and keyboard adapters. No transport generates jitter.
use super::{Capabilities, Missing, Motion::*};
use ArmillaryProtocol::{ScreenComponent, ScreenParameter};

type Interval = (u16, u16);
#[derive(Clone, Copy)]
pub struct Timing {
    pub Hold: Interval,
    pub BetweenKeys: Interval,
    pub BetweenButtons: Interval,
    pub Swipe: Interval,
    pub PreferShort: bool,
    pub Radius: u16,
    pub MaximumOffset: u16,
    pub Curve: Curve,
    pub FastWheel: bool,
    pub Speed: u16,
    pub Precision: u16,
    pub TimeoutMs: u32,
    /// Time between two places of a path.
    pub EveryMs: u32,
}

const Intervals: &[&str] = &[
    "Auto", "50-75", "65-110", "80-120", "100-155", "150-250", "100-100",
];
const Offsets: &[&str] = &["0", "1", "2", "3", "4", "6", "8", "12", "16"];
fn Setting(Name: &str, Default: &str, Choices: &[&str]) -> ScreenParameter {
    ScreenParameter {
        Name: Name.into(),
        Default: Default.into(),
        Choices: Choices.iter().map(|V| (*V).into()).collect(),
    }
}
pub fn Parameters(Input: &Capabilities) -> Vec<ScreenParameter> {
    let mut List = vec![
        Setting("Speed", "Balanced", &["Relaxed", "Balanced", "Fast"]),
        Setting("Distribution", "Uniform", &["Uniform", "Short"]),
        Setting("HoldMs", "Auto", Intervals),
    ];
    if Input.AsciiText || Input.KeyboardKeys > 0 {
        List.push(Setting("KeyGapMs", "Auto", Intervals));
    }
    let Pointer = Input.RelativeRange > 0 || Input.AbsoluteRange > 0;
    if Pointer || Input.Contacts > 0 {
        let mut Curves = vec!["Smooth", "Fast", "Direct", "Decelerate", "Uniform"];
        if Input.AbsoluteRange > 0 {
            Curves.push("Absolute");
        }
        List.extend([
            Setting("ClickRadius", "3", Offsets),
            Setting("MaximumOffset", "3", Offsets),
            Setting("Trajectory", "Smooth", &Curves),
            Setting(
                "MotionSpeed",
                "45",
                &["5", "10", "20", "30", "45", "60", "75", "90", "100"],
            ),
            Setting(
                "MotionTimeoutMs",
                "10000",
                &["250", "500", "1000", "2000", "5000", "10000", "30000"],
            ),
        ]);
    }
    if Pointer {
        List.push(Setting("ButtonGapMs", "Auto", Intervals));
        List.push(Setting("Precision", "0", Offsets));
    }
    if Input.Wheel {
        List.push(Setting("WheelMode", "Manual", &["Manual", "Fast"]));
    }
    List
}
impl Timing {
    pub fn Read(Input: &ScreenComponent) -> Result<Self, Missing> {
        let Choice = |Name: &str| Input.Settings.get(Name).map(String::as_str);
        let (Hold, Swipe, Gap) = match Choice("Speed") {
            Some("Relaxed") => ((100, 155), (430, 620), (100, 155)),
            Some("Fast") => ((50, 75), (160, 235), (50, 75)),
            Some("Balanced") | None => ((65, 110), (280, 410), (80, 120)),
            _ => return Err(Missing::InvalidConfiguration),
        };
        let Number = |Name: &str, Default: u16| -> Result<u16, Missing> {
            match Choice(Name) {
                Some(V) => V.parse().map_err(|_| Missing::InvalidConfiguration),
                None => Ok(Default),
            }
        };
        let Range = |Name: &str, Default: Interval| -> Result<Interval, Missing> {
            match Choice(Name) {
                Some("Auto") | None => Ok(Default),
                Some(V) if Intervals.contains(&V) => {
                    let (A, B) = V.split_once('-').ok_or(Missing::InvalidConfiguration)?;
                    Ok((
                        A.parse().map_err(|_| Missing::InvalidConfiguration)?,
                        B.parse().map_err(|_| Missing::InvalidConfiguration)?,
                    ))
                }
                _ => Err(Missing::InvalidConfiguration),
            }
        };
        let Curve = match Choice("Trajectory") {
            Some("Smooth") | None => Curve::AccelerateDecelerate,
            Some("Fast") => Curve::Fast,
            Some("Absolute") => Curve::Absolute,
            Some("Direct") => Curve::Linear,
            Some("Uniform") => Curve::Uniform,
            Some("Decelerate") => Curve::Decelerate,
            _ => return Err(Missing::InvalidConfiguration),
        };
        let Speed = Number("MotionSpeed", 45)?;
        if !(5..=100).contains(&Speed) {
            return Err(Missing::InvalidConfiguration);
        }
        Ok(Self {
            Hold: Range("HoldMs", Hold)?,
            BetweenKeys: Range("KeyGapMs", Gap)?,
            BetweenButtons: Range("ButtonGapMs", Gap)?,
            Swipe,
            PreferShort: ArmillaryKernel::Screen::PreferShort(Input)?,
            Radius: Number("ClickRadius", 3)?,
            MaximumOffset: Number("MaximumOffset", 3)?,
            Curve,
            FastWheel: match Choice("WheelMode") {
                None | Some("Manual") => false,
                Some("Fast") => true,
                _ => return Err(Missing::InvalidConfiguration),
            },
            Speed,
            Precision: Number("Precision", 0)?,
            TimeoutMs: Number("MotionTimeoutMs", 10000)?.into(),
            EveryMs: 16,
        })
    }
    pub fn Unconfigured() -> Result<Self, Missing> {
        Self::Read(&ScreenComponent {
            Driver: String::new(),
            Endpoint: String::new(),
            Settings: Default::default(),
        })
    }
    pub fn Random(&self, Range: Interval) -> Result<u16, Missing> {
        Delay(
            Range.0,
            Range.1,
            self.PreferShort,
            uuid::Uuid::new_v4().as_u128() as u16,
        )
    }
    pub fn Duration(&self, Drag: bool) -> Result<u64, Missing> {
        if !Drag {
            return self.Random(self.Hold).map(u64::from);
        }
        let Ms = u32::from(self.Random(self.Swipe)?) * 45 / u32::from(self.Speed);
        if Ms > self.TimeoutMs {
            return Err(Missing::Timeout);
        }
        Ok(u64::from(Ms))
    }
    pub fn Pick(
        &self,
        At: Pixel,
        Target: Option<Region>,
        Allowed: Region,
        Excluded: &[Region],
    ) -> Result<Pixel, Missing> {
        let Seed = uuid::Uuid::new_v4().as_u128();
        Offset(
            At,
            Target,
            Allowed,
            Excluded,
            self.Radius.min(self.MaximumOffset),
            [Seed as u16, (Seed >> 16) as u16],
        )
    }
    /// Bounded normalized progress. Drivers interpolate only between the two
    /// endpoints that were approved for this frame.
    pub fn Path(&self, Duration: u32, Pixels: u32) -> Result<Vec<[u32; 2]>, Missing> {
        if Duration == 0 || Duration > self.TimeoutMs || Duration > 30000 {
            return Err(Missing::Timeout);
        }
        let Samples = match self.Curve {
            Curve::Absolute => 1,
            Curve::Fast => Duration.div_ceil(8),
            // One major-axis pixel per report, within the requested time budget.
            Curve::Linear => Pixels.max(1).min(Duration),
            _ => Duration.div_ceil(self.EveryMs),
        };
        let Start = Pixel { X: 0, Y: 0 };
        let End = Pixel { X: 10000, Y: 0 };
        (1..=Samples)
            .map(|I| {
                let At = I * Duration / Samples;
                Ok([At, self.Curve.Sample(Start, End, I, Samples)?.X])
            })
            .collect()
    }
    pub fn Wheel(&self, Count: i32) -> Result<Vec<(i8, u16)>, Missing> {
        if Count == 0 || Count.unsigned_abs() > 4096 {
            return Err(Missing::Wheel);
        }
        let mut Result = Vec::new();
        let mut Left = Count;
        let Limit = if self.FastWheel { 127 } else { 1 };
        while Left != 0 {
            let Steps = Left.clamp(-Limit, Limit);
            Left -= Steps;
            let Gap = if self.FastWheel || Left == 0 {
                0
            } else {
                self.Random(self.BetweenButtons)?
            };
            Result.push((Steps as i8, Gap));
        }
        Ok(Result)
    }
}

#[cfg(test)]
mod Tests {
    use super::*;

    #[test]
    fn GeneratedDurationIsNeverClippedToTheReceiversLimit() {
        let mut Policy = Timing::Unconfigured().unwrap();
        Policy.Speed = 5;
        Policy.Swipe = (300, 300);
        let Ms = Policy.Duration(true).unwrap();
        assert_eq!(Ms, 2700);
        assert_eq!(
            Capabilities::BridgeGesture().CheckDuration(Ms),
            Err(Missing::GestureDuration)
        );
    }

    #[test]
    fn SpeedPresetsControlTheActualSequenceIntervals() {
        let mut Input = ScreenComponent {
            Driver: "test".into(),
            Endpoint: "test".into(),
            Settings: Default::default(),
        };
        for (Name, Hold, Swipe, Gap) in [
            ("Relaxed", (100, 155), (430, 620), (100, 155)),
            ("Balanced", (65, 110), (280, 410), (80, 120)),
            ("Fast", (50, 75), (160, 235), (50, 75)),
        ] {
            Input.Settings.insert("Speed".into(), Name.into());
            let Policy = Timing::Read(&Input).unwrap();
            assert_eq!(
                (Policy.Hold, Policy.Swipe, Policy.BetweenButtons),
                (Hold, Swipe, Gap)
            );
            for (Drag, (Low, High)) in [(false, Hold), (true, Swipe)] {
                let Actual = Policy.Duration(Drag).unwrap();
                assert!((u64::from(Low)..=u64::from(High)).contains(&Actual));
                assert_eq!(
                    Policy.Path(Actual as u32, 10).unwrap().last(),
                    Some(&[Actual as u32, 10000])
                );
            }
            let Wheel = Policy.Wheel(2).unwrap();
            assert!((Gap.0..=Gap.1).contains(&Wheel[0].1));
            assert_eq!(Wheel[1], (1, 0));
        }
        for Name in ["Speed", "Distribution", "WheelMode", "Trajectory", "HoldMs"] {
            Input.Settings = [(Name.into(), "unlisted".into())].into();
            assert!(Timing::Read(&Input).is_err());
        }
    }
}
