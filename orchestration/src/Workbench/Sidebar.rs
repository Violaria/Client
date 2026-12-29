//! The sidebar of the terminal workbench: the Host's workspaces by device, each
//! with the most urgent state of its Sessions, and the Sessions worth a row,
//! each with one state, as the web console marks them. Pure data; the terminal
//! draws it.
use super::Model::Workbench;
use ArmillaryProtocol::{AttentionItem, AttentionKind, Folder};
use serde_json::Value;

/// The state of a Session, least urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Idle,
    Working,
    /// Finished, and the person has not seen it.
    Done,
    /// Failed or interrupted, and the person has not seen it.
    Failed,
    /// Waits for the person: an approval, a decision or a reconcile.
    Waiting,
}
impl State {
    /// Every state, in the order a filter cycles through them.
    pub const All: [Self; 5] = [
        Self::Waiting,
        Self::Failed,
        Self::Done,
        Self::Working,
        Self::Idle,
    ];
}

/// The state of a Session from its activity and its attention items.
pub fn StateOf(Activity: Option<&str>, Items: &[AttentionItem], Session: &str) -> State {
    let Own = match Activity {
        Some("Waiting") => State::Waiting,
        Some("Working") => State::Working,
        _ => State::Idle,
    };
    Own.max(ItemState(Items, Session).map_or(State::Idle, |(State, _)| State))
}
/// The most urgent state the attention items of a Session give, with the time
/// of its newest item.
fn ItemState<'a>(Items: &'a [AttentionItem], Session: &str) -> Option<(State, &'a str)> {
    let Mine = || {
        Items
            .iter()
            .filter(move |Item| Item.Subject.SessionId.as_deref() == Some(Session))
    };
    let State = Mine()
        .map(|Item| match Item.Kind {
            AttentionKind::Completed => State::Done,
            AttentionKind::Failed | AttentionKind::Interrupted => State::Failed,
            AttentionKind::Approval | AttentionKind::Decision | AttentionKind::Reconcile => {
                State::Waiting
            }
        })
        .max()?;
    let Newest = Mine().map(|Item| Item.CreatedAt.as_str()).max()?;
    Some((State, Newest))
}

/// A workspace of the Host: a workspace of the server, or a folder of a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub Id: String,
    pub Name: String,
    /// The device of a folder; none for the server's workspaces.
    pub Device: Option<String>,
    pub Online: bool,
}
fn FolderPlace(Folder: &Folder, Online: bool) -> Place {
    // A folder without a given name is shown by the last part of its path.
    let Name = match (
        &Folder.Name,
        Folder
            .Path
            .rsplit(['/', '\\'])
            .find(|Part| !Part.is_empty()),
    ) {
        (Some(Name), _) => Name.clone(),
        (None, Some(Last)) => Last.to_owned(),
        (None, None) => Folder.Path.clone(),
    };
    Place {
        Id: Folder.Id.clone(),
        Name,
        Device: Some(Folder.Device.clone()),
        Online,
    }
}
/// The workspaces in the order the sidebar lists them: the server's as the Host
/// names them, then the folders the Sessions and this terminal know, by device.
pub fn Places(Server: &[String], Sessions: &[Value], Current: Option<&Folder>) -> Vec<Place> {
    let mut Places: Vec<Place> = Server
        .iter()
        .map(|Id| Place {
            Id: Id.clone(),
            Name: Id.clone(),
            Device: None,
            Online: true,
        })
        .collect();
    let mut Folders: Vec<Place> = Vec::new();
    let Known = Sessions.iter().filter_map(|Session| {
        let Placed = Session.get("Folder")?;
        let Folder: Folder = serde_json::from_value(Placed["Folder"].clone()).ok()?;
        Some(FolderPlace(&Folder, Placed["Online"] != false))
    });
    for Place in Known.chain(Current.map(|Folder| FolderPlace(Folder, true))) {
        if !Places
            .iter()
            .chain(&Folders)
            .any(|Seen| Seen.Id == Place.Id)
        {
            Folders.push(Place);
        }
    }
    Folders.sort_by(|A, B| (&A.Device, &A.Name).cmp(&(&B.Device, &B.Name)));
    Places.extend(Folders);
    Places
}

