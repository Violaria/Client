//! Draws the sky over the horizon of a place at a moment.
//!
//! The view is unrolled: azimuth runs across, altitude runs up, and the
//! horizon is the last line. An observer north of the equator faces south,
//! one south of it faces north, so that the Sun, the Moon and the planets
//! cross the picture. The picture carries no text.
//!
//! What is drawn is restrained: gold points for the stars and the Milky Way,
//! a gold Moon, one white line. What makes the picture is computed: the
//! colour of the air at each half cell, from the lights that are in the sky.
use super::{
    Catalogue,
    Ephemeris::{self, Moment, Place},
    Location,
};
use crate::Canvas::{Canvas, Cell, Colour, Light, Linear, Mix, Shown};

/// The sky far from any light, and near the horizon.
const DeepColour: Colour = [11, 14, 50];
const BlueColour: Colour = [22, 30, 90];
/// The sky under the Sun.
const DayColour: Colour = [74, 112, 196];
const GoldColour: Colour = [238, 198, 96];
/// The points of the Milky Way, and a star while it twinkles.
const Dust: Colour = [202, 164, 80];
/// The lit limb of the Moon and the brightest stars.
const PaleColour: Colour = [255, 240, 204];
const White: Colour = [232, 232, 238];
/// Light scattered by the air.
const SilverLight: Light = [0.10, 0.145, 0.44];
/// The silver white the air around the Sun turns toward, in linear values.
const SunGlow: Light = [0.81, 0.81, 0.86];
/// How far the air at the Sun's edge turns toward it, and the pixels over which that falls to a third.
const SunGlowShare: f64 = 0.75;
const SunGlowReach: f64 = 4.0;
/// The colours of the twilight at the horizon under the Sun, in the evening
/// and in the morning, and the pale light each has become further from there.
const AmberColour: Colour = [184, 126, 82];
const AmberPale: Colour = [129, 113, 107];
const RoseColour: Colour = [186, 126, 132];
const RosePale: Colour = [128, 122, 134];
/// The most the air turns toward the twilight.
const TwilightShare: f64 = 0.88;
/// Altitudes of the Sun in degrees: the twilight begins, is full from and to,
/// and has ended.
const TwilightSpan: [f64; 4] = [-14.0, -4.0, 2.0, 12.0];
/// Degrees of altitude over which the twilight falls to a third: at its
/// faintest, and more when it is full.
const TwilightHeight: (f64, f64) = (4.5, 8.5);
/// The power of the altitude in that fall: over 1, the colour holds near the
/// horizon and leaves the high sky as it is.
const TwilightFall: f64 = 1.5;
/// The share of the twilight far from the Sun's side, and the degrees of azimuth over which it falls to that.
const TwilightAround: f64 = 0.16;
const TwilightBeside: f64 = 54.0;
/// The share of its light the twilight has when it begins; it has all of it with the Sun on the horizon.
const TwilightDim: f64 = 0.25;
/// The share of the Moon's glow and of the shade of its dark side that daylight leaves.
const MoonGlowByDay: f64 = 0.3;
const MoonShadeByDay: f64 = 0.12;

/// Degrees of azimuth across the picture, and of altitude it is given room for.
const AcrossSeconds: f64 = 240.0;
const AltitudeMost: f64 = 80.0;
/// A star lower than this is not drawn; a point of the Milky Way needs more.
const StarFloor: f64 = 0.8;
const MoteFloor: f64 = 2.0;
/// Stars drawn per cell of the picture at night.
const StarsPerCell: f64 = 0.15;
/// The share of the stars that stays with the Sun up.
const StarsByDay: f64 = 0.12;
/// Points of the Milky Way per dot where it is densest, and the density of
/// the embedded table there in points per square degree.
const MotesPerDot: f64 = 0.85;
const TablePeak: f64 = 1.3;
/// Magnitudes under which a star is a four-pointed star, and a round point.
const BrightestShare: f64 = 0.9;
const BrightShare: f64 = 2.2;
/// The Moon's radius in cell widths, as a share of the rows and at least.
const MoonByRows: f64 = 0.3;
const MoonLeast: f64 = 2.4;
const SunRadius: f64 = 1.9;
/// The share by which a slow noise changes lit air, and its periods in cell
/// widths, half cell heights and seconds.
const NoiseShare: f64 = 0.07;
const NoisePeriods: (f64, f64, f64) = (9.0, 5.0, 6.0);

