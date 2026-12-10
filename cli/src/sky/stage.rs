//! The stage in front of the sky clock: figures in their own colours that
//! stand on the horizon line, and clouds and wonders in the sky. The stage is a layer of its own:
//! it is laid over a finished picture of the sky cell by cell and knows
//! nothing of how that picture was made. Who is on the stage is drawn by lot
//! for each stretch of time; the rabbit, the clouds, the wonders of the sky
//! and the owl's eyes move.
use super::drawings::*;
use crate::canvas::{Cell, Colour, QUARTERS, braille, dotBit, mix};
use serde::{Deserialize, Serialize};

/// The silver white of the clouds.
const SILVER: Colour = [232, 232, 238];
/// A figure takes this share of the air behind it. By night it keeps this
/// share of its light, and all of it under air as light as `LIGHT_FROM`.
const AIR_SHARE: f32 = 0.12;
const NIGHT_SHARE: f32 = 0.62;
const LIGHT_FROM: f32 = 130.0;
/// The share of silver white in a cloud, in the dark and in the light of the air.
const CLOUD_SHARES: (f32, f32) = (0.14, 0.55);
const CLOUD_EDGE_SHARE: f32 = 0.76;
/// A blue-grey for a cloud whose normal tint takes the same palette entry as the sky.
const INDEXED_CLOUD: (Colour, u8) = ([95, 95, 135], 60);
/// A figure is no higher than this share of the sky.
const HEIGHT_MOST: f64 = 0.6;
/// Seconds one drawing of lots lasts.
pub const SCENE_SECONDS: f64 = 1800.0;
pub const MAX_SCENE_OBJECTS: u64 = 2;
pub const MAX_PERCENT: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Limits {
    pub maxObjects: u64,
    pub emptyPercent: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            maxObjects: MAX_SCENE_OBJECTS,
            emptyPercent: 33,
        }
    }
}

impl Limits {
    pub fn valid(self) -> bool {
        self.maxObjects <= MAX_SCENE_OBJECTS && self.emptyPercent <= MAX_PERCENT
    }

    pub fn isDefault(&self) -> bool {
        *self == Self::default()
    }
}
/// The rabbit: seconds between two resting places, cells and seconds of one
/// hop, and the seconds it rests at least.
const RABBIT_CYCLE: f64 = 18.0;
const HOP_CELLS: f64 = 3.0;
const HOP_SECONDS: f64 = 0.5;
const REST_LEAST: f64 = 5.0;
/// Seconds between two twitches of an ear or blinks of an eye, and how long one lasts.
const TWITCH_EVERY: f64 = 4.0;
const TWITCH_SECONDS: f64 = 0.3;
/// Cells a cloud drifts in a second: the slowest and the fastest.
const DRIFT: (f64, f64) = (0.10, 0.28);
/// The floating island rises and sinks one pixel in these seconds.
const ISLAND_BOB_SECONDS: f64 = 9.0;
/// The seconds a drawing of the windmill stays: four of them make a quarter turn of the sails.
const WINDMILL_BEAT: f64 = 0.8;
/// The UFO: seconds between two places it hovers at, seconds of the glide
/// between them, and seconds of one sway while it hovers.
const UFO_CYCLE: f64 = 12.0;
const UFO_GLIDE: f64 = 3.5;
const UFO_SWAY_SECONDS: f64 = 2.4;
/// The dragon: seconds from one crossing of the sky to the next, seconds of a
/// crossing and seconds a place of its wing stays. A wing beat of the other
/// fliers, and one rise and fall of their flight.
const DRAGON_EVERY: f64 = 90.0;
const DRAGON_CROSSING: f64 = 40.0;
const WING_BEAT: f64 = 0.45;
const DRAGON_SWELL: f64 = 6.0;
/// The sleigh at Christmas: the same, with the seconds of half a gallop.
const SLEIGH_EVERY: f64 = 60.0;
const SLEIGH_CROSSING: f64 = 30.0;
const GALLOP: f64 = 0.3;
const SLEIGH_SWELL: f64 = 8.0;
/// The bands of the rainbow from the outer one inward, and their share in the air behind.
const BANDS: [Colour; 5] = [
    [238, 92, 84],
    [244, 200, 88],
    [112, 200, 128],
    [96, 150, 240],
    [150, 110, 220],
];
const BAND_SHARE: f32 = 0.7;
const BAND_EDGE_SHARE: f32 = 0.5;
const FIGURE_EDGE_SHARE: f32 = 0.68;
/// The entries of the 256-colour palette the bands take.
const BAND_ENTRIES: [u8; 5] = [167, 221, 114, 75, 141];
/// The rainbow's outer radius in cell widths: a share of the height of the
/// sky and of the width, whichever is less; and the least that is drawn.
const RAINBOW_BY_HEIGHT: f64 = 1.7;
const RAINBOW_BY_WIDTH: f64 = 0.42;
const RAINBOW_LEAST: f64 = 10.0;
const RAINBOW_EDGE_ROOM: f64 = 1.0;
const RAINBOW_SUN_MOST: f64 = 30.0;
/// The skies of a preview: the night, and the day for what the day alone shows.
const NIGHT_SKY: Colour = [28, 40, 110];
const DAY_SKY: Colour = [74, 112, 196];
const LINE: Colour = [232, 232, 238];

