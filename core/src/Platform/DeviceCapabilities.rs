//! What this device reports about itself: its processors, memory, GPUs,
//! disks and network adapters, and the programs its operator registered for
//! remote commands. An item this device cannot find out is absent.
use ArmillaryProtocol::{
    DeviceAdapter, DeviceAdapterKind, DeviceCapabilities, DeviceDisk, DeviceDiskKind, DeviceGpu,
    DevicePlatform, DeviceProcessor, DeviceProgram,
};
use sha2::Digest;
use std::{collections::BTreeMap, process::Command, sync::OnceLock, time::Duration};

/// How long a probing command may take.
const ProbeTime: Duration = Duration::from_secs(10);
const GpuCount: usize = 16;
const ProcessorCount: usize = 16;
const AdapterCount: usize = 16;
const AddressCount: usize = 16;
const DiskCount: usize = 32;
const TextBytes: usize = 128;

/// What does not change while this process runs.
#[derive(Clone)]
struct Hardware {
    Shell: Option<String>,
    Cpus: Option<u64>,
    Processors: Vec<DeviceProcessor>,
    MemoryBytes: Option<u64>,
    Gpus: Vec<DeviceGpu>,
    Disks: Vec<DeviceDisk>,
    /// The adapters of a system whose listing is slow to ask for.
    Adapters: Option<Vec<DeviceAdapter>>,
}
static Probed: OnceLock<Hardware> = OnceLock::new();

