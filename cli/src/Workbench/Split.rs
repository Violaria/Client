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
    pub fn raw(self) -> u32 {
        self.0
    }

    /// Reconstruct from a saved u32 (persistence only).
    pub fn fromRaw(id: u32) -> Self {
        Self(id)
    }
}

/// Snapshot of a pane's position and focus state after layout.
#[derive(Clone)]
pub struct PaneInfo {
    pub id: PaneId,
    /// Outer rect (including borders if present).
    pub rect: Rect,
    /// Inner rect (content area, excluding borders). Used for selection.
    pub innerRect: Rect,
    /// Visible scrollbar lane, when scrollback is present. `inner_rect` may still
    /// exclude a stable hidden gutter when this is `None`.
    pub scrollbarRect: Option<Rect>,
    /// Borders drawn around this pane after UI chrome is applied.
    pub borders: Borders,
    pub isFocused: bool,
}

/// Info about a split boundary, used for mouse drag resize.
#[derive(Clone)]
pub struct SplitBorder {
    /// Position of the divider line (x for horizontal split, y for vertical).
    pub pos: u16,
    /// Direction of the split that created this border.
    pub direction: Direction,
    /// Ratio assigned to the first child of this split.
    pub ratio: f32,
    /// Total area of the split node.
    pub area: Rect,
    /// Path from root to this split node (false=first, true=second).
    pub path: Vec<bool>,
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
        direction: Direction,
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}

/// BSP tiling layout. Tracks a tree of splits and a focused pane.
#[derive(Debug, Clone)]
pub struct TileLayout {
    root: Node,
    focus: PaneId,
    /// Pane focused before `focus`, used by `close_focused`. Only a real focus
    /// move writes it; tree edits go through the target-taking primitives
    /// (`split_pane`, `close_pane`, unfocused `insert_pane_near`) so internal
    /// focus excursions never corrupt it.
    prevFocus: Option<PaneId>,
    /// The id the next new pane takes; above every id in the tree.
    next: u32,
}

impl TileLayout {
    /// Create a new layout with a single pane.
    /// Returns (layout, root_pane_id) so the caller can create the pane.
    pub fn new() -> (Self, PaneId) {
        let rootId = PaneId(1);
        (
            Self {
                root: Node::Pane(rootId),
                focus: rootId,
                prevFocus: None,
                next: 2,
            },
            rootId,
        )
    }

    /// A pane id no pane of this layout holds.
    fn allocate(&mut self) -> PaneId {
        let id = PaneId(self.next);
        self.next += 1;
        id
    }

    /// Move focus, recording the pane being left. No-op when focus is unchanged.
    fn setFocus(&mut self, id: PaneId) {
        if id != self.focus {
            self.prevFocus = Some(self.focus);
            self.focus = id;
        }
    }

    pub fn focused(&self) -> PaneId {
        self.focus
    }

    pub fn paneCount(&self) -> usize {
        countPanes(&self.root)
    }

    /// Compute rects for all panes given the available area.
    pub fn panes(&self, area: Rect) -> Vec<PaneInfo> {
        let mut result = Vec::new();
        collectPanes(&self.root, area, self.focus, &mut result);
        result
    }

    /// Compute pane rects as they will be after splitting `target`, without
    /// changing the layout. Returns the rects and the new pane's index; the
    /// new pane's entry carries `target`'s id.
    pub fn panesAfterSplit(
        &self,
        area: Rect,
        target: PaneId,
        direction: Direction,
        ratio: f32,
    ) -> Option<(Vec<PaneInfo>, usize)> {
        let mut panes = self.panes(area);
        let index = panes.iter().position(|info| info.id == target)?;
        let (first, second) = splitRect(panes[index].rect, direction, validSplitRatio(ratio));
        panes[index].rect = first;
        panes[index].innerRect = first;
        let mut newPane = panes[index].clone();
        newPane.rect = second;
        newPane.innerRect = second;
        newPane.isFocused = false;
        panes.insert(index + 1, newPane);
        Some((panes, index + 1))
    }

    /// Collect all split boundaries for mouse drag resize.
    pub fn splits(&self, area: Rect) -> Vec<SplitBorder> {
        let mut result = Vec::new();
        collectSplits(&self.root, area, &mut Vec::new(), &mut result);
        result
    }

    /// Split the focused pane. Returns the new pane's id. Production splits
    /// flow through `Tab` so a failed runtime spawn can roll back; this remains
    /// as the user-split shape for tests.
    #[cfg(test)]
    pub fn splitFocused(&mut self, direction: Direction) -> PaneId {
        self.splitFocusedWithRatio(direction, 0.5)
    }

    /// Split the focused pane with a custom first-child ratio.
    #[cfg(test)]
    pub fn splitFocusedWithRatio(&mut self, direction: Direction, ratio: f32) -> PaneId {
        let newId = self
            .splitPane(self.focus, direction, ratio)
            .expect("focused pane is in the layout");
        self.setFocus(newId);
        newId
    }

    /// Split `target` without moving focus. Returns the new pane's id, or None
    /// when `target` is not in the layout.
    pub fn splitPane(
        &mut self,
        target: PaneId,
        direction: Direction,
        ratio: f32,
    ) -> Option<PaneId> {
        let newId = self.allocate();
        let node = findPaneMut(&mut self.root, target)?;
        *node = splitNode(target, direction, newId, validSplitRatio(ratio));
        Some(newId)
    }

