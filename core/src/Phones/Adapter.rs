//! App-owned and operator-configured instrumentation adapters. The local operator pins
//! every APK. No component name or shell text comes from the model.
use super::*;
use ArmillaryProtocol::PhoneAction;
use std::collections::BTreeMap;

// The single-application form retains its original serialized trust digest.
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Policies {
    Single(Box<Adapter>),
    ByPackage(BTreeMap<String, Adapter>),
}
impl Policies {
    pub(super) fn For(&self, Package: &str) -> Result<&Adapter> {
        match self {
            Self::Single(Policy) => Ok(Policy),
            Self::ByPackage(Entries) => Entries.get(Package).ok_or_else(Invalid),
        }
    }
    pub(super) fn Check(&self, Config: &Configuration) -> Result<()> {
        let Count = match self {
            Self::Single(_) => 1,
            Self::ByPackage(Entries) => Entries.len(),
        };
        if !Config.Controlled() || Count == 0 || Config.Applications.len() != Count {
            return Err(Invalid());
        }
        for App in &Config.Applications {
            let Entry = self.For(&App.Package)?;
            if Config.Shared && Config.Kind == PhoneKind::Usb && Entry.Controls.is_none() {
                return Err(Invalid());
            }
            Entry.Check(App)?;
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Adapter {
    ApplicationSha256: String,
    BridgeSha256: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    SplitSha256: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) Controls: Option<Controls::Controls>,
}

impl Adapter {
    fn Check(&self, App: &PhoneApplication) -> Result<()> {
        if let Some(Policy) = &self.Controls {
            Policy.Check(App)?;
        }
        if App.Package == Control::Lab
            || App.Package == "org.armillary.controls"
            || self.SplitSha256.len() > 32
            || self.SplitSha256.keys().any(|Name| !SplitName(Name))
            || App.Package.len() > 180
            || [&self.ApplicationSha256, &self.BridgeSha256]
                .into_iter()
                .chain(self.SplitSha256.values())
                .any(|S| {
                    S.len() != 64
                        || !S
                            .bytes()
                            .all(|B| B.is_ascii_hexdigit() && !B.is_ascii_uppercase())
                })
            || self.ApplicationSha256 == self.BridgeSha256
            || App.Actions.iter().any(|Action| {
                if *Action == PhoneAction::Screenshot {
                    return self.Controls.is_none();
                }
                !matches!(
                    Action,
                    PhoneAction::Launch
                        | PhoneAction::Observe
                        | PhoneAction::Tap
                        | PhoneAction::Swipe
                        | PhoneAction::Input
                        | PhoneAction::Key
                )
            })
        {
            return Err(Invalid());
        }
        Ok(())
    }

    pub(super) fn Bridge(&self, Package: &str) -> String {
        if self.Controls.is_some() {
            "org.armillary.controls".to_owned()
        } else {
            format!("{Package}.armillary")
        }
    }
    // Reject secondary Android users. The bridge must also check the
    // foreground app and page atomically when consuming each reference.
    pub(super) async fn Verify(&self, Transport: &str, Package: &str) -> Result<()> {
        let User = Adb(&["-t", Transport, "shell", "am", "get-current-user"]).await?;
        if User.trim() != "0" {
            return Err(Invalid());
        }
        let Bridge = self.Bridge(Package);
        let Empty = BTreeMap::new();
        tokio::try_join!(
            VerifyApk(
                Transport,
                Package,
                &self.ApplicationSha256,
                &self.SplitSha256
            ),
            VerifyApk(Transport, &Bridge, &self.BridgeSha256, &Empty)
        )?;
        Ok(())
    }
}

// pm output is untrusted. Never interpolate an arbitrary device path
// into a shell command. The complete set of split names must match.
fn SplitName(Name: &str) -> bool {
    Name.starts_with("split_")
        && Name.ends_with(".apk")
        && !Name.contains("..")
        && Name
            .bytes()
            .all(|B| B.is_ascii_alphanumeric() || b"._-".contains(&B))
}
fn PathForApk(Text: &str) -> Result<&str> {
    let mut Lines = Text.lines();
    let Path = Lines
        .next()
        .and_then(|Line| Line.strip_prefix("package:"))
        .ok_or_else(Invalid)?;
    if Lines.next().is_some()
        || !((Path.starts_with("/data/app/") && Path.ends_with("/base.apk"))
            || (["/product/app/", "/system/app/", "/system_ext/app/"]
                .iter()
                .any(|Root| Path.starts_with(Root))
                && Path.ends_with(".apk")))
        || Path.len() > 768
        || Path.contains("..")
        || !Path
            .bytes()
            .all(|B| B.is_ascii_alphanumeric() || b"/~._+=-".contains(&B))
    {
        return Err(Invalid());
    }
    Ok(Path)
}

fn Files<'a>(
    Output: &'a str,
    Digest: &'a str,
    Splits: &'a BTreeMap<String, String>,
) -> Result<Vec<(&'a str, &'a str)>> {
    let mut Lines = Output.lines();
    let Base = PathForApk(Lines.next().ok_or_else(Invalid)?)?;
    let (Directory, _) = Base.rsplit_once('/').ok_or_else(Invalid)?;
    let mut Files = vec![(Base, Digest)];
    let mut Seen = BTreeSet::new();
    for Line in Lines {
        let Path = Line.strip_prefix("package:").ok_or_else(Invalid)?;
        let (Root, Name) = Path.rsplit_once('/').ok_or_else(Invalid)?;
        if Root != Directory || !SplitName(Name) || !Seen.insert(Name) || Path.len() > 768 {
            return Err(Invalid());
        }
        Files.push((Path, Splits.get(Name).ok_or_else(Invalid)?.as_str()));
    }
    if Seen.len() != Splits.len() {
        return Err(Invalid());
    }
    Ok(Files)
}
async fn VerifyApk(
    Transport: &str,
    Package: &str,
    Digest: &str,
    Splits: &BTreeMap<String, String>,
) -> Result<()> {
    let Output = Adb(&[
        "-t", Transport, "shell", "pm", "path", "--user", "0", Package,
    ])
    .await?;
    let Files = Files(&Output, Digest, Splits)?;
    let mut Args = vec!["-t", Transport, "shell", "sha256sum"];
    Args.extend(Files.iter().map(|(Path, _)| *Path));
    let Checksum = Adb(&Args).await?;
    if !Checksum
        .split_whitespace()
        .eq(Files.into_iter().flat_map(|(Path, Hash)| [Hash, Path]))
    {
        return Err(Invalid());
    }
    Ok(())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn SplitApksArePinnedByExactSetAndDirectory() {
        let Pins = BTreeMap::from([("split_en.apk".into(), "hash".into())]);
        let Base = "package:/data/app/abc/base.apk";
        let Pair = format!("{Base}\npackage:/data/app/abc/split_en.apk");
        assert_eq!(Files(&Pair, "base", &Pins).unwrap().len(), 2);
        for Bad in [
            Base.to_string(),
            format!("{Pair}\npackage:/data/app/abc/split_en.apk"),
            Pair.replace("abc/split", "other/split"),
            Pair.replace("en.apk", "en.apk;id"),
        ] {
            assert!(Files(&Bad, "base", &Pins).is_err());
        }
    }
    #[test]
    fn OnlyOneUnambiguousApkPathCanReachTheDigestCheck() {
        let Base = "package:/data/app/~~A1-bC==/org.example.app-KS_1==/base.apk";
        assert!(PathForApk(Base).is_ok());
        for Other in [
            format!("{Base}\n{Base}"),
            Base.replace("app-K", "app;K"),
            Base.replace("app-K", "../K"),
            Base.replace("/data/app/", "/sdcard/"),
            Base.replace("base.apk", "split.apk"),
        ] {
            assert!(PathForApk(&Other).is_err());
        }
    }
}
