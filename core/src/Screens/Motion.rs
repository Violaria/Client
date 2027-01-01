//! All geometry is in displayed device pixels until the final conversion.
//! Fixed measurements and playback share one calibration and clipping policy.
use super::Missing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pixel {
    pub X: u32,
    pub Y: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub Width: u32,
    pub Height: u32,
    pub Rotation: u16,
    pub Generation: u64,
}
#[derive(Clone, Copy)]
pub struct Region {
    pub First: Pixel,
    pub Last: Pixel,
}
impl Region {
    pub fn Contains(self, P: Pixel) -> bool {
        (self.First.X..=self.Last.X).contains(&P.X) && (self.First.Y..=self.Last.Y).contains(&P.Y)
    }
    /// Test the continuous line between samples, including single pixel strips.
    pub fn Intersects(self, A: Pixel, B: Pixel) -> bool {
        let (mut Enter, mut Exit) = (0.0_f64, 1.0_f64);
        for (Start, End, Min, Max) in [
            (A.X, B.X, self.First.X, self.Last.X),
            (A.Y, B.Y, self.First.Y, self.Last.Y),
        ] {
            if Start == End {
                if !(Min..=Max).contains(&Start) {
                    return false;
                }
                continue;
            }
            let Delta = f64::from(End) - f64::from(Start);
            let Low = (f64::from(Min) - f64::from(Start)) / Delta;
            let High = (f64::from(Max) - f64::from(Start)) / Delta;
            Enter = Enter.max(Low.min(High));
            Exit = Exit.min(Low.max(High));
        }
        Enter <= Exit
    }
    fn Distance(self, P: Pixel) -> Option<u32> {
        if !self.Contains(P) {
            return None;
        }
        Some(
            (P.X - self.First.X)
                .min(self.Last.X - P.X)
                .min(P.Y - self.First.Y)
                .min(self.Last.Y - P.Y),
        )
    }
}
#[derive(Clone, Copy)]
pub struct Calibration {
    Geometry: Geometry,
    pub Errors: [f64; 5],
}
/// Diagnostic evidence is retained even if no mapping can be issued.
#[derive(Clone, Copy)]
pub struct Measurements {
    Geometry: Geometry,
    pub Errors: [f64; 5],
    pub Limit: f64,
    Valid: bool,
}
impl Measurements {
    pub fn Accept(self) -> Result<Calibration, Missing> {
        if !self.Valid {
            return Err(Missing::Calibration);
        }
        Ok(Calibration {
            Geometry: self.Geometry,
            Errors: self.Errors,
        })
    }
}

impl Geometry {
    pub fn Bounds(self) -> Result<Region, Missing> {
        if self.Width < 2 || self.Height < 2 || !matches!(self.Rotation, 0 | 90 | 180 | 270) {
            return Err(Missing::Calibration);
        }
        Ok(Region {
            First: Pixel { X: 0, Y: 0 },
            Last: Pixel {
                X: self.Width - 1,
                Y: self.Height - 1,
            },
        })
    }
    pub fn Points(self) -> Result<[Pixel; 5], Missing> {
        let Last = self.Bounds()?.Last;
        let X = Last.X / 10;
        let Y = Last.Y / 10;
        Ok([
            Pixel { X, Y },
            Pixel { X: Last.X - X, Y },
            Pixel { X, Y: Last.Y - Y },
            Pixel {
                X: Last.X - X,
                Y: Last.Y - Y,
            },
            Pixel {
                X: Last.X / 2,
                Y: Last.Y / 2,
            },
        ])
    }
    pub fn Measure(self, Observed: [Pixel; 5]) -> Result<Calibration, Missing> {
        self.Inspect(Observed)?.Accept()
    }
    pub fn Inspect(self, Observed: [Pixel; 5]) -> Result<Measurements, Missing> {
        let Targets = self.Points()?;
        let Bounds = self.Bounds()?;
        let Errors = std::array::from_fn(|I| {
            f64::from(Observed[I].X.abs_diff(Targets[I].X))
                .hypot(f64::from(Observed[I].Y.abs_diff(Targets[I].Y)))
        });
        let Limit = (0.005 * f64::from(self.Width.min(self.Height))).max(6.0);
        let Valid =
            Observed.iter().all(|P| Bounds.Contains(*P)) && Errors.iter().all(|E| *E <= Limit);
        Ok(Measurements {
            Geometry: self,
            Errors,
            Limit,
            Valid,
        })
    }
    /// Only fixed blank-surface probes are available before acceptance.
    pub fn Probe(self, Index: usize, Range: u32) -> Result<Pixel, Missing> {
        let P = *self.Points()?.get(Index).ok_or(Missing::Calibration)?;
        self.Scale(P, Range)
    }
    fn Scale(self, Point: Pixel, Range: u32) -> Result<Pixel, Missing> {
        let Bounds = self.Bounds()?;
        if !Bounds.Contains(Point) || Range == 0 {
            return Err(Missing::Calibration);
        }
        let Scale = |Value: u32, Max: u32| {
            ((u64::from(Value) * u64::from(Range) + u64::from(Max / 2)) / u64::from(Max)) as u32
        };
        let X = Scale(Point.X, Bounds.Last.X);
        let Y = Scale(Point.Y, Bounds.Last.Y);
        Ok(match self.Rotation {
            0 => Pixel { X, Y },
            90 => Pixel { X: Range - Y, Y: X },
            180 => Pixel {
                X: Range - X,
                Y: Range - Y,
            },
            270 => Pixel { X: Y, Y: Range - X },
            _ => return Err(Missing::Calibration),
        })
    }
}

