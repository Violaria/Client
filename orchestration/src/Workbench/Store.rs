//! The workbench as this device keeps it: spaces and their workspaces, tabs,
//! splits, views, focus, settled tabs and the sidebar, written whole and
//! atomically. A layout that cannot be read is a fault the caller reports before
//! starting with a fresh workbench; a layout of the first version, whose spaces
//! belong to no workspace, gives way to a fresh workbench.
use super::Split::Direction;
use super::{
    Model::{SidebarLayout, Space, Tab, View, Workbench},
    Split::{Node, PaneId, TileLayout},
};
use ArmillaryClientCore::Transport::{Failure, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

const Version: u32 = 2;
/// The version whose spaces belong to no workspace.
const Unbound: u32 = 1;

/// The version of a saved layout, read before the rest.
#[derive(Deserialize)]
struct Versioned {
    Version: u32,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    Version: u32,
    Spaces: Vec<SavedSpace>,
    Active: Option<String>,
    Next: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    SidebarExpanded: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    SidebarWidth: Option<u16>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSpace {
    Id: String,
    Name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Workspace: Option<String>,
    Active: Option<String>,
    Tabs: Vec<SavedTab>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedTab {
    Id: String,
    Name: String,
    Settled: Option<u64>,
    Focus: u32,
    Root: SavedNode,
    Views: BTreeMap<u32, View>,
}
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum SavedNode {
    Pane {
        Pane: u32,
    },
    Split {
        Direction: SavedDirection,
        Ratio: f32,
        First: Box<SavedNode>,
        Second: Box<SavedNode>,
    },
}
#[derive(Serialize, Deserialize)]
enum SavedDirection {
    Horizontal,
    Vertical,
}

fn SaveNode(Node: &Node) -> SavedNode {
    match Node {
        Node::Pane(Id) => SavedNode::Pane { Pane: Id.Raw() },
        Node::Split {
            Direction,
            Ratio,
            First,
            Second,
        } => SavedNode::Split {
            Direction: match Direction {
                Direction::Horizontal => SavedDirection::Horizontal,
                Direction::Vertical => SavedDirection::Vertical,
            },
            Ratio: *Ratio,
            First: Box::new(SaveNode(First)),
            Second: Box::new(SaveNode(Second)),
        },
    }
}
fn LoadNode(Node: SavedNode, Panes: &mut Vec<u32>) -> Result<Node> {
    Ok(match Node {
        SavedNode::Pane { Pane } => {
            if Panes.contains(&Pane) {
                return Err(Invalid("a pane appears twice"));
            }
            Panes.push(Pane);
            Node::Pane(PaneId::FromRaw(Pane))
        }
        SavedNode::Split {
            Direction,
            Ratio,
            First,
            Second,
        } => {
            if !(Ratio > 0.0 && Ratio < 1.0) {
                return Err(Invalid("a split ratio lies outside (0, 1)"));
            }
            Node::Split {
                Direction: match Direction {
                    SavedDirection::Horizontal => Direction::Horizontal,
                    SavedDirection::Vertical => Direction::Vertical,
                },
                Ratio,
                First: Box::new(LoadNode(*First, Panes)?),
                Second: Box::new(LoadNode(*Second, Panes)?),
            }
        }
    })
}
fn Invalid(Reason: &str) -> Failure {
    Failure::New(
        "Terminal.Layout",
        format!("Saved workbench is unusable: {Reason}"),
    )
}

/// The workbench as saved.
pub fn Encode(Workbench: &Workbench) -> Result<Vec<u8>> {
    let Saved = Saved {
        Version,
        Active: Workbench.Active.clone(),
        Next: Workbench.Next,
        SidebarExpanded: Workbench.Sidebar.Expanded,
        SidebarWidth: Workbench.Sidebar.Width,
        Spaces: Workbench
            .Spaces
            .iter()
            .map(|Space| SavedSpace {
                Id: Space.Id.clone(),
                Name: Space.Name.clone(),
                Workspace: Space.Workspace.clone(),
                Active: Space.Active.clone(),
                Tabs: Space
                    .Tabs
                    .iter()
                    .map(|Tab| SavedTab {
                        Id: Tab.Id.clone(),
                        Name: Tab.Name.clone(),
                        Settled: Tab.Settled,
                        Focus: Tab.Layout.Focused().Raw(),
                        Root: SaveNode(Tab.Layout.Root()),
                        Views: Tab
                            .Views
                            .iter()
                            .map(|(Pane, View)| (Pane.Raw(), View.clone()))
                            .collect(),
                    })
                    .collect(),
            })
            .collect(),
    };
    serde_json::to_vec_pretty(&Saved)
        .map_err(|Error| Failure::New("Terminal.Layout", Error.to_string()))
}
/// A saved workbench, checked whole: every pane has a view, focus and
/// selections name what exists. A layout of the first version is none.
pub fn Decode(Bytes: &[u8]) -> Result<Option<Workbench>> {
    let Versioned: Versioned =
        serde_json::from_slice(Bytes).map_err(|Error| Invalid(&Error.to_string()))?;
    if Versioned.Version == Unbound {
        return Ok(None);
    }
    let Saved: Saved =
        serde_json::from_slice(Bytes).map_err(|Error| Invalid(&Error.to_string()))?;
    if Saved.Version != Version {
        return Err(Invalid("unknown version"));
    }
    if Saved.Spaces.is_empty() {
        return Err(Invalid("no space"));
    }
    let mut Spaces = Vec::new();
    for Space in Saved.Spaces {
        if Space.Tabs.is_empty() {
            return Err(Invalid("a space has no tab"));
        }
        let mut Tabs = Vec::new();
        for Tab in Space.Tabs {
            let mut Panes = Vec::new();
            let Root = LoadNode(Tab.Root, &mut Panes)?;
            let mut Viewed: Vec<u32> = Tab.Views.keys().copied().collect();
            Viewed.sort_unstable();
            Panes.sort_unstable();
            if Viewed != Panes || !Panes.contains(&Tab.Focus) {
                return Err(Invalid("panes, views and focus disagree"));
            }
            Tabs.push(Tab {
                Id: Tab.Id,
                Name: Tab.Name,
                Layout: TileLayout::FromSaved(Root, PaneId::FromRaw(Tab.Focus)),
                Views: Tab
                    .Views
                    .into_iter()
                    .map(|(Pane, View)| (PaneId::FromRaw(Pane), View))
                    .collect(),
                Settled: Tab.Settled,
            });
        }
        if Space
            .Active
            .as_deref()
            .is_some_and(|Active| !Tabs.iter().any(|Tab| Tab.Id == Active))
        {
            return Err(Invalid("a space selects a missing tab"));
        }
        if Space.Workspace.is_some()
            && Spaces
                .iter()
                .any(|Known: &super::Model::Space| Known.Workspace == Space.Workspace)
        {
            return Err(Invalid("two spaces belong to one workspace"));
        }
        Spaces.push(Space {
            Id: Space.Id,
            Name: Space.Name,
            Workspace: Space.Workspace,
            Tabs,
            Active: Space.Active,
        });
    }
    if Saved
        .Active
        .as_deref()
        .is_some_and(|Active| !Spaces.iter().any(|Space| Space.Id == Active))
    {
        return Err(Invalid("the selected space is missing"));
    }
    Ok(Some(Workbench {
        Spaces,
        Active: Saved.Active,
        Next: Saved.Next,
        Sidebar: SidebarLayout {
            Expanded: Saved.SidebarExpanded,
            Width: Saved.SidebarWidth,
        },
    }))
}
/// The saved workbench at `path`, or none when nothing was saved.
pub fn Load(Path: &Path) -> Result<Option<Workbench>> {
    match std::fs::read(Path) {
        Ok(Bytes) => Decode(&Bytes),
        Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(Error) => Err(Failure::New("Terminal.Layout", Error.to_string())),
    }
}
/// Replaces the saved workbench at `path` atomically, readable by its owner only.
pub fn Save(Path: &Path, Workbench: &Workbench) -> Result<()> {
    ArmillaryClientCore::Durable::ReplaceFile(Path, &Encode(Workbench)?)
        .map_err(|Error| Failure::New("Terminal.Storage", Error.to_string()))
}
