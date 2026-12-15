//! The stage in front of the sky clock: figures in their own colours that
//! stand on the horizon line, and clouds and wonders in the sky. The stage is a layer of its own:
//! it is laid over a finished picture of the sky cell by cell and knows
//! nothing of how that picture was made. Who is on the stage is drawn by lot
//! for each stretch of time; the rabbit, the clouds, the wonders of the sky
//! and the owl's eyes move.
use super::Drawings::*;
use crate::Canvas::{Braille, Cell, Colour, DotBit, Mix, QuarterMarks};

/// The silver white of the clouds.
const Silver: Colour = [232, 232, 238];
/// A figure takes this share of the air behind it. By night it keeps this
/// share of its light, and all of it under air as light as `LightFrom`.
const AirShare: f32 = 0.12;
const NightShare: f32 = 0.62;
const LightFrom: f32 = 130.0;
/// The share of silver white in a cloud, in the dark and in the light of the air.
const CloudShares: (f32, f32) = (0.14, 0.55);
const CloudEdgeShare: f32 = 0.76;
/// A blue-grey for a cloud whose normal tint takes the same palette entry as the sky.
const IndexedCloud: (Colour, u8) = ([95, 95, 135], 60);
/// A figure is no higher than this share of the sky.
const HeightMost: f64 = 0.6;
/// Seconds one drawing of lots lasts.
pub const SceneSeconds: f64 = 1800.0;
pub use ArmillaryClientCore::ClientSettings::{MaxPercent, MaxSceneObjects, StageLimits as Limits};
/// The rabbit: seconds between two resting places, cells and seconds of one
/// hop, and the seconds it rests at least.
const RabbitCycle: f64 = 18.0;
const HopCells: f64 = 3.0;
const HopSeconds: f64 = 0.5;
const RestLeast: f64 = 5.0;
/// Seconds between two twitches of an ear or blinks of an eye, and how long one lasts.
const TwitchEvery: f64 = 4.0;
const TwitchSeconds: f64 = 0.3;
/// Cells a cloud drifts in a second: the slowest and the fastest.
const Drift: (f64, f64) = (0.10, 0.28);
/// The floating island rises and sinks one pixel in these seconds.
const IslandBobSeconds: f64 = 9.0;
/// The seconds a drawing of the windmill stays: four of them make a quarter turn of the sails.
const WindmillBeat: f64 = 0.8;
/// The UFO: seconds between two places it hovers at, seconds of the glide
/// between them, and seconds of one sway while it hovers.
const UfoCycle: f64 = 12.0;
const UfoGlide: f64 = 3.5;
const UfoSwaySeconds: f64 = 2.4;
/// The dragon: seconds from one crossing of the sky to the next, seconds of a
/// crossing and seconds a place of its wing stays. A wing beat of the other
/// fliers, and one rise and fall of their flight.
const DragonEvery: f64 = 90.0;
const DragonCrossing: f64 = 40.0;
const WingBeat: f64 = 0.45;
const DragonSwell: f64 = 6.0;
/// The sleigh at Christmas: the same, with the seconds of half a gallop.
const SleighEvery: f64 = 60.0;
const SleighCrossing: f64 = 30.0;
const Gallop: f64 = 0.3;
const SleighSwell: f64 = 8.0;
/// The bands of the rainbow from the outer one inward, and their share in the air behind.
const BandColours: [Colour; 5] = [
    [238, 92, 84],
    [244, 200, 88],
    [112, 200, 128],
    [96, 150, 240],
    [150, 110, 220],
];
const BandShare: f32 = 0.7;
const BandEdgeShare: f32 = 0.5;
const FigureEdgeShare: f32 = 0.68;
/// The entries of the 256-colour palette the bands take.
const BandEntries: [u8; 5] = [167, 221, 114, 75, 141];
/// The rainbow's outer radius in cell widths: a share of the height of the
/// sky and of the width, whichever is less; and the least that is drawn.
const RainbowByHeight: f64 = 1.7;
const RainbowByWidth: f64 = 0.42;
const RainbowLeast: f64 = 10.0;
const RainbowEdgeRoom: f64 = 1.0;
const RainbowSunMost: f64 = 30.0;
/// The skies of a preview: the night, and the day for what the day alone shows.
const NightSky: Colour = [28, 40, 110];
const DaySky: Colour = [74, 112, 196];
const LineColour: Colour = [232, 232, 238];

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
    /// The names in the order of `All`.
    pub const Names: [&'static str; 29] = ArmillaryClientCore::ClientSettings::StageElementNames;
    pub const All: [Self; 29] = [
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
    pub fn Name(self) -> &'static str {
        Self::Names[self as usize]
    }
    /// Names of elements that left the cast; a settings file may still hold them.
    pub const Retired: [&'static str; 3] =
        ArmillaryClientCore::ClientSettings::RetiredStageElements;
    pub fn Named(Name: &str) -> Option<Self> {
        Self::All.into_iter().find(|Element| Element.Name() == Name)
    }
    /// Whether the element stands on the horizon line; the others are in the sky.
    pub fn Stands(self) -> bool {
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
    pub fn Performs(self) -> bool {
        PerformerElements.contains(&self)
            || HalloweenPerformers.contains(&self)
            || self == Self::Clown
    }
    /// Whether the element is one of the wonders of the sky, of which one at most is there.
    pub fn Wonders(self) -> bool {
        Wonders.contains(&self) || HalloweenWonders.contains(&self)
    }
    /// The festival on whose days alone the element appears; none for an element of every day.
    pub fn Festival(self) -> Option<Festival> {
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
    fn Flight(self) -> Option<&'static Flight> {
        match self {
            Self::Dragon => Some(&DragonFlight),
            Self::Santa => Some(&SleighFlight),
            Self::Witch => Some(&WitchFlight),
            Self::Bats => Some(&BatFlight),
            Self::Whale => Some(&WhaleFlight),
            _ => None,
        }
    }
    /// What the casting gives the element at a time: for a performer or a
    /// wonder of the sky its weight among its kind, for another the chance
    /// that it is there. An element of a festival has all of it on the days
    /// of its festival and none on others.
    fn Weight(self, Time: Time) -> f64 {
        if self == Self::Rainbow && Time.SunAltitude > RainbowSunMost {
            return 0.0;
        }
        if self == Self::Witch {
            if Time.Festivals.Has(Festival::Walpurgis) {
                return 1.0;
            }
            if Time.Festivals.Has(Festival::Halloween) {
                return HalloweenWitchChance;
            }
        }
        match self.Festival() {
            Some(Festival) if Time.Festivals.Has(Festival) => 1.0,
            Some(_) => 0.0,
            None => Casting[self as usize][Time.Hours as usize],
        }
    }
    /// The chance that the element is on the stage in a stretch of time at
    /// such a time, with the elements `without` kept away.
    pub fn Chance(self, Time: Time, Without: &[Element]) -> f64 {
        if Without.contains(&self) {
            return 0.0;
        }
        let Weight = self.Weight(Time);
        let Share = |Among: &[Element], Empty: f64| {
            let All: f64 = Among
                .iter()
                .filter(|Element| !Without.contains(Element))
                .map(|Element| Element.Weight(Time))
                .sum();
            if All > 0.0 {
                (1.0 - Empty) * Weight / All
            } else {
                0.0
            }
        };
        let InSlot = |Members: &[Element], Empty| {
            if Members.contains(&self) {
                Share(Members, Empty)
            } else {
                0.0
            }
        };
        let ChosenPlace = |Seasonal: Element, Ordinary: f64| match Special(Seasonal, Time, Without)
        {
            Some(Element) => {
                if self == Element {
                    1.0
                } else {
                    0.0
                }
            }
            None => Ordinary,
        };
        match self {
            Self::Tree
            | Self::PumpkinLantern
            | Self::ChristmasTree
            | Self::Lighthouse
            | Self::Windmill => {
                let Ordinary = match self {
                    Self::Tree => Weight,
                    Self::Lighthouse | Self::Windmill => {
                        Share(&Landmarks, LandmarkNone) * TreeAbsent(Time, Without)
                    }
                    _ => 0.0,
                };
                match LandmarkSpecial(Time, Without) {
                    Some(Element) => {
                        if self == Element {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    None => Ordinary,
                }
            }
            Self::Rabbit | Self::EasterRabbit => ChosenPlace(Self::EasterRabbit, Weight),
            Self::Cat | Self::Dog | Self::BlackCat => {
                ChosenPlace(Self::BlackCat, Share(&Companions, CompanionNone))
            }
            Element if Element.Performs() => ChosenPlace(
                Self::Clown,
                InSlot(PerformerRoster(Time, Without), PerformerNone(Time, Without)),
            ),
            Element if Element.Wonders() => {
                ChosenPlace(Self::Santa, InSlot(WonderRoster(Time, Without), WonderNone))
            }
            // The owl is there when the tree is.
            Self::Owl => Weight * Self::Tree.Chance(Time, Without),
            _ => Weight,
        }
    }
    /// The words the messages on an element select by: where it is, whether
    /// it moves, and its kind.
    pub fn Place(self) -> &'static str {
        if self.Stands() { "Horizon" } else { "Sky" }
    }
    pub fn Motion(self) -> &'static str {
        if self.Moves() { "Moving" } else { "Still" }
    }
    pub fn Group(self) -> &'static str {
        match (self.Performs(), self.Wonders()) {
            (true, _) => "Performer",
            (_, true) => "Wonder",
            _ => "Single",
        }
    }
    /// When the element appears: on the days of its festival, by day alone,
    /// by night alone, from twilight through the night, or at every hour.
    pub fn Time(self) -> &'static str {
        if self == Self::Rainbow {
            return "LowSun";
        }
        let [Day, Twilight, Night] = self.Chances(&[]);
        match self.Festival() {
            Some(Festival) => Festival.Name(),
            None if Twilight == 0.0 && Night == 0.0 => "Day",
            None if Day == 0.0 && Twilight == 0.0 => "Night",
            None if Day == 0.0 => "Dark",
            None => "Always",
        }
    }
    /// The time the chances of the element are stated for: a part of the day
    /// on the days of its festival, if it has one.
    fn Stated(self, Hours: Hours) -> Time {
        Time {
            Hours,
            Festivals: self
                .Festival()
                .map_or_else(Festivals::default, Festivals::Only),
            ..Time::default()
        }
    }
    /// The chances of the element by day, in the twilight and by night, on the
    /// days of its festival if it has one, with the elements `away` kept away.
    pub fn Chances(self, Away: &[Element]) -> [f64; 3] {
        Hours::All.map(|Hours| self.Chance(self.Stated(Hours), Away))
    }
    /// Whether the element changes place or pose while it is on the stage.
    pub fn Moves(self) -> bool {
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
    fn Drawings(self) -> &'static [Drawing] {
        match self {
            Self::Tree => &[TreeDrawing],
            Self::Owl => &[OwlDrawing, OwlBlinkingDrawing],
            Self::Rabbit => &[RabbitDrawing, RabbitTwitchingDrawing, RabbitLeapingDrawing],
            Self::Stargazer => &[StargazerDrawing],
            Self::Wizard => &[WizardDrawing],
            Self::Cloud => &CloudDrawings,
            Self::Island => &[IslandDrawing],
            Self::Ufo => &[UfoDrawing],
            Self::Dragon => &DragonFrames,
            Self::Rainbow => &[],
            Self::ChristmasTree => &[ChristmasTreeDrawing],
            Self::Santa => &[SleighStretchedDrawing, SleighGatheredDrawing],
            Self::PumpkinLantern => &[PumpkinLanternDrawing],
            Self::BlackCat => &[BlackCatDrawing],
            Self::Bats => &[BatsDrawing],
            Self::Ghost => &[GhostDrawing],
            Self::Skeleton => &[SkeletonDrawing],
            Self::Vampire => &[VampireDrawing],
            Self::Witch => &[WitchDrawing],
            Self::Lighthouse => &[LighthouseDrawing],
            Self::Windmill => &WindmillFrames,
            Self::Whale => &WhaleFrames,
            Self::HotAirBalloon => &[HotAirBalloonDrawing],
            Self::MeteorShower => &[MeteorShowerDrawing],
            Self::Cat => &[CatDrawing],
            Self::Dog => &[DogDrawing],
            Self::Fireworks => &[FireworksSmallDrawing, FireworksDrawing],
            Self::EasterRabbit => &[
                EasterRabbitDrawing,
                EasterRabbitTwitchingDrawing,
                EasterRabbitLeapingDrawing,
            ],
            Self::Clown => &[ClownDrawing],
        }
    }
}
/// The performers, of whom one at most is on the stage, and the wonders of the sky, likewise.
const PerformerElements: [Element; 2] = [Element::Stargazer, Element::Wizard];
const Wonders: [Element; 5] = [
    Element::Island,
    Element::Ufo,
    Element::Dragon,
    Element::Whale,
    Element::HotAirBalloon,
];
const HalloweenPerformers: [Element; 2] = [Element::Skeleton, Element::Vampire];
const HalloweenWonders: [Element; 2] = [Element::Bats, Element::Ghost];
const Landmarks: [Element; 2] = [Element::Lighthouse, Element::Windmill];
const Companions: [Element; 2] = [Element::Cat, Element::Dog];
const LandmarkNone: f64 = 0.25;
const CompanionNone: f64 = 0.68;
const HalloweenWitchChance: f64 = 0.8;
/// The chance that no performer stands on the line in a stretch of time, of
/// the performers of every day and of those of Halloween, and that no wonder
/// is in the sky.
const NoPerformerShare: f64 = 0.5;
const HalloweenPerformerNone: f64 = 0.2;
const WonderNone: f64 = 0.55;
/// What the time of day does to each element, in the order of
/// `Element::All`: by day, in the twilight and by night. For a performer or a
/// wonder of the sky the number is its weight among its kind; for another,
/// the chance that it is there in a stretch of time. An element of a festival
/// is cast by its festival.
const Casting: [[f64; 3]; Element::All.len()] = [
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
fn Chosen(
    Among: &[Element],
    Without: &[Element],
    Time: Time,
    Empty: f64,
    Lots: (f64, f64),
) -> Option<Element> {
    if Lots.0 < Empty {
        return None;
    }
    let Weights: Vec<(Element, f64)> = Among
        .iter()
        .filter(|Element| !Without.contains(Element))
        .map(|Element| (*Element, Element.Weight(Time)))
        .collect();
    let All: f64 = Weights.iter().map(|(_, Weight)| Weight).sum();
    let mut Drawn = Lots.1 * All;
    Weights
        .into_iter()
        .find(|(_, Weight)| {
            Drawn -= Weight;
            Drawn < 0.0
        })
        .map(|(Element, _)| Element)
}
fn Special(Element: Element, Time: Time, Without: &[Element]) -> Option<Element> {
    Element
        .Festival()
        .is_some_and(|Festival| Time.Festivals.Has(Festival) && !Without.contains(&Element))
        .then_some(Element)
}

fn LandmarkSpecial(Time: Time, Without: &[Element]) -> Option<Element> {
    Special(Element::ChristmasTree, Time, Without)
        .or_else(|| Special(Element::PumpkinLantern, Time, Without))
}

fn TreeAbsent(Time: Time, Without: &[Element]) -> f64 {
    if Without.contains(&Element::Tree) {
        1.0
    } else {
        1.0 - Element::Tree.Weight(Time)
    }
}

fn PerformerRoster(Time: Time, Without: &[Element]) -> &'static [Element] {
    if HalloweenPerformers
        .iter()
        .any(|Element| Special(*Element, Time, Without).is_some())
    {
        &HalloweenPerformers
    } else {
        &PerformerElements
    }
}