/// What can be on the stage. The name of each is the one settings and commands use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Element {
    Tree,
    Owl,
    Rabbit,
    Stargazer,
    Wizard,
    Cloud,
    Island,
    Ufo,
    Dragon,
    Rainbow,
    ChristmasTree,
    Santa,
    PumpkinLantern,
    BlackCat,
    Bats,
    Ghost,
    Skeleton,
    Vampire,
    Witch,
    Lighthouse,
    Windmill,
    Whale,
    HotAirBalloon,
    MeteorShower,
    Cat,
    Dog,
    Fireworks,
    EasterRabbit,
    Clown,
}
impl Element {
    /// The names in the order of `ALL`.
    pub const NAMES: [&'static str; 29] = [
        "tree",
        "owl",
        "rabbit",
        "stargazer",
        "wizard",
        "cloud",
        "island",
        "ufo",
        "dragon",
        "rainbow",
        "christmasTree",
        "santa",
        "pumpkinLantern",
        "blackCat",
        "bats",
        "ghost",
        "skeleton",
        "vampire",
        "witch",
        "lighthouse",
        "windmill",
        "whale",
        "hotAirBalloon",
        "meteorShower",
        "cat",
        "dog",
        "fireworks",
        "easterRabbit",
        "clown",
    ];
    pub const ALL: [Self; 29] = [
        Self::Tree,
        Self::Owl,
        Self::Rabbit,
        Self::Stargazer,
        Self::Wizard,
        Self::Cloud,
        Self::Island,
        Self::Ufo,
        Self::Dragon,
        Self::Rainbow,
        Self::ChristmasTree,
        Self::Santa,
        Self::PumpkinLantern,
        Self::BlackCat,
        Self::Bats,
        Self::Ghost,
        Self::Skeleton,
        Self::Vampire,
        Self::Witch,
        Self::Lighthouse,
        Self::Windmill,
        Self::Whale,
        Self::HotAirBalloon,
        Self::MeteorShower,
        Self::Cat,
        Self::Dog,
        Self::Fireworks,
        Self::EasterRabbit,
        Self::Clown,
    ];
    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
    /// Names of elements that left the cast; a settings file may still hold them.
    pub const RETIRED: [&'static str; 3] = ["pianist", "painter", "astronaut"];
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|element| element.name() == name)
    }
    /// Whether the element stands on the horizon line; the others are in the sky.
    pub fn stands(self) -> bool {
        !matches!(
            self,
            Self::Cloud
                | Self::Island
                | Self::Ufo
                | Self::Dragon
                | Self::Rainbow
                | Self::Santa
                | Self::Bats
                | Self::Ghost
                | Self::Witch
                | Self::Whale
                | Self::HotAirBalloon
                | Self::MeteorShower
                | Self::Fireworks
        )
    }
    /// Whether the element is one of the performers, of whom one at most is on the stage.
    pub fn performs(self) -> bool {
        PERFORMERS.contains(&self) || HALLOWEEN_PERFORMERS.contains(&self) || self == Self::Clown
    }
    /// Whether the element is one of the wonders of the sky, of which one at most is there.
    pub fn wonders(self) -> bool {
        WONDERS.contains(&self) || HALLOWEEN_WONDERS.contains(&self)
    }
    /// The festival on whose days alone the element appears; none for an element of every day.
    pub fn festival(self) -> Option<Festival> {
        match self {
            Self::ChristmasTree | Self::Santa => Some(Festival::Christmas),
            Self::PumpkinLantern
            | Self::BlackCat
            | Self::Bats
            | Self::Ghost
            | Self::Skeleton
            | Self::Vampire => Some(Festival::Halloween),
            Self::Fireworks => Some(Festival::NewYear),
            Self::EasterRabbit => Some(Festival::Easter),
            Self::Clown => Some(Festival::AprilFools),
            _ => None,
        }
    }
    /// The flight of an element that crosses the sky at intervals.
    fn flight(self) -> Option<&'static Flight> {
        match self {
            Self::Dragon => Some(&DRAGON_FLIGHT),
            Self::Santa => Some(&SLEIGH_FLIGHT),
            Self::Witch => Some(&WITCH_FLIGHT),
            Self::Bats => Some(&BAT_FLIGHT),
            Self::Whale => Some(&WHALE_FLIGHT),
            _ => None,
        }
    }
    /// What the casting gives the element at a time: for a performer or a
    /// wonder of the sky its weight among its kind, for another the chance
    /// that it is there. An element of a festival has all of it on the days
    /// of its festival and none on others.
    fn weight(self, time: Time) -> f64 {
        if self == Self::Rainbow && time.sunAltitude > RAINBOW_SUN_MOST {
            return 0.0;
        }
        if self == Self::Witch {
            if time.festivals.has(Festival::Walpurgis) {
                return 1.0;
            }
            if time.festivals.has(Festival::Halloween) {
                return HALLOWEEN_WITCH_CHANCE;
            }
        }
        match self.festival() {
            Some(festival) if time.festivals.has(festival) => 1.0,
            Some(_) => 0.0,
            None => CASTING[self as usize][time.hours as usize],
        }
    }
    /// The chance that the element is on the stage in a stretch of time at
    /// such a time, with the elements `without` kept away.
    pub fn chance(self, time: Time, without: &[Element]) -> f64 {
        if without.contains(&self) {
            return 0.0;
        }
        let weight = self.weight(time);
        let share = |among: &[Element], none: f64| {
            let all: f64 = among
                .iter()
                .filter(|element| !without.contains(element))
                .map(|element| element.weight(time))
                .sum();
            if all > 0.0 {
                (1.0 - none) * weight / all
            } else {
                0.0
            }
        };
        let inSlot = |members: &[Element], none| {
            if members.contains(&self) {
                share(members, none)
            } else {
                0.0
            }
        };
        let chosenPlace = |seasonal: Element, ordinary: f64| match special(seasonal, time, without)
        {
            Some(element) => {
                if self == element {
                    1.0
                } else {
                    0.0
                }
            }
            None => ordinary,
        };
        match self {
            Self::Tree
            | Self::PumpkinLantern
            | Self::ChristmasTree
            | Self::Lighthouse
            | Self::Windmill => {
                let ordinary = match self {
                    Self::Tree => weight,
                    Self::Lighthouse | Self::Windmill => {
                        share(&LANDMARKS, LANDMARK_NONE) * treeAbsent(time, without)
                    }
                    _ => 0.0,
                };
                match landmarkSpecial(time, without) {
                    Some(element) => {
                        if self == element {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    None => ordinary,
                }
            }
            Self::Rabbit | Self::EasterRabbit => chosenPlace(Self::EasterRabbit, weight),
            Self::Cat | Self::Dog | Self::BlackCat => {
                chosenPlace(Self::BlackCat, share(&COMPANIONS, COMPANION_NONE))
            }
            element if element.performs() => chosenPlace(
                Self::Clown,
                inSlot(performerRoster(time, without), performerNone(time, without)),
            ),
            element if element.wonders() => chosenPlace(
                Self::Santa,
                inSlot(wonderRoster(time, without), WONDER_NONE),
            ),
            // The owl is there when the tree is.
            Self::Owl => weight * Self::Tree.chance(time, without),
            _ => weight,
        }
    }
    /// The words the messages on an element select by: where it is, whether
    /// it moves, and its kind.
    pub fn place(self) -> &'static str {
        if self.stands() { "horizon" } else { "sky" }
    }
    pub fn motion(self) -> &'static str {
        if self.moves() { "moving" } else { "still" }
    }
    pub fn group(self) -> &'static str {
        match (self.performs(), self.wonders()) {
            (true, _) => "performer",
            (_, true) => "wonder",
            _ => "single",
        }
    }
    /// When the element appears: on the days of its festival, by day alone,
    /// by night alone, from twilight through the night, or at every hour.
    pub fn time(self) -> &'static str {
        if self == Self::Rainbow {
            return "lowSun";
        }
        let [day, twilight, night] = self.chances(&[]);
        match self.festival() {
            Some(festival) => festival.name(),
            None if twilight == 0.0 && night == 0.0 => "day",
            None if day == 0.0 && twilight == 0.0 => "night",
            None if day == 0.0 => "dark",
            None => "always",
        }
    }
    /// The time the chances of the element are stated for: a part of the day
    /// on the days of its festival, if it has one.
    fn stated(self, hours: Hours) -> Time {
        Time {
            hours,
            festivals: self
                .festival()
                .map_or_else(Festivals::default, Festivals::only),
            ..Time::default()
        }
    }
    /// The chances of the element by day, in the twilight and by night, on the
    /// days of its festival if it has one, with the elements `away` kept away.
    pub fn chances(self, away: &[Element]) -> [f64; 3] {
        Hours::ALL.map(|hours| self.chance(self.stated(hours), away))
    }
    /// Whether the element changes place or pose while it is on the stage.
    pub fn moves(self) -> bool {
        matches!(
            self,
            Self::Owl
                | Self::Rabbit
                | Self::Windmill
                | Self::Cloud
                | Self::Island
                | Self::Ufo
                | Self::Dragon
                | Self::Santa
                | Self::Witch
                | Self::Bats
                | Self::Ghost
                | Self::Whale
                | Self::HotAirBalloon
                | Self::MeteorShower
                | Self::Fireworks
                | Self::EasterRabbit
        )
    }
    /// The drawings of the element, one for each pose; the rainbow is drawn from its radius.
    fn drawings(self) -> &'static [Drawing] {
        match self {
            Self::Tree => &[TREE],
            Self::Owl => &[OWL, OWL_BLINKING],
            Self::Rabbit => &[RABBIT, RABBIT_TWITCHING, RABBIT_LEAPING],
            Self::Stargazer => &[STARGAZER],
            Self::Wizard => &[WIZARD],
            Self::Cloud => &CLOUDS,
            Self::Island => &[ISLAND],
            Self::Ufo => &[UFO],
            Self::Dragon => &DRAGON,
            Self::Rainbow => &[],
            Self::ChristmasTree => &[CHRISTMAS_TREE],
            Self::Santa => &[SLEIGH_STRETCHED, SLEIGH_GATHERED],
            Self::PumpkinLantern => &[PUMPKIN_LANTERN],
            Self::BlackCat => &[BLACK_CAT],
            Self::Bats => &[BATS],
            Self::Ghost => &[GHOST],
            Self::Skeleton => &[SKELETON],
            Self::Vampire => &[VAMPIRE],
            Self::Witch => &[WITCH],
            Self::Lighthouse => &[LIGHTHOUSE],
            Self::Windmill => &WINDMILL,
            Self::Whale => &WHALE,
            Self::HotAirBalloon => &[HOT_AIR_BALLOON],
            Self::MeteorShower => &[METEOR_SHOWER],
            Self::Cat => &[CAT],
            Self::Dog => &[DOG],
            Self::Fireworks => &[FIREWORKS_SMALL, FIREWORKS],
            Self::EasterRabbit => &[
                EASTER_RABBIT,
                EASTER_RABBIT_TWITCHING,
                EASTER_RABBIT_LEAPING,
            ],
            Self::Clown => &[CLOWN],
        }
    }
}
/// The performers, of whom one at most is on the stage, and the wonders of the sky, likewise.
const PERFORMERS: [Element; 2] = [Element::Stargazer, Element::Wizard];
const WONDERS: [Element; 5] = [
    Element::Island,
    Element::Ufo,
    Element::Dragon,
    Element::Whale,
    Element::HotAirBalloon,
];
const HALLOWEEN_PERFORMERS: [Element; 2] = [Element::Skeleton, Element::Vampire];
const HALLOWEEN_WONDERS: [Element; 2] = [Element::Bats, Element::Ghost];
const LANDMARKS: [Element; 2] = [Element::Lighthouse, Element::Windmill];
const COMPANIONS: [Element; 2] = [Element::Cat, Element::Dog];
const LANDMARK_NONE: f64 = 0.25;
const COMPANION_NONE: f64 = 0.68;
const HALLOWEEN_WITCH_CHANCE: f64 = 0.8;
/// The chance that no performer stands on the line in a stretch of time, of
/// the performers of every day and of those of Halloween, and that no wonder
/// is in the sky.
const PERFORMER_NONE: f64 = 0.5;
const HALLOWEEN_PERFORMER_NONE: f64 = 0.2;
const WONDER_NONE: f64 = 0.55;
/// What the time of day does to each element, in the order of
/// `Element::ALL`: by day, in the twilight and by night. For a performer or a
/// wonder of the sky the number is its weight among its kind; for another,
/// the chance that it is there in a stretch of time. An element of a festival
/// is cast by its festival.
const CASTING: [[f64; 3]; Element::ALL.len()] = [
    // The tree, the owl in it and the rabbit.
    [0.65, 0.65, 0.65],
    [0.0, 0.0, 0.7],
    [0.6, 0.6, 0.4],
    // The stargazer and the wizard.
    [0.0, 1.0, 2.0],
    [0.5, 1.0, 1.5],
    // The clouds: the chance of one at least.
    [0.7, 0.7, 0.7],
    // The island, the UFO and the dragon.
    [1.0, 1.0, 1.0],
    [0.4, 1.0, 1.6],
    [1.0, 1.0, 1.0],
    // The rainbow.
    [0.08, 0.0, 0.0],
    // The Christmas tree and the sleigh.
    [0.0, 0.0, 0.0],
    [0.0, 0.0, 0.0],
    [0.0; 3],         // Pumpkin Lantern
    [0.0; 3],         // Black Cat
    [0.0; 3],         // Bats
    [0.0; 3],         // Ghost
    [0.0; 3],         // Skeleton
    [0.0; 3],         // Vampire
    [0.0, 0.0, 0.03], // Witch
    [0.6, 1.2, 1.8],  // Lighthouse
    [1.8, 1.0, 0.4],  // Windmill
    [0.6, 0.8, 0.7],  // Whale
    [1.7, 0.8, 0.0],  // Hot-Air Balloon
    [0.0, 0.0, 0.12], // Meteor Shower
    [0.7, 1.2, 1.6],  // Cat
    [1.3, 0.9, 0.5],  // Dog
    [0.0; 3],         // Fireworks
    [0.0; 3],         // Easter Rabbit
    [0.0; 3],         // Clown
];
/// The one of `among` the lots give by the weights of the time, of those that
/// are not kept away; none with the chance `none`.
fn chosen(
    among: &[Element],
    without: &[Element],
    time: Time,
    none: f64,
    lots: (f64, f64),
) -> Option<Element> {
    if lots.0 < none {
        return None;
    }
    let weights: Vec<(Element, f64)> = among
        .iter()
        .filter(|element| !without.contains(element))
        .map(|element| (*element, element.weight(time)))
        .collect();
    let all: f64 = weights.iter().map(|(_, weight)| weight).sum();
    let mut drawn = lots.1 * all;
    weights
        .into_iter()
        .find(|(_, weight)| {
            drawn -= weight;
            drawn < 0.0
        })
        .map(|(element, _)| element)
}
fn special(element: Element, time: Time, without: &[Element]) -> Option<Element> {
    element
        .festival()
        .is_some_and(|festival| time.festivals.has(festival) && !without.contains(&element))
        .then_some(element)
}

