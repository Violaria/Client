// The queue below is adapted from herdr `src/client/shell/notification_policy.rs` at commit
// ee5bfb5 (https://github.com/herdrdev/herdr), Copyright the herdr authors, licensed
// under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0).
// Modified for Armillary: one notice shows at a time and at most eight wait, each for
// herdr's duration of its kind; what notifies follows the Protocol rule in
// semantics/attention.md instead of herdr's semantic agent events. The register in
// docs/migration/Herdr代码复用.md lists the changes and their tests.
//! What the person is told about attention events, and how long.
use super::Model::NeedsPerson;
use ArmillaryProtocol::{AttentionEvent, AttentionItem, AttentionKind, AttentionSubjectKind};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// What a client does with one attention event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub Notify: bool,
    /// The seen cursor to move the viewed Session to.
    pub MarkSeen: Option<String>,
}
/// The Protocol notification rule. `viewing` is the Session the person views.
pub fn Decide(Event: &AttentionEvent, Viewing: Option<&str>) -> Decision {
    let Quiet = Decision {
        Notify: false,
        MarkSeen: None,
    };
    let Some(Item) = Event
        .Item
        .as_ref()
        .filter(|_| Event.Kind == "Attention.Upserted")
    else {
        return Quiet;
    };
    if NeedsPerson(&Item.Kind) {
        return Decision {
            Notify: true,
            MarkSeen: None,
        };
    }
    // A sub-agent's outcome rolls up into its parent execution.
    if Item.Subject.Kind == AttentionSubjectKind::AgentExecution {
        return Quiet;
    }
    let Viewed = Viewing.is_some_and(|Session| Item.Subject.SessionId.as_deref() == Some(Session));
    if !Viewed {
        return Decision {
            Notify: true,
            MarkSeen: None,
        };
    }
    Decision {
        Notify: false,
        MarkSeen: match Item.Kind {
            AttentionKind::Completed | AttentionKind::Failed => Item.SessionSequence.clone(),
            _ => None,
        },
    }
}

const MaxQueued: usize = 8;
/// How long a notice of a kind stays: what needs the person longer than an outcome.
fn Duration(Item: &AttentionItem) -> Duration {
    Duration::from_secs(if NeedsPerson(&Item.Kind) { 8 } else { 5 })
}
/// The notice shown and those waiting their turn.
#[derive(Default)]
pub struct Notices {
    Visible: Option<(AttentionItem, Instant)>,
    Queued: VecDeque<AttentionItem>,
}
impl Notices {
    /// Shows `item` now, or queues it behind the shown one; the oldest waiting
    /// notice gives way when the queue is full.
    pub fn Push(&mut self, Item: AttentionItem, Now: Instant) {
        if self.Visible.is_none() {
            let Deadline = Now + Duration(&Item);
            self.Visible = Some((Item, Deadline));
            return;
        }
        if self.Queued.len() == MaxQueued {
            self.Queued.pop_front();
        }
        self.Queued.push_back(Item);
    }
    /// Drops a notice whose item went away, shown or waiting.
    pub fn Retire(&mut self, ItemId: &str, Now: Instant) {
        self.Queued.retain(|Item| Item.Id != ItemId);
        if self
            .Visible
            .as_ref()
            .is_some_and(|(Item, _)| Item.Id == ItemId)
        {
            self.Visible = None;
            self.Promote(Now);
        }
    }
    /// Ends the shown notice once its time is up and shows the next one.
    pub fn Tick(&mut self, Now: Instant) {
        if self
            .Visible
            .as_ref()
            .is_some_and(|(_, Deadline)| *Deadline <= Now)
        {
            self.Visible = None;
            self.Promote(Now);
        }
    }
    fn Promote(&mut self, Now: Instant) {
        if let Some(Item) = self.Queued.pop_front() {
            let Deadline = Now + Duration(&Item);
            self.Visible = Some((Item, Deadline));
        }
    }
    pub fn Visible(&self) -> Option<&AttentionItem> {
        self.Visible.as_ref().map(|(Item, _)| Item)
    }
    pub fn Waiting(&self) -> usize {
        self.Queued.len()
    }
}
