//! Worktrees of a workspace as lines of text: state, holder and what removal
//! would discard.
use crate::{Locale, Messages::Message as M, Transport::Result, Wire::Decode};
use ArmillaryProtocol::{WorktreeRemoval, WorktreeState, WorktreeView};
use serde_json::Value;

pub fn State(Locale: &Locale, State: &WorktreeState) -> String {
    Locale.T(match State {
        WorktreeState::Creating => M::WorktreeStateCreating,
        WorktreeState::Ready => M::WorktreeStateReady,
        WorktreeState::Removing => M::WorktreeStateRemoving,
        WorktreeState::Removed => M::WorktreeStateRemoved,
        WorktreeState::Failed => M::StateFailed,
    })
}
/// Who uses a live worktree.
pub fn Holder(Locale: &Locale, View: &WorktreeView) -> String {
    match &View.SessionId {
        Some(Session) => Locale.T(M::WorktreeHeldBy { Session }),
        None => Locale.T(M::WorktreeFree),
    }
}
/// What removing a ready worktree would discard.
pub fn Changes(Locale: &Locale, View: &WorktreeView) -> String {
    match &View.Changes {
        Some(Changes) => Locale.T(M::WorktreeChanges {
            Files: &Changes.Files.to_string(),
            Commits: &Changes.Commits.to_string(),
        }),
        None => Locale.T(M::WorktreeChangesUnknown),
    }
}
/// One worktree: ID, name, branch and state, then holder and changes while
/// it is ready, or the failure.
pub fn Line(Locale: &Locale, View: &WorktreeView) -> String {
    let mut Parts = vec![
        View.Id.clone(),
        View.Name.clone(),
        View.Branch.clone(),
        State(Locale, &View.State),
    ];
    if View.State == WorktreeState::Ready {
        Parts.push(Holder(Locale, View));
        Parts.push(Changes(Locale, View));
    }
    if let Some(Error) = &View.Error {
        Parts.push(Error.clone());
    }
    Parts.join("  ")
}
pub fn PrintRemoval(Locale: &Locale, Response: &Value) -> Result<()> {
    let Removal: WorktreeRemoval = Decode(Response)?;
    crate::Output::Line(Locale.T(M::WorktreeRemoved {
        Name: &Removal.Worktree.Name,
    }));
    if let Some(Discarded) = Removal
        .Discarded
        .filter(|Discarded| Discarded.Files > 0 || Discarded.Commits > 0)
    {
        crate::Output::Line(Locale.T(M::WorktreeDiscarded {
            Files: &Discarded.Files.to_string(),
            Commits: &Discarded.Commits.to_string(),
        }));
    }
    Ok(())
}