/// The seconds between two twinkles of a faint star and of a bright one, at
/// the least and at the most, and the seconds one twinkle lasts.
const TwinkleFaint: (f64, f64, f64) = (8.0, 20.0, 0.6);
const TwinkleBright: (f64, f64, f64) = (2.5, 6.0, 0.8);
/// The levels a twinkle of a faint star and of a bright one passes through
/// between rest and its height.
const TwinkleLevels: (f64, f64) = (2.0, 4.0);
/// The share of its light a star loses at the height of a twinkle, high in the
/// sky and at the horizon, where its light crosses more air.
const TwinkleDepths: (f64, f64) = (0.45, 0.8);
/// The least share of that loss a twinkle reaches; twinkles differ.
const TwinkleLeast: f64 = 0.6;
/// How far a bright star goes toward a paler colour when it flashes.
const TwinkleFlash: f64 = 0.7;

/// The picture: the rows of the sky, then the horizon line.
pub type Picture = Vec<Vec<Cell>>;

/// How the sphere is laid on the picture.
struct View {
    SiderealTime: f64,
    Latitude: f64,
    /// The azimuth at the left edge.
    Left: f64,
    /// Whether the observer faces north.
    North: bool,
    Columns: usize,
    Rows: usize,
    /// Dots per degree of azimuth and of altitude.
    Across: f64,
    Up: f64,
}
impl View {
    fn New(Columns: usize, Rows: usize, Moment: Moment, Location: &Location) -> Self {
        let North = Location.Latitude < 0.0;
        let Across = (Columns * 2) as f64 / AcrossSeconds;
        Self {
            SiderealTime: Ephemeris::SiderealTime(Moment, Location.Longitude),
            Latitude: Location.Latitude.to_radians(),
            Left: if North { 240.0 } else { 60.0 },
            North,
            Columns,
            Rows,
            Across,
            Up: Across.min((Rows * 4) as f64 / AltitudeMost),
        }
    }
    /// Altitude and azimuth (from north through east) of an equatorial place, in degrees.
    fn Horizontal(&self, RightAscension: f64, Declination: f64) -> (f64, f64) {
        let (Declination, Hour) = (
            Declination.to_radians(),
            (self.SiderealTime - RightAscension).to_radians(),
        );
        let Latitude = self.Latitude;
        let Altitude = (Latitude.sin() * Declination.sin()
            + Latitude.cos() * Declination.cos() * Hour.cos())
        .asin();
        let Azimuth = (-Declination.cos() * Hour.sin()).atan2(
            Declination.sin() * Latitude.cos() - Declination.cos() * Latitude.sin() * Hour.cos(),
        );
        (
            Altitude.to_degrees(),
            Azimuth.to_degrees().rem_euclid(360.0),
        )
    }
    /// Degrees of azimuth from the left edge, within -60..300.
    fn Offset(&self, Azimuth: f64) -> f64 {
        let Offset = (Azimuth - self.Left).rem_euclid(360.0);
        if Offset < 300.0 {
            Offset
        } else {
            Offset - 360.0
        }
    }
    /// The dot of an equatorial place that is over `floor` degrees and in view.
    fn Dot(&self, RightAscension: f64, Declination: f64, Floor: f64) -> Option<(usize, usize)> {
        let (Altitude, Azimuth) = self.Horizontal(RightAscension, Declination);
        let Offset = self.Offset(Azimuth);
        if Altitude < Floor || !(0.0..AcrossSeconds).contains(&Offset) {
            return None;
        }
        let (X, Y) = (
            (Offset * self.Across) as usize,
            (Altitude * self.Up) as usize,
        );
        (X < self.Columns * 2 && Y < self.Rows * 4).then(|| (X, self.Rows * 4 - 1 - Y))
    }
    /// A place in view as cell widths from the left and half cell heights from the top.
    fn Point(&self, Place: &Place) -> Option<(f64, f64, f64)> {
        let (Altitude, Azimuth) = self.Horizontal(Place.RightAscension, Place.Declination);
        let Offset = self.Offset(Azimuth);
        (Altitude > 0.0 && (0.0..AcrossSeconds).contains(&Offset)).then(|| {
            (
                Offset * self.Across / 2.0,
                ((self.Rows * 4) as f64 - Altitude * self.Up) / 2.0,
                Altitude,
            )
        })
    }
}