/// A row of the Spaces section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceRow {
    pub Place: Place,
    pub State: State,
    /// The selected space belongs to it.
    pub Active: bool,
}
/// A row of the Sessions section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRow {
    pub Session: String,
    /// Unknown only for a Session a pane shows before its workspace is known.
    pub Workspace: Option<String>,
    pub Recipe: Option<String>,
    pub State: State,
    /// When its newest attention item came, else when it was created.
    pub Since: Option<String>,
    /// The focused pane shows it.
    pub Focused: bool,
}

/// The rows of both sections. A Session has a row unless it is archived, or
/// closed, idle and shown by no pane; the most urgent come first, then the
/// newest.
pub fn Rows(
    Places: &[Place],
    Sessions: &[Value],
    Items: &[AttentionItem],
    Workbench: &Workbench,
) -> (Vec<SpaceRow>, Vec<SessionRow>) {
    let Shown: Vec<(&str, Option<&str>)> = Workbench
        .Spaces
        .iter()
        .flat_map(|Space| {
            Space
                .Tabs
                .iter()
                .flat_map(|Tab| Tab.Sessions())
                .map(|Session| (Session, Space.Workspace.as_deref()))
        })
        .collect();
    let Focused = Workbench
        .FocusedView()
        .and_then(super::Model::View::BoundSession);
    let mut Listed: Vec<SessionRow> = Vec::new();
    for Session in Sessions
        .iter()
        .filter(|Session| Session["Archived"] != true)
    {
        let (Some(Id), Some(Workspace)) = (Session["Id"].as_str(), Session["WorkspaceId"].as_str())
        else {
            continue;
        };
        let State = StateOf(Session["Activity"].as_str(), Items, Id);
        if State == State::Idle
            && Session["State"] == "Closed"
            && !Shown.iter().any(|(Known, _)| *Known == Id)
        {
            continue;
        }
        let Since = match ItemState(Items, Id) {
            Some((_, Newest)) => Some(Newest.to_owned()),
            None => Session["CreatedAt"].as_str().map(String::from),
        };
        Listed.push(SessionRow {
            Session: Id.into(),
            Workspace: Some(Workspace.into()),
            Recipe: Session["Recipe"]["Id"].as_str().map(String::from),
            State,
            Since,
            Focused: Focused == Some(Id),
        });
    }
    // A pane may show a Session the list does not hold yet.
    for (Id, Workspace) in Shown {
        if Listed.iter().any(|Row| Row.Session == Id) {
            continue;
        }
        Listed.push(SessionRow {
            Session: Id.into(),
            Workspace: Workspace.map(String::from),
            Recipe: None,
            State: StateOf(None, Items, Id),
            Since: ItemState(Items, Id).map(|(_, Newest)| Newest.to_owned()),
            Focused: Focused == Some(Id),
        });
    }
    // RFC 3339 times of the Host compare as text.
    Listed.sort_by(|A, B| B.State.cmp(&A.State).then_with(|| B.Since.cmp(&A.Since)));
    let Active = Workbench
        .ActiveSpace()
        .and_then(|Space| Space.Workspace.as_deref());
    let Spaces = Places
        .iter()
        .map(|Place| {
            let State = Sessions
                .iter()
                .filter(|Session| Session["WorkspaceId"] == Place.Id.as_str())
                .filter(|Session| Session["Archived"] != true)
                .filter_map(|Session| {
                    let Id = Session["Id"].as_str()?;
                    Some(StateOf(Session["Activity"].as_str(), Items, Id))
                })
                .chain(
                    Listed
                        .iter()
                        .filter(|Row| Row.Workspace.as_deref() == Some(Place.Id.as_str()))
                        .map(|Row| Row.State),
                )
                .fold(State::Idle, State::max);
            SpaceRow {
                Place: Place.clone(),
                State,
                Active: Active == Some(Place.Id.as_str()),
            }
        })
        .collect();
    (Spaces, Listed)
}
