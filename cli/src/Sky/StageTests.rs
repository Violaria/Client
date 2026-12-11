use super::*;

const GoldColour: Colour = [238, 198, 96];
const NoEmpty: Limits = Limits {
    MaxObjects: MaxSceneObjects,
    EmptyPercent: 0,
};
const NightTime: Time = Time {
    Hours: Hours::Night,
    SunAltitude: -30.0,
    Festivals: Festivals::Empty,
};
const Sunlit: Time = Time {
    Hours: Hours::Day,
    SunAltitude: 12.0,
    Festivals: Festivals::Empty,
};
/// A night of Christmas.
const Yule: Time = Time {
    Hours: Hours::Night,
    SunAltitude: -30.0,
    Festivals: Festivals::Only(Festival::Christmas),
};
fn Is(Placed: &Placed, Drawing: Drawing) -> bool {
    Placed.Drawing == Drawing
}
/// The stage of a night with every element allowed.
fn At(Columns: usize, Sky: usize, Moment: f64, Seed: u64) -> Stage {
    Stage::At(Columns, Sky, Moment, Seed, NightTime, &[], NoEmpty)
}
fn Light(Colour: Colour) -> u32 {
    Colour.iter().map(|Part| u32::from(*Part)).sum()
}
/// A stage with the lots of the first stretch of time in which `wanted` holds.
fn SceneWhere(Columns: usize, Sky: usize, Wanted: impl Fn(&[Placed]) -> bool) -> (Stage, i64) {
    let Stage = At(Columns, Sky, 0.0, 7);
    let Slot = (0..2000)
        .find(|Slot| Wanted(&Stage.Standing(7, *Slot, *Slot as f64 * SceneSeconds, NightTime, &[])))
        .expect("A stretch of time with these lots");
    (Stage, Slot)
}
#[test]
fn TheDrawingsAreWholeAndStandingOnesHaveWholeCellsForFeet() {
    let All = Element::All
        .into_iter()
        .flat_map(|Element| Element.Drawings());
    for Drawing in All {
        assert!(Drawing.Height() % 2 == 0 && Drawing.Width() % 2 == 0);
        assert!(Drawing.Rows.iter().all(|Row| Row.len() == Drawing.Width()));
        let Toned = |Pixel: u8| ToneTable.iter().any(|Tone| Tone.Pixel == Pixel);
        let Pixels = |Row: &str| Row.bytes().all(|Pixel| Pixel == b'.' || Toned(Pixel));
        assert!(Drawing.Rows.iter().all(|Row| Pixels(Row)));
    }
    let Footed = Element::All
        .into_iter()
        .filter(|Element| {
            Element.Stands() && !matches!(Element, Element::Rabbit | Element::EasterRabbit)
        })
        .flat_map(|Element| Element.Drawings());
    for Drawing in Footed {
        let Feet = Drawing.SampleRow(Drawing.Height() * 2 - 1).as_bytes();
        for Row in Drawing.Height() * 2 - 4..Drawing.Height() * 2 {
            assert_eq!(Drawing.SampleRow(Row).as_bytes(), Feet);
        }
        assert!(Feet.chunks(2).all(|Cell| Cell[0] == Cell[1]));
        assert!(Feet.iter().any(|Pixel| *Pixel != b'.'));
    }
}
#[test]
fn WhoStandsOnTheHorizonIsDrawnByLotAndOnePerformerAtMostIsThere() {
    let Stage = At(110, 19, 0.0, 7);
    let Performers = [StargazerDrawing, WizardDrawing];
    let mut Seen = [0usize; 4];
    let mut Bare = 0;
    for Slot in 0..400 {
        let Standing = Stage.Standing(7, Slot, Slot as f64 * SceneSeconds, NightTime, &[]);
        let OnStage = |Drawing: Drawing| Standing.iter().any(|Placed| Is(Placed, Drawing));
        let Performing = Performers
            .iter()
            .filter(|Drawing| OnStage(**Drawing))
            .count();
        assert!(Performing <= 1);
        Bare += usize::from(Performing == 0);
        for (Count, Drawing) in
            Seen.iter_mut()
                .zip([StargazerDrawing, WizardDrawing, TreeDrawing, OwlDrawing])
        {
            *Count += usize::from(OnStage(Drawing));
        }
        // Figures stand inside the picture, on the line, apart from one another.
        for (Index, Placed) in Standing.iter().enumerate() {
            assert!(Placed.Left >= 2 && Placed.Left + Placed.Wide() <= 218);
            assert_eq!(Placed.Top + Placed.Drawing.Height() as i64, 40);
            for Other in &Standing[Index + 1..] {
                let Apart = Placed.Left >= Other.Left + Other.Wide() + 4
                    || Other.Left >= Placed.Left + Placed.Wide() + 4;
                assert!(Apart, "slot {Slot}");
            }
        }
    }
    assert!(Seen.iter().all(|Count| *Count > 8), "{Seen:?}");
    assert!(Bare > 20);
    // Another seed draws other lots, and the same seed the same ones.
    let Cast = |Seed: u64| -> Vec<usize> {
        (0..40)
            .map(|Slot| Stage.Standing(Seed, Slot, 0.0, NightTime, &[]).len())
            .collect()
    };
    assert_eq!(Cast(7), Cast(7));
    assert_ne!(Cast(7), Cast(8));
}
#[test]
fn ALowOrNarrowPictureLeavesOutTheFiguresThatDoNotFit() {
    // Eight rows of sky hold figures of at most four rows above the line.
    let Low = At(110, 8, 0.0, 7);
    let Cast: Vec<_> = (0..200)
        .flat_map(|Slot| Low.Standing(7, Slot, 0.0, NightTime, &[]))
        .collect();
    assert!(Cast.iter().any(|Placed| Is(Placed, WizardDrawing)));
    assert!(Cast.iter().all(|Placed| Placed.Drawing.Height() / 2 <= 5));
    assert_eq!(
        (WizardDrawing.Width() / 2, WizardDrawing.Height() / 2),
        (4, 5)
    );
    assert!(Low.Fits(RabbitDrawing) && !Low.Fits(TreeDrawing));
    let Narrow = At(40, 12, 0.0, 7);
    for Slot in 0..200 {
        for Placed in Narrow.Standing(7, Slot, 0.0, NightTime, &[]) {
            assert!(Placed.Left >= 2 && Placed.Left + Placed.Wide() <= 78);
        }
    }
}
#[test]
fn TheRabbitEntersFromAnEdgeHopsToAPlaceBesideTheFiguresAndRests() {
    let (Stage, Slot) = SceneWhere(110, 19, |Standing| Standing.len() >= 2);
    let Start = Slot as f64 * SceneSeconds;
    let Standing = Stage.Standing(7, Slot, Start, NightTime, &[]);
    let Spans: Vec<(i64, i64)> = Standing
        .iter()
        .map(|Placed| (Placed.Left / 2, (Placed.Left + Placed.Wide()) / 2))
        .collect();
    let Rabbit = |Since: f64| Stage.Rabbit(Element::Rabbit, 7, Slot, Start + Since, &Spans);
    // It enters outside the picture.
    let First = Rabbit(0.0);
    assert!(First.Left + First.Wide() <= 0 || First.Left >= 220);
    // In the first seconds it moves and leaves the ground in its leaps.
    let Lefts: Vec<i64> = (0..40)
        .map(|Tenth| Rabbit(f64::from(Tenth) * 0.1).Left)
        .collect();
    assert!(Lefts.windows(2).filter(|Pair| Pair[0] != Pair[1]).count() > 10);
    assert!((0..40).any(|Tenth| Is(&Rabbit(f64::from(Tenth) * 0.1), RabbitLeapingDrawing)));
    // The last seconds of each cycle it rests in one place, on whole cells, beside the figures.
    for Cycle in 0..60 {
        let Rests: Vec<Placed> = (0..40)
            .map(|Tenth| {
                Rabbit(f64::from(Cycle) * RabbitCycle + RabbitCycle - 4.5 + f64::from(Tenth) * 0.1)
            })
            .collect();
        let Place = Rests[0].Left;
        assert!(
            Rests
                .iter()
                .all(|Rest| Rest.Left == Place && !Is(Rest, RabbitLeapingDrawing))
        );
        assert!(Place % 2 == 0 && Place >= 2 && Place + RabbitDrawing.Width() as i64 <= 218);
        for (Left, Right) in &Spans {
            assert!(
                Place / 2 + ((RabbitDrawing.Width() / 2) as i64) < *Left || Place / 2 > *Right,
                "cycle {Cycle}"
            );
        }
        // An ear twitches during the rest.
        if Cycle == 0 {
            let Long: Vec<Placed> = (0..100)
                .map(|Tenth| Rabbit(RabbitCycle - 10.0 + f64::from(Tenth) * 0.1))
                .collect();
            assert!(Long.iter().any(|Rest| Is(Rest, RabbitTwitchingDrawing)));
            assert!(Long.iter().any(|Rest| Is(Rest, RabbitDrawing)));
        }
    }
    // It turns to face the way it goes.
    let Turned = (0..60)
        .filter(|Cycle| Rabbit(f64::from(*Cycle) * RabbitCycle + 1.0).Mirrored)
        .count();
    assert!(Turned > 5 && Turned < 55);
}
#[test]
fn CloudsDriftInTheUpperHalfOfTheSky() {
    let Stage = At(110, 19, 0.0, 7);
    let Slot = (0..200)
        .find(|Slot| Stage.Drifting(7, *Slot, 0.0, NightTime).len() == 2)
        .expect("A stretch of time with two clouds");
    let Start = Slot as f64 * SceneSeconds;
    let (Now, Later) = (
        Stage.Drifting(7, Slot, Start, NightTime),
        Stage.Drifting(7, Slot, Start + 60.0, NightTime),
    );
    for (Cloud, Moved) in Now.iter().zip(&Later) {
        assert_eq!(Cloud.Top, Moved.Top);
        assert!(Cloud.Top >= 2 && (Cloud.Top + Cloud.Drawing.Height() as i64) / 2 <= 10);
        // A minute carries a cloud between six and seventeen cells, the way the wind blows.
        let Carried = (Moved.Left - Cloud.Left).rem_euclid((110 + Cloud.Wide() / 2) * 2);
        let Carried = Carried.min((110 + Cloud.Wide() / 2) * 2 - Carried);
        assert!((12..=34).contains(&Carried), "{Carried}");
    }
    assert!((0..200).any(|Slot| Stage.Drifting(7, Slot, 0.0, NightTime).is_empty()));
}
#[test]
fn TheStageCoversTheSkyBehindItAndLeavesTheRestAsItIs() {
    let (Sky, Star, Gold) = ([20, 28, 84], '⠂', [238, 198, 96]);
    let (_, Slot) = SceneWhere(110, 19, |Standing| {
        Standing.iter().any(|Placed| Is(Placed, TreeDrawing))
    });
    let Start = Slot as f64 * SceneSeconds;
    let Without: Vec<_> = Element::All
        .into_iter()
        .filter(|Element| *Element != Element::Tree)
        .collect();
    let Stage = Stage::At(110, 19, Start, 7, NightTime, &Without, NoEmpty);
    let Tree = Stage
        .Standing(7, Slot, Start, NightTime, &[])
        .into_iter()
        .find(|Placed| Is(Placed, TreeDrawing))
        .unwrap();
    let Column = (Tree.Left / 2) as usize;
    // The middle of the crown is the green of the tree, dimmed by the night.
    let Green = [70, 160, 90];
    let Crown = Stage.Over(Column + 4, 15, Star, Gold, Sky, true);
    assert_eq!(Crown.0, ' ');
    assert_eq!(Crown.1, Crown.2);
    assert!(Crown.2[1] > Crown.2[0] + 30 && Crown.2[1] > Crown.2[2] + 30);
    assert!(Light(Crown.2) > Light(Sky) && Light(Crown.2) < Light(Green));
    // With 256 colours the crown is the green itself, which has its own entry.
    let Coarse = Stage.Over(Column + 4, 15, Star, Gold, Sky, false);
    assert_eq!((Coarse.2, Entry(Coarse.2)), (Green, 71));
    // The crown's edge is a quarter of green over the sky.
    let Edge = Stage.Over(Column, 15, Star, Gold, Sky, true);
    assert_eq!(Edge.0, '▗');
    assert!([(Edge.1, Edge.2), (Edge.2, Edge.1)].contains(&(Sky, Crown.2)));
    // By day the crown is lighter and as green.
    let Day = [74, 112, 196];
    let ByDay = Stage.Over(Column + 4, 15, ' ', Day, Day, true);
    assert!(Light(ByDay.2) > Light(Crown.2) + 60);
    assert!(ByDay.2[1] > ByDay.2[0] + 30 && ByDay.2[1] > ByDay.2[2] + 30);
    // The trunk stands on the line: the line stays and its ground is the brown of the trunk.
    let Foot = Stage.Over(Column + 6, 19, '▁', [232, 232, 238], Sky, true);
    assert_eq!((Foot.0, Foot.1), ('▁', [232, 232, 238]));
    assert!(Foot.2[0] > Foot.2[1] && Foot.2[1] > Foot.2[2]);
    let Beside = Stage.Over(Column + 4, 19, '▁', [232, 232, 238], Sky, true);
    assert_eq!(Beside, ('▁', [232, 232, 238], Sky));
    // Every cell of a stage that is empty at this moment is the sky's own.
    let Untouched = (0..110 * 20)
        .filter(|Cell| Stage.Figures[*Cell] == 0 && Stage.Clouds[*Cell] == 0)
        .count();
    assert!(Untouched > 110 * 20 / 2);
    let Far = (0..110)
        .find(|Column| {
            Stage.Figures[110 * 18 + Column] == 0 && Stage.Clouds[110 * 18 + Column] == 0
        })
        .unwrap();
    assert_eq!(
        Stage.Over(Far, 18, Star, Gold, Sky, true),
        (Star, Gold, Sky)
    );
    // A cloud is lighter than the sky behind it and hides its stars.
    let Cloudy = (0..2000)
        .map(|Slot| At(110, 19, Slot as f64 * SceneSeconds, 7))
        .find_map(|Stage| {
            let Open = |Cell: &usize| Stage.Clouds[*Cell] == 15 && Stage.Figures[*Cell] == 0;
            (0..110 * 19).find(Open).map(|Cell| (Stage, Cell))
        })
        .expect("A stretch of time with a cloud");
    let (Cloudy, Cell) = Cloudy;
    let Veil = Cloudy.Over(Cell % 110, Cell / 110, Star, Gold, Sky, true);
    assert_eq!(Veil.0, ' ');
    assert!(Light(Veil.2) > Light(Sky));
    // The lit quarters of the Moon behind the edge of a figure stay where the figure does not stand.
    let Moon = Stage.Over(Column, 15, '█', [255, 240, 204], Sky, true);
    assert_eq!(Moon.0, '▗');
    assert!(Moon.1 == [255, 240, 204] || Moon.2 == [255, 240, 204]);
}
#[test]
fn OneWonderOfTheSkyAtMostIsThereAndItMoves() {
    let Stage = At(110, 19, 0.0, 7);
    let Without = [Element::Whale, Element::HotAirBalloon];
    let Kind = |Placed: &Placed| {
        [IslandDrawing, UfoDrawing]
            .iter()
            .position(|Drawing| Is(Placed, *Drawing))
            .unwrap_or(2)
    };
    let mut Seen = [0usize; 3];
    let mut Slots = [0i64; 3];
    for Slot in 0..400 {
        // Ten seconds into the stretch of time the dragon is in its first crossing.
        if let Some(Wonder) = Stage.Wonder(
            7,
            Slot,
            Slot as f64 * SceneSeconds + 10.0,
            NightTime,
            &Without,
        ) {
            Seen[Kind(&Wonder)] += 1;
            Slots[Kind(&Wonder)] = Slot;
            // A wonder is in the upper part of the sky.
            assert!(Wonder.Top >= 1 && Wonder.Top + Wonder.Drawing.Height() as i64 <= 24);
        }
    }
    assert!(Seen.iter().all(|Count| *Count > 20), "{Seen:?}");
    assert!(Seen.iter().sum::<usize>() < 250);
    let Places = |Slot: i64, Seconds: &[f64]| -> Vec<(i64, i64)> {
        Seconds
            .iter()
            .map(|Second| {
                let Wonder = Stage.Wonder(
                    7,
                    Slot,
                    Slot as f64 * SceneSeconds + Second,
                    NightTime,
                    &Without,
                );
                Wonder.map_or((i64::MIN, i64::MIN), |Wonder| (Wonder.Left, Wonder.Top))
            })
            .collect()
    };
    // The island stays over one place and rises and sinks a pixel.
    let Island = Places(Slots[0], &[0.0, 2.25, 4.5, 6.75]);
    assert!(Island.iter().all(|Place| Place.0 == Island[0].0));
    assert_eq!(Island[1].1 - Island[3].1, 2);
    // The UFO comes in from an edge, hovers, and glides to another place.
    let Ufo = Places(Slots[1], &[0.0, 1.0, 3.5, 11.9, 13.0, 15.5]);
    let UfoWidth = UfoDrawing.Width() as i64;
    assert!(Ufo[0].0 == -UfoWidth || Ufo[0].0 == 220);
    assert!((2..=196).contains(&Ufo[2].0));
    assert!((Ufo[3].0 - Ufo[2].0).abs() <= 1);
    assert_ne!(Ufo[5].0, Ufo[2].0);
    assert!((Ufo[4].0 - Ufo[2].0).abs() < (Ufo[5].0 - Ufo[2].0).abs());
    // The dragon crosses the sky beating its wings, and is away until its next crossing.
    let Start = Slots[2] as f64 * SceneSeconds;
    let Dragon = |Second: f64| Stage.Wonder(7, Slots[2], Start + Second, NightTime, &Without);
    let (Early, Late) = (Dragon(1.0).unwrap(), Dragon(39.0).unwrap());
    assert_eq!(
        (Late.Left - Early.Left).signum(),
        if Early.Mirrored { -1 } else { 1 }
    );
    assert!((Late.Left - Early.Left).abs() > 200);
    assert!(Is(&Dragon(0.1).unwrap(), DragonFrames[0]));
    assert!(Is(&Dragon(0.5).unwrap(), DragonFrames[1]));
    // It flies level, by whole cells, and of its drawing the wing alone moves.
    assert_eq!((Early.Top, Early.Left % 2), (Late.Top, 0));
    for Frame in &DragonFrames[1..] {
        for (Row, First) in Frame.Rows.iter().zip(DragonFrames[0].Rows) {
            assert_eq!(Row[34..], First[34..]);
        }
    }
    assert!(Dragon(41.0).is_none());
    assert!(Dragon(DragonEvery + 1.0).is_some());
}
#[test]
fn TheRainbowStandsInTheDaylightAloneBehindTheFigures() {
    let (Sky, Line) = ([74, 112, 196], [232, 232, 238]);
    let Night = |Slot: i64| At(110, 19, Slot as f64 * SceneSeconds, 7);
    assert!((0..200).all(|Slot| Night(Slot).Rainbow.iter().all(|Bands| *Bands == [0; 4])));
    let Without: Vec<_> = Element::All
        .into_iter()
        .filter(|Element| *Element != Element::Rainbow)
        .collect();
    let Day = |Slot: i64| {
        Stage::At(
            110,
            19,
            Slot as f64 * SceneSeconds,
            7,
            Sunlit,
            &Without,
            NoEmpty,
        )
    };
    let Arched = |Stage: &Stage| Stage.Rainbow.iter().any(|Bands| *Bands != [0; 4]);
    let Days = (0..200).filter(|Slot| Arched(&Day(*Slot))).count();
    assert!((7..30).contains(&Days), "{Days}");
    // Both ends of the arch fit inside a narrow sky wherever it is cast.
    for Slot in 0..200 {
        let Stage = Stage::At(
            40,
            19,
            Slot as f64 * SceneSeconds,
            7,
            Sunlit,
            &Without,
            NoEmpty,
        );
        for Row in Stage.Rainbow.as_chunks::<40>().0 {
            assert_eq!(Row[0], [0; 4]);
            assert_eq!(Row[39], [0; 4]);
        }
    }
    // A rainbow by itself: its feet are on the line and its top is under the top of the sky.
    let mut Stage = Stage::Empty(110, 19);
    Stage.Arch(55.0, Stage.Radius());
    let Banded = |Row: usize| {
        (0..110)
            .filter(|Column| Stage.Rainbow[Row * 110 + Column] != [0; 4])
            .count()
    };
    assert_eq!(Banded(0), 0);
    assert!(Banded(4) > 10 && Banded(18) >= 4 && Banded(18) <= 12);
    assert!(
        Stage.Rainbow[19 * 110..]
            .iter()
            .all(|Bands| *Bands == [0; 4])
    );
    // The outer band is the first; inside the arch the sky is as it was.
    let Outer = (0..110)
        .find(|Column| Stage.Rainbow[18 * 110 + Column] != [0; 4])
        .unwrap();
    assert!(Stage.Rainbow[18 * 110 + Outer].contains(&1));
    assert_eq!(Stage.Over(55, 18, ' ', Sky, Sky, true), (' ', Sky, Sky));
    // A cell of the rainbow shows bands over the sky: one, or a block of two.
    let OfBands = |Colour: Colour| {
        let Band = |Band: &Colour| {
            [BandShare, BandEdgeShare]
                .into_iter()
                .any(|Share| Colour == Mix(Sky, *Band, Share))
        };
        Colour == Sky || BandColours.iter().any(Band)
    };
    let Cells: Vec<_> = (0..110)
        .map(|Column| Stage.Over(Column, 18, ' ', Sky, Sky, true))
        .filter(|Cell| Cell.1 != Sky || Cell.2 != Sky)
        .collect();
    assert!(Cells.len() >= 4);
    assert!(Cells.iter().all(|Cell| OfBands(Cell.1) && OfBands(Cell.2)));
    // The 256 colours show each band by its own entry.
    let Coarse = Stage.Over(Outer + 1, 18, ' ', Sky, Sky, false);
    assert!(BandEntry(Coarse.1).is_some() || BandEntry(Coarse.2).is_some());
    assert_eq!(BandEntry(Sky), None);
    // The line under the rainbow is the line.
    assert_eq!(
        Stage.Over(Outer, 19, '▁', Line, Sky, true),
        ('▁', Line, Sky)
    );
    // A figure in front of the rainbow covers it.
    Stage.Lay(&Stage.Stood(TreeDrawing, Outer as f64 / 110.0, false), true);
    let Hidden = (0..110 * 19)
        .find(|Cell| Stage.Figures[*Cell] == 15 && Stage.Rainbow[*Cell] != [0; 4])
        .expect("A cell of the tree before the rainbow");
    let Covered = Stage.Over(Hidden % 110, Hidden / 110, ' ', Sky, Sky, true);
    assert!(Covered.1 == Covered.2 && !OfBands(Covered.2));
}
#[test]
fn AnElementThatIsKeptAwayIsNeverOnTheStage() {
    let Without = [
        Element::Tree,
        Element::Wizard,
        Element::Dragon,
        Element::Whale,
        Element::HotAirBalloon,
    ];
    let Stage = At(110, 19, 0.0, 7);
    let mut Performing = 0;
    for Slot in 0..400 {
        let Moment = Slot as f64 * SceneSeconds + 10.0;
        let Standing = Stage.Standing(7, Slot, Moment, NightTime, &Without);
        for Kept in [TreeDrawing, WizardDrawing] {
            assert!(Standing.iter().all(|Placed| !Is(Placed, Kept)));
        }
        let Performers = [StargazerDrawing];
        Performing += usize::from(
            Standing
                .iter()
                .any(|Placed| Performers.iter().any(|Drawing| Is(Placed, *Drawing))),
        );
        if let Some(Wonder) = Stage.Wonder(7, Slot, Moment, NightTime, &Without) {
            assert!(Is(&Wonder, IslandDrawing) || Is(&Wonder, UfoDrawing));
        }
    }
    // The performer that remains takes the turns of the one kept away.
    assert!(Performing > 120);
    // With every element kept away the stage is empty, by day and at Christmas as well.
    let Festive = Time {
        Hours: Hours::Day,
        SunAltitude: 12.0,
        Festivals: Festivals::Only(Festival::Christmas),
    };
    for Slot in 0..200 {
        let Moment = Slot as f64 * SceneSeconds + 10.0;
        let Bare = Stage::At(110, 19, Moment, 7, Festive, &Element::All, NoEmpty);
        assert!(
            Bare.Figures
                .iter()
                .chain(&Bare.Clouds)
                .all(|Quarters| *Quarters == 0)
        );
        assert!(Bare.Rainbow.iter().all(|Bands| *Bands == [0; 4]));
    }
}
#[test]
fn EveryElementHasANameAndAPictureOfItself() {
    for (Index, Element) in Element::All.into_iter().enumerate() {
        assert_eq!(Element as usize, Index);
        assert_eq!(Element::Named(Element.Name()), Some(Element));
        let Picture = Preview(Element, true);
        let (Line, Sky) = Picture.split_last().unwrap();
        assert!(Line.iter().all(|Cell| Cell.Glyph == '▁'));
        assert!(Sky.iter().all(|Row| Row.len() == Line.len()));
        // Something of the element shows in front of the plain sky.
        let Plain = Sky[0][0].Ground;
        let Shown = Sky
            .iter()
            .flatten()
            .filter(|Cell| Cell.Ground != Plain || Cell.Fore != Plain);
        assert!(Shown.count() > 3, "{}", Element.Name());
        // What stands on the line darkens the ground of the line under it.
        let Footed = Line.iter().any(|Cell| Cell.Ground != Plain);
        assert_eq!(Footed, Element.Stands(), "{}", Element.Name());
    }
    assert_eq!(Element::Named("moon"), None);
    // The rainbow is shown before the sky of the day; in 256 colours by the entries of its bands.
    let Coarse = Preview(Element::Rainbow, false);
    assert!(
        Coarse
            .iter()
            .flatten()
            .any(|Cell| BandEntry(Cell.Fore).is_some())
    );
}
#[test]
fn TheCloudPreviewStaysVisibleInTheIndexedPalette() {
    let Picture = Preview(Element::Cloud, false);
    let Backdrop = Entry(Picture[0][0].Ground);
    let Sky = &Picture[..Picture.len() - 1];
    assert!(Sky.iter().flatten().any(|Cell| {
        Entry(Cell.Ground) != Backdrop || (Cell.Glyph != ' ' && Entry(Cell.Fore) != Backdrop)
    }));
}
#[test]
fn TheLightsOfAFigureKeepTheirColourAndTheirQuarters() {
    let Sky = [20, 28, 84];
    let mut Stage = Stage::Empty(40, 12);
    let Owl = Stage.Stood(OwlDrawing, 0.5, false);
    Stage.Lay(&Owl, true);
    let (Column, Row) = ((Owl.Left / 2) as usize, (Owl.Top / 2) as usize);
    // An eye is one quarter of a cell of the owl's head, in the crown of the tree.
    let Eye = Stage.Over(Column + 6, Row + 3, ' ', Sky, Sky, true);
    assert!(['▝', '▙'].contains(&Eye.0));
    let (Lit, Head) = if Eye.0 == '▝' {
        (Eye.1, Eye.2)
    } else {
        (Eye.2, Eye.1)
    };
    assert_eq!(Lit, GoldColour);
    assert!(Head[0] > Head[2] && Light(Head) < Light(GoldColour));
    // With its eyes shut the owl shows no gold.
    let mut Shut = Stage::Empty(40, 12);
    Shut.Lay(&Shut.Stood(OwlBlinkingDrawing, 0.5, false), true);
    for Cell in 0..40 * 13 {
        let Shown = Shut.Over(Cell % 40, Cell / 40, ' ', Sky, Sky, true);
        assert!(Shown.1 != GoldColour && Shown.2 != GoldColour);
    }
    // A candle-coloured lamp on the rim keeps its ink against both skies.
    let mut Flying = Stage::Empty(40, 12);
    Flying.Lay(
        &Placed {
            Drawing: UfoDrawing,
            Left: 8,
            Top: 4,
            Mirrored: false,
        },
        true,
    );
    let Candle = [227, 191, 132];
    for Sky in [Sky, [74, 112, 196]] {
        let Lamp = Flying.Over(7, 5, ' ', Sky, Sky, true);
        assert!(Lamp.1 == Candle || Lamp.2 == Candle, "{Lamp:?}");
    }
    // A light among three other colours of a cell is one of the two the cell shows.
    let Mixed = Reduced([[200, 0, 0], [0, 200, 0], [0, 200, 0], GoldColour], 0b1000);
    assert!(Mixed.1 == GoldColour || Mixed.2 == GoldColour);
}
#[test]
fn TheFiguresHaveTheirOwnColoursDimmerByNight() {
    let (Night, Day) = ([20, 28, 84], [74, 112, 196]);
    let mut Stage = Stage::Empty(40, 12);
    let Sleigh = Placed {
        Drawing: SleighStretchedDrawing,
        Left: 4,
        Top: 4,
        Mirrored: false,
    };
    Stage.Lay(&Sleigh, true);
    // The side of the sleigh has a red panel under the seat.
    let Red = [153, 99, 97];
    let (ByNight, ByDay) = (
        Stage.Over(6, 5, ' ', Night, Night, true),
        Stage.Over(6, 5, ' ', Day, Day, true),
    );
    for Side in [ByNight, ByDay] {
        assert_eq!((Side.0, Side.1), (' ', Side.2));
        assert!(Side.2[0] > Side.2[1] + 20 && Side.2[0] > Side.2[2] + 20);
    }
    assert!(Light(ByDay.2) > Light(ByNight.2) + 40);
    assert!(ByNight.2[0] < Red[0]);
    // With 256 colours the red is the red itself, by its own entry.
    let Coarse = Stage.Over(6, 5, ' ', Night, Night, false);
    assert_eq!((Coarse.2, Entry(Coarse.2)), (Red, 131));
    // Each colour of the drawings has an entry of its own, apart from those of the rainbow.
    for (Index, Tone) in ToneTable.iter().enumerate() {
        assert_eq!(Entry(Tone.Colour), Tone.Entry);
        assert_eq!(BandEntry(Tone.Colour), None);
        let Twice = |Other: &Tone| Other.Pixel == Tone.Pixel || Other.Colour == Tone.Colour;
        assert!(!ToneTable[..Index].iter().any(Twice));
    }
}
#[test]
fn ChristmasIsTheTwentyFourthAndTheTwentyFifthOfDecemberWhereTheObserverIs() {
    let Christmas = |Moment: f64, Longitude: f64| {
        Festivals::At(Moment, 0.0, Longitude).Has(Festival::Christmas)
    };
    // Noon of 25 December 2026 at Greenwich.
    let Noon = 1_798_200_000.0;
    assert_eq!(Date(Noon), (2026, 12, 25));
    assert!(Christmas(Noon, 0.0));
    assert!(Christmas(Noon - 86_400.0, 0.0));
    assert!(!Christmas(Noon - 2.0 * 86_400.0, 0.0));
    assert!(!Christmas(Noon + 86_400.0, 0.0));
    // An hour before midnight on the 23rd it is the 24th two hours to the east.
    assert!(!Christmas(1_798_066_800.0, 0.0));
    assert!(Christmas(1_798_066_800.0, 30.0));
    // Half an hour past midnight on the 26th it is the 25th an hour to the west.
    assert!(!Christmas(1_798_245_000.0, 0.0));
    assert!(Christmas(1_798_245_000.0, -15.0));
    // The 6th of December 2026, and the leap day of 2028 with the day after it.
    assert_eq!(Date(1_796_551_200.0), (2026, 12, 6));
    assert_eq!(Festivals::At(1_796_551_200.0, 0.0, 0.0), Festivals::Empty);
    assert_eq!(Date(1_835_438_400.0), (2028, 2, 29));
    assert_eq!(Date(1_835_524_800.0), (2028, 3, 1));
    // The first second of 24 December 2027.
    assert!(Christmas(1_829_606_400.0, 0.0));
    assert!(!Christmas(1_829_606_399.0, 0.0));
    // The time the stage is told: the part of the day by the Sun, and the festival.
    assert_eq!(Hours::Of(20.0), Hours::Day);
    assert_eq!(Hours::Of(6.5), Hours::Day);
    assert_eq!(Hours::Of(3.0), Hours::Twilight);
    assert_eq!(Hours::Of(-11.0), Hours::Twilight);
    assert_eq!(Hours::Of(-13.0), Hours::Night);
    assert_eq!(Time::At(Noon, -30.0, 0.0), Yule);
    assert_eq!(Time::At(Noon + 86_400.0, -30.0, 0.0), NightTime);
}
#[test]
fn ThePartOfTheDayGivesEachElementItsChance() {
    let Stage = At(110, 19, 0.0, 7);
    let Twilight = Time {
        Hours: Hours::Twilight,
        SunAltitude: -6.0,
        Festivals: Festivals::default(),
    };
    // How often each performer stands on the line in a thousand stretches of a time.
    let Cast = |Time: Time| -> Vec<usize> {
        PerformerElements
            .iter()
            .map(|Performer| {
                let Drawing = Performer.Drawings()[0];
                (0..1000)
                    .filter(|Slot| {
                        let Standing = Stage.Standing(7, *Slot, 0.0, Time, &[]);
                        Standing.iter().any(|Placed| Is(Placed, Drawing))
                    })
                    .count()
            })
            .collect()
    };
    let (ByDay, AtDusk, ByNight) = (Cast(Sunlit), Cast(Twilight), Cast(NightTime));
    // The stargazer is the first of the performers: away by day, the more frequent by night.
    assert_eq!(ByDay[0], 0);
    assert!(AtDusk[0] > 80);
    assert!(ByNight.iter().all(|Count| *Count <= ByNight[0]));
    // The wizard is the second: the one performer of the day.
    assert!(ByDay[1] > 200);
    // The counts follow the chances the list of elements tells.
    for (Time, Counts) in [(Sunlit, &ByDay), (Twilight, &AtDusk), (NightTime, &ByNight)] {
        for (Performer, Count) in PerformerElements.iter().zip(Counts) {
            // A performer that would touch another figure is left out, so it stands a little less often.
            let Chance = Performer.Chance(Time, &[]) * 1000.0;
            assert!(
                (*Count as f64) < Chance + 50.0 && (*Count as f64) > Chance * 0.6 - 20.0,
                "{} {Count} of {Chance}",
                Performer.Name()
            );
        }
        let All: f64 = PerformerElements
            .iter()
            .map(|Performer| Performer.Chance(Time, &[]))
            .sum();
        assert!((All - 0.5).abs() < 1e-9);
    }
    // The owl sits in the tree by night alone; the rainbow has a chance by day alone.
    let Owls = |Time: Time| {
        (0..1000)
            .filter(|Slot| {
                let Standing = Stage.Standing(7, *Slot, 0.0, Time, &[]);
                Standing
                    .iter()
                    .any(|Placed| Is(Placed, OwlDrawing) || Is(Placed, OwlBlinkingDrawing))
            })
            .count()
    };
    assert!(Owls(NightTime) > 200);
    assert_eq!(Owls(Sunlit) + Owls(Twilight), 0);
    // It is there when the tree is, and never without it.
    let Nightly = Element::Tree.Chance(NightTime, &[]) * 0.7;
    assert!((Element::Owl.Chance(NightTime, &[]) - Nightly).abs() < 1e-9);
    assert_eq!(Element::Owl.Chance(NightTime, &[Element::Tree]), 0.0);
    assert_eq!(Element::Rainbow.Chance(NightTime, &[]), 0.0);
    assert_eq!(Element::Rainbow.Chance(Twilight, &[]), 0.0);
    assert_eq!(Element::Rainbow.Chance(Sunlit, &[]), 0.08);
    // An element kept away has no chance, and leaves its share to the others of its kind.
    let Without = [Element::Stargazer];
    assert_eq!(Element::Stargazer.Chance(NightTime, &Without), 0.0);
    assert!(Element::Wizard.Chance(NightTime, &Without) > Element::Wizard.Chance(NightTime, &[]));
    // A festival element has its chance on the days of its festival; there it takes the place of
    // the tree, or of the wonders of the sky.
    assert_eq!(Element::Santa.Chance(NightTime, &[]), 0.0);
    assert_eq!(Element::Santa.Chance(Yule, &[]), 1.0);
    assert_eq!(Element::ChristmasTree.Chance(Yule, &[]), 1.0);
    assert_eq!(Element::Tree.Chance(Yule, &[]), 0.0);
    assert_eq!(Element::Dragon.Chance(Yule, &[]), 0.0);
    assert_eq!(Element::Tree.Chance(Yule, &[Element::ChristmasTree]), 0.65);
    assert!(Element::Dragon.Chance(Yule, &[Element::Santa]) > 0.1);
    // Every element is cast by the table or by a festival.
    for Element in Element::All {
        let Cast = Hours::All
            .iter()
            .any(|Hours| Casting[Element as usize][*Hours as usize] > 0.0);
        assert_ne!(Cast, Element.Festival().is_some(), "{}", Element.Name());
    }
}
#[test]
fn AtChristmasTheChristmasTreeStandsAndTheSleighCrossesTheSky() {
    let Stage = At(110, 19, 0.0, 7);
    let Sleigh =
        |Placed: &Placed| Is(Placed, SleighStretchedDrawing) || Is(Placed, SleighGatheredDrawing);
    for Slot in 0..200 {
        let Start = Slot as f64 * SceneSeconds;
        let Standing = Stage.Standing(7, Slot, Start, Yule, &[]);
        assert!(
            Standing
                .iter()
                .any(|Placed| Is(Placed, ChristmasTreeDrawing))
        );
        assert!(Standing.iter().all(|Placed| !Is(Placed, TreeDrawing)));
        let Early = Stage.Wonder(7, Slot, Start + 1.0, Yule, &[]).unwrap();
        let Late = Stage.Wonder(7, Slot, Start + 29.0, Yule, &[]).unwrap();
        assert!(Sleigh(&Early) && Sleigh(&Late));
        assert_eq!(
            (Late.Left - Early.Left).signum(),
            if Early.Mirrored { -1 } else { 1 }
        );
        assert!(Stage.Wonder(7, Slot, Start + 45.0, Yule, &[]).is_none());
        // On another day neither is there.
        let Plain = Stage.Standing(7, Slot, Start, NightTime, &[]);
        assert!(Plain.iter().all(|Placed| !Is(Placed, ChristmasTreeDrawing)));
        let Other = Stage.Wonder(7, Slot, Start + 1.0, NightTime, &[]);
        assert!(Other.iter().all(|Placed| !Sleigh(Placed)));
    }
    // The reindeer gallop: the two drawings take turns.
    let Frame = |Second: f64| Stage.Wonder(7, 0, Second, Yule, &[]).unwrap();
    assert!(Is(&Frame(0.1), SleighStretchedDrawing) && Is(&Frame(0.4), SleighGatheredDrawing));
    // Kept away, they leave the stage to the tree and the wonders of other days.
    let Without = [Element::ChristmasTree, Element::Santa];
    let mut Trees = 0;
    for Slot in 0..200 {
        let Start = Slot as f64 * SceneSeconds;
        let Standing = Stage.Standing(7, Slot, Start, Yule, &Without);
        assert!(
            Standing
                .iter()
                .all(|Placed| !Is(Placed, ChristmasTreeDrawing))
        );
        // By night the tree may have the owl in it.
        let Tree = |Placed: &Placed| {
            [TreeDrawing, OwlDrawing, OwlBlinkingDrawing].contains(&Placed.Drawing)
        };
        Trees += usize::from(Standing.iter().any(Tree));
        let Wonder = Stage.Wonder(7, Slot, Start + 1.0, Yule, &Without);
        assert!(Wonder.iter().all(|Placed| !Sleigh(Placed)));
    }
    assert!(Trees > 80);
    // The whole stage of a Christmas night shows the tree in its colours.
    let Whole = Stage::At(110, 19, 1.0, 7, Yule, &[], NoEmpty);
    assert!(Whole.Tones.iter().flatten().any(|Tone| *Tone != 0));
}

