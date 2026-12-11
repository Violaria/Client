//! The commands on the stage in front of the sky clock: what its elements
//! are, what each looks like, and which are kept away.
use super::{
    Arguments::Number,
    Commands::StageOperation,
    State::{Settings, StageSelection, UpdateSettings},
};
use crate::Ports::{ClientPort, Command, HostCommand};
use crate::{
    Locale,
    Messages::Message as M,
    Present::{Depth, Dim, Plain, Role, Span, Table, Text},
    Sky::{
        Scene,
        StageRendering::{self, Element, Festival, Festivals, Hours, Limits, Time},
    },
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{StageSettings, StageSettingsUpdate};
use clap::ArgMatches;
use serde_json::json;

/// The time at the observing location of the settings now.
fn Now(Settings: &Settings) -> Time {
    let Location = match Settings.Location {
        Some(Location) => Location,
        None => crate::Sky::Geneva,
    };
    let Moment = crate::Terminal::SystemClock();
    Time::At(
        Moment,
        Scene::SunAltitude(Moment, &Location),
        Location.Longitude,
    )
}
fn FestivalNames(Locale: &Locale, Time: Time) -> String {
    let Names: Vec<_> = Time
        .Festivals
        .Iter()
        .map(|Festival| {
            Locale.T(M::StageFestivalName {
                Festival: Festival.Name(),
            })
        })
        .collect();
    if Names.is_empty() {
        Locale.T(M::StageFestivalName { Festival: "None" })
    } else {
        Names.join(" / ")
    }
}

fn WitchChance(Hours: Hours, Festival: Festival, Away: &[Element]) -> f64 {
    Element::Witch.Chance(
        Time {
            Hours,
            Festivals: Festivals::Only(Festival),
            ..Time::default()
        },
        Away,
    )
}
fn State(Enabled: bool) -> &'static str {
    if Enabled { "Enabled" } else { "Disabled" }
}
fn Title(Locale: &Locale, Element: Element) -> String {
    Locale.T(M::StageElementName {
        Element: Element.Name(),
    })
}
fn LimitsText(Locale: &Locale, Limits: Limits) -> String {
    Locale.T(M::StageLimits {
        Maximum: &Limits.MaxObjects.to_string(),
        Empty: &Limits.EmptyPercent.to_string(),
    })
}
/// The stage settings a Host keeps, for a caller that may read them. None
/// from a Host that keeps none and for a Key that cannot read the
/// configuration: the client then uses its settings file.
async fn HostSettings(Client: &ClientPort) -> Result<Option<StageSettings>> {
    let Meta = Client.Discover().await?;
    if !crate::Registry::Feature::StageSettings.ProvidedBy(&Meta) {
        return Ok(None);
    }
    match Client
        .Request(Command::Host(HostCommand::StageSettings))
        .await
    {
        Ok(Value) => serde_json::from_value(Value)
            .map(Some)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string())),
        Err(Error) if Error.Code == "Auth.ScopeMissing" => Ok(None),
        Err(Error) => Err(Error),
    }
}
/// The settings with the stage as `kept` on the Host has it; the settings as
/// they are when the Host keeps none.
fn Seen(Settings: &Settings, Kept: Option<&StageSettings>) -> Settings {
    let mut Seen = Settings.clone();
    if let Some(Kept) = Kept {
        Seen.StageWithout = Kept.Without.clone();
        Seen.StageLimits = Limits {
            MaxObjects: Kept.MaxObjects,
            EmptyPercent: Kept.EmptyPercent,
        };
    }
    Seen
}
/// What the terminal interface casts its stage by: the settings of its Host,
/// else those of the settings file.
pub(super) async fn Scenery(
    Client: &ClientPort,
    Settings: &Settings,
) -> Result<crate::Terminal::Scenery> {
    let Kept = HostSettings(Client).await?;
    let Seen = Seen(Settings, Kept.as_ref());
    Ok(crate::Terminal::Scenery {
        Location: Seen.Location,
        Without: Seen.StageElementsKeptAway(),
        Limits: Seen.StageLimits,
    })
}
/// Stores the stage of `changed` where it is kept: on the Host as the version
/// after the one that was read, else in the settings file. Answers the
/// version the Host now has.
async fn Store(
    Client: &ClientPort,
    Kept: Option<&StageSettings>,
    Settings: &mut Settings,
    Changed: Settings,
) -> Result<Option<u64>> {
    let Some(Kept) = Kept else {
        UpdateSettings(Settings, |Fresh| {
            Fresh.StageWithout = Changed.StageWithout;
            Fresh.StageLimits = Changed.StageLimits;
        })?;
        return Ok(None);
    };
    let Update = StageSettingsUpdate {
        ExpectedVersion: Kept.Version,
        Without: Changed.StageWithout,
        MaxObjects: Changed.StageLimits.MaxObjects,
        EmptyPercent: Changed.StageLimits.EmptyPercent,
    };
    let Stored = Client
        .Request(Command::Host(HostCommand::PublishStageSettings(Update)))
        .await?;
    Stored["Version"]
        .as_u64()
        .map(Some)
        .ok_or_else(|| Failure::New("Protocol.Invalid", "Stage settings without a version"))
}
/// Where the stage settings are kept, in a line.
fn Keeper(Locale: &Locale, Version: Option<u64>) -> String {
    match Version {
        Some(Version) => Locale.T(M::StageKeptByHost {
            Version: &Version.to_string(),
        }),
        None => Locale.T(M::StageKeptByClient),
    }
}
/// The elements with what the settings say of each, and the time now.
fn List(Locale: &Locale, Settings: &Settings, Now: Time) -> Text {
    let Labels = [
        M::ColumnName,
        M::ColumnStageElement,
        M::ColumnStagePlace,
        M::ColumnStageMotion,
        M::ColumnStageTime,
        M::ColumnStageChance,
        M::ColumnStageGroup,
        M::ColumnState,
    ];
    let mut Table = Table::New(Labels.map(|Label| Locale.T(Label)));
    let Away = Settings.StageElementsKeptAway();
    for Element in Element::All {
        let Enabled = !Away.contains(&Element);
        let Shown = Locale.T(M::StageState {
            State: State(Enabled),
        });
        let Place = Locale.T(M::StagePlace {
            Place: Element.Place(),
        });
        let Motion = Locale.T(M::StageMotion {
            Motion: Element.Motion(),
        });
        let Time = Locale.T(M::StageTime {
            Time: Element.Time(),
        });
        let Group = Locale.T(M::StageGroup {
            Group: Element.Group(),
        });
        let [Day, Twilight, Night] = Element
            .Chances(&Away)
            .map(|Chance| format!("{:.0}", Chance * 100.0));
        let Chance = Locale.T(M::StageChance {
            Day: &Day,
            Twilight: &Twilight,
            Night: &Night,
        });
        Table.Push(vec![
            vec![Plain(Element.Name())],
            vec![Plain(Title(Locale, Element))],
            vec![Plain(Place)],
            vec![Plain(Motion)],
            vec![Plain(Time)],
            vec![Plain(Chance)],
            vec![Plain(Group)],
            vec![if Enabled {
                Span(Shown, Role::Good)
            } else {
                Dim(Shown)
            }],
        ]);
    }
    let mut Text = Text::default();
    Text.Table(&Table, crate::Output::Columns());
    let Minutes = (StageRendering::SceneSeconds / 60.0).to_string();
    let Festivals = FestivalNames(Locale, Now);
    let Halloween = format!(
        "{:.0}",
        100.0 * WitchChance(Hours::Night, Festival::Halloween, &Away)
    );
    let Walpurgis = format!(
        "{:.0}",
        100.0 * WitchChance(Hours::Night, Festival::Walpurgis, &Away)
    );
    Text.Blank()
        .Line(Locale.T(M::StageNow {
            Hours: Now.Hours.Name(),
            Festival: &Festivals,
        }))
        .Line(Locale.T(M::StageWitchChance {
            Halloween: &Halloween,
            Walpurgis: &Walpurgis,
        }))
        .Line(Locale.T(M::StageCasting { Minutes: &Minutes }))
        .Line(LimitsText(Locale, Settings.StageLimits))
        .Line(Locale.T(M::StageUsage));
    Text
}
/// What `stage list --json` writes.
fn Listed(Settings: &Settings, Now: Time) -> serde_json::Value {
    let Away = Settings.StageElementsKeptAway();
    let Elements: Vec<_> = Element::All
        .into_iter()
        .map(|Element| {
            let [Day, Twilight, Night] = Element.Chances(&Away);
            json!({
                "Name": Element.Name(),
                "Place": Element.Place(),
                "Motion": Element.Motion(),
                "Time": Element.Time(),
                "Chance": {"Day": Day, "Twilight": Twilight, "Night": Night},
                "CurrentChance": Element.Chance(Now, &Away),
                "Group": Element.Group(),
                "Enabled": !Away.contains(&Element),
            })
        })
        .collect();
    json!({
        "Elements": Elements,
        "SceneSeconds": StageRendering::SceneSeconds,
        "Limits": Settings.StageLimits,
        "Now": {
            "Hours": Now.Hours.Name(),
            "Festival": Now.Festivals.Iter().next().map(Festival::Name),
            "Festivals": Now.Festivals.Iter().map(Festival::Name).collect::<Vec<_>>(),
        },
        "WitchFestivalChance": {
            "Halloween": WitchChance(Hours::Night, Festival::Halloween, &Away),
            "Walpurgis": WitchChance(Hours::Night, Festival::Walpurgis, &Away),
        },
    })
}
/// Shows the picture of one element under its name.
fn Show(Locale: &Locale, Element: Element) {
    let mut Heading = Text::default();
    Heading.Row(vec![
        Span(Title(Locale, Element), Role::Strong),
        Dim(format!("  {}", Element.Name())),
    ]);
    crate::Output::Show(&Heading);
    let Fine = Depth::Current() == Depth::Full;
    crate::Output::Picture(
        &StageRendering::Preview(Element, Fine),
        StageRendering::Entry,
    );
}
/// The settings with one element enabled or kept away, the others as they were.
fn With(Settings: &mut Settings, Element: Element, Enable: bool) {
    let Away = Settings.StageElementsKeptAway();
    Settings.StageWithout = Element::All
        .into_iter()
        .filter(|Other| {
            if *Other == Element {
                !Enable
            } else {
                Away.contains(Other)
            }
        })
        .map(|Element| Element.Name().to_owned())
        // A name that is no element of this client stays: another client may know it.
        .chain(
            Settings
                .StageWithout
                .iter()
                .filter(|Name| Element::Named(Name).is_none())
                .cloned(),
        )
        .collect();
}
/// Shows the picture of the element the command names, or of every element.
pub(super) fn ShowNamed(Arguments: &ArgMatches, Locale: &Locale) {
    let Named = Arguments
        .get_one::<String>("Element")
        .and_then(|Name| Element::Named(Name));
    match Named {
        Some(Element) => Show(Locale, Element),
        None => Element::All
            .into_iter()
            .for_each(|Element| Show(Locale, Element)),
    }
}
pub(super) async fn Execute(
    Operation: StageOperation,
    Arguments: &ArgMatches,
    Locale: &Locale,
    Settings: &mut Settings,
    Client: &ClientPort,
    JsonMode: bool,
) -> Result<()> {
    let Named = || {
        Arguments
            .get_one::<String>("Element")
            .and_then(|Name| Element::Named(Name))
    };
    let Kept = HostSettings(Client).await?;
    let mut Seen = Seen(Settings, Kept.as_ref());
    let Version = Kept.as_ref().map(|Kept| Kept.Version);
    match Operation {
        StageOperation::Configure => {
            let Limits = Limits {
                MaxObjects: Number(Arguments, "MaxObjects", Seen.StageLimits.MaxObjects)?,
                EmptyPercent: Number(Arguments, "EmptyPercent", Seen.StageLimits.EmptyPercent)?,
            };
            if !Limits.Valid() {
                let Argument = if Limits.MaxObjects > StageRendering::MaxSceneObjects {
                    "--MaxObjects"
                } else {
                    "--EmptyPercent"
                };
                return Err(Failure::New("Argument.Number", Argument));
            }
            let Version = if Limits != Seen.StageLimits {
                Seen.StageLimits = Limits;
                Store(Client, Kept.as_ref(), Settings, Seen).await?
            } else {
                Version
            };
            if JsonMode {
                crate::Output::Line(json!(Limits));
            } else {
                crate::Output::Line(LimitsText(Locale, Limits));
                crate::Output::Line(Keeper(Locale, Version));
            }
        }
        StageOperation::List if JsonMode => {
            let mut Listed = Listed(&Seen, Now(&Seen));
            Listed["KeptBy"] = json!(if Kept.is_some() { "Host" } else { "Client" });
            Listed["Version"] = json!(Version);
            crate::Output::Line(Listed);
        }
        StageOperation::List => {
            let mut Text = List(Locale, &Seen, Now(&Seen));
            Text.Line(Keeper(Locale, Version));
            crate::Output::Show(&Text);
        }
        StageOperation::Show => ShowNamed(Arguments, Locale),
        StageOperation::Enable | StageOperation::Disable => {
            let Element = Named().ok_or_else(|| Failure::New("Argument.Missing", "Element"))?;
            let Enable = Operation == StageOperation::Enable;
            With(&mut Seen, Element, Enable);
            let Version = Store(Client, Kept.as_ref(), Settings, Seen).await?;
            let Shown = Title(Locale, Element);
            crate::Output::Line(Locale.T(if Enable {
                M::StageEnabled { Element: &Shown }
            } else {
                M::StageDisabled { Element: &Shown }
            }));
            if !JsonMode {
                crate::Output::Line(Keeper(Locale, Version));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn TheStageOfTheHostIsSeenInPlaceOfTheSettingsFileAndANameOfAnotherClientStays() {
        let mut Settings = Settings {
            StageWithout: vec!["Owl".into()],
            ..Settings::default()
        };
        Settings.StageLimits.EmptyPercent = 10;
        // A Host that keeps no settings leaves those of the file.
        let Own = Seen(&Settings, None);
        assert_eq!(Own.StageElementsKeptAway(), [Element::Owl]);
        assert_eq!(Own.StageLimits.EmptyPercent, 10);
        let Kept = StageSettings {
            Version: 4,
            Without: vec!["Phoenix".into(), "Dragon".into()],
            MaxObjects: 1,
            EmptyPercent: 45,
        };
        let mut Shared = Seen(&Settings, Some(&Kept));
        assert_eq!(Shared.StageElementsKeptAway(), [Element::Dragon]);
        assert_eq!(
            (
                Shared.StageLimits.MaxObjects,
                Shared.StageLimits.EmptyPercent
            ),
            (1, 45)
        );
        // The settings of the file are as they were.
        assert_eq!(Settings.StageWithout, ["Owl"]);
        With(&mut Shared, Element::Whale, false);
        assert_eq!(Shared.StageWithout, ["Dragon", "Whale", "Phoenix"]);
        With(&mut Shared, Element::Dragon, true);
        assert_eq!(Shared.StageWithout, ["Whale", "Phoenix"]);
        let Zh = Locale::New("zh-Hans");
        assert!(Keeper(&Zh, Some(4)).contains("第 4 版"));
        assert!(Keeper(&Zh, None).contains("设置文件"));
    }
    #[test]
    fn TheListNamesEveryElementAndAnElementIsKeptAwayUntilItIsEnabledAgain() {
        let mut Settings = Settings::default();
        // A night of Christmas.
        let Yule = Time {
            Hours: Hours::Night,
            Festivals: Festivals::Only(Festival::Christmas),
            ..Time::default()
        };
        let Unstyled =
            |Settings: &Settings| List(&Locale::New("zh-Hans"), Settings, Yule).Unstyled();
        let All = Unstyled(&Settings);
        for Element in Element::All {
            assert!(All.contains(Element.Name()), "{}", Element.Name());
        }
        for Shown in [
            "魔法师",
            "浮空岛",
            "圣诞老人",
            "圣诞节（12 月 24 日至 25 日）",
            "晨昏与夜晚",
            // The stargazer's chances by day, in the twilight and by night.
            "0%／25%／29%",
            "100%／100%／100%",
            "观测地当前时段：夜晚；当日节日：圣诞节。",
            "地平线",
            "白昼",
            "空中奇景",
            "30 分钟",
        ] {
            assert!(All.contains(Shown), "{Shown}");
        }
        assert!(!All.contains("已停用景物") && !All.contains("已停用\n"));
        With(&mut Settings, Element::Ufo, false);
        With(&mut Settings, Element::Tree, false);
        // The names are kept in the order of the elements.
        assert_eq!(Settings.StageWithout, ["Tree", "Ufo"]);
        // With the tree kept away its chance is none.
        assert!(Unstyled(&Settings).contains("0%／0%／0%"));
        let Listed = Listed(&Settings, Time::default());
        assert_eq!(
            Listed["Now"],
            json!({"Hours": "night", "Festival": null, "Festivals": []})
        );
        let Rainbow = &Listed["Elements"][Element::Rainbow as usize];
        assert_eq!(
            Rainbow["Chance"],
            json!({"Day": 0.08, "Twilight": 0.0, "Night": 0.0})
        );
        assert_eq!(Rainbow["Time"], "LowSun");
        assert_eq!(
            Listed["Limits"],
            json!({"MaxObjects": 2, "EmptyPercent": 33})
        );
        let Enabled = |Name: &str| {
            let Elements = Listed["Elements"].as_array().unwrap();
            let Element = Elements.iter().find(|Element| Element["Name"] == Name);
            Element.unwrap()["Enabled"].as_bool().unwrap()
        };
        assert!(!Enabled("Ufo") && !Enabled("Tree") && Enabled("Owl"));
        assert_eq!(
            Listed["Elements"].as_array().unwrap().len(),
            Element::All.len()
        );
        With(&mut Settings, Element::Tree, true);
        With(&mut Settings, Element::Tree, true);
        assert_eq!(Settings.StageWithout, ["Ufo"]);
    }
}
