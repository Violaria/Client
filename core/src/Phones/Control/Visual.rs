//! A visual observation holds a small luminance grid only for this lease.
//! Pixels never enter the write ledger or become action arguments.
use super::*;

pub(super) fn Display(Policy: Option<&Controls::Controls>) -> Outcome<&Controls::Display> {
    Policy.and_then(|C| C.Display.as_ref()).ok_or_else(Deny)
}

pub(super) async fn Sample(
    Display: &Controls::Display,
    Index: usize,
    Transport: &str,
) -> Outcome<Value> {
    let Area = Display.Areas.get(Index).ok_or_else(Deny)?;
    ReadFeed(
        Display,
        json!({"Mode":"Frame","Transport":Transport,"Area":Area}),
    )
    .await
}
#[cfg(unix)]
pub(super) async fn ReadFeed(Display: &Controls::Display, Request: Value) -> Outcome<Value> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let Query = format!("{Request}\n");
    let Read = async {
        let mut Channel = tokio::net::UnixStream::connect(&Display.Socket)
            .await
            .map_err(|_| Protected())?;
        Channel
            .write_all(Query.as_bytes())
            .await
            .map_err(|_| Protected())?;
        let mut Data = Vec::new();
        Channel
            .take(710000)
            .read_to_end(&mut Data)
            .await
            .map_err(|_| Protected())?;
        serde_json::from_slice(&Data).map_err(|_| Protected())
    };
    tokio::time::timeout(Duration::from_secs(5), Read)
        .await
        .map_err(|_| Stale())?
}
#[cfg(not(unix))]
pub(super) async fn ReadFeed(_: &Controls::Display, _: Value) -> Outcome<Value> {
    Err(Deny())
}

pub(super) async fn Read(
    Transport: &str,
    Component: &str,
    Op: &PhoneOperation,
    Held: &mut Lease,
    Guard: &Interrupt::Guard<'_>,
) -> Outcome<Value> {
    Observe(Transport, Component, Op, Held, Guard, true).await
}