#[test]
fn TheRestingRabbitSitsOnItsHaunchAndItsPawsWithSkyBetween() {
    assert_eq!(
        (RabbitDrawing.Width() / 2, RabbitDrawing.Height() / 2),
        (5, 4)
    );
    for Fine in [true, false] {
        for Element in [Element::Rabbit, Element::EasterRabbit] {
            let Picture = Preview(Element, Fine);
            // The rabbit is drawn in quarter blocks alone.
            let Blocks = |Cell: &Cell| Cell.Glyph == '▁' || QuarterMarks.contains(&Cell.Glyph);
            assert!(Picture.iter().flatten().all(Blocks));
            let Line = Picture.last().unwrap();
            assert!(
                Line.iter()
                    .all(|Cell| Cell.Glyph == '▁' && Cell.Fore == LineColour)
            );
            // On the line the haunch holds two cells and the paws one, with a cell of sky between.
            let Fur = Toned(1, NightSky, Fine);
            assert_eq!([Line[3].Ground, Line[4].Ground, Line[6].Ground], [Fur; 3]);
            assert_eq!([Line[2].Ground, Line[5].Ground], [NightSky; 2]);
            let Belly = &Picture[Picture.len() - 2][5];
            assert_eq!((Belly.Glyph, Belly.Ground), (' ', Fur));
        }
    }
}