fn PerformerNone(Time: Time, Without: &[Element]) -> f64 {
    if PerformerRoster(Time, Without) == HalloweenPerformers {
        HalloweenPerformerNone
    } else {
        NoPerformerShare
    }
}

fn WonderRoster(Time: Time, Without: &[Element]) -> &'static [Element] {
    if HalloweenWonders
        .iter()
        .any(|Element| Special(*Element, Time, Without).is_some())
    {
        &HalloweenWonders
    } else {
        &Wonders
    }
}
fn WonderElement(Seed: u64, Slot: i64, Time: Time, Without: &[Element]) -> Option<Element> {
    Special(Element::Santa, Time, Without).or_else(|| {
        Chosen(
            WonderRoster(Time, Without),
            Without,
            Time,
            WonderNone,
            (Lot(Seed, Slot, 11), Lot(Seed, Slot, 12)),
        )
    })
}

/// A flight across the sky at intervals: its drawings and the seconds each is
/// shown, the seconds from one crossing to the next, of a crossing and of one
/// rise and fall, the purpose of its lots, and the share of the sky's height
/// it may fly in. A steady flight moves by whole cells and does not rise and
/// fall, so that its cells stay the same from one step to the next.
struct Flight {
    Frames: &'static [Drawing],
    Beat: f64,
    Every: f64,
    Crossing: f64,
    Swell: f64,
    Purpose: u64,
    Reach: f64,
    Steady: bool,
}
/// The share of the sky's height the flights and the wonders keep to.
const UpperSky: f64 = 0.5;
/// The dragon flies level by whole cells; of its drawing the wing alone moves.
const DragonFlight: Flight = Flight {
    Frames: &DragonFrames,
    Beat: WingBeat,
    Every: DragonEvery,
    Crossing: DragonCrossing,
    Swell: DragonSwell,
    Purpose: 300,
    Reach: 0.65,
    Steady: true,
};
const SleighFlight: Flight = Flight {
    Frames: &[SleighStretchedDrawing, SleighGatheredDrawing],
    Beat: Gallop,
    Every: SleighEvery,
    Crossing: SleighCrossing,
    Swell: SleighSwell,
    Purpose: 500,
    Reach: UpperSky,
    Steady: false,
};
const WitchFlight: Flight = Flight {
    Frames: &[WitchDrawing, WitchDrawing],
    Beat: 0.8,
    Every: 25.0,
    Crossing: 25.0,
    Swell: 6.0,
    Purpose: 2_000,
    Reach: UpperSky,
    Steady: false,
};
const BatFlight: Flight = Flight {
    Frames: &[BatsDrawing, BatsDrawing],
    Beat: 0.6,
    Every: 25.0,
    Crossing: 19.0,
    Swell: 4.0,
    Purpose: 3_000,
    Reach: UpperSky,
    Steady: false,
};
/// The whale swims slowly through most of the sky's height: a stroke of its
/// tail takes twelve frames.
const WhaleFlight: Flight = Flight {
    Frames: &WhaleFrames,
    Beat: 0.4,
    Every: 90.0,
    Crossing: 70.0,
    Swell: 8.0,
    Purpose: 4_000,
    Reach: 0.9,
    Steady: true,
};
/// The pose of the whale a preview shows.
const WhalePose: [Drawing; 1] = [WhaleFrames[3]];
const FireworkCycle: f64 = 5.5;
const FireworkRise: f64 = 1.6;
const MeteorCycle: f64 = 7.0;
/// The part of the day by the altitude of the Sun: day with the Sun over
/// `DayFrom` degrees, night with it under `NightUnder`, twilight between.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Hours {
    Day,
    Twilight,
    #[default]
    Night,
}
const DayFrom: f64 = 6.0;
const NightUnder: f64 = -12.0;
impl Hours {
    pub const All: [Self; 3] = [Self::Day, Self::Twilight, Self::Night];
    pub fn Name(self) -> &'static str {
        ["Day", "Twilight", "Night"][self as usize]
    }
    pub fn Of(SunAltitude: f64) -> Self {
        match SunAltitude {
            Altitude if Altitude > DayFrom => Self::Day,
            Altitude if Altitude < NightUnder => Self::Night,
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
    pub const All: [Self; 6] = [
        Self::Christmas,
        Self::Halloween,
        Self::Walpurgis,
        Self::NewYear,
        Self::Easter,
        Self::AprilFools,
    ];

    pub fn Name(self) -> &'static str {
        match self {
            Self::Christmas => "Christmas",
            Self::Halloween => "Halloween",
            Self::Walpurgis => "Walpurgis",
            Self::NewYear => "NewYear",
            Self::Easter => "Easter",
            Self::AprilFools => "AprilFools",
        }
    }
}

