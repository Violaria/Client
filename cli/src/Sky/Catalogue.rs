//! The fixed sky: stars and points of the Milky Way, embedded tables derived
//! from d3-celestial (`assets/sky/README.md`).
use std::sync::LazyLock;

/// A star: its place in degrees and its magnitude.
#[derive(Clone, Copy, Debug)]
pub struct Star {
    pub rightAscension: f64,
    pub declination: f64,
    pub magnitude: f64,
}
/// A point of the Milky Way. A picture keeps the points whose weight is under
/// a threshold that suits its scale, so `weight` is uniform in 0..1.
#[derive(Clone, Copy, Debug)]
pub struct Mote {
    pub rightAscension: f64,
    pub declination: f64,
    pub weight: f64,
}
/// The rows of an embedded table after its heading. The tables are part of
/// the build; a row that does not parse is a defect of the build, which the
/// tests of this module catch.
fn rows(table: &'static str) -> impl Iterator<Item = [f64; 3]> {
    table.lines().skip(1).map(|line| {
        let mut fields = line
            .split(',')
            .map(|field| field.parse::<f64>().expect("A number of an embedded table"));
        let row = [(); 3].map(|()| fields.next().expect("Three fields of an embedded table"));
        assert!(fields.next().is_none(), "Three fields of an embedded table");
        row
    })
}
static STARS: LazyLock<Vec<Star>> = LazyLock::new(|| {
    rows(include_str!("../../../assets/sky/stars.csv"))
        .map(|[rightAscension, declination, magnitude]| Star {
            rightAscension,
            declination,
            magnitude,
        })
        .collect()
});
static MILKY_WAY: LazyLock<Vec<Mote>> = LazyLock::new(|| {
    rows(include_str!("../../../assets/sky/milkyWay.csv"))
        .map(|[rightAscension, declination, weight]| Mote {
            rightAscension,
            declination,
            weight,
        })
        .collect()
});
/// The stars, brightest first.
pub fn stars() -> &'static [Star] {
    &STARS
}
/// The points of the Milky Way, lowest weight first.
pub fn milkyWay() -> &'static [Mote] {
    &MILKY_WAY
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn theTablesParseAndAreOrderedAsThePictureTakesThem() {
        let stars = stars();
        assert!(stars.len() > 2000);
        // Sirius leads the table.
        assert!(
            (stars[0].rightAscension - 101.29).abs() < 0.01
                && (stars[0].declination + 16.72).abs() < 0.01
        );
        assert!(
            stars
                .windows(2)
                .all(|pair| pair[0].magnitude <= pair[1].magnitude)
        );
        let motes = milkyWay();
        assert!(motes.len() > 3000);
        assert!(
            motes
                .windows(2)
                .all(|pair| pair[0].weight <= pair[1].weight)
        );
        for (rightAscension, declination) in stars
            .iter()
            .map(|star| (star.rightAscension, star.declination))
            .chain(
                motes
                    .iter()
                    .map(|mote| (mote.rightAscension, mote.declination)),
            )
        {
            assert!(
                (0.0..360.0).contains(&rightAscension) && (-90.0..=90.0).contains(&declination)
            );
        }
        assert!(motes.iter().all(|mote| (0.0..=1.0).contains(&mote.weight)));
    }
}
