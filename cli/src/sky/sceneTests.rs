use super::*;
use crate::sky::GENEVA;

fn at(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> Moment {
    let month = time::Month::try_from(month).expect("A month");
    time::Date::from_calendar_date(year, month, day)
        .expect("A date")
        .with_hms(hour, minute, 0)
        .expect("A time")
        .assume_utc()
        .unix_timestamp() as f64
}
const SYDNEY: Location = Location {
    latitude: -33.9,
    longitude: 151.2,
};
fn golden(colour: Colour) -> bool {
    colour[0] > 180 && colour[0] > colour[2] + 40
}
/// The cells that hold a star or a point of the Milky Way.
fn pointCells(picture: &Picture) -> Vec<(usize, usize, char)> {
    let mut found = Vec::new();
    for (row, line) in picture.iter().enumerate() {
        for (column, cell) in line.iter().enumerate() {
            if matches!(cell.glyph, '✦' | '•' | '\u{2801}'..='\u{28FF}') {
                found.push((row, column, cell.glyph));
            }
        }
    }
    found
}
#[test]
fn theHorizonIsTheLastLineAndTheObserverFacesTheSunsSideOfTheSky() {
    let moment = at(2026, 12, 6, 3, 0);
    let north = picture(80, 11, moment, &GENEVA, false);
    assert_eq!(north.len(), 12);
    assert!(north.iter().all(|line| line.len() == 80));
    assert!(
        north[11]
            .iter()
            .all(|cell| cell.glyph == '▁' && cell.fore == WHITE)
    );
    // The picture carries no text: stars, blocks of the Moon and the Sun, and the line of the horizon.
    let drawn = |glyph: char| matches!(glyph, ' ' | '✦' | '•' | '▁' | '\u{2580}'..='\u{259F}' | '\u{2801}'..='\u{28FF}');
    assert!(north.iter().flatten().all(|cell| drawn(cell.glyph)));
    // North of the equator the middle of the picture is due south and east is on the left.
    let facingSouth = View::new(80, 11, moment, &GENEVA);
    assert_eq!(
        (facingSouth.offset(180.0), facingSouth.offset(90.0)),
        (120.0, 30.0)
    );
    // South of it the middle is due north and west is on the left.
    let facingNorth = View::new(80, 11, moment, &SYDNEY);
    assert_eq!(
        (facingNorth.offset(0.0), facingNorth.offset(270.0)),
        (120.0, 30.0)
    );
}
#[test]
fn theStarsReturnAfterASiderealDayAndStandStillWithoutFineLight() {
    // The Sun is far under the horizon and the Moon has not risen at either moment.
    let moment = at(2026, 12, 6, 3, 0);
    let first = pointCells(&picture(80, 11, moment, &GENEVA, false));
    let later = pointCells(&picture(80, 11, moment + 86_164.090_5, &GENEVA, false));
    assert!(first.len() > 100);
    // Sidereal time returns to within a thousandth of a degree; a point at the edge of its dot may move by one.
    let moved = first.iter().filter(|cell| !later.contains(cell)).count();
    assert!(moved <= 3, "{moved} of {} moved", first.len());
    // Four hours later the same stars are elsewhere.
    let turned = pointCells(&picture(80, 11, moment + 4.0 * 3600.0, &GENEVA, false));
    assert!(first.iter().filter(|cell| !turned.contains(cell)).count() > first.len() / 2);
    // Without fine light the picture is the sky alone: the same moment draws the same picture.
    let (still, again) = (
        picture(80, 11, moment, &GENEVA, false),
        picture(80, 11, moment, &GENEVA, false),
    );
    assert!(still == again);
}
#[test]
fn theMoonUnderTheHorizonIsNotDrawnAndTheFullMoonIsAGoldDiscInItsLight() {
    // New Moon was on 2026-11-09 at 07:02 UTC; at this moment the Moon rises hours later.
    let moment = at(2026, 12, 6, 3, 0);
    let dark = picture(80, 11, moment, &GENEVA, false);
    assert!(dark.iter().flatten().all(|cell| !golden(cell.ground)
        && (cell.glyph == '▁' || !golden(cell.fore) || cell.glyph != ' ')));
    assert!(dark[..11].iter().flatten().all(|cell| cell.ground[2] < 140));
    // The full Moon of 2026-12-24 in the evening sky is a gold disc with light around it.
    let full = picture(80, 11, at(2026, 12, 24, 22, 0), &GENEVA, false);
    let gold = full
        .iter()
        .flatten()
        .filter(|cell| golden(cell.ground))
        .count();
    assert!(gold >= 12, "{gold} gold cells");
    assert!(
        full[..11]
            .iter()
            .flatten()
            .any(|cell| cell.ground[2] > 150 && !golden(cell.ground))
    );
}
#[test]
fn theLitSideOfTheMoonIsTowardTheSun() {
    let body = 3.0;
    // A waxing crescent seen facing south is lit at its right limb.
    assert!(sunlit(2.7, 0.0, body, 60.0, false));
    assert!(!sunlit(0.0, 0.0, body, 60.0, false));
    assert!(!sunlit(-2.7, 0.0, body, 60.0, false));
    // Facing north the same Moon is lit at its left limb.
    assert!(sunlit(-2.7, 0.0, body, 60.0, true));
    assert!(!sunlit(2.7, 0.0, body, 60.0, true));
    // A waning crescent is the mirror of a waxing one.
    assert!(sunlit(-2.7, 0.0, body, 300.0, false));
    assert!(!sunlit(2.7, 0.0, body, 300.0, false));
    // A gibbous Moon is lit past its centre, a full Moon everywhere, a new Moon nowhere.
    assert!(sunlit(-1.0, 0.0, body, 120.0, false) && !sunlit(-2.0, 0.0, body, 120.0, false));
    assert!(sunlit(-2.9, 0.0, body, 180.0, false) && sunlit(2.9, 0.0, body, 180.0, false));
    assert!(!sunlit(2.9, 0.0, body, 0.0, false) && !sunlit(-2.9, 0.0, body, 0.0, false));
}
fn lights(lit: f64) -> Lights {
    Lights {
        haze: vec![0.0; 40 * 20],
        columns: 40,
        tall: 20,
        up: 0.5,
        across: 0.5,
        moon: Some((20.0, 6.0, 3.0, lit)),
        sun: None,
        sunAcross: -100.0,
        day: 0.0,
        dusk: 0.0,
        twilight: None,
        second: None,
    }
}
#[test]
fn theMoonLightsTheAirByItsLitShareAndTheMilkyWayLightsItsOwnPlace() {
    let brightness = |colour: Colour| colour.iter().map(|value| u32::from(*value)).sum::<u32>();
    let (full, crescent) = (lights(1.0), lights(0.05));
    // Beside the Moon the air is lighter under a full Moon; far from it the two skies agree closely.
    assert!(brightness(full.at(25, 6)) > brightness(crescent.at(25, 6)) + 60);
    assert!(brightness(full.at(25, 6)) > brightness(full.at(39, 6)));
    // Without Moon or Milky Way the sky is darker the higher it is.
    let mut empty = lights(0.0);
    empty.moon = None;
    assert!(brightness(empty.at(5, 19)) > brightness(empty.at(5, 0)));
    // Points of the Milky Way lighten the ground where they are.
    let mut milky = lights(0.0);
    milky.moon = None;
    milky.haze[3 * 40 + 30] = 2.0;
    assert!(brightness(milky.at(30, 3)) > brightness(empty.at(30, 3)));
    assert_eq!(milky.at(5, 3), empty.at(5, 3));
}
#[test]
fn fineLightStirsLitAirAndEverySizeAndHourDraws() {
    let moment = at(2026, 12, 24, 22, 0);
    // In three seconds the sky moves an eightieth of a degree. With fine light the air around the full
    // Moon stirs in that time; without it, the picture changes only where a point crossed into the next dot.
    let changed = |fine: bool| {
        let (before, after) = (
            picture(80, 11, moment, &GENEVA, fine),
            picture(80, 11, moment + 3.0, &GENEVA, fine),
        );
        let pairs = before.iter().flatten().zip(after.iter().flatten());
        pairs.filter(|(before, after)| before != after).count()
    };
    let (stirred, moved) = (changed(true), changed(false));
    assert!(
        stirred > 300 && moved * 4 < stirred,
        "{stirred} stirred, {moved} moved"
    );
    // Through a day and both hemispheres the Sun and the Moon cross every edge of the view.
    for (columns, rows) in [(40, 6), (80, 11), (200, 30)] {
        for location in [GENEVA, SYDNEY] {
            for step in 0..48 {
                let drawn = picture(
                    columns,
                    rows,
                    moment + f64::from(step) * 1800.0,
                    &location,
                    true,
                );
                assert_eq!(drawn.len(), rows + 1);
            }
        }
    }
}
#[test]
fn daylightKeepsToBlueGoldAndSilverWhite() {
    // Noon in Geneva on the day after the full Moon of June 2026: the Sun stands high in the south and
    // the Moon is under the horizon.
    let noon = picture(110, 16, at(2026, 6, 30, 11, 35), &GENEVA, false);
    let sky = || noon[..16].iter().flatten();
    // The disc of the Sun is pale gold, a few cells wide.
    let disc = sky().filter(|cell| golden(cell.ground)).count();
    assert!((2..=12).contains(&disc), "{disc} cells of the Sun");
    // Everything else is the blue of the day turning to silver white near the Sun. No air is redder than it
    // is green, which is what mauve and pink are; the edge of the disc is pale by a few values.
    let air: Vec<Colour> = sky()
        .map(|cell| cell.ground)
        .filter(|ground| !golden(*ground))
        .collect();
    let tinted: Vec<&Colour> = air
        .iter()
        .filter(|ground| ground[0] > ground[1] + 8)
        .collect();
    assert!(tinted.is_empty(), "{tinted:?}");
    assert!(air.iter().any(|ground| ground[0] > 130) && air.iter().any(|ground| ground[0] < 90));
    // A crescent Moon by day: its dark side is close to the sky around it, its lit limb is gold.
    let under = lights(0.1);
    let day = Lights {
        day: 1.0,
        ..lights(0.1)
    };
    // How far the dark side of the Moon stands from the sky it covers, at a cell left of its centre.
    let contrast = |lights: &Lights, strength: f64| {
        let mut canvas = Canvas::new(40, 10, |x, y| lights.at(x, y));
        let before = canvas.cells()[3][18].ground;
        drawMoon(&mut canvas, (20.0, 6.0, 3.0), 40.0, false, strength);
        let after = canvas.cells()[3][18].ground;
        (0..3)
            .map(|channel| (i32::from(before[channel]) - i32::from(after[channel])).abs())
            .sum::<i32>()
    };
    let (byDay, byNight) = (contrast(&day, 1.0), contrast(&under, 0.0));
    assert!(
        byDay > 0 && byDay * 3 < byNight,
        "{byDay} by day, {byNight} by night"
    );
}
#[test]
fn aStarRestsAndTwinklesAtItsOwnIntervalsAndTheRestKeepsItsColour() {
    let sky: Colour = [12, 16, 56];
    let cell = |glyph: char, fore: Colour| Cell {
        glyph,
        fore,
        ground: sky,
    };
    let (star, mark, brightest, milkyWay) = (
        cell('\u{2802}', GOLD),
        cell('•', GOLD),
        cell('✦', PALE),
        cell('\u{2802}', DUST),
    );
    // Ten minutes in tenths of a second.
    let moments = || (0..6000).map(|tenth| 1_796_526_000.0 + f64::from(tenth) / 10.0);
    let seen = |cell: &Cell, column: usize, row: usize, fine: bool| -> Vec<Colour> {
        moments()
            .map(|moment| twinkle(cell, column, row, 20, moment, fine))
            .collect()
    };
    let kinds = |mut colours: Vec<Colour>| {
        colours.sort_unstable();
        colours.dedup();
        colours
    };
    // A faint star is at rest nine tenths of the time and dims in two steps toward the sky.
    let faint = seen(&star, 7, 3, true);
    let resting = faint.iter().filter(|colour| **colour == GOLD).count();
    assert!((5400..5950).contains(&resting), "{resting}");
    assert!(
        faint
            .iter()
            .all(|colour| colour[0] <= GOLD[0] && colour[0] > sky[0] + 60)
    );
    // Twinkles differ in depth; each has two steps.
    let levels = kinds(faint).len();
    assert!((10..=150).contains(&levels), "{levels}");
    // A star near the horizon loses more of its light than one high in the sky.
    let dimmest = |row: usize| {
        seen(&star, 7, row, true)
            .iter()
            .map(|colour| colour[0])
            .min()
    };
    assert!(dimmest(19) < dimmest(0));
    // A bright star twinkles more often, and at times flashes paler instead of dimming.
    for (bright, paler) in [(mark, PALE), (brightest, WHITE)] {
        let colours = seen(&bright, 30, 5, true);
        let rest = colours
            .iter()
            .filter(|colour| **colour == bright.fore)
            .count();
        assert!((3600..5700).contains(&rest), "{rest}");
        let toward = |colour: &Colour, target: Colour| {
            colour[2].abs_diff(target[2]) < bright.fore[2].abs_diff(target[2])
        };
        assert!(colours.iter().any(|colour| toward(colour, paler)));
        assert!(colours.iter().any(|colour| toward(colour, sky)));
    }
    // Two stars keep different times.
    let other = seen(&star, 31, 9, true);
    let first = seen(&star, 7, 3, true);
    let together = first
        .iter()
        .zip(&other)
        .filter(|(one, two)| (**one == GOLD) != (**two == GOLD));
    assert!(together.count() > 300);
    // The Milky Way, the Moon and the horizon keep their colour.
    for still in [milkyWay, cell('▁', WHITE), cell('▙', GOLD), cell(' ', sky)] {
        assert_eq!(kinds(seen(&still, 7, 3, true)), [still.fore]);
        assert_eq!(kinds(seen(&still, 7, 3, false)), [still.fore]);
    }
    // Without fine light a star steps to the next colour of the palette and back.
    assert_eq!(kinds(seen(&star, 7, 19, false)), [DUST, GOLD]);
    assert_eq!(kinds(seen(&mark, 30, 19, false)), [DUST, GOLD, PALE]);
    assert_eq!(kinds(seen(&brightest, 30, 19, false)), [WHITE, GOLD, PALE]);
}
#[test]
fn theEveningIsAmberAndTheMorningRoseAtTheHorizonOnTheSunsSide() {
    // The twilight is there with the Sun near the horizon, and its colour is the evening's west of the meridian.
    assert!(Twilight::of(-20.0, 270.0).is_none() && Twilight::of(20.0, 200.0).is_none());
    let (evening, morning) = (
        Twilight::of(-2.0, 290.0).unwrap(),
        Twilight::of(-2.0, 70.0).unwrap(),
    );
    assert_eq!((evening.full, morning.full), (linear(AMBER), linear(ROSE)));
    assert!(evening.share > 0.99);
    assert!(Twilight::of(-10.0, 290.0).unwrap().share < 0.5);
    // Geneva on 21 June: compare the strip of air on either side of the
    // horizon, away from the Moon and with no stage element in front.
    let lowAir = |picture: &Picture, side: std::ops::Range<usize>| {
        picture[13..16]
            .iter()
            .flat_map(|row| &row[side.clone()])
            .map(|cell| cell.ground)
            .max_by_key(|ground| i32::from(ground[0]) - i32::from(ground[2]))
            .unwrap()
    };
    let dusk = picture(110, 16, at(2026, 6, 21, 19, 40), &GENEVA, false);
    let dawn = picture(110, 16, at(2026, 6, 21, 3, 35), &GENEVA, false);
    let amber = lowAir(&dusk, 94..110);
    let rose = lowAir(&dawn, 0..16);
    assert!(
        amber[0] > amber[1] + 25 && amber[1] > amber[2] + 20,
        "{amber:?}"
    );
    assert!(
        rose[0] > rose[1] + 25 && rose[2] + 10 >= rose[1],
        "{rose:?}"
    );
    for (image, opposite) in [(&dusk, 0..16), (&dawn, 94..110)] {
        let cool = lowAir(image, opposite);
        assert!(cool[2] > cool[0], "{cool:?}");
        let high = image[0][55].ground;
        assert!(high[2] > high[0] + 20 && high[0] < 75, "{high:?}");
    }
    // Deep in the night the Sun is too far under the horizon for a twilight.
    let altitude = sunAltitude(at(2026, 12, 21, 23, 0), &GENEVA);
    assert!(altitude < -14.0 && Twilight::of(altitude, 0.0).is_none());
}