/// The output of a command that ended well within `ProbeTime`.
fn Output(Program: &str, Arguments: &[&str]) -> Option<String> {
    let mut Child = Command::new(Program)
        .args(Arguments)
        .env("LC_ALL", "C")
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
/// The output of a PowerShell command, in UTF-8.
fn PowerShell(Script: &str) -> Option<String> {
    let Script = format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; {Script}");
    Output("powershell", &["-NoProfile", "-Command", &Script])
}
/// Text trimmed, its runs of spaces made one and its length bounded.
fn Clip(Text: &str) -> String {
    Text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(TextBytes)
        .collect()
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
        PowerShell("(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory")?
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

/// The processors `lscpu` describes, one per socket. A system of more than
/// one kind of core has one section per kind, each starting at its model.
pub fn ProcessorsOfLscpu(Text: &str) -> Vec<DeviceProcessor> {
    let mut Sections: Vec<BTreeMap<String, String>> = vec![];
    for Line in Text.lines() {
        let Some((Key, Value)) = Line.split_once(':') else {
            continue;
        };
        let (Key, Value) = (Key.trim(), Value.trim());
        if Key == "Model name" {
            Sections.push(BTreeMap::new());
        }
        if let Some(Section) = Sections.last_mut() {
            Section.entry(Key.into()).or_insert_with(|| Value.into());
        }
    }
    let mut Found = vec![];
    for Section in Sections {
        let Number = |Key: &str| Section.get(Key).and_then(|Value| Value.parse::<u64>().ok());
        let Model = Clip(&Section["Model name"]);
        if Model.is_empty() || Model == "-" {
            continue;
        }
        let Sockets = Number("Socket(s)")
            .or_else(|| Number("Cluster(s)"))
            .unwrap_or(1);
        let Cores = Number("Core(s) per socket").or_else(|| Number("Core(s) per cluster"));
        let Threads = Cores
            .zip(Number("Thread(s) per core"))
            .map(|(Cores, Each)| Cores * Each);
        for _ in 0..Sockets.clamp(1, ProcessorCount as u64) {
            Found.push(DeviceProcessor {
                Model: Model.clone(),
                Cores,
                Threads,
            });
        }
    }
    Found.truncate(ProcessorCount);
    Found
}

/// The processor in each socket.
fn Processors() -> Vec<DeviceProcessor> {
    if cfg!(target_os = "linux") {
        Output("lscpu", &[])
            .map(|Text| ProcessorsOfLscpu(&Text))
            .unwrap_or_default()
    } else if cfg!(windows) {
        PowerShell(
            "Get-CimInstance Win32_Processor | ForEach-Object { \"$($_.Name)`t$($_.NumberOfCores)`t$($_.NumberOfLogicalProcessors)\" }",
        )
        .unwrap_or_default()
        .lines()
        .filter_map(|Line| {
            let mut Fields = Line.split('\t');
            let Model = Clip(Fields.next()?);
            (!Model.is_empty()).then(|| DeviceProcessor {
                Model,
                Cores: Fields.next().and_then(|Value| Value.trim().parse().ok()),
                Threads: Fields.next().and_then(|Value| Value.trim().parse().ok()),
            })
        })
        .take(ProcessorCount)
        .collect()
    } else if cfg!(target_os = "macos") {
        let Read = |Name: &str| Output("sysctl", &["-n", Name]).map(|Text| Text.trim().to_owned());
        Read("machdep.cpu.brand_string")
            .map(|Model| Clip(&Model))
            .filter(|Model| !Model.is_empty())
            .map(|Model| {
                vec![DeviceProcessor {
                    Model,
                    Cores: Read("hw.physicalcpu").and_then(|Value| Value.parse().ok()),
                    Threads: Read("hw.logicalcpu").and_then(|Value| Value.parse().ok()),
                }]
            })
            .unwrap_or_default()
    } else {
        vec![]
    }
}

/// The disks `lsblk -J -b -d -o NAME,MODEL,SIZE,ROTA,TRAN,TYPE` lists, but
/// loop devices, RAM disks and empty card readers.
pub fn DisksOfLsblk(Text: &str) -> Vec<DeviceDisk> {
    let Listed: serde_json::Value = serde_json::from_str(Text).unwrap_or_default();
    Listed["blockdevices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|Device| Device["type"] == "disk")
        .filter_map(|Device| {
            let Name = Device["name"].as_str()?;
            let Bytes = Device["size"]
                .as_u64()
                .or_else(|| Device["size"].as_str()?.parse().ok())?;
            if Bytes == 0 || Name.starts_with("zram") || Name.starts_with("ram") {
                return None;
            }
            let Model = Device["model"]
                .as_str()
                .map(Clip)
                .filter(|Model| !Model.is_empty());
            let Rotates = Device["rota"]
                .as_bool()
                .unwrap_or_else(|| Device["rota"] == "1" || Device["rota"] == 1);
            let Kind = match Device["tran"].as_str() {
                Some("usb") => DeviceDiskKind::Usb,
                Some("nvme") => DeviceDiskKind::Nvme,
                _ if Rotates => DeviceDiskKind::Hdd,
                _ if Name.starts_with("nvme") => DeviceDiskKind::Nvme,
                _ => DeviceDiskKind::Ssd,
            };
            Some(DeviceDisk {
                Model: Model.unwrap_or_else(|| Name.to_owned()),
                Bytes: Some(Bytes),
                Kind: Some(Kind),
            })
        })
        .take(DiskCount)
        .collect()
}

fn Disks() -> Vec<DeviceDisk> {
    if cfg!(target_os = "linux") {
        Output(
            "lsblk",
            &["-J", "-b", "-d", "-o", "NAME,MODEL,SIZE,ROTA,TRAN,TYPE"],
        )
        .map(|Text| DisksOfLsblk(&Text))
        .unwrap_or_default()
    } else if cfg!(windows) {
        PowerShell(
            "Get-PhysicalDisk | ForEach-Object { \"$($_.FriendlyName)`t$($_.Size)`t$($_.MediaType)`t$($_.BusType)\" }",
        )
        .unwrap_or_default()
        .lines()
        .filter_map(|Line| {
            let Fields: Vec<&str> = Line.split('\t').map(str::trim).collect();
            let [Model, Bytes, Media, Bus] = Fields[..] else {
                return None;
            };
            let Bytes: u64 = Bytes.parse().ok().filter(|Bytes| *Bytes > 0)?;
            let Model = Clip(Model);
            let Kind = match (Bus, Media) {
                ("USB", _) => Some(DeviceDiskKind::Usb),
                ("NVMe", _) => Some(DeviceDiskKind::Nvme),
                (_, "HDD") => Some(DeviceDiskKind::Hdd),
                (_, "SSD") => Some(DeviceDiskKind::Ssd),
                _ => None,
            };
            (!Model.is_empty()).then_some(DeviceDisk {
                Model,
                Bytes: Some(Bytes),
                Kind,
            })
        })
        .take(DiskCount)
        .collect()
    } else {
        vec![]
    }
}

/// The physical adapters of a Linux system that are up, from `/sys/class/net`.
fn LinuxAdapters() -> Vec<DeviceAdapter> {
    let Ok(Entries) = std::fs::read_dir("/sys/class/net") else {
        return vec![];
    };
    let mut Found: Vec<DeviceAdapter> = Entries
        .flatten()
        .filter_map(|Entry| {
            let Path = Entry.path();
            let Read = |Name: &str| {
                std::fs::read_to_string(Path.join(Name))
                    .map(|Text| Text.trim().to_owned())
                    .ok()
            };
            if !Path.join("device").exists() || Read("operstate").as_deref() != Some("up") {
                return None;
            }
            let Wireless = Path.join("wireless").exists() || Path.join("phy80211").exists();
            Some(DeviceAdapter {
                Name: Clip(&Entry.file_name().to_string_lossy()),
                Model: None,
                Kind: Some(if Wireless {
                    DeviceAdapterKind::Wireless
                } else {
                    DeviceAdapterKind::Wired
                }),
                SpeedMbps: Read("speed")
                    .and_then(|Speed| Speed.parse::<i64>().ok())
                    .filter(|Speed| *Speed > 0)
                    .map(|Speed| Speed as u64),
                Addresses: vec![],
            })
        })
        .collect();
    Found.sort_by(|Left, Right| Left.Name.cmp(&Right.Name));
    Found.truncate(AdapterCount);
    Found
}

/// The physical adapters of a Windows system that are up.
fn WindowsAdapters() -> Vec<DeviceAdapter> {
    PowerShell(
        "Get-NetAdapter -Physical | Where-Object Status -eq 'Up' | ForEach-Object { \"$($_.Name)`t$($_.InterfaceDescription)`t$($_.ReceiveLinkSpeed)`t$($_.NdisPhysicalMedium)\" }",
    )
    .unwrap_or_default()
    .lines()
    .filter_map(|Line| {
        let Fields: Vec<&str> = Line.split('\t').map(str::trim).collect();
        let [Name, Model, Speed, Medium] = Fields[..] else {
            return None;
        };
        let Name = Clip(Name);
        let Model = Clip(Model);
        (!Name.is_empty()).then(|| DeviceAdapter {
            Name,
            Model: (!Model.is_empty()).then_some(Model),
            // NdisPhysicalMedium 9 is 802.11.
            Kind: Some(if Medium == "9" {
                DeviceAdapterKind::Wireless
            } else {
                DeviceAdapterKind::Wired
            }),
            SpeedMbps: Speed
                .parse::<u64>()
                .ok()
                .filter(|Speed| *Speed > 0)
                .map(|Speed| Speed / 1_000_000),
            Addresses: vec![],
        })
    })
    .take(AdapterCount)
    .collect()
}

/// The adapters with the addresses they have now.
fn Adapters(Listed: Option<&Vec<DeviceAdapter>>) -> Vec<DeviceAdapter> {
    let mut Adapters = match Listed {
        Some(Listed) => Listed.clone(),
        None if cfg!(target_os = "linux") => LinuxAdapters(),
        None => vec![],
    };
    let mut Addresses: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for Interface in if_addrs::get_if_addrs().unwrap_or_default() {
        let Address = Interface.ip();
        let Shown = match Address {
            std::net::IpAddr::V4(Address) => {
                !Address.is_loopback() && !Address.is_link_local() && !Address.is_unspecified()
            }
            std::net::IpAddr::V6(Address) => {
                !Address.is_loopback()
                    && (Address.segments()[0] & 0xffc0) != 0xfe80
                    && !Address.is_unspecified()
            }
        };
        if Shown {
            Addresses
                .entry(Interface.name.clone())
                .or_default()
                .push(Address.to_string());
        }
    }
    for Adapter in &mut Adapters {
        let mut Found = Addresses.remove(&Adapter.Name).unwrap_or_default();
        // IPv4 first, then IPv6, each in the order the system gave.
        Found.sort_by_key(|Address| Address.contains(':'));
        Found.truncate(AddressCount);
        Adapter.Addresses = Found;
    }
    Adapters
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
        Processors: Processors(),
        MemoryBytes: Memory(),
        Gpus: Gpus(),
        Disks: Disks(),
        Adapters: cfg!(windows).then(WindowsAdapters),
    }
}

/// The report of this device with the programs its operator registered.
/// The hardware is probed once per process, and this blocks the first time;
/// the adapters' addresses are read each time.
pub fn Report(
    Platform: DevicePlatform,
    Programs: Vec<DeviceProgram>,
    ShellAccess: bool,
) -> DeviceCapabilities {
    let Hardware = Probed.get_or_init(Probe).clone();
    let Adapters = Adapters(Hardware.Adapters.as_ref());
    DeviceCapabilities {
        Platform,
        Shell: Hardware.Shell,
        Cpus: Hardware.Cpus,
        Processors: (!Hardware.Processors.is_empty()).then_some(Hardware.Processors),
        MemoryBytes: Hardware.MemoryBytes,
        Memory: None,
        Gpus: Hardware.Gpus,
        Adapters: (!Adapters.is_empty()).then_some(Adapters),
        Disks: (!Hardware.Disks.is_empty()).then_some(Hardware.Disks),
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
    fn EverySocketIsOneProcessor() {
        let Text = "CPU(s):                                  128\nModel name:                              INTEL(R) XEON(R) GOLD 6530\nThread(s) per core:                      2\nCore(s) per socket:                      32\nSocket(s):                               2\n";
        let Found = ProcessorsOfLscpu(Text);
        assert_eq!(Found.len(), 2);
        assert_eq!(Found[0].Model, "INTEL(R) XEON(R) GOLD 6530");
        assert_eq!(Found[0].Cores, Some(32));
        assert_eq!(Found[0].Threads, Some(64));
    }

    #[test]
    fn AnArmClusterIsOneProcessor() {
        let Text = "CPU(s): 4\nModel name: Cortex-A72\nThread(s) per core: 1\nCore(s) per cluster: 4\nSocket(s): -\nCluster(s): 1\n";
        let Found = ProcessorsOfLscpu(Text);
        assert_eq!(Found.len(), 1);
        assert_eq!(Found[0].Cores, Some(4));
        assert_eq!(Found[0].Threads, Some(4));
    }

    #[test]
    fn DisksLeaveOutLoopsRamDisksAndEmptyReaders() {
        let Text = r#"{"blockdevices":[
            {"name":"loop0","model":null,"size":4096,"rota":false,"tran":null,"type":"loop"},
            {"name":"sda","model":"ST8000NM0016-1U3","size":8001563222016,"rota":true,"tran":"sata","type":"disk"},
            {"name":"nvme0n1","model":"ZHITAI  TiPlus7100 4TB","size":4096805658624,"rota":false,"tran":"nvme","type":"disk"},
            {"name":"sdb","model":"Forty","size":500107862016,"rota":false,"tran":"usb","type":"disk"},
            {"name":"sdc","model":"MassStorageClass","size":0,"rota":false,"tran":"usb","type":"disk"},
            {"name":"zram0","model":null,"size":2147483648,"rota":false,"tran":null,"type":"disk"},
            {"name":"vda","model":null,"size":"1000","rota":"0","tran":null,"type":"disk"}
        ]}"#;
        let Found = DisksOfLsblk(Text);
        let Kinds: Vec<_> = Found
            .iter()
            .map(|Disk| (Disk.Model.as_str(), Disk.Kind.clone()))
            .collect();
        assert_eq!(
            Kinds,
            [
                ("ST8000NM0016-1U3", Some(DeviceDiskKind::Hdd)),
                ("ZHITAI TiPlus7100 4TB", Some(DeviceDiskKind::Nvme)),
                ("Forty", Some(DeviceDiskKind::Usb)),
                ("vda", Some(DeviceDiskKind::Ssd)),
            ]
        );
        assert_eq!(Found[0].Bytes, Some(8001563222016));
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
        assert_eq!(First.Processors, Second.Processors);
        assert_eq!(First.Disks, Second.Disks);
        if cfg!(target_os = "linux") {
            assert!(First.Processors.is_some());
        }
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