    /// Insert an existing pane id next to a target pane without allocating a new
    /// pane or spawning a terminal runtime. When `focus` is false, focus and its
    /// history are left untouched.
    pub fn insertPaneNear(
        &mut self,
        target: PaneId,
        moved: PaneId,
        direction: Direction,
        ratio: f32,
        focus: bool,
    ) -> bool {
        if target == moved {
            return false;
        }
        let ids = self.paneIds();
        if ids.contains(&moved) {
            return false;
        }
        let Some(node) = findPaneMut(&mut self.root, target) else {
            return false;
        };
        *node = splitNode(target, direction, moved, validSplitRatio(ratio));
        if focus {
            self.setFocus(moved);
        }
        true
    }

    /// Close the focused pane, returning focus to the pane it came from when
    /// that pane is still open. Returns false if it's the last pane.
    pub fn closeFocused(&mut self) -> bool {
        if self.paneCount() <= 1 {
            return false;
        }
        let target = self.focus;
        let ids = self.paneIds();
        let pos = ids
            .iter()
            .position(|id| *id == target)
            .expect("focused pane is in the layout");
        let ordered = if pos + 1 < ids.len() {
            ids[pos + 1]
        } else {
            ids[pos - 1]
        };
        let newFocus = match self.prevFocus {
            Some(prev) if prev != target && ids.contains(&prev) => prev,
            _ => ordered,
        };
        let placeholder = PaneId::fromRaw(0);
        let old = std::mem::replace(&mut self.root, Node::Pane(placeholder));
        if let Some(newRoot) = removePane(old, target) {
            self.root = newRoot;
            self.focus = newFocus;
            self.prevFocus = None;
            true
        } else {
            false
        }
    }

    /// Close any pane. Focus and its history are left alone unless the closed
    /// pane is the focused one.
    pub fn closePane(&mut self, id: PaneId) -> bool {
        if self.focus == id {
            return self.closeFocused();
        }
        if self.paneCount() <= 1 || !self.paneIds().contains(&id) {
            return false;
        }
        let placeholder = PaneId::fromRaw(0);
        let old = std::mem::replace(&mut self.root, Node::Pane(placeholder));
        let Some(newRoot) = removePane(old, id) else {
            return false;
        };
        self.root = newRoot;
        if self.prevFocus == Some(id) {
            self.prevFocus = None;
        }
        true
    }

    pub fn focusPane(&mut self, id: PaneId) {
        if self.paneIds().contains(&id) {
            self.setFocus(id);
        }
    }

    /// Swap two pane ids in the layout tree while preserving split shape and
    /// ratios. Returns true only when both panes exist and are different.
    pub fn swapPanes(&mut self, first: PaneId, second: PaneId) -> bool {
        if first == second {
            return false;
        }
        let ids = self.paneIds();
        if !ids.contains(&first) || !ids.contains(&second) {
            return false;
        }
        swapPaneIds(&mut self.root, first, second);
        true
    }

    /// Set the ratio of a split node at the given path.
    pub fn setRatioAt(&mut self, path: &[bool], ratio: f32) -> bool {
        setRatioAt(&mut self.root, path, ratio.clamp(0.1, 0.9))
    }

    /// Adjust the nearest split in the given direction for the focused pane.
    /// `delta` is positive to grow, negative to shrink.
    pub fn resizeFocused(&mut self, nav: NavDirection, delta: f32, area: Rect) {
        let panes = self.panes(area);
        let Some(focused) = panes.iter().find(|p| p.isFocused) else {
            return;
        };
        let focusedRect = focused.rect;
        let splits = self.splits(area);

        let targetDir = match nav {
            NavDirection::Left | NavDirection::Right => Direction::Horizontal,
            NavDirection::Up | NavDirection::Down => Direction::Vertical,
        };
        let grows = matches!(nav, NavDirection::Right | NavDirection::Down);

        let best = nearestResizeSplit(&splits, targetDir, focusedRect, nav).or_else(|| {
            nearestResizeSplit(&splits, targetDir, focusedRect, oppositeDirection(nav))
        });

        if let Some(split) = best {
            let path = split.path.clone();
            let currentRatio =
                getRatioAt(&self.root, &path).expect("a split border names a split of the tree");
            let adj = if grows { delta } else { -delta };
            self.setRatioAt(&path, currentRatio + adj);
        }
    }

    pub fn resizePane(
        &mut self,
        paneId: PaneId,
        nav: NavDirection,
        delta: f32,
        area: Rect,
    ) -> bool {
        if !self.paneIds().contains(&paneId) {
            return false;
        }
        let before = splitRatios(&self.root);
        let previousFocus = self.focus;
        self.focus = paneId;
        self.resizeFocused(nav, delta, area);
        self.focus = previousFocus;
        splitRatios(&self.root) != before
    }

    pub fn paneIds(&self) -> Vec<PaneId> {
        let mut ids = Vec::new();
        collectIds(&self.root, &mut ids);
        ids
    }

    /// Access the tree root for serialization.
    pub fn root(&self) -> &Node {
        &self.root
    }

