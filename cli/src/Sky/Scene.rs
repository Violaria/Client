//! Draws the sky over the horizon of a place at a moment.
//!
//! The view is unrolled: azimuth runs across, altitude runs up, and the
//! horizon is the last line. An observer north of the equator faces south,
//! one south of it faces north, so that the Sun, the Moon and the planets
//! cross the picture. The picture carries no text.
//!
//! The picture is light on a canvas of half-cell pixels: the colour of the
//! air at each pixel, from the lights that are in the sky; a gold Moon; one
//! white line. Over the air every star and the Milky Way stand as fine dots,
//! a few to a cell: the brightest stars pale, the bright ones gold, the
//! others gold, white and pale blue. At night fireflies drift as dots over
//! the horizon and now and then a meteor crosses the sky.
use super::{
    Catalogue,
    Ephemeris::{self, Moment, Place},
    Location,
};
use crate::Canvas::{Blend, Braille, Canvas, Cell, Colour, DotBit, Light, Linear, Mix, Scaled};

/// The sky far from any light, and near the horizon.
const DeepColour: Colour = [11, 14, 50];
const BlueColour: Colour = [22, 30, 90];
/// The sky under the Sun.
const DayColour: Colour = [74, 112, 196];
const GoldColour: Colour = [238, 198, 96];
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

/// Degrees of azimuth across the picture at the most and at the least, and
/// of altitude from the horizon to its top. A tall picture shows less of
/// the horizon, so that a degree stays about as wide as it is high.
const AcrossSeconds: f64 = 240.0;
const AcrossLeast: f64 = 120.0;
const AltitudeMost: f64 = 80.0;
/// A star lower than this is not drawn; a point of the Milky Way needs more.
const StarFloor: f64 = 0.8;
const MoteFloor: f64 = 2.0;
/// Stars drawn per cell of the picture at night.
const StarsPerCell: f64 = 0.12;
/// The share of the stars that stays with the Sun up, and the share of its
/// light each of them loses.
const StarsByDay: f64 = 0.12;
const StarsFadeByDay: f64 = 0.9;
/// Points of the Milky Way per dot where it is densest, and the density of
/// the embedded table there in points per square degree.
const MotesPerDot: f64 = 0.85;
const TablePeak: f64 = 1.3;
/// The colour of a point of the Milky Way.
const MoteColour: Colour = [138, 146, 190];
/// Stars brighter than these magnitudes are dots of gold and of pale white.
const GoldStar: f64 = 2.2;
const PaleStar: f64 = 0.9;
/// Dots fainter than this magnitude take the dim colour of their kind.
const DimDot: f64 = 3.6;
/// The colours of the dots, bright and dim, and the share of the dots that
/// takes each: gold, white and pale blue.
const DotTints: [(Colour, Colour, f64); 3] = [
    ([238, 198, 96], [196, 160, 82], 0.5),
    ([238, 236, 228], [170, 172, 190], 0.35),
    ([186, 206, 252], [128, 146, 200], 0.15),
];
/// Two pixels whose colours differ by no more than this, summed over the
/// channels, are one ground for dots.
const DotGroundApart: u16 = 12;
/// The Moon's radius in pixels, as a share of the rows, at least and at most.
const MoonByRows: f64 = 0.3;
const MoonLeast: f64 = 2.4;
const MoonMost: f64 = 8.0;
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
/// The share of light a bright star gains when it flashes.
const TwinkleFlash: f64 = 0.8;
/// Magnitudes under which a star twinkles as a bright one.
const BrightShare: f64 = 2.2;