#[test]
fn HolidaysUseLocalDateAndTheOvernightFestivalsEndAtDawn() {
    let Halloween = Time::At(1_793_448_000.0, 15.0, 0.0);
    assert!(Halloween.Festivals.Has(Festival::Halloween));
    let Before = Time::At(1_793_404_000.0, -30.0, 15.0);
    assert!(Before.Festivals.Has(Festival::Halloween));
    for Moment in [1_777_586_400.0, 1_777_608_000.0] {
        assert!(
            Time::At(Moment, -6.0, 0.0)
                .Festivals
                .Has(Festival::Walpurgis)
        );
        assert!(
            !Time::At(Moment, 6.0, 0.0)
                .Festivals
                .Has(Festival::Walpurgis)
        );
    }
    for Moment in [1_798_758_000.0, 1_798_776_000.0] {
        assert!(
            Time::At(Moment, -20.0, 0.0)
                .Festivals
                .Has(Festival::NewYear)
        );
        assert!(!Time::At(Moment, 10.0, 0.0).Festivals.Has(Festival::NewYear));
    }
    assert_eq!(Easter(2026), (4, 5));
    assert_eq!(Easter(2027), (3, 28));
    assert_eq!(Easter(2029), (4, 1));
    let Overlap = Time::At(1_869_739_200.0, 20.0, 0.0);
    assert!(Overlap.Festivals.Has(Festival::Easter) && Overlap.Festivals.Has(Festival::AprilFools));
    assert_eq!(Element::EasterRabbit.Chance(Overlap, &[]), 1.0);
    assert_eq!(Element::Rabbit.Chance(Overlap, &[]), 0.0);
    assert_eq!(Element::Clown.Chance(Overlap, &[]), 1.0);
    assert_eq!(Element::Wizard.Chance(Overlap, &[]), 0.0);
}