    /// Reconstruct a layout from a saved tree.
    pub fn fromSaved(root: Node, focus: PaneId) -> Self {
        let mut ids = Vec::new();
        collectIds(&root, &mut ids);
        let next = ids
            .iter()
            .map(|id| id.0)
            .max()
            .map_or(1, |highest| highest + 1);
        Self {
            root,
            focus,
            prevFocus: None,
            next,
        }
    }
}

// --- Directional pane navigation ---

/// Find the nearest pane in the given direction from `focused`.
pub fn findInDirection(
    focused: &PaneInfo,
    direction: NavDirection,
    panes: &[PaneInfo],
) -> Option<PaneId> {
    let fr = focused.rect;

    panes
        .iter()
        .enumerate()
        .filter(|(_, p)| p.id != focused.id)
        .filter(|(_, p)| {
            let r = p.rect;
            match direction {
                NavDirection::Left => {
                    r.x + r.width <= fr.x && rangesOverlap(r.y, r.height, fr.y, fr.height)
                }
                NavDirection::Right => {
                    r.x >= fr.x + fr.width && rangesOverlap(r.y, r.height, fr.y, fr.height)
                }
                NavDirection::Up => {
                    r.y + r.height <= fr.y && rangesOverlap(r.x, r.width, fr.x, fr.width)
                }
                NavDirection::Down => {
                    r.y >= fr.y + fr.height && rangesOverlap(r.x, r.width, fr.x, fr.width)
                }
            }
        })
        .min_by_key(|(index, p)| {
            let r = p.rect;
            let edgeDistance = match direction {
                NavDirection::Left => fr.x.saturating_sub(r.x + r.width),
                NavDirection::Right => r.x.saturating_sub(fr.x + fr.width),
                NavDirection::Up => fr.y.saturating_sub(r.y + r.height),
                NavDirection::Down => r.y.saturating_sub(fr.y + fr.height),
            };
            let overlap = match direction {
                NavDirection::Left | NavDirection::Right => {
                    rangeOverlapAmount(r.y, r.height, fr.y, fr.height)
                }
                NavDirection::Up | NavDirection::Down => {
                    rangeOverlapAmount(r.x, r.width, fr.x, fr.width)
                }
            };
            let centerDistance = match direction {
                NavDirection::Left | NavDirection::Right => {
                    rangeCenterDistance(r.y, r.height, fr.y, fr.height)
                }
                NavDirection::Up | NavDirection::Down => {
                    rangeCenterDistance(r.x, r.width, fr.x, fr.width)
                }
            };
            (edgeDistance, Reverse(overlap), centerDistance, *index)
        })
        .map(|(_, p)| p.id)
}

fn rangesOverlap(aStart: u16, aLen: u16, bStart: u16, bLen: u16) -> bool {
    aStart < bStart + bLen && aStart + aLen > bStart
}

fn splitOnRequestedEdge(split: &SplitBorder, focused: Rect, nav: NavDirection) -> bool {
    splitEdgeDistance(split, focused, nav) <= 1
}

fn splitAreaOverlapsFocusedPane(split: &SplitBorder, focused: Rect, nav: NavDirection) -> bool {
    match nav {
        NavDirection::Left | NavDirection::Right => {
            rangesOverlap(split.area.y, split.area.height, focused.y, focused.height)
        }
        NavDirection::Up | NavDirection::Down => {
            rangesOverlap(split.area.x, split.area.width, focused.x, focused.width)
        }
    }
}

fn nearestResizeSplit(
    splits: &[SplitBorder],
    targetDir: Direction,
    focused: Rect,
    nav: NavDirection,
) -> Option<&SplitBorder> {
    splits
        .iter()
        .filter(|s| s.direction == targetDir)
        .filter(|s| splitAreaOverlapsFocusedPane(s, focused, nav))
        .filter(|s| splitOnRequestedEdge(s, focused, nav))
        .min_by_key(|s| splitEdgeDistance(s, focused, nav))
}

fn oppositeDirection(nav: NavDirection) -> NavDirection {
    match nav {
        NavDirection::Left => NavDirection::Right,
        NavDirection::Right => NavDirection::Left,
        NavDirection::Up => NavDirection::Down,
        NavDirection::Down => NavDirection::Up,
    }
}

fn splitEdgeDistance(split: &SplitBorder, focused: Rect, nav: NavDirection) -> u32 {
    match nav {
        NavDirection::Left => (split.pos as i32 - focused.x as i32).unsigned_abs(),
        NavDirection::Right => {
            (split.pos as i32 - (focused.x + focused.width) as i32).unsigned_abs()
        }
        NavDirection::Up => (split.pos as i32 - focused.y as i32).unsigned_abs(),
        NavDirection::Down => {
            (split.pos as i32 - (focused.y + focused.height) as i32).unsigned_abs()
        }
    }
}

fn rangeOverlapAmount(aStart: u16, aLen: u16, bStart: u16, bLen: u16) -> u16 {
    let aEnd = aStart.saturating_add(aLen);
    let bEnd = bStart.saturating_add(bLen);
    aEnd.min(bEnd).saturating_sub(aStart.max(bStart))
}

fn rangeCenterDistance(aStart: u16, aLen: u16, bStart: u16, bLen: u16) -> u16 {
    let aCenter = aStart.saturating_mul(2).saturating_add(aLen);
    let bCenter = bStart.saturating_mul(2).saturating_add(bLen);
    aCenter.abs_diff(bCenter)
}

