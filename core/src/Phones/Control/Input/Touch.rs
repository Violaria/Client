//! Subscribe only to a built-in direct touchscreen. No coordinates, key
//! events, device names or paths leave this driver.
use super::*;
use crate::Screens::{Capabilities, Discovery, Missing, Offer, TargetExtras};
use ArmillaryProtocol::{ScreenComponent, ScreenParameter};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    sync::oneshot,
};
type Checked<T> = std::result::Result<T, Missing>;
pub(super) struct Sensor;
const IdleKey: &str = "IdleMs";
const DefaultIdle: &str = "3000";
const Choices: [&str; 4] = ["1000", DefaultIdle, "5000", "10000"];

fn Internal(Listing: &str) -> Option<&str> {
    let mut Inputs = Listing.split("add device ").skip(1).filter_map(|Item| {
        let Path = Item.lines().next()?.split_once(": ")?.1.trim();
        let Id = Path
            .strip_prefix("/dev/")?
            .strip_prefix("input/")?
            .strip_prefix("event")?;
        let Bus = Item
            .lines()
            .find_map(|Line| Line.trim().strip_prefix("bus:"))?
            .trim();
        // Only internal buses. Exclude virtual, USB and wireless receivers.
        (!Id.is_empty()
            && Id.bytes().all(|C| C.is_ascii_digit())
            && matches!(Bus, "0000" | "0018" | "0019" | "001c")
            && ["INPUT_PROP_DIRECT", "ABS_MT_TRACKING_ID", "BTN_TOUCH"]
                .iter()
                .all(|Name| Item.split_whitespace().any(|S| S == *Name)))
        .then_some(Path)
    });
    let First = Inputs.next()?;
    Inputs.next().is_none().then_some(First)
}
async fn Detect(Transport: &str) -> Checked<String> {
    let Listing = Adb(&["-t", Transport, "shell", "getevent -ilp"])
        .await
        .map_err(|_| Missing::Extra)?;
    Internal(&Listing).map(str::to_owned).ok_or(Missing::Extra)
}
impl Discovery<Binding> for Sensor {
    fn Id(&self) -> &'static str {
        "DirectTouch"
    }
    fn Discover<'a>(&'a self, B: &'a Binding) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            if !Registry::HasDisplay(B, &[]) {
                return vec![];
            }
            let Ok(Listing) = Adb(&["devices", "-l"]).await else {
                return vec![];
            };
            let Ok(Connection) = Transport(&Listing, &B.Configuration.Target) else {
                return vec![];
            };
            if Detect(Connection).await.is_err() {
                return vec![];
            }
            let mut Offer = Registry::Item(
                B,
                "OperatorTouch",
                Capabilities {
                    OperatorTouch: true,
                    ..Default::default()
                },
            );
            Offer.Parameters.push(ScreenParameter {
                Name: IdleKey.into(),
                Default: DefaultIdle.into(),
                Choices: Choices.map(str::to_owned).to_vec(),
            });
            vec![Offer]
        })
    }
}
impl TargetExtras<Binding, Value> for Sensor {
    type Answer = Option<Registry::Attachment>;
    type Error = Missing;
    fn Read<'a>(
        &'a self,
        _: Option<&'a ScreenComponent>,
        _: Value,
    ) -> BoxFuture<'a, Checked<Self::Answer>> {
        Box::pin(async { Ok(None) })
    }
    fn Monitor<'a>(
        &'a self,
        Choice: &'a ScreenComponent,
        Transport: &'a str,
        Base: &'a Path,
    ) -> BoxFuture<'a, Checked<Option<oneshot::Sender<()>>>> {
        Box::pin(async move {
            let Delay = match Choice.Settings.get(IdleKey) {
                None => DefaultIdle,
                Some(S) if Choices.contains(&S.as_str()) => S.as_str(),
                _ => return Err(Missing::InvalidConfiguration),
            };
            let Delay =
                Duration::from_millis(Delay.parse().map_err(|_| Missing::InvalidConfiguration)?);
            let Observer = Lock(Base, "observer").map_err(|_| Missing::Extra)?;
            let Path = Detect(Transport).await?;
            // Close the remote reader on EOF as well as when the input device vanishes.
            let Script = format!(
                "exec 3<&0; getevent -lv3 {Path} & p=$!; (read stop <&3; kill $p) & w=$!; wait $p; echo LOST; kill $w"
            );
            let mut Child = tokio::process::Command::new("adb")
                .args(["-t", Transport, "shell", "-T", &Script])
                .kill_on_drop(true)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| Missing::Extra)?;
            let mut Reader = BufReader::new(Child.stdout.take().ok_or(Missing::Extra)?);
            let mut Line = Vec::new();
            tokio::time::timeout(Duration::from_secs(2), Next(&mut Reader, &mut Line))
                .await
                .map_err(|_| Missing::Timeout)??;
            if Line != format!("add device 1: {Path}\n").as_bytes() {
                return Err(Missing::Extra);
            }
            // Confirm that a contact was not already down before the subscription.
            let Inspect = format!(
                "dumpsys input | awk '$1 == \"Path:\" {{selected = ($2 == \"{Path}\")}} selected && !found && $1 == \"KeyState\" {{print $3; found=1}}'"
            );
            if Adb(&["-t", Transport, "shell", &Inspect])
                .await
                .map_err(|_| Missing::Extra)?
                .trim()
                != "<none>"
            {
                return Err(Missing::Extra);
            }
            let (Stop, End) = oneshot::channel();
            let Base = Base.to_owned();
            tokio::spawn(async move {
                if Watch(&Base, Reader, Delay, End).await.is_err() {
                    // Loss of the selected sensor must block subsequent dispatch.
                    if Fence(&Base).is_err() && !crate::Interaction::Interrupted(&Base) {
                        std::mem::forget(Observer);
                        return;
                    }
                }
                drop(Observer);
                drop(Child.stdin.take());
                if tokio::time::timeout(Duration::from_secs(1), Child.wait())
                    .await
                    .is_err()
                {
                    // kill_on_drop closes a transport that did not acknowledge EOF.
                    drop(Child);
                }
            });
            Ok(Some(Stop))
        })
    }
}