#[test]
fn TheWitchIsCastIndependentlyOfTheWondersAndFollowsTheFestivalChances() {
    let Stage = Stage::Empty(100, 18);
    let Halloween = Time {
        Hours: Hours::Night,
        SunAltitude: -30.0,
        Festivals: Festivals::Only(Festival::Halloween),
    };
    let Walpurgis = Time {
        Hours: Hours::Twilight,
        SunAltitude: -6.0,
        Festivals: Festivals::Only(Festival::Walpurgis),
    };
    let Sampled = |Time| {
        (0..2000)
            .filter(|Slot| {
                Stage
                    .Witch(7, *Slot, *Slot as f64 * SceneSeconds + 8.0, Time, &[])
                    .is_some()
            })
            .count()
    };
    assert_eq!(Element::Witch.Chance(Halloween, &[]), 0.8);
    assert_eq!(Element::Witch.Chance(Walpurgis, &[]), 1.0);
    assert_eq!(Element::Witch.Chance(NightTime, &[]), 0.03);
    assert!((1510..1690).contains(&Sampled(Halloween)));
    assert!((30..100).contains(&Sampled(NightTime)));
    assert_eq!(Sampled(Walpurgis), 2000);
    assert_eq!(Sampled(Sunlit), 0);
    assert!(
        Stage
            .Witch(7, 0, 8.0, Walpurgis, &[Element::Witch])
            .is_none()
    );
}

