use crate::{
    Project::FolderWorkspace::Folder,
    Transport::{Failure, Result},
};
use ArmillaryProtocol::DevicePlatform;
use std::path::Path;
fn Fault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("File.State", Error.to_string())
}
/// The path of the directory this process was started in, unless that is the
/// home directory, the root of a file system or inside the Windows directory.
pub fn CurrentFolder() -> Result<Option<String>> {
    let Current = std::env::current_dir().map_err(Fault)?;
    let Path = Folder::Open(&Current).map_err(Fault)?.Path();
    let Home = ["HOME", "USERPROFILE"].into_iter().any(|Name| {
        std::env::var_os(Name)
            .and_then(|Home| Folder::Open(Path::new(&Home)).ok())
            .is_some_and(|Home| Home.Path() == Path)
    });
    let Root = Path::new(&Path).parent().is_none();
    let System = cfg!(windows)
        && std::env::var_os("SystemRoot")
            .and_then(|System| Folder::Open(Path::new(&System)).ok())
            .is_some_and(|System| Path::new(&Path).starts_with(System.Path()));
    Ok((!Home && !Root && !System).then_some(Path))
}
/// The host name of this device, as its first name on a Host.
pub(crate) fn Name() -> String {
    let Usable = |Name: String| Some(Name.trim().to_owned()).filter(|Name| !Name.is_empty());
    let Named = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok().and_then(Usable)
    } else {
        std::fs::read_to_string("/etc/hostname")
            .ok()
            .and_then(Usable)
            .or_else(|| std::env::var("HOSTNAME").ok().and_then(Usable))
            .or_else(|| {
                std::process::Command::new("hostname")
                    .output()
                    .ok()
                    .filter(|Output| Output.status.success())
                    .and_then(|Output| Usable(String::from_utf8_lossy(&Output.stdout).into()))
            })
    };
    match Named {
        Some(Explicit) => Explicit,
        // Unnamed devices receive a display label.
        None => "Device".into(),
    }
}
pub(crate) const Platform: DevicePlatform = if cfg!(windows) {
    DevicePlatform::Windows
} else if cfg!(target_os = "macos") {
    DevicePlatform::Macos
} else {
    DevicePlatform::Linux
};