// --- Tree operations ---

fn countPanes(node: &Node) -> usize {
    match node {
        Node::Pane(_) => 1,
        Node::Split { first, second, .. } => countPanes(first) + countPanes(second),
    }
}

fn collectPanes(node: &Node, area: Rect, focus: PaneId, result: &mut Vec<PaneInfo>) {
    match node {
        Node::Pane(id) => {
            result.push(PaneInfo {
                id: *id,
                rect: area,
                // inner_rect is set during render when we know if borders are shown
                innerRect: area,
                scrollbarRect: None,
                borders: Borders::NONE,
                isFocused: *id == focus,
            });
        }
        Node::Split {
            direction,
            ratio,
            first,
            second,
        } => {
            let (a, b) = splitRect(area, *direction, *ratio);
            collectPanes(first, a, focus, result);
            collectPanes(second, b, focus, result);
        }
    }
}

fn collectSplits(node: &Node, area: Rect, path: &mut Vec<bool>, result: &mut Vec<SplitBorder>) {
    if let Node::Split {
        direction,
        ratio,
        first,
        second,
    } = node
    {
        let (a, b) = splitRect(area, *direction, *ratio);
        let pos = match direction {
            Direction::Horizontal => a.x + a.width,
            Direction::Vertical => a.y + a.height,
        };
        result.push(SplitBorder {
            pos,
            direction: *direction,
            ratio: *ratio,
            area,
            path: path.clone(),
        });
        path.push(false);
        collectSplits(first, a, path, result);
        path.pop();
        path.push(true);
        collectSplits(second, b, path, result);
        path.pop();
    }
}

fn collectIds(node: &Node, ids: &mut Vec<PaneId>) {
    match node {
        Node::Pane(id) => ids.push(*id),
        Node::Split { first, second, .. } => {
            collectIds(first, ids);
            collectIds(second, ids);
        }
    }
}

fn splitRatios(node: &Node) -> Vec<(Vec<bool>, f32)> {
    fn collect(node: &Node, path: &mut Vec<bool>, out: &mut Vec<(Vec<bool>, f32)>) {
        match node {
            Node::Pane(_) => {}
            Node::Split {
                ratio,
                first,
                second,
                ..
            } => {
                out.push((path.clone(), *ratio));
                path.push(false);
                collect(first, path, out);
                path.pop();
                path.push(true);
                collect(second, path, out);
                path.pop();
            }
        }
    }

    let mut out = Vec::new();
    collect(node, &mut Vec::new(), &mut out);
    out
}

fn swapPaneIds(node: &mut Node, first: PaneId, second: PaneId) {
    match node {
        Node::Pane(id) if *id == first => *id = second,
        Node::Pane(id) if *id == second => *id = first,
        Node::Pane(_) => {}
        Node::Split {
            first: firstChild,
            second: secondChild,
            ..
        } => {
            swapPaneIds(firstChild, first, second);
            swapPaneIds(secondChild, first, second);
        }
    }
}

fn findPaneMut(node: &mut Node, target: PaneId) -> Option<&mut Node> {
    match node {
        Node::Pane(id) if *id == target => Some(node),
        Node::Pane(_) => None,
        Node::Split { first, second, .. } => {
            findPaneMut(first, target).or_else(|| findPaneMut(second, target))
        }
    }
}

fn splitNode(target: PaneId, direction: Direction, newId: PaneId, splitRatio: f32) -> Node {
    Node::Split {
        direction,
        ratio: splitRatio,
        first: Box::new(Node::Pane(target)),
        second: Box::new(Node::Pane(newId)),
    }
}

pub(crate) fn validSplitRatio(ratio: f32) -> f32 {
    if ratio.is_finite() {
        ratio.clamp(0.1, 0.9)
    } else {
        0.5
    }
}

fn removePane(node: Node, target: PaneId) -> Option<Node> {
    match node {
        Node::Pane(id) if id == target => None,
        Node::Pane(_) => Some(node),
        Node::Split {
            direction,
            ratio,
            first,
            second,
        } => match (removePane(*first, target), removePane(*second, target)) {
            (None, Some(s)) => Some(s),
            (Some(f), None) => Some(f),
            (Some(f), Some(s)) => Some(Node::Split {
                direction,
                ratio,
                first: Box::new(f),
                second: Box::new(s),
            }),
            (None, None) => None,
        },
    }
}

fn setRatioAt(node: &mut Node, path: &[bool], newRatio: f32) -> bool {
    if let Node::Split {
        ratio,
        first,
        second,
        ..
    } = node
    {
        if path.is_empty() {
            *ratio = newRatio;
            true
        } else if path[0] {
            setRatioAt(second, &path[1..], newRatio)
        } else {
            setRatioAt(first, &path[1..], newRatio)
        }
    } else {
        false
    }
}

fn getRatioAt(node: &Node, path: &[bool]) -> Option<f32> {
    if let Node::Split {
        ratio,
        first,
        second,
        ..
    } = node
    {
        if path.is_empty() {
            Some(*ratio)
        } else if path[0] {
            getRatioAt(second, &path[1..])
        } else {
            getRatioAt(first, &path[1..])
        }
    } else {
        None
    }
}

