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
    Location, Catalogue,
    Ephemeris::{self, Moment, Place},
};
use crate::Canvas::{Canvas, Cell, Colour, Light, linear, mix, shown};

/// The sky far from any light, and near the horizon.
const DEEP: Colour = [11, 14, 50];
const BLUE: Colour = [22, 30, 90];
/// The sky under the Sun.
const DAY: Colour = [74, 112, 196];
const GOLD: Colour = [238, 198, 96];
/// The points of the Milky Way, and a star while it twinkles.
const DUST: Colour = [202, 164, 80];
/// The lit limb of the Moon and the brightest stars.
const PALE: Colour = [255, 240, 204];
const WHITE: Colour = [232, 232, 238];
/// Light scattered by the air.
const SILVER_LIGHT: Light = [0.10, 0.145, 0.44];
/// The silver white the air around the Sun turns toward, in linear values.
const SUN_GLOW: Light = [0.81, 0.81, 0.86];
/// How far the air at the Sun's edge turns toward it, and the pixels over which that falls to a third.
const SUN_GLOW_SHARE: f64 = 0.75;
const SUN_GLOW_REACH: f64 = 4.0;
/// The colours of the twilight at the horizon under the Sun, in the evening
/// and in the morning, and the pale light each has become further from there.
const AMBER: Colour = [184, 126, 82];
const AMBER_PALE: Colour = [129, 113, 107];
const ROSE: Colour = [186, 126, 132];
const ROSE_PALE: Colour = [128, 122, 134];
/// The most the air turns toward the twilight.
const TWILIGHT_SHARE: f64 = 0.88;
/// Altitudes of the Sun in degrees: the twilight begins, is full from and to,
/// and has ended.
const TWILIGHT_SPAN: [f64; 4] = [-14.0, -4.0, 2.0, 12.0];
/// Degrees of altitude over which the twilight falls to a third: at its
/// faintest, and more when it is full.
const TWILIGHT_HEIGHT: (f64, f64) = (4.5, 8.5);
/// The power of the altitude in that fall: over 1, the colour holds near the
/// horizon and leaves the high sky as it is.
const TWILIGHT_FALL: f64 = 1.5;
/// The share of the twilight far from the Sun's side, and the degrees of azimuth over which it falls to that.
const TWILIGHT_AROUND: f64 = 0.16;
const TWILIGHT_BESIDE: f64 = 54.0;
/// The share of its light the twilight has when it begins; it has all of it with the Sun on the horizon.
const TWILIGHT_DIM: f64 = 0.25;
/// The share of the Moon's glow and of the shade of its dark side that daylight leaves.
const MOON_GLOW_BY_DAY: f64 = 0.3;
const MOON_SHADE_BY_DAY: f64 = 0.12;

/// Degrees of azimuth across the picture, and of altitude it is given room for.
const ACROSS: f64 = 240.0;
const ALTITUDE_MOST: f64 = 80.0;
/// A star lower than this is not drawn; a point of the Milky Way needs more.
const STAR_FLOOR: f64 = 0.8;
const MOTE_FLOOR: f64 = 2.0;
/// Stars drawn per cell of the picture at night.
const STARS_PER_CELL: f64 = 0.15;
/// The share of the stars that stays with the Sun up.
const STARS_BY_DAY: f64 = 0.12;
/// Points of the Milky Way per dot where it is densest, and the density of
/// the embedded table there in points per square degree.
const MOTES_PER_DOT: f64 = 0.85;
const TABLE_PEAK: f64 = 1.3;
/// Magnitudes under which a star is a four-pointed star, and a round point.
const BRIGHTEST: f64 = 0.9;
const BRIGHT: f64 = 2.2;
/// The Moon's radius in cell widths, as a share of the rows and at least.
const MOON_BY_ROWS: f64 = 0.3;
const MOON_LEAST: f64 = 2.4;
const SUN_RADIUS: f64 = 1.9;
/// The share by which a slow noise changes lit air, and its periods in cell
/// widths, half cell heights and seconds.
const NOISE_SHARE: f64 = 0.07;
const NOISE_PERIODS: (f64, f64, f64) = (9.0, 5.0, 6.0);

