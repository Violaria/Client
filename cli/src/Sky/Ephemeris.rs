//! Where the sky is at a moment: sidereal time and low-precision places of
//! the Sun and the Moon. The Sun is within a few hundredths of a degree and
//! the Moon within a third of a degree, which is finer than a dot of the
//! picture.

/// Seconds since the Unix epoch.
pub type Moment = f64;
/// 2000-01-01T12:00:00Z, the epoch of the formulas.
const J2000: Moment = 946_728_000.0;
const DAY: f64 = 86_400.0;

/// A body's ecliptic longitude and its equatorial place, in degrees.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub longitude: f64,
    pub rightAscension: f64,
    pub declination: f64,
}
fn days(moment: Moment) -> f64 {
    (moment - J2000) / DAY
}
fn sine(degrees: f64) -> f64 {
    degrees.to_radians().sin()
}
/// Local sidereal time in degrees at an east longitude.
pub fn siderealTime(moment: Moment, longitude: f64) -> f64 {
    (280.460_618_37 + 360.985_647_366_29 * days(moment) + longitude).rem_euclid(360.0)
}
fn equatorial(longitude: f64, latitude: f64, days: f64) -> Place {
    let obliquity = (23.439 - 0.000_000_4 * days).to_radians();
    let (lambda, beta) = (longitude.to_radians(), latitude.to_radians());
    let rightAscension =
        (lambda.sin() * obliquity.cos() - beta.tan() * obliquity.sin()).atan2(lambda.cos());
    let declination =
        (beta.sin() * obliquity.cos() + beta.cos() * obliquity.sin() * lambda.sin()).asin();
    Place {
        longitude,
        rightAscension: rightAscension.to_degrees().rem_euclid(360.0),
        declination: declination.to_degrees(),
    }
}
pub fn sun(moment: Moment) -> Place {
    let days = days(moment);
    let anomaly = (357.528 + 0.985_600_3 * days).rem_euclid(360.0);
    let longitude =
        280.460 + 0.985_647_4 * days + 1.915 * sine(anomaly) + 0.020 * sine(2.0 * anomaly);
    equatorial(longitude.rem_euclid(360.0), 0.0, days)
}
pub fn moon(moment: Moment) -> Place {
    let days = days(moment);
    let centuries = days / 36_525.0;
    let term = |at: f64, rate: f64| sine(at + rate * centuries);
    let longitude = 218.32 + 481_267.881 * centuries + 6.29 * term(135.0, 477_198.87)
        - 1.27 * term(259.3, -413_335.36)
        + 0.66 * term(235.7, 890_534.22)
        + 0.21 * term(269.9, 954_397.74)
        - 0.19 * term(357.5, 35_999.05)
        - 0.11 * term(186.5, 966_404.03);
    let latitude = 5.13 * term(93.3, 483_202.02) + 0.28 * term(228.2, 960_400.89)
        - 0.28 * term(318.3, 6_003.15)
        - 0.17 * term(217.6, -407_332.21);
    equatorial(longitude.rem_euclid(360.0), latitude, days)
}
/// How far the Moon is east of the Sun along the ecliptic, in degrees:
/// 0 at new Moon, 180 at full Moon.
pub fn elongation(sun: &Place, moon: &Place) -> f64 {
    (moon.longitude - sun.longitude).rem_euclid(360.0)
}

#[cfg(test)]
mod Tests {
    use super::*;
    fn at(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> Moment {
        let month = time::Month::try_from(month).expect("A month");
        time::Date::from_calendar_date(year, month, day)
            .expect("A date")
            .with_hms(hour, minute, 0)
            .expect("A time")
            .assume_utc()
            .unix_timestamp() as f64
    }
    fn phase(moment: Moment) -> f64 {
        elongation(&sun(moment), &moon(moment))
    }
    fn apart(first: f64, second: f64) -> f64 {
        ((first - second + 180.0).rem_euclid(360.0) - 180.0).abs()
    }
    #[test]
    fn siderealTimeIsThePublishedValueAtJ2000AndReturnsAfterASiderealDay() {
        // Greenwich mean sidereal time at 2000-01-01 12:00 UT is 18 h 41 min 50.5 s.
        let published = (18.0 + 41.0 / 60.0 + 50.5 / 3600.0) * 15.0;
        let start = at(2000, 1, 1, 12, 0);
        assert!(apart(siderealTime(start, 0.0), published) < 0.001);
        // A sidereal day is 23 h 56 min 4.0905 s.
        let later = at(2026, 12, 6, 3, 0);
        assert!(
            apart(
                siderealTime(later + 86_164.090_5, 6.15),
                siderealTime(later, 6.15)
            ) < 0.001
        );
        // Fifteen degrees east is one hour ahead.
        assert!(apart(siderealTime(later, 15.0), siderealTime(later, 0.0) + 15.0) < 1e-9);
    }
    #[test]
    fn theSunIsAtTheEquinoxAndTheSolsticeWhenTheyWerePublished() {
        // March equinox 2026-03-20 14:46 UTC; June solstice 2025-06-21 02:42 UTC.
        let equinox = sun(at(2026, 3, 20, 14, 46));
        assert!(apart(equinox.longitude, 0.0) < 0.05, "{equinox:?}");
        assert!(equinox.declination.abs() < 0.03);
        let solstice = sun(at(2025, 6, 21, 2, 42));
        assert!(apart(solstice.longitude, 90.0) < 0.05, "{solstice:?}");
        assert!((solstice.declination - 23.44).abs() < 0.03);
    }
    #[test]
    fn theMoonIsNewAtASolarEclipseAndFullAtALunarEclipse() {
        // Total solar eclipse of 2024-04-08, new Moon at 18:21 UTC: the Moon stands at the Sun.
        let eclipse = at(2024, 4, 8, 18, 21);
        assert!(apart(phase(eclipse), 0.0) < 1.0, "{}", phase(eclipse));
        assert!((moon(eclipse).declination - sun(eclipse).declination).abs() < 1.0);
        // Total lunar eclipse of 2025-09-07, full Moon at 18:09 UTC: the Moon stands opposite the Sun.
        let opposite = at(2025, 9, 7, 18, 9);
        assert!(apart(phase(opposite), 180.0) < 1.0, "{}", phase(opposite));
        assert!((moon(opposite).declination + sun(opposite).declination).abs() < 1.0);
    }
}