fn splitRect(area: Rect, direction: Direction, ratio: f32) -> (Rect, Rect) {
    match direction {
        Direction::Horizontal => {
            let firstW = ((area.width as f32) * ratio).round() as u16;
            let secondW = area.width.saturating_sub(firstW);
            (
                Rect::new(area.x, area.y, firstW, area.height),
                Rect::new(area.x + firstW, area.y, secondW, area.height),
            )
        }
        Direction::Vertical => {
            let firstH = ((area.height as f32) * ratio).round() as u16;
            let secondH = area.height.saturating_sub(firstH);
            (
                Rect::new(area.x, area.y, area.width, firstH),
                Rect::new(area.x, area.y + firstH, area.width, secondH),
            )
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;

    #[test]
    fn splitPathsPreservePreorderGeometryAndResizeTargets() {
        let ids = [1, 2, 3, 4].map(PaneId::fromRaw);
        let mut layout = TileLayout::fromSaved(
            Node::Split {
                direction: Direction::Horizontal,
                ratio: 0.5,
                first: Box::new(splitNode(ids[0], Direction::Vertical, ids[1], 0.5)),
                second: Box::new(splitNode(ids[2], Direction::Vertical, ids[3], 0.25)),
            },
            ids[0],
        );
        let area = Rect::new(3, 7, 120, 80);
        let splits = layout.splits(area);
        assert_eq!(splits.len(), 3);
        for (split, (path, direction, pos, rect)) in splits.iter().zip([
            (vec![], Direction::Horizontal, 63, area),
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
                (split.path.clone(), split.direction, split.pos, split.area),
                (path, direction, pos, rect)
            );
        }
        assert!(layout.setRatioAt(&splits[2].path, 0.5));
        let resized = layout.splits(area);
        assert_eq!(resized[1].pos, splits[1].pos);
        assert_eq!(resized[2].pos, 47);
    }

    #[test]
    fn rejectedSplitsAndInsertionsPreserveLayoutAndFocusHistory() {
        let (mut layout, root) = TileLayout::new();
        let second = layout.splitFocused(Direction::Horizontal);
        let absent = PaneId::fromRaw(900);
        let before = paneRects(&layout);
        let splits = splitSnapshot(&layout);
        assert!(layout.splitPane(absent, Direction::Vertical, 0.5).is_none());
        for (target, moved) in [(absent, PaneId::fromRaw(901)), (root, second), (root, root)] {
            assert!(!layout.insertPaneNear(target, moved, Direction::Vertical, 0.3, true));
        }
        assert_eq!(paneRects(&layout), before);
        assert_eq!(splitSnapshot(&layout), splits);
        assert_eq!(layout.focused(), second);
        assert_eq!(layout.prevFocus, Some(root));
        assert!(layout.closeFocused());
        assert_eq!(layout.focused(), root);
    }

    #[test]
    fn splittingADeepLeafPreservesOtherBranchesAndFocus() {
        let (mut layout, root) = TileLayout::new();
        let right = layout.splitPane(root, Direction::Horizontal, 0.6).unwrap();
        let bottomLeft = layout.splitPane(root, Direction::Vertical, 0.4).unwrap();
        let rightRect = paneRect(&layout, right);
        let focus = layout.focused();
        let new = layout
            .splitPane(bottomLeft, Direction::Horizontal, f32::NAN)
            .unwrap();
        assert_eq!(layout.paneIds(), [root, bottomLeft, new, right]);
        assert_eq!(paneRect(&layout, right), rightRect);
        assert_eq!(layout.focused(), focus);
        assert_eq!(
            splitSnapshot(&layout),
            [
                (Direction::Horizontal, 0.6),
                (Direction::Vertical, 0.4),
                (Direction::Horizontal, 0.5)
            ]
        );
    }

    #[test]
    fn panesAfterSplitPredictsTheRealSplitGeometry() {
        let area = Rect::new(3, 1, 121, 37);
        let (mut layout, root) = TileLayout::new();
        let right = layout.splitPane(root, Direction::Horizontal, 0.6).unwrap();
        let bottomLeft = layout.splitPane(root, Direction::Vertical, 0.4).unwrap();
        for (target, direction, ratio) in [
            (bottomLeft, Direction::Horizontal, 0.5),
            (right, Direction::Vertical, 0.3),
            (root, Direction::Horizontal, f32::NAN),
        ] {
            let (predicted, newIndex) = layout
                .panesAfterSplit(area, target, direction, ratio)
                .unwrap();
            let newId = layout.splitPane(target, direction, ratio).unwrap();
            let actual: Vec<_> = layout
                .panes(area)
                .into_iter()
                .map(|info| info.rect)
                .collect();
            assert_eq!(
                predicted.iter().map(|info| info.rect).collect::<Vec<_>>(),
                actual
            );
            assert_eq!(layout.paneIds()[newIndex], newId);
        }
        assert!(
            layout
                .panesAfterSplit(area, PaneId::fromRaw(902), Direction::Vertical, 0.5)
                .is_none()
        );
    }

    fn pane(id: u32) -> PaneId {
        PaneId::fromRaw(id)
    }

    fn sampleLayout() -> TileLayout {
        TileLayout::fromSaved(
            Node::Split {
                direction: Direction::Horizontal,
                ratio: 0.3,
                first: Box::new(Node::Pane(pane(1))),
                second: Box::new(Node::Split {
                    direction: Direction::Vertical,
                    ratio: 0.6,
                    first: Box::new(Node::Pane(pane(2))),
                    second: Box::new(Node::Split {
                        direction: Direction::Horizontal,
                        ratio: 0.4,
                        first: Box::new(Node::Pane(pane(3))),
                        second: Box::new(Node::Pane(pane(4))),
                    }),
                }),
            },
            pane(2),
        )
    }

    fn paneRects(layout: &TileLayout) -> Vec<(PaneId, Rect)> {
        layout
            .panes(Rect::new(0, 0, 100, 40))
            .into_iter()
            .map(|info| (info.id, info.rect))
            .collect()
    }

    fn paneRect(layout: &TileLayout, paneId: PaneId) -> Rect {
        paneRects(layout)
            .into_iter()
            .find_map(|(id, rect)| (id == paneId).then_some(rect))
            .expect("pane should exist")
    }

    fn splitSnapshot(layout: &TileLayout) -> Vec<(Direction, f32)> {
        fn collect(node: &Node, out: &mut Vec<(Direction, f32)>) {
            match node {
                Node::Pane(_) => {}
                Node::Split {
                    direction,
                    ratio,
                    first,
                    second,
                } => {
                    out.push((*direction, *ratio));
                    collect(first, out);
                    collect(second, out);
                }
            }
        }

        let mut out = Vec::new();
        collect(layout.root(), &mut out);
        out
    }

    #[test]
    fn swapPanesExchangesLeafIdsWithoutChangingCells() {
        let mut layout = sampleLayout();
        let beforeRects = paneRects(&layout);
        let beforeSplits = splitSnapshot(&layout);

        assert!(layout.swapPanes(pane(2), pane(4)));

        assert_eq!(layout.paneCount(), 4);
        assert_eq!(splitSnapshot(&layout), beforeSplits);
        assert_eq!(layout.focused(), pane(2));

        let afterRects = paneRects(&layout);
        assert_eq!(afterRects[0], beforeRects[0]);
        assert_eq!(afterRects[1], (pane(4), beforeRects[1].1));
        assert_eq!(afterRects[2], beforeRects[2]);
        assert_eq!(afterRects[3], (pane(2), beforeRects[3].1));
    }

    #[test]
    fn swapPanesIsNoopForSameOrMissingPane() {
        let mut layout = sampleLayout();
        let beforeRects = paneRects(&layout);
        let beforeSplits = splitSnapshot(&layout);
        let beforeFocus = layout.focused();

        assert!(!layout.swapPanes(pane(2), pane(2)));
        assert!(!layout.swapPanes(pane(2), pane(99)));
        assert!(!layout.swapPanes(pane(99), pane(2)));

        assert_eq!(paneRects(&layout), beforeRects);
        assert_eq!(splitSnapshot(&layout), beforeSplits);
        assert_eq!(layout.focused(), beforeFocus);
    }

    #[test]
    fn insertExistingPaneNearTargetPreservesExistingIdsAndFocusesMovedPane() {
        let (mut layout, root) = TileLayout::new();
        let moved = pane(99);

        assert!(layout.insertPaneNear(root, moved, Direction::Horizontal, 0.25, true));

        assert_eq!(layout.paneCount(), 2);
        assert_eq!(layout.paneIds(), vec![root, moved]);
        assert_eq!(layout.focused(), moved);
        let splits = splitSnapshot(&layout);
        assert_eq!(splits, vec![(Direction::Horizontal, 0.25)]);
        assert_eq!(paneRect(&layout, root), Rect::new(0, 0, 25, 40));
        assert_eq!(paneRect(&layout, moved), Rect::new(25, 0, 75, 40));
    }

    #[test]
    fn splitFocusedWithRatioSetsNewSplitRatio() {
        let (mut layout, root) = TileLayout::new();
        layout.focusPane(root);

        layout.splitFocusedWithRatio(Direction::Horizontal, 0.333);

        let splits = splitSnapshot(&layout);
        assert_eq!(splits.len(), 1);
        assert_eq!(splits[0].0, Direction::Horizontal);
        assert!((splits[0].1 - 0.333).abs() < f32::EPSILON);
    }

    #[test]
    fn resizePanePreservesFocusAndReportsChange() {
        let mut layout = sampleLayout();
        let originalFocus = layout.focused();

        assert!(layout.resizePane(pane(1), NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40),));

        assert_eq!(layout.focused(), originalFocus);
        let split = splitSnapshot(&layout)[0];
        assert_eq!(split.0, Direction::Horizontal);
        assert!((split.1 - 0.35).abs() < f32::EPSILON);
    }

    #[test]
    fn resizeSecondChildTowardSplitDecreasesRatio() {
        let (mut layout, root) = TileLayout::new();
        let right = layout.splitFocused(Direction::Horizontal);
        layout.focusPane(root);

        assert!(layout.resizePane(right, NavDirection::Left, 0.05, Rect::new(0, 0, 100, 40),));

        let split = splitSnapshot(&layout)[0];
        assert_eq!(split.0, Direction::Horizontal);
        assert!((split.1 - 0.45).abs() < f32::EPSILON);
        assert_eq!(layout.focused(), root);
    }

    #[test]
    fn resizeOuterEdgesShrinkFocusedPane() {
        let (mut horizontal, left) = TileLayout::new();
        horizontal.splitFocused(Direction::Horizontal);

        assert!(horizontal.resizePane(left, NavDirection::Left, 0.05, Rect::new(0, 0, 100, 40),));
        let split = splitSnapshot(&horizontal)[0];
        assert_eq!(split.0, Direction::Horizontal);
        assert!((split.1 - 0.45).abs() < f32::EPSILON);

        let (mut horizontal, _left) = TileLayout::new();
        let right = horizontal.splitFocused(Direction::Horizontal);

        assert!(horizontal.resizePane(right, NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40),));
        let split = splitSnapshot(&horizontal)[0];
        assert_eq!(split.0, Direction::Horizontal);
        assert!((split.1 - 0.55).abs() < f32::EPSILON);

        let (mut vertical, top) = TileLayout::new();
        vertical.splitFocused(Direction::Vertical);

        assert!(vertical.resizePane(top, NavDirection::Up, 0.05, Rect::new(0, 0, 100, 40),));
        let split = splitSnapshot(&vertical)[0];
        assert_eq!(split.0, Direction::Vertical);
        assert!((split.1 - 0.45).abs() < f32::EPSILON);

        let (mut vertical, _top) = TileLayout::new();
        let bottom = vertical.splitFocused(Direction::Vertical);

        assert!(vertical.resizePane(bottom, NavDirection::Down, 0.05, Rect::new(0, 0, 100, 40),));
        let split = splitSnapshot(&vertical)[0];
        assert_eq!(split.0, Direction::Vertical);
        assert!((split.1 - 0.55).abs() < f32::EPSILON);
    }

    #[test]
    fn resizeOuterEdgeFallsBackToHorizontalAncestorSplit() {
        let mut layout = TileLayout::fromSaved(
            Node::Split {
                direction: Direction::Horizontal,
                ratio: 0.6,
                first: Box::new(Node::Split {
                    direction: Direction::Vertical,
                    ratio: 0.5,
                    first: Box::new(Node::Pane(pane(1))),
                    second: Box::new(Node::Pane(pane(2))),
                }),
                second: Box::new(Node::Pane(pane(3))),
            },
            pane(1),
        );
        let before = paneRect(&layout, pane(1));

        assert!(layout.resizePane(pane(1), NavDirection::Left, 0.05, Rect::new(0, 0, 100, 40),));

        let after = paneRect(&layout, pane(1));
        assert_eq!(after.height, before.height);
        assert!(after.width < before.width);
        let splits = splitSnapshot(&layout);
        assert_eq!(splits[0].0, Direction::Horizontal);
        assert!((splits[0].1 - 0.55).abs() < f32::EPSILON);
        assert_eq!(splits[1], (Direction::Vertical, 0.5));
    }

    #[test]
    fn resizeOuterEdgeFallsBackToVerticalAncestorSplit() {
        let mut layout = TileLayout::fromSaved(
            Node::Split {
                direction: Direction::Vertical,
                ratio: 0.6,
                first: Box::new(Node::Split {
                    direction: Direction::Horizontal,
                    ratio: 0.5,
                    first: Box::new(Node::Pane(pane(1))),
                    second: Box::new(Node::Pane(pane(2))),
                }),
                second: Box::new(Node::Pane(pane(3))),
            },
            pane(1),
        );
        let before = paneRect(&layout, pane(1));

        assert!(layout.resizePane(pane(1), NavDirection::Up, 0.05, Rect::new(0, 0, 100, 40),));

        let after = paneRect(&layout, pane(1));
        assert_eq!(after.width, before.width);
        assert!(after.height < before.height);
        let splits = splitSnapshot(&layout);
        assert_eq!(splits[0].0, Direction::Vertical);
        assert!((splits[0].1 - 0.55).abs() < f32::EPSILON);
        assert_eq!(splits[1], (Direction::Horizontal, 0.5));
    }

    #[test]
    fn resizeUsesSplitInSameBranchWhenBordersShareCoordinate() {
        let mut layout = TileLayout::fromSaved(
            Node::Split {
                direction: Direction::Vertical,
                ratio: 0.5,
                first: Box::new(Node::Split {
                    direction: Direction::Horizontal,
                    ratio: 0.5,
                    first: Box::new(Node::Pane(pane(1))),
                    second: Box::new(Node::Pane(pane(2))),
                }),
                second: Box::new(Node::Split {
                    direction: Direction::Horizontal,
                    ratio: 0.5,
                    first: Box::new(Node::Pane(pane(3))),
                    second: Box::new(Node::Pane(pane(4))),
                }),
            },
            pane(3),
        );

        assert!(layout.resizePane(pane(3), NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40),));

        let splits = splitSnapshot(&layout);
        assert_eq!(splits[0], (Direction::Vertical, 0.5));
        assert_eq!(splits[1], (Direction::Horizontal, 0.5));
        assert_eq!(splits[2].0, Direction::Horizontal);
        assert!((splits[2].1 - 0.55).abs() < f32::EPSILON);
    }

    #[test]
    fn findInDirectionTiebreaksByLargerOverlapBeforeLayoutOrder() {
        let focused = PaneInfo {
            id: pane(1),
            rect: Rect::new(10, 10, 10, 10),
            innerRect: Rect::new(10, 10, 10, 10),
            scrollbarRect: None,
            borders: Borders::NONE,
            isFocused: true,
        };
        let smallOverlapFirst = PaneInfo {
            id: pane(2),
            rect: Rect::new(0, 10, 10, 2),
            innerRect: Rect::new(0, 10, 10, 2),
            scrollbarRect: None,
            borders: Borders::NONE,
            isFocused: false,
        };
        let largerOverlapSecond = PaneInfo {
            id: pane(3),
            rect: Rect::new(0, 10, 10, 8),
            innerRect: Rect::new(0, 10, 10, 8),
            scrollbarRect: None,
            borders: Borders::NONE,
            isFocused: false,
        };
        let panes = vec![focused.clone(), smallOverlapFirst, largerOverlapSecond];

        assert_eq!(
            findInDirection(&focused, NavDirection::Left, &panes),
            Some(pane(3))
        );
    }

    #[test]
    fn closeFocusedReturnsToThePaneFocusCameFrom() {
        let mut layout = sampleLayout();
        layout.focusPane(pane(4));

        assert!(layout.closeFocused());

        assert_eq!(layout.focused(), pane(2));
    }

    #[test]
    fn closeFocusedReturnsToThePaneThatOpenedASplit() {
        // Allocated ids only: sample_layout() uses from_raw and shares the id
        // space with the allocator.
        let (mut layout, first) = TileLayout::new();
        let second = layout.splitFocused(Direction::Horizontal);
        let third = layout.splitFocused(Direction::Vertical);
        assert_eq!(layout.paneIds().len(), 3);

        layout.focusPane(first);
        let opened = layout.splitFocused(Direction::Horizontal);
        assert_eq!(layout.focused(), opened);

        assert!(layout.closeFocused());

        assert_eq!(layout.focused(), first);
        assert!(layout.paneIds().contains(&second));
        assert!(layout.paneIds().contains(&third));
    }

    #[test]
    fn closingABackgroundPaneKeepsTheFocusedPaneHistory() {
        let mut layout = sampleLayout();
        layout.focusPane(pane(4));

        assert!(layout.closePane(pane(1)));
        assert_eq!(layout.focused(), pane(4));

        assert!(layout.closeFocused());
        assert_eq!(layout.focused(), pane(2));
    }

    #[test]
    fn closingTheRememberedPaneDropsTheFocusHistory() {
        let mut layout = sampleLayout();
        layout.focusPane(pane(4));

        assert!(layout.closePane(pane(2)));

        assert!(layout.closeFocused());
        assert_eq!(layout.focused(), pane(3));
    }

    #[test]
    fn closeFocusedUsesTreeOrderWithoutFocusHistory() {
        let mut layout = sampleLayout();

        assert!(layout.closeFocused());

        assert_eq!(layout.focused(), pane(3));
    }

    #[test]
    fn closeFocusedDoesNotReuseHistoryAfterItIsConsumed() {
        let mut layout = sampleLayout();
        layout.focusPane(pane(4));

        assert!(layout.closeFocused());
        assert_eq!(layout.focused(), pane(2));

        assert!(layout.closeFocused());
        assert_eq!(layout.focused(), pane(3));
    }

    #[test]
    fn resizeDoesNotDisturbTheCloseFocusTarget() {
        let mut layout = sampleLayout();
        layout.focusPane(pane(4));
        layout.resizePane(pane(1), NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40));

        assert!(layout.closeFocused());

        assert_eq!(layout.focused(), pane(2));
    }

    #[test]
    fn splitPaneLeavesFocusAndHistoryUntouched() {
        let mut layout = sampleLayout();
        layout.focusPane(pane(4));

        let newId = layout
            .splitPane(pane(1), Direction::Horizontal, 0.5)
            .expect("target exists");

        assert!(layout.paneIds().contains(&newId));
        assert_eq!(layout.focused(), pane(4));
        assert!(layout.closeFocused());
        assert_eq!(layout.focused(), pane(2));
    }

    #[test]
    fn splitPaneMissingTargetChangesNothing() {
        let mut layout = sampleLayout();
        let ids = layout.paneIds();

        assert_eq!(layout.splitPane(pane(99), Direction::Horizontal, 0.5), None);

        assert_eq!(layout.paneIds(), ids);
    }

    #[test]
    fn insertPaneNearUnfocusedKeepsFocusAndHistory() {
        let mut layout = sampleLayout();
        layout.focusPane(pane(4));

        assert!(layout.insertPaneNear(pane(1), pane(9), Direction::Horizontal, 0.5, false));

        assert_eq!(layout.focused(), pane(4));
        assert!(layout.closeFocused());
        assert_eq!(layout.focused(), pane(2));
    }

    #[test]
    fn failedSplitRollbackPreservesFocusHistory() {
        let mut layout = sampleLayout();
        layout.focusPane(pane(4));

        let newId = layout
            .splitPane(layout.focused(), Direction::Horizontal, 0.5)
            .expect("target exists");
        assert!(layout.closePane(newId));

        assert_eq!(layout.focused(), pane(4));
        assert!(layout.closeFocused());
        assert_eq!(layout.focused(), pane(2));
    }
}