/// The seconds between two twinkles of a faint star and of a bright one, at
/// the least and at the most, and the seconds one twinkle lasts.
const TWINKLE_FAINT: (f64, f64, f64) = (8.0, 20.0, 0.6);
const TWINKLE_BRIGHT: (f64, f64, f64) = (2.5, 6.0, 0.8);
/// The levels a twinkle of a faint star and of a bright one passes through
/// between rest and its height.
const TWINKLE_LEVELS: (f64, f64) = (2.0, 4.0);
/// The share of its light a star loses at the height of a twinkle, high in the
/// sky and at the horizon, where its light crosses more air.
const TWINKLE_DEPTHS: (f64, f64) = (0.45, 0.8);
/// The least share of that loss a twinkle reaches; twinkles differ.
const TWINKLE_LEAST: f64 = 0.6;
/// How far a bright star goes toward a paler colour when it flashes.
const TWINKLE_FLASH: f64 = 0.7;

/// The picture: the rows of the sky, then the horizon line.
pub type Picture = Vec<Vec<Cell>>;

/// How the sphere is laid on the picture.
struct View {
    siderealTime: f64,
    latitude: f64,
    /// The azimuth at the left edge.
    left: f64,
    /// Whether the observer faces north.
    north: bool,
    columns: usize,
    rows: usize,
    /// Dots per degree of azimuth and of altitude.
    across: f64,
    up: f64,
}
impl View {
    fn new(columns: usize, rows: usize, moment: Moment, location: &Location) -> Self {
        let north = location.latitude < 0.0;
        let across = (columns * 2) as f64 / ACROSS;
        Self {
            siderealTime: Ephemeris::siderealTime(moment, location.longitude),
            latitude: location.latitude.to_radians(),
            left: if north { 240.0 } else { 60.0 },
            north,
            columns,
            rows,
            across,
            up: across.min((rows * 4) as f64 / ALTITUDE_MOST),
        }
    }
    /// Altitude and azimuth (from north through east) of an equatorial place, in degrees.
    fn horizontal(&self, rightAscension: f64, declination: f64) -> (f64, f64) {
        let (declination, hour) = (
            declination.to_radians(),
            (self.siderealTime - rightAscension).to_radians(),
        );
        let latitude = self.latitude;
        let altitude = (latitude.sin() * declination.sin()
            + latitude.cos() * declination.cos() * hour.cos())
        .asin();
        let azimuth = (-declination.cos() * hour.sin()).atan2(
            declination.sin() * latitude.cos() - declination.cos() * latitude.sin() * hour.cos(),
        );
        (
            altitude.to_degrees(),
            azimuth.to_degrees().rem_euclid(360.0),
        )
    }
    /// Degrees of azimuth from the left edge, within -60..300.
    fn offset(&self, azimuth: f64) -> f64 {
        let offset = (azimuth - self.left).rem_euclid(360.0);
        if offset < 300.0 {
            offset
        } else {
            offset - 360.0
        }
    }
    /// The dot of an equatorial place that is over `floor` degrees and in view.
    fn dot(&self, rightAscension: f64, declination: f64, floor: f64) -> Option<(usize, usize)> {
        let (altitude, azimuth) = self.horizontal(rightAscension, declination);
        let offset = self.offset(azimuth);
        if altitude < floor || !(0.0..ACROSS).contains(&offset) {
            return None;
        }
        let (x, y) = (
            (offset * self.across) as usize,
            (altitude * self.up) as usize,
        );
        (x < self.columns * 2 && y < self.rows * 4).then(|| (x, self.rows * 4 - 1 - y))
    }
    /// A place in view as cell widths from the left and half cell heights from the top.
    fn point(&self, place: &Place) -> Option<(f64, f64, f64)> {
        let (altitude, azimuth) = self.horizontal(place.rightAscension, place.declination);
        let offset = self.offset(azimuth);
        (altitude > 0.0 && (0.0..ACROSS).contains(&offset)).then(|| {
            (
                offset * self.across / 2.0,
                ((self.rows * 4) as f64 - altitude * self.up) / 2.0,
                altitude,
            )
        })
    }
}

