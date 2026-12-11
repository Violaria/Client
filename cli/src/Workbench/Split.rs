// Copied from herdr `src/layout.rs` at commit ee5bfb5 (https://github.com/herdrdev/herdr),
// Copyright the herdr authors, licensed under the Apache License, Version 2.0
// (http://www.apache.org/licenses/LICENSE-2.0). Modified for Armillary: identifiers in
// camelCase; pane ids are allocated per layout and continue after a restored layout;
// a missing split ratio is an invariant failure instead of a default. The register in
// docs/migration/Herdr代码复用.md lists the changes and their tests.
//! BSP tree layout for tiling panes within a workspace.

use std::cmp::Reverse;

use ratatui::{
    layout::{Direction, Rect},
    widgets::Borders,
};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct PaneId(u32);

impl PaneId {
    pub fn Raw(self) -> u32 {
        self.0
    }

    /// Reconstruct from a saved u32 (persistence only).
    pub fn FromRaw(Id: u32) -> Self {
        Self(Id)
    }
}

/// Snapshot of a pane's position and focus state after layout.
#[derive(Clone)]
pub struct PaneInfo {
    pub Id: PaneId,
    /// Outer rect (including borders if present).
    pub Rect: Rect,
    /// Inner rect (content area, excluding borders). Used for selection.
    pub InnerRect: Rect,
    /// Visible scrollbar lane, when scrollback is present. `inner_rect` may still
    /// exclude a stable hidden gutter when this is `None`.
    pub ScrollbarRect: Option<Rect>,
    /// Borders drawn around this pane after UI chrome is applied.
    pub Borders: Borders,
    pub IsFocused: bool,
}

/// Info about a split boundary, used for mouse drag resize.
#[derive(Clone)]
pub struct SplitBorder {
    /// Position of the divider line (x for horizontal split, y for vertical).
    pub Pos: u16,
    /// Direction of the split that created this border.
    pub Direction: Direction,
    /// Ratio assigned to the first child of this split.
    pub Ratio: f32,
    /// Total area of the split node.
    pub Area: Rect,
    /// Path from root to this split node (false=first, true=second).
    pub Path: Vec<bool>,
}

/// Cardinal direction for pane navigation.
#[derive(Debug, Clone, Copy)]
pub enum NavDirection {
    Left,
    Right,
    Up,
    Down,
}

/// A node in the BSP tree. Public for serialization.
#[derive(Debug, Clone)]
pub enum Node {
    Pane(PaneId),
    Split {
        Direction: Direction,
        Ratio: f32,
        First: Box<Node>,
        Second: Box<Node>,
    },
}

/// BSP tiling layout. Tracks a tree of splits and a focused pane.
#[derive(Debug, Clone)]
pub struct TileLayout {
    Root: Node,
    Focus: PaneId,
    /// Pane focused before `focus`, used by `close_focused`. Only a real focus
    /// move writes it; tree edits go through the target-taking primitives
    /// (`split_pane`, `close_pane`, unfocused `insert_pane_near`) so internal
    /// focus excursions never corrupt it.
    PrevFocus: Option<PaneId>,
    /// The id the next new pane takes; above every id in the tree.
    Next: u32,
}

impl TileLayout {
    /// Create a new layout with a single pane.
    /// Returns (layout, root_pane_id) so the caller can create the pane.
    pub fn New() -> (Self, PaneId) {
        let RootId = PaneId(1);
        (
            Self {
                Root: Node::Pane(RootId),
                Focus: RootId,
                PrevFocus: None,
                Next: 2,
            },
            RootId,
        )
    }

    /// A pane id no pane of this layout holds.
    fn Allocate(&mut self) -> PaneId {
        let Id = PaneId(self.Next);
        self.Next += 1;
        Id
    }

    /// Move focus, recording the pane being left. No-op when focus is unchanged.
    fn SetFocus(&mut self, Id: PaneId) {
        if Id != self.Focus {
            self.PrevFocus = Some(self.Focus);
            self.Focus = Id;
        }
    }

    pub fn Focused(&self) -> PaneId {
        self.Focus
    }

    pub fn PaneCount(&self) -> usize {
        CountPanes(&self.Root)
    }

    /// Compute rects for all panes given the available area.
    pub fn Panes(&self, Area: Rect) -> Vec<PaneInfo> {
        let mut Result = Vec::new();
        CollectPanes(&self.Root, Area, self.Focus, &mut Result);
        Result
    }

    /// Compute pane rects as they will be after splitting `target`, without
    /// changing the layout. Returns the rects and the new pane's index; the
    /// new pane's entry carries `target`'s id.
    pub fn PanesAfterSplit(
        &self,
        Area: Rect,
        Target: PaneId,
        Direction: Direction,
        Ratio: f32,
    ) -> Option<(Vec<PaneInfo>, usize)> {
        let mut Panes = self.Panes(Area);
        let Index = Panes.iter().position(|Info| Info.Id == Target)?;
        let (First, Second) = SplitRect(Panes[Index].Rect, Direction, ValidSplitRatio(Ratio));
        Panes[Index].Rect = First;
        Panes[Index].InnerRect = First;
        let mut NewPane = Panes[Index].clone();
        NewPane.Rect = Second;
        NewPane.InnerRect = Second;
        NewPane.IsFocused = false;
        Panes.insert(Index + 1, NewPane);
        Some((Panes, Index + 1))
    }

    /// Collect all split boundaries for mouse drag resize.
    pub fn Splits(&self, Area: Rect) -> Vec<SplitBorder> {
        let mut Result = Vec::new();
        CollectSplits(&self.Root, Area, &mut Vec::new(), &mut Result);
        Result
    }

    /// Split the focused pane. Returns the new pane's id. Production splits
    /// flow through `Tab` so a failed runtime spawn can roll back; this remains
    /// as the user-split shape for tests.
    #[cfg(test)]
    pub fn SplitFocused(&mut self, Direction: Direction) -> PaneId {
        self.SplitFocusedWithRatio(Direction, 0.5)
    }