fn Lattice(X: i64, Y: i64, Time: i64) -> f64 {
    let Mixed = (X.wrapping_mul(374_761_393)
        + Y.wrapping_mul(668_265_263)
        + Time.wrapping_mul(2_147_483_647)) as u64
        & 0xFFFF_FFFF;
    let Mixed = ((Mixed ^ (Mixed >> 13)).wrapping_mul(1_274_126_177)) & 0xFFFF_FFFF;
    ((Mixed ^ (Mixed >> 16)) & 0xFFFF) as f64 / 65_535.0
}
/// Slow value noise in -1..=1: coarse in space, smooth in time.
fn Noise(X: usize, Y: usize, Second: i64) -> f64 {
    let (GridX, GridY, GridTime) = (
        X as f64 / NoisePeriods.0,
        Y as f64 / NoisePeriods.1,
        Second as f64 / NoisePeriods.2,
    );
    let (CellX, CellY, CellTime) = (GridX.floor(), GridY.floor(), GridTime.floor());
    let Smooth = |Share: f64| Share * Share * (3.0 - 2.0 * Share);
    let (ShareX, ShareY, ShareTime) = (
        Smooth(GridX - CellX),
        Smooth(GridY - CellY),
        GridTime - CellTime,
    );
    let (CellX, CellY, CellTime) = (CellX as i64, CellY as i64, CellTime as i64);
    let Plane = |Time: i64| {
        let Upper =
            Lattice(CellX, CellY, Time) * (1.0 - ShareX) + Lattice(CellX + 1, CellY, Time) * ShareX;
        let Lower = Lattice(CellX, CellY + 1, Time) * (1.0 - ShareX)
            + Lattice(CellX + 1, CellY + 1, Time) * ShareX;
        Upper * (1.0 - ShareY) + Lower * ShareY
    };
    (Plane(CellTime) * (1.0 - ShareTime) + Plane(CellTime + 1) * ShareTime) * 2.0 - 1.0
}