fn landmarkSpecial(time: Time, without: &[Element]) -> Option<Element> {
    special(Element::ChristmasTree, time, without)
        .or_else(|| special(Element::PumpkinLantern, time, without))
}

fn treeAbsent(time: Time, without: &[Element]) -> f64 {
    if without.contains(&Element::Tree) {
        1.0
    } else {
        1.0 - Element::Tree.weight(time)
    }
}

fn performerRoster(time: Time, without: &[Element]) -> &'static [Element] {
    if HALLOWEEN_PERFORMERS
        .iter()
        .any(|element| special(*element, time, without).is_some())
    {
        &HALLOWEEN_PERFORMERS
    } else {
        &PERFORMERS
    }
}

fn performerNone(time: Time, without: &[Element]) -> f64 {
    if performerRoster(time, without) == HALLOWEEN_PERFORMERS {
        HALLOWEEN_PERFORMER_NONE
    } else {
        PERFORMER_NONE
    }
}

fn wonderRoster(time: Time, without: &[Element]) -> &'static [Element] {
    if HALLOWEEN_WONDERS
        .iter()
        .any(|element| special(*element, time, without).is_some())
    {
        &HALLOWEEN_WONDERS
    } else {
        &WONDERS
    }
}
fn wonderElement(seed: u64, slot: i64, time: Time, without: &[Element]) -> Option<Element> {
    special(Element::Santa, time, without).or_else(|| {
        chosen(
            wonderRoster(time, without),
            without,
            time,
            WONDER_NONE,
            (lot(seed, slot, 11), lot(seed, slot, 12)),
        )
    })
}

/// A flight across the sky at intervals: its drawings and the seconds each is
/// shown, the seconds from one crossing to the next, of a crossing and of one
/// rise and fall, the purpose of its lots, and the share of the sky's height
/// it may fly in. A steady flight moves by whole cells and does not rise and
/// fall, so that its cells stay the same from one step to the next.
struct Flight {
    frames: &'static [Drawing],
    beat: f64,
    every: f64,
    crossing: f64,
    swell: f64,
    purpose: u64,
    reach: f64,
    steady: bool,
}
/// The share of the sky's height the flights and the wonders keep to.
const UPPER_SKY: f64 = 0.5;
/// The dragon flies level by whole cells; of its drawing the wing alone moves.
const DRAGON_FLIGHT: Flight = Flight {
    frames: &DRAGON,
    beat: WING_BEAT,
    every: DRAGON_EVERY,
    crossing: DRAGON_CROSSING,
    swell: DRAGON_SWELL,
    purpose: 300,
    reach: 0.65,
    steady: true,
};
const SLEIGH_FLIGHT: Flight = Flight {
    frames: &[SLEIGH_STRETCHED, SLEIGH_GATHERED],
    beat: GALLOP,
    every: SLEIGH_EVERY,
    crossing: SLEIGH_CROSSING,
    swell: SLEIGH_SWELL,
    purpose: 500,
    reach: UPPER_SKY,
    steady: false,
};
const WITCH_FLIGHT: Flight = Flight {
    frames: &[WITCH, WITCH],
    beat: 0.8,
    every: 25.0,
    crossing: 25.0,
    swell: 6.0,
    purpose: 2_000,
    reach: UPPER_SKY,
    steady: false,
};
const BAT_FLIGHT: Flight = Flight {
    frames: &[BATS, BATS],
    beat: 0.6,
    every: 25.0,
    crossing: 19.0,
    swell: 4.0,
    purpose: 3_000,
    reach: UPPER_SKY,
    steady: false,
};
/// The whale swims slowly through most of the sky's height: a stroke of its
/// tail takes twelve frames.
const WHALE_FLIGHT: Flight = Flight {
    frames: &WHALE,
    beat: 0.4,
    every: 90.0,
    crossing: 70.0,
    swell: 8.0,
    purpose: 4_000,
    reach: 0.9,
    steady: true,
};
/// The pose of the whale a preview shows.
const WHALE_POSE: [Drawing; 1] = [WHALE[3]];
const FIREWORK_CYCLE: f64 = 5.5;
const FIREWORK_RISE: f64 = 1.6;
const METEOR_CYCLE: f64 = 7.0;
/// The part of the day by the altitude of the Sun: day with the Sun over
/// `DAY_FROM` degrees, night with it under `NIGHT_UNDER`, twilight between.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Hours {
    Day,
    Twilight,
    #[default]
    Night,
}
const DAY_FROM: f64 = 6.0;
const NIGHT_UNDER: f64 = -12.0;
impl Hours {
    pub const ALL: [Self; 3] = [Self::Day, Self::Twilight, Self::Night];
    pub fn name(self) -> &'static str {
        ["day", "twilight", "night"][self as usize]
    }
    pub fn of(sunAltitude: f64) -> Self {
        match sunAltitude {
            altitude if altitude > DAY_FROM => Self::Day,
            altitude if altitude < NIGHT_UNDER => Self::Night,
            _ => Self::Twilight,
        }
    }
}
/// A festival of the calendar. A further festival is a further entry here,
/// its days, and the elements that name it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Festival {
    Christmas,
    Halloween,
    Walpurgis,
    NewYear,
    Easter,
    AprilFools,
}
impl Festival {
    pub const ALL: [Self; 6] = [
        Self::Christmas,
        Self::Halloween,
        Self::Walpurgis,
        Self::NewYear,
        Self::Easter,
        Self::AprilFools,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Christmas => "christmas",
            Self::Halloween => "halloween",
            Self::Walpurgis => "walpurgis",
            Self::NewYear => "newYear",
            Self::Easter => "easter",
            Self::AprilFools => "aprilFools",
        }
    }
}

