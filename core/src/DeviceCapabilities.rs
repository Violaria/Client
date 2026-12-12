//! What this device reports about itself: its processors, memory and GPUs,
//! the programs its operator registered for remote commands and the
//! networks registered for direct transfers.
//! An item this device cannot find out is absent.
use ArmillaryProtocol::{DeviceCapabilities, DeviceGpu, DevicePlatform, DeviceProgram};
use sha2::Digest;
use std::{process::Command, sync::OnceLock, time::Duration};

/// How long a probing command may take.
const ProbeTime: Duration = Duration::from_secs(10);
const GpuCount: usize = 16;
const TextBytes: usize = 128;

/// What does not change while this process runs.
#[derive(Clone)]
struct Hardware {
    Shell: Option<String>,
    Cpus: Option<u64>,
    MemoryBytes: Option<u64>,
    Gpus: Vec<DeviceGpu>,
}
static Probed: OnceLock<Hardware> = OnceLock::new();

/// The output of a command that ended well within `ProbeTime`.
fn Output(Program: &str, Arguments: &[&str]) -> Option<String> {
    let mut Child = Command::new(Program)
        .args(Arguments)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let Start = std::time::Instant::now();
    loop {
        match Child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Start.elapsed() < ProbeTime => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = Child.kill();
                let _ = Child.wait();
                return None;
            }
        }
    }
    let Done = Child.wait_with_output().ok()?;
    Done.status
        .success()
        .then(|| String::from_utf8_lossy(&Done.stdout).into_owned())
}
fn Clip(Text: &str) -> String {
    Text.trim().chars().take(TextBytes).collect()
}

fn Memory() -> Option<u64> {
    if cfg!(target_os = "linux") {
        let Info = std::fs::read_to_string("/proc/meminfo").ok()?;
        let Line = Info.lines().find(|Line| Line.starts_with("MemTotal:"))?;
        let Kilobytes: u64 = Line.split_whitespace().nth(1)?.parse().ok()?;
        Some(Kilobytes * 1024)
    } else if cfg!(target_os = "macos") {
        Output("sysctl", &["-n", "hw.memsize"])?.trim().parse().ok()
    } else if cfg!(windows) {
        Output(
            "powershell",
            &[
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory",
            ],
        )?
        .trim()
        .parse()
        .ok()
    } else {
        None
    }
}

/// NVIDIA GPUs, by their driver's tool: the model and memory in MiB.
fn Gpus() -> Vec<DeviceGpu> {
    let Listed = Output(
        "nvidia-smi",
        &[
            "--query-gpu=name,memory.total",
            "--format=csv,noheader,nounits",
        ],
    )
    .unwrap_or_default();
    Listed
        .lines()
        .filter_map(|Line| {
            let (Model, Memory) = Line.rsplit_once(',')?;
            let Model = Clip(Model);
            (!Model.is_empty()).then(|| DeviceGpu {
                Model,
                MemoryBytes: Memory
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .map(|Mebibytes| Mebibytes * 1024 * 1024),
            })
        })
        .take(GpuCount)
        .collect()
}

fn Shell() -> Option<String> {
    let Named = if cfg!(windows) {
        Some("powershell".into())
    } else {
        std::env::var("SHELL").ok()
    };
    Named
        .map(|Shell| Clip(&Shell))
        .filter(|Shell| !Shell.is_empty())
}

fn Probe() -> Hardware {
    Hardware {
        Shell: Shell(),
        Cpus: std::thread::available_parallelism()
            .ok()
            .map(|Count| Count.get() as u64),
        MemoryBytes: Memory(),
        Gpus: Gpus(),
    }
}

/// The report of this device with the programs its operator registered.
/// The hardware is probed once per process; this blocks the first time.
pub fn Report(
    Platform: DevicePlatform,
    Programs: Vec<DeviceProgram>,
    ShellAccess: bool,
) -> DeviceCapabilities {
    let Hardware = Probed.get_or_init(Probe).clone();
    DeviceCapabilities {
        Platform,
        Shell: Hardware.Shell,
        Cpus: Hardware.Cpus,
        MemoryBytes: Hardware.MemoryBytes,
        Gpus: Hardware.Gpus,
        Programs,
        ShellAccess: Some(ShellAccess),
    }
}

/// The SHA-256 of a report.
pub fn ReportDigest(Report: &DeviceCapabilities) -> String {
    format!(
        "{:x}",
        sha2::Sha256::digest(serde_json::to_vec(Report).unwrap_or_default())
    )
}