    /// Split the focused pane with a custom first-child ratio.
    #[cfg(test)]
    pub fn SplitFocusedWithRatio(&mut self, Direction: Direction, Ratio: f32) -> PaneId {
        let NewId = self
            .SplitPane(self.Focus, Direction, Ratio)
            .expect("focused pane is in the layout");
        self.SetFocus(NewId);
        NewId
    }

    /// Split `target` without moving focus. Returns the new pane's id, or None
    /// when `target` is not in the layout.
    pub fn SplitPane(
        &mut self,
        Target: PaneId,
        Direction: Direction,
        Ratio: f32,
    ) -> Option<PaneId> {
        let NewId = self.Allocate();
        let Node = FindPaneMut(&mut self.Root, Target)?;
        *Node = SplitNode(Target, Direction, NewId, ValidSplitRatio(Ratio));
        Some(NewId)
    }

    /// Insert an existing pane id next to a target pane without allocating a new
    /// pane or spawning a terminal runtime. When `focus` is false, focus and its
    /// history are left untouched.
    pub fn InsertPaneNear(
        &mut self,
        Target: PaneId,
        Moved: PaneId,
        Direction: Direction,
        Ratio: f32,
        Focus: bool,
    ) -> bool {
        if Target == Moved {
            return false;
        }
        let Ids = self.PaneIds();
        if Ids.contains(&Moved) {
            return false;
        }
        let Some(Node) = FindPaneMut(&mut self.Root, Target) else {
            return false;
        };
        *Node = SplitNode(Target, Direction, Moved, ValidSplitRatio(Ratio));
        if Focus {
            self.SetFocus(Moved);
        }
        true
    }

    /// Close the focused pane, returning focus to the pane it came from when
    /// that pane is still open. Returns false if it's the last pane.
    pub fn CloseFocused(&mut self) -> bool {
        if self.PaneCount() <= 1 {
            return false;
        }
        let Target = self.Focus;
        let Ids = self.PaneIds();
        let Pos = Ids
            .iter()
            .position(|Id| *Id == Target)
            .expect("focused pane is in the layout");
        let Ordered = if Pos + 1 < Ids.len() {
            Ids[Pos + 1]
        } else {
            Ids[Pos - 1]
        };
        let NewFocus = match self.PrevFocus {
            Some(Prev) if Prev != Target && Ids.contains(&Prev) => Prev,
            _ => Ordered,
        };
        let Placeholder = PaneId::FromRaw(0);
        let Old = std::mem::replace(&mut self.Root, Node::Pane(Placeholder));
        if let Some(NewRoot) = RemovePane(Old, Target) {
            self.Root = NewRoot;
            self.Focus = NewFocus;
            self.PrevFocus = None;
            true
        } else {
            false
        }
    }

    /// Close any pane. Focus and its history are left alone unless the closed
    /// pane is the focused one.
    pub fn ClosePane(&mut self, Id: PaneId) -> bool {
        if self.Focus == Id {
            return self.CloseFocused();
        }
        if self.PaneCount() <= 1 || !self.PaneIds().contains(&Id) {
            return false;
        }
        let Placeholder = PaneId::FromRaw(0);
        let Old = std::mem::replace(&mut self.Root, Node::Pane(Placeholder));
        let Some(NewRoot) = RemovePane(Old, Id) else {
            return false;
        };
        self.Root = NewRoot;
        if self.PrevFocus == Some(Id) {
            self.PrevFocus = None;
        }
        true
    }

    pub fn FocusPane(&mut self, Id: PaneId) {
        if self.PaneIds().contains(&Id) {
            self.SetFocus(Id);
        }
    }

    /// Swap two pane ids in the layout tree while preserving split shape and
    /// ratios. Returns true only when both panes exist and are different.
    pub fn SwapPanes(&mut self, First: PaneId, Second: PaneId) -> bool {
        if First == Second {
            return false;
        }
        let Ids = self.PaneIds();
        if !Ids.contains(&First) || !Ids.contains(&Second) {
            return false;
        }
        SwapPaneIds(&mut self.Root, First, Second);
        true
    }

    /// Set the ratio of a split node at the given path.
    pub fn SetRatioAt(&mut self, Path: &[bool], Ratio: f32) -> bool {
        SetRatioAt(&mut self.Root, Path, Ratio.clamp(0.1, 0.9))
    }

    /// Adjust the nearest split in the given direction for the focused pane.
    /// `delta` is positive to grow, negative to shrink.
    pub fn ResizeFocused(&mut self, Nav: NavDirection, Delta: f32, Area: Rect) {
        let Panes = self.Panes(Area);
        let Some(Focused) = Panes.iter().find(|P| P.IsFocused) else {
            return;
        };
        let FocusedRect = Focused.Rect;
        let Splits = self.Splits(Area);

        let TargetDir = match Nav {
            NavDirection::Left | NavDirection::Right => Direction::Horizontal,
            NavDirection::Up | NavDirection::Down => Direction::Vertical,
        };
        let Grows = matches!(Nav, NavDirection::Right | NavDirection::Down);

        let Best = NearestResizeSplit(&Splits, TargetDir, FocusedRect, Nav).or_else(|| {
            NearestResizeSplit(&Splits, TargetDir, FocusedRect, OppositeDirection(Nav))
        });

        if let Some(Split) = Best {
            let Path = Split.Path.clone();
            let CurrentRatio =
                GetRatioAt(&self.Root, &Path).expect("a split border names a split of the tree");
            let Adj = if Grows { Delta } else { -Delta };
            self.SetRatioAt(&Path, CurrentRatio + Adj);
        }
    }