#[test]
fn HalloweenUsesItsLandmarkAndRosters() {
    let Hallows = Time {
        Hours: Hours::Night,
        SunAltitude: -30.0,
        Festivals: Festivals::Only(Festival::Halloween),
    };
    assert_eq!(Element::PumpkinLantern.Chance(Hallows, &[]), 1.0);
    assert_eq!(Element::BlackCat.Chance(Hallows, &[]), 1.0);
    assert_eq!(Element::Cat.Chance(Hallows, &[]), 0.0);
    assert_eq!(Element::Dragon.Chance(Hallows, &[]), 0.0);
    assert_eq!(Element::Skeleton.Chance(Hallows, &[]), 0.4);
    assert_eq!(Element::Ghost.Chance(NightTime, &[]), 0.0);
    assert!(Element::Dragon.Chance(Hallows, &[Element::Bats, Element::Ghost]) > 0.0);
    let Stage = Stage::Empty(120, 20);
    let Night = (0..100).map(|Slot| Stage.Standing(7, Slot, 10.0, Hallows, &[]));
    assert!(
        Night
            .clone()
            .all(|Cast| Cast.iter().any(|Place| Is(Place, PumpkinLanternDrawing)))
    );
    assert!(
        Night
            .clone()
            .any(|Cast| Cast.iter().any(|Place| Is(Place, BlackCatDrawing)))
    );
    assert!(
        Night
            .clone()
            .any(|Cast| Cast.iter().any(|Place| Is(Place, SkeletonDrawing)))
    );
    assert!(
        Night
            .into_iter()
            .any(|Cast| Cast.iter().any(|Place| Is(Place, VampireDrawing)))
    );
}