/// The festivals at an observing place. Easter and April Fools' Day can coincide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Festivals(u8);

impl Festivals {
    pub const EMPTY: Self = Self(0);

    pub const fn only(festival: Festival) -> Self {
        Self(1 << festival as u8)
    }

    pub const fn has(self, festival: Festival) -> bool {
        self.0 & Self::only(festival).0 != 0
    }

    pub fn iter(self) -> impl Iterator<Item = Festival> {
        Festival::ALL
            .into_iter()
            .filter(move |festival| self.has(*festival))
    }

    fn at(moment: f64, sunAltitude: f64, longitude: f64) -> Self {
        let local = moment + longitude * 240.0;
        let (year, month, day) = date(local);
        let afterNoon = local.rem_euclid(86_400.0) >= 43_200.0;
        let nightBetween = |evening, morning| {
            sunAltitude < 0.0
                && ((afterNoon && (month, day) == evening)
                    || (!afterNoon && (month, day) == morning))
        };
        let mut festivals = Self::EMPTY;
        for (festival, observed) in [
            (Festival::Christmas, month == 12 && (24..=25).contains(&day)),
            (Festival::Halloween, (month, day) == (10, 31)),
            (Festival::Walpurgis, nightBetween((4, 30), (5, 1))),
            (Festival::NewYear, nightBetween((12, 31), (1, 1))),
            (Festival::Easter, (month, day) == easter(year)),
            (Festival::AprilFools, (month, day) == (4, 1)),
        ] {
            if observed {
                festivals.0 |= Self::only(festival).0;
            }
        }
        festivals
    }
}

/// Gregorian date given seconds on the observer's mean solar clock.
fn date(local: f64) -> (i64, i64, i64) {
    let days = (local / 86_400.0).floor() as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let ofEra = days.rem_euclid(146_097);
    let year = (ofEra - ofEra / 1460 + ofEra / 36_524 - ofEra / 146_096) / 365;
    let ofYear = ofEra - (365 * year + year / 4 - year / 100);
    let fromMarch = (5 * ofYear + 2) / 153;
    let day = ofYear - (153 * fromMarch + 2) / 5 + 1;
    let month = if fromMarch < 10 {
        fromMarch + 3
    } else {
        fromMarch - 9
    };
    (era * 400 + year + i64::from(month <= 2), month, day)
}

/// Western Easter by the Gregorian computus.
fn easter(year: i64) -> (i64, i64) {
    let goldenNumber = year.rem_euclid(19);
    let century = year.div_euclid(100);
    let withinCentury = year.rem_euclid(100);
    let solarCorrection = century / 4;
    let lunarCorrection = (century - (century + 8) / 25 + 1) / 3;
    let epact =
        (19 * goldenNumber + century - solarCorrection - lunarCorrection + 15).rem_euclid(30);
    let sunday = (32 + 2 * century.rem_euclid(4) + 2 * (withinCentury / 4)
        - epact
        - withinCentury.rem_euclid(4))
    .rem_euclid(7);
    let shift = (goldenNumber + 11 * epact + 22 * sunday) / 451;
    let offset = epact + sunday - 7 * shift + 114;
    (offset / 31, offset % 31 + 1)
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Time {
    pub hours: Hours,
    pub festivals: Festivals,
    pub sunAltitude: f64,
}
impl Time {
    pub fn at(moment: f64, sunAltitude: f64, longitude: f64) -> Self {
        Self {
            hours: Hours::of(sunAltitude),
            festivals: Festivals::at(moment, sunAltitude, longitude),
            sunAltitude,
        }
    }
}
/// A number from 0 up to 1 drawn by lot from a seed, a stretch of time and a purpose.
fn lot(seed: u64, slot: i64, purpose: u64) -> f64 {
    let mut value = seed
        ^ (slot as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ purpose.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 31;
    (value >> 11) as f64 / (1u64 << 53) as f64
}
/// A drawing at a place: its left and top in pixels, which may lie outside the picture.
struct Placed {
    drawing: Drawing,
    left: i64,
    top: i64,
    /// Drawn facing left.
    mirrored: bool,
}
impl Placed {
    fn wide(&self) -> i64 {
        self.drawing.width() as i64
    }
    /// Samples in the picture's two-by-four grid, with their ink characters.
    fn pixels(&self) -> impl Iterator<Item = (i64, i64, u8)> + '_ {
        let wide = self.wide();
        (0..self.drawing.height() * 2).flat_map(move |down| {
            self.drawing
                .sampleRow(down)
                .bytes()
                .enumerate()
                .filter(|(_, pixel)| *pixel != b'.')
                .map(move |(across, pixel)| {
                    let across = across as i64;
                    let across = if self.mirrored {
                        wide - 1 - across
                    } else {
                        across
                    };
                    (self.left + across, self.top * 2 + down as i64, pixel)
                })
        })
    }
}
/// The priority of a candidate when the picture cannot hold them all.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Witch,
    Festival,
    Ordinary,
}

impl Priority {
    fn of(element: Element) -> Self {
        if element.festival().is_some() {
            Self::Festival
        } else {
            Self::Ordinary
        }
    }

    fn ofDrawing(drawing: Drawing, time: Time) -> Self {
        let festive = Element::ALL.into_iter().any(|element| {
            element
                .festival()
                .is_some_and(|festival| time.festivals.has(festival))
                && element.drawings().contains(&drawing)
        });
        if festive {
            Self::Festival
        } else {
            Self::Ordinary
        }
    }
}

enum SceneObject {
    Rainbow,
    Cloud(Placed),
    Standing(Placed),
    Figure(Option<Placed>),
    Rabbit(Element),
}

struct Candidate {
    priority: Priority,
    order: u64,
    object: SceneObject,
}

/// The stage of one moment, as the quarters of each cell that a figure or a cloud covers.
pub struct Stage {
    columns: usize,
    /// Rows of sky; the row after them holds the horizon line.
    sky: usize,
    figures: Vec<u8>,
    clouds: Vec<u8>,
    /// The ink at each dot of a cell, counted from 1 in `TONES`; 0 is transparent.
    tones: Vec<[u8; 8]>,
    /// The band of the rainbow at each quarter of a cell, counted from 1; 0 where there is none.
    rainbow: Vec<[u8; 4]>,
}
impl Stage {
    fn empty(columns: usize, sky: usize) -> Self {
        Self {
            columns,
            sky,
            figures: vec![0; columns * (sky + 1)],
            clouds: vec![0; columns * (sky + 1)],
            tones: vec![[0; 8]; columns * (sky + 1)],
            rainbow: vec![[0; 4]; columns * (sky + 1)],
        }
    }
    /// The stage over a picture of `columns` by `sky` rows of sky and one
    /// row of horizon line, at a moment in seconds, for the lots of `seed`.
    /// `time` is the part of the day and the festival of the date; the
    /// elements `without` are kept away.
    pub fn at(
        columns: usize,
        sky: usize,
        moment: f64,
        seed: u64,
        time: Time,
        without: &[Element],
        limits: Limits,
    ) -> Self {
        let mut stage = Self::empty(columns, sky);
        let slot = (moment / SCENE_SECONDS).floor() as i64;
        let cast = stage.cast(seed, slot, moment, time, without, limits);
        let spans: Vec<_> = cast
            .iter()
            .filter_map(|candidate| match &candidate.object {
                SceneObject::Standing(placed) => {
                    Some((placed.left / 2, (placed.left + placed.wide()) / 2))
                }
                _ => None,
            })
            .collect();
        for candidate in cast {
            match candidate.object {
                SceneObject::Rainbow => {
                    let radius = stage.radius();
                    let width = columns as f64;
                    let inset = (radius + RAINBOW_EDGE_ROOM).max(width * 0.25);
                    let centre = inset + (width - 2.0 * inset) * lot(seed, slot, 16);
                    stage.arch(centre, radius);
                }
                SceneObject::Cloud(cloud) => stage.lay(&cloud, false),
                SceneObject::Standing(figure) | SceneObject::Figure(Some(figure)) => {
                    stage.lay(&figure, true)
                }
                SceneObject::Figure(None) => {}
                SceneObject::Rabbit(rabbit) => {
                    let placed = stage.rabbit(rabbit, seed, slot, moment, &spans);
                    stage.lay(&placed, true);
                }
            }
        }
        stage
    }