async fn Observe(
    Transport: &str,
    Component: &str,
    Op: &PhoneOperation,
    Held: &mut Lease,
    Guard: &Interrupt::Guard<'_>,
    CanMeasure: bool,
) -> Outcome<Value> {
    let Display = Display(Guard.Policy)?;
    let Fingerprint = match Op.Locate.as_deref().map(str::trim) {
        Some("") => return Err(Deny()),
        Some(Label) => hex::encode(sha2::Sha256::digest(Label.as_bytes())),
        None if Op.Screen == Some(true) => String::new(),
        None => return Err(Deny()),
    };
    let mut Query = json!({"Action":"Observe","Package":Op.Package,"Visual":Display.Areas,"LabelDigest":Fingerprint});
    Guard.Prepare(&mut Query);
    let Before = Guard.Place(Transport, Component, &Query).await?;
    let Revision = Before["Revision"]
        .as_str()
        .filter(|R| R.len() == 64 && R.bytes().all(|C| C.is_ascii_hexdigit()))
        .ok_or_else(Protected)?;
    let Index = Before["Area"]
        .as_u64()
        .and_then(|N| usize::try_from(N).ok())
        .ok_or_else(Protected)?;
    let Rotation = match Before.get("Rotation") {
        Some(V) => V
            .as_u64()
            .and_then(|N| u16::try_from(N).ok())
            .filter(|N| matches!(N, 0 | 90 | 180 | 270))
            .ok_or_else(Stale)?,
        None => 0,
    };
    let mut Crop = Display.clone();
    if let Some(Edges) = Before.get("Edges") {
        let Blocks: Vec<[u16; 4]> =
            serde_json::from_value(Edges.clone()).map_err(|_| Protected())?;
        if Blocks.len() > 16
            || Blocks
                .iter()
                .any(|&[L, T, R, B]| L >= R || T >= B || R > 1000 || B > 1000)
        {
            return Err(Protected());
        }
        Crop.Areas
            .get_mut(Index)
            .ok_or_else(Stale)?
            .Excluded
            .extend(Blocks);
    }
    let mut Data = match Held.Screen.Sample(&Crop, Index, Transport, Rotation).await {
        Ok(Data) => Data,
        Err(Error) => {
            Held.Screen.Mapping.Observe(None, Op.Generation).await;
            return Err(Error);
        }
    };
    if Data["Sample"].as_str().is_none_or(|S| S.len() != 6144)
        || Guard.Read(Transport, Component, &Query).await? != Before
    {
        return Err(Stale());
    }
    let Frame = Data
        .as_object_mut()
        .and_then(|D| D.remove("Frame"))
        .ok_or_else(Protected)?;
    Data["Calibration"] = Before["Calibration"].clone();
    Data["Area"] = json!(Index);
    Data["Rotation"] = json!(Rotation);
    // Physical dimensions are local evidence, never a tool argument.
    if let Some(Map) = Before.get("Geometry") {
        Data["Geometry"] = Map.clone();
    }
    Held.Screen
        .Mapping
        .Observe(Some(&Data), Op.Generation)
        .await;
    let Excluded = &Crop.Areas.get(Index).ok_or_else(Stale)?.Excluded;
    if !Excluded.is_empty() {
        if Data["Geometry"].is_null() {
            return Err(Protected());
        }
        Data["Geometry"]["Excluded"] = json!(Excluded);
    }
    Data["LabelDigest"] = json!(Fingerprint);
    if CanMeasure && Data["Calibration"] == true {
        // The bridge checks the current crop before it opens its private blank surface.
        // Neither the observation nor the synthetic check coordinates issue app input.
        let mut Probe = Query.clone();
        Probe["Expected"] = json!("Swipe");
        Probe["Revision"] = json!(Revision);
        Probe["Check"] = Data.clone();
        Probe["Gesture"] = json!({"Point":{"X":500,"Y":500},"End":{"X":500,"Y":500}});
        if Held
            .Screen
            .Calibrate(
                Input::Endpoint {
                    Transport,
                    Component,
                    Guard,
                },
                Display,
                &Probe,
                Op.Generation,
            )
            .await?
        {
            // Calibration took focus. Discard the original sample and read the application again.
            return Box::pin(Observe(Transport, Component, Op, Held, Guard, false)).await;
        }
    }
    let View = Observation::New(Revision.into());
    let Size = Display.Areas.get(Index).ok_or_else(Stale)?.Size(
        Data["Width"].as_u64().ok_or_else(Stale)?,
        Data["Height"].as_u64().ok_or_else(Stale)?,
    );
    Held.Screen.Observe(&View.Id, Size)?;
    let mut Result = json!({"Applied":false,"Verified":true,"Frame":Frame,"Observation":{
        "PhoneId":Op.PhoneId,"Package":Op.Package,"Generation":Held.Permit.Generation,"ConnectionId":Op.ConnectionId,"ObservationId":View.Id,"Elements":[]}});
    if Data.get("Stable").is_some() || Data.get("SettledMs").is_some() {
        Result["Sample"] = json!({"Frame":Held.Screen.Frame.as_ref().ok_or_else(Stale)?,
            "Stable":Data["Stable"],"SettledMs":Data["SettledMs"]});
    }
    if let Some(Point) = Held.Screen.ControlPoint(&Before).await? {
        Result["ControlPoint"] = Point.clone();
        Data["ControlPoint"] = Point.clone();
    }
    ValidateDocument("PhoneExecution", &Result).map_err(|_| Protected())?;
    Held.Page = Some(Page {
        Visual: Some(Data),
        Package: Op.Package.clone(),
        Business: None,
        Viewed: false,
        View,
    });
    Ok(Result)
}

pub(super) fn Target<'a>(
    Op: &PhoneOperation,
    Page: &'a Page,
    Policy: Option<&'a Controls::Controls>,
) -> Outcome<(&'a Value, &'a Controls::Display)> {
    let Display = Display(Policy)?;
    if Page.Package != Op.Package || !Page.View.Matches(Op.ObservationId.as_deref()) {
        return Err(Stale());
    }
    let Check = Page.Visual.as_ref().ok_or_else(Stale)?;
    if Op.Action == PhoneAction::Tap
        && let Some(Point) = Check.get("ControlPoint")
        && Op.Gesture.as_ref().is_none_or(|G| json!(G.Point) != *Point)
    {
        return Err(Stale());
    }
    if !matches!(Op.Action, PhoneAction::Key | PhoneAction::Launch) && Op.Gesture.is_none() {
        return Err(Deny());
    }
    Ok((Check, Display))
}
