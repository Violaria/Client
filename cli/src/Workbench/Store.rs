//! The workbench as this device keeps it: spaces, tabs, splits, views, focus
//! and settled tabs, written whole and atomically. A layout that cannot be
//! read is a fault the caller reports before starting with a fresh workbench.
use super::{
    Model::{Space, Tab, View, Workbench},
    Split::{Node, PaneId, TileLayout},
};
use crate::Transport::{Failure, Result};
use ratatui::layout::Direction;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Saved {
    version: u32,
    spaces: Vec<SavedSpace>,
    active: Option<String>,
    next: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavedSpace {
    id: String,
    name: String,
    active: Option<String>,
    tabs: Vec<SavedTab>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavedTab {
    id: String,
    name: String,
    settled: Option<u64>,
    focus: u32,
    root: SavedNode,
    views: BTreeMap<u32, View>,
}
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum SavedNode {
    Pane {
        pane: u32,
    },
    Split {
        direction: SavedDirection,
        ratio: f32,
        first: Box<SavedNode>,
        second: Box<SavedNode>,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum SavedDirection {
    Horizontal,
    Vertical,
}

fn saveNode(node: &Node) -> SavedNode {
    match node {
        Node::Pane(id) => SavedNode::Pane { pane: id.raw() },
        Node::Split {
            direction,
            ratio,
            first,
            second,
        } => SavedNode::Split {
            direction: match direction {
                Direction::Horizontal => SavedDirection::Horizontal,
                Direction::Vertical => SavedDirection::Vertical,
            },
            ratio: *ratio,
            first: Box::new(saveNode(first)),
            second: Box::new(saveNode(second)),
        },
    }
}
fn loadNode(node: SavedNode, panes: &mut Vec<u32>) -> Result<Node> {
    Ok(match node {
        SavedNode::Pane { pane } => {
            if panes.contains(&pane) {
                return Err(invalid("a pane appears twice"));
            }
            panes.push(pane);
            Node::Pane(PaneId::fromRaw(pane))
        }
        SavedNode::Split {
            direction,
            ratio,
            first,
            second,
        } => {
            if !(ratio > 0.0 && ratio < 1.0) {
                return Err(invalid("a split ratio lies outside (0, 1)"));
            }
            Node::Split {
                direction: match direction {
                    SavedDirection::Horizontal => Direction::Horizontal,
                    SavedDirection::Vertical => Direction::Vertical,
                },
                ratio,
                first: Box::new(loadNode(*first, panes)?),
                second: Box::new(loadNode(*second, panes)?),
            }
        }
    })
}
fn invalid(reason: &str) -> Failure {
    Failure::new(
        "terminal.layout",
        format!("Saved workbench is unusable: {reason}"),
    )
}

/// The workbench as saved.
pub fn encode(workbench: &Workbench) -> Result<Vec<u8>> {
    let saved = Saved {
        version: VERSION,
        active: workbench.active.clone(),
        next: workbench.next,
        spaces: workbench
            .spaces
            .iter()
            .map(|space| SavedSpace {
                id: space.id.clone(),
                name: space.name.clone(),
                active: space.active.clone(),
                tabs: space
                    .tabs
                    .iter()
                    .map(|tab| SavedTab {
                        id: tab.id.clone(),
                        name: tab.name.clone(),
                        settled: tab.settled,
                        focus: tab.layout.focused().raw(),
                        root: saveNode(tab.layout.root()),
                        views: tab
                            .views
                            .iter()
                            .map(|(pane, view)| (pane.raw(), view.clone()))
                            .collect(),
                    })
                    .collect(),
            })
            .collect(),
    };
    serde_json::to_vec_pretty(&saved)
        .map_err(|error| Failure::new("terminal.layout", error.to_string()))
}
/// A saved workbench, checked whole: every pane has a view, focus and
/// selections name what exists.
pub fn decode(bytes: &[u8]) -> Result<Workbench> {
    let saved: Saved =
        serde_json::from_slice(bytes).map_err(|error| invalid(&error.to_string()))?;
    if saved.version != VERSION {
        return Err(invalid("unknown version"));
    }
    if saved.spaces.is_empty() {
        return Err(invalid("no space"));
    }
    let mut spaces = Vec::new();
    for space in saved.spaces {
        if space.tabs.is_empty() {
            return Err(invalid("a space has no tab"));
        }
        let mut tabs = Vec::new();
        for tab in space.tabs {
            let mut panes = Vec::new();
            let root = loadNode(tab.root, &mut panes)?;
            let mut viewed: Vec<u32> = tab.views.keys().copied().collect();
            viewed.sort_unstable();
            panes.sort_unstable();
            if viewed != panes || !panes.contains(&tab.focus) {
                return Err(invalid("panes, views and focus disagree"));
            }
            tabs.push(Tab {
                id: tab.id,
                name: tab.name,
                layout: TileLayout::fromSaved(root, PaneId::fromRaw(tab.focus)),
                views: tab
                    .views
                    .into_iter()
                    .map(|(pane, view)| (PaneId::fromRaw(pane), view))
                    .collect(),
                settled: tab.settled,
            });
        }
        if space
            .active
            .as_deref()
            .is_some_and(|active| !tabs.iter().any(|tab| tab.id == active))
        {
            return Err(invalid("a space selects a missing tab"));
        }
        spaces.push(Space {
            id: space.id,
            name: space.name,
            tabs,
            active: space.active,
        });
    }
    if saved
        .active
        .as_deref()
        .is_some_and(|active| !spaces.iter().any(|space| space.id == active))
    {
        return Err(invalid("the selected space is missing"));
    }
    Ok(Workbench {
        spaces,
        active: saved.active,
        next: saved.next,
    })
}
/// The saved workbench at `path`, or none when nothing was saved.
pub fn load(path: &Path) -> Result<Option<Workbench>> {
    match std::fs::read(path) {
        Ok(bytes) => decode(&bytes).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Failure::new("terminal.layout", error.to_string())),
    }
}
/// Replaces the saved workbench at `path` atomically, readable by its owner only.
pub fn save(path: &Path, workbench: &Workbench) -> Result<()> {
    use std::io::Write;
    let fail = |error: std::io::Error| Failure::new("terminal.storage", error.to_string());
    let directory = path
        .parent()
        .ok_or_else(|| Failure::new("terminal.storage", "Layout has no directory"))?;
    std::fs::create_dir_all(directory).map_err(fail)?;
    let staged = directory.join(format!(".workbench-{}", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&staged).map_err(fail)?;
    let written = file
        .write_all(&encode(workbench)?)
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&staged, path));
    if let Err(error) = written {
        // The staged copy is the only one this attempt made.
        std::fs::remove_file(&staged).map_err(fail)?;
        return Err(fail(error));
    }
    Ok(())
}
