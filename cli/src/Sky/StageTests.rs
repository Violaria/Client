use super::*;

const GOLD: Colour = [238, 198, 96];
const NO_EMPTY: Limits = Limits {
    maxObjects: MAX_SCENE_OBJECTS,
    emptyPercent: 0,
};
const NIGHT: Time = Time {
    hours: Hours::Night,
    sunAltitude: -30.0,
    festivals: Festivals::EMPTY,
};
const SUNLIT: Time = Time {
    hours: Hours::Day,
    sunAltitude: 12.0,
    festivals: Festivals::EMPTY,
};
/// A night of Christmas.
const YULE: Time = Time {
    hours: Hours::Night,
    sunAltitude: -30.0,
    festivals: Festivals::only(Festival::Christmas),
};
fn is(placed: &Placed, drawing: Drawing) -> bool {
    placed.drawing == drawing
}
/// The stage of a night with every element allowed.
fn at(columns: usize, sky: usize, moment: f64, seed: u64) -> Stage {
    Stage::at(columns, sky, moment, seed, NIGHT, &[], NO_EMPTY)
}
fn light(colour: Colour) -> u32 {
    colour.iter().map(|part| u32::from(*part)).sum()
}
/// A stage with the lots of the first stretch of time in which `wanted` holds.
fn sceneWhere(columns: usize, sky: usize, wanted: impl Fn(&[Placed]) -> bool) -> (Stage, i64) {
    let stage = at(columns, sky, 0.0, 7);
    let slot = (0..2000)
        .find(|slot| wanted(&stage.standing(7, *slot, *slot as f64 * SCENE_SECONDS, NIGHT, &[])))
        .expect("A stretch of time with these lots");
    (stage, slot)
}
#[test]
fn theDrawingsAreWholeAndStandingOnesHaveWholeCellsForFeet() {
    let all = Element::ALL
        .into_iter()
        .flat_map(|element| element.drawings());
    for drawing in all {
        assert!(drawing.height() % 2 == 0 && drawing.width() % 2 == 0);
        assert!(drawing.rows.iter().all(|row| row.len() == drawing.width()));
        let toned = |pixel: u8| TONES.iter().any(|tone| tone.pixel == pixel);
        let pixels = |row: &str| row.bytes().all(|pixel| pixel == b'.' || toned(pixel));
        assert!(drawing.rows.iter().all(|row| pixels(row)));
    }
    let footed = Element::ALL
        .into_iter()
        .filter(|element| {
            element.stands() && !matches!(element, Element::Rabbit | Element::EasterRabbit)
        })
        .flat_map(|element| element.drawings());
    for drawing in footed {
        let feet = drawing.sampleRow(drawing.height() * 2 - 1).as_bytes();
        for row in drawing.height() * 2 - 4..drawing.height() * 2 {
            assert_eq!(drawing.sampleRow(row).as_bytes(), feet);
        }
        assert!(feet.chunks(2).all(|cell| cell[0] == cell[1]));
        assert!(feet.iter().any(|pixel| *pixel != b'.'));
    }
}
#[test]
fn whoStandsOnTheHorizonIsDrawnByLotAndOnePerformerAtMostIsThere() {
    let stage = at(110, 19, 0.0, 7);
    let performers = [STARGAZER, WIZARD];
    let mut seen = [0usize; 4];
    let mut bare = 0;
    for slot in 0..400 {
        let standing = stage.standing(7, slot, slot as f64 * SCENE_SECONDS, NIGHT, &[]);
        let onStage = |drawing: Drawing| standing.iter().any(|placed| is(placed, drawing));
        let performing = performers
            .iter()
            .filter(|drawing| onStage(**drawing))
            .count();
        assert!(performing <= 1);
        bare += usize::from(performing == 0);
        for (count, drawing) in seen.iter_mut().zip([STARGAZER, WIZARD, TREE, OWL]) {
            *count += usize::from(onStage(drawing));
        }
        // Figures stand inside the picture, on the line, apart from one another.
        for (index, placed) in standing.iter().enumerate() {
            assert!(placed.left >= 2 && placed.left + placed.wide() <= 218);
            assert_eq!(placed.top + placed.drawing.height() as i64, 40);
            for other in &standing[index + 1..] {
                let apart = placed.left >= other.left + other.wide() + 4
                    || other.left >= placed.left + placed.wide() + 4;
                assert!(apart, "slot {slot}");
            }
        }
    }
    assert!(seen.iter().all(|count| *count > 8), "{seen:?}");
    assert!(bare > 20);
    // Another seed draws other lots, and the same seed the same ones.
    let cast = |seed: u64| -> Vec<usize> {
        (0..40)
            .map(|slot| stage.standing(seed, slot, 0.0, NIGHT, &[]).len())
            .collect()
    };
    assert_eq!(cast(7), cast(7));
    assert_ne!(cast(7), cast(8));
}
#[test]
fn aLowOrNarrowPictureLeavesOutTheFiguresThatDoNotFit() {
    // Eight rows of sky hold figures of at most four rows above the line.
    let low = at(110, 8, 0.0, 7);
    let cast: Vec<_> = (0..200)
        .flat_map(|slot| low.standing(7, slot, 0.0, NIGHT, &[]))
        .collect();
    assert!(cast.iter().any(|placed| is(placed, WIZARD)));
    assert!(cast.iter().all(|placed| placed.drawing.height() / 2 <= 5));
    assert_eq!((WIZARD.width() / 2, WIZARD.height() / 2), (4, 5));
    assert!(low.fits(RABBIT) && !low.fits(TREE));
    let narrow = at(40, 12, 0.0, 7);
    for slot in 0..200 {
        for placed in narrow.standing(7, slot, 0.0, NIGHT, &[]) {
            assert!(placed.left >= 2 && placed.left + placed.wide() <= 78);
        }
    }
}
#[test]
fn theRabbitEntersFromAnEdgeHopsToAPlaceBesideTheFiguresAndRests() {
    let (stage, slot) = sceneWhere(110, 19, |standing| standing.len() >= 2);
    let start = slot as f64 * SCENE_SECONDS;
    let standing = stage.standing(7, slot, start, NIGHT, &[]);
    let spans: Vec<(i64, i64)> = standing
        .iter()
        .map(|placed| (placed.left / 2, (placed.left + placed.wide()) / 2))
        .collect();
    let rabbit = |since: f64| stage.rabbit(Element::Rabbit, 7, slot, start + since, &spans);
    // It enters outside the picture.
    let first = rabbit(0.0);
    assert!(first.left + first.wide() <= 0 || first.left >= 220);
    // In the first seconds it moves and leaves the ground in its leaps.
    let lefts: Vec<i64> = (0..40)
        .map(|tenth| rabbit(f64::from(tenth) * 0.1).left)
        .collect();
    assert!(lefts.windows(2).filter(|pair| pair[0] != pair[1]).count() > 10);
    assert!((0..40).any(|tenth| is(&rabbit(f64::from(tenth) * 0.1), RABBIT_LEAPING)));
    // The last seconds of each cycle it rests in one place, on whole cells, beside the figures.
    for cycle in 0..60 {
        let rests: Vec<Placed> = (0..40)
            .map(|tenth| {
                rabbit(
                    f64::from(cycle) * RABBIT_CYCLE + RABBIT_CYCLE - 4.5 + f64::from(tenth) * 0.1,
                )
            })
            .collect();
        let place = rests[0].left;
        assert!(
            rests
                .iter()
                .all(|rest| rest.left == place && !is(rest, RABBIT_LEAPING))
        );
        assert!(place % 2 == 0 && place >= 2 && place + RABBIT.width() as i64 <= 218);
        for (left, right) in &spans {
            assert!(
                place / 2 + ((RABBIT.width() / 2) as i64) < *left || place / 2 > *right,
                "cycle {cycle}"
            );
        }
        // An ear twitches during the rest.
        if cycle == 0 {
            let long: Vec<Placed> = (0..100)
                .map(|tenth| rabbit(RABBIT_CYCLE - 10.0 + f64::from(tenth) * 0.1))
                .collect();
            assert!(long.iter().any(|rest| is(rest, RABBIT_TWITCHING)));
            assert!(long.iter().any(|rest| is(rest, RABBIT)));
        }
    }
    // It turns to face the way it goes.
    let turned = (0..60)
        .filter(|cycle| rabbit(f64::from(*cycle) * RABBIT_CYCLE + 1.0).mirrored)
        .count();
    assert!(turned > 5 && turned < 55);
}
#[test]
fn cloudsDriftInTheUpperHalfOfTheSky() {
    let stage = at(110, 19, 0.0, 7);
    let slot = (0..200)
        .find(|slot| stage.drifting(7, *slot, 0.0, NIGHT).len() == 2)
        .expect("A stretch of time with two clouds");
    let start = slot as f64 * SCENE_SECONDS;
    let (now, later) = (
        stage.drifting(7, slot, start, NIGHT),
        stage.drifting(7, slot, start + 60.0, NIGHT),
    );
    for (cloud, moved) in now.iter().zip(&later) {
        assert_eq!(cloud.top, moved.top);
        assert!(cloud.top >= 2 && (cloud.top + cloud.drawing.height() as i64) / 2 <= 10);
        // A minute carries a cloud between six and seventeen cells, the way the wind blows.
        let carried = (moved.left - cloud.left).rem_euclid((110 + cloud.wide() / 2) * 2);
        let carried = carried.min((110 + cloud.wide() / 2) * 2 - carried);
        assert!((12..=34).contains(&carried), "{carried}");
    }
    assert!((0..200).any(|slot| stage.drifting(7, slot, 0.0, NIGHT).is_empty()));
}
#[test]
fn theStageCoversTheSkyBehindItAndLeavesTheRestAsItIs() {
    let (sky, star, gold) = ([20, 28, 84], '⠂', [238, 198, 96]);
    let (_, slot) = sceneWhere(110, 19, |standing| {
        standing.iter().any(|placed| is(placed, TREE))
    });
    let start = slot as f64 * SCENE_SECONDS;
    let without: Vec<_> = Element::ALL
        .into_iter()
        .filter(|element| *element != Element::Tree)
        .collect();
    let stage = Stage::at(110, 19, start, 7, NIGHT, &without, NO_EMPTY);
    let tree = stage
        .standing(7, slot, start, NIGHT, &[])
        .into_iter()
        .find(|placed| is(placed, TREE))
        .unwrap();
    let column = (tree.left / 2) as usize;
    // The middle of the crown is the green of the tree, dimmed by the night.
    let green = [70, 160, 90];
    let crown = stage.over(column + 4, 15, star, gold, sky, true);
    assert_eq!(crown.0, ' ');
    assert_eq!(crown.1, crown.2);
    assert!(crown.2[1] > crown.2[0] + 30 && crown.2[1] > crown.2[2] + 30);
    assert!(light(crown.2) > light(sky) && light(crown.2) < light(green));
    // With 256 colours the crown is the green itself, which has its own entry.
    let coarse = stage.over(column + 4, 15, star, gold, sky, false);
    assert_eq!((coarse.2, entry(coarse.2)), (green, 71));
    // The crown's edge is a quarter of green over the sky.
    let edge = stage.over(column, 15, star, gold, sky, true);
    assert_eq!(edge.0, '▗');
    assert!([(edge.1, edge.2), (edge.2, edge.1)].contains(&(sky, crown.2)));
    // By day the crown is lighter and as green.
    let day = [74, 112, 196];
    let byDay = stage.over(column + 4, 15, ' ', day, day, true);
    assert!(light(byDay.2) > light(crown.2) + 60);
    assert!(byDay.2[1] > byDay.2[0] + 30 && byDay.2[1] > byDay.2[2] + 30);
    // The trunk stands on the line: the line stays and its ground is the brown of the trunk.
    let foot = stage.over(column + 6, 19, '▁', [232, 232, 238], sky, true);
    assert_eq!((foot.0, foot.1), ('▁', [232, 232, 238]));
    assert!(foot.2[0] > foot.2[1] && foot.2[1] > foot.2[2]);
    let beside = stage.over(column + 4, 19, '▁', [232, 232, 238], sky, true);
    assert_eq!(beside, ('▁', [232, 232, 238], sky));
    // Every cell of a stage that is empty at this moment is the sky's own.
    let untouched = (0..110 * 20)
        .filter(|cell| stage.figures[*cell] == 0 && stage.clouds[*cell] == 0)
        .count();
    assert!(untouched > 110 * 20 / 2);
    let far = (0..110)
        .find(|column| {
            stage.figures[110 * 18 + column] == 0 && stage.clouds[110 * 18 + column] == 0
        })
        .unwrap();
    assert_eq!(
        stage.over(far, 18, star, gold, sky, true),
        (star, gold, sky)
    );
    // A cloud is lighter than the sky behind it and hides its stars.
    let cloudy = (0..2000)
        .map(|slot| at(110, 19, slot as f64 * SCENE_SECONDS, 7))
        .find_map(|stage| {
            let open = |cell: &usize| stage.clouds[*cell] == 15 && stage.figures[*cell] == 0;
            (0..110 * 19).find(open).map(|cell| (stage, cell))
        })
        .expect("A stretch of time with a cloud");
    let (cloudy, cell) = cloudy;
    let veil = cloudy.over(cell % 110, cell / 110, star, gold, sky, true);
    assert_eq!(veil.0, ' ');
    assert!(light(veil.2) > light(sky));
    // The lit quarters of the Moon behind the edge of a figure stay where the figure does not stand.
    let moon = stage.over(column, 15, '█', [255, 240, 204], sky, true);
    assert_eq!(moon.0, '▗');
    assert!(moon.1 == [255, 240, 204] || moon.2 == [255, 240, 204]);
}
#[test]
fn oneWonderOfTheSkyAtMostIsThereAndItMoves() {
    let stage = at(110, 19, 0.0, 7);
    let without = [Element::Whale, Element::HotAirBalloon];
    let kind = |placed: &Placed| {
        [ISLAND, UFO]
            .iter()
            .position(|drawing| is(placed, *drawing))
            .unwrap_or(2)
    };
    let mut seen = [0usize; 3];
    let mut slots = [0i64; 3];
    for slot in 0..400 {
        // Ten seconds into the stretch of time the dragon is in its first crossing.
        if let Some(wonder) =
            stage.wonder(7, slot, slot as f64 * SCENE_SECONDS + 10.0, NIGHT, &without)
        {
            seen[kind(&wonder)] += 1;
            slots[kind(&wonder)] = slot;
            // A wonder is in the upper part of the sky.
            assert!(wonder.top >= 1 && wonder.top + wonder.drawing.height() as i64 <= 24);
        }
    }
    assert!(seen.iter().all(|count| *count > 20), "{seen:?}");
    assert!(seen.iter().sum::<usize>() < 250);
    let places = |slot: i64, seconds: &[f64]| -> Vec<(i64, i64)> {
        seconds
            .iter()
            .map(|second| {
                let wonder = stage.wonder(
                    7,
                    slot,
                    slot as f64 * SCENE_SECONDS + second,
                    NIGHT,
                    &without,
                );
                wonder.map_or((i64::MIN, i64::MIN), |wonder| (wonder.left, wonder.top))
            })
            .collect()
    };
    // The island stays over one place and rises and sinks a pixel.
    let island = places(slots[0], &[0.0, 2.25, 4.5, 6.75]);
    assert!(island.iter().all(|place| place.0 == island[0].0));
    assert_eq!(island[1].1 - island[3].1, 2);
    // The UFO comes in from an edge, hovers, and glides to another place.
    let ufo = places(slots[1], &[0.0, 1.0, 3.5, 11.9, 13.0, 15.5]);
    let ufoWidth = UFO.width() as i64;
    assert!(ufo[0].0 == -ufoWidth || ufo[0].0 == 220);
    assert!((2..=196).contains(&ufo[2].0));
    assert!((ufo[3].0 - ufo[2].0).abs() <= 1);
    assert_ne!(ufo[5].0, ufo[2].0);
    assert!((ufo[4].0 - ufo[2].0).abs() < (ufo[5].0 - ufo[2].0).abs());
    // The dragon crosses the sky beating its wings, and is away until its next crossing.
    let start = slots[2] as f64 * SCENE_SECONDS;
    let dragon = |second: f64| stage.wonder(7, slots[2], start + second, NIGHT, &without);
    let (early, late) = (dragon(1.0).unwrap(), dragon(39.0).unwrap());
    assert_eq!(
        (late.left - early.left).signum(),
        if early.mirrored { -1 } else { 1 }
    );
    assert!((late.left - early.left).abs() > 200);
    assert!(is(&dragon(0.1).unwrap(), DRAGON[0]));
    assert!(is(&dragon(0.5).unwrap(), DRAGON[1]));
    // It flies level, by whole cells, and of its drawing the wing alone moves.
    assert_eq!((early.top, early.left % 2), (late.top, 0));
    for frame in &DRAGON[1..] {
        for (row, first) in frame.rows.iter().zip(DRAGON[0].rows) {
            assert_eq!(row[34..], first[34..]);
        }
    }
    assert!(dragon(41.0).is_none());
    assert!(dragon(DRAGON_EVERY + 1.0).is_some());
}
#[test]
fn theRainbowStandsInTheDaylightAloneBehindTheFigures() {
    let (sky, line) = ([74, 112, 196], [232, 232, 238]);
    let night = |slot: i64| at(110, 19, slot as f64 * SCENE_SECONDS, 7);
    assert!((0..200).all(|slot| night(slot).rainbow.iter().all(|bands| *bands == [0; 4])));
    let without: Vec<_> = Element::ALL
        .into_iter()
        .filter(|element| *element != Element::Rainbow)
        .collect();
    let day = |slot: i64| {
        Stage::at(
            110,
            19,
            slot as f64 * SCENE_SECONDS,
            7,
            SUNLIT,
            &without,
            NO_EMPTY,
        )
    };
    let arched = |stage: &Stage| stage.rainbow.iter().any(|bands| *bands != [0; 4]);
    let days = (0..200).filter(|slot| arched(&day(*slot))).count();
    assert!((7..30).contains(&days), "{days}");
    // Both ends of the arch fit inside a narrow sky wherever it is cast.
    for slot in 0..200 {
        let stage = Stage::at(
            40,
            19,
            slot as f64 * SCENE_SECONDS,
            7,
            SUNLIT,
            &without,
            NO_EMPTY,
        );
        for row in stage.rainbow.as_chunks::<40>().0 {
            assert_eq!(row[0], [0; 4]);
            assert_eq!(row[39], [0; 4]);
        }
    }
    // A rainbow by itself: its feet are on the line and its top is under the top of the sky.
    let mut stage = Stage::empty(110, 19);
    stage.arch(55.0, stage.radius());
    let banded = |row: usize| {
        (0..110)
            .filter(|column| stage.rainbow[row * 110 + column] != [0; 4])
            .count()
    };
    assert_eq!(banded(0), 0);
    assert!(banded(4) > 10 && banded(18) >= 4 && banded(18) <= 12);
    assert!(
        stage.rainbow[19 * 110..]
            .iter()
            .all(|bands| *bands == [0; 4])
    );
    // The outer band is the first; inside the arch the sky is as it was.
    let outer = (0..110)
        .find(|column| stage.rainbow[18 * 110 + column] != [0; 4])
        .unwrap();
    assert!(stage.rainbow[18 * 110 + outer].contains(&1));
    assert_eq!(stage.over(55, 18, ' ', sky, sky, true), (' ', sky, sky));
    // A cell of the rainbow shows bands over the sky: one, or a block of two.
    let ofBands = |colour: Colour| {
        let band = |band: &Colour| {
            [BAND_SHARE, BAND_EDGE_SHARE]
                .into_iter()
                .any(|share| colour == mix(sky, *band, share))
        };
        colour == sky || BANDS.iter().any(band)
    };
    let cells: Vec<_> = (0..110)
        .map(|column| stage.over(column, 18, ' ', sky, sky, true))
        .filter(|cell| cell.1 != sky || cell.2 != sky)
        .collect();
    assert!(cells.len() >= 4);
    assert!(cells.iter().all(|cell| ofBands(cell.1) && ofBands(cell.2)));
    // The 256 colours show each band by its own entry.
    let coarse = stage.over(outer + 1, 18, ' ', sky, sky, false);
    assert!(bandEntry(coarse.1).is_some() || bandEntry(coarse.2).is_some());
    assert_eq!(bandEntry(sky), None);
    // The line under the rainbow is the line.
    assert_eq!(
        stage.over(outer, 19, '▁', line, sky, true),
        ('▁', line, sky)
    );
    // A figure in front of the rainbow covers it.
    stage.lay(&stage.stood(TREE, outer as f64 / 110.0, false), true);
    let hidden = (0..110 * 19)
        .find(|cell| stage.figures[*cell] == 15 && stage.rainbow[*cell] != [0; 4])
        .expect("A cell of the tree before the rainbow");
    let covered = stage.over(hidden % 110, hidden / 110, ' ', sky, sky, true);
    assert!(covered.1 == covered.2 && !ofBands(covered.2));
}
#[test]
fn anElementThatIsKeptAwayIsNeverOnTheStage() {
    let without = [
        Element::Tree,
        Element::Wizard,
        Element::Dragon,
        Element::Whale,
        Element::HotAirBalloon,
    ];
    let stage = at(110, 19, 0.0, 7);
    let mut performing = 0;
    for slot in 0..400 {
        let moment = slot as f64 * SCENE_SECONDS + 10.0;
        let standing = stage.standing(7, slot, moment, NIGHT, &without);
        for kept in [TREE, WIZARD] {
            assert!(standing.iter().all(|placed| !is(placed, kept)));
        }
        let performers = [STARGAZER];
        performing += usize::from(
            standing
                .iter()
                .any(|placed| performers.iter().any(|drawing| is(placed, *drawing))),
        );
        if let Some(wonder) = stage.wonder(7, slot, moment, NIGHT, &without) {
            assert!(is(&wonder, ISLAND) || is(&wonder, UFO));
        }
    }
    // The performer that remains takes the turns of the one kept away.
    assert!(performing > 120);
    // With every element kept away the stage is empty, by day and at Christmas as well.
    let festive = Time {
        hours: Hours::Day,
        sunAltitude: 12.0,
        festivals: Festivals::only(Festival::Christmas),
    };
    for slot in 0..200 {
        let moment = slot as f64 * SCENE_SECONDS + 10.0;
        let bare = Stage::at(110, 19, moment, 7, festive, &Element::ALL, NO_EMPTY);
        assert!(
            bare.figures
                .iter()
                .chain(&bare.clouds)
                .all(|quarters| *quarters == 0)
        );
        assert!(bare.rainbow.iter().all(|bands| *bands == [0; 4]));
    }
}
#[test]
fn everyElementHasANameAndAPictureOfItself() {
    for (index, element) in Element::ALL.into_iter().enumerate() {
        assert_eq!(element as usize, index);
        assert_eq!(Element::named(element.name()), Some(element));
        let picture = preview(element, true);
        let (line, sky) = picture.split_last().unwrap();
        assert!(line.iter().all(|cell| cell.glyph == '▁'));
        assert!(sky.iter().all(|row| row.len() == line.len()));
        // Something of the element shows in front of the plain sky.
        let plain = sky[0][0].ground;
        let shown = sky
            .iter()
            .flatten()
            .filter(|cell| cell.ground != plain || cell.fore != plain);
        assert!(shown.count() > 3, "{}", element.name());
        // What stands on the line darkens the ground of the line under it.
        let footed = line.iter().any(|cell| cell.ground != plain);
        assert_eq!(footed, element.stands(), "{}", element.name());
    }
    assert_eq!(Element::named("moon"), None);
    // The rainbow is shown before the sky of the day; in 256 colours by the entries of its bands.
    let coarse = preview(Element::Rainbow, false);
    assert!(
        coarse
            .iter()
            .flatten()
            .any(|cell| bandEntry(cell.fore).is_some())
    );
}
#[test]
fn theCloudPreviewStaysVisibleInTheIndexedPalette() {
    let picture = preview(Element::Cloud, false);
    let backdrop = entry(picture[0][0].ground);
    let sky = &picture[..picture.len() - 1];
    assert!(sky.iter().flatten().any(|cell| {
        entry(cell.ground) != backdrop || (cell.glyph != ' ' && entry(cell.fore) != backdrop)
    }));
}
#[test]
fn theLightsOfAFigureKeepTheirColourAndTheirQuarters() {
    let sky = [20, 28, 84];
    let mut stage = Stage::empty(40, 12);
    let owl = stage.stood(OWL, 0.5, false);
    stage.lay(&owl, true);
    let (column, row) = ((owl.left / 2) as usize, (owl.top / 2) as usize);
    // An eye is one quarter of a cell of the owl's head, in the crown of the tree.
    let eye = stage.over(column + 6, row + 3, ' ', sky, sky, true);
    assert!(['▝', '▙'].contains(&eye.0));
    let (lit, head) = if eye.0 == '▝' {
        (eye.1, eye.2)
    } else {
        (eye.2, eye.1)
    };
    assert_eq!(lit, GOLD);
    assert!(head[0] > head[2] && light(head) < light(GOLD));
    // With its eyes shut the owl shows no gold.
    let mut shut = Stage::empty(40, 12);
    shut.lay(&shut.stood(OWL_BLINKING, 0.5, false), true);
    for cell in 0..40 * 13 {
        let shown = shut.over(cell % 40, cell / 40, ' ', sky, sky, true);
        assert!(shown.1 != GOLD && shown.2 != GOLD);
    }
    // A candle-coloured lamp on the rim keeps its ink against both skies.
    let mut flying = Stage::empty(40, 12);
    flying.lay(
        &Placed {
            drawing: UFO,
            left: 8,
            top: 4,
            mirrored: false,
        },
        true,
    );
    let candle = [227, 191, 132];
    for sky in [sky, [74, 112, 196]] {
        let lamp = flying.over(7, 5, ' ', sky, sky, true);
        assert!(lamp.1 == candle || lamp.2 == candle, "{lamp:?}");
    }
    // A light among three other colours of a cell is one of the two the cell shows.
    let mixed = reduced([[200, 0, 0], [0, 200, 0], [0, 200, 0], GOLD], 0b1000);
    assert!(mixed.1 == GOLD || mixed.2 == GOLD);
}
#[test]
fn theFiguresHaveTheirOwnColoursDimmerByNight() {
    let (night, day) = ([20, 28, 84], [74, 112, 196]);
    let mut stage = Stage::empty(40, 12);
    let sleigh = Placed {
        drawing: SLEIGH_STRETCHED,
        left: 4,
        top: 4,
        mirrored: false,
    };
    stage.lay(&sleigh, true);
    // The side of the sleigh has a red panel under the seat.
    let red = [153, 99, 97];
    let (byNight, byDay) = (
        stage.over(6, 5, ' ', night, night, true),
        stage.over(6, 5, ' ', day, day, true),
    );
    for side in [byNight, byDay] {
        assert_eq!((side.0, side.1), (' ', side.2));
        assert!(side.2[0] > side.2[1] + 20 && side.2[0] > side.2[2] + 20);
    }
    assert!(light(byDay.2) > light(byNight.2) + 40);
    assert!(byNight.2[0] < red[0]);
    // With 256 colours the red is the red itself, by its own entry.
    let coarse = stage.over(6, 5, ' ', night, night, false);
    assert_eq!((coarse.2, entry(coarse.2)), (red, 131));
    // Each colour of the drawings has an entry of its own, apart from those of the rainbow.
    for (index, tone) in TONES.iter().enumerate() {
        assert_eq!(entry(tone.colour), tone.entry);
        assert_eq!(bandEntry(tone.colour), None);
        let twice = |other: &Tone| other.pixel == tone.pixel || other.colour == tone.colour;
        assert!(!TONES[..index].iter().any(twice));
    }
}
#[test]
fn christmasIsTheTwentyFourthAndTheTwentyFifthOfDecemberWhereTheObserverIs() {
    let christmas = |moment: f64, longitude: f64| {
        Festivals::at(moment, 0.0, longitude).has(Festival::Christmas)
    };
    // Noon of 25 December 2026 at Greenwich.
    let noon = 1_798_200_000.0;
    assert_eq!(date(noon), (2026, 12, 25));
    assert!(christmas(noon, 0.0));
    assert!(christmas(noon - 86_400.0, 0.0));
    assert!(!christmas(noon - 2.0 * 86_400.0, 0.0));
    assert!(!christmas(noon + 86_400.0, 0.0));
    // An hour before midnight on the 23rd it is the 24th two hours to the east.
    assert!(!christmas(1_798_066_800.0, 0.0));
    assert!(christmas(1_798_066_800.0, 30.0));
    // Half an hour past midnight on the 26th it is the 25th an hour to the west.
    assert!(!christmas(1_798_245_000.0, 0.0));
    assert!(christmas(1_798_245_000.0, -15.0));
    // The 6th of December 2026, and the leap day of 2028 with the day after it.
    assert_eq!(date(1_796_551_200.0), (2026, 12, 6));
    assert_eq!(Festivals::at(1_796_551_200.0, 0.0, 0.0), Festivals::EMPTY);
    assert_eq!(date(1_835_438_400.0), (2028, 2, 29));
    assert_eq!(date(1_835_524_800.0), (2028, 3, 1));
    // The first second of 24 December 2027.
    assert!(christmas(1_829_606_400.0, 0.0));
    assert!(!christmas(1_829_606_399.0, 0.0));
    // The time the stage is told: the part of the day by the Sun, and the festival.
    assert_eq!(Hours::of(20.0), Hours::Day);
    assert_eq!(Hours::of(6.5), Hours::Day);
    assert_eq!(Hours::of(3.0), Hours::Twilight);
    assert_eq!(Hours::of(-11.0), Hours::Twilight);
    assert_eq!(Hours::of(-13.0), Hours::Night);
    assert_eq!(Time::at(noon, -30.0, 0.0), YULE);
    assert_eq!(Time::at(noon + 86_400.0, -30.0, 0.0), NIGHT);
}
#[test]
fn thePartOfTheDayGivesEachElementItsChance() {
    let stage = at(110, 19, 0.0, 7);
    let twilight = Time {
        hours: Hours::Twilight,
        sunAltitude: -6.0,
        festivals: Festivals::default(),
    };
    // How often each performer stands on the line in a thousand stretches of a time.
    let cast = |time: Time| -> Vec<usize> {
        PERFORMERS
            .iter()
            .map(|performer| {
                let drawing = performer.drawings()[0];
                (0..1000)
                    .filter(|slot| {
                        let standing = stage.standing(7, *slot, 0.0, time, &[]);
                        standing.iter().any(|placed| is(placed, drawing))
                    })
                    .count()
            })
            .collect()
    };
    let (byDay, atDusk, byNight) = (cast(SUNLIT), cast(twilight), cast(NIGHT));
    // The stargazer is the first of the performers: away by day, the more frequent by night.
    assert_eq!(byDay[0], 0);
    assert!(atDusk[0] > 80);
    assert!(byNight.iter().all(|count| *count <= byNight[0]));
    // The wizard is the second: the one performer of the day.
    assert!(byDay[1] > 200);
    // The counts follow the chances the list of elements tells.
    for (time, counts) in [(SUNLIT, &byDay), (twilight, &atDusk), (NIGHT, &byNight)] {
        for (performer, count) in PERFORMERS.iter().zip(counts) {
            // A performer that would touch another figure is left out, so it stands a little less often.
            let chance = performer.chance(time, &[]) * 1000.0;
            assert!(
                (*count as f64) < chance + 50.0 && (*count as f64) > chance * 0.6 - 20.0,
                "{} {count} of {chance}",
                performer.name()
            );
        }
        let all: f64 = PERFORMERS
            .iter()
            .map(|performer| performer.chance(time, &[]))
            .sum();
        assert!((all - 0.5).abs() < 1e-9);
    }
    // The owl sits in the tree by night alone; the rainbow has a chance by day alone.
    let owls = |time: Time| {
        (0..1000)
            .filter(|slot| {
                let standing = stage.standing(7, *slot, 0.0, time, &[]);
                standing
                    .iter()
                    .any(|placed| is(placed, OWL) || is(placed, OWL_BLINKING))
            })
            .count()
    };
    assert!(owls(NIGHT) > 200);
    assert_eq!(owls(SUNLIT) + owls(twilight), 0);
    // It is there when the tree is, and never without it.
    let nightly = Element::Tree.chance(NIGHT, &[]) * 0.7;
    assert!((Element::Owl.chance(NIGHT, &[]) - nightly).abs() < 1e-9);
    assert_eq!(Element::Owl.chance(NIGHT, &[Element::Tree]), 0.0);
    assert_eq!(Element::Rainbow.chance(NIGHT, &[]), 0.0);
    assert_eq!(Element::Rainbow.chance(twilight, &[]), 0.0);
    assert_eq!(Element::Rainbow.chance(SUNLIT, &[]), 0.08);
    // An element kept away has no chance, and leaves its share to the others of its kind.
    let without = [Element::Stargazer];
    assert_eq!(Element::Stargazer.chance(NIGHT, &without), 0.0);
    assert!(Element::Wizard.chance(NIGHT, &without) > Element::Wizard.chance(NIGHT, &[]));
    // A festival element has its chance on the days of its festival; there it takes the place of
    // the tree, or of the wonders of the sky.
    assert_eq!(Element::Santa.chance(NIGHT, &[]), 0.0);
    assert_eq!(Element::Santa.chance(YULE, &[]), 1.0);
    assert_eq!(Element::ChristmasTree.chance(YULE, &[]), 1.0);
    assert_eq!(Element::Tree.chance(YULE, &[]), 0.0);
    assert_eq!(Element::Dragon.chance(YULE, &[]), 0.0);
    assert_eq!(Element::Tree.chance(YULE, &[Element::ChristmasTree]), 0.65);
    assert!(Element::Dragon.chance(YULE, &[Element::Santa]) > 0.1);
    // Every element is cast by the table or by a festival.
    for element in Element::ALL {
        let cast = Hours::ALL
            .iter()
            .any(|hours| CASTING[element as usize][*hours as usize] > 0.0);
        assert_ne!(cast, element.festival().is_some(), "{}", element.name());
    }
}
#[test]
fn atChristmasTheChristmasTreeStandsAndTheSleighCrossesTheSky() {
    let stage = at(110, 19, 0.0, 7);
    let sleigh = |placed: &Placed| is(placed, SLEIGH_STRETCHED) || is(placed, SLEIGH_GATHERED);
    for slot in 0..200 {
        let start = slot as f64 * SCENE_SECONDS;
        let standing = stage.standing(7, slot, start, YULE, &[]);
        assert!(standing.iter().any(|placed| is(placed, CHRISTMAS_TREE)));
        assert!(standing.iter().all(|placed| !is(placed, TREE)));
        let early = stage.wonder(7, slot, start + 1.0, YULE, &[]).unwrap();
        let late = stage.wonder(7, slot, start + 29.0, YULE, &[]).unwrap();
        assert!(sleigh(&early) && sleigh(&late));
        assert_eq!(
            (late.left - early.left).signum(),
            if early.mirrored { -1 } else { 1 }
        );
        assert!(stage.wonder(7, slot, start + 45.0, YULE, &[]).is_none());
        // On another day neither is there.
        let plain = stage.standing(7, slot, start, NIGHT, &[]);
        assert!(plain.iter().all(|placed| !is(placed, CHRISTMAS_TREE)));
        let other = stage.wonder(7, slot, start + 1.0, NIGHT, &[]);
        assert!(other.iter().all(|placed| !sleigh(placed)));
    }
    // The reindeer gallop: the two drawings take turns.
    let frame = |second: f64| stage.wonder(7, 0, second, YULE, &[]).unwrap();
    assert!(is(&frame(0.1), SLEIGH_STRETCHED) && is(&frame(0.4), SLEIGH_GATHERED));
    // Kept away, they leave the stage to the tree and the wonders of other days.
    let without = [Element::ChristmasTree, Element::Santa];
    let mut trees = 0;
    for slot in 0..200 {
        let start = slot as f64 * SCENE_SECONDS;
        let standing = stage.standing(7, slot, start, YULE, &without);
        assert!(standing.iter().all(|placed| !is(placed, CHRISTMAS_TREE)));
        // By night the tree may have the owl in it.
        let tree = |placed: &Placed| [TREE, OWL, OWL_BLINKING].contains(&placed.drawing);
        trees += usize::from(standing.iter().any(tree));
        let wonder = stage.wonder(7, slot, start + 1.0, YULE, &without);
        assert!(wonder.iter().all(|placed| !sleigh(placed)));
    }
    assert!(trees > 80);
    // The whole stage of a Christmas night shows the tree in its colours.
    let whole = Stage::at(110, 19, 1.0, 7, YULE, &[], NO_EMPTY);
    assert!(whole.tones.iter().flatten().any(|tone| *tone != 0));
}