/// The festivals at an observing place. Easter and April Fools' Day can coincide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Festivals(u8);

impl Festivals {
    pub const Empty: Self = Self(0);

    pub const fn Only(Festival: Festival) -> Self {
        Self(1 << Festival as u8)
    }

    pub const fn Has(self, Festival: Festival) -> bool {
        self.0 & Self::Only(Festival).0 != 0
    }

    pub fn Iter(self) -> impl Iterator<Item = Festival> {
        Festival::All
            .into_iter()
            .filter(move |Festival| self.Has(*Festival))
    }

    fn At(Moment: f64, SunAltitude: f64, Longitude: f64) -> Self {
        let Local = Moment + Longitude * 240.0;
        let (Year, Month, Day) = Date(Local);
        let AfterNoon = Local.rem_euclid(86_400.0) >= 43_200.0;
        let NightBetween = |Evening, Morning| {
            SunAltitude < 0.0
                && ((AfterNoon && (Month, Day) == Evening)
                    || (!AfterNoon && (Month, Day) == Morning))
        };
        let mut Days = Self::Empty;
        for (Festival, Observed) in [
            (Festival::Christmas, Month == 12 && (24..=25).contains(&Day)),
            (Festival::Halloween, (Month, Day) == (10, 31)),
            (Festival::Walpurgis, NightBetween((4, 30), (5, 1))),
            (Festival::NewYear, NightBetween((12, 31), (1, 1))),
            (Festival::Easter, (Month, Day) == Easter(Year)),
            (Festival::AprilFools, (Month, Day) == (4, 1)),
        ] {
            if Observed {
                Days.0 |= Self::Only(Festival).0;
            }
        }
        Days
    }
}

/// Gregorian date given seconds on the observer's mean solar clock.
fn Date(Local: f64) -> (i64, i64, i64) {
    let Days = (Local / 86_400.0).floor() as i64 + 719_468;
    let Era = Days.div_euclid(146_097);
    let OfEra = Days.rem_euclid(146_097);
    let Year = (OfEra - OfEra / 1460 + OfEra / 36_524 - OfEra / 146_096) / 365;
    let OfYear = OfEra - (365 * Year + Year / 4 - Year / 100);
    let FromMarch = (5 * OfYear + 2) / 153;
    let Day = OfYear - (153 * FromMarch + 2) / 5 + 1;
    let Month = if FromMarch < 10 {
        FromMarch + 3
    } else {
        FromMarch - 9
    };
    (Era * 400 + Year + i64::from(Month <= 2), Month, Day)
}

