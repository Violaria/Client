//! The cast as the web console shows it: `web/src/features/stage/cast.json`
//! holds every figure with its drawings, its words and its chances, and the
//! numbers the page casts and colours by. The test below compares the file
//! with the cast of this source; run with `ARMILLARY_WRITE_CAST=1` it writes
//! the file first.
use super::*;
use serde_json::{Value, json};

const File: &str = "../web/src/features/stage/cast.json";
/// The seconds a figure of several shapes shows each of them on the page.
const ShapeSeconds: f64 = 6.0;
/// The share of the day's sky in the sky the page shows for the twilight.
const TwilightShare: f32 = 0.45;
/// The size in cells of the sky the rainbow of the page stands in.
const RainbowSky: (usize, usize) = (64, 16);

/// The groups of which one member at most is on the stage, each with the
/// chance that none of it is.
const Slots: [(&[Element], f64); 6] = [
    (&PerformerElements, NoPerformerShare),
    (&HalloweenPerformers, HalloweenPerformerNone),
    (&Wonders, WonderNone),
    (&HalloweenWonders, WonderNone),
    (&Landmarks, LandmarkNone),
    (&Companions, CompanionNone),
];
/// The lists of figures kept away for which the file states the chances, so
/// that the page's own reckoning is tested against this one.
const Samples: [&[Element]; 6] = [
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

fn Names(Elements: &[Element]) -> Vec<&'static str> {
    Elements.iter().map(|Element| Element.Name()).collect()
}

/// The seconds the page shows each drawing of the element; none for a figure of one drawing.
fn Seconds(Element: Element) -> Vec<f64> {
    let Count = Element.Drawings().len();
    match Element {
        _ if Count < 2 => vec![0.0; Count],
        Element::Owl => vec![TwitchEvery * 1.7 - TwitchSeconds, TwitchSeconds],
        Element::Rabbit | Element::EasterRabbit => {
            vec![TwitchEvery - TwitchSeconds, TwitchSeconds, HopSeconds]
        }
        Element::Fireworks => vec![FireworkRise, FireworkCycle - FireworkRise],
        Element::Windmill => vec![WindmillBeat; Count],
        Element => match Element.Flight() {
            Some(Flight) => vec![Flight.Beat; Count],
            None => vec![ShapeSeconds; Count],
        },
    }
}

/// The rainbow as a drawing: its bands by quarters of cells, in the digits of the band tones.
fn Rainbow() -> Value {
    let mut Stage = Stage::Empty(RainbowSky.0, RainbowSky.1);
    Stage.Arch(RainbowSky.0 as f64 / 2.0, Stage.Radius());
    let Rows: Vec<String> = (0..Stage.Sky * 2)
        .map(|Row| {
            (0..Stage.Columns * 2)
                .map(|Column| {
                    let Cell = Stage.Rainbow[Row / 2 * Stage.Columns + Column / 2];
                    match Cell[Row % 2 * 2 + Column % 2] {
                        0 => '.',
                        Band => char::from(b'0' + Band),
                    }
                })
                .collect()
        })
        .collect();
    let Drawn: Vec<&String> = Rows
        .iter()
        .skip_while(|Row| Row.chars().all(|Pixel| Pixel == '.'))
        .collect();
    json!({"Rows": Drawn, "Detailed": false, "Seconds": 0.0})
}

fn Figure(Element: Element) -> Value {
    let Slot = Slots
        .iter()
        .find(|(Members, _)| Members.contains(&Element))
        .map(|(Members, Empty)| json!({"Members": Names(Members), "None": Empty}));
    let Frames: Vec<Value> = if Element == Element::Rainbow {
        vec![Rainbow()]
    } else {
        Element
            .Drawings()
            .iter()
            .zip(Seconds(Element))
            .map(|(Drawing, Seconds)| {
                json!({"Rows": Drawing.Rows, "Detailed": Drawing.Detailed, "Seconds": Seconds})
            })
            .collect()
    };
    json!({
        "Name": Element.Name(),
        "Place": Element.Place(),
        "Motion": Element.Motion(),
        "Time": Element.Time(),
        "Group": Element.Group(),
        "Festival": Element.Festival().map(Festival::Name),
        "Weights": Hours::All.map(|Hours| Element.Weight(Element.Stated(Hours))),
        "Slot": Slot,
        "WithoutTree": Landmarks.contains(&Element),
        "WithTree": Element == Element::Owl,
        "Frames": Frames,
    })
}