#[test]
fn theRestingRabbitSitsOnItsHaunchAndItsPawsWithSkyBetween() {
    assert_eq!((RABBIT.width() / 2, RABBIT.height() / 2), (5, 4));
    for fine in [true, false] {
        for element in [Element::Rabbit, Element::EasterRabbit] {
            let picture = preview(element, fine);
            // The rabbit is drawn in quarter blocks alone.
            let blocks = |cell: &Cell| cell.glyph == '▁' || QUARTERS.contains(&cell.glyph);
            assert!(picture.iter().flatten().all(blocks));
            let line = picture.last().unwrap();
            assert!(
                line.iter()
                    .all(|cell| cell.glyph == '▁' && cell.fore == LINE)
            );
            // On the line the haunch holds two cells and the paws one, with a cell of sky between.
            let fur = toned(1, NIGHT_SKY, fine);
            assert_eq!([line[3].ground, line[4].ground, line[6].ground], [fur; 3]);
            assert_eq!([line[2].ground, line[5].ground], [NIGHT_SKY; 2]);
            let belly = &picture[picture.len() - 2][5];
            assert_eq!((belly.glyph, belly.ground), (' ', fur));
        }
    }
}

#[test]
fn holidaysUseLocalDateAndTheOvernightFestivalsEndAtDawn() {
    let halloween = Time::at(1_793_448_000.0, 15.0, 0.0);
    assert!(halloween.festivals.has(Festival::Halloween));
    let before = Time::at(1_793_404_000.0, -30.0, 15.0);
    assert!(before.festivals.has(Festival::Halloween));
    for moment in [1_777_586_400.0, 1_777_608_000.0] {
        assert!(
            Time::at(moment, -6.0, 0.0)
                .festivals
                .has(Festival::Walpurgis)
        );
        assert!(
            !Time::at(moment, 6.0, 0.0)
                .festivals
                .has(Festival::Walpurgis)
        );
    }
    for moment in [1_798_758_000.0, 1_798_776_000.0] {
        assert!(
            Time::at(moment, -20.0, 0.0)
                .festivals
                .has(Festival::NewYear)
        );
        assert!(!Time::at(moment, 10.0, 0.0).festivals.has(Festival::NewYear));
    }
    assert_eq!(easter(2026), (4, 5));
    assert_eq!(easter(2027), (3, 28));
    assert_eq!(easter(2029), (4, 1));
    let overlap = Time::at(1_869_739_200.0, 20.0, 0.0);
    assert!(overlap.festivals.has(Festival::Easter) && overlap.festivals.has(Festival::AprilFools));
    assert_eq!(Element::EasterRabbit.chance(overlap, &[]), 1.0);
    assert_eq!(Element::Rabbit.chance(overlap, &[]), 0.0);
    assert_eq!(Element::Clown.chance(overlap, &[]), 1.0);
    assert_eq!(Element::Wizard.chance(overlap, &[]), 0.0);
}