    fn cast(
        &self,
        seed: u64,
        slot: i64,
        moment: f64,
        time: Time,
        without: &[Element],
        limits: Limits,
    ) -> Vec<Candidate> {
        if limits.maxObjects == 0
            || (time.festivals == Festivals::EMPTY
                && lot(seed, slot, 41) < limits.emptyPercent as f64 / MAX_PERCENT as f64)
        {
            return Vec::new();
        }
        let allowed = |element: Element| !without.contains(&element);
        let mut candidates = Vec::new();
        let mut push = |priority, object| {
            let order = candidates.len() as u64;
            candidates.push(Candidate {
                priority,
                order,
                object,
            });
        };

        if allowed(Element::Rainbow) && lot(seed, slot, 15) < Element::Rainbow.weight(time) {
            push(Priority::Ordinary, SceneObject::Rainbow);
        }
        if allowed(Element::Cloud) {
            for cloud in self.drifting(seed, slot, moment, time) {
                push(Priority::Ordinary, SceneObject::Cloud(cloud));
            }
        }
        if let Some(wonder) = wonderElement(seed, slot, time, without) {
            push(
                Priority::of(wonder),
                SceneObject::Figure(self.placeWonder(wonder, seed, slot, moment)),
            );
        }
        if let Some(witch) = self.witch(seed, slot, moment, time, without) {
            push(Priority::Witch, SceneObject::Figure(Some(witch)));
        }
        let since = moment - slot as f64 * SCENE_SECONDS;
        if allowed(Element::MeteorShower)
            && lot(seed, slot, 34) < Element::MeteorShower.weight(time)
        {
            push(
                Priority::Ordinary,
                SceneObject::Figure(self.meteors(seed, slot, since)),
            );
        }
        if special(Element::Fireworks, time, without).is_some() {
            for burst in 0..3 {
                push(
                    Priority::Festival,
                    SceneObject::Figure(self.firework(seed, slot, since, burst)),
                );
            }
        }
        let standing = self.standing(seed, slot, moment, time, without);
        for placed in standing {
            push(
                Priority::ofDrawing(placed.drawing, time),
                SceneObject::Standing(placed),
            );
        }
        let rabbit = special(Element::EasterRabbit, time, without).or_else(|| {
            (allowed(Element::Rabbit) && lot(seed, slot, 8) < Element::Rabbit.weight(time))
                .then_some(Element::Rabbit)
        });
        if let Some(rabbit) = rabbit.filter(|element| self.fits(element.drawings()[0])) {
            // Reserve the rabbit's slot before placing it beside the selected standing figures.
            push(Priority::of(rabbit), SceneObject::Rabbit(rabbit));
        }

        candidates.sort_unstable_by(|left, right| {
            left.priority.cmp(&right.priority).then_with(|| {
                lot(seed, slot, 7_000 + left.order).total_cmp(&lot(seed, slot, 7_000 + right.order))
            })
        });
        let maximum = limits.maxObjects as usize;
        let count = if time.festivals == Festivals::EMPTY {
            1 + (lot(seed, slot, 42) * maximum as f64) as usize
        } else {
            maximum
        };
        candidates.truncate(count);
        candidates.sort_unstable_by_key(|candidate| candidate.order);
        candidates
    }
    fn fits(&self, drawing: Drawing) -> bool {
        (drawing.height() / 2 - 1) as f64 <= self.sky as f64 * HEIGHT_MOST
            && drawing.width() / 2 + 2 <= self.columns
    }
    /// The top of a drawing whose feet are in the row of the horizon line.
    fn footed(&self, drawing: Drawing) -> i64 {
        (self.sky as i64 + 1) * 2 - drawing.height() as i64
    }
    /// A standing drawing with its middle at a share of the width, kept inside the picture.
    fn stood(&self, drawing: Drawing, share: f64, mirrored: bool) -> Placed {
        let wide = drawing.width() / 2;
        let middle = (self.columns as f64 * share) as usize;
        let left = middle
            .saturating_sub(wide / 2)
            .clamp(1, self.columns - wide - 1);
        Placed {
            drawing,
            left: left as i64 * 2,
            top: self.footed(drawing),
            mirrored,
        }
    }
    /// Who stands on the horizon in this stretch of time: a tree, by night
    /// with an owl in it, and one of the stargazer and the wizard, each
    /// by lot. A figure that would touch one already standing stays away.
    fn standing(
        &self,
        seed: u64,
        slot: i64,
        moment: f64,
        time: Time,
        without: &[Element],
    ) -> Vec<Placed> {
        let turned = lot(seed, slot, 1) < 0.5;
        let side = |share: f64| if turned { 1.0 - share } else { share };
        let allowed = |element: Element| !without.contains(&element);
        let mut wanted = Vec::new();
        let grove = side(0.10 + 0.16 * lot(seed, slot, 3));
        let landmark = landmarkSpecial(time, without).or_else(|| {
            if lot(seed, slot, 2) < 1.0 - treeAbsent(time, without) {
                Some(Element::Tree)
            } else {
                chosen(
                    &LANDMARKS,
                    without,
                    time,
                    LANDMARK_NONE,
                    (lot(seed, slot, 35), lot(seed, slot, 36)),
                )
            }
        });
        // The owl has no place of its own: by night it sits in the crown of the tree.
        let owl = allowed(Element::Owl) && lot(seed, slot, 6) < Element::Owl.weight(time);
        if let Some(element) = landmark {
            let blinking = (moment + 60.0 * lot(seed, slot, 7)).rem_euclid(TWITCH_EVERY * 1.7)
                < TWITCH_SECONDS;
            // The sails of the windmill turn: its drawings take turns.
            let turned = (moment / WINDMILL_BEAT)
                .floor()
                .rem_euclid(WINDMILL.len() as f64);
            let drawing = match element {
                Element::Tree if owl && blinking => OWL_BLINKING,
                Element::Tree if owl => OWL,
                Element::Windmill => WINDMILL[turned as usize],
                element => element.drawings()[0],
            };
            wanted.push((drawing, grove, false));
        }
        let lots = (lot(seed, slot, 4), lot(seed, slot, 17));
        let performer = special(Element::Clown, time, without)
            .or_else(|| {
                chosen(
                    performerRoster(time, without),
                    without,
                    time,
                    performerNone(time, without),
                    lots,
                )
            })
            .map(|element| element.drawings()[0]);
        if let Some(drawing) = performer {
            // The performer faces the middle of the picture.
            wanted.push((drawing, side(0.66 + 0.16 * lot(seed, slot, 5)), !turned));
        }
        let companion = special(Element::BlackCat, time, without).or_else(|| {
            chosen(
                &COMPANIONS,
                without,
                time,
                COMPANION_NONE,
                (lot(seed, slot, 37), lot(seed, slot, 38)),
            )
        });
        if let Some(element) = companion {
            wanted.push((
                element.drawings()[0],
                side(0.88 + 0.10 * lot(seed, slot, 39)),
                !turned,
            ));
        }
        let mut standing: Vec<Placed> = Vec::new();
        for (drawing, share, mirrored) in wanted {
            if !self.fits(drawing) {
                continue;
            }
            let placed = self.stood(drawing, share, mirrored);
            let (left, right) = (placed.left, placed.left + placed.wide());
            // Two columns of sky stay between two figures.
            let apart = standing
                .iter()
                .all(|other| left >= other.left + other.wide() + 4 || other.left >= right + 4);
            if apart {
                standing.push(placed);
            }
        }
        standing
    }
    /// The clouds of this stretch of time, each where the wind has carried it.
    fn drifting(&self, seed: u64, slot: i64, moment: f64, time: Time) -> Vec<Placed> {
        // Of the stretches of time with clouds, four in seven have one and the others two.
        let chance = Element::Cloud.weight(time);
        let count = match lot(seed, slot, 9) {
            lot if lot < 1.0 - chance => 0,
            lot if lot < 1.0 - chance * 3.0 / 7.0 => 1,
            _ => 2,
        };
        let eastward = lot(seed, slot, 10) < 0.5;
        (0..count)
            .filter_map(|cloud| {
                let purpose = 20 + cloud * 4;
                let drawing = CLOUDS[(lot(seed, slot, purpose) * CLOUDS.len() as f64) as usize];
                let (wide, tall) = (drawing.width() as f64 / 2.0, drawing.height() / 2);
                // Clouds keep to the upper half, over the heads of the figures.
                let room = (self.sky / 2).checked_sub(tall)?;
                let row = 1 + (lot(seed, slot, purpose + 1) * room as f64) as i64;
                let speed = DRIFT.0 + (DRIFT.1 - DRIFT.0) * lot(seed, slot, purpose + 2);
                let span = self.columns as f64 + wide;
                let carried =
                    (lot(seed, slot, purpose + 3) * span + speed * moment).rem_euclid(span);
                let left = if eastward {
                    carried - wide
                } else {
                    self.columns as f64 - carried
                };
                Some(Placed {
                    drawing,
                    left: (left * 2.0).floor() as i64,
                    top: row * 2,
                    mirrored: false,
                })
            })
            .collect()
    }
    /// Rows of sky over the heads of the figures a drawing of the sky may start in.
    fn room(&self, drawing: Drawing) -> Option<usize> {
        self.roomWithin(drawing, UPPER_SKY)
    }
    /// Rows a drawing may start in when it keeps to the upper `reach` of the sky's height.
    fn roomWithin(&self, drawing: Drawing, reach: f64) -> Option<usize> {
        ((self.sky as f64 * reach) as usize).checked_sub(drawing.height() / 2)
    }
    /// A flight at a moment `since` seconds into the stretch of time; none between two crossings.
    fn flying(&self, seed: u64, slot: i64, since: f64, flight: &Flight) -> Option<Placed> {
        let wide = flight.frames[0].width() / 2;
        let room = self.roomWithin(flight.frames[0], flight.reach)?;
        let pass = (since / flight.every).floor() as i64;
        let within = since - pass as f64 * flight.every;
        if within >= flight.crossing {
            return None;
        }
        let purpose = flight.purpose + pass as u64 * 2;
        let leftward = lot(seed, slot, purpose) < 0.5;
        let row = 1 + (lot(seed, slot, purpose + 1) * room as f64) as i64;
        let flown = (self.columns + wide) as f64 * within / flight.crossing;
        let left = if leftward {
            self.columns as f64 - flown
        } else {
            flown - wide as f64
        };
        let frame = (within / flight.beat).floor() as usize % flight.frames.len();
        let (left, swell) = if flight.steady {
            (left.round() as i64 * 2, 0)
        } else {
            let swell = (within / flight.swell * std::f64::consts::TAU)
                .sin()
                .round() as i64;
            ((left * 2.0).round() as i64, swell)
        };
        Some(Placed {
            drawing: flight.frames[frame],
            left,
            top: row * 2 + swell,
            mirrored: leftward,
        })
    }
    #[cfg(test)]
    fn wonder(
        &self,
        seed: u64,
        slot: i64,
        moment: f64,
        time: Time,
        without: &[Element],
    ) -> Option<Placed> {
        self.placeWonder(
            wonderElement(seed, slot, time, without)?,
            seed,
            slot,
            moment,
        )
    }
    fn placeWonder(&self, wonder: Element, seed: u64, slot: i64, moment: f64) -> Option<Placed> {
        let since = moment - slot as f64 * SCENE_SECONDS;
        // A flight has its own share of the sky's height and needs no free place to hover in.
        if let Some(flight) = wonder.flight() {
            return self.flying(seed, slot, since, flight);
        }
        let drawing = wonder.drawings()[0];
        let wide = drawing.width() / 2;
        let room = self.room(drawing)?;
        let free = self.columns.checked_sub(wide + 2)?;
        match wonder {
            Element::Island | Element::Ghost | Element::HotAirBalloon => {
                let left = 1 + (lot(seed, slot, 13) * free as f64) as i64;
                let row = 1 + (lot(seed, slot, 14) * room as f64) as i64;
                let bob = (since / ISLAND_BOB_SECONDS * std::f64::consts::TAU)
                    .sin()
                    .round() as i64;
                Some(Placed {
                    drawing,
                    left: left * 2,
                    top: row * 2 + bob,
                    mirrored: false,
                })
            }
            Element::Ufo => {
                let cycle = (since / UFO_CYCLE).floor() as i64;
                let within = since - cycle as f64 * UFO_CYCLE;
                // The place the UFO hovers at in a cycle: cells from the left and rows from the top.
                let spot = |cycle: i64| {
                    let purpose = 200 + cycle as u64 * 2;
                    (
                        1.0 + lot(seed, slot, purpose) * free as f64,
                        1.0 + lot(seed, slot, purpose + 1) * room as f64,
                    )
                };
                let to = spot(cycle);
                let from = match cycle {
                    // It comes in from an edge.
                    0 if lot(seed, slot, 199) < 0.5 => (-(wide as f64), to.1),
                    0 => (self.columns as f64, to.1),
                    cycle => spot(cycle - 1),
                };
                let share = (within / UFO_GLIDE).min(1.0);
                let eased = share * share * (3.0 - 2.0 * share);
                let sway = if share < 1.0 {
                    0
                } else {
                    (within / UFO_SWAY_SECONDS * std::f64::consts::TAU)
                        .sin()
                        .round() as i64
                };
                Some(Placed {
                    drawing,
                    left: ((from.0 + (to.0 - from.0) * eased) * 2.0).round() as i64,
                    top: ((from.1 + (to.1 - from.1) * eased) * 2.0).round() as i64 + sway,
                    mirrored: false,
                })
            }
            wonder => self.flying(seed, slot, since, wonder.flight()?),
        }
    }
    fn witch(
        &self,
        seed: u64,
        slot: i64,
        moment: f64,
        time: Time,
        without: &[Element],
    ) -> Option<Placed> {
        let since = moment - slot as f64 * SCENE_SECONDS;
        if lot(seed, slot, 40) >= Element::Witch.chance(time, without) {
            return None;
        }
        self.flying(seed, slot, since, Element::Witch.flight()?)
    }
    fn firework(&self, seed: u64, slot: i64, since: f64, burst: u8) -> Option<Placed> {
        let clock = since + f64::from(burst) * FIREWORK_CYCLE / 3.0;
        let cycle = (clock / FIREWORK_CYCLE).floor() as u64;
        let within = clock.rem_euclid(FIREWORK_CYCLE);
        let drawing = if within < FIREWORK_RISE {
            FIREWORKS_SMALL
        } else {
            FIREWORKS
        };
        let room = self.room(drawing)?;
        let lane = self.columns / 3;
        let spread = lane.saturating_sub(drawing.width() / 2);
        let purpose = 5_000 + cycle * 6 + u64::from(burst) * 2;
        let left = (usize::from(burst) * lane * 2) as i64
            + (lot(seed, slot, purpose) * spread as f64 * 2.0) as i64;
        let top = (lot(seed, slot, purpose + 1) * (room + 1) as f64 * 2.0) as i64;
        Some(Placed {
            drawing,
            left,
            top,
            mirrored: burst % 2 == 1,
        })
    }
    fn meteors(&self, seed: u64, slot: i64, since: f64) -> Option<Placed> {
        let room = self.room(METEOR_SHOWER)?;
        let cycle = (since / METEOR_CYCLE).floor() as u64;
        let phase = since.rem_euclid(METEOR_CYCLE) / METEOR_CYCLE;
        let width = self.columns as f64 * 2.0;
        let across = ((lot(seed, slot, 6_000 + cycle) + phase) * width).rem_euclid(width);
        let top = (phase * room as f64 * 2.0) as i64;
        Some(Placed {
            drawing: METEOR_SHOWER,
            left: across as i64,
            top,
            mirrored: false,
        })
    }
    /// The outer radius of the rainbow in a picture of this size, in cell widths.
    fn radius(&self) -> f64 {
        (self.sky as f64 * RAINBOW_BY_HEIGHT).min(self.columns as f64 * RAINBOW_BY_WIDTH)
    }
    /// Marks the bands of a rainbow that stands on the horizon line around `centre`.
    fn arch(&mut self, centre: f64, radius: f64) {
        if radius < RAINBOW_LEAST {
            return;
        }
        for row in 0..self.sky {
            for column in 0..self.columns {
                for quarter in 0..4 {
                    // The middle of the quarter, in cell widths from the left and over the line.
                    let across = column as f64 + (quarter % 2) as f64 * 0.5 + 0.25;
                    let over = ((self.sky - row) * 2 - quarter / 2) as f64 - 0.5;
                    let inside = radius - (across - centre).hypot(over);
                    if (0.0..BANDS.len() as f64).contains(&inside) {
                        self.rainbow[row * self.columns + column][quarter] = 1 + inside as u8;
                    }
                }
            }
        }
    }
    /// A cell of the sky with the rainbow in it. A cell shows two colours:
    /// the two most of its quarters have; each other quarter takes the nearer.
    fn arched(
        &self,
        index: usize,
        (glyph, fore, ground): (char, Colour, Colour),
        fine: bool,
    ) -> (char, Colour, Colour) {
        let bands = self.rainbow[index];
        if bands == [0; 4] {
            return (glyph, fore, ground);
        }
        // A character that is no quarter block lights no quarter: a star gives way to the rainbow.
        let lit = QUARTERS.iter().position(|quarter| *quarter == glyph);
        let under = |quarter: usize| match lit {
            Some(lit) if lit >> quarter & 1 == 1 => fore,
            _ => ground,
        };
        let edge = bands.contains(&0);
        let colours: [Colour; 4] = std::array::from_fn(|quarter| match bands[quarter] {
            0 => under(quarter),
            band if fine && edge => mix(under(quarter), BANDS[band as usize - 1], BAND_EDGE_SHARE),
            band if fine => mix(under(quarter), BANDS[band as usize - 1], BAND_SHARE),
            // The palette of 256 colours has an entry for each band by itself.
            band => BANDS[band as usize - 1],
        });
        reduced(colours, 0)
    }
    /// A resting place of the rabbit: a first column drawn by lot, moved beside a figure it would stand in.
    fn rest(&self, wide: i64, seed: u64, slot: i64, cycle: i64, spans: &[(i64, i64)]) -> i64 {
        let most = self.columns as i64 - wide - 1;
        let mut place = 1 + (lot(seed, slot, 100 + cycle as u64) * (most - 1) as f64) as i64;
        for (left, right) in spans {
            if place + wide + 1 > *left && place < right + 1 {
                // The nearer side that has room.
                let (before, after) = (left - wide - 1, right + 1);
                let nearer = (place - before).abs() <= (after - place).abs();
                place = if (nearer && before >= 1) || after > most {
                    before
                } else {
                    after
                };
            }
        }
        place.clamp(1, most)
    }
    /// The rabbit at this moment: resting, an ear twitching now and then, or
    /// hopping to its next resting place. It enters from an edge.
    fn rabbit(
        &self,
        element: Element,
        seed: u64,
        slot: i64,
        moment: f64,
        spans: &[(i64, i64)],
    ) -> Placed {
        let since = moment - slot as f64 * SCENE_SECONDS;
        let cycle = (since / RABBIT_CYCLE).floor() as i64;
        let within = since - cycle as f64 * RABBIT_CYCLE;
        let [sitting, twitch, leaping] = element.drawings() else {
            unreachable!("Three rabbit poses")
        };
        let wide = sitting.width() as i64 / 2;
        let from = if cycle == 0 {
            if lot(seed, slot, 99) < 0.5 {
                -wide
            } else {
                self.columns as i64
            }
        } else {
            self.rest(wide, seed, slot, cycle - 1, spans)
        };
        let to = self.rest(wide, seed, slot, cycle, spans);
        let way = (to - from) as f64;
        let hops = (way.abs() / HOP_CELLS).ceil().max(1.0);
        let hop = HOP_SECONDS.min((RABBIT_CYCLE - REST_LEAST) / hops);
        // It faces the way it last went.
        let mirrored = way < 0.0;
        if within >= hops * hop {
            let twitching =
                (within + 9.0 * lot(seed, slot, 98)).rem_euclid(TWITCH_EVERY) < TWITCH_SECONDS;
            let drawing = if twitching { *twitch } else { *sitting };
            return Placed {
                drawing,
                left: to * 2,
                top: self.footed(drawing),
                mirrored,
            };
        }
        let (done, phase) = ((within / hop).floor(), (within / hop).fract());
        let step = way / hops;
        if !(0.15..0.85).contains(&phase) {
            // On the ground between two leaps.
            let landed = from as f64 + step * (done + phase.round());
            return Placed {
                drawing: *sitting,
                left: landed.round() as i64 * 2,
                top: self.footed(*sitting),
                mirrored,
            };
        }
        let flown = (phase - 0.15) / 0.7;
        let across = from as f64 + step * (done + flown);
        // The leap rises one pixel, two at its height.
        let lift = if (0.3..0.7).contains(&flown) { 2 } else { 1 };
        Placed {
            drawing: *leaping,
            left: (across * 2.0).round() as i64,
            top: self.footed(*leaping) - lift,
            mirrored,
        }
    }
    /// Marks the quarters a drawing covers, and for a figure the ink of its dots.
    fn lay(&mut self, placed: &Placed, figure: bool) {
        let (columns, rows) = (self.columns as i64, self.sky as i64 + 1);
        for (across, down, pixel) in placed.pixels() {
            if !(0..columns * 2).contains(&across) || !(0..rows * 4).contains(&down) {
                continue;
            }
            let cell = (down / 4 * columns + across / 2) as usize;
            let quarter = 1 << (across % 2 + down % 4 / 2 * 2);
            if figure {
                let tone = TONES.iter().position(|tone| tone.pixel == pixel);
                self.figures[cell] |= quarter;
                let dot = (across % 2 + down % 4 * 2) as usize;
                self.tones[cell][dot] = tone.map_or(1, |tone| tone as u8 + 1);
            } else {
                self.clouds[cell] |= quarter;
            }
        }
    }
    /// A cell of the sky as it shows with the stage in front of it: its
    /// character, the colour of the character and the ground. A cell the
    /// stage does not touch stays as it is.
    pub fn over(
        &self,
        column: usize,
        row: usize,
        glyph: char,
        fore: Colour,
        ground: Colour,
        fine: bool,
    ) -> (char, Colour, Colour) {
        let Some(&figure) = self.figures.get(row * self.columns + column) else {
            return (glyph, fore, ground);
        };
        let cloud = self.clouds[row * self.columns + column] & !figure;
        // The rainbow is behind the clouds and the figures.
        let (glyph, fore, ground) = if row < self.sky {
            self.arched(row * self.columns + column, (glyph, fore, ground), fine)
        } else {
            (glyph, fore, ground)
        };
        if figure == 0 && cloud == 0 {
            return (glyph, fore, ground);
        }
        let paint = self.tones[row * self.columns + column];
        // Keep the horizon glyph and shade its ground only where the figure touches it.
        if row == self.sky {
            let foot = paint.iter().copied().find(|tone| *tone != 0);
            return match foot {
                Some(tone) => {
                    let coverage = paint.iter().filter(|sample| **sample != 0).count();
                    let contact = mix(
                        ground,
                        toned(tone, ground, fine),
                        coverage as f32 / paint.len() as f32,
                    );
                    (glyph, fore, contact)
                }
                None => (glyph, fore, ground),
            };
        }
        // What shows of the sky where neither stands: the colour most of those quarters have.
        let lit = QUARTERS.iter().position(|quarter| *quarter == glyph);
        let open = !(figure | cloud) & 15u8;
        let behind = match lit {
            Some(lit) if (lit as u8 & open).count_ones() * 2 > open.count_ones() => fore,
            _ => ground,
        };
        let mut veil = veiled(behind, fine);
        if fine && cloud != 15 {
            veil = mix(behind, veil, CLOUD_EDGE_SHARE);
        }
        if figure == 0 {
            return match cloud {
                15 => (' ', veil, veil),
                cloud => (QUARTERS[cloud as usize], veil, behind),
            };
        }
        // Behind a figure there is cloud where the cloud holds more of the cell than the sky.
        let back = if cloud.count_ones() > open.count_ones() {
            veil
        } else {
            behind
        };
        figureCell(paint, back, fine)
    }
}