async fn Next<R: AsyncRead + Unpin>(Reader: &mut BufReader<R>, Line: &mut Vec<u8>) -> Checked<()> {
    use tokio::io::AsyncReadExt;
    let Read = (&mut *Reader)
        .take(256)
        .read_until(b'\n', Line)
        .await
        .map_err(|_| Missing::Extra)?;
    if Read == 0 || Line.last() != Some(&b'\n') || Line.len() > 255 {
        return Err(Missing::Extra);
    }
    Ok(())
}

fn Fence(Base: &Path) -> Checked<()> {
    crate::Durable::ReplaceFile(
        &Base.with_extension("contact"),
        Uuid::new_v4().to_string().as_bytes(),
    )
    .map_err(|_| Missing::Extra)
}
async fn Watch<R: AsyncRead + Unpin>(
    Base: &Path,
    mut Reader: BufReader<R>,
    Delay: Duration,
    mut End: oneshot::Receiver<()>,
) -> Checked<()> {
    let mut Down = false;
    let mut Ending = false;
    let mut Resume = None;
    let mut Line = Vec::new();
    loop {
        let Idle = async {
            match Resume {
                Some(When) => tokio::time::sleep_until(When).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {biased;
            Read=Next(&mut Reader,&mut Line)=>{
                Read?;
                let mut Parts=std::str::from_utf8(&Line).map_err(|_|Missing::Extra)?.split_whitespace();
                match (Parts.next(),Parts.next(),Parts.next()){
                    (Some("EV_KEY"),Some("BTN_TOUCH"),Some("DOWN"))=>{
                        if !Down && Resume.is_none(){Fence(Base)?;}
                        Down=true;
                        Resume=None;
                    }
                    (Some("EV_KEY"),Some("BTN_TOUCH"),Some("UP")) if Down=>{
                        Down=false;
                        Resume=Some(Instant::now()+Delay);
                    }
                    (Some("EV_SYN"),Some("SYN_DROPPED"),_) | (Some("LOST"),_,_) | (Some("EV_KEY"),Some("BTN_TOUCH"),_)=>return Err(Missing::Extra),
                    _=>{}
                }
                Line.clear();
            }
            _=&mut End, if !Ending=>{
                Ending=true;
                if !Down && Resume.is_none(){return Ok(())}
            }
            _=Idle=>{
                // Never clear an explicit hold, verification pause or pending write.
                // A new connection and observation are required even after a brief touch.
                if let Ok(_Idle)=Lock(Base,"lock"){
                    crate::Durable::ReplaceFile(&Base.with_extension("epoch"),Uuid::new_v4().to_string().as_bytes()).map_err(|_|Missing::Extra)?;
                    std::fs::remove_file(Base.with_extension("contact")).map_err(|_|Missing::Extra)?;
                    return Ok(())
                }
                Resume=Some(Instant::now()+Duration::from_millis(25));
            }
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use tokio::io::AsyncWriteExt;
    #[test]
    fn OnlyOneInternalTouchscreenMayDriveTakeover() {
        let Node = Path::new("/")
            .join("dev")
            .join("input")
            .join("event")
            .with_file_name(format!("event{}", 7));
        let Description = |Bus: &str| {
            format!(
                "add device 1: {}\n bus: {Bus}\n BTN_TOUCH ABS_MT_TRACKING_ID INPUT_PROP_DIRECT\n",
                Node.display()
            )
        };
        let Panel = Description("0018");
        let Receiver = Description("0003");
        assert_eq!(Internal(&Receiver), None);
        assert_eq!(Internal(&(Panel.clone() + &Receiver)), Node.to_str());
        assert_eq!(Internal(&(Panel.clone() + &Panel)), None);
        assert_eq!(Internal(&Panel.replace("event7", "event7;false")), None);
        assert_eq!(Internal(&Panel.replace("BTN_TOUCH", "")), None);
    }
    #[tokio::test]
    async fn ContactOutlivesTheLeaseWithoutClearingAnotherHold() {
        let Home = tempfile::tempdir().unwrap();
        let Base = Paths(Home.path(), "one");
        let Lease = Permit::Acquire(&Base, LeaseTime).unwrap();
        let Before = Connection(&Base, "link").unwrap();
        let (mut Feed, Reader) = tokio::io::duplex(512);
        let (Stop, End) = oneshot::channel();
        let Root = Base.clone();
        let Task = tokio::spawn(async move {
            Watch(
                &Root,
                BufReader::new(Reader),
                Duration::from_millis(40),
                End,
            )
            .await
        });
        Feed.write_all(b"EV_ABS ABS_MT_POSITION_X 0\nEV_KEY BTN_TOUCH DOWN\n")
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_millis(190), async {
            while CheckStop(&Base).is_ok() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        drop(Stop);
        drop(Lease);
        let Pending = Pending::Begin(&Base, "receipt").unwrap();
        std::fs::write(Base.with_extension("hold"), "operator").unwrap();
        Feed.write_all(b"EV_KEY BTN_TOUCH UP\nEV_KEY BTN_TOUCH DOWN\n")
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(85)).await;
        assert!(Base.with_extension("contact").exists());
        Feed.write_all(b"EV_KEY BTN_TOUCH UP\n").await.unwrap();
        tokio::time::timeout(Duration::from_secs(1), Task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_ne!(Before, Connection(&Base, "link").unwrap());
        assert!(!Base.with_extension("contact").exists());
        assert_eq!(
            std::fs::read_to_string(Base.with_extension("hold")).unwrap(),
            "operator"
        );
        assert!(Change(&Base, Handoff::Return).await.is_err());
        Pending.Finish().unwrap();
        Change(&Base, Handoff::Return).await.unwrap();
        assert!(CheckStop(&Base).is_ok());
    }
    #[tokio::test]
    async fn LostTouchStreamRequiresExplicitReturn() {
        let Home = tempfile::tempdir().unwrap();
        let Base = Paths(Home.path(), "one");
        let (_Stop, End) = oneshot::channel();
        let Reader = BufReader::new(&b"EV_KEY BTN_TOUCH DOWN\nEV_SYN SYN_DROPPED 0\n"[..]);
        assert_eq!(
            Watch(&Base, Reader, Duration::ZERO, End).await,
            Err(Missing::Extra)
        );
        let SensorLock = Lock(&Base, "observer").unwrap();
        let Prior = Connection(&Base, "link").unwrap();
        assert!(Change(&Base, Handoff::Return).await.is_err());
        assert!(CheckStop(&Base).is_err());
        assert_eq!(Prior, Connection(&Base, "link").unwrap());
        drop(SensorLock);
        Change(&Base, Handoff::Return).await.unwrap();
        assert!(CheckStop(&Base).is_ok());
    }
}
