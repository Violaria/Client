//! The sky clock: the sky over the horizon of a place at a moment.
//!
//! Four periods that do not agree are shown by what moves in them: the mean
//! solar day by the Sun and its light, the sidereal day by the stars, the lunar day
//! by the place of the Moon, the synodic month by its phase. `ephemeris`
//! computes where things are, `catalogue` holds the fixed stars and the Milky
//! Way, `scene` draws them on a `canvas`.
pub mod catalogue;
mod drawings;
pub mod ephemeris;
pub mod scene;
pub mod stage;

/// A place on Earth in degrees, north and east positive.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
}
impl Location {
    /// Whether both angles are within their limits.
    pub fn onEarth(&self) -> bool {
        self.latitude.abs() <= LATITUDE_LIMIT && self.longitude.abs() <= LONGITUDE_LIMIT
    }
}
/// The location of a client that saved none: Geneva, the place of the sky
/// chart of the watch this picture follows.
pub const GENEVA: Location = Location {
    latitude: 46.2,
    longitude: 6.15,
};
pub const LATITUDE_LIMIT: f64 = 90.0;
pub const LONGITUDE_LIMIT: f64 = 180.0;
