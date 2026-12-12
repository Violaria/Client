//! The sky clock: the sky over the horizon of a place at a moment.
//!
//! Four periods that do not agree are shown by what moves in them: the mean
//! solar day by the Sun and its light, the sidereal day by the stars, the lunar day
//! by the place of the Moon, the synodic month by its phase. `ephemeris`
//! computes where things are, `catalogue` holds the fixed stars and the Milky
//! Way, `scene` draws them on a `canvas`.
pub mod Catalogue;
mod Drawings;
pub mod Ephemeris;
pub mod Scene;
pub mod StageRendering;

pub use ArmillaryClientCore::ClientSettings::{LatitudeLimit, Location, LongitudeLimit};
/// The location of a client that saved none: Geneva, the place of the sky
/// chart of the watch this picture follows.
pub const Geneva: Location = Location {
    Latitude: 46.2,
    Longitude: 6.15,
};