fn lattice(x: i64, y: i64, time: i64) -> f64 {
    let mixed = (x.wrapping_mul(374_761_393)
        + y.wrapping_mul(668_265_263)
        + time.wrapping_mul(2_147_483_647)) as u64
        & 0xFFFF_FFFF;
    let mixed = ((mixed ^ (mixed >> 13)).wrapping_mul(1_274_126_177)) & 0xFFFF_FFFF;
    ((mixed ^ (mixed >> 16)) & 0xFFFF) as f64 / 65_535.0
}
/// Slow value noise in -1..=1: coarse in space, smooth in time.
fn noise(x: usize, y: usize, second: i64) -> f64 {
    let (gridX, gridY, gridTime) = (
        x as f64 / NOISE_PERIODS.0,
        y as f64 / NOISE_PERIODS.1,
        second as f64 / NOISE_PERIODS.2,
    );
    let (cellX, cellY, cellTime) = (gridX.floor(), gridY.floor(), gridTime.floor());
    let smooth = |share: f64| share * share * (3.0 - 2.0 * share);
    let (shareX, shareY, shareTime) = (
        smooth(gridX - cellX),
        smooth(gridY - cellY),
        gridTime - cellTime,
    );
    let (cellX, cellY, cellTime) = (cellX as i64, cellY as i64, cellTime as i64);
    let plane = |time: i64| {
        let upper =
            lattice(cellX, cellY, time) * (1.0 - shareX) + lattice(cellX + 1, cellY, time) * shareX;
        let lower = lattice(cellX, cellY + 1, time) * (1.0 - shareX)
            + lattice(cellX + 1, cellY + 1, time) * shareX;
        upper * (1.0 - shareY) + lower * shareY
    };
    (plane(cellTime) * (1.0 - shareTime) + plane(cellTime + 1) * shareTime) * 2.0 - 1.0
}