#[test]
fn theWitchIsCastIndependentlyOfTheWondersAndFollowsTheFestivalChances() {
    let stage = Stage::empty(100, 18);
    let halloween = Time {
        hours: Hours::Night,
        sunAltitude: -30.0,
        festivals: Festivals::only(Festival::Halloween),
    };
    let walpurgis = Time {
        hours: Hours::Twilight,
        sunAltitude: -6.0,
        festivals: Festivals::only(Festival::Walpurgis),
    };
    let sampled = |time| {
        (0..2000)
            .filter(|slot| {
                stage
                    .witch(7, *slot, *slot as f64 * SCENE_SECONDS + 8.0, time, &[])
                    .is_some()
            })
            .count()
    };
    assert_eq!(Element::Witch.chance(halloween, &[]), 0.8);
    assert_eq!(Element::Witch.chance(walpurgis, &[]), 1.0);
    assert_eq!(Element::Witch.chance(NIGHT, &[]), 0.03);
    assert!((1510..1690).contains(&sampled(halloween)));
    assert!((30..100).contains(&sampled(NIGHT)));
    assert_eq!(sampled(walpurgis), 2000);
    assert_eq!(sampled(SUNLIT), 0);
    assert!(
        stage
            .witch(7, 0, 8.0, walpurgis, &[Element::Witch])
            .is_none()
    );
}

