//! A visual observation holds a small luminance grid only for this lease.
//! Pixels never enter the write ledger or become action arguments.
use super::*;

fn Display(Policy: Option<&Controls::Controls>) -> Outcome<&Controls::Display> {
    Policy.and_then(|C| C.Display.as_ref()).ok_or_else(Deny)
}

#[cfg(unix)]
async fn Sample(Display: &Controls::Display, Index: usize, Transport: &str) -> Outcome<Value> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let Area = Display.Areas.get(Index).ok_or_else(Deny)?;
    let Query = format!(
        "{}\n",
        json!({"Mode":"Frame","Transport":Transport,"Area":Area})
    );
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
async fn Sample(_: &Controls::Display, _: usize, _: &str) -> Outcome<Value> {
    Err(Deny())
}

pub(super) async fn Read(
    Transport: &str,
    Component: &str,
    Op: &PhoneOperation,
    Held: &mut Lease,
    Guard: &Interrupt::Guard<'_>,
) -> Outcome<Value> {
    let Display = Display(Guard.Policy)?;
    let Label = Op
        .Locate
        .as_deref()
        .map(str::trim)
        .filter(|V| !V.is_empty())
        .ok_or_else(Deny)?;
    let Fingerprint = hex::encode(sha2::Sha256::digest(Label.as_bytes()));
    let mut Query = json!({"Action":"Observe","Package":Op.Package,"Visual":Display.Areas,"LabelDigest":Fingerprint});
    Guard.Prepare(&mut Query);
    let Before = Guard.Read(Transport, Component, &Query).await?;
    let Revision = Before["Revision"]
        .as_str()
        .filter(|R| R.len() == 64 && R.bytes().all(|C| C.is_ascii_hexdigit()))
        .ok_or_else(Protected)?;
    let Index = Before["Area"]
        .as_u64()
        .and_then(|N| usize::try_from(N).ok())
        .ok_or_else(Protected)?;
    let mut Data = Sample(Display, Index, Transport).await?;
    if Data["Sample"].as_str().is_none_or(|S| S.len() != 6144)
        || Guard.Read(Transport, Component, &Query).await? != Before
    {
        return Err(Stale());
    }
    let Frame = Data
        .as_object_mut()
        .and_then(|D| D.remove("Frame"))
        .ok_or_else(Protected)?;
    Data["Area"] = json!(Index);
    Data["LabelDigest"] = json!(Fingerprint);
    let View = Observation::New(Revision.into());
    let mut Result = json!({"Applied":false,"Verified":true,"Frame":Frame,"Observation":{
        "PhoneId":Op.PhoneId,"Package":Op.Package,"Generation":Held.Permit.Generation,"ConnectionId":Op.ConnectionId,"ObservationId":View.Id,"Elements":[]}});
    if let Some(Point) = Before.get("ControlPoint") {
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

pub(super) fn Command(
    Op: &PhoneOperation,
    Page: Option<Page>,
    Policy: Option<&Controls::Controls>,
) -> Outcome<Value> {
    let Display = Display(Policy)?;
    let Page = Page
        .filter(|P| P.Package == Op.Package && P.View.Matches(Op.ObservationId.as_deref()))
        .ok_or_else(Stale)?;
    let Check = Page.Visual.ok_or_else(Stale)?;
    if Op.Action == PhoneAction::Tap
        && let Some(Point) = Check.get("ControlPoint")
        && Op.Gesture.as_ref().is_none_or(|G| json!(G.Point) != *Point)
    {
        return Err(Stale());
    }
    Ok(
        json!({"Action":Op.Action,"Package":Op.Package,"Visual":Display.Areas,
        "Check":Check,"LabelDigest":Check["LabelDigest"],"Gesture":Op.Gesture,"Key":Op.Key,"Revision":Page.View.Revision}),
    )
}
