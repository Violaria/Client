//! App-owned and operator-configured instrumentation adapters. The local operator pins
//! every APK. No component name or shell text comes from the model.
use super::*;
use ArmillaryProtocol::PhoneAction;
use std::collections::BTreeMap;

pub(super) const ControlsPackage: &str = "org.armillary.controls";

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

/// File identities of packages whose contents matched their pins. The record
/// lives in one physical lease, so a new lease always reads the contents again.
#[derive(Default)]
pub(super) struct Proofs {
    Packages: BTreeMap<String, Proof>,
}
#[derive(Clone, PartialEq)]
struct Proof {
    Listing: String,
    Identity: String,
}

impl Adapter {
    fn Check(&self, App: &PhoneApplication) -> Result<()> {
        if let Some(Policy) = &self.Controls {
            Policy.Check(App)?;
        }
        if App.Package == Control::Lab
            || App.Package == ControlsPackage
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
            ControlsPackage.to_owned()
        } else {
            format!("{Package}.armillary")
        }
    }
    // Reject secondary Android users. The bridge must also check the
    // foreground app and page atomically when consuming each reference.
    pub(super) async fn Verify(
        &self,
        Transport: &str,
        Package: &str,
        Seen: &mut Proofs,
    ) -> Result<()> {
        let Bridge = self.Bridge(Package);
        let Empty = BTreeMap::new();
        let User = async {
            let User = Adb(&["-t", Transport, "shell", "am", "get-current-user"]).await?;
            if User.trim() != "0" {
                return Err(Invalid());
            }
            Ok(())
        };
        let ((), Application, Helper) = tokio::try_join!(
            User,
            VerifyApk(
                Transport,
                Package,
                &self.ApplicationSha256,
                &self.SplitSha256,
                Seen.Packages.get(Package)
            ),
            VerifyApk(
                Transport,
                &Bridge,
                &self.BridgeSha256,
                &Empty,
                Seen.Packages.get(&Bridge)
            )
        )?;
        Seen.Packages.insert(Package.to_owned(), Application);
        Seen.Packages.insert(Bridge, Helper);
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
    Known: Option<&Proof>,
) -> Result<Proof> {
    const Stat: [&str; 3] = ["stat", "-c", "%d:%i:%s:%Y:%Z"];
    let Find = [
        "-t", Transport, "shell", "pm", "path", "--user", "0", Package,
    ];
    if let Some(Proof) = Known {
        let Paths = Files(&Proof.Listing, Digest, Splits)?;
        let mut Query = Find.to_vec();
        Query.push(";");
        Query.extend(Stat);
        Query.extend(Paths.iter().map(|(Path, _)| *Path));
        // Any difference, including a missing file, requires a full check.
        if Adb(&Query)
            .await
            .is_ok_and(|Now| Now == format!("{}{}", Proof.Listing, Proof.Identity))
        {
            return Ok(Proof.clone());
        }
    }
    let Listing = Adb(&Find).await?;
    let Files = Files(&Listing, Digest, Splits)?;
    // Read the identity before the contents. A file replaced in between has a
    // different identity at the next check and is then read again.
    let mut Query = vec!["-t", Transport, "shell"];
    Query.extend(Stat);
    Query.extend(Files.iter().map(|(Path, _)| *Path));
    Query.extend(["&&", "sha256sum"]);
    Query.extend(Files.iter().map(|(Path, _)| *Path));
    let Output = Adb(&Query).await?;
    let (Identity, Checksum) = Identified(&Output, Files.len()).ok_or_else(Invalid)?;
    if !Checksum
        .split_whitespace()
        .eq(Files.into_iter().flat_map(|(Path, Hash)| [Hash, Path]))
    {
        return Err(Invalid());
    }
    Ok(Proof {
        Identity: Identity.to_owned(),
        Listing,
    })
}
// One line of five numbers for every file: device, inode, size and both times.
fn Identified(Text: &str, Count: usize) -> Option<(&str, &str)> {
    let End = Text
        .match_indices('\n')
        .nth(Count.checked_sub(1)?)
        .map(|(At, _)| At + 1)?;
    let (Identity, Rest) = Text.split_at(End);
    Identity
        .lines()
        .all(|Line| {
            Line.split(':').count() == 5
                && Line
                    .split(':')
                    .all(|N| !N.is_empty() && N.bytes().all(|B| B.is_ascii_digit()))
        })
        .then_some((Identity, Rest))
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
    #[test]
    fn FileIdentitiesPrecedeTheDigestsAndAreCompletelyNumeric() {
        let Text = "65:39:885:17:18\n65:40:33:17:18\nhash /data/app/a/base.apk\n";
        let (Identity, Rest) = Identified(Text, 2).unwrap();
        assert_eq!(Identity, "65:39:885:17:18\n65:40:33:17:18\n");
        assert_eq!(Rest, "hash /data/app/a/base.apk\n");
        for (Bad, Count) in [
            (Text, 3),
            (Text, 0),
            ("65:39:885:17\nhash path\n", 1),
            ("65:39:885:17:\nhash path\n", 1),
            ("stat: failed\n", 1),
            ("65:39:885:17:18", 1),
        ] {
            assert!(Identified(Bad, Count).is_none());
        }
    }

    // The stub counts every digest and serves the listing and identity from
    // files, so replacing either one models an installed update.
    #[cfg(unix)]
    #[tokio::test]
    async fn AReplacedPackageIsReadAgainWithinTheSameLease() {
        use std::os::unix::fs::PermissionsExt;
        const Marker: &str = "ARMILLARY_TEST_PACKAGE_PROOF";
        const Name: &str = "Phones::Adapter::Tests::AReplacedPackageIsReadAgainWithinTheSameLease";
        let Good = "a".repeat(64);
        let Base = "/data/app/abc/base.apk";
        if std::env::var_os(Marker).is_none() {
            let Home = tempfile::tempdir().unwrap();
            let Script = Home.path().join("adb");
            std::fs::write(
                &Script,
                "#!/bin/sh\nhere=${0%/*}\ncase \"$*\" in\n*'pm path'*) read -r line < $here/listing; echo \"$line\" ;;\nesac\ncase \"$*\" in\n*stat*) read -r line < $here/identity; echo \"$line\" ;;\nesac\ncase \"$*\" in\n*sha256sum*) echo x >> $here/digests; read -r line < $here/digest; echo \"$line\" ;;\nesac\n",
            )
            .unwrap();
            std::fs::set_permissions(Script, std::fs::Permissions::from_mode(0o700)).unwrap();
            let Exit = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", Name])
                .env(Marker, "1")
                .env("PATH", Home.path())
                .output()
                .unwrap();
            assert!(
                Exit.status.success() && String::from_utf8_lossy(&Exit.stdout).contains("1 passed"),
                "{} {}",
                String::from_utf8_lossy(&Exit.stdout),
                String::from_utf8_lossy(&Exit.stderr)
            );
            return;
        }
        let Home = std::path::PathBuf::from(std::env::var_os("PATH").unwrap());
        let Write = |File: &str, Text: &str| {
            std::fs::write(Home.join(File), format!("{Text}\n")).unwrap();
        };
        let Count = || {
            std::fs::read_to_string(Home.join("digests"))
                .unwrap()
                .lines()
                .count()
        };
        Write("listing", &format!("package:{Base}"));
        Write("identity", "1:2:3:4:5");
        Write("digest", &format!("{Good}  {Base}"));
        let Empty = BTreeMap::new();
        let Check =
            async |Known: Option<&Proof>| VerifyApk("1", "org.example", &Good, &Empty, Known).await;
        let First = Check(None).await.unwrap();
        assert_eq!(Count(), 1);
        assert!(Check(Some(&First)).await.unwrap() == First);
        assert_eq!(Count(), 1);
        Write("identity", "1:9:3:4:5");
        let Second = Check(Some(&First)).await.unwrap();
        assert!(Second != First);
        assert_eq!(Count(), 2);
        Write("identity", "1:10:3:4:5");
        Write("digest", &format!("{}  {Base}", "b".repeat(64)));
        assert!(Check(Some(&Second)).await.is_err());
        assert_eq!(Count(), 3);
    }
}