    pub fn ResizePane(
        &mut self,
        Wanted: PaneId,
        Nav: NavDirection,
        Delta: f32,
        Area: Rect,
    ) -> bool {
        if !self.PaneIds().contains(&Wanted) {
            return false;
        }
        let Before = SplitRatios(&self.Root);
        let PreviousFocus = self.Focus;
        self.Focus = Wanted;
        self.ResizeFocused(Nav, Delta, Area);
        self.Focus = PreviousFocus;
        SplitRatios(&self.Root) != Before
    }

    pub fn PaneIds(&self) -> Vec<PaneId> {
        let mut Ids = Vec::new();
        CollectIds(&self.Root, &mut Ids);
        Ids
    }

    /// Access the tree root for serialization.
    pub fn Root(&self) -> &Node {
        &self.Root
    }

    /// Reconstruct a layout from a saved tree.
    pub fn FromSaved(Root: Node, Focus: PaneId) -> Self {
        let mut Ids = Vec::new();
        CollectIds(&Root, &mut Ids);
        let Next = Ids
            .iter()
            .map(|Id| Id.0)
            .max()
            .map_or(1, |Highest| Highest + 1);
        Self {
            Root,
            Focus,
            PrevFocus: None,
            Next,
        }
    }
}

// --- Directional pane navigation ---

/// Find the nearest pane in the given direction from `focused`.
pub fn FindInDirection(
    Focused: &PaneInfo,
    Direction: NavDirection,
    Panes: &[PaneInfo],
) -> Option<PaneId> {
    let Fr = Focused.Rect;

    Panes
        .iter()
        .enumerate()
        .filter(|(_, P)| P.Id != Focused.Id)
        .filter(|(_, P)| {
            let R = P.Rect;
            match Direction {
                NavDirection::Left => {
                    R.x + R.width <= Fr.x && RangesOverlap(R.y, R.height, Fr.y, Fr.height)
                }
                NavDirection::Right => {
                    R.x >= Fr.x + Fr.width && RangesOverlap(R.y, R.height, Fr.y, Fr.height)
                }
                NavDirection::Up => {
                    R.y + R.height <= Fr.y && RangesOverlap(R.x, R.width, Fr.x, Fr.width)
                }
                NavDirection::Down => {
                    R.y >= Fr.y + Fr.height && RangesOverlap(R.x, R.width, Fr.x, Fr.width)
                }
            }
        })
        .min_by_key(|(Index, P)| {
            let R = P.Rect;
            let EdgeDistance = match Direction {
                NavDirection::Left => Fr.x.saturating_sub(R.x + R.width),
                NavDirection::Right => R.x.saturating_sub(Fr.x + Fr.width),
                NavDirection::Up => Fr.y.saturating_sub(R.y + R.height),
                NavDirection::Down => R.y.saturating_sub(Fr.y + Fr.height),
            };
            let Overlap = match Direction {
                NavDirection::Left | NavDirection::Right => {
                    RangeOverlapAmount(R.y, R.height, Fr.y, Fr.height)
                }
                NavDirection::Up | NavDirection::Down => {
                    RangeOverlapAmount(R.x, R.width, Fr.x, Fr.width)
                }
            };
            let CenterDistance = match Direction {
                NavDirection::Left | NavDirection::Right => {
                    RangeCenterDistance(R.y, R.height, Fr.y, Fr.height)
                }
                NavDirection::Up | NavDirection::Down => {
                    RangeCenterDistance(R.x, R.width, Fr.x, Fr.width)
                }
            };
            (EdgeDistance, Reverse(Overlap), CenterDistance, *Index)
        })
        .map(|(_, P)| P.Id)
}

fn RangesOverlap(AStart: u16, ALen: u16, BStart: u16, BLen: u16) -> bool {
    AStart < BStart + BLen && AStart + ALen > BStart
}

fn SplitOnRequestedEdge(Split: &SplitBorder, Focused: Rect, Nav: NavDirection) -> bool {
    SplitEdgeDistance(Split, Focused, Nav) <= 1
}

fn SplitAreaOverlapsFocusedPane(Split: &SplitBorder, Focused: Rect, Nav: NavDirection) -> bool {
    match Nav {
        NavDirection::Left | NavDirection::Right => {
            RangesOverlap(Split.Area.y, Split.Area.height, Focused.y, Focused.height)
        }
        NavDirection::Up | NavDirection::Down => {
            RangesOverlap(Split.Area.x, Split.Area.width, Focused.x, Focused.width)
        }
    }
}

fn NearestResizeSplit(
    Splits: &[SplitBorder],
    TargetDir: Direction,
    Focused: Rect,
    Nav: NavDirection,
) -> Option<&SplitBorder> {
    Splits
        .iter()
        .filter(|S| S.Direction == TargetDir)
        .filter(|S| SplitAreaOverlapsFocusedPane(S, Focused, Nav))
        .filter(|S| SplitOnRequestedEdge(S, Focused, Nav))
        .min_by_key(|S| SplitEdgeDistance(S, Focused, Nav))
}

fn OppositeDirection(Nav: NavDirection) -> NavDirection {
    match Nav {
        NavDirection::Left => NavDirection::Right,
        NavDirection::Right => NavDirection::Left,
        NavDirection::Up => NavDirection::Down,
        NavDirection::Down => NavDirection::Up,
    }
}

fn SplitEdgeDistance(Split: &SplitBorder, Focused: Rect, Nav: NavDirection) -> u32 {
    match Nav {
        NavDirection::Left => (Split.Pos as i32 - Focused.x as i32).unsigned_abs(),
        NavDirection::Right => {
            (Split.Pos as i32 - (Focused.x + Focused.width) as i32).unsigned_abs()
        }
        NavDirection::Up => (Split.Pos as i32 - Focused.y as i32).unsigned_abs(),
        NavDirection::Down => {
            (Split.Pos as i32 - (Focused.y + Focused.height) as i32).unsigned_abs()
        }
    }
}

