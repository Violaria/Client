use super::*;
use crate::Sky::Geneva;

fn At(Year: i32, Month: u8, Day: u8, Hour: u8, Minute: u8) -> Moment {
    let Month = time::Month::try_from(Month).expect("A month");
    time::Date::from_calendar_date(Year, Month, Day)
        .expect("A date")
        .with_hms(Hour, Minute, 0)
        .expect("A time")
        .assume_utc()
        .unix_timestamp() as f64
}
const Sydney: Location = Location {
    Latitude: -33.9,
    Longitude: 151.2,
};
fn Golden(Colour: Colour) -> bool {
    Colour[0] > 180 && Colour[0] > Colour[2] + 40
}
/// The cells that hold a star or a point of the Milky Way.
fn PointCells(Picture: &Picture) -> Vec<(usize, usize, char)> {
    let mut Found = Vec::new();
    for (Row, Line) in Picture.iter().enumerate() {
        for (Column, Cell) in Line.iter().enumerate() {
            if matches!(Cell.Glyph, '✦' | '•' | '\u{2801}'..='\u{28FF}') {
                Found.push((Row, Column, Cell.Glyph));
            }
        }
    }
    Found
}
#[test]
fn TheHorizonIsTheLastLineAndTheObserverFacesTheSunsSideOfTheSky() {
    let Moment = At(2026, 12, 6, 3, 0);
    let North = Picture(80, 11, Moment, &Geneva, false);
    assert_eq!(North.len(), 12);
    assert!(North.iter().all(|Line| Line.len() == 80));
    assert!(
        North[11]
            .iter()
            .all(|Cell| Cell.Glyph == '▁' && Cell.Fore == White)
    );
    // The picture carries no text: stars, blocks of the Moon and the Sun, and the line of the horizon.
    let Drawn = |Glyph: char| matches!(Glyph, ' ' | '✦' | '•' | '▁' | '\u{2580}'..='\u{259F}' | '\u{2801}'..='\u{28FF}');
    assert!(North.iter().flatten().all(|Cell| Drawn(Cell.Glyph)));
    // North of the equator the middle of the picture is due south and east is on the left.
    let FacingSouth = View::New(80, 11, Moment, &Geneva);
    assert_eq!(
        (FacingSouth.Offset(180.0), FacingSouth.Offset(90.0)),
        (120.0, 30.0)
    );
    // South of it the middle is due north and west is on the left.
    let FacingNorth = View::New(80, 11, Moment, &Sydney);
    assert_eq!(
        (FacingNorth.Offset(0.0), FacingNorth.Offset(270.0)),
        (120.0, 30.0)
    );
}
#[test]
fn TheStarsReturnAfterASiderealDayAndStandStillWithoutFineLight() {
    // The Sun is far under the horizon and the Moon has not risen at either moment.
    let Moment = At(2026, 12, 6, 3, 0);
    let First = PointCells(&Picture(80, 11, Moment, &Geneva, false));
    let Later = PointCells(&Picture(80, 11, Moment + 86_164.090_5, &Geneva, false));
    assert!(First.len() > 100);
    // Sidereal time returns to within a thousandth of a degree; a point at the edge of its dot may move by one.
    let Moved = First.iter().filter(|Cell| !Later.contains(Cell)).count();
    assert!(Moved <= 3, "{Moved} of {} moved", First.len());
    // Four hours later the same stars are elsewhere.
    let Turned = PointCells(&Picture(80, 11, Moment + 4.0 * 3600.0, &Geneva, false));
    assert!(First.iter().filter(|Cell| !Turned.contains(Cell)).count() > First.len() / 2);
    // Without fine light the picture is the sky alone: the same moment draws the same picture.
    let (Still, Again) = (
        Picture(80, 11, Moment, &Geneva, false),
        Picture(80, 11, Moment, &Geneva, false),
    );
    assert!(Still == Again);
}
#[test]
fn TheMoonUnderTheHorizonIsNotDrawnAndTheFullMoonIsAGoldDiscInItsLight() {
    // New Moon was on 2026-11-09 at 07:02 UTC; at this moment the Moon rises hours later.
    let Moment = At(2026, 12, 6, 3, 0);
    let Dark = Picture(80, 11, Moment, &Geneva, false);
    assert!(Dark.iter().flatten().all(|Cell| !Golden(Cell.Ground)
        && (Cell.Glyph == '▁' || !Golden(Cell.Fore) || Cell.Glyph != ' ')));
    assert!(Dark[..11].iter().flatten().all(|Cell| Cell.Ground[2] < 140));
    // The full Moon of 2026-12-24 in the evening sky is a gold disc with light around it.
    let Full = Picture(80, 11, At(2026, 12, 24, 22, 0), &Geneva, false);
    let Gold = Full
        .iter()
        .flatten()
        .filter(|Cell| Golden(Cell.Ground))
        .count();
    assert!(Gold >= 12, "{Gold} gold cells");
    assert!(
        Full[..11]
            .iter()
            .flatten()
            .any(|Cell| Cell.Ground[2] > 150 && !Golden(Cell.Ground))
    );
}
#[test]
fn TheLitSideOfTheMoonIsTowardTheSun() {
    let Body = 3.0;
    // A waxing crescent seen facing south is lit at its right limb.
    assert!(Sunlit(2.7, 0.0, Body, 60.0, false));
    assert!(!Sunlit(0.0, 0.0, Body, 60.0, false));
    assert!(!Sunlit(-2.7, 0.0, Body, 60.0, false));
    // Facing north the same Moon is lit at its left limb.
    assert!(Sunlit(-2.7, 0.0, Body, 60.0, true));
    assert!(!Sunlit(2.7, 0.0, Body, 60.0, true));
    // A waning crescent is the mirror of a waxing one.
    assert!(Sunlit(-2.7, 0.0, Body, 300.0, false));
    assert!(!Sunlit(2.7, 0.0, Body, 300.0, false));
    // A gibbous Moon is lit past its centre, a full Moon everywhere, a new Moon nowhere.
    assert!(Sunlit(-1.0, 0.0, Body, 120.0, false) && !Sunlit(-2.0, 0.0, Body, 120.0, false));
    assert!(Sunlit(-2.9, 0.0, Body, 180.0, false) && Sunlit(2.9, 0.0, Body, 180.0, false));
    assert!(!Sunlit(2.9, 0.0, Body, 0.0, false) && !Sunlit(-2.9, 0.0, Body, 0.0, false));
}
fn Lights(Lit: f64) -> Lights {
    Lights {
        Haze: vec![0.0; 40 * 20],
        Columns: 40,
        Tall: 20,
        Up: 0.5,
        Across: 0.5,
        Moon: Some((20.0, 6.0, 3.0, Lit)),
        Sun: None,
        SunAcross: -100.0,
        Day: 0.0,
        Dusk: 0.0,
        Twilight: None,
        Second: None,
    }
}
#[test]
fn TheMoonLightsTheAirByItsLitShareAndTheMilkyWayLightsItsOwnPlace() {
    let Brightness = |Colour: Colour| Colour.iter().map(|Value| u32::from(*Value)).sum::<u32>();
    let (Full, Crescent) = (Lights(1.0), Lights(0.05));
    // Beside the Moon the air is lighter under a full Moon; far from it the two skies agree closely.
    assert!(Brightness(Full.At(25, 6)) > Brightness(Crescent.At(25, 6)) + 60);
    assert!(Brightness(Full.At(25, 6)) > Brightness(Full.At(39, 6)));
    // Without Moon or Milky Way the sky is darker the higher it is.
    let mut Empty = Lights(0.0);
    Empty.Moon = None;
    assert!(Brightness(Empty.At(5, 19)) > Brightness(Empty.At(5, 0)));
    // Points of the Milky Way lighten the ground where they are.
    let mut Milky = Lights(0.0);
    Milky.Moon = None;
    Milky.Haze[3 * 40 + 30] = 2.0;
    assert!(Brightness(Milky.At(30, 3)) > Brightness(Empty.At(30, 3)));
    assert_eq!(Milky.At(5, 3), Empty.At(5, 3));
}
#[test]
fn FineLightStirsLitAirAndEverySizeAndHourDraws() {
    let Moment = At(2026, 12, 24, 22, 0);
    // In three seconds the sky moves an eightieth of a degree. With fine light the air around the full
    // Moon stirs in that time; without it, the picture changes only where a point crossed into the next dot.
    let Changed = |Fine: bool| {
        let (Before, After) = (
            Picture(80, 11, Moment, &Geneva, Fine),
            Picture(80, 11, Moment + 3.0, &Geneva, Fine),
        );
        let Pairs = Before.iter().flatten().zip(After.iter().flatten());
        Pairs.filter(|(Before, After)| Before != After).count()
    };
    let (Stirred, Moved) = (Changed(true), Changed(false));
    assert!(
        Stirred > 300 && Moved * 4 < Stirred,
        "{Stirred} stirred, {Moved} moved"
    );
    // Through a day and both hemispheres the Sun and the Moon cross every edge of the view.
    for (Columns, Rows) in [(40, 6), (80, 11), (200, 30)] {
        for Location in [Geneva, Sydney] {
            for Step in 0..48 {
                let Drawn = Picture(
                    Columns,
                    Rows,
                    Moment + f64::from(Step) * 1800.0,
                    &Location,
                    true,
                );
                assert_eq!(Drawn.len(), Rows + 1);
            }
        }
    }
}
#[test]
fn DaylightKeepsToBlueGoldAndSilverWhite() {
    // Noon in Geneva on the day after the full Moon of June 2026: the Sun stands high in the south and
    // the Moon is under the horizon.
    let Noon = Picture(110, 16, At(2026, 6, 30, 11, 35), &Geneva, false);
    let Sky = || Noon[..16].iter().flatten();
    // The disc of the Sun is pale gold, a few cells wide.
    let Disc = Sky().filter(|Cell| Golden(Cell.Ground)).count();
    assert!((2..=12).contains(&Disc), "{Disc} cells of the Sun");
    // Everything else is the blue of the day turning to silver white near the Sun. No air is redder than it
    // is green, which is what mauve and pink are; the edge of the disc is pale by a few values.
    let Air: Vec<Colour> = Sky()
        .map(|Cell| Cell.Ground)
        .filter(|Ground| !Golden(*Ground))
        .collect();
    let Tinted: Vec<&Colour> = Air
        .iter()
        .filter(|Ground| Ground[0] > Ground[1] + 8)
        .collect();
    assert!(Tinted.is_empty(), "{Tinted:?}");
    assert!(Air.iter().any(|Ground| Ground[0] > 130) && Air.iter().any(|Ground| Ground[0] < 90));
    // A crescent Moon by day: its dark side is close to the sky around it, its lit limb is gold.
    let Under = Lights(0.1);
    let Day = Lights {
        Day: 1.0,
        ..Lights(0.1)
    };
    // How far the dark side of the Moon stands from the sky it covers, at a cell left of its centre.
    let Contrast = |Lights: &Lights, Strength: f64| {
        let mut Canvas = Canvas::New(40, 10, |X, Y| Lights.At(X, Y));
        let Before = Canvas.Cells()[3][18].Ground;
        DrawMoon(&mut Canvas, (20.0, 6.0, 3.0), 40.0, false, Strength);
        let After = Canvas.Cells()[3][18].Ground;
        (0..3)
            .map(|Channel| (i32::from(Before[Channel]) - i32::from(After[Channel])).abs())
            .sum::<i32>()
    };
    let (ByDay, ByNight) = (Contrast(&Day, 1.0), Contrast(&Under, 0.0));
    assert!(
        ByDay > 0 && ByDay * 3 < ByNight,
        "{ByDay} by day, {ByNight} by night"
    );
}
#[test]
fn AStarRestsAndTwinklesAtItsOwnIntervalsAndTheRestKeepsItsColour() {
    let Sky: Colour = [12, 16, 56];
    let Cell = |Glyph: char, Fore: Colour| Cell {
        Glyph,
        Fore,
        Ground: Sky,
    };
    let (Star, Mark, Brightest, MilkyWay) = (
        Cell('\u{2802}', GoldColour),
        Cell('•', GoldColour),
        Cell('✦', PaleColour),
        Cell('\u{2802}', Dust),
    );
    // Ten minutes in tenths of a second.
    let Moments = || (0..6000).map(|Tenth| 1_796_526_000.0 + f64::from(Tenth) / 10.0);
    let Seen = |Cell: &Cell, Column: usize, Row: usize, Fine: bool| -> Vec<Colour> {
        Moments()
            .map(|Moment| Twinkle(Cell, Column, Row, 20, Moment, Fine))
            .collect()
    };
    let Kinds = |mut Colours: Vec<Colour>| {
        Colours.sort_unstable();
        Colours.dedup();
        Colours
    };
    // A faint star is at rest nine tenths of the time and dims in two steps toward the sky.
    let Faint = Seen(&Star, 7, 3, true);
    let Resting = Faint.iter().filter(|Colour| **Colour == GoldColour).count();
    assert!((5400..5950).contains(&Resting), "{Resting}");
    assert!(
        Faint
            .iter()
            .all(|Colour| Colour[0] <= GoldColour[0] && Colour[0] > Sky[0] + 60)
    );
    // Twinkles differ in depth; each has two steps.
    let Levels = Kinds(Faint).len();
    assert!((10..=150).contains(&Levels), "{Levels}");
    // A star near the horizon loses more of its light than one high in the sky.
    let Dimmest = |Row: usize| {
        Seen(&Star, 7, Row, true)
            .iter()
            .map(|Colour| Colour[0])
            .min()
    };
    assert!(Dimmest(19) < Dimmest(0));
    // A bright star twinkles more often, and at times flashes paler instead of dimming.
    for (Bright, Paler) in [(Mark, PaleColour), (Brightest, White)] {
        let Colours = Seen(&Bright, 30, 5, true);
        let Rest = Colours
            .iter()
            .filter(|Colour| **Colour == Bright.Fore)
            .count();
        assert!((3600..5700).contains(&Rest), "{Rest}");
        let Toward = |Colour: &Colour, Target: Colour| {
            Colour[2].abs_diff(Target[2]) < Bright.Fore[2].abs_diff(Target[2])
        };
        assert!(Colours.iter().any(|Colour| Toward(Colour, Paler)));
        assert!(Colours.iter().any(|Colour| Toward(Colour, Sky)));
    }
    // Two stars keep different times.
    let Other = Seen(&Star, 31, 9, true);
    let First = Seen(&Star, 7, 3, true);
    let Together = First
        .iter()
        .zip(&Other)
        .filter(|(One, Two)| (**One == GoldColour) != (**Two == GoldColour));
    assert!(Together.count() > 300);
    // The Milky Way, the Moon and the horizon keep their colour.
    for Still in [
        MilkyWay,
        Cell('▁', White),
        Cell('▙', GoldColour),
        Cell(' ', Sky),
    ] {
        assert_eq!(Kinds(Seen(&Still, 7, 3, true)), [Still.Fore]);
        assert_eq!(Kinds(Seen(&Still, 7, 3, false)), [Still.Fore]);
    }
    // Without fine light a star steps to the next colour of the palette and back.
    assert_eq!(Kinds(Seen(&Star, 7, 19, false)), [Dust, GoldColour]);
    assert_eq!(
        Kinds(Seen(&Mark, 30, 19, false)),
        [Dust, GoldColour, PaleColour]
    );
    assert_eq!(
        Kinds(Seen(&Brightest, 30, 19, false)),
        [White, GoldColour, PaleColour]
    );
}
#[test]
fn TheEveningIsAmberAndTheMorningRoseAtTheHorizonOnTheSunsSide() {
    // The twilight is there with the Sun near the horizon, and its colour is the evening's west of the meridian.
    assert!(Twilight::Of(-20.0, 270.0).is_none() && Twilight::Of(20.0, 200.0).is_none());
    let (Evening, Morning) = (
        Twilight::Of(-2.0, 290.0).unwrap(),
        Twilight::Of(-2.0, 70.0).unwrap(),
    );
    assert_eq!(
        (Evening.Full, Morning.Full),
        (Linear(AmberColour), Linear(RoseColour))
    );
    assert!(Evening.Share > 0.99);
    assert!(Twilight::Of(-10.0, 290.0).unwrap().Share < 0.5);
    // Geneva on 21 June: compare the strip of air on either side of the
    // horizon, away from the Moon and with no stage element in front.
    let LowAir = |Picture: &Picture, Side: std::ops::Range<usize>| {
        Picture[13..16]
            .iter()
            .flat_map(|Row| &Row[Side.clone()])
            .map(|Cell| Cell.Ground)
            .max_by_key(|Ground| i32::from(Ground[0]) - i32::from(Ground[2]))
            .unwrap()
    };
    let Dusk = Picture(110, 16, At(2026, 6, 21, 19, 40), &Geneva, false);
    let Dawn = Picture(110, 16, At(2026, 6, 21, 3, 35), &Geneva, false);
    let Amber = LowAir(&Dusk, 94..110);
    let Rose = LowAir(&Dawn, 0..16);
    assert!(
        Amber[0] > Amber[1] + 25 && Amber[1] > Amber[2] + 20,
        "{Amber:?}"
    );
    assert!(
        Rose[0] > Rose[1] + 25 && Rose[2] + 10 >= Rose[1],
        "{Rose:?}"
    );
    for (Image, Opposite) in [(&Dusk, 0..16), (&Dawn, 94..110)] {
        let Cool = LowAir(Image, Opposite);
        assert!(Cool[2] > Cool[0], "{Cool:?}");
        let High = Image[0][55].Ground;
        assert!(High[2] > High[0] + 20 && High[0] < 75, "{High:?}");
    }
    // Deep in the night the Sun is too far under the horizon for a twilight.
    let Altitude = SunAltitude(At(2026, 12, 21, 23, 0), &Geneva);
    assert!(Altitude < -14.0 && Twilight::Of(Altitude, 0.0).is_none());
}