/// 0 under `from`, 1 over `to`, rising smoothly between them.
fn eased(value: f64, from: f64, to: f64) -> f64 {
    let share = ((value - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}
/// The twilight of a moment: how far the Sun's altitude lets the air turn,
/// the share of its light, the colour at the horizon under the Sun and the
/// pale one further off.
struct Twilight {
    share: f64,
    strength: f32,
    full: Light,
    pale: Light,
}
impl Twilight {
    /// The twilight for a Sun at this altitude and azimuth; none in the night and in the day.
    fn of(altitude: f64, azimuth: f64) -> Option<Self> {
        let [begins, full, still, ended] = TWILIGHT_SPAN;
        let share = eased(altitude, begins, full) * (1.0 - eased(altitude, still, ended));
        // West of the meridian it is evening.
        let (full, pale) = if azimuth.rem_euclid(360.0) > 180.0 {
            (AMBER, AMBER_PALE)
        } else {
            (ROSE, ROSE_PALE)
        };
        let strength = TWILIGHT_DIM + (1.0 - TWILIGHT_DIM) * eased(altitude, begins + 4.0, 0.0);
        (share > 0.0).then_some(Self {
            share,
            strength: strength as f32,
            full: linear(full),
            pale: linear(pale),
        })
    }
    /// The light the air turns toward and how far, at an altitude and at
    /// degrees of azimuth from the Sun. Air that turns little turns toward
    /// the pale light, so blue becomes a paler blue before it takes the colour.
    fn turn(&self, altitude: f64, beside: f64) -> (Light, f32) {
        let height = TWILIGHT_HEIGHT.0 + TWILIGHT_HEIGHT.1 * self.share;
        let around =
            TWILIGHT_AROUND + (1.0 - TWILIGHT_AROUND) * (-(beside / TWILIGHT_BESIDE).powi(2)).exp();
        let weight = self.share * (-(altitude / height).powf(TWILIGHT_FALL)).exp() * around;
        let deep = eased(weight, 0.0, 1.0) as f32;
        let toward = [0, 1, 2].map(|channel| {
            (self.pale[channel] + (self.full[channel] - self.pale[channel]) * deep) * self.strength
        });
        (toward, (TWILIGHT_SHARE * weight) as f32)
    }
}
/// The lights of the sky at the moment, and the light they give a point.
struct Lights {
    /// Points of the Milky Way per half-cell pixel, blurred.
    haze: Vec<f64>,
    columns: usize,
    tall: usize,
    up: f64,
    across: f64,
    /// The Moon in view: its centre, radius and lit share.
    moon: Option<(f64, f64, f64, f64)>,
    /// The Sun in view, and its place across even when it is not.
    sun: Option<(f64, f64)>,
    sunAcross: f64,
    /// 0 in the night, 1 with the Sun well up; and how strongly a low Sun shows.
    day: f64,
    dusk: f64,
    twilight: Option<Twilight>,
    /// The second of the slow noise; none where the light must stand still.
    second: Option<i64>,
}
impl Lights {
    /// The colour of the air at a half-cell pixel.
    fn at(&self, x: usize, y: usize) -> Colour {
        let (centreX, centreY) = (x as f64 + 0.5, y as f64 + 0.5);
        let altitude = ((self.tall as f64 - centreY) * 2.0 / self.up).max(0.0);
        // The air is thicker near the horizon.
        let mut silver = 0.05 * (-altitude / 10.0).exp();
        let haze = self.haze[y.min(self.tall - 1) * self.columns + x];
        silver += 0.26 * (1.0 - self.day) * (haze / 2.6).min(1.0).powf(1.3);
        if let Some((moonX, moonY, body, lit)) = self.moon {
            let away = ((centreX - moonX).hypot(centreY - moonY) - body).max(0.0) / body;
            let glow = 0.55 * (-away / 0.55).exp()
                + 0.20 * (-away / 2.4).exp()
                + 0.07 * (-away / 9.0).exp();
            let daylight = 1.0 - (1.0 - MOON_GLOW_BY_DAY) * self.day;
            silver += (0.25 + 0.75 * lit) * glow * daylight;
        }
        if self.dusk > 0.0 {
            let reach = (30.0 + 40.0 * self.dusk) * self.across / 2.0;
            let beside = (-((centreX - self.sunAcross) / reach).powi(2)).exp();
            silver += 0.42 * self.dusk * beside * (-altitude / (4.0 + 12.0 * self.dusk)).exp();
        }
        // The air around the Sun turns toward silver white; it takes no colour of its own.
        let glare = self.sun.map_or(0.0, |(sunX, sunY)| {
            let away = (centreX - sunX).hypot(centreY - sunY);
            SUN_GLOW_SHARE * (-away / SUN_GLOW_REACH).exp()
        }) as f32;
        if let Some(second) = self.second {
            // Only lit air stirs.
            silver *= 1.0 + NOISE_SHARE * noise(x, y, second);
        }
        let night = mix(DEEP, BLUE, (-altitude / 34.0).exp() as f32);
        let twilight = self.twilight.as_ref().map_or(0.0, |light| light.share);
        let calmNight = mix(night, [21, 30, 50], twilight as f32);
        silver *= 1.0 - twilight * 0.72;
        let base = linear(mix(
            calmNight,
            DAY,
            (self.day * (0.9 - 0.68 * twilight)) as f32,
        ));
        let beside = (centreX - self.sunAcross) / (self.across / 2.0);
        let turn = self
            .twilight
            .as_ref()
            .map(|twilight| twilight.turn(altitude, beside));
        shown([0, 1, 2].map(|channel| {
            let mut air = base[channel] + silver as f32 * SILVER_LIGHT[channel];
            if let Some((toward, share)) = turn {
                air += share * (toward[channel] - air);
            }
            air + glare * (SUN_GLOW[channel] - air)
        }))
    }
}
/// A box blur of the Milky Way points, twice, over five pixels across and three up.
fn blurred(haze: Vec<f64>, columns: usize, tall: usize) -> Vec<f64> {
    let once = |haze: &[f64]| -> Vec<f64> {
        (0..tall * columns)
            .map(|index| {
                let (x, y) = (index % columns, index / columns);
                let mut sum = 0.0;
                for nearY in y.saturating_sub(1)..(y + 2).min(tall) {
                    for nearX in x.saturating_sub(2)..(x + 3).min(columns) {
                        sum += haze[nearY * columns + nearX];
                    }
                }
                sum / 15.0
            })
            .collect()
    };
    once(&once(&haze))
}
/// What stands at a cell: dots of one colour, or a character.
enum Drawn {
    Dot(usize, usize, Colour),
    Mark(usize, usize, char, Colour),
}
/// The stars and Milky Way points of the picture, and the Milky Way counted per half-cell pixel.
fn points(view: &View, night: f64) -> (Vec<Drawn>, Vec<f64>) {
    let (columns, tall) = (view.columns, view.rows * 2);
    let mut drawn = Vec::new();
    let mut haze = vec![0.0; columns * tall];
    let keep = (MOTES_PER_DOT * view.across * view.up / TABLE_PEAK).min(1.0);
    for mote in Catalogue::milkyWay() {
        if let Some((x, y)) = view.dot(mote.rightAscension, mote.declination, MOTE_FLOOR) {
            haze[y / 2 * columns + x / 2] += 1.0 / keep.max(0.2);
            if mote.weight < keep * night {
                drawn.push(Drawn::Dot(x, y, DUST));
            }
        }
    }
    let most = ((columns * view.rows) as f64
        * STARS_PER_CELL
        * (STARS_BY_DAY + (1.0 - STARS_BY_DAY) * night)) as usize;
    let visible = Catalogue::stars().iter().filter_map(|star| {
        Some((
            star,
            view.dot(star.rightAscension, star.declination, STAR_FLOOR)?,
        ))
    });
    for (star, (x, y)) in visible.take(most) {
        if star.magnitude < BRIGHTEST {
            drawn.push(Drawn::Mark(x / 2, y / 4, '✦', PALE));
        } else if star.magnitude < BRIGHT {
            drawn.push(Drawn::Mark(x / 2, y / 4, '•', GOLD));
        } else {
            drawn.push(Drawn::Dot(x, y, GOLD));
        }
    }
    (drawn, haze)
}
/// The cells a disc may touch along one axis, where a cell is `scale` units.
fn reach(centre: f64, radius: f64, scale: f64) -> std::ops::Range<usize> {
    ((centre - radius) / scale - 1.0).max(0.0) as usize
        ..((centre + radius) / scale + 2.0).max(0.0) as usize
}
/// Whether a point of the Moon's disc is lit: `across` and `down` from its
/// centre, `body` its radius, `phase` the Moon's elongation in degrees. The
/// lit side is toward the Sun, which is west of a waxing Moon: on the right
/// for an observer facing south, on the left for one facing north.
fn sunlit(across: f64, down: f64, body: f64, phase: f64, north: bool) -> bool {
    let toward = if (phase < 180.0) != north { 1.0 } else { -1.0 };
    let terminator = (body * body - down * down).max(0.0).sqrt() * phase.to_radians().cos();
    toward * across > terminator
}
/// Draws the Moon: its dark side a shade against its own light, its lit part
/// gold with a pale limb. By day and in the twilight the dark side is nearly the sky.
fn drawMoon(canvas: &mut Canvas, moon: (f64, f64, f64), phase: f64, north: bool, day: f64) {
    let (moonX, moonY, body) = moon;
    // No star shows through the Moon.
    for row in 0..canvas.rows() {
        for column in 0..canvas.columns() {
            if (column as f64 + 0.5 - moonX).hypot((row * 2) as f64 + 1.0 - moonY) <= body + 0.3 {
                canvas.clear(column, row);
            }
        }
    }
    let shade = mix(DEEP, BLUE, 0.3);
    let depth = (0.8 * (1.0 - (1.0 - MOON_SHADE_BY_DAY) * day)) as f32;
    canvas.patch(
        reach(moonX, body, 1.0),
        reach(moonY, body, 2.0),
        |x, y, under| {
            let (across, down) = (f64::from(x) - moonX, f64::from(y) - moonY);
            let distance = across * across + down * down;
            if distance > body * body {
                under
            } else if sunlit(across, down, body, phase, north) {
                mix(
                    GOLD,
                    PALE,
                    (0.2 + 0.6 * (distance / (body * body)).powi(2)) as f32,
                )
            } else {
                mix(under, shade, depth)
            }
        },
    );
}
fn drawSun(canvas: &mut Canvas, sunX: f64, sunY: f64) {
    canvas.patch(
        reach(sunX, SUN_RADIUS, 1.0),
        reach(sunY, SUN_RADIUS, 2.0),
        |x, y, under| {
            let distance = (f64::from(x) - sunX).hypot(f64::from(y) - sunY);
            if distance < SUN_RADIUS {
                mix(under, PALE, (2.4 - distance) as f32)
            } else {
                under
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
pub fn twinkle(
    cell: &Cell,
    column: usize,
    row: usize,
    rows: usize,
    moment: Moment,
    fine: bool,
) -> Colour {
    let bright = matches!(cell.glyph, '✦' | '•');
    let star = bright || (matches!(cell.glyph, '\u{2801}'..='\u{28FF}') && cell.fore == GOLD);
    if !star {
        return cell.fore;
    }
    let ((least, most, lasting), levels) = if bright {
        (TWINKLE_BRIGHT, TWINKLE_LEVELS.1)
    } else {
        (TWINKLE_FAINT, TWINKLE_LEVELS.0)
    };
    let (place, down) = (column as i64, row as i64);
    let interval = least + (most - least) * lattice(place, down, 1);
    let turn = moment / interval + lattice(place, down, 2);
    let count = turn.floor();
    // The twinkle is the end of each turn.
    let within = 1.0 - (1.0 - (turn - count)) * interval / lasting;
    let level = ((std::f64::consts::PI * within.max(0.0)).sin() * levels).round() / levels;
    if level <= 0.0 {
        return cell.fore;
    }
    let count = count as i64;
    let flash = bright && lattice(place, down, count.wrapping_mul(2).wrapping_add(3)) > 0.5;
    let paler = if cell.fore == PALE { WHITE } else { PALE };
    if !fine {
        return match (level > 0.5, flash) {
            (false, _) => cell.fore,
            (true, true) => paler,
            (true, false) if cell.fore == PALE => GOLD,
            (true, false) => DUST,
        };
    }
    if flash {
        return mix(cell.fore, paler, (TWINKLE_FLASH * level) as f32);
    }
    let low = (row + 1) as f64 / rows as f64;
    let depth = TWINKLE_DEPTHS.0 + (TWINKLE_DEPTHS.1 - TWINKLE_DEPTHS.0) * low;
    let reach = TWINKLE_LEAST
        + (1.0 - TWINKLE_LEAST) * lattice(place, down, count.wrapping_mul(2).wrapping_add(4));
    mix(cell.fore, cell.ground, (depth * reach * level) as f32)
}
/// Degrees of the Sun over the horizon of a place at a moment.
pub fn sunAltitude(moment: Moment, location: &Location) -> f64 {
    let sun = Ephemeris::sun(moment);
    let view = View::new(1, 1, moment, location);
    view.horizontal(sun.rightAscension, sun.declination).0
}
/// When the indexed sky uses neutral night and twilight colours.
pub fn lowSun(altitude: f64) -> bool {
    altitude < TWILIGHT_SPAN[3]
}

/// The restrained indexed colours of the lower sky. A warm glow takes copper
/// or dusty rose, leaving neutral steps for the far side and for high air.
pub fn lowSkyEntry(colour: Colour) -> u8 {
    let [red, green, blue] = colour.map(u16::from);
    let light = (red + 2 * green + blue) / 4;
    if red <= green + 12 || red <= blue + 12 {
        return (234 + light.saturating_sub(17) / 14).min(238) as u8;
    }
    if blue + 22 < green {
        match light {
            121.. => 137,
            83.. => 94,
            _ => 238,
        }
    } else {
        match light {
            115.. => 138,
            80.. => 95,
            _ => 238,
        }
    }
}

/// The sky clock of `rows` rows of sky and one horizon line. With `fine`
/// light the lit air stirs; without, the picture changes only as the sky
/// moves.
pub fn picture(
    columns: usize,
    rows: usize,
    moment: Moment,
    location: &Location,
    fine: bool,
) -> Picture {
    let view = View::new(columns, rows, moment, location);
    let (sun, moon) = (Ephemeris::sun(moment), Ephemeris::moon(moment));
    let phase = Ephemeris::elongation(&sun, &moon);
    let (sunAltitude, sunAzimuth) = view.horizontal(sun.rightAscension, sun.declination);
    let day = ((sunAltitude + 6.0) / 12.0).clamp(0.0, 1.0);
    let dusk = ((sunAltitude + 18.0) / 18.0).clamp(0.0, 1.0)
        * (1.0 - 0.55 * (sunAltitude / 15.0).clamp(0.0, 1.0));
    let twilight = Twilight::of(sunAltitude, sunAzimuth);
    // The dark side of the Moon fades into a twilit sky as into the day's.
    let fading = twilight
        .as_ref()
        .map_or(day, |twilight| day.max(twilight.share));
    let (drawn, haze) = points(&view, 1.0 - day);
    let tall = rows * 2;
    let body = (rows as f64 * MOON_BY_ROWS).max(MOON_LEAST);
    // The whole disc stays over the horizon.
    let moonPlace = view
        .point(&moon)
        .map(|(x, y, _)| (x, y.min(tall as f64 - body - 0.5), body));
    let sunPlace = view.point(&sun).map(|(x, y, _)| (x, y));
    let lights = Lights {
        haze: blurred(haze, columns, tall),
        columns,
        tall,
        up: view.up,
        across: view.across,
        moon: moonPlace.map(|(x, y, body)| (x, y, body, (1.0 - phase.to_radians().cos()) / 2.0)),
        sun: sunPlace,
        sunAcross: view.offset(sunAzimuth) * view.across / 2.0,
        day,
        dusk,
        twilight,
        second: fine.then_some(moment.floor() as i64),
    };
    let mut canvas = Canvas::new(columns, rows, |x, y| lights.at(x, y));
    for item in drawn {
        match item {
            Drawn::Dot(x, y, colour) => canvas.dot(x, y, colour),
            // A brighter star already stands at a cell that is marked.
            Drawn::Mark(column, row, _, _) if canvas.marked(column, row) => {}
            Drawn::Mark(column, row, glyph, colour) => canvas.mark(column, row, glyph, colour),
        }
    }
    if let Some(moon) = moonPlace {
        drawMoon(&mut canvas, moon, phase, view.north, fading);
    }
    if let Some((sunX, sunY)) = sunPlace {
        drawSun(&mut canvas, sunX, sunY);
    }
    let mut cells = canvas.cells();
    // The horizon: a thin white line at the foot of the sky.
    cells.push(
        (0..columns)
            .map(|column| Cell {
                glyph: '▁',
                fore: WHITE,
                ground: lights.at(column, tall - 1),
            })
            .collect(),
    );
    cells
}

#[cfg(test)]
#[path = "SceneTests.rs"]
mod Tests;
