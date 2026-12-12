// The queue below is adapted from herdr `src/client/shell/notification_policy.rs` at commit
// ee5bfb5 (https://github.com/herdrdev/herdr), Copyright the herdr authors, licensed
// under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0).
// Modified for Armillary: one notice shows at a time and at most eight wait, each for
// herdr's duration of its kind; what notifies follows the Protocol rule in
// semantics/attention.md instead of herdr's semantic agent events. The register in
// docs/migration/Herdr代码复用.md lists the changes and their tests.
//! What the person is told about attention events, and how long.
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
/// Herdr's attention priority, from Protocol items: what needs the person,
/// then interruptions and failures, then completions.
pub fn Priority(Kind: &AttentionKind) -> u8 {
    match Kind {
        AttentionKind::Approval | AttentionKind::Decision | AttentionKind::Reconcile => 3,
        AttentionKind::Interrupted | AttentionKind::Failed => 2,
        AttentionKind::Completed => 1,
    }
}
/// Whether an item needs the person.
pub fn NeedsPerson(Kind: &AttentionKind) -> bool {
    Priority(Kind) == 3
}
/// Orders items as the sidebar lists them: what needs the person first, newest first within a kind.
fn Order<Item: std::borrow::Borrow<AttentionItem>>(Items: &mut [Item]) {
    Items.sort_by(|Left, Right| {
        let (Left, Right): (&AttentionItem, &AttentionItem) = (Left.borrow(), Right.borrow());
        Priority(&Right.Kind)
            .cmp(&Priority(&Left.Kind))
            .then_with(|| {
                let Sequence = |Item: &AttentionItem| Item.Sequence.parse::<u64>().ok();
                Sequence(Right).cmp(&Sequence(Left))
            })
    });
}
pub fn Activity(Items: &[AttentionItem]) -> Vec<&AttentionItem> {
    let Sequence = |Item: &AttentionItem| Item.Sequence.parse::<u64>().ok();
    let mut Shown: Vec<&AttentionItem> = Vec::new();
    for Item in Items {
        let Known = Item.Subject.SessionId.as_ref().and_then(|Session| {
            Shown
                .iter()
                .position(|Other| Other.Subject.SessionId.as_ref() == Some(Session))
        });
        match Known {
            None => Shown.push(Item),
            // Items that need the person come first in the list.
            Some(At) if NeedsPerson(&Shown[At].Kind) => {}
            Some(At) if Sequence(Item) > Sequence(Shown[At]) => Shown[At] = Item,
            Some(_) => {}
        }
    }
    Order(&mut Shown);
    Shown
}
use ArmillaryClientCore::Transport::{Failure, Result};
pub fn Page(
    Items: &mut Vec<AttentionItem>,
    Cursor: &mut Option<u64>,
    First: bool,
    Value: serde_json::Value,
) -> Result<Option<String>> {
    let List: ArmillaryProtocol::AttentionList = serde_json::from_value(Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
    if First {
        *Cursor = Some(
            List.Cursor
                .parse()
                .map_err(|_| Failure::New("Protocol.Invalid", "Invalid attention cursor"))?,
        );
        Items.clear();
    } else if Cursor.is_none() {
        return Err(Failure::New(
            "Protocol.Invalid",
            "Missing first attention page",
        ));
    }
    for Item in List.Items {
        Items.retain(|Known| Known.Id != Item.Id);
        Items.push(Item);
    }
    Order(Items);
    Ok(List.Next)
}
pub fn Apply(
    Items: &mut Vec<AttentionItem>,
    Notices: &mut Notices,
    Event: AttentionEvent,
    Viewing: Option<&str>,
    Now: Instant,
) -> Option<(String, String)> {
    match (&Event.Item, Event.Kind.as_str()) {
        (Some(Item), "Attention.Upserted") => {
            Items.retain(|Known| Known.Id != Item.Id);
            Items.push(Item.clone());
            Order(Items);
        }
        _ => {
            Items.retain(|Known| Known.Id != Event.ItemId);
            Notices.Retire(&Event.ItemId, Now);
        }
    }
    let Decision = Decide(&Event, Viewing);
    if Decision.Notify
        && let Some(Item) = Event.Item.clone()
    {
        Notices.Push(Item, Now);
    }
    if let (Some(Cursor), Some(Session)) = (
        Decision.MarkSeen,
        Event
            .Item
            .as_ref()
            .and_then(|Item| Item.Subject.SessionId.clone()),
    ) {
        Some((Session, Cursor))
    } else {
        None
    }
}
pub fn Seen(Items: &[AttentionItem], Session: &str) -> Option<u64> {
    Items
        .iter()
        .filter(|Item| Item.Subject.SessionId.as_deref() == Some(Session))
        .filter(|Item| matches!(Item.Kind, AttentionKind::Completed | AttentionKind::Failed))
        .filter_map(|Item| Item.SessionSequence.as_deref()?.parse::<u64>().ok())
        .max()
}