fn Sample(Away: &[Element]) -> Value {
    let Chances: serde_json::Map<String, Value> = Element::All
        .into_iter()
        .map(|Element| (Element.Name().to_owned(), json!(Element.Chances(Away))))
        .collect();
    let Witch = |Festival| {
        let Time = Time {
            Hours: Hours::Night,
            Festivals: Festivals::Only(Festival),
            ..Time::default()
        };
        Element::Witch.Chance(Time, Away)
    };
    json!({
        "Without": Names(Away),
        "Chances": Chances,
        "Witch": {"Halloween": Witch(Festival::Halloween), "Walpurgis": Witch(Festival::Walpurgis)},
    })
}

fn Cast() -> Value {
    let mut Tones: Vec<Value> = ToneTable
        .iter()
        .map(|Tone| json!({"Pixel": char::from(Tone.Pixel), "Colour": Tone.Colour, "Light": Tone.Light}))
        .collect();
    for (Band, Colour) in BandColours.iter().enumerate() {
        Tones.push(
            json!({"Pixel": char::from(b'1' + Band as u8), "Colour": Colour, "Light": false}),
        );
    }
    let Limits = Limits::default();
    json!({
        "SceneSeconds": SceneSeconds,
        "Limits": {
            "MaxObjects": Limits.MaxObjects,
            "EmptyPercent": Limits.EmptyPercent,
            "MostObjects": MaxSceneObjects,
            "MostPercent": MaxPercent,
        },
        "Skies": {
            "Day": DaySky,
            "Twilight": Mix(NightSky, DaySky, TwilightShare),
            "Night": NightSky,
        },
        "Line": LineColour,
        "Dimming": {"AirShare": AirShare, "NightShare": NightShare, "LightFrom": LightFrom},
        "Witch": {
            "Halloween": HalloweenWitchChance,
            "Walpurgis": Element::Witch.Weight(Time {
                Festivals: Festivals::Only(Festival::Walpurgis),
                ..Time::default()
            }),
        },
        "Tree": Element::Tree.Name(),
        "Tones": Tones,
        "Figures": Element::All.map(Figure),
        "Samples": Samples.map(Sample),
    })
}

#[test]
fn TheCastOfTheWebConsoleIsTheCastOfThisSource() {
    let Text = format!("{}\n", serde_json::to_string_pretty(&Cast()).unwrap());
    if std::env::var_os("ARMILLARY_WRITE_CAST").is_some() {
        let Path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(File);
        std::fs::create_dir_all(Path.parent().unwrap()).unwrap();
        std::fs::write(Path, &Text).unwrap();
        return;
    }
    assert!(
        serde_json::from_str::<Value>(include_str!("../../../web/src/features/stage/cast.json"))
            .unwrap()
            == serde_json::from_str::<Value>(&Text).unwrap(),
        "{File} differs from the cast; run this test with ARMILLARY_WRITE_CAST=1"
    );
}

#[test]
fn EveryPixelOfTheCastHasATone() {
    let Cast = Cast();
    let Known: Vec<&str> = Cast["Tones"]
        .as_array()
        .unwrap()
        .iter()
        .map(|Tone| Tone["Pixel"].as_str().unwrap())
        .collect();
    let Figures = Cast["Figures"].as_array().unwrap();
    assert_eq!(Figures.len(), Element::All.len());
    for Figure in Figures {
        let Frames = Figure["Frames"].as_array().unwrap();
        assert!(!Frames.is_empty(), "{} has no drawing", Figure["Name"]);
        for Frame in Frames {
            for Row in Frame["Rows"].as_array().unwrap() {
                let Row = Row.as_str().unwrap();
                assert!(
                    Row.chars()
                        .all(|Pixel| Pixel == '.' || Known.contains(&Pixel.to_string().as_str())),
                    "{} has a pixel that is no tone",
                    Figure["Name"]
                );
            }
        }
    }
}