/// 0 under `from`, 1 over `to`, rising smoothly between them.
fn Eased(Value: f64, From: f64, To: f64) -> f64 {
    let Share = ((Value - From) / (To - From)).clamp(0.0, 1.0);
    Share * Share * (3.0 - 2.0 * Share)
}
/// The twilight of a moment: how far the Sun's altitude lets the air turn,
/// the share of its light, the colour at the horizon under the Sun and the
/// pale one further off.
struct Twilight {
    Share: f64,
    Strength: f32,
    Full: Light,
    Pale: Light,
}
impl Twilight {
    /// The twilight for a Sun at this altitude and azimuth; none in the night and in the day.
    fn Of(Altitude: f64, Azimuth: f64) -> Option<Self> {
        let [Begins, Full, Still, Ended] = TwilightSpan;
        let Share = Eased(Altitude, Begins, Full) * (1.0 - Eased(Altitude, Still, Ended));
        // West of the meridian it is evening.
        let (Full, Pale) = if Azimuth.rem_euclid(360.0) > 180.0 {
            (AmberColour, AmberPale)
        } else {
            (RoseColour, RosePale)
        };
        let Strength = TwilightDim + (1.0 - TwilightDim) * Eased(Altitude, Begins + 4.0, 0.0);
        (Share > 0.0).then_some(Self {
            Share,
            Strength: Strength as f32,
            Full: Linear(Full),
            Pale: Linear(Pale),
        })
    }
    /// The light the air turns toward and how far, at an altitude and at
    /// degrees of azimuth from the Sun. Air that turns little turns toward
    /// the pale light, so blue becomes a paler blue before it takes the colour.
    fn Turn(&self, Altitude: f64, Beside: f64) -> (Light, f32) {
        let Height = TwilightHeight.0 + TwilightHeight.1 * self.Share;
        let Around =
            TwilightAround + (1.0 - TwilightAround) * (-(Beside / TwilightBeside).powi(2)).exp();
        let Weight = self.Share * (-(Altitude / Height).powf(TwilightFall)).exp() * Around;
        let Deep = Eased(Weight, 0.0, 1.0) as f32;
        let Toward = [0, 1, 2].map(|Channel| {
            (self.Pale[Channel] + (self.Full[Channel] - self.Pale[Channel]) * Deep) * self.Strength
        });
        (Toward, (TwilightShare * Weight) as f32)
    }
}
/// The lights of the sky at the moment, and the light they give a point.
struct Lights {
    /// Points of the Milky Way per half-cell pixel, blurred.
    Haze: Vec<f64>,
    Columns: usize,
    Tall: usize,
    Up: f64,
    Across: f64,
    /// The Moon in view: its centre, radius and lit share.
    Moon: Option<(f64, f64, f64, f64)>,
    /// The Sun in view, and its place across even when it is not.
    Sun: Option<(f64, f64)>,
    SunAcross: f64,
    /// 0 in the night, 1 with the Sun well up; and how strongly a low Sun shows.
    Day: f64,
    Dusk: f64,
    Twilight: Option<Twilight>,
    /// The second of the slow noise; none where the light must stand still.
    Second: Option<i64>,
}
impl Lights {
    /// The colour of the air at a half-cell pixel.
    fn At(&self, X: usize, Y: usize) -> Colour {
        let (CentreX, CentreY) = (X as f64 + 0.5, Y as f64 + 0.5);
        let Altitude = ((self.Tall as f64 - CentreY) * 2.0 / self.Up).max(0.0);
        // The air is thicker near the horizon.
        let mut Silver = 0.05 * (-Altitude / 10.0).exp();
        let Haze = self.Haze[Y.min(self.Tall - 1) * self.Columns + X];
        Silver += 0.26 * (1.0 - self.Day) * (Haze / 2.6).min(1.0).powf(1.3);
        if let Some((MoonX, MoonY, Body, Lit)) = self.Moon {
            let Away = ((CentreX - MoonX).hypot(CentreY - MoonY) - Body).max(0.0) / Body;
            let Glow = 0.55 * (-Away / 0.55).exp()
                + 0.20 * (-Away / 2.4).exp()
                + 0.07 * (-Away / 9.0).exp();
            let Daylight = 1.0 - (1.0 - MoonGlowByDay) * self.Day;
            Silver += (0.25 + 0.75 * Lit) * Glow * Daylight;
        }
        if self.Dusk > 0.0 {
            let Reach = (30.0 + 40.0 * self.Dusk) * self.Across / 2.0;
            let Beside = (-((CentreX - self.SunAcross) / Reach).powi(2)).exp();
            Silver += 0.42 * self.Dusk * Beside * (-Altitude / (4.0 + 12.0 * self.Dusk)).exp();
        }
        // The air around the Sun turns toward silver white; it takes no colour of its own.
        let Glare = self.Sun.map_or(0.0, |(SunX, SunY)| {
            let Away = (CentreX - SunX).hypot(CentreY - SunY);
            SunGlowShare * (-Away / SunGlowReach).exp()
        }) as f32;
        if let Some(Second) = self.Second {
            // Only lit air stirs.
            Silver *= 1.0 + NoiseShare * Noise(X, Y, Second);
        }
        let Night = Mix(DeepColour, BlueColour, (-Altitude / 34.0).exp() as f32);
        let Twilight = self.Twilight.as_ref().map_or(0.0, |Light| Light.Share);
        let CalmNight = Mix(Night, [21, 30, 50], Twilight as f32);
        Silver *= 1.0 - Twilight * 0.72;
        let Base = Linear(Mix(
            CalmNight,
            DayColour,
            (self.Day * (0.9 - 0.68 * Twilight)) as f32,
        ));
        let Beside = (CentreX - self.SunAcross) / (self.Across / 2.0);
        let Turn = self
            .Twilight
            .as_ref()
            .map(|Twilight| Twilight.Turn(Altitude, Beside));
        Shown([0, 1, 2].map(|Channel| {
            let mut Air = Base[Channel] + Silver as f32 * SilverLight[Channel];
            if let Some((Toward, Share)) = Turn {
                Air += Share * (Toward[Channel] - Air);
            }
            Air + Glare * (SunGlow[Channel] - Air)
        }))
    }
}
/// A box blur of the Milky Way points, twice, over five pixels across and three up.
fn Blurred(Haze: Vec<f64>, Columns: usize, Tall: usize) -> Vec<f64> {
    let Once = |Haze: &[f64]| -> Vec<f64> {
        (0..Tall * Columns)
            .map(|Index| {
                let (X, Y) = (Index % Columns, Index / Columns);
                let mut Sum = 0.0;
                for NearY in Y.saturating_sub(1)..(Y + 2).min(Tall) {
                    for NearX in X.saturating_sub(2)..(X + 3).min(Columns) {
                        Sum += Haze[NearY * Columns + NearX];
                    }
                }
                Sum / 15.0
            })
            .collect()
    };
    Once(&Once(&Haze))
}
/// What stands at a cell: dots of one colour, or a character.
enum Drawn {
    Dot(usize, usize, Colour),
    Mark(usize, usize, char, Colour),
}
/// The stars and Milky Way points of the picture, and the Milky Way counted per half-cell pixel.
fn Points(View: &View, Night: f64) -> (Vec<Drawn>, Vec<f64>) {
    let (Columns, Tall) = (View.Columns, View.Rows * 2);
    let mut Drawn = Vec::new();
    let mut Haze = vec![0.0; Columns * Tall];
    let Keep = (MotesPerDot * View.Across * View.Up / TablePeak).min(1.0);
    for Mote in Catalogue::MilkyWay() {
        if let Some((X, Y)) = View.Dot(Mote.RightAscension, Mote.Declination, MoteFloor) {
            Haze[Y / 2 * Columns + X / 2] += 1.0 / Keep.max(0.2);
            if Mote.Weight < Keep * Night {
                Drawn.push(Drawn::Dot(X, Y, Dust));
            }
        }
    }
    let Most = ((Columns * View.Rows) as f64
        * StarsPerCell
        * (StarsByDay + (1.0 - StarsByDay) * Night)) as usize;
    let Visible = Catalogue::Stars().iter().filter_map(|Star| {
        Some((
            Star,
            View.Dot(Star.RightAscension, Star.Declination, StarFloor)?,
        ))
    });
    for (Star, (X, Y)) in Visible.take(Most) {
        if Star.Magnitude < BrightestShare {
            Drawn.push(Drawn::Mark(X / 2, Y / 4, '✦', PaleColour));
        } else if Star.Magnitude < BrightShare {
            Drawn.push(Drawn::Mark(X / 2, Y / 4, '•', GoldColour));
        } else {
            Drawn.push(Drawn::Dot(X, Y, GoldColour));
        }
    }
    (Drawn, Haze)
}
/// The cells a disc may touch along one axis, where a cell is `scale` units.
fn Reach(Centre: f64, Radius: f64, Scale: f64) -> std::ops::Range<usize> {
    ((Centre - Radius) / Scale - 1.0).max(0.0) as usize
        ..((Centre + Radius) / Scale + 2.0).max(0.0) as usize
}
/// Whether a point of the Moon's disc is lit: `across` and `down` from its
/// centre, `body` its radius, `phase` the Moon's elongation in degrees. The
/// lit side is toward the Sun, which is west of a waxing Moon: on the right
/// for an observer facing south, on the left for one facing north.
fn Sunlit(Across: f64, Down: f64, Body: f64, Phase: f64, North: bool) -> bool {
    let Toward = if (Phase < 180.0) != North { 1.0 } else { -1.0 };
    let Terminator = (Body * Body - Down * Down).max(0.0).sqrt() * Phase.to_radians().cos();
    Toward * Across > Terminator
}
/// Draws the Moon: its dark side a shade against its own light, its lit part
/// gold with a pale limb. By day and in the twilight the dark side is nearly the sky.
fn DrawMoon(Canvas: &mut Canvas, Moon: (f64, f64, f64), Phase: f64, North: bool, Day: f64) {
    let (MoonX, MoonY, Body) = Moon;
    // No star shows through the Moon.
    for Row in 0..Canvas.Rows() {
        for Column in 0..Canvas.Columns() {
            if (Column as f64 + 0.5 - MoonX).hypot((Row * 2) as f64 + 1.0 - MoonY) <= Body + 0.3 {
                Canvas.Clear(Column, Row);
            }
        }
    }
    let Shade = Mix(DeepColour, BlueColour, 0.3);
    let Depth = (0.8 * (1.0 - (1.0 - MoonShadeByDay) * Day)) as f32;
    Canvas.Patch(
        Reach(MoonX, Body, 1.0),
        Reach(MoonY, Body, 2.0),
        |X, Y, Under| {
            let (Across, Down) = (f64::from(X) - MoonX, f64::from(Y) - MoonY);
            let Distance = Across * Across + Down * Down;
            if Distance > Body * Body {
                Under
            } else if Sunlit(Across, Down, Body, Phase, North) {
                Mix(
                    GoldColour,
                    PaleColour,
                    (0.2 + 0.6 * (Distance / (Body * Body)).powi(2)) as f32,
                )
            } else {
                Mix(Under, Shade, Depth)
            }
        },
    );
}
fn DrawSun(Canvas: &mut Canvas, SunX: f64, SunY: f64) {
    Canvas.Patch(
        Reach(SunX, SunRadius, 1.0),
        Reach(SunY, SunRadius, 2.0),
        |X, Y, Under| {
            let Distance = (f64::from(X) - SunX).hypot(f64::from(Y) - SunY);
            if Distance < SunRadius {
                Mix(Under, PaleColour, (2.4 - Distance) as f32)
            } else {
                Under
            }
        },
    );
}
/// The colour of a cell's character at a moment. A star rests at its colour
/// and twinkles for a moment at intervals of its own: it dims toward the sky
/// behind it, more deeply near the horizon where its light crosses more air,
/// and a bright star at times flashes paler instead. The Milky Way, the Moon
/// and the horizon keep their colour. With `fine` light a twinkle passes
/// through levels; without it a star steps to the next colour of the palette.
pub fn Twinkle(
    Cell: &Cell,
    Column: usize,
    Row: usize,
    Rows: usize,
    Moment: Moment,
    Fine: bool,
) -> Colour {
    let Bright = matches!(Cell.Glyph, '✦' | '•');
    let Star = Bright || (matches!(Cell.Glyph, '\u{2801}'..='\u{28FF}') && Cell.Fore == GoldColour);
    if !Star {
        return Cell.Fore;
    }
    let ((Least, Most, Lasting), Levels) = if Bright {
        (TwinkleBright, TwinkleLevels.1)
    } else {
        (TwinkleFaint, TwinkleLevels.0)
    };
    let (Place, Down) = (Column as i64, Row as i64);
    let Interval = Least + (Most - Least) * Lattice(Place, Down, 1);
    let Turn = Moment / Interval + Lattice(Place, Down, 2);
    let Count = Turn.floor();
    // The twinkle is the end of each turn.
    let Within = 1.0 - (1.0 - (Turn - Count)) * Interval / Lasting;
    let Level = ((std::f64::consts::PI * Within.max(0.0)).sin() * Levels).round() / Levels;
    if Level <= 0.0 {
        return Cell.Fore;
    }
    let Count = Count as i64;
    let Flash = Bright && Lattice(Place, Down, Count.wrapping_mul(2).wrapping_add(3)) > 0.5;
    let Paler = if Cell.Fore == PaleColour {
        White
    } else {
        PaleColour
    };
    if !Fine {
        return match (Level > 0.5, Flash) {
            (false, _) => Cell.Fore,
            (true, true) => Paler,
            (true, false) if Cell.Fore == PaleColour => GoldColour,
            (true, false) => Dust,
        };
    }
    if Flash {
        return Mix(Cell.Fore, Paler, (TwinkleFlash * Level) as f32);
    }
    let Low = (Row + 1) as f64 / Rows as f64;
    let Depth = TwinkleDepths.0 + (TwinkleDepths.1 - TwinkleDepths.0) * Low;
    let Reach = TwinkleLeast
        + (1.0 - TwinkleLeast) * Lattice(Place, Down, Count.wrapping_mul(2).wrapping_add(4));
    Mix(Cell.Fore, Cell.Ground, (Depth * Reach * Level) as f32)
}
/// Degrees of the Sun over the horizon of a place at a moment.
pub fn SunAltitude(Moment: Moment, Location: &Location) -> f64 {
    let Sun = Ephemeris::Sun(Moment);
    let View = View::New(1, 1, Moment, Location);
    View.Horizontal(Sun.RightAscension, Sun.Declination).0
}
/// When the indexed sky uses neutral night and twilight colours.
pub fn LowSun(Altitude: f64) -> bool {
    Altitude < TwilightSpan[3]
}