fn RangeOverlapAmount(AStart: u16, ALen: u16, BStart: u16, BLen: u16) -> u16 {
    let AEnd = AStart.saturating_add(ALen);
    let BEnd = BStart.saturating_add(BLen);
    AEnd.min(BEnd).saturating_sub(AStart.max(BStart))
}

fn RangeCenterDistance(AStart: u16, ALen: u16, BStart: u16, BLen: u16) -> u16 {
    let ACenter = AStart.saturating_mul(2).saturating_add(ALen);
    let BCenter = BStart.saturating_mul(2).saturating_add(BLen);
    ACenter.abs_diff(BCenter)
}

// --- Tree operations ---

fn CountPanes(Node: &Node) -> usize {
    match Node {
        Node::Pane(_) => 1,
        Node::Split { First, Second, .. } => CountPanes(First) + CountPanes(Second),
    }
}

fn CollectPanes(Node: &Node, Area: Rect, Focus: PaneId, Result: &mut Vec<PaneInfo>) {
    match Node {
        Node::Pane(Id) => {
            Result.push(PaneInfo {
                Id: *Id,
                Rect: Area,
                // inner_rect is set during render when we know if borders are shown
                InnerRect: Area,
                ScrollbarRect: None,
                Borders: Borders::NONE,
                IsFocused: *Id == Focus,
            });
        }
        Node::Split {
            Direction,
            Ratio,
            First,
            Second,
        } => {
            let (A, B) = SplitRect(Area, *Direction, *Ratio);
            CollectPanes(First, A, Focus, Result);
            CollectPanes(Second, B, Focus, Result);
        }
    }
}

fn CollectSplits(Node: &Node, Area: Rect, Path: &mut Vec<bool>, Result: &mut Vec<SplitBorder>) {
    if let Node::Split {
        Direction,
        Ratio,
        First,
        Second,
    } = Node
    {
        let (A, B) = SplitRect(Area, *Direction, *Ratio);
        let Pos = match Direction {
            Direction::Horizontal => A.x + A.width,
            Direction::Vertical => A.y + A.height,
        };
        Result.push(SplitBorder {
            Pos,
            Direction: *Direction,
            Ratio: *Ratio,
            Area,
            Path: Path.clone(),
        });
        Path.push(false);
        CollectSplits(First, A, Path, Result);
        Path.pop();
        Path.push(true);
        CollectSplits(Second, B, Path, Result);
        Path.pop();
    }
}

fn CollectIds(Node: &Node, Ids: &mut Vec<PaneId>) {
    match Node {
        Node::Pane(Id) => Ids.push(*Id),
        Node::Split { First, Second, .. } => {
            CollectIds(First, Ids);
            CollectIds(Second, Ids);
        }
    }
}

fn SplitRatios(Node: &Node) -> Vec<(Vec<bool>, f32)> {
    fn Collect(Node: &Node, Path: &mut Vec<bool>, Out: &mut Vec<(Vec<bool>, f32)>) {
        match Node {
            Node::Pane(_) => {}
            Node::Split {
                Ratio,
                First,
                Second,
                ..
            } => {
                Out.push((Path.clone(), *Ratio));
                Path.push(false);
                Collect(First, Path, Out);
                Path.pop();
                Path.push(true);
                Collect(Second, Path, Out);
                Path.pop();
            }
        }
    }

    let mut Out = Vec::new();
    Collect(Node, &mut Vec::new(), &mut Out);
    Out
}

fn SwapPaneIds(Node: &mut Node, First: PaneId, Second: PaneId) {
    match Node {
        Node::Pane(Id) if *Id == First => *Id = Second,
        Node::Pane(Id) if *Id == Second => *Id = First,
        Node::Pane(_) => {}
        Node::Split {
            First: FirstChild,
            Second: SecondChild,
            ..
        } => {
            SwapPaneIds(FirstChild, First, Second);
            SwapPaneIds(SecondChild, First, Second);
        }
    }
}

fn FindPaneMut(Node: &mut Node, Target: PaneId) -> Option<&mut Node> {
    match Node {
        Node::Pane(Id) if *Id == Target => Some(Node),
        Node::Pane(_) => None,
        Node::Split { First, Second, .. } => {
            FindPaneMut(First, Target).or_else(|| FindPaneMut(Second, Target))
        }
    }
}

fn SplitNode(Target: PaneId, Direction: Direction, NewId: PaneId, SplitRatio: f32) -> Node {
    Node::Split {
        Direction,
        Ratio: SplitRatio,
        First: Box::new(Node::Pane(Target)),
        Second: Box::new(Node::Pane(NewId)),
    }
}

pub(crate) fn ValidSplitRatio(Ratio: f32) -> f32 {
    if Ratio.is_finite() {
        Ratio.clamp(0.1, 0.9)
    } else {
        0.5
    }
}

fn RemovePane(Node: Node, Target: PaneId) -> Option<Node> {
    match Node {
        Node::Pane(Id) if Id == Target => None,
        Node::Pane(_) => Some(Node),
        Node::Split {
            Direction,
            Ratio,
            First,
            Second,
        } => match (RemovePane(*First, Target), RemovePane(*Second, Target)) {
            (None, Some(S)) => Some(S),
            (Some(F), None) => Some(F),
            (Some(F), Some(S)) => Some(Node::Split {
                Direction,
                Ratio,
                First: Box::new(F),
                Second: Box::new(S),
            }),
            (None, None) => None,
        },
    }
}

fn SetRatioAt(Node: &mut Node, Path: &[bool], NewRatio: f32) -> bool {
    if let Node::Split {
        Ratio,
        First,
        Second,
        ..
    } = Node
    {
        if Path.is_empty() {
            *Ratio = NewRatio;
            true
        } else if Path[0] {
            SetRatioAt(Second, &Path[1..], NewRatio)
        } else {
            SetRatioAt(First, &Path[1..], NewRatio)
        }
    } else {
        false
    }
}

