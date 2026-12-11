//! The fixed sky: stars and points of the Milky Way, embedded tables derived
//! from d3-celestial (`assets/sky/README.md`).
use std::sync::LazyLock;

/// A star: its place in degrees and its magnitude.
#[derive(Clone, Copy, Debug)]
pub struct Star {
    pub RightAscension: f64,
    pub Declination: f64,
    pub Magnitude: f64,
}
/// A point of the Milky Way. A picture keeps the points whose weight is under
/// a threshold that suits its scale, so `weight` is uniform in 0..1.
#[derive(Clone, Copy, Debug)]
pub struct Mote {
    pub RightAscension: f64,
    pub Declination: f64,
    pub Weight: f64,
}
/// The rows of an embedded table after its heading. The tables are part of
/// the build; a row that does not parse is a defect of the build, which the
/// tests of this module catch.
fn Rows(Table: &'static str) -> impl Iterator<Item = [f64; 3]> {
    Table.lines().skip(1).map(|Line| {
        let mut Fields = Line
            .split(',')
            .map(|Field| Field.parse::<f64>().expect("A number of an embedded table"));
        let Row = [(); 3].map(|()| Fields.next().expect("Three fields of an embedded table"));
        assert!(Fields.next().is_none(), "Three fields of an embedded table");
        Row
    })
}
static StarTable: LazyLock<Vec<Star>> = LazyLock::new(|| {
    Rows(include_str!("../../../assets/sky/stars.csv"))
        .map(|[RightAscension, Declination, Magnitude]| Star {
            RightAscension,
            Declination,
            Magnitude,
        })
        .collect()
});
static MilkyWayTable: LazyLock<Vec<Mote>> = LazyLock::new(|| {
    Rows(include_str!("../../../assets/sky/milkyWay.csv"))
        .map(|[RightAscension, Declination, Weight]| Mote {
            RightAscension,
            Declination,
            Weight,
        })
        .collect()
});
/// The stars, brightest first.
pub fn Stars() -> &'static [Star] {
    &StarTable
}
/// The points of the Milky Way, lowest weight first.
pub fn MilkyWay() -> &'static [Mote] {
    &MilkyWayTable
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn TheTablesParseAndAreOrderedAsThePictureTakesThem() {
        let Stars = Stars();
        assert!(Stars.len() > 2000);
        // Sirius leads the table.
        assert!(
            (Stars[0].RightAscension - 101.29).abs() < 0.01
                && (Stars[0].Declination + 16.72).abs() < 0.01
        );
        assert!(
            Stars
                .windows(2)
                .all(|Pair| Pair[0].Magnitude <= Pair[1].Magnitude)
        );
        let Motes = MilkyWay();
        assert!(Motes.len() > 3000);
        assert!(
            Motes
                .windows(2)
                .all(|Pair| Pair[0].Weight <= Pair[1].Weight)
        );
        for (RightAscension, Declination) in Stars
            .iter()
            .map(|Star| (Star.RightAscension, Star.Declination))
            .chain(
                Motes
                    .iter()
                    .map(|Mote| (Mote.RightAscension, Mote.Declination)),
            )
        {
            assert!(
                (0.0..360.0).contains(&RightAscension) && (-90.0..=90.0).contains(&Declination)
            );
        }
        assert!(Motes.iter().all(|Mote| (0.0..=1.0).contains(&Mote.Weight)));
    }
}