#[test]
fn halloweenUsesItsLandmarkAndRosters() {
    let hallows = Time {
        hours: Hours::Night,
        sunAltitude: -30.0,
        festivals: Festivals::only(Festival::Halloween),
    };
    assert_eq!(Element::PumpkinLantern.chance(hallows, &[]), 1.0);
    assert_eq!(Element::BlackCat.chance(hallows, &[]), 1.0);
    assert_eq!(Element::Cat.chance(hallows, &[]), 0.0);
    assert_eq!(Element::Dragon.chance(hallows, &[]), 0.0);
    assert_eq!(Element::Skeleton.chance(hallows, &[]), 0.4);
    assert_eq!(Element::Ghost.chance(NIGHT, &[]), 0.0);
    assert!(Element::Dragon.chance(hallows, &[Element::Bats, Element::Ghost]) > 0.0);
    let stage = Stage::empty(120, 20);
    let night = (0..100).map(|slot| stage.standing(7, slot, 10.0, hallows, &[]));
    assert!(
        night
            .clone()
            .all(|cast| cast.iter().any(|place| is(place, PUMPKIN_LANTERN)))
    );
    assert!(
        night
            .clone()
            .any(|cast| cast.iter().any(|place| is(place, BLACK_CAT)))
    );
    assert!(
        night
            .clone()
            .any(|cast| cast.iter().any(|place| is(place, SKELETON)))
    );
    assert!(
        night
            .into_iter()
            .any(|cast| cast.iter().any(|place| is(place, VAMPIRE)))
    );
}