/// Whether a program runs code it is given, by the name of its file.
pub fn Interprets(Path: &std::path::Path) -> bool {
    let Stem = Path
        .file_stem()
        .map(|Stem| Stem.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let Base = Stem.trim_end_matches(|C: char| C.is_ascii_digit() || C == '.');
    [
        "sh",
        "bash",
        "dash",
        "zsh",
        "fish",
        "ksh",
        "csh",
        "tcsh",
        "cmd",
        "powershell",
        "pwsh",
        "python",
        "pypy",
        "node",
        "deno",
        "bun",
        "perl",
        "ruby",
        "php",
        "lua",
        "luajit",
        "julia",
        "rscript",
        "r",
        "tclsh",
        "wish",
        "osascript",
        "env",
    ]
    .contains(&Base)
}

#[cfg(test)]
mod Tests {
    use super::*;

    fn Program(Name: &str, Sha256: &str) -> DeviceProgram {
        DeviceProgram {
            Name: Name.into(),
            Path: format!("/opt/{Name}"),
            Sha256: Sha256.into(),
            Interpreter: false,
        }
    }

    #[test]
    fn TheSameReportKeepsItsDigest() {
        let Programs = vec![Program("infer", "aa"), Program("train", "bb")];
        let First = Report(DevicePlatform::Linux, Programs.clone(), false);
        let Second = Report(DevicePlatform::Linux, Programs, false);
        assert_eq!(First, Second);
        assert_eq!(ReportDigest(&First), ReportDigest(&Second));
        assert_eq!(ReportDigest(&First).len(), 64);
        assert!(
            ReportDigest(&First)
                .chars()
                .all(|Each| Each.is_ascii_hexdigit())
        );
    }

    #[test]
    fn AChangedProgramChangesTheDigest() {
        let Before = Report(DevicePlatform::Linux, vec![Program("infer", "aa")], false);
        let Digest = ReportDigest(&Before);
        let Rehashed = Report(DevicePlatform::Linux, vec![Program("infer", "ab")], false);
        let Added = Report(
            DevicePlatform::Linux,
            vec![Program("infer", "aa"), Program("train", "bb")],
            false,
        );
        let Removed = Report(DevicePlatform::Linux, Vec::new(), false);
        let mut Moved = Program("infer", "aa");
        Moved.Path = "/usr/local/bin/infer".into();
        let Moved = Report(DevicePlatform::Linux, vec![Moved], false);
        let mut Interpreted = Program("infer", "aa");
        Interpreted.Interpreter = true;
        let Interpreted = Report(DevicePlatform::Linux, vec![Interpreted], false);
        for Changed in [&Rehashed, &Added, &Removed, &Moved, &Interpreted] {
            assert_ne!(ReportDigest(Changed), Digest, "{Changed:?}");
        }
    }

    #[test]
    fn ShellAccessEntersTheReportAndItsDigest() {
        let Closed = Report(DevicePlatform::Linux, Vec::new(), false);
        let Open = Report(DevicePlatform::Linux, Vec::new(), true);
        assert_eq!(Closed.ShellAccess, Some(false));
        assert_eq!(Open.ShellAccess, Some(true));
        assert_eq!(serde_json::to_value(&Open).unwrap()["ShellAccess"], true);
        assert_eq!(serde_json::to_value(&Closed).unwrap()["ShellAccess"], false);
        assert_ne!(ReportDigest(&Closed), ReportDigest(&Open));
    }

    #[test]
    fn ProbedHardwareStaysTheSameWithinTheProcess() {
        let First = Report(DevicePlatform::Linux, Vec::new(), false);
        let Second = Report(DevicePlatform::Linux, Vec::new(), false);
        assert_eq!(First.Cpus, Second.Cpus);
        assert_eq!(First.MemoryBytes, Second.MemoryBytes);
        assert_eq!(First.Gpus, Second.Gpus);
        assert_eq!(First.Shell, Second.Shell);
        assert!(First.Cpus.is_some_and(|Cpus| Cpus > 0));
        if cfg!(target_os = "linux") {
            assert!(First.MemoryBytes.is_some_and(|Bytes| Bytes > 0));
        }
        assert!(First.Gpus.len() <= GpuCount);
    }

    #[test]
    fn InterpretersAreKnownByTheNameOfTheirFile() {
        for Named in [
            "/bin/sh",
            "/usr/bin/bash",
            "/usr/bin/python3",
            "/usr/bin/python3.12",
            "C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe",
            "C:/Program Files/PowerShell/7/pwsh.exe",
            "/usr/bin/env",
            "/usr/local/bin/node",
            "/usr/bin/Rscript",
        ] {
            assert!(Interprets(std::path::Path::new(Named)), "{Named}");
        }
        for Named in [
            "/opt/models/infer",
            "/usr/bin/nvidia-smi",
            "/usr/bin/rsync",
            "/usr/bin/shred",
        ] {
            assert!(!Interprets(std::path::Path::new(Named)), "{Named}");
        }
    }
}