/// The restrained indexed colours of the lower sky. A warm glow takes copper
/// or dusty rose, leaving neutral steps for the far side and for high air.
pub fn LowSkyEntry(Colour: Colour) -> u8 {
    let [Red, Green, Blue] = Colour.map(u16::from);
    let Light = (Red + 2 * Green + Blue) / 4;
    if Red <= Green + 12 || Red <= Blue + 12 {
        return (234 + Light.saturating_sub(17) / 14).min(238) as u8;
    }
    if Blue + 22 < Green {
        match Light {
            121.. => 137,
            83.. => 94,
            _ => 238,
        }
    } else {
        match Light {
            115.. => 138,
            80.. => 95,
            _ => 238,
        }
    }
}

/// The sky clock of `rows` rows of sky and one horizon line. With `fine`
/// light the lit air stirs; without, the picture changes only as the sky
/// moves.
pub fn Picture(
    Columns: usize,
    Rows: usize,
    Moment: Moment,
    Location: &Location,
    Fine: bool,
) -> Picture {
    let View = View::New(Columns, Rows, Moment, Location);
    let (Sun, Moon) = (Ephemeris::Sun(Moment), Ephemeris::Moon(Moment));
    let Phase = Ephemeris::Elongation(&Sun, &Moon);
    let (SunAltitude, SunAzimuth) = View.Horizontal(Sun.RightAscension, Sun.Declination);
    let Day = ((SunAltitude + 6.0) / 12.0).clamp(0.0, 1.0);
    let Dusk = ((SunAltitude + 18.0) / 18.0).clamp(0.0, 1.0)
        * (1.0 - 0.55 * (SunAltitude / 15.0).clamp(0.0, 1.0));
    let Twilight = Twilight::Of(SunAltitude, SunAzimuth);
    // The dark side of the Moon fades into a twilit sky as into the day's.
    let Fading = Twilight
        .as_ref()
        .map_or(Day, |Twilight| Day.max(Twilight.Share));
    let (Drawn, Haze) = Points(&View, 1.0 - Day);
    let Tall = Rows * 2;
    let Body = (Rows as f64 * MoonByRows).max(MoonLeast);
    // The whole disc stays over the horizon.
    let MoonPlace = View
        .Point(&Moon)
        .map(|(X, Y, _)| (X, Y.min(Tall as f64 - Body - 0.5), Body));
    let SunPlace = View.Point(&Sun).map(|(X, Y, _)| (X, Y));
    let Lights = Lights {
        Haze: Blurred(Haze, Columns, Tall),
        Columns,
        Tall,
        Up: View.Up,
        Across: View.Across,
        Moon: MoonPlace.map(|(X, Y, Body)| (X, Y, Body, (1.0 - Phase.to_radians().cos()) / 2.0)),
        Sun: SunPlace,
        SunAcross: View.Offset(SunAzimuth) * View.Across / 2.0,
        Day,
        Dusk,
        Twilight,
        Second: Fine.then_some(Moment.floor() as i64),
    };
    let mut Canvas = Canvas::New(Columns, Rows, |X, Y| Lights.At(X, Y));
    for Item in Drawn {
        match Item {
            Drawn::Dot(X, Y, Colour) => Canvas.Dot(X, Y, Colour),
            // A brighter star already stands at a cell that is marked.
            Drawn::Mark(Column, Row, _, _) if Canvas.Marked(Column, Row) => {}
            Drawn::Mark(Column, Row, Glyph, Colour) => Canvas.Mark(Column, Row, Glyph, Colour),
        }
    }
    if let Some(Moon) = MoonPlace {
        DrawMoon(&mut Canvas, Moon, Phase, View.North, Fading);
    }
    if let Some((SunX, SunY)) = SunPlace {
        DrawSun(&mut Canvas, SunX, SunY);
    }
    let mut Cells = Canvas.Cells();
    // The horizon: a thin white line at the foot of the sky.
    Cells.push(
        (0..Columns)
            .map(|Column| Cell {
                Glyph: '▁',
                Fore: White,
                Ground: Lights.At(Column, Tall - 1),
            })
            .collect(),
    );
    Cells
}

#[cfg(test)]
#[path = "SceneTests.rs"]
mod Tests;
