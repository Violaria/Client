//! The commands on the stage in front of the sky clock: what its elements
//! are, what each looks like, and which are kept away.
use super::{
    Arguments::number,
    Commands::StageOperation,
    State::{Settings, StageSelection, UpdateSettings},
};
use crate::Ports::{ClientPort, Command, HostCommand};
use crate::{
    Locale,
    Messages::Message as M,
    Present::{Depth, Role, Table, Text, dim, plain, span},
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
fn now(settings: &Settings) -> Time {
    let location = match settings.Location {
        Some(location) => location,
        None => crate::Sky::GENEVA,
    };
    let moment = crate::Terminal::systemClock();
    Time::at(
        moment,
        Scene::sunAltitude(moment, &location),
        location.longitude,
    )
}
fn festivalNames(locale: &Locale, time: Time) -> String {
    let names: Vec<_> = time
        .festivals
        .iter()
        .map(|festival| {
            locale.t(M::StageFestivalName {
                festival: festival.name(),
            })
        })
        .collect();
    if names.is_empty() {
        locale.t(M::StageFestivalName { festival: "none" })
    } else {
        names.join(" / ")
    }
}

fn witchChance(hours: Hours, festival: Festival, away: &[Element]) -> f64 {
    Element::Witch.chance(
        Time {
            hours,
            festivals: Festivals::only(festival),
            ..Time::default()
        },
        away,
    )
}
fn state(enabled: bool) -> &'static str {
    if enabled { "enabled" } else { "disabled" }
}
fn title(locale: &Locale, element: Element) -> String {
    locale.t(M::StageElementName {
        element: element.name(),
    })
}
fn limitsText(locale: &Locale, limits: Limits) -> String {
    locale.t(M::StageLimits {
        maximum: &limits.maxObjects.to_string(),
        empty: &limits.emptyPercent.to_string(),
    })
}
/// The stage settings a Host keeps, for a caller that may read them. None
/// from a Host that keeps none and for a Key that cannot read the
/// configuration: the client then uses its settings file.
async fn hostSettings(client: &ClientPort) -> Result<Option<StageSettings>> {
    let meta = client.discover().await?;
    if !crate::Registry::Feature::StageSettings.providedBy(&meta) {
        return Ok(None);
    }
    match client
        .request(Command::Host(HostCommand::StageSettings))
        .await
    {
        Ok(value) => serde_json::from_value(value)
            .map(Some)
            .map_err(|error| Failure::new("protocol.invalid", error.to_string())),
        Err(error) if error.code == "auth.scopeMissing" => Ok(None),
        Err(error) => Err(error),
    }
}
/// The settings with the stage as `kept` on the Host has it; the settings as
/// they are when the Host keeps none.
fn seen(settings: &Settings, kept: Option<&StageSettings>) -> Settings {
    let mut seen = settings.clone();
    if let Some(kept) = kept {
        seen.StageWithout = kept.without.clone();
        seen.StageLimits = Limits {
            maxObjects: kept.maxObjects,
            emptyPercent: kept.emptyPercent,
        };
    }
    seen
}
/// What the terminal interface casts its stage by: the settings of its Host,
/// else those of the settings file.
pub(super) async fn scenery(
    client: &ClientPort,
    settings: &Settings,
) -> Result<crate::Terminal::Scenery> {
    let kept = hostSettings(client).await?;
    let seen = seen(settings, kept.as_ref());
    Ok(crate::Terminal::Scenery {
        location: seen.Location,
        without: seen.stageElementsKeptAway(),
        limits: seen.StageLimits,
    })
}
/// Stores the stage of `changed` where it is kept: on the Host as the version
/// after the one that was read, else in the settings file. Answers the
/// version the Host now has.
async fn store(
    client: &ClientPort,
    kept: Option<&StageSettings>,
    settings: &mut Settings,
    changed: Settings,
) -> Result<Option<u64>> {
    let Some(kept) = kept else {
        UpdateSettings(settings, |Fresh| {
            Fresh.StageWithout = changed.StageWithout;
            Fresh.StageLimits = changed.StageLimits;
        })?;
        return Ok(None);
    };
    let update = StageSettingsUpdate {
        expectedVersion: kept.version,
        without: changed.StageWithout,
        maxObjects: changed.StageLimits.maxObjects,
        emptyPercent: changed.StageLimits.emptyPercent,
    };
    let stored = client
        .request(Command::Host(HostCommand::PublishStageSettings(update)))
        .await?;
    stored["version"]
        .as_u64()
        .map(Some)
        .ok_or_else(|| Failure::new("protocol.invalid", "Stage settings without a version"))
}
/// Where the stage settings are kept, in a line.
fn keeper(locale: &Locale, version: Option<u64>) -> String {
    match version {
        Some(version) => locale.t(M::StageKeptByHost {
            version: &version.to_string(),
        }),
        None => locale.t(M::StageKeptByClient),
    }
}
/// The elements with what the settings say of each, and the time now.
fn list(locale: &Locale, settings: &Settings, now: Time) -> Text {
    let labels = [
        M::ColumnName,
        M::ColumnStageElement,
        M::ColumnStagePlace,
        M::ColumnStageMotion,
        M::ColumnStageTime,
        M::ColumnStageChance,
        M::ColumnStageGroup,
        M::ColumnState,
    ];
    let mut table = Table::new(labels.map(|label| locale.t(label)));
    let away = settings.stageElementsKeptAway();
    for element in Element::ALL {
        let enabled = !away.contains(&element);
        let shown = locale.t(M::StageState {
            state: state(enabled),
        });
        let place = locale.t(M::StagePlace {
            place: element.place(),
        });
        let motion = locale.t(M::StageMotion {
            motion: element.motion(),
        });
        let time = locale.t(M::StageTime {
            time: element.time(),
        });
        let group = locale.t(M::StageGroup {
            group: element.group(),
        });
        let [day, twilight, night] = element
            .chances(&away)
            .map(|chance| format!("{:.0}", chance * 100.0));
        let chance = locale.t(M::StageChance {
            day: &day,
            twilight: &twilight,
            night: &night,
        });
        table.push(vec![
            vec![plain(element.name())],
            vec![plain(title(locale, element))],
            vec![plain(place)],
            vec![plain(motion)],
            vec![plain(time)],
            vec![plain(chance)],
            vec![plain(group)],
            vec![if enabled {
                span(shown, Role::Good)
            } else {
                dim(shown)
            }],
        ]);
    }
    let mut text = Text::default();
    text.table(&table, crate::Output::columns());
    let minutes = (StageRendering::SCENE_SECONDS / 60.0).to_string();
    let festivals = festivalNames(locale, now);
    let halloween = format!(
        "{:.0}",
        100.0 * witchChance(Hours::Night, Festival::Halloween, &away)
    );
    let walpurgis = format!(
        "{:.0}",
        100.0 * witchChance(Hours::Night, Festival::Walpurgis, &away)
    );
    text.blank()
        .line(locale.t(M::StageNow {
            hours: now.hours.name(),
            festival: &festivals,
        }))
        .line(locale.t(M::StageWitchChance {
            halloween: &halloween,
            walpurgis: &walpurgis,
        }))
        .line(locale.t(M::StageCasting { minutes: &minutes }))
        .line(limitsText(locale, settings.StageLimits))
        .line(locale.t(M::StageUsage));
    text
}
/// What `stage list --json` writes.
fn listed(settings: &Settings, now: Time) -> serde_json::Value {
    let away = settings.stageElementsKeptAway();
    let elements: Vec<_> = Element::ALL
        .into_iter()
        .map(|element| {
            let [day, twilight, night] = element.chances(&away);
            json!({
                "name": element.name(),
                "place": element.place(),
                "motion": element.motion(),
                "time": element.time(),
                "chance": {"day": day, "twilight": twilight, "night": night},
                "currentChance": element.chance(now, &away),
                "group": element.group(),
                "enabled": !away.contains(&element),
            })
        })
        .collect();
    json!({
        "elements": elements,
        "sceneSeconds": StageRendering::SCENE_SECONDS,
        "limits": settings.StageLimits,
        "now": {
            "hours": now.hours.name(),
            "festival": now.festivals.iter().next().map(Festival::name),
            "festivals": now.festivals.iter().map(Festival::name).collect::<Vec<_>>(),
        },
        "witchFestivalChance": {
            "halloween": witchChance(Hours::Night, Festival::Halloween, &away),
            "walpurgis": witchChance(Hours::Night, Festival::Walpurgis, &away),
        },
    })
}
/// Shows the picture of one element under its name.
fn show(locale: &Locale, element: Element) {
    let mut heading = Text::default();
    heading.row(vec![
        span(title(locale, element), Role::Strong),
        dim(format!("  {}", element.name())),
    ]);
    crate::Output::show(&heading);
    let fine = Depth::current() == Depth::Full;
    crate::Output::picture(&StageRendering::preview(element, fine), StageRendering::entry);
}
/// The settings with one element enabled or kept away, the others as they were.
fn with(settings: &mut Settings, element: Element, enable: bool) {
    let away = settings.stageElementsKeptAway();
    settings.StageWithout = Element::ALL
        .into_iter()
        .filter(|other| {
            if *other == element {
                !enable
            } else {
                away.contains(other)
            }
        })
        .map(|element| element.name().to_owned())
        // A name that is no element of this client stays: another client may know it.
        .chain(
            settings
                .StageWithout
                .iter()
                .filter(|name| Element::named(name).is_none())
                .cloned(),
        )
        .collect();
}
/// Shows the picture of the element the command names, or of every element.
pub(super) fn showNamed(arguments: &ArgMatches, locale: &Locale) {
    let named = arguments
        .get_one::<String>("element")
        .and_then(|name| Element::named(name));
    match named {
        Some(element) => show(locale, element),
        None => Element::ALL
            .into_iter()
            .for_each(|element| show(locale, element)),
    }
}
pub(super) async fn execute(
    operation: StageOperation,
    arguments: &ArgMatches,
    locale: &Locale,
    settings: &mut Settings,
    client: &ClientPort,
    jsonMode: bool,
) -> Result<()> {
    let named = || {
        arguments
            .get_one::<String>("element")
            .and_then(|name| Element::named(name))
    };
    let kept = hostSettings(client).await?;
    let mut seen = seen(settings, kept.as_ref());
    let version = kept.as_ref().map(|kept| kept.version);
    match operation {
        StageOperation::Configure => {
            let limits = Limits {
                maxObjects: number(arguments, "maxObjects", seen.StageLimits.maxObjects)?,
                emptyPercent: number(arguments, "emptyPercent", seen.StageLimits.emptyPercent)?,
            };
            if !limits.valid() {
                let argument = if limits.maxObjects > StageRendering::MAX_SCENE_OBJECTS {
                    "--maxObjects"
                } else {
                    "--emptyPercent"
                };
                return Err(Failure::new("argument.number", argument));
            }
            let version = if limits != seen.StageLimits {
                seen.StageLimits = limits;
                store(client, kept.as_ref(), settings, seen).await?
            } else {
                version
            };
            if jsonMode {
                crate::Output::line(json!(limits));
            } else {
                crate::Output::line(limitsText(locale, limits));
                crate::Output::line(keeper(locale, version));
            }
        }
        StageOperation::List if jsonMode => {
            let mut listed = listed(&seen, now(&seen));
            listed["keptBy"] = json!(if kept.is_some() { "host" } else { "client" });
            listed["version"] = json!(version);
            crate::Output::line(listed);
        }
        StageOperation::List => {
            let mut text = list(locale, &seen, now(&seen));
            text.line(keeper(locale, version));
            crate::Output::show(&text);
        }
        StageOperation::Show => showNamed(arguments, locale),
        StageOperation::Enable | StageOperation::Disable => {
            let element = named().ok_or_else(|| Failure::new("argument.missing", "element"))?;
            let enable = operation == StageOperation::Enable;
            with(&mut seen, element, enable);
            let version = store(client, kept.as_ref(), settings, seen).await?;
            let shown = title(locale, element);
            crate::Output::line(locale.t(if enable {
                M::StageEnabled { element: &shown }
            } else {
                M::StageDisabled { element: &shown }
            }));
            if !jsonMode {
                crate::Output::line(keeper(locale, version));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn theStageOfTheHostIsSeenInPlaceOfTheSettingsFileAndANameOfAnotherClientStays() {
        let mut settings = Settings {
            StageWithout: vec!["owl".into()],
            ..Settings::default()
        };
        settings.StageLimits.emptyPercent = 10;
        // A Host that keeps no settings leaves those of the file.
        let own = seen(&settings, None);
        assert_eq!(own.stageElementsKeptAway(), [Element::Owl]);
        assert_eq!(own.StageLimits.emptyPercent, 10);
        let kept = StageSettings {
            version: 4,
            without: vec!["phoenix".into(), "dragon".into()],
            maxObjects: 1,
            emptyPercent: 45,
        };
        let mut shared = seen(&settings, Some(&kept));
        assert_eq!(shared.stageElementsKeptAway(), [Element::Dragon]);
        assert_eq!(
            (
                shared.StageLimits.maxObjects,
                shared.StageLimits.emptyPercent
            ),
            (1, 45)
        );
        // The settings of the file are as they were.
        assert_eq!(settings.StageWithout, ["owl"]);
        with(&mut shared, Element::Whale, false);
        assert_eq!(shared.StageWithout, ["dragon", "whale", "phoenix"]);
        with(&mut shared, Element::Dragon, true);
        assert_eq!(shared.StageWithout, ["whale", "phoenix"]);
        let zh = Locale::new("zh-Hans");
        assert!(keeper(&zh, Some(4)).contains("第 4 版"));
        assert!(keeper(&zh, None).contains("设置文件"));
    }
    #[test]
    fn theListNamesEveryElementAndAnElementIsKeptAwayUntilItIsEnabledAgain() {
        let mut settings = Settings::default();
        // A night of Christmas.
        let yule = Time {
            hours: Hours::Night,
            festivals: Festivals::only(Festival::Christmas),
            ..Time::default()
        };
        let unstyled =
            |settings: &Settings| list(&Locale::new("zh-Hans"), settings, yule).unstyled();
        let all = unstyled(&settings);
        for element in Element::ALL {
            assert!(all.contains(element.name()), "{}", element.name());
        }
        for shown in [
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
            assert!(all.contains(shown), "{shown}");
        }
        assert!(!all.contains("已停用景物") && !all.contains("已停用\n"));
        with(&mut settings, Element::Ufo, false);
        with(&mut settings, Element::Tree, false);
        // The names are kept in the order of the elements.
        assert_eq!(settings.StageWithout, ["tree", "ufo"]);
        // With the tree kept away its chance is none.
        assert!(unstyled(&settings).contains("0%／0%／0%"));
        let listed = listed(&settings, Time::default());
        assert_eq!(
            listed["now"],
            json!({"hours": "night", "festival": null, "festivals": []})
        );
        let rainbow = &listed["elements"][Element::Rainbow as usize];
        assert_eq!(
            rainbow["chance"],
            json!({"day": 0.08, "twilight": 0.0, "night": 0.0})
        );
        assert_eq!(rainbow["time"], "lowSun");
        assert_eq!(
            listed["limits"],
            json!({"maxObjects": 2, "emptyPercent": 33})
        );
        let enabled = |name: &str| {
            let elements = listed["elements"].as_array().unwrap();
            let element = elements.iter().find(|element| element["name"] == name);
            element.unwrap()["enabled"].as_bool().unwrap()
        };
        assert!(!enabled("ufo") && !enabled("tree") && enabled("owl"));
        assert_eq!(
            listed["elements"].as_array().unwrap().len(),
            Element::ALL.len()
        );
        with(&mut settings, Element::Tree, true);
        with(&mut settings, Element::Tree, true);
        assert_eq!(settings.StageWithout, ["ufo"]);
    }
}
