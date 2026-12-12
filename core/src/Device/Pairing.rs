//! Operator requests. Only the private export receives the one-time secret.
use super::*;
use ArmillaryProtocol::{
    DevicePairingIssue, DevicePairingIssued, DevicePairingPurpose, DevicePairingRevoked,
};
use std::io::Write;
use zeroize::Zeroizing;

#[derive(Serialize)]
pub struct Issued {
    pub PairingId: String,
    pub HostId: String,
    pub Target: DevicePairingIssue,
    pub ExpiresAt: String,
}

fn Output() -> Failure {
    Failure::New(
        "Device.PairingOutput",
        "A new private pairing file could not be created",
    )
}
fn Invalid() -> Failure {
    Failure::New("Protocol.Invalid", "Invalid pairing response")
}

pub async fn Revoke(Operator: &Client, Id: &str) -> Result<DevicePairingRevoked> {
    ValidateDocument("DevicePairingRevoked", &json!({"PairingId": Id})).map_err(|_| Invalid())?;
    let Operation = Operation::RevokeDevicePairing.Endpoint(&[("PairingId", Identifier(Id))])?;
    let Value = Operator.Json(&Operation, None, None, None).await?;
    ValidateDocument("DevicePairingRevoked", &Value).map_err(|_| Invalid())?;
    let Revoked: DevicePairingRevoked = serde_json::from_value(Value).map_err(|_| Invalid())?;
    if Revoked.PairingId != Id {
        return Err(Invalid());
    }
    Ok(Revoked)
}

fn Prepare(Path: &Path) -> Result<tempfile::NamedTempFile> {
    if Path.file_name().is_none() || std::fs::symlink_metadata(Path).is_ok() {
        return Err(Output());
    }
    // A bare file name has an empty parent and designates the current directory.
    let Parent = Path.parent().ok_or_else(Output)?;
    let Dir = if Parent.as_os_str().is_empty() {
        std::path::Path::new(".")
    } else {
        Parent
    };
    tempfile::NamedTempFile::new_in(Dir).map_err(|_| Output())
}

fn Save(mut File: tempfile::NamedTempFile, Path: &Path, Grant: &DevicePairingIssued) -> Result<()> {
    let Data = Zeroizing::new(serde_json::to_vec(Grant).map_err(|_| Invalid())?);
    File.write_all(&Data).map_err(|_| Output())?;
    File.as_file().sync_all().map_err(|_| Output())?;
    File.persist_noclobber(Path).map_err(|_| Output())?;
    Ok(())
}

pub async fn Issue(Operator: &Client, Path: &Path, Rejoin: Option<&str>) -> Result<Issued> {
    let File = Prepare(Path)?;
    let Request = DevicePairingIssue {
        Purpose: if Rejoin.is_some() {
            DevicePairingPurpose::Rejoin
        } else {
            DevicePairingPurpose::New
        },
        Rejoin: Rejoin.map(str::to_owned),
    };
    ValidateDocument("DevicePairingIssue", &json!(Request)).map_err(|_| Invalid())?;
    let ResponseValue = Operator
        .Json(
            &Operation::IssueDevicePairing.Endpoint(&[])?,
            Some(json!(Request)),
            None,
            None,
        )
        .await?;
    ValidateDocument("DevicePairingIssued", &ResponseValue).map_err(|_| Invalid())?;
    let Grant: DevicePairingIssued =
        serde_json::from_value(ResponseValue).map_err(|_| Invalid())?;
    if Grant.Target != Request {
        return Err(Invalid());
    }
    if let Err(Error) = Save(File, Path, &Grant) {
        // Do not leave a grant live if the destination changed while issuing.
        if Revoke(Operator, &Grant.PairingId).await.is_err() {
            let mut Fault = Failure::New(
                "Device.PairingCleanup",
                "The grant could not be saved or revoked",
            );
            Fault.Params = Box::new(json!({"PairingId":Grant.PairingId}));
            return Err(Fault);
        }
        return Err(Error);
    }
    Ok(Issued {
        PairingId: Grant.PairingId,
        HostId: Grant.HostId,
        Target: Grant.Target,
        ExpiresAt: Grant.ExpiresAt,
    })
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn AFileThatAppearsDuringIssueIsNeverReplaced() {
        let Dir = tempfile::tempdir().unwrap();
        let Path = Dir.path().join("pairing");
        let File = Prepare(&Path).unwrap();
        std::fs::write(&Path, b"existing").unwrap();
        let Grant = DevicePairingIssued {
            PairingId: "token".into(),
            HostId: "host".into(),
            ExpiresAt: "soon".into(),
            Credential: "secret-value".into(),
            Target: DevicePairingIssue {
                Purpose: DevicePairingPurpose::New,
                Rejoin: None,
            },
        };
        let Error = Save(File, &Path, &Grant).unwrap_err();
        assert!(!format!("{Error:?}").contains("secret-value"));
        assert_eq!(std::fs::read(&Path).unwrap(), b"existing");
        assert!(Prepare(&Path).is_err());
    }
}
