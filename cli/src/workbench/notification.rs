// The queue below is adapted from herdr `src/client/shell/notification_policy.rs` at commit
// ee5bfb5 (https://github.com/herdrdev/herdr), Copyright the herdr authors, licensed
// under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0).
// Modified for Armillary: one notice shows at a time and at most eight wait, each for
// herdr's duration of its kind; what notifies follows the Protocol rule in
// semantics/attention.md instead of herdr's semantic agent events. The register in
// docs/migration/Herdr代码复用.md lists the changes and their tests.
//! What the person is told about attention events, and how long.
use super::model::needsPerson;
use armillaryProtocol::{AttentionEvent, AttentionItem, AttentionKind, AttentionSubjectKind};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// What a client does with one attention event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub notify: bool,
    /// The seen cursor to move the viewed Session to.
    pub markSeen: Option<String>,
}
/// The Protocol notification rule. `viewing` is the Session the person views.
pub fn decide(event: &AttentionEvent, viewing: Option<&str>) -> Decision {
    let quiet = Decision {
        notify: false,
        markSeen: None,
    };
    let Some(item) = event
        .item
        .as_ref()
        .filter(|_| event.kind == "attention.upserted")
    else {
        return quiet;
    };
    if needsPerson(&item.kind) {
        return Decision {
            notify: true,
            markSeen: None,
        };
    }
    // A sub-agent's outcome rolls up into its parent execution.
    if item.subject.kind == AttentionSubjectKind::AgentExecution {
        return quiet;
    }
    let viewed = viewing.is_some_and(|session| item.subject.sessionId.as_deref() == Some(session));
    if !viewed {
        return Decision {
            notify: true,
            markSeen: None,
        };
    }
    Decision {
        notify: false,
        markSeen: match item.kind {
            AttentionKind::Completed | AttentionKind::Failed => item.sessionSequence.clone(),
            _ => None,
        },
    }
}

const MAX_QUEUED: usize = 8;
/// How long a notice of a kind stays: what needs the person longer than an outcome.
fn duration(item: &AttentionItem) -> Duration {
    Duration::from_secs(if needsPerson(&item.kind) { 8 } else { 5 })
}
/// The notice shown and those waiting their turn.
#[derive(Default)]
pub struct Notices {
    visible: Option<(AttentionItem, Instant)>,
    queued: VecDeque<AttentionItem>,
}
impl Notices {
    /// Shows `item` now, or queues it behind the shown one; the oldest waiting
    /// notice gives way when the queue is full.
    pub fn push(&mut self, item: AttentionItem, now: Instant) {
        if self.visible.is_none() {
            let deadline = now + duration(&item);
            self.visible = Some((item, deadline));
            return;
        }
        if self.queued.len() == MAX_QUEUED {
            self.queued.pop_front();
        }
        self.queued.push_back(item);
    }
    /// Drops a notice whose item went away, shown or waiting.
    pub fn retire(&mut self, itemId: &str, now: Instant) {
        self.queued.retain(|item| item.id != itemId);
        if self
            .visible
            .as_ref()
            .is_some_and(|(item, _)| item.id == itemId)
        {
            self.visible = None;
            self.promote(now);
        }
    }
    /// Ends the shown notice once its time is up and shows the next one.
    pub fn tick(&mut self, now: Instant) {
        if self
            .visible
            .as_ref()
            .is_some_and(|(_, deadline)| *deadline <= now)
        {
            self.visible = None;
            self.promote(now);
        }
    }
    fn promote(&mut self, now: Instant) {
        if let Some(item) = self.queued.pop_front() {
            let deadline = now + duration(&item);
            self.visible = Some((item, deadline));
        }
    }
    pub fn visible(&self) -> Option<&AttentionItem> {
        self.visible.as_ref().map(|(item, _)| item)
    }
    pub fn waiting(&self) -> usize {
        self.queued.len()
    }
}
