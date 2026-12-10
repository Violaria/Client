//! The cast as the web console shows it: `web/src/features/stage/cast.json`
//! holds every figure with its drawings, its words and its chances, and the
//! numbers the page casts and colours by. The test below compares the file
//! with the cast of this source; run with `ARMILLARY_WRITE_CAST=1` it writes
//! the file first.
use super::*;
use serde_json::{Value, json};

const FILE: &str = "../web/src/features/stage/cast.json";
/// The seconds a figure of several shapes shows each of them on the page.
const SHAPE_SECONDS: f64 = 6.0;
/// The share of the day's sky in the sky the page shows for the twilight.
const TWILIGHT_SHARE: f32 = 0.45;
/// The size in cells of the sky the rainbow of the page stands in.
const RAINBOW_SKY: (usize, usize) = (64, 16);

/// The groups of which one member at most is on the stage, each with the
/// chance that none of it is.
const SLOTS: [(&[Element], f64); 6] = [
    (&PERFORMERS, PERFORMER_NONE),
    (&HALLOWEEN_PERFORMERS, HALLOWEEN_PERFORMER_NONE),
    (&WONDERS, WONDER_NONE),
    (&HALLOWEEN_WONDERS, WONDER_NONE),
    (&LANDMARKS, LANDMARK_NONE),
    (&COMPANIONS, COMPANION_NONE),
];
/// The lists of figures kept away for which the file states the chances, so
/// that the page's own reckoning is tested against this one.
const SAMPLES: [&[Element]; 6] = [
    &[],
    &[Element::Dragon],
    &[Element::Tree],
    &[Element::Stargazer, Element::Wizard],
    &[
        Element::Stargazer,
        Element::Lighthouse,
        Element::Cat,
        Element::Bats,
        Element::Skeleton,
        Element::Witch,
    ],
    &[
        Element::Windmill,
        Element::Tree,
        Element::Ufo,
        Element::Island,
        Element::Whale,
        Element::HotAirBalloon,
    ],
];

fn names(elements: &[Element]) -> Vec<&'static str> {
    elements.iter().map(|element| element.name()).collect()
}

/// The seconds the page shows each drawing of the element; none for a figure of one drawing.
fn seconds(element: Element) -> Vec<f64> {
    let count = element.drawings().len();
    match element {
        _ if count < 2 => vec![0.0; count],
        Element::Owl => vec![TWITCH_EVERY * 1.7 - TWITCH_SECONDS, TWITCH_SECONDS],
        Element::Rabbit | Element::EasterRabbit => {
            vec![TWITCH_EVERY - TWITCH_SECONDS, TWITCH_SECONDS, HOP_SECONDS]
        }
        Element::Fireworks => vec![FIREWORK_RISE, FIREWORK_CYCLE - FIREWORK_RISE],
        Element::Windmill => vec![WINDMILL_BEAT; count],
        element => match element.flight() {
            Some(flight) => vec![flight.beat; count],
            None => vec![SHAPE_SECONDS; count],
        },
    }
}

/// The rainbow as a drawing: its bands by quarters of cells, in the digits of the band tones.
fn rainbow() -> Value {
    let mut stage = Stage::empty(RAINBOW_SKY.0, RAINBOW_SKY.1);
    stage.arch(RAINBOW_SKY.0 as f64 / 2.0, stage.radius());
    let rows: Vec<String> = (0..stage.sky * 2)
        .map(|row| {
            (0..stage.columns * 2)
                .map(|column| {
                    let cell = stage.rainbow[row / 2 * stage.columns + column / 2];
                    match cell[row % 2 * 2 + column % 2] {
                        0 => '.',
                        band => char::from(b'0' + band),
                    }
                })
                .collect()
        })
        .collect();
    let drawn: Vec<&String> = rows
        .iter()
        .skip_while(|row| row.chars().all(|pixel| pixel == '.'))
        .collect();
    json!({"rows": drawn, "detailed": false, "seconds": 0.0})
}