/// Fireflies per column of the picture, the pixels over the horizon they
/// keep to, and their colour at the height of their light.
const FirefliesPerColumn: f64 = 1.0 / 22.0;
const FireflyHeight: f64 = 5.0;
const FireflyColour: Colour = [232, 255, 122];
/// The seconds of a meteor's turn, the share of turns that pass without one,
/// the seconds one crosses for, and the pixels of its trail.
const MeteorTurn: f64 = 11.0;
const MeteorSkipped: f64 = 0.25;
const MeteorCrossing: f64 = 0.9;
const MeteorTrail: usize = 14;
const MeteorColour: Colour = [255, 246, 226];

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
    /// Degrees of azimuth across the picture.
    Span: f64,
    /// Pixels per degree of azimuth and of altitude.
    Across: f64,
    Up: f64,
}
impl View {
    fn New(Columns: usize, Rows: usize, Moment: Moment, Location: &Location) -> Self {
        let North = Location.Latitude < 0.0;
        let Up = (Rows * 2) as f64 / AltitudeMost;
        let Span = (Columns as f64 / Up).clamp(AcrossLeast, AcrossSeconds);
        // The middle of the picture is due south, or due north.
        let Middle = if North { 360.0 } else { 180.0 };
        Self {
            SiderealTime: Ephemeris::SiderealTime(Moment, Location.Longitude),
            Latitude: Location.Latitude.to_radians(),
            Left: (Middle - Span / 2.0).rem_euclid(360.0),
            North,
            Columns,
            Rows,
            Span,
            Across: Columns as f64 / Span,
            Up,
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
    /// Where an equatorial place over `floor` degrees and in view falls, in
    /// pixels from the left and from the top.
    fn Spot(&self, RightAscension: f64, Declination: f64, Floor: f64) -> Option<(f64, f64)> {
        let (Altitude, Azimuth) = self.Horizontal(RightAscension, Declination);
        let Offset = self.Offset(Azimuth);
        if Altitude < Floor || !(0.0..self.Span).contains(&Offset) {
            return None;
        }
        let Tall = (self.Rows * 2) as f64;
        let (X, Y) = (Offset * self.Across, Tall - Altitude * self.Up);
        (X < self.Columns as f64 && (0.0..Tall).contains(&Y)).then_some((X, Y))
    }
    /// A place in view in pixels from the left and from the top, and its altitude.
    fn Point(&self, Place: &Place) -> Option<(f64, f64, f64)> {
        let (Altitude, Azimuth) = self.Horizontal(Place.RightAscension, Place.Declination);
        let Offset = self.Offset(Azimuth);
        (Altitude > 0.0 && (0.0..self.Span).contains(&Offset)).then(|| {
            (
                Offset * self.Across,
                (self.Rows * 2) as f64 - Altitude * self.Up,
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
    /// The light of the air at a pixel.
    fn At(&self, X: usize, Y: usize) -> Light {
        let (CentreX, CentreY) = (X as f64 + 0.5, Y as f64 + 0.5);
        let Altitude = ((self.Tall as f64 - CentreY) / self.Up).max(0.0);
        // The air is thicker near the horizon.
        let mut Silver = 0.05 * (-Altitude / 10.0).exp();
        if let Some((MoonX, MoonY, Body, Lit)) = self.Moon {
            let Away = ((CentreX - MoonX).hypot(CentreY - MoonY) - Body).max(0.0) / Body;
            let Glow = 0.55 * (-Away / 0.55).exp()
                + 0.20 * (-Away / 2.4).exp()
                + 0.07 * (-Away / 9.0).exp();
            let Daylight = 1.0 - (1.0 - MoonGlowByDay) * self.Day;
            Silver += (0.25 + 0.75 * Lit) * Glow * Daylight;
        }
        if self.Dusk > 0.0 {
            let Reach = (30.0 + 40.0 * self.Dusk) * self.Across;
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
        let Beside = (CentreX - self.SunAcross) / self.Across;
        let Turn = self
            .Twilight
            .as_ref()
            .map(|Twilight| Twilight.Turn(Altitude, Beside));
        [0, 1, 2].map(|Channel| {
            let mut Air = Base[Channel] + Silver as f32 * SilverLight[Channel];
            if let Some((Toward, Share)) = Turn {
                Air += Share * (Toward[Channel] - Air);
            }
            Air + Glare * (SunGlow[Channel] - Air)
        })
    }
}
/// A star of the picture: its column and the pixel row it is in, the
/// Braille bit of its dot, its colour at rest, and whether it twinkles as a
/// bright star.
#[derive(Clone, Copy, Debug)]
pub struct Star {
    pub X: usize,
    pub Y: usize,
    pub Bit: u8,
    pub Colour: Colour,
    pub Bright: bool,
}
/// The tint of a lot among shares that add to one.
fn Drawn<T: Copy>(Lot: f64, Tints: &[(T, f64)]) -> T {
    let mut Below = 0.0;
    Tints
        .iter()
        .find(|(_, Part)| {
            Below += Part;
            Lot < Below
        })
        .map_or(Tints[0].0, |(Tint, _)| *Tint)
}
/// The cell of a spot in pixels, and the Braille bit of the dot it falls on.
fn DotOf(X: f64, Y: f64) -> (usize, usize, u8) {
    let (Column, Row) = (X as usize, (Y / 2.0) as usize);
    let Across = (((X - Column as f64) * 2.0) as usize).min(1);
    let Down = (((Y / 2.0 - Row as f64) * 4.0) as usize).min(3);
    (Column, Row, DotBit(Across, Down))
}
/// A star of a magnitude where it falls: a dot of pale white, of gold, or
/// of gold, white or pale blue at random.
fn StarOf(Index: usize, Magnitude: f64, X: f64, Y: f64) -> Star {
    let (Column, _, Bit) = DotOf(X, Y);
    let Colour = if Magnitude < PaleStar {
        PaleColour
    } else if Magnitude < GoldStar {
        GoldColour
    } else {
        let Tints = DotTints.map(|(Lit, Dim, Part)| ((Lit, Dim), Part));
        let (Lit, Dim) = Drawn(Lattice(Index as i64, 7, 11), &Tints);
        if Magnitude < DimDot { Lit } else { Dim }
    };
    Star {
        X: Column,
        Y: Y as usize,
        Bit,
        Colour,
        Bright: Magnitude < BrightShare,
    }
}
/// The stars of the picture, brightest first, and the dots of the Milky Way
/// as cells and Braille bits.
fn Points(View: &View, Night: f64) -> (Vec<Star>, Vec<(usize, usize, u8)>) {
    let mut Motes = Vec::new();
    // A dot is half a pixel each way.
    let Keep = (MotesPerDot * 4.0 * View.Across * View.Up / TablePeak).min(1.0);
    for Mote in Catalogue::MilkyWay() {
        if Mote.Weight >= Keep * Night {
            continue;
        }
        if let Some((X, Y)) = View.Spot(Mote.RightAscension, Mote.Declination, MoteFloor) {
            Motes.push(DotOf(X, Y));
        }
    }
    let Most = ((View.Columns * View.Rows) as f64
        * StarsPerCell
        * (StarsByDay + (1.0 - StarsByDay) * Night)) as usize;
    let mut Taken = std::collections::HashSet::new();
    let Stars = Catalogue::Stars()
        .iter()
        .enumerate()
        .filter_map(|(Index, Star)| {
            let (X, Y) = View.Spot(Star.RightAscension, Star.Declination, StarFloor)?;
            let Star = StarOf(Index, Star.Magnitude, X, Y);
            // A brighter star already holds the dot.
            Taken.insert((Star.X, Star.Y / 2, Star.Bit)).then_some(Star)
        })
        .take(Most)
        .collect();
    (Stars, Motes)
}
/// The share of a pixel inside a disc, from four by four samples.
fn Covered(X: i64, Y: i64, CentreX: f64, CentreY: f64, Radius: f64) -> f32 {
    let mut Inside = 0;
    for Sample in 0..16 {
        let (SampleX, SampleY) = (
            X as f64 + (f64::from(Sample % 4) + 0.5) / 4.0,
            Y as f64 + (f64::from(Sample / 4) + 0.5) / 4.0,
        );
        if (SampleX - CentreX).hypot(SampleY - CentreY) <= Radius {
            Inside += 1;
        }
    }
    Inside as f32 / 16.0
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
/// The seas of the Moon as it faces an observer in the north: centres and
/// radii as shares of its radius, and how much each darkens.
const Seas: [(f64, f64, f64, f32); 4] = [
    (-0.32, -0.30, 0.34, 0.20),
    (0.22, -0.28, 0.24, 0.18),
    (0.34, 0.06, 0.26, 0.16),
    (-0.18, 0.40, 0.22, 0.12),
];
/// Moons with a radius under this many pixels show no seas.
const SeasFrom: f64 = 4.0;
/// Draws the Moon: its dark side a shade against its own light, its lit part
/// gold with a pale limb and its seas, which glows. By day and in the
/// twilight the dark side is nearly the sky.
fn DrawMoon(Canvas: &mut Canvas, Moon: (f64, f64, f64), Phase: f64, North: bool, Day: f64) {
    let (MoonX, MoonY, Body) = Moon;
    let Shade = Linear(Mix(DeepColour, BlueColour, 0.3));
    let Depth = (0.8 * (1.0 - (1.0 - MoonShadeByDay) * Day)) as f32;
    let Glow = (1.0 - 0.7 * Day) as f32 * 0.25;
    let (Gold, Pale) = (Linear(GoldColour), Linear(PaleColour));
    let Flip = if North { -1.0 } else { 1.0 };
    for Y in (MoonY - Body - 1.0).floor() as i64..=(MoonY + Body + 1.0).ceil() as i64 {
        for X in (MoonX - Body - 1.0).floor() as i64..=(MoonX + Body + 1.0).ceil() as i64 {
            let Share = Covered(X, Y, MoonX, MoonY, Body);
            if Share == 0.0 {
                continue;
            }
            let (Across, Down) = (X as f64 + 0.5 - MoonX, Y as f64 + 0.5 - MoonY);
            let Distance = (Across * Across + Down * Down) / (Body * Body);
            if Sunlit(Across, Down, Body, Phase, North) {
                let mut Light = Blend(Gold, Pale, (0.2 + 0.6 * Distance.powi(2)) as f32);
                if Body >= SeasFrom {
                    for (SeaX, SeaY, Radius, Dark) in Seas {
                        let Away = (Across / Body - SeaX * Flip).hypot(Down / Body - SeaY * Flip);
                        if Away < Radius {
                            Light = Scaled(Light, 1.0 - Dark);
                        }
                    }
                }
                Canvas.Cover(X, Y, Light, Share);
                Canvas.Glow(X, Y, Scaled(Light, Glow * Share));
            } else {
                Canvas.Cover(X, Y, Shade, Depth * Share);
            }
        }
    }
}
fn DrawSun(Canvas: &mut Canvas, SunX: f64, SunY: f64) {
    let Pale = Linear(PaleColour);
    for Y in (SunY - SunRadius - 1.0).floor() as i64..=(SunY + SunRadius + 1.0).ceil() as i64 {
        for X in (SunX - SunRadius - 1.0).floor() as i64..=(SunX + SunRadius + 1.0).ceil() as i64 {
            let Share = Covered(X, Y, SunX, SunY, SunRadius);
            if Share > 0.0 {
                Canvas.Cover(X, Y, Pale, Share);
                Canvas.Glow(X, Y, Scaled(Pale, 0.5 * Share));
            }
        }
    }
}
/// The share of its light a star has at a moment. A star rests at its light
/// and twinkles for a moment at intervals of its own: it dims, more deeply
/// near the horizon where its light crosses more air, and a bright star at
/// times flashes brighter instead.
pub fn Twinkle(Star: &Star, Rows: usize, Moment: Moment) -> f32 {
    let ((Least, Most, Lasting), Levels) = if Star.Bright {
        (TwinkleBright, TwinkleLevels.1)
    } else {
        (TwinkleFaint, TwinkleLevels.0)
    };
    let (Place, Down) = (Star.X as i64, Star.Y as i64);
    let Interval = Least + (Most - Least) * Lattice(Place, Down, 1);
    let Turn = Moment / Interval + Lattice(Place, Down, 2);
    let Count = Turn.floor();
    // The twinkle is the end of each turn.
    let Within = 1.0 - (1.0 - (Turn - Count)) * Interval / Lasting;
    let Level = ((std::f64::consts::PI * Within.max(0.0)).sin() * Levels).round() / Levels;
    if Level <= 0.0 {
        return 1.0;
    }
    let Count = Count as i64;
    if Star.Bright && Lattice(Place, Down, Count.wrapping_mul(2).wrapping_add(3)) > 0.5 {
        return (1.0 + TwinkleFlash * Level) as f32;
    }
    let Low = (Star.Y + 1) as f64 / (Rows * 2) as f64;
    let Depth = TwinkleDepths.0 + (TwinkleDepths.1 - TwinkleDepths.0) * Low;
    let Reach = TwinkleLeast
        + (1.0 - TwinkleLeast) * Lattice(Place, Down, Count.wrapping_mul(2).wrapping_add(4));
    (1.0 - Depth * Reach * Level) as f32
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

/// The sky of a moment, drawn once and shown at each frame with its stars
/// twinkling and the motion of the night.
#[derive(Clone)]
pub struct Sky {
    /// The air, the Moon and the Sun, with their glow.
    Base: Canvas,
    pub Stars: Vec<Star>,
    /// The dots of the Milky Way: cells and Braille bits.
    Motes: Vec<(usize, usize, u8)>,
    /// The ground of the horizon line.
    Horizon: Vec<Colour>,
    /// 1 in the night, 0 with the Sun up; the motion of the night follows it.
    Night: f64,
    /// The share of their light the stars keep in the light of the day.
    Starlight: f32,
}
/// The light of a firefly's slow pulse at a moment, 0..=1.
fn Pulse(Index: i64, Moment: Moment) -> f64 {
    let Period = 3.0 + 3.0 * Lattice(Index, 3, 17);
    let Phase = (Moment / Period + Lattice(Index, 5, 19)).fract();
    let Rise = (std::f64::consts::TAU * Phase).sin().max(0.0);
    Rise * Rise
}
impl Sky {
    pub fn Columns(&self) -> usize {
        self.Base.Columns()
    }
    pub fn Rows(&self) -> usize {
        self.Base.Rows()
    }
    /// The canvas of the sky at a moment within the time it was drawn for:
    /// at night with a meteor.
    pub fn Frame(&self, Moment: Moment) -> Canvas {
        let mut Canvas = self.Base.clone();
        if self.Night > 0.0 {
            self.Meteor(&mut Canvas, Moment);
        }
        Canvas
    }
    /// Lays the fireflies as dots over the cells of air, each brightening
    /// and fading out of the air at its own pace.
    fn Fireflies(&self, Cells: &mut [Vec<Cell>], Moment: Moment) {
        let (Width, Height) = (self.Columns() as f64, (self.Rows() * 2) as f64);
        let Count = (Width * FirefliesPerColumn).round() as i64;
        for Index in 0..Count {
            let Home = Width * (Index as f64 + Lattice(Index, 1, 13)) / Count as f64;
            let Wander = Moment / (14.0 + 10.0 * Lattice(Index, 2, 13));
            let X = Home + 3.0 * (Wander + 6.0 * Lattice(Index, 4, 13)).sin();
            let Rise = 0.5 + 0.5 * (Wander * 1.3 + 6.0 * Lattice(Index, 6, 13)).sin();
            let Y = Height - 0.5 - FireflyHeight * Rise;
            let Share = (Pulse(Index, Moment) * self.Night) as f32;
            if Share <= 0.05 {
                continue;
            }
            let (Column, Row, Bit) = DotOf(X.rem_euclid(Width), Y);
            let Some(Ground) = Air(Cells, Column, Row) else {
                continue;
            };
            Cells[Row][Column] = Cell {
                Glyph: Braille(Bit),
                Fore: Mix(Ground, FireflyColour, Share),
                Ground,
            };
        }
    }
    fn Meteor(&self, Canvas: &mut Canvas, Moment: Moment) {
        // A meteor crosses at a moment of its turn drawn by lot.
        let Turn = (Moment / MeteorTurn).floor() as i64;
        let Start = Turn as f64 * MeteorTurn + (MeteorTurn - MeteorCrossing) * Lattice(Turn, 9, 23);
        let Since = Moment - Start;
        if !(0.0..MeteorCrossing).contains(&Since) || Lattice(Turn, 8, 23) < MeteorSkipped {
            return;
        }
        let (Width, Height) = (Canvas.Width() as f64, Canvas.Height() as f64);
        let FromX = Width * (0.15 + 0.7 * Lattice(Turn, 10, 23));
        let FromY = Height * 0.08 * (1.0 + 2.0 * Lattice(Turn, 11, 23));
        let Leftward = Lattice(Turn, 12, 23) < 0.5;
        let Length = Width.min(Height * 2.0) * 0.45;
        let (StepX, StepY) = (if Leftward { -0.88 } else { 0.88 }, 0.47);
        let Share = Since / MeteorCrossing;
        let Head = Length * Share;
        let Fade = (1.0 - Share).min(Share * 4.0).min(1.0) as f32;
        let Colour = Linear(MeteorColour);
        for Back in 0..MeteorTrail {
            let Along = Head - Back as f64 * 0.8;
            if Along < 0.0 {
                break;
            }
            let (X, Y) = (FromX + StepX * Along, FromY + StepY * Along);
            let Light = Fade * (1.0 - Back as f32 / MeteorTrail as f32).powi(2);
            let Light = Scaled(Colour, Light * self.Night as f32);
            if Back == 0 {
                Canvas.Shine(X.round() as i64, Y.round() as i64, Scaled(Light, 1.2));
            } else {
                Canvas.Add(X.round() as i64, Y.round() as i64, Light);
            }
        }
    }
    /// The horizon: a thin white line at the foot of the sky.
    pub fn Horizon(&self) -> Vec<Cell> {
        self.Horizon
            .iter()
            .map(|Ground| Cell {
                Glyph: '▁',
                Fore: White,
                Ground: *Ground,
            })
            .collect()
    }
    /// The cells of a frame: the rows of the sky with the stars over its air,
    /// then the horizon line.
    pub fn Cells(&self, Moment: Moment) -> Picture {
        let mut Cells = self.Frame(Moment).Cells();
        self.Dot(&mut Cells, Moment);
        if self.Night > 0.0 {
            self.Fireflies(&mut Cells, Moment);
        }
        Cells.push(self.Horizon());
        Cells
    }
    /// Lays the stars and the Milky Way as dots on the cells of air. A cell
    /// takes the colour of its brightest star, or of the Milky Way where it
    /// has none; a star at the dim of a twinkle turns toward the air, a
    /// bright star's flash toward white. A cell whose two pixels differ, at
    /// the Moon or the Sun, keeps its pixels.
    fn Dot(&self, Cells: &mut [Vec<Cell>], Moment: Moment) {
        let Rows = self.Rows();
        let mut Dots: std::collections::HashMap<(usize, usize), (u8, Colour, Option<f32>)> =
            std::collections::HashMap::new();
        for &(Column, Row, Bit) in &self.Motes {
            Dots.entry((Column, Row)).or_insert((0, MoteColour, None)).0 |= Bit;
        }
        // The stars come brightest first: the first in a cell gives its colour.
        for Star in &self.Stars {
            let Dot = Dots
                .entry((Star.X, Star.Y / 2))
                .or_insert((0, Star.Colour, None));
            Dot.0 |= Star.Bit;
            if Dot.2.is_none() {
                (Dot.1, Dot.2) = (
                    Star.Colour,
                    Some(Twinkle(Star, Rows, Moment) * self.Starlight),
                );
            }
        }
        for ((Column, Row), (Bits, Colour, Share)) in Dots {
            let Some(Ground) = Air(Cells, Column, Row) else {
                continue;
            };
            // A Milky Way dot keeps its colour.
            let Fore = match Share {
                Some(Share) if Share > 1.0 => Mix(
                    Colour,
                    White,
                    ((Share - 1.0) / TwinkleFlash as f32).min(1.0),
                ),
                Some(Share) => Mix(Ground, Colour, Share),
                None => Colour,
            };
            Cells[Row][Column] = Cell {
                Glyph: Braille(Bits),
                Fore,
                Ground,
            };
        }
    }
}

/// The colour of a cell's air for dots: the mean of its two pixels, when
/// they differ by no more than `DotGroundApart`.
fn Air(Cells: &[Vec<Cell>], Column: usize, Row: usize) -> Option<Colour> {
    let (Upper, Lower) = Cells.get(Row)?.get(Column)?.Pixels()?;
    let Apart: u16 = (0..3)
        .map(|Channel| u16::from(Upper[Channel].abs_diff(Lower[Channel])))
        .sum();
    (Apart <= DotGroundApart).then(|| Mix(Upper, Lower, 0.5))
}

/// The sky clock of `rows` rows of sky and one horizon line. With `fine`
/// light the lit air stirs; without, the picture changes only as the sky
/// moves.
pub fn Sky(Columns: usize, Rows: usize, Moment: Moment, Location: &Location, Fine: bool) -> Sky {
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
    let (Stars, Motes) = Points(&View, 1.0 - Day);
    let Tall = Rows * 2;
    let Body = (Rows as f64 * MoonByRows).clamp(MoonLeast, MoonMost);
    // A whole disc stays in the picture: over the horizon and within its
    // edges, the Moon's and the Sun's alike.
    let Within = |X: f64, Y: f64, Radius: f64| {
        let Margin = Radius + 0.5;
        let Columns = Columns as f64;
        (
            X.clamp(
                Margin.min(Columns / 2.0),
                (Columns - Margin).max(Columns / 2.0),
            ),
            Y.clamp(Margin, (Tall as f64 - Margin).max(Margin)),
        )
    };
    let MoonPlace = View.Point(&Moon).map(|(X, Y, _)| {
        let (X, Y) = Within(X, Y, Body);
        (X, Y, Body)
    });
    let SunPlace = View.Point(&Sun).map(|(X, Y, _)| Within(X, Y, SunRadius));
    let Lights = Lights {
        Tall,
        Up: View.Up,
        Across: View.Across,
        Moon: MoonPlace.map(|(X, Y, Body)| (X, Y, Body, (1.0 - Phase.to_radians().cos()) / 2.0)),
        Sun: SunPlace,
        SunAcross: View.Offset(SunAzimuth) * View.Across,
        Day,
        Dusk,
        Twilight,
        Second: Fine.then_some(Moment.floor() as i64),
    };
    let mut Canvas = Canvas::New(Columns, Rows, |X, Y| Lights.At(X, Y));
    let (mut Stars, mut Motes) = (Stars, Motes);
    // No star and no point of the Milky Way shows through the Moon or the Sun.
    let Discs = [
        MoonPlace,
        SunPlace.map(|(SunX, SunY)| (SunX, SunY, SunRadius)),
    ];
    for (CentreX, CentreY, Radius) in Discs.into_iter().flatten() {
        let Clear = |X: f64, Y: f64| (X - CentreX).hypot(Y - CentreY) > Radius + 0.8;
        Stars.retain(|Star| Clear(Star.X as f64 + 0.5, Star.Y as f64 + 0.5));
        Motes.retain(|&(Column, Row, _)| Clear(Column as f64 + 0.5, (Row * 2) as f64 + 1.0));
    }
    if let Some(Moon) = MoonPlace {
        DrawMoon(&mut Canvas, Moon, Phase, View.North, Fading);
    }
    if let Some((SunX, SunY)) = SunPlace {
        DrawSun(&mut Canvas, SunX, SunY);
    }
    let Horizon = (0..Columns)
        .map(|Column| crate::Canvas::Shown(Lights.At(Column, Tall - 1)))
        .collect();
    Sky {
        Base: Canvas,
        Stars,
        Motes,
        Horizon,
        Night: Eased(-SunAltitude, 6.0, 10.0),
        Starlight: (1.0 - StarsFadeByDay * Day) as f32,
    }
}
/// The cells of the sky clock at a moment.
pub fn Picture(
    Columns: usize,
    Rows: usize,
    Moment: Moment,
    Location: &Location,
    Fine: bool,
) -> Picture {
    Sky(Columns, Rows, Moment, Location, Fine).Cells(Moment)
}

#[cfg(test)]
#[path = "SceneTests.rs"]
mod Tests;
