//! What this device reports about itself: its processors, memory, GPUs and
//! networks, and the programs its operator registered for remote commands.
//! An item this device cannot find out is absent.
use ArmillaryProtocol::{
    DeviceCapabilities, DeviceGpu, DeviceNetwork, DevicePlatform, DeviceProgram,
};
use sha2::Digest;
use std::{process::Command, sync::OnceLock, time::Duration};

/// How long a probing command may take.
const ProbeTime: Duration = Duration::from_secs(10);
const GpuCount: usize = 16;
const NetworkCount: usize = 32;
const TextBytes: usize = 128;

/// What does not change while this process runs.
#[derive(Clone)]
struct Hardware {
    Shell: Option<String>,
    Cpus: Option<u64>,
    MemoryBytes: Option<u64>,
    Gpus: Vec<DeviceGpu>,
    Networks: Vec<DeviceNetwork>,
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

/// The addresses of the network interfaces, except loopback.
fn Networks() -> Vec<DeviceNetwork> {
    if !cfg!(target_os = "linux") {
        return vec![];
    }
    let Some(Listed) = Output("ip", &["-j", "addr"]) else {
        return vec![];
    };
    let Interfaces: Vec<serde_json::Value> = serde_json::from_str(&Listed).unwrap_or_default();
    Interfaces
        .iter()
        .filter(|Interface| {
            !Interface["flags"]
                .as_array()
                .is_some_and(|Flags| Flags.iter().any(|Flag| Flag == "LOOPBACK"))
        })
        .flat_map(|Interface| {
            let Name = Clip(Interface["ifname"].as_str().unwrap_or_default());
            Interface["addr_info"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|Address| Address["scope"] != "link")
                .filter_map(move |Address| {
                    let Local = Address["local"].as_str()?;
                    let Prefix = Address["prefixlen"].as_u64()?;
                    (!Name.is_empty()).then(|| DeviceNetwork {
                        Name: Name.clone(),
                        Address: Clip(&format!("{Local}/{Prefix}")),
                    })
                })
        })
        .take(NetworkCount)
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
        Networks: Networks(),
    }
}

/// The report of this device with `programs`. The hardware is probed once
/// per process; this blocks the first time.
pub fn Report(Platform: DevicePlatform, Programs: Vec<DeviceProgram>) -> DeviceCapabilities {
    let Hardware = Probed.get_or_init(Probe).clone();
    DeviceCapabilities {
        Platform,
        Shell: Hardware.Shell,
        Cpus: Hardware.Cpus,
        MemoryBytes: Hardware.MemoryBytes,
        Gpus: Hardware.Gpus,
        Programs,
        Networks: Hardware.Networks,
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
