//! What the interface reads of the Host beside its Sessions: the readings of
//! the Host overview and the status line, the Recipes' avatars, and the
//! approval the sidebar shows.
use super::*;
use crate::HostReadings::{self, Budget, Instance, Today};
use ArmillaryProtocol::{AttentionKind, HostHealth};

/// Ticks between readings of today's usage, the budgets, the Host's readings
/// and its model instances, while something shows them.
const TodayTicks: u64 = 600;
const BudgetTicks: u64 = 3000;
const HealthTicks: u64 = 300;
const InstanceTicks: u64 = 600;

/// The Host as the overview and the status line show it; each part is none
/// until it is read, and keeps the fault of a reading that failed.
#[derive(Default)]
pub(crate) struct Readings {
    pub Today: Option<Result<Today>>,
    pub Budgets: Option<Result<Vec<Budget>>>,
    pub Health: Option<Result<HostHealth>>,
    pub Instances: Option<Result<Vec<Instance>>>,
    /// The readings on their way.
    Busy: std::collections::BTreeSet<&'static str>,
}
impl App {
    /// Whether a pane of the selected tab shows the Host overview.
    pub(in crate::Terminal) fn HostShown(&self) -> bool {
        self.Workbench.ActiveTab().is_some_and(|Tab| {
            Tab.Views
                .values()
                .any(|View| *View == crate::Workbench::View::Host)
        })
    }
    /// Whether the focused pane shows the Host overview.
    pub(in crate::Terminal) fn OverviewFocused(&self) -> bool {
        self.Workbench.FocusedView() == Some(&crate::Workbench::View::Host)
    }
    /// Starts a reading that is due and not already on its way.
    fn Read<Found: serde::Serialize + Send + 'static>(
        &mut self,
        Name: &'static str,
        Request: Request,
        Due: bool,
        Reading: impl std::future::Future<Output = Result<Found>> + Send + 'static,
    ) {
        if !Due || !self.Readings.Busy.insert(Name) {
            return;
        }
        self.Jobs.spawn(async move {
            Reply {
                Request,
                Result: Reading.await.map(|Found| json!(Found)),
            }
        });
    }
    /// Each tick: the readings due of what the overview and the status line show.
    pub(super) fn ReadingsTick(&mut self) {
        let Host = self.HostShown();
        let Status = self.Preferences.StatusLine.is_none();
        let Tick = self.Tick;
        let Client = self.Client.clone();
        let Due = |Known: bool, Every: u64| !Known || Tick.is_multiple_of(Every);
        let TodayDue = (Host || Status) && Due(self.Readings.Today.is_some(), TodayTicks);
        let Now = crate::UsageStatistics::Now();
        let Reader = Client.clone();
        self.Read("Today", Request::Today, TodayDue, async move {
            HostReadings::GatherToday(&Reader, Now).await
        });
        let BudgetsDue = (Host || Status) && Due(self.Readings.Budgets.is_some(), BudgetTicks);
        let Reader = Client.clone();
        self.Read("Budgets", Request::Budgets, BudgetsDue, async move {
            HostReadings::Budgets(&Reader).await
        });
        let HealthDue = Host && Due(self.Readings.Health.is_some(), HealthTicks);
        let Reader = Client.clone();
        self.Read("Health", Request::Health, HealthDue, async move {
            HostReadings::Health(&Reader).await
        });
        let InstancesDue = Host && Due(self.Readings.Instances.is_some(), InstanceTicks);
        self.Read("Instances", Request::Instances, InstancesDue, async move {
            HostReadings::Instances(&Client).await
        });
    }
    /// A reading arrived: it replaces the one before, a fault included.
    pub(super) fn ReadingReply(&mut self, Request: Request, Result: Result<Value>) {
        fn Decoded<Found: serde::de::DeserializeOwned>(Result: Result<Value>) -> Result<Found> {
            Result.and_then(|Value| crate::Wire::Decode(&Value))
        }
        let Readings = &mut self.Readings;
        match Request {
            Request::Today => {
                Readings.Busy.remove("Today");
                Readings.Today = Some(Decoded(Result));
            }
            Request::Budgets => {
                Readings.Busy.remove("Budgets");
                Readings.Budgets = Some(Decoded(Result));
            }
            Request::Health => {
                Readings.Busy.remove("Health");
                Readings.Health = Some(Decoded(Result));
            }
            Request::Instances => {
                Readings.Busy.remove("Instances");
                Readings.Instances = Some(Decoded(Result));
            }
            _ => {}
        }
    }

    /// Reads the avatar of each Recipe whose digest changed.
    pub(super) fn ReadAvatars(&mut self) {
        let Wanted: Vec<(String, String)> = self
            .RecipeCards
            .iter()
            .filter_map(|Card| Some((Card.Selection.Id.clone(), Card.Avatar.clone()?)))
            .filter(|(Recipe, Digest)| {
                self.Avatars
                    .get(Recipe)
                    .is_none_or(|(Known, _)| Known != Digest)
            })
            .collect();
        self.Avatars.retain(|Recipe, _| {
            self.RecipeCards
                .iter()
                .any(|Card| &Card.Selection.Id == Recipe && Card.Avatar.is_some())
        });
        for (Recipe, Digest) in Wanted {
            self.Avatars.insert(Recipe.clone(), (Digest.clone(), None));
            let Client = self.Client.clone();
            self.Jobs.spawn(async move {
                let Read = match Client.RecipeAvatar(&Recipe).await {
                    Ok(Bytes) => super::super::Avatar::Decode(&Bytes),
                    Err(Error) => Err(Error),
                };
                match Read {
                    Ok(Picture) => Reply {
                        Request: Request::Avatar(Recipe, Digest, Some(Box::new(Picture))),
                        Result: Ok(Value::Null),
                    },
                    Err(Error) => Reply {
                        Request: Request::Avatar(Recipe, Digest, None),
                        Result: Err(Error),
                    },
                }
            });
        }
    }
    /// An avatar arrived; one that cannot be read leaves the Recipe's colour.
    pub(super) fn AvatarRead(
        &mut self,
        Recipe: String,
        Digest: String,
        Picture: Option<Box<super::super::Avatar::Picture>>,
        Result: Result<Value>,
    ) {
        if let Err(Error) = Result {
            self.Report(Error);
        }
        if let Some((Known, Kept)) = self.Avatars.get_mut(&Recipe)
            && *Known == Digest
        {
            *Kept = Picture.map(|Picture| std::rc::Rc::new(*Picture));
        }
    }
    /// The avatar of a Recipe, when it was read.
    pub(in crate::Terminal) fn AvatarOf(
        &self,
        Recipe: &str,
    ) -> Option<std::rc::Rc<super::super::Avatar::Picture>> {
        super::Workbench::ByRecipe(&self.Avatars, Recipe)?.1.clone()
    }

    /// The Session of the selected sidebar row and the approval it waits on.
    pub(in crate::Terminal) fn SelectedApproval(&self) -> Option<(String, String)> {
        let Selected = self.Sidebar?;
        let (Spaces, Sessions) = self.SidebarRows();
        let Row = Sessions.get(Selected.checked_sub(Spaces.len())?)?;
        let Item = self.Attention.iter().find(|Item| {
            Item.Kind == AttentionKind::Approval
                && Item.Subject.SessionId.as_deref() == Some(Row.Session.as_str())
        })?;
        Some((Row.Session.clone(), Item.Subject.ApprovalId.clone()?))
    }
    /// The approval the sidebar shows: the one of the selected row, once its
    /// Session was read.
    pub(in crate::Terminal) fn SidebarApproval(&self) -> Option<&Value> {
        let (Session, Approval) = self.SelectedApproval()?;
        match &self.Peeked {
            Some((Peeked, View)) if *Peeked == Session && View["Id"] == Approval.as_str() => {
                Some(View)
            }
            _ => None,
        }
    }
    /// Each tick: reads the Session of the selected row once for the approval it waits on.
    pub(super) fn PeekTick(&mut self) {
        let Some((Session, Approval)) = self.SelectedApproval() else {
            return;
        };
        if self.PeekAsked.as_deref() == Some(Approval.as_str()) {
            return;
        }
        self.PeekAsked = Some(Approval.clone());
        self.Spawn(
            Request::Peek(Session.clone(), Approval),
            Command::Session(SessionCommand::Snapshot(Session)),
        );
    }
    /// The Session read for the sidebar arrived: its approval, while pending, is shown.
    pub(super) fn PeekRead(&mut self, Session: &str, Approval: &str, Result: Result<Value>) {
        let Snapshot = match Result {
            Ok(Snapshot) => Snapshot,
            Err(Error) => {
                self.Report(Error);
                return;
            }
        };
        self.Peeked = Snapshot["Approvals"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|View| View["Id"] == Approval && View["Status"] == "Pending")
            .map(|View| (Session.to_owned(), View.clone()));
    }
    /// Approves or denies the approval the sidebar shows. Questions and plans
    /// need answers, so they open in their Session.
    pub(super) fn SidebarDecide(&mut self, Decision: &str) -> Result<bool> {
        let Some(Shown) = self.SidebarApproval().cloned() else {
            return Ok(false);
        };
        if NeedsAnswers(&Shown) {
            return Ok(false);
        }
        let Command =
            ArmillaryClientOrchestration::Sessions::DecideShown(None, &Shown, Decision, None)?;
        self.Spawn(Request::Operation, Command);
        self.Peeked = None;
        let Tool = crate::Wire::OptionalText(&Shown["Call"], "Name");
        self.Notice = format!(
            "{} · {Tool}",
            self.Locale.T(if Decision == "Deny" {
                M::SidebarDenied
            } else {
                M::SidebarApproved
            })
        );
        Ok(true)
    }
}
/// Whether an approval is a question or a plan, which needs answers.
pub(crate) fn NeedsAnswers(Approval: &Value) -> bool {
    matches!(
        Approval["Call"]["Name"].as_str(),
        Some("AskUserQuestion" | "ExitPlanMode")
    )
}