impl Calibration {
    pub fn Map(&self, Current: Geometry, Point: Pixel, Range: u32) -> Result<Pixel, Missing> {
        if self.Geometry != Current {
            return Err(Missing::Calibration);
        }
        Current.Scale(Point, Range)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    AccelerateDecelerate,
    Fast,
    Absolute,
    Linear,
    Decelerate,
    Uniform,
}
impl Curve {
    pub fn Sample(
        self,
        From: Pixel,
        To: Pixel,
        Elapsed: u32,
        Duration: u32,
    ) -> Result<Pixel, Missing> {
        if Elapsed > Duration || Duration == 0 {
            return Err(Missing::Target);
        }
        let T = f64::from(Elapsed) / f64::from(Duration);
        let Ratio = match self {
            Self::AccelerateDecelerate => T * T * (3.0 - 2.0 * T),
            Self::Decelerate => T * (2.0 - T),
            Self::Absolute => 1.0,
            Self::Fast => 1.0 - (1.0 - T).powi(4),
            Self::Linear | Self::Uniform => T,
        };
        let Coordinate =
            |A: u32, B: u32| (f64::from(A) + (f64::from(B) - f64::from(A)) * Ratio).round() as u32;
        Ok(Pixel {
            X: Coordinate(From.X, To.X),
            Y: Coordinate(From.Y, To.Y),
        })
    }
}

pub fn Offset(
    At: Pixel,
    Bounds: Option<Region>,
    Allowed: Region,
    Excluded: &[Region],
    Radius: u16,
    Random: [u16; 2],
) -> Result<Pixel, Missing> {
    let Safe = |P| Allowed.Contains(P) && !Excluded.iter().any(|R| R.Contains(P));
    if !Safe(At) {
        return Err(Missing::Target);
    }
    let Limit = match Bounds {
        Some(Target) => Target
            .Distance(At)
            .and_then(|D| D.checked_sub(2))
            .ok_or(Missing::Target)?,
        None => 3,
    }
    .min(u32::from(Radius));
    let Pick =
        |I: usize| i64::from(Random[I]) * i64::from(2 * Limit + 1) / 65536 - i64::from(Limit);
    let X = Pick(0);
    let Y = Pick(1);
    let Adjust = |Value: u32, Delta: i64| u32::try_from(i64::from(Value) + Delta).ok();
    if X * X + Y * Y <= i64::from(Limit).pow(2)
        && let (Some(X), Some(Y)) = (Adjust(At.X, X), Adjust(At.Y, Y))
        && Safe(Pixel { X, Y })
    {
        return Ok(Pixel { X, Y });
    }
    Ok(At)
}
pub use ArmillaryKernel::Screen::Delay;
