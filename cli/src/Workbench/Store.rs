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

const Version: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    Version: u32,
    Spaces: Vec<SavedSpace>,
    Active: Option<String>,
    Next: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSpace {
    Id: String,
    Name: String,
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
        Version: Version,
        Active: Workbench.Active.clone(),
        Next: Workbench.Next,
        Spaces: Workbench
            .Spaces
            .iter()
            .map(|Space| SavedSpace {
                Id: Space.Id.clone(),
                Name: Space.Name.clone(),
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
/// selections name what exists.
pub fn Decode(Bytes: &[u8]) -> Result<Workbench> {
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
        Spaces.push(Space {
            Id: Space.Id,
            Name: Space.Name,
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
    Ok(Workbench {
        Spaces,
        Active: Saved.Active,
        Next: Saved.Next,
    })
}
/// The saved workbench at `path`, or none when nothing was saved.
pub fn Load(Path: &Path) -> Result<Option<Workbench>> {
    match std::fs::read(Path) {
        Ok(Bytes) => Decode(&Bytes).map(Some),
        Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(Error) => Err(Failure::New("Terminal.Layout", Error.to_string())),
    }
}
/// Replaces the saved workbench at `path` atomically, readable by its owner only.
pub fn Save(Path: &Path, Workbench: &Workbench) -> Result<()> {
    use std::io::Write;
    let Fail = |Error: std::io::Error| Failure::New("Terminal.Storage", Error.to_string());
    let Directory = Path
        .parent()
        .ok_or_else(|| Failure::New("Terminal.Storage", "Layout has no directory"))?;
    std::fs::create_dir_all(Directory).map_err(Fail)?;
    let Staged = Directory.join(format!(".workbench-{}", uuid::Uuid::new_v4()));
    let mut Options = std::fs::OpenOptions::new();
    Options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        Options.mode(0o600);
    }
    let mut File = Options.open(&Staged).map_err(Fail)?;
    let Written = File
        .write_all(&Encode(Workbench)?)
        .and_then(|()| File.sync_all())
        .and_then(|()| std::fs::rename(&Staged, Path));
    if let Err(Error) = Written {
        // The staged copy is the only one this attempt made.
        std::fs::remove_file(&Staged).map_err(Fail)?;
        return Err(Fail(Error));
    }
    Ok(())
}