fn figure(element: Element) -> Value {
    let slot = SLOTS
        .iter()
        .find(|(members, _)| members.contains(&element))
        .map(|(members, none)| json!({"members": names(members), "none": none}));
    let frames: Vec<Value> = if element == Element::Rainbow {
        vec![rainbow()]
    } else {
        element
            .drawings()
            .iter()
            .zip(seconds(element))
            .map(|(drawing, seconds)| {
                json!({"rows": drawing.rows, "detailed": drawing.detailed, "seconds": seconds})
            })
            .collect()
    };
    json!({
        "name": element.name(),
        "place": element.place(),
        "motion": element.motion(),
        "time": element.time(),
        "group": element.group(),
        "festival": element.festival().map(Festival::name),
        "weights": Hours::ALL.map(|hours| element.weight(element.stated(hours))),
        "slot": slot,
        "withoutTree": LANDMARKS.contains(&element),
        "withTree": element == Element::Owl,
        "frames": frames,
    })
}

fn sample(away: &[Element]) -> Value {
    let chances: serde_json::Map<String, Value> = Element::ALL
        .into_iter()
        .map(|element| (element.name().to_owned(), json!(element.chances(away))))
        .collect();
    let witch = |festival| {
        let time = Time {
            hours: Hours::Night,
            festivals: Festivals::only(festival),
            ..Time::default()
        };
        Element::Witch.chance(time, away)
    };
    json!({
        "without": names(away),
        "chances": chances,
        "witch": {"halloween": witch(Festival::Halloween), "walpurgis": witch(Festival::Walpurgis)},
    })
}

fn cast() -> Value {
    let mut tones: Vec<Value> = TONES
        .iter()
        .map(|tone| json!({"pixel": char::from(tone.pixel), "colour": tone.colour, "light": tone.light}))
        .collect();
    for (band, colour) in BANDS.iter().enumerate() {
        tones.push(
            json!({"pixel": char::from(b'1' + band as u8), "colour": colour, "light": false}),
        );
    }
    let limits = Limits::default();
    json!({
        "sceneSeconds": SCENE_SECONDS,
        "limits": {
            "maxObjects": limits.maxObjects,
            "emptyPercent": limits.emptyPercent,
            "mostObjects": MAX_SCENE_OBJECTS,
            "mostPercent": MAX_PERCENT,
        },
        "skies": {
            "day": DAY_SKY,
            "twilight": mix(NIGHT_SKY, DAY_SKY, TWILIGHT_SHARE),
            "night": NIGHT_SKY,
        },
        "line": LINE,
        "dimming": {"airShare": AIR_SHARE, "nightShare": NIGHT_SHARE, "lightFrom": LIGHT_FROM},
        "witch": {
            "halloween": HALLOWEEN_WITCH_CHANCE,
            "walpurgis": Element::Witch.weight(Time {
                festivals: Festivals::only(Festival::Walpurgis),
                ..Time::default()
            }),
        },
        "tree": Element::Tree.name(),
        "tones": tones,
        "figures": Element::ALL.map(figure),
        "samples": SAMPLES.map(sample),
    })
}

#[test]
fn theCastOfTheWebConsoleIsTheCastOfThisSource() {
    let text = format!("{}\n", serde_json::to_string_pretty(&cast()).unwrap());
    if std::env::var_os("ARMILLARY_WRITE_CAST").is_some() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(FILE);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, &text).unwrap();
        return;
    }
    assert!(
        include_str!("../../../web/src/features/stage/cast.json").replace("\r\n", "\n") == text,
        "{FILE} differs from the cast; run this test with ARMILLARY_WRITE_CAST=1"
    );
}

#[test]
fn everyPixelOfTheCastHasATone() {
    let cast = cast();
    let known: Vec<&str> = cast["tones"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tone| tone["pixel"].as_str().unwrap())
        .collect();
    let figures = cast["figures"].as_array().unwrap();
    assert_eq!(figures.len(), Element::ALL.len());
    for figure in figures {
        let frames = figure["frames"].as_array().unwrap();
        assert!(!frames.is_empty(), "{} has no drawing", figure["name"]);
        for frame in frames {
            for row in frame["rows"].as_array().unwrap() {
                let row = row.as_str().unwrap();
                assert!(
                    row.chars()
                        .all(|pixel| pixel == '.' || known.contains(&pixel.to_string().as_str())),
                    "{} has a pixel that is no tone",
                    figure["name"]
                );
            }
        }
    }
}