fn GetRatioAt(Node: &Node, Path: &[bool]) -> Option<f32> {
    if let Node::Split {
        Ratio,
        First,
        Second,
        ..
    } = Node
    {
        if Path.is_empty() {
            Some(*Ratio)
        } else if Path[0] {
            GetRatioAt(Second, &Path[1..])
        } else {
            GetRatioAt(First, &Path[1..])
        }
    } else {
        None
    }
}

fn SplitRect(Area: Rect, Direction: Direction, Ratio: f32) -> (Rect, Rect) {
    match Direction {
        Direction::Horizontal => {
            let FirstW = ((Area.width as f32) * Ratio).round() as u16;
            let SecondW = Area.width.saturating_sub(FirstW);
            (
                Rect::new(Area.x, Area.y, FirstW, Area.height),
                Rect::new(Area.x + FirstW, Area.y, SecondW, Area.height),
            )
        }
        Direction::Vertical => {
            let FirstH = ((Area.height as f32) * Ratio).round() as u16;
            let SecondH = Area.height.saturating_sub(FirstH);
            (
                Rect::new(Area.x, Area.y, Area.width, FirstH),
                Rect::new(Area.x, Area.y + FirstH, Area.width, SecondH),
            )
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;

    #[test]
    fn SplitPathsPreservePreorderGeometryAndResizeTargets() {
        let Ids = [1, 2, 3, 4].map(PaneId::FromRaw);
        let mut Layout = TileLayout::FromSaved(
            Node::Split {
                Direction: Direction::Horizontal,
                Ratio: 0.5,
                First: Box::new(SplitNode(Ids[0], Direction::Vertical, Ids[1], 0.5)),
                Second: Box::new(SplitNode(Ids[2], Direction::Vertical, Ids[3], 0.25)),
            },
            Ids[0],
        );
        let Area = Rect::new(3, 7, 120, 80);
        let Splits = Layout.Splits(Area);
        assert_eq!(Splits.len(), 3);
        for (Split, (Path, Direction, Pos, Rect)) in Splits.iter().zip([
            (vec![], Direction::Horizontal, 63, Area),
            (
                vec![false],
                Direction::Vertical,
                47,
                Rect::new(3, 7, 60, 80),
            ),
            (
                vec![true],
                Direction::Vertical,
                27,
                Rect::new(63, 7, 60, 80),
            ),
        ]) {
            assert_eq!(
                (Split.Path.clone(), Split.Direction, Split.Pos, Split.Area),
                (Path, Direction, Pos, Rect)
            );
        }
        assert!(Layout.SetRatioAt(&Splits[2].Path, 0.5));
        let Resized = Layout.Splits(Area);
        assert_eq!(Resized[1].Pos, Splits[1].Pos);
        assert_eq!(Resized[2].Pos, 47);
    }

    #[test]
    fn RejectedSplitsAndInsertionsPreserveLayoutAndFocusHistory() {
        let (mut Layout, Root) = TileLayout::New();
        let Second = Layout.SplitFocused(Direction::Horizontal);
        let Absent = PaneId::FromRaw(900);
        let Before = PaneRects(&Layout);
        let Splits = SplitSnapshot(&Layout);
        assert!(Layout.SplitPane(Absent, Direction::Vertical, 0.5).is_none());
        for (Target, Moved) in [(Absent, PaneId::FromRaw(901)), (Root, Second), (Root, Root)] {
            assert!(!Layout.InsertPaneNear(Target, Moved, Direction::Vertical, 0.3, true));
        }
        assert_eq!(PaneRects(&Layout), Before);
        assert_eq!(SplitSnapshot(&Layout), Splits);
        assert_eq!(Layout.Focused(), Second);
        assert_eq!(Layout.PrevFocus, Some(Root));
        assert!(Layout.CloseFocused());
        assert_eq!(Layout.Focused(), Root);
    }

    #[test]
    fn SplittingADeepLeafPreservesOtherBranchesAndFocus() {
        let (mut Layout, Root) = TileLayout::New();
        let Right = Layout.SplitPane(Root, Direction::Horizontal, 0.6).unwrap();
        let BottomLeft = Layout.SplitPane(Root, Direction::Vertical, 0.4).unwrap();
        let RightRect = PaneRect(&Layout, Right);
        let Focus = Layout.Focused();
        let New = Layout
            .SplitPane(BottomLeft, Direction::Horizontal, f32::NAN)
            .unwrap();
        assert_eq!(Layout.PaneIds(), [Root, BottomLeft, New, Right]);
        assert_eq!(PaneRect(&Layout, Right), RightRect);
        assert_eq!(Layout.Focused(), Focus);
        assert_eq!(
            SplitSnapshot(&Layout),
            [
                (Direction::Horizontal, 0.6),
                (Direction::Vertical, 0.4),
                (Direction::Horizontal, 0.5)
            ]
        );
    }

    #[test]
    fn PanesAfterSplitPredictsTheRealSplitGeometry() {
        let Area = Rect::new(3, 1, 121, 37);
        let (mut Layout, Root) = TileLayout::New();
        let Right = Layout.SplitPane(Root, Direction::Horizontal, 0.6).unwrap();
        let BottomLeft = Layout.SplitPane(Root, Direction::Vertical, 0.4).unwrap();
        for (Target, Direction, Ratio) in [
            (BottomLeft, Direction::Horizontal, 0.5),
            (Right, Direction::Vertical, 0.3),
            (Root, Direction::Horizontal, f32::NAN),
        ] {
            let (Predicted, NewIndex) = Layout
                .PanesAfterSplit(Area, Target, Direction, Ratio)
                .unwrap();
            let NewId = Layout.SplitPane(Target, Direction, Ratio).unwrap();
            let Actual: Vec<_> = Layout
                .Panes(Area)
                .into_iter()
                .map(|Info| Info.Rect)
                .collect();
            assert_eq!(
                Predicted.iter().map(|Info| Info.Rect).collect::<Vec<_>>(),
                Actual
            );
            assert_eq!(Layout.PaneIds()[NewIndex], NewId);
        }
        assert!(
            Layout
                .PanesAfterSplit(Area, PaneId::FromRaw(902), Direction::Vertical, 0.5)
                .is_none()
        );
    }

    fn Pane(Id: u32) -> PaneId {
        PaneId::FromRaw(Id)
    }

    fn SampleLayout() -> TileLayout {
        TileLayout::FromSaved(
            Node::Split {
                Direction: Direction::Horizontal,
                Ratio: 0.3,
                First: Box::new(Node::Pane(Pane(1))),
                Second: Box::new(Node::Split {
                    Direction: Direction::Vertical,
                    Ratio: 0.6,
                    First: Box::new(Node::Pane(Pane(2))),
                    Second: Box::new(Node::Split {
                        Direction: Direction::Horizontal,
                        Ratio: 0.4,
                        First: Box::new(Node::Pane(Pane(3))),
                        Second: Box::new(Node::Pane(Pane(4))),
                    }),
                }),
            },
            Pane(2),
        )
    }

    fn PaneRects(Layout: &TileLayout) -> Vec<(PaneId, Rect)> {
        Layout
            .Panes(Rect::new(0, 0, 100, 40))
            .into_iter()
            .map(|Info| (Info.Id, Info.Rect))
            .collect()
    }

    fn PaneRect(Layout: &TileLayout, Wanted: PaneId) -> Rect {
        PaneRects(Layout)
            .into_iter()
            .find_map(|(Id, Rect)| (Id == Wanted).then_some(Rect))
            .expect("pane should exist")
    }

    fn SplitSnapshot(Layout: &TileLayout) -> Vec<(Direction, f32)> {
        fn Collect(Node: &Node, Out: &mut Vec<(Direction, f32)>) {
            match Node {
                Node::Pane(_) => {}
                Node::Split {
                    Direction,
                    Ratio,
                    First,
                    Second,
                } => {
                    Out.push((*Direction, *Ratio));
                    Collect(First, Out);
                    Collect(Second, Out);
                }
            }
        }

        let mut Out = Vec::new();
        Collect(Layout.Root(), &mut Out);
        Out
    }

    #[test]
    fn SwapPanesExchangesLeafIdsWithoutChangingCells() {
        let mut Layout = SampleLayout();
        let BeforeRects = PaneRects(&Layout);
        let BeforeSplits = SplitSnapshot(&Layout);

        assert!(Layout.SwapPanes(Pane(2), Pane(4)));

        assert_eq!(Layout.PaneCount(), 4);
        assert_eq!(SplitSnapshot(&Layout), BeforeSplits);
        assert_eq!(Layout.Focused(), Pane(2));

        let AfterRects = PaneRects(&Layout);
        assert_eq!(AfterRects[0], BeforeRects[0]);
        assert_eq!(AfterRects[1], (Pane(4), BeforeRects[1].1));
        assert_eq!(AfterRects[2], BeforeRects[2]);
        assert_eq!(AfterRects[3], (Pane(2), BeforeRects[3].1));
    }

    #[test]
    fn SwapPanesIsNoopForSameOrMissingPane() {
        let mut Layout = SampleLayout();
        let BeforeRects = PaneRects(&Layout);
        let BeforeSplits = SplitSnapshot(&Layout);
        let BeforeFocus = Layout.Focused();

        assert!(!Layout.SwapPanes(Pane(2), Pane(2)));
        assert!(!Layout.SwapPanes(Pane(2), Pane(99)));
        assert!(!Layout.SwapPanes(Pane(99), Pane(2)));

        assert_eq!(PaneRects(&Layout), BeforeRects);
        assert_eq!(SplitSnapshot(&Layout), BeforeSplits);
        assert_eq!(Layout.Focused(), BeforeFocus);
    }

    #[test]
    fn InsertExistingPaneNearTargetPreservesExistingIdsAndFocusesMovedPane() {
        let (mut Layout, Root) = TileLayout::New();
        let Moved = Pane(99);

        assert!(Layout.InsertPaneNear(Root, Moved, Direction::Horizontal, 0.25, true));

        assert_eq!(Layout.PaneCount(), 2);
        assert_eq!(Layout.PaneIds(), vec![Root, Moved]);
        assert_eq!(Layout.Focused(), Moved);
        let Splits = SplitSnapshot(&Layout);
        assert_eq!(Splits, vec![(Direction::Horizontal, 0.25)]);
        assert_eq!(PaneRect(&Layout, Root), Rect::new(0, 0, 25, 40));
        assert_eq!(PaneRect(&Layout, Moved), Rect::new(25, 0, 75, 40));
    }

    #[test]
    fn SplitFocusedWithRatioSetsNewSplitRatio() {
        let (mut Layout, Root) = TileLayout::New();
        Layout.FocusPane(Root);

        Layout.SplitFocusedWithRatio(Direction::Horizontal, 0.333);

        let Splits = SplitSnapshot(&Layout);
        assert_eq!(Splits.len(), 1);
        assert_eq!(Splits[0].0, Direction::Horizontal);
        assert!((Splits[0].1 - 0.333).abs() < f32::EPSILON);
    }

    #[test]
    fn ResizePanePreservesFocusAndReportsChange() {
        let mut Layout = SampleLayout();
        let OriginalFocus = Layout.Focused();

        assert!(Layout.ResizePane(Pane(1), NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40),));

        assert_eq!(Layout.Focused(), OriginalFocus);
        let Split = SplitSnapshot(&Layout)[0];
        assert_eq!(Split.0, Direction::Horizontal);
        assert!((Split.1 - 0.35).abs() < f32::EPSILON);
    }

    #[test]
    fn ResizeSecondChildTowardSplitDecreasesRatio() {
        let (mut Layout, Root) = TileLayout::New();
        let Right = Layout.SplitFocused(Direction::Horizontal);
        Layout.FocusPane(Root);

        assert!(Layout.ResizePane(Right, NavDirection::Left, 0.05, Rect::new(0, 0, 100, 40),));

        let Split = SplitSnapshot(&Layout)[0];
        assert_eq!(Split.0, Direction::Horizontal);
        assert!((Split.1 - 0.45).abs() < f32::EPSILON);
        assert_eq!(Layout.Focused(), Root);
    }

    #[test]
    fn ResizeOuterEdgesShrinkFocusedPane() {
        let (mut Horizontal, Left) = TileLayout::New();
        Horizontal.SplitFocused(Direction::Horizontal);

        assert!(Horizontal.ResizePane(Left, NavDirection::Left, 0.05, Rect::new(0, 0, 100, 40),));
        let Split = SplitSnapshot(&Horizontal)[0];
        assert_eq!(Split.0, Direction::Horizontal);
        assert!((Split.1 - 0.45).abs() < f32::EPSILON);

        let (mut Horizontal, _Left) = TileLayout::New();
        let Right = Horizontal.SplitFocused(Direction::Horizontal);

        assert!(Horizontal.ResizePane(Right, NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40),));
        let Split = SplitSnapshot(&Horizontal)[0];
        assert_eq!(Split.0, Direction::Horizontal);
        assert!((Split.1 - 0.55).abs() < f32::EPSILON);

        let (mut Vertical, Top) = TileLayout::New();
        Vertical.SplitFocused(Direction::Vertical);

        assert!(Vertical.ResizePane(Top, NavDirection::Up, 0.05, Rect::new(0, 0, 100, 40),));
        let Split = SplitSnapshot(&Vertical)[0];
        assert_eq!(Split.0, Direction::Vertical);
        assert!((Split.1 - 0.45).abs() < f32::EPSILON);

        let (mut Vertical, _Top) = TileLayout::New();
        let Bottom = Vertical.SplitFocused(Direction::Vertical);

        assert!(Vertical.ResizePane(Bottom, NavDirection::Down, 0.05, Rect::new(0, 0, 100, 40),));
        let Split = SplitSnapshot(&Vertical)[0];
        assert_eq!(Split.0, Direction::Vertical);
        assert!((Split.1 - 0.55).abs() < f32::EPSILON);
    }

    #[test]
    fn ResizeOuterEdgeFallsBackToHorizontalAncestorSplit() {
        let mut Layout = TileLayout::FromSaved(
            Node::Split {
                Direction: Direction::Horizontal,
                Ratio: 0.6,
                First: Box::new(Node::Split {
                    Direction: Direction::Vertical,
                    Ratio: 0.5,
                    First: Box::new(Node::Pane(Pane(1))),
                    Second: Box::new(Node::Pane(Pane(2))),
                }),
                Second: Box::new(Node::Pane(Pane(3))),
            },
            Pane(1),
        );
        let Before = PaneRect(&Layout, Pane(1));

        assert!(Layout.ResizePane(Pane(1), NavDirection::Left, 0.05, Rect::new(0, 0, 100, 40),));

        let After = PaneRect(&Layout, Pane(1));
        assert_eq!(After.height, Before.height);
        assert!(After.width < Before.width);
        let Splits = SplitSnapshot(&Layout);
        assert_eq!(Splits[0].0, Direction::Horizontal);
        assert!((Splits[0].1 - 0.55).abs() < f32::EPSILON);
        assert_eq!(Splits[1], (Direction::Vertical, 0.5));
    }

    #[test]
    fn ResizeOuterEdgeFallsBackToVerticalAncestorSplit() {
        let mut Layout = TileLayout::FromSaved(
            Node::Split {
                Direction: Direction::Vertical,
                Ratio: 0.6,
                First: Box::new(Node::Split {
                    Direction: Direction::Horizontal,
                    Ratio: 0.5,
                    First: Box::new(Node::Pane(Pane(1))),
                    Second: Box::new(Node::Pane(Pane(2))),
                }),
                Second: Box::new(Node::Pane(Pane(3))),
            },
            Pane(1),
        );
        let Before = PaneRect(&Layout, Pane(1));

        assert!(Layout.ResizePane(Pane(1), NavDirection::Up, 0.05, Rect::new(0, 0, 100, 40),));

        let After = PaneRect(&Layout, Pane(1));
        assert_eq!(After.width, Before.width);
        assert!(After.height < Before.height);
        let Splits = SplitSnapshot(&Layout);
        assert_eq!(Splits[0].0, Direction::Vertical);
        assert!((Splits[0].1 - 0.55).abs() < f32::EPSILON);
        assert_eq!(Splits[1], (Direction::Horizontal, 0.5));
    }

    #[test]
    fn ResizeUsesSplitInSameBranchWhenBordersShareCoordinate() {
        let mut Layout = TileLayout::FromSaved(
            Node::Split {
                Direction: Direction::Vertical,
                Ratio: 0.5,
                First: Box::new(Node::Split {
                    Direction: Direction::Horizontal,
                    Ratio: 0.5,
                    First: Box::new(Node::Pane(Pane(1))),
                    Second: Box::new(Node::Pane(Pane(2))),
                }),
                Second: Box::new(Node::Split {
                    Direction: Direction::Horizontal,
                    Ratio: 0.5,
                    First: Box::new(Node::Pane(Pane(3))),
                    Second: Box::new(Node::Pane(Pane(4))),
                }),
            },
            Pane(3),
        );

        assert!(Layout.ResizePane(Pane(3), NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40),));

        let Splits = SplitSnapshot(&Layout);
        assert_eq!(Splits[0], (Direction::Vertical, 0.5));
        assert_eq!(Splits[1], (Direction::Horizontal, 0.5));
        assert_eq!(Splits[2].0, Direction::Horizontal);
        assert!((Splits[2].1 - 0.55).abs() < f32::EPSILON);
    }

    #[test]
    fn FindInDirectionTiebreaksByLargerOverlapBeforeLayoutOrder() {
        let Focused = PaneInfo {
            Id: Pane(1),
            Rect: Rect::new(10, 10, 10, 10),
            InnerRect: Rect::new(10, 10, 10, 10),
            ScrollbarRect: None,
            Borders: Borders::NONE,
            IsFocused: true,
        };
        let SmallOverlapFirst = PaneInfo {
            Id: Pane(2),
            Rect: Rect::new(0, 10, 10, 2),
            InnerRect: Rect::new(0, 10, 10, 2),
            ScrollbarRect: None,
            Borders: Borders::NONE,
            IsFocused: false,
        };
        let LargerOverlapSecond = PaneInfo {
            Id: Pane(3),
            Rect: Rect::new(0, 10, 10, 8),
            InnerRect: Rect::new(0, 10, 10, 8),
            ScrollbarRect: None,
            Borders: Borders::NONE,
            IsFocused: false,
        };
        let Panes = vec![Focused.clone(), SmallOverlapFirst, LargerOverlapSecond];

        assert_eq!(
            FindInDirection(&Focused, NavDirection::Left, &Panes),
            Some(Pane(3))
        );
    }

    #[test]
    fn CloseFocusedReturnsToThePaneFocusCameFrom() {
        let mut Layout = SampleLayout();
        Layout.FocusPane(Pane(4));

        assert!(Layout.CloseFocused());

        assert_eq!(Layout.Focused(), Pane(2));
    }

    #[test]
    fn CloseFocusedReturnsToThePaneThatOpenedASplit() {
        // Allocated ids only: sample_layout() uses from_raw and shares the id
        // space with the allocator.
        let (mut Layout, First) = TileLayout::New();
        let Second = Layout.SplitFocused(Direction::Horizontal);
        let Third = Layout.SplitFocused(Direction::Vertical);
        assert_eq!(Layout.PaneIds().len(), 3);

        Layout.FocusPane(First);
        let Opened = Layout.SplitFocused(Direction::Horizontal);
        assert_eq!(Layout.Focused(), Opened);

        assert!(Layout.CloseFocused());

        assert_eq!(Layout.Focused(), First);
        assert!(Layout.PaneIds().contains(&Second));
        assert!(Layout.PaneIds().contains(&Third));
    }

    #[test]
    fn ClosingABackgroundPaneKeepsTheFocusedPaneHistory() {
        let mut Layout = SampleLayout();
        Layout.FocusPane(Pane(4));

        assert!(Layout.ClosePane(Pane(1)));
        assert_eq!(Layout.Focused(), Pane(4));

        assert!(Layout.CloseFocused());
        assert_eq!(Layout.Focused(), Pane(2));
    }

    #[test]
    fn ClosingTheRememberedPaneDropsTheFocusHistory() {
        let mut Layout = SampleLayout();
        Layout.FocusPane(Pane(4));

        assert!(Layout.ClosePane(Pane(2)));

        assert!(Layout.CloseFocused());
        assert_eq!(Layout.Focused(), Pane(3));
    }

    #[test]
    fn CloseFocusedUsesTreeOrderWithoutFocusHistory() {
        let mut Layout = SampleLayout();

        assert!(Layout.CloseFocused());

        assert_eq!(Layout.Focused(), Pane(3));
    }

    #[test]
    fn CloseFocusedDoesNotReuseHistoryAfterItIsConsumed() {
        let mut Layout = SampleLayout();
        Layout.FocusPane(Pane(4));

        assert!(Layout.CloseFocused());
        assert_eq!(Layout.Focused(), Pane(2));

        assert!(Layout.CloseFocused());
        assert_eq!(Layout.Focused(), Pane(3));
    }

    #[test]
    fn ResizeDoesNotDisturbTheCloseFocusTarget() {
        let mut Layout = SampleLayout();
        Layout.FocusPane(Pane(4));
        Layout.ResizePane(Pane(1), NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40));

        assert!(Layout.CloseFocused());

        assert_eq!(Layout.Focused(), Pane(2));
    }

    #[test]
    fn SplitPaneLeavesFocusAndHistoryUntouched() {
        let mut Layout = SampleLayout();
        Layout.FocusPane(Pane(4));

        let NewId = Layout
            .SplitPane(Pane(1), Direction::Horizontal, 0.5)
            .expect("target exists");

        assert!(Layout.PaneIds().contains(&NewId));
        assert_eq!(Layout.Focused(), Pane(4));
        assert!(Layout.CloseFocused());
        assert_eq!(Layout.Focused(), Pane(2));
    }

    #[test]
    fn SplitPaneMissingTargetChangesNothing() {
        let mut Layout = SampleLayout();
        let Ids = Layout.PaneIds();

        assert_eq!(Layout.SplitPane(Pane(99), Direction::Horizontal, 0.5), None);

        assert_eq!(Layout.PaneIds(), Ids);
    }

    #[test]
    fn InsertPaneNearUnfocusedKeepsFocusAndHistory() {
        let mut Layout = SampleLayout();
        Layout.FocusPane(Pane(4));

        assert!(Layout.InsertPaneNear(Pane(1), Pane(9), Direction::Horizontal, 0.5, false));

        assert_eq!(Layout.Focused(), Pane(4));
        assert!(Layout.CloseFocused());
        assert_eq!(Layout.Focused(), Pane(2));
    }

    #[test]
    fn FailedSplitRollbackPreservesFocusHistory() {
        let mut Layout = SampleLayout();
        Layout.FocusPane(Pane(4));

        let NewId = Layout
            .SplitPane(Layout.Focused(), Direction::Horizontal, 0.5)
            .expect("target exists");
        assert!(Layout.ClosePane(NewId));

        assert_eq!(Layout.Focused(), Pane(4));
        assert!(Layout.CloseFocused());
        assert_eq!(Layout.Focused(), Pane(2));
    }
}