/// Western Easter by the Gregorian computus.
fn Easter(Year: i64) -> (i64, i64) {
    let GoldenNumber = Year.rem_euclid(19);
    let Century = Year.div_euclid(100);
    let WithinCentury = Year.rem_euclid(100);
    let SolarCorrection = Century / 4;
    let LunarCorrection = (Century - (Century + 8) / 25 + 1) / 3;
    let Epact =
        (19 * GoldenNumber + Century - SolarCorrection - LunarCorrection + 15).rem_euclid(30);
    let Sunday = (32 + 2 * Century.rem_euclid(4) + 2 * (WithinCentury / 4)
        - Epact
        - WithinCentury.rem_euclid(4))
    .rem_euclid(7);
    let Shift = (GoldenNumber + 11 * Epact + 22 * Sunday) / 451;
    let Offset = Epact + Sunday - 7 * Shift + 114;
    (Offset / 31, Offset % 31 + 1)
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Time {
    pub Hours: Hours,
    pub Festivals: Festivals,
    pub SunAltitude: f64,
}
impl Time {
    pub fn At(Moment: f64, SunAltitude: f64, Longitude: f64) -> Self {
        Self {
            Hours: Hours::Of(SunAltitude),
            Festivals: Festivals::At(Moment, SunAltitude, Longitude),
            SunAltitude,
        }
    }
}
/// A number from 0 up to 1 drawn by lot from a seed, a stretch of time and a purpose.
fn Lot(Seed: u64, Slot: i64, Purpose: u64) -> f64 {
    let mut Value = Seed
        ^ (Slot as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ Purpose.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    Value = (Value ^ (Value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    Value = (Value ^ (Value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    Value ^= Value >> 31;
    (Value >> 11) as f64 / (1u64 << 53) as f64
}
/// A drawing at a place: its left and top in pixels, which may lie outside the picture.
struct Placed {
    Drawing: Drawing,
    Left: i64,
    Top: i64,
    /// Drawn facing left.
    Mirrored: bool,
}
impl Placed {
    fn Wide(&self) -> i64 {
        self.Drawing.Width() as i64
    }
    /// Samples in the picture's two-by-four grid, with their ink characters.
    fn Pixels(&self) -> impl Iterator<Item = (i64, i64, u8)> + '_ {
        let Wide = self.Wide();
        (0..self.Drawing.Height() * 2).flat_map(move |Down| {
            self.Drawing
                .SampleRow(Down)
                .bytes()
                .enumerate()
                .filter(|(_, Pixel)| *Pixel != b'.')
                .map(move |(Across, Pixel)| {
                    let Across = Across as i64;
                    let Across = if self.Mirrored {
                        Wide - 1 - Across
                    } else {
                        Across
                    };
                    (self.Left + Across, self.Top * 2 + Down as i64, Pixel)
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
    fn Of(Element: Element) -> Self {
        if Element.Festival().is_some() {
            Self::Festival
        } else {
            Self::Ordinary
        }
    }

    fn OfDrawing(Drawing: Drawing, Time: Time) -> Self {
        let Festive = Element::All.into_iter().any(|Element| {
            Element
                .Festival()
                .is_some_and(|Festival| Time.Festivals.Has(Festival))
                && Element.Drawings().contains(&Drawing)
        });
        if Festive {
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
    Priority: Priority,
    Order: u64,
    Object: SceneObject,
}

/// The stage of one moment, as the quarters of each cell that a figure or a cloud covers.
pub struct Stage {
    Columns: usize,
    /// Rows of sky; the row after them holds the horizon line.
    Sky: usize,
    Figures: Vec<u8>,
    Clouds: Vec<u8>,
    /// The ink at each dot of a cell, counted from 1 in `Tones`; 0 is transparent.
    Tones: Vec<[u8; 8]>,
    /// The band of the rainbow at each quarter of a cell, counted from 1; 0 where there is none.
    Rainbow: Vec<[u8; 4]>,
}
impl Stage {
    fn Empty(Columns: usize, Sky: usize) -> Self {
        Self {
            Columns,
            Sky,
            Figures: vec![0; Columns * (Sky + 1)],
            Clouds: vec![0; Columns * (Sky + 1)],
            Tones: vec![[0; 8]; Columns * (Sky + 1)],
            Rainbow: vec![[0; 4]; Columns * (Sky + 1)],
        }
    }
    /// The stage over a picture of `columns` by `sky` rows of sky and one
    /// row of horizon line, at a moment in seconds, for the lots of `seed`.
    /// `time` is the part of the day and the festival of the date; the
    /// elements `without` are kept away.
    pub fn At(
        Columns: usize,
        Sky: usize,
        Moment: f64,
        Seed: u64,
        Time: Time,
        Without: &[Element],
        Limits: Limits,
    ) -> Self {
        let mut Stage = Self::Empty(Columns, Sky);
        let Slot = (Moment / SceneSeconds).floor() as i64;
        let Cast = Stage.Cast(Seed, Slot, Moment, Time, Without, Limits);
        let Spans: Vec<_> = Cast
            .iter()
            .filter_map(|Candidate| match &Candidate.Object {
                SceneObject::Standing(Placed) => {
                    Some((Placed.Left / 2, (Placed.Left + Placed.Wide()) / 2))
                }
                _ => None,
            })
            .collect();
        for Candidate in Cast {
            match Candidate.Object {
                SceneObject::Rainbow => {
                    let Radius = Stage.Radius();
                    let Width = Columns as f64;
                    let Inset = (Radius + RainbowEdgeRoom).max(Width * 0.25);
                    let Centre = Inset + (Width - 2.0 * Inset) * Lot(Seed, Slot, 16);
                    Stage.Arch(Centre, Radius);
                }
                SceneObject::Cloud(Cloud) => Stage.Lay(&Cloud, false),
                SceneObject::Standing(Figure) | SceneObject::Figure(Some(Figure)) => {
                    Stage.Lay(&Figure, true)
                }
                SceneObject::Figure(None) => {}
                SceneObject::Rabbit(Figure) => {
                    let Placed = Stage.Rabbit(Figure, Seed, Slot, Moment, &Spans);
                    Stage.Lay(&Placed, true);
                }
            }
        }
        Stage
    }

    fn Cast(
        &self,
        Seed: u64,
        Slot: i64,
        Moment: f64,
        Time: Time,
        Without: &[Element],
        Limits: Limits,
    ) -> Vec<Candidate> {
        if Limits.MaxObjects == 0
            || (Time.Festivals == Festivals::Empty
                && Lot(Seed, Slot, 41) < Limits.EmptyPercent as f64 / MaxPercent as f64)
        {
            return Vec::new();
        }
        let Allowed = |Element: Element| !Without.contains(&Element);
        let mut Candidates = Vec::new();
        let mut Push = |Priority, Object| {
            let Order = Candidates.len() as u64;
            Candidates.push(Candidate {
                Priority,
                Order,
                Object,
            });
        };

        if Allowed(Element::Rainbow) && Lot(Seed, Slot, 15) < Element::Rainbow.Weight(Time) {
            Push(Priority::Ordinary, SceneObject::Rainbow);
        }
        if Allowed(Element::Cloud) {
            for Cloud in self.Drifting(Seed, Slot, Moment, Time) {
                Push(Priority::Ordinary, SceneObject::Cloud(Cloud));
            }
        }
        if let Some(Wonder) = WonderElement(Seed, Slot, Time, Without) {
            Push(
                Priority::Of(Wonder),
                SceneObject::Figure(self.PlaceWonder(Wonder, Seed, Slot, Moment)),
            );
        }
        if let Some(Witch) = self.Witch(Seed, Slot, Moment, Time, Without) {
            Push(Priority::Witch, SceneObject::Figure(Some(Witch)));
        }
        let Since = Moment - Slot as f64 * SceneSeconds;
        if Allowed(Element::MeteorShower)
            && Lot(Seed, Slot, 34) < Element::MeteorShower.Weight(Time)
        {
            Push(
                Priority::Ordinary,
                SceneObject::Figure(self.Meteors(Seed, Slot, Since)),
            );
        }
        if Special(Element::Fireworks, Time, Without).is_some() {
            for Burst in 0..3 {
                Push(
                    Priority::Festival,
                    SceneObject::Figure(self.Firework(Seed, Slot, Since, Burst)),
                );
            }
        }
        let Standing = self.Standing(Seed, Slot, Moment, Time, Without);
        for Placed in Standing {
            Push(
                Priority::OfDrawing(Placed.Drawing, Time),
                SceneObject::Standing(Placed),
            );
        }
        let Figure = Special(Element::EasterRabbit, Time, Without).or_else(|| {
            (Allowed(Element::Rabbit) && Lot(Seed, Slot, 8) < Element::Rabbit.Weight(Time))
                .then_some(Element::Rabbit)
        });
        if let Some(Figure) = Figure.filter(|Element| self.Fits(Element.Drawings()[0])) {
            // Reserve the rabbit's slot before placing it beside the selected standing figures.
            Push(Priority::Of(Figure), SceneObject::Rabbit(Figure));
        }

        Candidates.sort_unstable_by(|Left, Right| {
            Left.Priority.cmp(&Right.Priority).then_with(|| {
                Lot(Seed, Slot, 7_000 + Left.Order).total_cmp(&Lot(Seed, Slot, 7_000 + Right.Order))
            })
        });
        let Maximum = Limits.MaxObjects as usize;
        let Count = if Time.Festivals == Festivals::Empty {
            1 + (Lot(Seed, Slot, 42) * Maximum as f64) as usize
        } else {
            Maximum
        };
        Candidates.truncate(Count);
        Candidates.sort_unstable_by_key(|Candidate| Candidate.Order);
        Candidates
    }
    fn Fits(&self, Drawing: Drawing) -> bool {
        (Drawing.Height() / 2 - 1) as f64 <= self.Sky as f64 * HeightMost
            && Drawing.Width() / 2 + 2 <= self.Columns
    }
    /// The top of a drawing whose feet are in the row of the horizon line.
    fn Footed(&self, Drawing: Drawing) -> i64 {
        (self.Sky as i64 + 1) * 2 - Drawing.Height() as i64
    }
    /// A standing drawing with its middle at a share of the width, kept inside the picture.
    fn Stood(&self, Drawing: Drawing, Share: f64, Mirrored: bool) -> Placed {
        let Wide = Drawing.Width() / 2;
        let Middle = (self.Columns as f64 * Share) as usize;
        let Left = Middle
            .saturating_sub(Wide / 2)
            .clamp(1, self.Columns - Wide - 1);
        Placed {
            Drawing,
            Left: Left as i64 * 2,
            Top: self.Footed(Drawing),
            Mirrored,
        }
    }
    /// Who stands on the horizon in this stretch of time: a tree, by night
    /// with an owl in it, and one of the stargazer and the wizard, each
    /// by lot. A figure that would touch one already standing stays away.
    fn Standing(
        &self,
        Seed: u64,
        Slot: i64,
        Moment: f64,
        Time: Time,
        Without: &[Element],
    ) -> Vec<Placed> {
        let Turned = Lot(Seed, Slot, 1) < 0.5;
        let Side = |Share: f64| if Turned { 1.0 - Share } else { Share };
        let Allowed = |Element: Element| !Without.contains(&Element);
        let mut Wanted = Vec::new();
        let Grove = Side(0.10 + 0.16 * Lot(Seed, Slot, 3));
        let Landmark = LandmarkSpecial(Time, Without).or_else(|| {
            if Lot(Seed, Slot, 2) < 1.0 - TreeAbsent(Time, Without) {
                Some(Element::Tree)
            } else {
                Chosen(
                    &Landmarks,
                    Without,
                    Time,
                    LandmarkNone,
                    (Lot(Seed, Slot, 35), Lot(Seed, Slot, 36)),
                )
            }
        });
        // The owl has no place of its own: by night it sits in the crown of the tree.
        let Owl = Allowed(Element::Owl) && Lot(Seed, Slot, 6) < Element::Owl.Weight(Time);
        if let Some(Element) = Landmark {
            let Blinking =
                (Moment + 60.0 * Lot(Seed, Slot, 7)).rem_euclid(TwitchEvery * 1.7) < TwitchSeconds;
            // The sails of the windmill turn: its drawings take turns.
            let Turned = (Moment / WindmillBeat)
                .floor()
                .rem_euclid(WindmillFrames.len() as f64);
            let Drawing = match Element {
                Element::Tree if Owl && Blinking => OwlBlinkingDrawing,
                Element::Tree if Owl => OwlDrawing,
                Element::Windmill => WindmillFrames[Turned as usize],
                Element => Element.Drawings()[0],
            };
            Wanted.push((Drawing, Grove, false));
        }
        let Lots = (Lot(Seed, Slot, 4), Lot(Seed, Slot, 17));
        let Performer = Special(Element::Clown, Time, Without)
            .or_else(|| {
                Chosen(
                    PerformerRoster(Time, Without),
                    Without,
                    Time,
                    PerformerNone(Time, Without),
                    Lots,
                )
            })
            .map(|Element| Element.Drawings()[0]);
        if let Some(Drawing) = Performer {
            // The performer faces the middle of the picture.
            Wanted.push((Drawing, Side(0.66 + 0.16 * Lot(Seed, Slot, 5)), !Turned));
        }
        let Companion = Special(Element::BlackCat, Time, Without).or_else(|| {
            Chosen(
                &Companions,
                Without,
                Time,
                CompanionNone,
                (Lot(Seed, Slot, 37), Lot(Seed, Slot, 38)),
            )
        });
        if let Some(Element) = Companion {
            Wanted.push((
                Element.Drawings()[0],
                Side(0.88 + 0.10 * Lot(Seed, Slot, 39)),
                !Turned,
            ));
        }
        let mut Standing: Vec<Placed> = Vec::new();
        for (Drawing, Share, Mirrored) in Wanted {
            if !self.Fits(Drawing) {
                continue;
            }
            let Placed = self.Stood(Drawing, Share, Mirrored);
            let (Left, Right) = (Placed.Left, Placed.Left + Placed.Wide());
            // Two columns of sky stay between two figures.
            let Apart = Standing
                .iter()
                .all(|Other| Left >= Other.Left + Other.Wide() + 4 || Other.Left >= Right + 4);
            if Apart {
                Standing.push(Placed);
            }
        }
        Standing
    }
    /// The clouds of this stretch of time, each where the wind has carried it.
    fn Drifting(&self, Seed: u64, Slot: i64, Moment: f64, Time: Time) -> Vec<Placed> {
        // Of the stretches of time with clouds, four in seven have one and the others two.
        let Chance = Element::Cloud.Weight(Time);
        let Count = match Lot(Seed, Slot, 9) {
            Lot if Lot < 1.0 - Chance => 0,
            Lot if Lot < 1.0 - Chance * 3.0 / 7.0 => 1,
            _ => 2,
        };
        let Eastward = Lot(Seed, Slot, 10) < 0.5;
        (0..Count)
            .filter_map(|Cloud| {
                let Purpose = 20 + Cloud * 4;
                let Drawing =
                    CloudDrawings[(Lot(Seed, Slot, Purpose) * CloudDrawings.len() as f64) as usize];
                let (Wide, Tall) = (Drawing.Width() as f64 / 2.0, Drawing.Height() / 2);
                // Clouds keep to the upper half, over the heads of the figures.
                let Room = (self.Sky / 2).checked_sub(Tall)?;
                let Row = 1 + (Lot(Seed, Slot, Purpose + 1) * Room as f64) as i64;
                let Speed = Drift.0 + (Drift.1 - Drift.0) * Lot(Seed, Slot, Purpose + 2);
                let Span = self.Columns as f64 + Wide;
                let Carried =
                    (Lot(Seed, Slot, Purpose + 3) * Span + Speed * Moment).rem_euclid(Span);
                let Left = if Eastward {
                    Carried - Wide
                } else {
                    self.Columns as f64 - Carried
                };
                Some(Placed {
                    Drawing,
                    Left: (Left * 2.0).floor() as i64,
                    Top: Row * 2,
                    Mirrored: false,
                })
            })
            .collect()
    }
    /// Rows of sky over the heads of the figures a drawing of the sky may start in.
    fn Room(&self, Drawing: Drawing) -> Option<usize> {
        self.RoomWithin(Drawing, UpperSky)
    }
    /// Rows a drawing may start in when it keeps to the upper `reach` of the sky's height.
    fn RoomWithin(&self, Drawing: Drawing, Reach: f64) -> Option<usize> {
        ((self.Sky as f64 * Reach) as usize).checked_sub(Drawing.Height() / 2)
    }
    /// A flight at a moment `since` seconds into the stretch of time; none between two crossings.
    fn Flying(&self, Seed: u64, Slot: i64, Since: f64, Flight: &Flight) -> Option<Placed> {
        let Wide = Flight.Frames[0].Width() / 2;
        let Room = self.RoomWithin(Flight.Frames[0], Flight.Reach)?;
        let Pass = (Since / Flight.Every).floor() as i64;
        let Within = Since - Pass as f64 * Flight.Every;
        if Within >= Flight.Crossing {
            return None;
        }
        let Purpose = Flight.Purpose + Pass as u64 * 2;
        let Leftward = Lot(Seed, Slot, Purpose) < 0.5;
        let Row = 1 + (Lot(Seed, Slot, Purpose + 1) * Room as f64) as i64;
        let Flown = (self.Columns + Wide) as f64 * Within / Flight.Crossing;
        let Left = if Leftward {
            self.Columns as f64 - Flown
        } else {
            Flown - Wide as f64
        };
        let Frame = (Within / Flight.Beat).floor() as usize % Flight.Frames.len();
        let (Left, Swell) = if Flight.Steady {
            (Left.round() as i64 * 2, 0)
        } else {
            let Swell = (Within / Flight.Swell * std::f64::consts::TAU)
                .sin()
                .round() as i64;
            ((Left * 2.0).round() as i64, Swell)
        };
        Some(Placed {
            Drawing: Flight.Frames[Frame],
            Left,
            Top: Row * 2 + Swell,
            Mirrored: Leftward,
        })
    }
    #[cfg(test)]
    fn Wonder(
        &self,
        Seed: u64,
        Slot: i64,
        Moment: f64,
        Time: Time,
        Without: &[Element],
    ) -> Option<Placed> {
        self.PlaceWonder(
            WonderElement(Seed, Slot, Time, Without)?,
            Seed,
            Slot,
            Moment,
        )
    }
    fn PlaceWonder(&self, Wonder: Element, Seed: u64, Slot: i64, Moment: f64) -> Option<Placed> {
        let Since = Moment - Slot as f64 * SceneSeconds;
        // A flight has its own share of the sky's height and needs no free place to hover in.
        if let Some(Flight) = Wonder.Flight() {
            return self.Flying(Seed, Slot, Since, Flight);
        }
        let Drawing = Wonder.Drawings()[0];
        let Wide = Drawing.Width() / 2;
        let Room = self.Room(Drawing)?;
        let Free = self.Columns.checked_sub(Wide + 2)?;
        match Wonder {
            Element::Island | Element::Ghost | Element::HotAirBalloon => {
                let Left = 1 + (Lot(Seed, Slot, 13) * Free as f64) as i64;
                let Row = 1 + (Lot(Seed, Slot, 14) * Room as f64) as i64;
                let Bob = (Since / IslandBobSeconds * std::f64::consts::TAU)
                    .sin()
                    .round() as i64;
                Some(Placed {
                    Drawing,
                    Left: Left * 2,
                    Top: Row * 2 + Bob,
                    Mirrored: false,
                })
            }
            Element::Ufo => {
                let Cycle = (Since / UfoCycle).floor() as i64;
                let Within = Since - Cycle as f64 * UfoCycle;
                // The place the UFO hovers at in a cycle: cells from the left and rows from the top.
                let Spot = |Cycle: i64| {
                    let Purpose = 200 + Cycle as u64 * 2;
                    (
                        1.0 + Lot(Seed, Slot, Purpose) * Free as f64,
                        1.0 + Lot(Seed, Slot, Purpose + 1) * Room as f64,
                    )
                };
                let To = Spot(Cycle);
                let From = match Cycle {
                    // It comes in from an edge.
                    0 if Lot(Seed, Slot, 199) < 0.5 => (-(Wide as f64), To.1),
                    0 => (self.Columns as f64, To.1),
                    Cycle => Spot(Cycle - 1),
                };
                let Share = (Within / UfoGlide).min(1.0);
                let Eased = Share * Share * (3.0 - 2.0 * Share);
                let Sway = if Share < 1.0 {
                    0
                } else {
                    (Within / UfoSwaySeconds * std::f64::consts::TAU)
                        .sin()
                        .round() as i64
                };
                Some(Placed {
                    Drawing,
                    Left: ((From.0 + (To.0 - From.0) * Eased) * 2.0).round() as i64,
                    Top: ((From.1 + (To.1 - From.1) * Eased) * 2.0).round() as i64 + Sway,
                    Mirrored: false,
                })
            }
            Wonder => self.Flying(Seed, Slot, Since, Wonder.Flight()?),
        }
    }
    fn Witch(
        &self,
        Seed: u64,
        Slot: i64,
        Moment: f64,
        Time: Time,
        Without: &[Element],
    ) -> Option<Placed> {
        let Since = Moment - Slot as f64 * SceneSeconds;
        if Lot(Seed, Slot, 40) >= Element::Witch.Chance(Time, Without) {
            return None;
        }
        self.Flying(Seed, Slot, Since, Element::Witch.Flight()?)
    }
    fn Firework(&self, Seed: u64, Slot: i64, Since: f64, Burst: u8) -> Option<Placed> {
        let Clock = Since + f64::from(Burst) * FireworkCycle / 3.0;
        let Cycle = (Clock / FireworkCycle).floor() as u64;
        let Within = Clock.rem_euclid(FireworkCycle);
        let Drawing = if Within < FireworkRise {
            FireworksSmallDrawing
        } else {
            FireworksDrawing
        };
        let Room = self.Room(Drawing)?;
        let Lane = self.Columns / 3;
        let Spread = Lane.saturating_sub(Drawing.Width() / 2);
        let Purpose = 5_000 + Cycle * 6 + u64::from(Burst) * 2;
        let Left = (usize::from(Burst) * Lane * 2) as i64
            + (Lot(Seed, Slot, Purpose) * Spread as f64 * 2.0) as i64;
        let Top = (Lot(Seed, Slot, Purpose + 1) * (Room + 1) as f64 * 2.0) as i64;
        Some(Placed {
            Drawing,
            Left,
            Top,
            Mirrored: Burst % 2 == 1,
        })
    }
    fn Meteors(&self, Seed: u64, Slot: i64, Since: f64) -> Option<Placed> {
        let Room = self.Room(MeteorShowerDrawing)?;
        let Cycle = (Since / MeteorCycle).floor() as u64;
        let Phase = Since.rem_euclid(MeteorCycle) / MeteorCycle;
        let Width = self.Columns as f64 * 2.0;
        let Across = ((Lot(Seed, Slot, 6_000 + Cycle) + Phase) * Width).rem_euclid(Width);
        let Top = (Phase * Room as f64 * 2.0) as i64;
        Some(Placed {
            Drawing: MeteorShowerDrawing,
            Left: Across as i64,
            Top,
            Mirrored: false,
        })
    }
    /// The outer radius of the rainbow in a picture of this size, in cell widths.
    fn Radius(&self) -> f64 {
        (self.Sky as f64 * RainbowByHeight).min(self.Columns as f64 * RainbowByWidth)
    }
    /// Marks the bands of a rainbow that stands on the horizon line around `centre`.
    fn Arch(&mut self, Centre: f64, Radius: f64) {
        if Radius < RainbowLeast {
            return;
        }
        for Row in 0..self.Sky {
            for Column in 0..self.Columns {
                for Quarter in 0..4 {
                    // The middle of the quarter, in cell widths from the left and over the line.
                    let Across = Column as f64 + (Quarter % 2) as f64 * 0.5 + 0.25;
                    let Over = ((self.Sky - Row) * 2 - Quarter / 2) as f64 - 0.5;
                    let Inside = Radius - (Across - Centre).hypot(Over);
                    if (0.0..BandColours.len() as f64).contains(&Inside) {
                        self.Rainbow[Row * self.Columns + Column][Quarter] = 1 + Inside as u8;
                    }
                }
            }
        }
    }
    /// A cell of the sky with the rainbow in it. A cell shows two colours:
    /// the two most of its quarters have; each other quarter takes the nearer.
    fn Arched(
        &self,
        Index: usize,
        (Glyph, Fore, Ground): (char, Colour, Colour),
        Fine: bool,
    ) -> (char, Colour, Colour) {
        let Bands = self.Rainbow[Index];
        if Bands == [0; 4] {
            return (Glyph, Fore, Ground);
        }
        // A character that is no quarter block lights no quarter: a star gives way to the rainbow.
        let Lit = QuarterMarks.iter().position(|Quarter| *Quarter == Glyph);
        let Under = |Quarter: usize| match Lit {
            Some(Lit) if Lit >> Quarter & 1 == 1 => Fore,
            _ => Ground,
        };
        let Edge = Bands.contains(&0);
        let Colours: [Colour; 4] = std::array::from_fn(|Quarter| match Bands[Quarter] {
            0 => Under(Quarter),
            Band if Fine && Edge => Mix(
                Under(Quarter),
                BandColours[Band as usize - 1],
                BandEdgeShare,
            ),
            Band if Fine => Mix(Under(Quarter), BandColours[Band as usize - 1], BandShare),
            // The palette of 256 colours has an entry for each band by itself.
            Band => BandColours[Band as usize - 1],
        });
        Reduced(Colours, 0)
    }
    /// A resting place of the rabbit: a first column drawn by lot, moved beside a figure it would stand in.
    fn Rest(&self, Wide: i64, Seed: u64, Slot: i64, Cycle: i64, Spans: &[(i64, i64)]) -> i64 {
        let Most = self.Columns as i64 - Wide - 1;
        let mut Place = 1 + (Lot(Seed, Slot, 100 + Cycle as u64) * (Most - 1) as f64) as i64;
        for (Left, Right) in Spans {
            if Place + Wide + 1 > *Left && Place < Right + 1 {
                // The nearer side that has room.
                let (Before, After) = (Left - Wide - 1, Right + 1);
                let Nearer = (Place - Before).abs() <= (After - Place).abs();
                Place = if (Nearer && Before >= 1) || After > Most {
                    Before
                } else {
                    After
                };
            }
        }
        Place.clamp(1, Most)
    }
    /// The rabbit at this moment: resting, an ear twitching now and then, or
    /// hopping to its next resting place. It enters from an edge.
    fn Rabbit(
        &self,
        Element: Element,
        Seed: u64,
        Slot: i64,
        Moment: f64,
        Spans: &[(i64, i64)],
    ) -> Placed {
        let Since = Moment - Slot as f64 * SceneSeconds;
        let Cycle = (Since / RabbitCycle).floor() as i64;
        let Within = Since - Cycle as f64 * RabbitCycle;
        let [Sitting, Twitch, Leaping] = Element.Drawings() else {
            unreachable!("Three rabbit poses")
        };
        let Wide = Sitting.Width() as i64 / 2;
        let From = if Cycle == 0 {
            if Lot(Seed, Slot, 99) < 0.5 {
                -Wide
            } else {
                self.Columns as i64
            }
        } else {
            self.Rest(Wide, Seed, Slot, Cycle - 1, Spans)
        };
        let To = self.Rest(Wide, Seed, Slot, Cycle, Spans);
        let Way = (To - From) as f64;
        let Hops = (Way.abs() / HopCells).ceil().max(1.0);
        let Hop = HopSeconds.min((RabbitCycle - RestLeast) / Hops);
        // It faces the way it last went.
        let Mirrored = Way < 0.0;
        if Within >= Hops * Hop {
            let Twitching =
                (Within + 9.0 * Lot(Seed, Slot, 98)).rem_euclid(TwitchEvery) < TwitchSeconds;
            let Drawing = if Twitching { *Twitch } else { *Sitting };
            return Placed {
                Drawing,
                Left: To * 2,
                Top: self.Footed(Drawing),
                Mirrored,
            };
        }
        let (Done, Phase) = ((Within / Hop).floor(), (Within / Hop).fract());
        let Step = Way / Hops;
        if !(0.15..0.85).contains(&Phase) {
            // On the ground between two leaps.
            let Landed = From as f64 + Step * (Done + Phase.round());
            return Placed {
                Drawing: *Sitting,
                Left: Landed.round() as i64 * 2,
                Top: self.Footed(*Sitting),
                Mirrored,
            };
        }
        let Flown = (Phase - 0.15) / 0.7;
        let Across = From as f64 + Step * (Done + Flown);
        // The leap rises one pixel, two at its height.
        let Lift = if (0.3..0.7).contains(&Flown) { 2 } else { 1 };
        Placed {
            Drawing: *Leaping,
            Left: (Across * 2.0).round() as i64,
            Top: self.Footed(*Leaping) - Lift,
            Mirrored,
        }
    }
    /// Marks the quarters a drawing covers, and for a figure the ink of its dots.
    fn Lay(&mut self, Placed: &Placed, Figure: bool) {
        let (Columns, Rows) = (self.Columns as i64, self.Sky as i64 + 1);
        for (Across, Down, Pixel) in Placed.Pixels() {
            if !(0..Columns * 2).contains(&Across) || !(0..Rows * 4).contains(&Down) {
                continue;
            }
            let Cell = (Down / 4 * Columns + Across / 2) as usize;
            let Quarter = 1 << (Across % 2 + Down % 4 / 2 * 2);
            if Figure {
                let Tone = ToneTable.iter().position(|Tone| Tone.Pixel == Pixel);
                self.Figures[Cell] |= Quarter;
                let Dot = (Across % 2 + Down % 4 * 2) as usize;
                self.Tones[Cell][Dot] = Tone.map_or(1, |Tone| Tone as u8 + 1);
            } else {
                self.Clouds[Cell] |= Quarter;
            }
        }
    }
    /// A cell of the sky as it shows with the stage in front of it: its
    /// character, the colour of the character and the ground. A cell the
    /// stage does not touch stays as it is.
    pub fn Over(
        &self,
        Column: usize,
        Row: usize,
        Glyph: char,
        Fore: Colour,
        Ground: Colour,
        Fine: bool,
    ) -> (char, Colour, Colour) {
        let Some(&Figure) = self.Figures.get(Row * self.Columns + Column) else {
            return (Glyph, Fore, Ground);
        };
        let Cloud = self.Clouds[Row * self.Columns + Column] & !Figure;
        // The rainbow is behind the clouds and the figures.
        let (Glyph, Fore, Ground) = if Row < self.Sky {
            self.Arched(Row * self.Columns + Column, (Glyph, Fore, Ground), Fine)
        } else {
            (Glyph, Fore, Ground)
        };
        if Figure == 0 && Cloud == 0 {
            return (Glyph, Fore, Ground);
        }
        let Paint = self.Tones[Row * self.Columns + Column];
        // Keep the horizon glyph and shade its ground only where the figure touches it.
        if Row == self.Sky {
            let Foot = Paint.iter().copied().find(|Tone| *Tone != 0);
            return match Foot {
                Some(Tone) => {
                    let Coverage = Paint.iter().filter(|Sample| **Sample != 0).count();
                    let Contact = Mix(
                        Ground,
                        Toned(Tone, Ground, Fine),
                        Coverage as f32 / Paint.len() as f32,
                    );
                    (Glyph, Fore, Contact)
                }
                None => (Glyph, Fore, Ground),
            };
        }
        // What shows of the sky where neither stands: the colour most of those quarters have.
        let Lit = QuarterMarks.iter().position(|Quarter| *Quarter == Glyph);
        let Open = !(Figure | Cloud) & 15u8;
        let Behind = match Lit {
            Some(Lit) if (Lit as u8 & Open).count_ones() * 2 > Open.count_ones() => Fore,
            _ => Ground,
        };
        let mut Veil = Veiled(Behind, Fine);
        if Fine && Cloud != 15 {
            Veil = Mix(Behind, Veil, CloudEdgeShare);
        }
        if Figure == 0 {
            return match Cloud {
                15 => (' ', Veil, Veil),
                Cloud => (QuarterMarks[Cloud as usize], Veil, Behind),
            };
        }
        // Behind a figure there is cloud where the cloud holds more of the cell than the sky.
        let Back = if Cloud.count_ones() > Open.count_ones() {
            Veil
        } else {
            Behind
        };
        FigureCell(Paint, Back, Fine)
    }
}

fn IsLight(Tone: u8) -> bool {
    Tone != 0 && ToneTable[Tone as usize - 1].Light
}

/// Thin strokes use dots. Solid areas use blocks, with the edges of partial blocks tinted by the sky.
fn FigureCell(Paint: [u8; 8], Back: Colour, Fine: bool) -> (char, Colour, Colour) {
    let Pairs = [
        [Paint[0], Paint[2]],
        [Paint[1], Paint[3]],
        [Paint[4], Paint[6]],
        [Paint[5], Paint[7]],
    ];
    let Partial = Pairs.iter().any(|Pair| (Pair[0] == 0) != (Pair[1] == 0));
    if Partial && Paint.iter().filter(|Tone| **Tone != 0).count() <= 5 {
        let mut Dots = 0;
        for (At, _) in Paint.iter().enumerate().filter(|(_, Tone)| **Tone != 0) {
            Dots |= DotBit(At % 2, At / 2);
        }
        let Ink = Paint
            .iter()
            .copied()
            .filter(|Tone| *Tone != 0)
            .max_by_key(|Tone| {
                (
                    IsLight(*Tone),
                    Paint.iter().filter(|Sample| *Sample == Tone).count(),
                )
            })
            .expect("A partial quarter has ink");
        return (Braille(Dots), Toned(Ink, Back, Fine), Back);
    }
    let mut Lights = 0;
    let Colours = std::array::from_fn(|Quarter| {
        let [Upper, Lower] = Pairs[Quarter];
        if let Some(Light) = Pairs[Quarter].into_iter().find(|Tone| IsLight(*Tone)) {
            Lights |= 1 << Quarter;
            return Toned(Light, Back, Fine);
        }
        match (Upper, Lower) {
            (0, 0) => Back,
            (0, Ink) | (Ink, 0) if Fine => Mix(Back, Toned(Ink, Back, true), FigureEdgeShare),
            (Ink, Other) if Fine && Ink != Other => {
                Mix(Toned(Ink, Back, true), Toned(Other, Back, true), 0.5)
            }
            (Upper, Lower) => Toned(Upper.max(Lower), Back, Fine),
        }
    });
    Reduced(Colours, Lights)
}
/// A cell of four quarters in the two colours a cell can show: the two that
/// count most, each other quarter taking the nearer. A colour counts by its
/// quarters, and those of `kept` count before all others.
fn Reduced(Colours: [Colour; 4], Kept: u8) -> (char, Colour, Colour) {
    let Weight = |Colour: Colour| -> usize {
        (0..4)
            .filter(|Quarter| Colours[*Quarter] == Colour)
            .map(|Quarter| if Kept >> Quarter & 1 == 1 { 5 } else { 1 })
            .sum()
    };
    let mut Ranked = Colours;
    Ranked.sort_by_key(|Colour| std::cmp::Reverse(Weight(*Colour)));
    let First = Ranked[0];
    let Some(Second) = Ranked.into_iter().find(|Colour| *Colour != First) else {
        return (' ', First, First);
    };
    let Far = |From: Colour, To: Colour| -> i32 {
        From.iter()
            .zip(To)
            .map(|(From, To)| (i32::from(*From) - i32::from(To)).pow(2))
            .sum()
    };
    let Nearer = (0..4)
        .filter(|Quarter| Far(Colours[*Quarter], First) <= Far(Colours[*Quarter], Second))
        .fold(0usize, |Quarters, Quarter| Quarters | 1 << Quarter);
    // The ground carries the colour that holds more of the cell.
    match Nearer {
        15 => (' ', First, First),
        Nearer if Nearer.count_ones() >= 2 => (QuarterMarks[15 - Nearer], Second, First),
        Nearer => (QuarterMarks[Nearer], First, Second),
    }
}
/// The colour of a figure's pixel in front of this air: its own, dimmer by
/// night and with a little of the air in it; a light is its own colour.
fn Toned(Tone: u8, Back: Colour, Fine: bool) -> Colour {
    let Tone = &ToneTable[Tone as usize - 1];
    // The palette of 256 colours has one entry for each colour of the drawings.
    if !Fine || Tone.Light {
        return Tone.Colour;
    }
    let Light = (Back.iter().map(|Part| f32::from(*Part)).sum::<f32>() / 3.0 / LightFrom).min(1.0);
    let Share = NightShare + (1.0 - NightShare) * Light;
    Mix(Tone.Colour, Back, AirShare).map(|Part| (f32::from(Part) * Share) as u8)
}
/// The colour of a cloud in front of this air: more silver the lighter the air is.
fn Veiled(Under: Colour, Fine: bool) -> Colour {
    let Light = Under.iter().map(|Part| f32::from(*Part)).sum::<f32>() / 765.0;
    let Veil = Mix(
        Under,
        Silver,
        CloudShares.0 + (CloudShares.1 - CloudShares.0) * Light,
    );
    if Fine {
        return Veil;
    }
    let Ground = Entry(Under);
    if Entry(Veil) != Ground {
        Veil
    } else if Ground == IndexedCloud.1 {
        Silver
    } else {
        IndexedCloud.0
    }
}

/// The entry of the 256-colour palette a band of the rainbow takes; none for another colour.
pub fn BandEntry(Colour: Colour) -> Option<u8> {
    BandColours
        .iter()
        .position(|Band| *Band == Colour)
        .map(|Band| BandEntries[Band])
}
/// The entry of the 256-colour palette for a colour of the sky clock or of its stage.
pub fn Entry(Colour: Colour) -> u8 {
    match AccentEntry(Colour) {
        Some(Explicit) => Explicit,
        // Non-accent colours use the scene palette.
        None => crate::Canvas::Entry(Colour),
    }
}

/// Indexed stage inks retain their own colours over the quiet sky.
pub fn AccentEntry(Colour: Colour) -> Option<u8> {
    if Colour == IndexedCloud.0 {
        return Some(IndexedCloud.1);
    }
    BandEntry(Colour).or_else(|| {
        ToneTable
            .iter()
            .find(|Tone| Tone.Colour == Colour)
            .map(|Tone| Tone.Entry)
    })
}
/// A picture of one element by itself: its poses side by side before a plain
/// sky, on the horizon line where it stands. `fine` is as for `Stage::Over`.
pub fn Preview(Element: Element, Fine: bool) -> Vec<Vec<Cell>> {
    // A figure whose drawings are the frames of one motion is shown in one of them.
    let Drawings: &[Drawing] = match Element {
        Element::Whale => &WhalePose,
        Element::Dragon => &DragonFrames[..1],
        Element::Windmill => &WindmillFrames[..1],
        Element => Element.Drawings(),
    };
    let (Sky, mut Stage) = if Element == Element::Rainbow {
        let mut Stage = Stage::Empty(64, 16);
        Stage.Arch(32.0, Stage.Radius());
        (DaySky, Stage)
    } else {
        let Columns = Drawings
            .iter()
            .map(|Drawing| Drawing.Width() / 2 + 2)
            .sum::<usize>()
            + 2;
        let Tallest = Drawings
            .iter()
            .map(|Drawing| Drawing.Height() / 2)
            .fold(0, usize::max);
        (NightSky, Stage::Empty(Columns, Tallest + 1))
    };
    let mut Left = 2;
    for Drawing in Drawings {
        let Top = if Element.Stands() {
            let Lift = if *Drawing == RabbitLeapingDrawing || *Drawing == EasterRabbitLeapingDrawing
            {
                2
            } else {
                0
            };
            Stage.Footed(*Drawing) - Lift
        } else {
            2
        };
        let Placed = Placed {
            Drawing: *Drawing,
            Left: Left * 2,
            Top,
            Mirrored: false,
        };
        Stage.Lay(&Placed, Element != Element::Cloud);
        Left += Drawing.Width() as i64 / 2 + 2;
    }
    (0..=Stage.Sky)
        .map(|Row| {
            (0..Stage.Columns)
                .map(|Column| {
                    let (Glyph, Fore) = if Row == Stage.Sky {
                        ('▁', LineColour)
                    } else {
                        (' ', Sky)
                    };
                    let (Glyph, Fore, Ground) = Stage.Over(Column, Row, Glyph, Fore, Sky, Fine);
                    Cell {
                        Glyph,
                        Fore,
                        Ground,
                    }
                })
                .collect()
        })
        .collect()
}

/// Writes and checks the cast of the web console.
#[cfg(test)]
#[path = "StageCast.rs"]
mod Cast;
#[cfg(test)]
#[path = "StageTests.rs"]
mod Tests;
