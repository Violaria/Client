//! The programs an operator registers on this device, as the CLI does it.
//! The test runs again in a child process whose state directory is a
//! temporary one.
use ArmillaryClientCore::{Device, DeviceCapabilities};
use ArmillaryProtocol::DevicePlatform;

/// Marks the child process that runs the test in its own state directory.
const Child: &str = "ARMILLARY_DEVICE_PROGRAMS_CHILD";

#[test]
fn RegisteredProgramsKeepTheirDigestAndChangeTheReport() {
    if std::env::var_os(Child).is_none() {
        let State = tempfile::tempdir().unwrap();
        let Status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "RegisteredProgramsKeepTheirDigestAndChangeTheReport",
                "--exact",
                "--nocapture",
            ])
            .env(Child, "1")
            .env("XDG_STATE_HOME", State.path())
            .status()
            .unwrap();
        assert!(Status.success());
        return;
    }
    let Files = tempfile::tempdir().unwrap();
    let Infer = Files.path().join("infer");
    std::fs::write(&Infer, "#!/bin/sh\necho one\n").unwrap();
    let Python = Files.path().join("python3.12");
    std::fs::write(&Python, "interpreter").unwrap();

    assert!(Device::Programs().unwrap().is_empty());
    let Empty = DeviceCapabilities::ReportDigest(&DeviceCapabilities::Report(
        DevicePlatform::Linux,
        Device::Programs().unwrap(),
        Device::ShellAccess().unwrap(),
    ));

    let Registered = Device::Register("infer", Infer.to_str().unwrap()).unwrap();
    assert_eq!(Registered.Name, "infer");
    assert_eq!(
        Registered.Path,
        std::fs::canonicalize(&Infer).unwrap().to_string_lossy()
    );
    assert_eq!(
        Registered.Sha256,
        ArmillaryClientCore::Project::FolderWorkspace::Remote::ProgramDigest(&Infer).unwrap()
    );
    assert!(!Registered.Interpreter);
    let Interpreter = Device::Register("python", Python.to_str().unwrap()).unwrap();
    assert!(Interpreter.Interpreter);
    // Listed by name.
    let Listed = Device::Programs().unwrap();
    assert_eq!(
        Listed
            .iter()
            .map(|Program| &Program.Name[..])
            .collect::<Vec<_>>(),
        ["infer", "python"]
    );
    let Report = || {
        DeviceCapabilities::Report(
            DevicePlatform::Linux,
            Device::Programs().unwrap(),
            Device::ShellAccess().unwrap(),
        )
    };
    let Digest = DeviceCapabilities::ReportDigest(&Report());
    assert_ne!(Digest, Empty);
    assert_eq!(DeviceCapabilities::ReportDigest(&Report()), Digest);

    // The file changes and its operator registers it again under the same name.
    std::fs::write(&Infer, "#!/bin/sh\necho two\n").unwrap();
    let Replaced = Device::Register("infer", Infer.to_str().unwrap()).unwrap();
    assert_ne!(Replaced.Sha256, Registered.Sha256);
    let Programs = Device::Programs().unwrap();
    assert_eq!(Programs.len(), 2);
    assert_eq!(Programs[0], Replaced);
    let Rehashed = DeviceCapabilities::ReportDigest(&Report());
    assert_ne!(Rehashed, Digest);

    Device::SetShellAccess(true).unwrap();
    assert!(Device::ShellAccess().unwrap());
    let Opened = Report();
    assert_eq!(Opened.ShellAccess, Some(true));
    assert_ne!(DeviceCapabilities::ReportDigest(&Opened), Rehashed);
    Device::SetShellAccess(false).unwrap();
    assert_eq!(DeviceCapabilities::ReportDigest(&Report()), Rehashed);

    assert!(Device::Unregister("python").unwrap());
    assert!(!Device::Unregister("python").unwrap());
    assert_eq!(Device::Programs().unwrap(), [Replaced]);
    assert!(Device::Unregister("infer").unwrap());
    assert_eq!(DeviceCapabilities::ReportDigest(&Report()), Empty);

    let Missing =
        Device::Register("absent", Files.path().join("absent").to_str().unwrap()).unwrap_err();
    assert_eq!(Missing.Code, "Execution.NotFound");
    let Folder = Device::Register("folder", Files.path().to_str().unwrap()).unwrap_err();
    assert_eq!(Folder.Code, "Execution.NotFound");
}