#[test]
fn ordinaryRoundsAndHolidaysRespectTheObjectAllowance() {
    let stage = Stage::empty(180, 26);
    let holiday = |festival| Time {
        festivals: Festivals::only(festival),
        ..NIGHT
    };
    let season = [
        SUNLIT,
        NIGHT,
        YULE,
        holiday(Festival::NewYear),
        holiday(Festival::Walpurgis),
        holiday(Festival::Halloween),
    ];
    let mut ordinary = [0; 3];
    for slot in 0..800 {
        let moment = slot as f64 * SCENE_SECONDS + 12.0;
        for time in season {
            for maxObjects in 0..=2 {
                let limits = Limits {
                    maxObjects,
                    ..Limits::default()
                };
                let cast = stage.cast(7, slot, moment, time, &[], limits);
                assert!(cast.len() <= maxObjects as usize);
                if time == NIGHT && maxObjects == 2 {
                    ordinary[cast.len()] += 1;
                }
            }
        }
    }
    assert!(ordinary.iter().all(|count| *count >= 170), "{ordinary:?}");
}

#[test]
fn aFestivalWitchKeepsAPositiveSlotEvenWhenOrdinaryScenesAreAlwaysEmpty() {
    let stage = Stage::empty(120, 20);
    let night = Time {
        festivals: Festivals::only(Festival::Walpurgis),
        ..NIGHT
    };
    let limits = Limits {
        maxObjects: 1,
        emptyPercent: MAX_PERCENT,
    };
    for slot in 0..80 {
        let moment = slot as f64 * SCENE_SECONDS + 12.0;
        let cast = stage.cast(7, slot, moment, night, &[], limits);
        assert!(matches!(
            cast.as_slice(),
            [Candidate {
                priority: Priority::Witch,
                ..
            }]
        ));
        assert!(stage.cast(7, slot, moment, NIGHT, &[], limits).is_empty());
    }
}

