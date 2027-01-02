//! The parts of a client that run as a process of their own, so that they end
//! or go on apart from it. A client starts itself again with their names.
#[cfg(target_os = "macos")]
mod Mac;
#[cfg(windows)]
mod Windows;
#[cfg(target_os = "linux")]
use ArmillaryHid::Software::Linux as System;
#[cfg(target_os = "macos")]
use ArmillaryHid::Software::Mac as System;
#[cfg(windows)]
use ArmillaryHid::Software::Windows as System;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
use ArmillaryHid::Software::{Myself, Owner, Worker};
#[cfg(target_os = "macos")]
pub(crate) use Mac::Recorder;
#[cfg(windows)]
pub(crate) use Windows::Recorder;

/// The program that holds the keyboard and mouse of this computer itself.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(crate) fn InputOwner(Watchdog: std::time::Duration) -> Option<tokio::process::Command> {
    let mut Program = Myself().ok()?;
    Program.arg(Owner).arg(Watchdog.as_millis().to_string());
    Some(Program.into())
}

/// Runs the part that the arguments name, or yields None for a usual start.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub fn Run() -> Option<std::io::Result<()>> {
    let Arguments: Vec<String> = std::env::args().skip(1).collect();
    match Arguments.as_slice() {
        [Part, Ms] if Part == Owner => Some(System::Own(Ms, false)),
        [Part, Ms, Work] if Part == Owner && Work == Worker => Some(System::Own(Ms, true)),
        #[cfg(windows)]
        Others => Windows::Run(Others),
        #[cfg(target_os = "macos")]
        Others => Mac::Run(Others),
        #[cfg(target_os = "linux")]
        _ => None,
    }
}
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn Run() -> Option<std::io::Result<()>> {
    None
}

/// Keeps a recording in step with the clock. A system may give nothing while
/// nothing plays, so silence fills the time.
#[cfg(any(test, target_os = "macos", windows))]
struct Steady {
    Start: std::time::Instant,
    /// Samples so far, each for both sides.
    Written: usize,
}
#[cfg(any(test, target_os = "macos", windows))]
impl Steady {
    const Rate: usize = 48_000;
    /// Two samples of 16 bits.
    const Frame: usize = 4;
    /// How late the sound of the system may be before silence takes its place.
    const Late: usize = Self::Rate / 10;
    fn Start() -> Self {
        Self {
            Start: std::time::Instant::now(),
            Written: 0,
        }
    }
    /// Adds silence to what is about to be written, and counts it.
    fn Fill(&mut self, Heard: &mut std::collections::VecDeque<u8>) {
        self.At(self.Start.elapsed(), Heard);
    }
    fn At(&mut self, Passed: std::time::Duration, Heard: &mut std::collections::VecDeque<u8>) {
        let Due = (Passed.as_secs_f64() * Self::Rate as f64) as usize;
        let Behind = Due.saturating_sub(self.Written + Heard.len() / Self::Frame);
        if Behind > Self::Late {
            Heard.resize(Heard.len() + Behind * Self::Frame, 0);
        }
        self.Written += Heard.len() / Self::Frame;
    }
}
/// Makes stereo in 16 bits from the parts of a sound, each with its number of
/// channels and its samples as floats. One channel goes to both sides.
#[cfg(any(test, target_os = "macos"))]
fn Blend(Parts: &[(usize, &[u8])]) -> Vec<u8> {
    let Sides: Vec<(&[u8], usize, usize)> = Parts
        .iter()
        .flat_map(|(Count, Bytes)| (0..*Count).map(move |Side| (*Bytes, *Count, Side)))
        .take(2)
        .collect();
    let (Some(Left), Some(Right)) = (Sides.first(), Sides.last()) else {
        return vec![];
    };
    let Read = |(Bytes, Count, Side): &(&[u8], usize, usize), Index: usize| {
        let At = (Index * Count + Side) * 4;
        let Value = f32::from_le_bytes(Bytes.get(At..At + 4)?.try_into().ok()?);
        Some(((Value.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).to_le_bytes())
    };
    (0..)
        .map_while(|Index| Some([Read(Left, Index)?, Read(Right, Index)?]))
        .flatten()
        .flatten()
        .collect()
}

#[cfg(test)]
mod Tests {
    use super::*;
    use std::{collections::VecDeque, time::Duration};

    #[test]
    fn SilenceFillsTheTimeInWhichNothingPlays() {
        let (mut Clock, mut Heard) = (Steady::Start(), VecDeque::from(vec![1; 400]));
        Clock.Fill(&mut VecDeque::new());
        Clock.At(Duration::from_millis(50), &mut Heard);
        assert_eq!(Heard.len(), 400);
        Heard.clear();
        Clock.At(Duration::from_secs(1), &mut Heard);
        assert_eq!(Heard.len() / Steady::Frame, Steady::Rate - 100);
        assert_eq!(Clock.Written, Steady::Rate);
    }
    #[test]
    fn EveryShapeOfSoundBecomesStereo() {
        let Bytes = |Values: &[f32]| -> Vec<u8> {
            Values
                .iter()
                .flat_map(|Value| Value.to_le_bytes())
                .collect()
        };
        let Read = |Parts: &[(usize, &[u8])]| -> Vec<i16> {
            Blend(Parts)
                .as_chunks()
                .0
                .iter()
                .map(|Pair| i16::from_le_bytes(*Pair))
                .collect()
        };
        let (Left, Right) = (Bytes(&[0.0, 2.0]), Bytes(&[-1.0, 0.5]));
        let Expected = [0, -32_767, 32_767, 16_383];
        assert_eq!(Read(&[(1, &Left), (1, &Right)]), Expected);
        assert_eq!(Read(&[(2, &Bytes(&[0.0, -1.0, 2.0, 0.5]))]), Expected);
        assert_eq!(Read(&[(1, &Right)]), [-32_767, -32_767, 16_383, 16_383]);
        assert!(Blend(&[]).is_empty());
    }
}