#[test]
fn OrdinaryRoundsAndHolidaysRespectTheObjectAllowance() {
    let Stage = Stage::Empty(180, 26);
    let Holiday = |Festival| Time {
        Festivals: Festivals::Only(Festival),
        ..NightTime
    };
    let Season = [
        Sunlit,
        NightTime,
        Yule,
        Holiday(Festival::NewYear),
        Holiday(Festival::Walpurgis),
        Holiday(Festival::Halloween),
    ];
    let mut Ordinary = [0; 3];
    for Slot in 0..800 {
        let Moment = Slot as f64 * SceneSeconds + 12.0;
        for Time in Season {
            for MaxObjects in 0..=2 {
                let Limits = Limits {
                    MaxObjects,
                    ..Limits::default()
                };
                let Cast = Stage.Cast(7, Slot, Moment, Time, &[], Limits);
                assert!(Cast.len() <= MaxObjects as usize);
                if Time == NightTime && MaxObjects == 2 {
                    Ordinary[Cast.len()] += 1;
                }
            }
        }
    }
    assert!(Ordinary.iter().all(|Count| *Count >= 170), "{Ordinary:?}");
}

#[test]
fn AFestivalWitchKeepsAPositiveSlotEvenWhenOrdinaryScenesAreAlwaysEmpty() {
    let Stage = Stage::Empty(120, 20);
    let Night = Time {
        Festivals: Festivals::Only(Festival::Walpurgis),
        ..NightTime
    };
    let Limits = Limits {
        MaxObjects: 1,
        EmptyPercent: MaxPercent,
    };
    for Slot in 0..80 {
        let Moment = Slot as f64 * SceneSeconds + 12.0;
        let Cast = Stage.Cast(7, Slot, Moment, Night, &[], Limits);
        assert!(matches!(
            Cast.as_slice(),
            [Candidate {
                Priority: Priority::Witch,
                ..
            }]
        ));
        assert!(
            Stage
                .Cast(7, Slot, Moment, NightTime, &[], Limits)
                .is_empty()
        );
    }
}

