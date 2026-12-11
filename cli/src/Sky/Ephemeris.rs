//! Where the sky is at a moment: sidereal time and low-precision places of
//! the Sun and the Moon. The Sun is within a few hundredths of a degree and
//! the Moon within a third of a degree, which is finer than a dot of the
//! picture.

/// Seconds since the Unix epoch.
pub type Moment = f64;
/// 2000-01-01T12:00:00Z, the epoch of the formulas.
const J2000: Moment = 946_728_000.0;
const DaySeconds: f64 = 86_400.0;

/// A body's ecliptic longitude and its equatorial place, in degrees.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub Longitude: f64,
    pub RightAscension: f64,
    pub Declination: f64,
}
fn Days(Moment: Moment) -> f64 {
    (Moment - J2000) / DaySeconds
}
fn Sine(Degrees: f64) -> f64 {
    Degrees.to_radians().sin()
}
/// Local sidereal time in degrees at an east longitude.
pub fn SiderealTime(Moment: Moment, Longitude: f64) -> f64 {
    (280.460_618_37 + 360.985_647_366_29 * Days(Moment) + Longitude).rem_euclid(360.0)
}
fn Equatorial(Longitude: f64, Latitude: f64, Days: f64) -> Place {
    let Obliquity = (23.439 - 0.000_000_4 * Days).to_radians();
    let (Lambda, Beta) = (Longitude.to_radians(), Latitude.to_radians());
    let RightAscension =
        (Lambda.sin() * Obliquity.cos() - Beta.tan() * Obliquity.sin()).atan2(Lambda.cos());
    let Declination =
        (Beta.sin() * Obliquity.cos() + Beta.cos() * Obliquity.sin() * Lambda.sin()).asin();
    Place {
        Longitude,
        RightAscension: RightAscension.to_degrees().rem_euclid(360.0),
        Declination: Declination.to_degrees(),
    }
}
pub fn Sun(Moment: Moment) -> Place {
    let Days = Days(Moment);
    let Anomaly = (357.528 + 0.985_600_3 * Days).rem_euclid(360.0);
    let Longitude =
        280.460 + 0.985_647_4 * Days + 1.915 * Sine(Anomaly) + 0.020 * Sine(2.0 * Anomaly);
    Equatorial(Longitude.rem_euclid(360.0), 0.0, Days)
}
pub fn Moon(Moment: Moment) -> Place {
    let Days = Days(Moment);
    let Centuries = Days / 36_525.0;
    let Term = |At: f64, Rate: f64| Sine(At + Rate * Centuries);
    let Longitude = 218.32 + 481_267.881 * Centuries + 6.29 * Term(135.0, 477_198.87)
        - 1.27 * Term(259.3, -413_335.36)
        + 0.66 * Term(235.7, 890_534.22)
        + 0.21 * Term(269.9, 954_397.74)
        - 0.19 * Term(357.5, 35_999.05)
        - 0.11 * Term(186.5, 966_404.03);
    let Latitude = 5.13 * Term(93.3, 483_202.02) + 0.28 * Term(228.2, 960_400.89)
        - 0.28 * Term(318.3, 6_003.15)
        - 0.17 * Term(217.6, -407_332.21);
    Equatorial(Longitude.rem_euclid(360.0), Latitude, Days)
}
/// How far the Moon is east of the Sun along the ecliptic, in degrees:
/// 0 at new Moon, 180 at full Moon.
pub fn Elongation(Sun: &Place, Moon: &Place) -> f64 {
    (Moon.Longitude - Sun.Longitude).rem_euclid(360.0)
}

#[cfg(test)]
mod Tests {
    use super::*;
    fn At(Year: i32, Month: u8, Day: u8, Hour: u8, Minute: u8) -> Moment {
        let Month = time::Month::try_from(Month).expect("A month");
        time::Date::from_calendar_date(Year, Month, Day)
            .expect("A date")
            .with_hms(Hour, Minute, 0)
            .expect("A time")
            .assume_utc()
            .unix_timestamp() as f64
    }
    fn Phase(Moment: Moment) -> f64 {
        Elongation(&Sun(Moment), &Moon(Moment))
    }
    fn Apart(First: f64, Second: f64) -> f64 {
        ((First - Second + 180.0).rem_euclid(360.0) - 180.0).abs()
    }
    #[test]
    fn SiderealTimeIsThePublishedValueAtJ2000AndReturnsAfterASiderealDay() {
        // Greenwich mean sidereal time at 2000-01-01 12:00 UT is 18 h 41 min 50.5 s.
        let Published = (18.0 + 41.0 / 60.0 + 50.5 / 3600.0) * 15.0;
        let Start = At(2000, 1, 1, 12, 0);
        assert!(Apart(SiderealTime(Start, 0.0), Published) < 0.001);
        // A sidereal day is 23 h 56 min 4.0905 s.
        let Later = At(2026, 12, 6, 3, 0);
        assert!(
            Apart(
                SiderealTime(Later + 86_164.090_5, 6.15),
                SiderealTime(Later, 6.15)
            ) < 0.001
        );
        // Fifteen degrees east is one hour ahead.
        assert!(Apart(SiderealTime(Later, 15.0), SiderealTime(Later, 0.0) + 15.0) < 1e-9);
    }
    #[test]
    fn TheSunIsAtTheEquinoxAndTheSolsticeWhenTheyWerePublished() {
        // March equinox 2026-03-20 14:46 UTC; June solstice 2025-06-21 02:42 UTC.
        let Equinox = Sun(At(2026, 3, 20, 14, 46));
        assert!(Apart(Equinox.Longitude, 0.0) < 0.05, "{Equinox:?}");
        assert!(Equinox.Declination.abs() < 0.03);
        let Solstice = Sun(At(2025, 6, 21, 2, 42));
        assert!(Apart(Solstice.Longitude, 90.0) < 0.05, "{Solstice:?}");
        assert!((Solstice.Declination - 23.44).abs() < 0.03);
    }
    #[test]
    fn TheMoonIsNewAtASolarEclipseAndFullAtALunarEclipse() {
        // Total solar eclipse of 2024-04-08, new Moon at 18:21 UTC: the Moon stands at the Sun.
        let Eclipse = At(2024, 4, 8, 18, 21);
        assert!(Apart(Phase(Eclipse), 0.0) < 1.0, "{}", Phase(Eclipse));
        assert!((Moon(Eclipse).Declination - Sun(Eclipse).Declination).abs() < 1.0);
        // Total lunar eclipse of 2025-09-07, full Moon at 18:09 UTC: the Moon stands opposite the Sun.
        let Opposite = At(2025, 9, 7, 18, 9);
        assert!(Apart(Phase(Opposite), 180.0) < 1.0, "{}", Phase(Opposite));
        assert!((Moon(Opposite).Declination + Sun(Opposite).Declination).abs() < 1.0);
    }
}
