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
/// The pixels of the stars of a sky.
fn StarPixels(Columns: usize, Rows: usize, Moment: Moment) -> Vec<(usize, usize)> {
    Sky(Columns, Rows, Moment, &Geneva, false)
        .Stars
        .iter()
        .map(|Star| (Star.X, Star.Y))
        .collect()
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
    // The picture carries no text: two pixels to a cell, the dots of the stars, and the line of the horizon.
    let Drawn = |Glyph: char| matches!(Glyph, ' ' | '▀' | '▁' | '\u{2800}'..='\u{28FF}');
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
    let First = StarPixels(80, 11, Moment);
    let Later = StarPixels(80, 11, Moment + 86_164.090_5);
    assert!(First.len() > 50);
    // Sidereal time returns to within a thousandth of a degree; a star at the edge of its pixel may move by one.
    let Moved = First.iter().filter(|Pixel| !Later.contains(Pixel)).count();
    assert!(Moved <= 3, "{Moved} of {} moved", First.len());
    // Four hours later the same stars are elsewhere.
    let Turned = StarPixels(80, 11, Moment + 4.0 * 3600.0);
    assert!(First.iter().filter(|Pixel| !Turned.contains(Pixel)).count() > First.len() / 2);
    // Without fine light the air stands still: the same moment draws the same picture.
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
    // Only a few bright stars are gold pixels.
    let Stars = Dark
        .iter()
        .flatten()
        .filter(|Cell| Golden(Cell.Ground))
        .count();
    assert!(Stars < 8, "{Stars} gold pixels");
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
fn TheMoonLightsTheAirByItsLitShareAndTheMilkyWayIsDrawnAsDots() {
    let Brightness = |Light: Light| {
        crate::Canvas::Shown(Light)
            .iter()
            .map(|Value| u32::from(*Value))
            .sum::<u32>()
    };
    let (Full, Crescent) = (Lights(1.0), Lights(0.05));
    // Beside the Moon the air is lighter under a full Moon; far from it the two skies agree closely.
    assert!(Brightness(Full.At(25, 6)) > Brightness(Crescent.At(25, 6)) + 60);
    assert!(Brightness(Full.At(25, 6)) > Brightness(Full.At(39, 6)));
    // Without Moon or Milky Way the sky is darker the higher it is.
    let mut Empty = Lights(0.0);
    Empty.Moon = None;
    assert!(Brightness(Empty.At(5, 19)) > Brightness(Empty.At(5, 0)));
    // The Milky Way leaves the air as it is and stands over it as dots of its own colour,
    // in every cell of its own that holds no star.
    let Nights: Vec<(Moment, Sky)> = (1..=12)
        .map(|Month| {
            let Moment = At(2026, Month, 1, 22, 0);
            (Moment, Sky(80, 11, Moment, &Geneva, false))
        })
        .collect();
    assert!(Nights.iter().any(|(_, Night)| !Night.Motes.is_empty()));
    for (Moment, Night) in &Nights {
        let Moment = *Moment;
        let Air = Night.Frame(Moment).Cells();
        let mut Dotted = Air.clone();
        Night.Dot(&mut Dotted, Moment);
        let Starred = |Column: usize, Row: usize| {
            Night
                .Stars
                .iter()
                .any(|Star| (Star.X, Star.Y / 2) == (Column, Row))
        };
        for &(Column, Row, Bit) in &Night.Motes {
            let Shown = &Dotted[Row][Column];
            if Starred(Column, Row) || Shown == &Air[Row][Column] {
                continue;
            }
            assert_eq!(Shown.Fore, MoteColour);
            assert!(('\u{2800}'..='\u{28FF}').contains(&Shown.Glyph));
            assert_ne!((Shown.Glyph as u32 - 0x2800) as u8 & Bit, 0);
        }
    }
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
    // The halo can warm the air next to the disc. Away from it the air is blue or neutral.
    let Centres: Vec<_> = Sky()
        .enumerate()
        .filter_map(|(Index, Cell)| Golden(Cell.Ground).then_some(Index))
        .collect();
    let Air: Vec<_> = Sky()
        .enumerate()
        .filter_map(|(Index, Cell)| {
            let [Red, Green, Blue] = Cell.Ground;
            if Red.saturating_sub(Green) > 8 {
                assert!(
                    Green > Blue
                        && Centres
                            .iter()
                            .any(|Centre| (Index / 110).abs_diff(Centre / 110) <= 1
                                && (Index % 110).abs_diff(Centre % 110) <= 2),
                    "{Index} {:?}",
                    Cell.Ground
                );
            }
            (!Golden(Cell.Ground)).then_some(Cell.Ground)
        })
        .collect();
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
fn AStarRestsAndTwinklesAtItsOwnIntervals() {
    let Star = |X: usize, Y: usize, Bright: bool| Star {
        X,
        Y,
        Bit: DotBit(0, 0),
        Colour: GoldColour,
        Bright,
    };
    // Ten minutes in tenths of a second.
    let Moments = || (0..6000).map(|Tenth| 1_796_526_000.0 + f64::from(Tenth) / 10.0);
    let Seen =
        |Star: &Star| -> Vec<f32> { Moments().map(|Moment| Twinkle(Star, 20, Moment)).collect() };
    let Kinds = |Shares: &[f32]| {
        let mut Kinds: Vec<u32> = Shares.iter().map(|Share| Share.to_bits()).collect();
        Kinds.sort_unstable();
        Kinds.dedup();
        Kinds.len()
    };
    // A faint star is at rest nine tenths of the time and dims, never out.
    let Faint = Seen(&Star(7, 6, false));
    let Resting = Faint.iter().filter(|Share| **Share == 1.0).count();
    assert!((5400..5950).contains(&Resting), "{Resting}");
    assert!(Faint.iter().all(|Share| *Share <= 1.0 && *Share > 0.15));
    // Twinkles differ in depth.
    assert!((10..=150).contains(&Kinds(&Faint)), "{}", Kinds(&Faint));
    // A star near the horizon loses more of its light than one high in the sky.
    let Dimmest = |Y: usize| Seen(&Star(7, Y, false)).into_iter().fold(1.0f32, f32::min);
    assert!(Dimmest(39) < Dimmest(0));
    // A bright star twinkles more often, and at times flashes brighter instead of dimming.
    let Bright = Seen(&Star(30, 10, true));
    let Rest = Bright.iter().filter(|Share| **Share == 1.0).count();
    assert!((3600..5700).contains(&Rest), "{Rest}");
    assert!(Bright.iter().any(|Share| *Share > 1.0) && Bright.iter().any(|Share| *Share < 1.0));
    // Two stars keep different times.
    let Other = Seen(&Star(31, 18, false));
    let Apart = Faint
        .iter()
        .zip(&Other)
        .filter(|(One, Two)| (**One == 1.0) != (**Two == 1.0));
    assert!(Apart.count() > 300);
}
#[test]
fn LightIsShownTwoPixelsToACellAndGlowsAroundItsSource() {
    let Night = Linear([12, 16, 56]);
    let mut Canvas = Canvas::New(9, 3, |_, _| Night);
    // A star on the lower pixel of a cell: the upper pixel keeps the sky.
    Canvas.Add(2, 1, [0.8; 3]);
    // A glowing light lights its neighbours a little, more near than far.
    Canvas.Shine(6, 3, [0.8; 3]);
    let Cells = Canvas.Cells();
    let Sky = crate::Canvas::Shown(Night);
    assert_eq!((Cells[0][2].Glyph, Cells[0][2].Fore), ('▀', Sky));
    assert!(Cells[0][2].Ground[0] > 200);
    assert_eq!(Cells[0][0], Cell::Halves(Sky, Sky));
    assert_eq!(Cells[0][0].Glyph, ' ');
    let Near = Cells[1][7].Ground[0];
    let Far = Cells[1][8].Ground[0];
    assert!(Near > Sky[0] + 10 && Far < Near, "{Near} {Far}");
    // An empty canvas shows nothing but the sky.
    let Empty = Canvas::New(9, 3, |_, _| Night).Cells();
    assert!(
        Empty
            .iter()
            .flatten()
            .all(|Cell| *Cell == Cell::Halves(Sky, Sky))
    );
}
#[test]
fn AtNightFirefliesAndAMeteorMoveAndByDayNeither() {
    // The cells of a sky without its twinkling stars, against the same sky with the motion of the night stilled.
    let Changed = |Sky: &Sky, Moment: Moment| -> usize {
        let mut Quiet = Sky.clone();
        Quiet.Stars.clear();
        let mut Still = Quiet.clone();
        Still.Night = 0.0;
        let (Moving, Resting) = (Quiet.Cells(Moment), Still.Cells(Moment));
        Moving
            .iter()
            .flatten()
            .zip(Resting.iter().flatten())
            .filter(|(One, Two)| One != Two)
            .count()
    };
    let Night = Sky(120, 16, At(2026, 12, 6, 3, 0), &Geneva, false);
    let Noon = Sky(120, 16, At(2026, 6, 30, 11, 35), &Geneva, false);
    // Over a minute at night something moves at most moments; by day nothing does.
    let Moments = || (0..600).map(|Tenth| At(2026, 12, 6, 3, 0) + f64::from(Tenth) / 10.0);
    assert!(
        Moments()
            .filter(|Moment| Changed(&Night, *Moment) > 0)
            .count()
            > 300
    );
    assert!(Moments().all(|Moment| Changed(&Noon, Moment) == 0));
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