#[test]
fn TheRainbowIsARareCandidateOnlyWhenTheDaytimeSunIsLow() {
    let Moment = 1_796_551_200.0;
    for Altitude in [-4.0, 6.0, 30.01, 65.0] {
        assert_eq!(
            Element::Rainbow.Chance(Time::At(Moment, Altitude, 0.0), &[]),
            0.0
        );
    }
    for Altitude in [6.01, 18.0, 30.0] {
        assert_eq!(
            Element::Rainbow.Chance(Time::At(Moment, Altitude, 0.0), &[]),
            0.08
        );
    }
}
#[test]
fn TheWhaleKeepsItsFrontStillAndSwimsByWholeCells() {
    // Neighbouring frames share the front half of the body and most of their cells.
    // The four pixels of each cell of a drawing.
    let Cells = |Drawing: Drawing| -> Vec<[u8; 4]> {
        (0..Drawing.Height() / 2)
            .flat_map(|Row| {
                (0..Drawing.Width() / 2).map(move |Column| {
                    let Pixel = |Down: usize, Across: usize| {
                        Drawing.Rows[Row * 2 + Down].as_bytes()[Column * 2 + Across]
                    };
                    [Pixel(0, 0), Pixel(0, 1), Pixel(1, 0), Pixel(1, 1)]
                })
            })
            .collect()
    };
    for Pair in 0..WhaleFrames.len() {
        let (One, Next) = (
            WhaleFrames[Pair],
            WhaleFrames[(Pair + 1) % WhaleFrames.len()],
        );
        assert_eq!((One.Width(), One.Height()), (Next.Width(), Next.Height()));
        for Row in 0..One.Height() {
            let (Here, There) = (One.Rows[Row].as_bytes(), Next.Rows[Row].as_bytes());
            assert_eq!(Here[One.Width() / 2..], There[One.Width() / 2..]);
        }
        let Changed = Cells(One)
            .iter()
            .zip(Cells(Next))
            .filter(|(Here, There)| **Here != *There)
            .count();
        let Body = Cells(One).iter().filter(|Cell| **Cell != *b"....").count();
        assert!(Changed * 4 < Body, "{Changed} of {Body}");
    }
    // It crosses the sky on whole cells at one height, a frame after another.
    let Stage = At(120, 19, 0.0, 7);
    let mut Frames = std::collections::BTreeSet::new();
    let mut Tops = std::collections::BTreeSet::new();
    for Tenth in 0..600 {
        let Placed = Stage
            .Flying(7, 0, f64::from(Tenth) * 0.1, &WhaleFlight)
            .expect("The whale is in its first crossing");
        assert_eq!(Placed.Left % 2, 0);
        Tops.insert(Placed.Top);
        Frames.insert(
            WhaleFrames
                .iter()
                .position(|Frame| Is(&Placed, *Frame))
                .unwrap(),
        );
    }
    assert_eq!(Tops.len(), 1);
    // The tail passes the same places on its way up and on its way down, so some frames are alike.
    let Different = (0..WhaleFrames.len())
        .filter(|Index| {
            WhaleFrames
                .iter()
                .position(|Frame| *Frame == WhaleFrames[*Index])
                == Some(*Index)
        })
        .count();
    assert!(Different > 4);
    assert_eq!(Frames.len(), Different);
    // A sky too low for the whale has none.
    assert!(At(120, 9, 0.0, 7).Flying(7, 0, 5.0, &WhaleFlight).is_none());
    // As the one wonder that is allowed, it is in a sky of fifteen rows in some stretches of time.
    let Others = [
        Element::Island,
        Element::Ufo,
        Element::Dragon,
        Element::HotAirBalloon,
    ];
    let Low = At(120, 15, 0.0, 7);
    let Swimming = (0..200)
        .filter_map(|Slot| {
            Low.Wonder(
                7,
                Slot,
                Slot as f64 * SceneSeconds + 5.0,
                NightTime,
                &Others,
            )
        })
        .filter(|Placed| WhaleFrames.contains(&Placed.Drawing))
        .count();
    assert!(Swimming > 40, "{Swimming}");
}
#[test]
fn TheSailsOfTheWindmillTurnAndItsTowerStays() {
    let Mill = |Placed: &Placed| WindmillFrames.contains(&Placed.Drawing);
    let (Stage, Slot) = SceneWhere(110, 19, |Standing| Standing.iter().any(Mill));
    let Start = Slot as f64 * SceneSeconds;
    // In a quarter turn each drawing has its time, in order, at one place.
    let Shown: Vec<_> = (0..WindmillFrames.len())
        .map(|Beat| {
            let Moment = Start + (Beat as f64 + 0.5) * WindmillBeat;
            let Standing = Stage.Standing(7, Slot, Moment, NightTime, &[]);
            Standing.into_iter().find(Mill).unwrap()
        })
        .collect();
    assert!(Shown.iter().all(|Placed| Placed.Left == Shown[0].Left));
    let Frames: std::collections::BTreeSet<_> = Shown
        .iter()
        .map(|Placed| {
            WindmillFrames
                .iter()
                .position(|Frame| *Frame == Placed.Drawing)
        })
        .collect();
    assert_eq!(Frames.len(), WindmillFrames.len());
    // Under the reach of the sails the tower is the same in every drawing.
    for Frame in &WindmillFrames[1..] {
        assert_eq!(Frame.Rows[9..], WindmillFrames[0].Rows[9..]);
        assert_ne!(Frame.Rows[..9], WindmillFrames[0].Rows[..9]);
    }
    assert!(Element::Windmill.Moves());
}