fn isLight(tone: u8) -> bool {
    tone != 0 && TONES[tone as usize - 1].light
}

/// Thin strokes use dots. Solid areas use blocks, with the edges of partial blocks tinted by the sky.
fn figureCell(paint: [u8; 8], back: Colour, fine: bool) -> (char, Colour, Colour) {
    let pairs = [
        [paint[0], paint[2]],
        [paint[1], paint[3]],
        [paint[4], paint[6]],
        [paint[5], paint[7]],
    ];
    let partial = pairs.iter().any(|pair| (pair[0] == 0) != (pair[1] == 0));
    if partial && paint.iter().filter(|tone| **tone != 0).count() <= 5 {
        let mut dots = 0;
        for (at, _) in paint.iter().enumerate().filter(|(_, tone)| **tone != 0) {
            dots |= dotBit(at % 2, at / 2);
        }
        let ink = paint
            .iter()
            .copied()
            .filter(|tone| *tone != 0)
            .max_by_key(|tone| {
                (
                    isLight(*tone),
                    paint.iter().filter(|sample| *sample == tone).count(),
                )
            })
            .expect("A partial quarter has ink");
        return (braille(dots), toned(ink, back, fine), back);
    }
    let mut lights = 0;
    let colours = std::array::from_fn(|quarter| {
        let [upper, lower] = pairs[quarter];
        if let Some(light) = pairs[quarter].into_iter().find(|tone| isLight(*tone)) {
            lights |= 1 << quarter;
            return toned(light, back, fine);
        }
        match (upper, lower) {
            (0, 0) => back,
            (0, ink) | (ink, 0) if fine => mix(back, toned(ink, back, true), FIGURE_EDGE_SHARE),
            (ink, other) if fine && ink != other => {
                mix(toned(ink, back, true), toned(other, back, true), 0.5)
            }
            (upper, lower) => toned(upper.max(lower), back, fine),
        }
    });
    reduced(colours, lights)
}
/// A cell of four quarters in the two colours a cell can show: the two that
/// count most, each other quarter taking the nearer. A colour counts by its
/// quarters, and those of `kept` count before all others.
fn reduced(colours: [Colour; 4], kept: u8) -> (char, Colour, Colour) {
    let weight = |colour: Colour| -> usize {
        (0..4)
            .filter(|quarter| colours[*quarter] == colour)
            .map(|quarter| if kept >> quarter & 1 == 1 { 5 } else { 1 })
            .sum()
    };
    let mut ranked = colours;
    ranked.sort_by_key(|colour| std::cmp::Reverse(weight(*colour)));
    let first = ranked[0];
    let Some(second) = ranked.into_iter().find(|colour| *colour != first) else {
        return (' ', first, first);
    };
    let far = |from: Colour, to: Colour| -> i32 {
        from.iter()
            .zip(to)
            .map(|(from, to)| (i32::from(*from) - i32::from(to)).pow(2))
            .sum()
    };
    let nearer = (0..4)
        .filter(|quarter| far(colours[*quarter], first) <= far(colours[*quarter], second))
        .fold(0usize, |quarters, quarter| quarters | 1 << quarter);
    // The ground carries the colour that holds more of the cell.
    match nearer {
        15 => (' ', first, first),
        nearer if nearer.count_ones() >= 2 => (QUARTERS[15 - nearer], second, first),
        nearer => (QUARTERS[nearer], first, second),
    }
}
/// The colour of a figure's pixel in front of this air: its own, dimmer by
/// night and with a little of the air in it; a light is its own colour.
fn toned(tone: u8, back: Colour, fine: bool) -> Colour {
    let tone = &TONES[tone as usize - 1];
    // The palette of 256 colours has one entry for each colour of the drawings.
    if !fine || tone.light {
        return tone.colour;
    }
    let light = (back.iter().map(|part| f32::from(*part)).sum::<f32>() / 3.0 / LIGHT_FROM).min(1.0);
    let share = NIGHT_SHARE + (1.0 - NIGHT_SHARE) * light;
    mix(tone.colour, back, AIR_SHARE).map(|part| (f32::from(part) * share) as u8)
}
/// The colour of a cloud in front of this air: more silver the lighter the air is.
fn veiled(under: Colour, fine: bool) -> Colour {
    let light = under.iter().map(|part| f32::from(*part)).sum::<f32>() / 765.0;
    let veil = mix(
        under,
        SILVER,
        CLOUD_SHARES.0 + (CLOUD_SHARES.1 - CLOUD_SHARES.0) * light,
    );
    if fine {
        return veil;
    }
    let ground = entry(under);
    if entry(veil) != ground {
        veil
    } else if ground == INDEXED_CLOUD.1 {
        SILVER
    } else {
        INDEXED_CLOUD.0
    }
}

