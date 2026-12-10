//! Worktrees of a workspace as lines of text: state, holder and what removal
//! would discard.
use crate::{Locale, Messages::Message as M, Transport::Result, Wire::decode};
use ArmillaryProtocol::{WorktreeRemoval, WorktreeState, WorktreeView};
use serde_json::Value;

pub fn state(locale: &Locale, state: &WorktreeState) -> String {
    locale.t(match state {
        WorktreeState::Creating => M::WorktreeStateCreating,
        WorktreeState::Ready => M::WorktreeStateReady,
        WorktreeState::Removing => M::WorktreeStateRemoving,
        WorktreeState::Removed => M::WorktreeStateRemoved,
        WorktreeState::Failed => M::StateFailed,
    })
}
/// Who uses a live worktree.
pub fn holder(locale: &Locale, view: &WorktreeView) -> String {
    match &view.sessionId {
        Some(session) => locale.t(M::WorktreeHeldBy { session }),
        None => locale.t(M::WorktreeFree),
    }
}
/// What removing a ready worktree would discard.
pub fn changes(locale: &Locale, view: &WorktreeView) -> String {
    match &view.changes {
        Some(changes) => locale.t(M::WorktreeChanges {
            files: &changes.files.to_string(),
            commits: &changes.commits.to_string(),
        }),
        None => locale.t(M::WorktreeChangesUnknown),
    }
}
/// One worktree: ID, name, branch and state, then holder and changes while
/// it is ready, or the failure.
pub fn line(locale: &Locale, view: &WorktreeView) -> String {
    let mut parts = vec![
        view.id.clone(),
        view.name.clone(),
        view.branch.clone(),
        state(locale, &view.state),
    ];
    if view.state == WorktreeState::Ready {
        parts.push(holder(locale, view));
        parts.push(changes(locale, view));
    }
    if let Some(error) = &view.error {
        parts.push(error.clone());
    }
    parts.join("  ")
}
pub fn printRemoval(locale: &Locale, response: &Value) -> Result<()> {
    let removal: WorktreeRemoval = decode(response)?;
    crate::Output::line(locale.t(M::WorktreeRemoved {
        name: &removal.worktree.name,
    }));
    if let Some(discarded) = removal
        .discarded
        .filter(|discarded| discarded.files > 0 || discarded.commits > 0)
    {
        crate::Output::line(locale.t(M::WorktreeDiscarded {
            files: &discarded.files.to_string(),
            commits: &discarded.commits.to_string(),
        }));
    }
    Ok(())
}