#[test]
fn theRainbowIsARareCandidateOnlyWhenTheDaytimeSunIsLow() {
    let moment = 1_796_551_200.0;
    for altitude in [-4.0, 6.0, 30.01, 65.0] {
        assert_eq!(
            Element::Rainbow.chance(Time::at(moment, altitude, 0.0), &[]),
            0.0
        );
    }
    for altitude in [6.01, 18.0, 30.0] {
        assert_eq!(
            Element::Rainbow.chance(Time::at(moment, altitude, 0.0), &[]),
            0.08
        );
    }
}
#[test]
fn theWhaleKeepsItsFrontStillAndSwimsByWholeCells() {
    // Neighbouring frames share the front half of the body and most of their cells.
    // The four pixels of each cell of a drawing.
    let cells = |drawing: Drawing| -> Vec<[u8; 4]> {
        (0..drawing.height() / 2)
            .flat_map(|row| {
                (0..drawing.width() / 2).map(move |column| {
                    let pixel = |down: usize, across: usize| {
                        drawing.rows[row * 2 + down].as_bytes()[column * 2 + across]
                    };
                    [pixel(0, 0), pixel(0, 1), pixel(1, 0), pixel(1, 1)]
                })
            })
            .collect()
    };
    for pair in 0..WHALE.len() {
        let (one, next) = (WHALE[pair], WHALE[(pair + 1) % WHALE.len()]);
        assert_eq!((one.width(), one.height()), (next.width(), next.height()));
        for row in 0..one.height() {
            let (here, there) = (one.rows[row].as_bytes(), next.rows[row].as_bytes());
            assert_eq!(here[one.width() / 2..], there[one.width() / 2..]);
        }
        let changed = cells(one)
            .iter()
            .zip(cells(next))
            .filter(|(here, there)| **here != *there)
            .count();
        let body = cells(one).iter().filter(|cell| **cell != *b"....").count();
        assert!(changed * 4 < body, "{changed} of {body}");
    }
    // It crosses the sky on whole cells at one height, a frame after another.
    let stage = at(120, 19, 0.0, 7);
    let mut frames = std::collections::BTreeSet::new();
    let mut tops = std::collections::BTreeSet::new();
    for tenth in 0..600 {
        let placed = stage
            .flying(7, 0, f64::from(tenth) * 0.1, &WHALE_FLIGHT)
            .expect("The whale is in its first crossing");
        assert_eq!(placed.left % 2, 0);
        tops.insert(placed.top);
        frames.insert(WHALE.iter().position(|frame| is(&placed, *frame)).unwrap());
    }
    assert_eq!(tops.len(), 1);
    // The tail passes the same places on its way up and on its way down, so some frames are alike.
    let different = (0..WHALE.len())
        .filter(|index| WHALE.iter().position(|frame| *frame == WHALE[*index]) == Some(*index))
        .count();
    assert!(different > 4);
    assert_eq!(frames.len(), different);
    // A sky too low for the whale has none.
    assert!(
        at(120, 9, 0.0, 7)
            .flying(7, 0, 5.0, &WHALE_FLIGHT)
            .is_none()
    );
    // As the one wonder that is allowed, it is in a sky of fifteen rows in some stretches of time.
    let others = [
        Element::Island,
        Element::Ufo,
        Element::Dragon,
        Element::HotAirBalloon,
    ];
    let low = at(120, 15, 0.0, 7);
    let swimming = (0..200)
        .filter_map(|slot| low.wonder(7, slot, slot as f64 * SCENE_SECONDS + 5.0, NIGHT, &others))
        .filter(|placed| WHALE.contains(&placed.drawing))
        .count();
    assert!(swimming > 40, "{swimming}");
}
#[test]
fn theSailsOfTheWindmillTurnAndItsTowerStays() {
    let mill = |placed: &Placed| WINDMILL.contains(&placed.drawing);
    let (stage, slot) = sceneWhere(110, 19, |standing| standing.iter().any(mill));
    let start = slot as f64 * SCENE_SECONDS;
    // In a quarter turn each drawing has its time, in order, at one place.
    let shown: Vec<_> = (0..WINDMILL.len())
        .map(|beat| {
            let moment = start + (beat as f64 + 0.5) * WINDMILL_BEAT;
            let standing = stage.standing(7, slot, moment, NIGHT, &[]);
            standing.into_iter().find(mill).unwrap()
        })
        .collect();
    assert!(shown.iter().all(|placed| placed.left == shown[0].left));
    let frames: std::collections::BTreeSet<_> = shown
        .iter()
        .map(|placed| WINDMILL.iter().position(|frame| *frame == placed.drawing))
        .collect();
    assert_eq!(frames.len(), WINDMILL.len());
    // Under the reach of the sails the tower is the same in every drawing.
    for frame in &WINDMILL[1..] {
        assert_eq!(frame.rows[9..], WINDMILL[0].rows[9..]);
        assert_ne!(frame.rows[..9], WINDMILL[0].rows[..9]);
    }
    assert!(Element::Windmill.moves());
}