/// The entry of the 256-colour palette a band of the rainbow takes; none for another colour.
pub fn bandEntry(colour: Colour) -> Option<u8> {
    BANDS
        .iter()
        .position(|band| *band == colour)
        .map(|band| BAND_ENTRIES[band])
}
/// The entry of the 256-colour palette for a colour of the sky clock or of its stage.
pub fn entry(colour: Colour) -> u8 {
    accentEntry(colour).unwrap_or_else(|| crate::canvas::entry(colour))
}

/// Indexed stage inks retain their own colours over the quiet sky.
pub fn accentEntry(colour: Colour) -> Option<u8> {
    if colour == INDEXED_CLOUD.0 {
        return Some(INDEXED_CLOUD.1);
    }
    bandEntry(colour).or_else(|| {
        TONES
            .iter()
            .find(|tone| tone.colour == colour)
            .map(|tone| tone.entry)
    })
}
/// A picture of one element by itself: its poses side by side before a plain
/// sky, on the horizon line where it stands. `fine` is as for `Stage::over`.
pub fn preview(element: Element, fine: bool) -> Vec<Vec<Cell>> {
    // A figure whose drawings are the frames of one motion is shown in one of them.
    let drawings: &[Drawing] = match element {
        Element::Whale => &WHALE_POSE,
        Element::Dragon => &DRAGON[..1],
        Element::Windmill => &WINDMILL[..1],
        element => element.drawings(),
    };
    let (sky, mut stage) = if element == Element::Rainbow {
        let mut stage = Stage::empty(64, 16);
        stage.arch(32.0, stage.radius());
        (DAY_SKY, stage)
    } else {
        let columns = drawings
            .iter()
            .map(|drawing| drawing.width() / 2 + 2)
            .sum::<usize>()
            + 2;
        let tallest = drawings
            .iter()
            .map(|drawing| drawing.height() / 2)
            .fold(0, usize::max);
        (NIGHT_SKY, Stage::empty(columns, tallest + 1))
    };
    let mut left = 2;
    for drawing in drawings {
        let top = if element.stands() {
            let lift = if *drawing == RABBIT_LEAPING || *drawing == EASTER_RABBIT_LEAPING {
                2
            } else {
                0
            };
            stage.footed(*drawing) - lift
        } else {
            2
        };
        let placed = Placed {
            drawing: *drawing,
            left: left * 2,
            top,
            mirrored: false,
        };
        stage.lay(&placed, element != Element::Cloud);
        left += drawing.width() as i64 / 2 + 2;
    }
    (0..=stage.sky)
        .map(|row| {
            (0..stage.columns)
                .map(|column| {
                    let (glyph, fore) = if row == stage.sky {
                        ('▁', LINE)
                    } else {
                        (' ', sky)
                    };
                    let (glyph, fore, ground) = stage.over(column, row, glyph, fore, sky, fine);
                    Cell {
                        glyph,
                        fore,
                        ground,
                    }
                })
                .collect()
        })
        .collect()
}

/// Writes and checks the cast of the web console.
#[cfg(test)]
#[path = "stageCast.rs"]
mod cast;
#[cfg(test)]
#[path = "stageTests.rs"]
mod tests;
