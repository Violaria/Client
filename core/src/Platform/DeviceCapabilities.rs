//! What this device reports about itself: its processors, memory, GPUs,
//! disks and network adapters, and the programs its operator registered for
//! remote commands. An item this device cannot find out is absent.
use ArmillaryProtocol::{
    DeviceAdapter, DeviceAdapterKind, DeviceCapabilities, DeviceDisk, DeviceDiskKind, DeviceGpu,
    DeviceMemory, DeviceMemoryModule, DevicePlatform, DeviceProcessor, DeviceProgram, DeviceSystem,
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
    Memory: Option<DeviceMemory>,
    Gpus: Vec<DeviceGpu>,
    Disks: Vec<DeviceDisk>,
    /// The adapters of a system whose listing is slow to ask for.
    Adapters: Option<Vec<DeviceAdapter>>,
    System: Option<DeviceSystem>,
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
                if Child.kill().is_err() {
                    crate::Diagnostic(format_args!("Hardware probe cleanup failed"));
                }
                if Child.wait().is_err() {
                    crate::Diagnostic(format_args!("Hardware probe cleanup failed"));
                }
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

/// One installed memory module, as the firmware describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct MemoryModule {
    pub Kind: String,
    pub Module: Option<DeviceMemoryModule>,
    pub Bytes: u64,
    pub SpeedMts: Option<u64>,
}

/// The modules in `udevadm info -q property -p /sys/devices/virtual/dmi/id`,
/// leaving out empty slots and those of an unknown type.
pub fn ModulesOfUdev(Text: &str) -> Vec<MemoryModule> {
    let mut Slots: BTreeMap<u32, BTreeMap<&str, &str>> = BTreeMap::new();
    for Line in Text.lines() {
        let Some((Key, Value)) = Line.split_once('=') else {
            continue;
        };
        let Some(Rest) = Key.strip_prefix("MEMORY_DEVICE_") else {
            continue;
        };
        let Some((Slot, Field)) = Rest.split_once('_') else {
            continue;
        };
        let Ok(Slot) = Slot.parse() else {
            continue;
        };
        Slots.entry(Slot).or_default().insert(Field, Value.trim());
    }
    Slots
        .into_values()
        .filter(|Fields| Fields.get("PRESENT") != Some(&"0"))
        .filter_map(|Fields| {
            let Bytes: u64 = Fields
                .get("SIZE")?
                .parse()
                .ok()
                .filter(|Bytes| *Bytes > 0)?;
            let Kind = Clip(Fields.get("TYPE")?);
            if Kind.is_empty() || ["Unknown", "Other"].contains(&Kind.as_str()) {
                return None;
            }
            let Detail = Fields
                .get("TYPE_DETAIL")
                .map_or_else(Default::default, |Value| *Value);
            let Module = if Detail.contains("LRDIMM") {
                Some(DeviceMemoryModule::Lrdimm)
            } else if Detail.contains("Registered") {
                Some(DeviceMemoryModule::Rdimm)
            } else {
                match Fields.get("FORM_FACTOR").copied() {
                    Some("SODIMM") => Some(DeviceMemoryModule::SoDimm),
                    Some("DIMM") => Some(DeviceMemoryModule::Udimm),
                    _ => None,
                }
            };
            let Speed = |Field: &str| {
                Fields
                    .get(Field)
                    .and_then(|Speed| Speed.parse::<u64>().ok())
                    .filter(|Speed| *Speed > 0)
            };
            Some(MemoryModule {
                Kind,
                Module,
                Bytes,
                SpeedMts: Speed("CONFIGURED_SPEED_MTS").or_else(|| Speed("SPEED_MTS")),
            })
        })
        .collect()
}

/// The modules in lines of `Win32_PhysicalMemory`: SMBIOSMemoryType,
/// FormFactor, TypeDetail, ConfiguredClockSpeed, Speed and Capacity, by tabs.
pub fn ModulesOfWin32(Text: &str) -> Vec<MemoryModule> {
    Text.lines()
        .filter_map(|Line| {
            let Fields: Vec<u64> = Line
                .split('\t')
                .map(|Field| Field.trim().parse().unwrap_or(0))
                .collect();
            let [Type, Form, Detail, Configured, Speed, Bytes] = Fields[..] else {
                return None;
            };
            let Kind = match Type {
                20 => "DDR",
                21 => "DDR2",
                24 => "DDR3",
                26 => "DDR4",
                27 => "LPDDR",
                28 => "LPDDR2",
                29 => "LPDDR3",
                30 => "LPDDR4",
                34 => "DDR5",
                35 => "LPDDR5",
                _ => return None,
            };
            let Module = if Detail & (1 << 13) != 0 {
                Some(DeviceMemoryModule::Rdimm)
            } else {
                match Form {
                    12 => Some(DeviceMemoryModule::SoDimm),
                    8 => Some(DeviceMemoryModule::Udimm),
                    _ => None,
                }
            };
            (Bytes > 0).then(|| MemoryModule {
                Kind: Kind.to_owned(),
                Module,
                Bytes,
                SpeedMts: [Configured, Speed].into_iter().find(|Speed| *Speed > 0),
            })
        })
        .collect()
}

/// The memory of these modules: the generation, module type and speed of the
/// group holding the most memory, and how many modules there are in all.
pub fn MemoryOfModules(Modules: &[MemoryModule]) -> Option<DeviceMemory> {
    let mut Groups: Vec<(&MemoryModule, u64)> = vec![];
    for Module in Modules {
        let Same = |Group: &&mut (&MemoryModule, u64)| {
            Group.0.Kind == Module.Kind
                && Group.0.Module == Module.Module
                && Group.0.SpeedMts == Module.SpeedMts
        };
        match Groups.iter_mut().find(Same) {
            Some((_, Bytes)) => *Bytes += Module.Bytes,
            None => Groups.push((Module, Module.Bytes)),
        }
    }
    let (Largest, _) = Groups.into_iter().max_by_key(|(_, Bytes)| *Bytes)?;
    Some(DeviceMemory {
        Kind: Some(Largest.Kind.clone()),
        Module: Largest.Module.clone(),
        Modules: Some(Modules.len() as u64),
        SpeedMts: Largest.SpeedMts,
    })
}

fn MemoryModules() -> Option<DeviceMemory> {
    let Modules = if cfg!(target_os = "linux") {
        ModulesOfUdev(&Output(
            "udevadm",
            &[
                "info",
                "-q",
                "property",
                "-p",
                "/sys/devices/virtual/dmi/id",
            ],
        )?)
    } else if cfg!(windows) {
        ModulesOfWin32(&PowerShell(
            "Get-CimInstance Win32_PhysicalMemory | ForEach-Object { \"$($_.SMBIOSMemoryType)`t$($_.FormFactor)`t$($_.TypeDetail)`t$($_.ConfiguredClockSpeed)`t$($_.Speed)`t$($_.Capacity)\" }",
        )?)
    } else {
        return None;
    };
    MemoryOfModules(&Modules)
}

/// NVIDIA GPUs, by their driver's tool: the model and memory in MiB. Where
/// the tool cannot open the devices, as in a sandbox, the driver's own
/// description on Linux still names each model.
fn Gpus() -> Vec<DeviceGpu> {
    if let Some(Listed) = Output(
        "nvidia-smi",
        &[
            "--query-gpu=name,memory.total",
            "--format=csv,noheader,nounits",
        ],
    ) {
        let Listed = GpusOfSmi(&Listed);
        if !Listed.is_empty() {
            return Listed;
        }
    }
    if !cfg!(target_os = "linux") {
        return vec![];
    }
    let Ok(Entries) = std::fs::read_dir("/proc/driver/nvidia/gpus") else {
        return vec![];
    };
    let mut Described: Vec<String> = Entries
        .filter_map(|Entry| std::fs::read_to_string(Entry.ok()?.path().join("information")).ok())
        .collect();
    Described.sort();
    Described
        .iter()
        .filter_map(|Text| GpuOfInformation(Text))
        .take(GpuCount)
        .collect()
}

/// A GPU from the driver's description: its `Model:` line.
pub fn GpuOfInformation(Text: &str) -> Option<DeviceGpu> {
    let Model = Clip(Text.lines().find_map(|Line| Line.strip_prefix("Model:"))?);
    (!Model.is_empty()).then_some(DeviceGpu {
        Model,
        MemoryBytes: None,
    })
}

/// The GPUs `nvidia-smi` lists, one `name, memory` line each.
fn GpusOfSmi(Listed: &str) -> Vec<DeviceGpu> {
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
        // Single-socket systems may omit topology information.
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
        Output("lscpu", &[]).map_or_else(Default::default, |Text| ProcessorsOfLscpu(&Text))
    } else if cfg!(windows) {
        PowerShell(
            "Get-CimInstance Win32_Processor | ForEach-Object { \"$($_.Name)`t$($_.NumberOfCores)`t$($_.NumberOfLogicalProcessors)\" }",
        )
        .iter().flat_map(|Text| Text.lines())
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
            .map_or_else(Default::default, |Model| {
                vec![DeviceProcessor {
                    Model,
                    Cores: Read("hw.physicalcpu").and_then(|Value| Value.parse().ok()),
                    Threads: Read("hw.logicalcpu").and_then(|Value| Value.parse().ok()),
                }]
            })
    } else {
        vec![]
    }
}

/// The disks `lsblk -J -b -d -o NAME,MODEL,SIZE,ROTA,TRAN,TYPE` lists, but
/// loop devices, RAM disks and empty card readers.
pub fn DisksOfLsblk(Text: &str) -> Vec<DeviceDisk> {
    let Ok(Listed) = serde_json::from_str::<serde_json::Value>(Text) else {
        return vec![];
    };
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
            let Rotates = match Device["rota"].as_bool() {
                Some(Explicit) => Explicit,
                // lsblk can encode rotation as a boolean or a numeric flag.
                None => Device["rota"] == "1" || Device["rota"] == 1,
            };
            let Kind = match Device["tran"].as_str() {
                Some("usb") => DeviceDiskKind::Usb,
                Some("nvme") => DeviceDiskKind::Nvme,
                _ if Rotates => DeviceDiskKind::Hdd,
                _ if Name.starts_with("nvme") => DeviceDiskKind::Nvme,
                _ => DeviceDiskKind::Ssd,
            };
            Some(DeviceDisk {
                Model: match Model {
                    Some(Explicit) => Explicit,
                    // Use the device name when no model was reported.
                    None => Name.to_owned(),
                },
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
        .map_or_else(Default::default, |Text| DisksOfLsblk(&Text))
    } else if cfg!(windows) {
        PowerShell(
            "Get-PhysicalDisk | ForEach-Object { \"$($_.FriendlyName)`t$($_.Size)`t$($_.MediaType)`t$($_.BusType)\" }",
        )
        .iter().flat_map(|Text| Text.lines())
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
    .iter().flat_map(|Text| Text.lines())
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
    for Interface in if_addrs::get_if_addrs().into_iter().flatten() {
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
        let mut Found = std::mem::take(Addresses.entry(Adapter.Name.clone()).or_default());
        // IPv4 first, then IPv6, each in the order the system gave.
        Found.sort_by_key(|Address| Address.contains(':'));
        Found.truncate(AddressCount);
        Adapter.Addresses = Found;
    }
    Adapters
}

/// Text bounded to `limit` characters, or none when it is empty.
fn Bounded(Text: &str, Limit: usize) -> Option<String> {
    let Text = Text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!Text.is_empty()).then(|| Text.chars().take(Limit).collect())
}

/// The fields of an os-release file, such as `/etc/os-release`.
pub fn OsRelease(Text: &str) -> BTreeMap<String, String> {
    Text.lines()
        .filter_map(|Line| {
            let (Key, Value) = Line.trim().split_once('=')?;
            let Value = Value.trim();
            let Value = match Value
                .strip_prefix('"')
                .and_then(|Value| Value.strip_suffix('"'))
                .or_else(|| {
                    Value
                        .strip_prefix('\'')
                        .and_then(|Value| Value.strip_suffix('\''))
                }) {
                Some(Explicit) => Explicit,
                // Unquoted release fields are already plain text.
                None => Value,
            };
            (!Key.starts_with('#')).then(|| (Key.trim().to_owned(), Value.replace("\\\"", "\"")))
        })
        .collect()
}

/// What a Linux system leaves to name the system it is built on.
#[derive(Default)]
pub struct LinuxMarks {
    /// `/etc/dgx-release`, on NVIDIA DGX OS.
    pub Dgx: Option<String>,
    /// The output of `pveversion`, on Proxmox VE.
    pub Proxmox: Option<String>,
    /// Whether `/etc/rpi-issue` exists, on Raspberry Pi OS.
    pub RaspberryPi: bool,
    pub Kernel: Option<String>,
}

/// The system a Linux device runs, from its os-release and the marks of the
/// systems that os-release names by their base.
pub fn LinuxSystem(Release: &str, Marks: &LinuxMarks) -> DeviceSystem {
    let Fields = OsRelease(Release);
    let Field = |Key: &str| {
        Fields
            .get(Key)
            .map_or_else(Default::default, String::as_str)
    };
    let Id: String = Field("ID")
        .to_ascii_lowercase()
        .chars()
        .filter(|C| C.is_ascii_alphanumeric() || matches!(C, '.' | '_' | '-'))
        .take(32)
        .collect();
    let Id = if Id.starts_with(|C: char| C.is_ascii_alphanumeric()) {
        Id
    } else {
        "linux".to_owned()
    };
    let Name = match Id.as_str() {
        "debian" => "Debian".to_owned(),
        "rhel" => "Red Hat Enterprise Linux".to_owned(),
        _ => {
            let Named = Field("NAME").trim_end_matches(" GNU/Linux");
            if Named.is_empty() {
                "Linux".to_owned()
            } else {
                Named.to_owned()
            }
        }
    };
    // VERSION carries the code name in parentheses, as in 24.04.1 LTS (Noble Numbat).
    let Version = [
        Field("DEBIAN_VERSION_FULL"),
        Field("VERSION"),
        Field("VERSION_ID"),
    ]
    .into_iter()
    .map(|Version| {
        Version
            .split(" (")
            .next()
            .expect("split always yields at least one field")
            .trim()
    })
    .find(|Version| !Version.is_empty())
    .map(str::to_owned);
    let Major = Field("VERSION_ID");
    let Base = if Major.is_empty() {
        Name.clone()
    } else {
        format!("{Name} {Major}")
    };
    let mut System = DeviceSystem {
        Id,
        Name,
        Version,
        Build: None,
        Base: None,
        Kernel: Marks
            .Kernel
            .as_deref()
            .and_then(|Kernel| Bounded(Kernel, 128)),
    };
    if let Some(Dgx) = &Marks.Dgx {
        let Dgx = OsRelease(Dgx);
        let Field = |Key: &str| Dgx.get(Key).map_or_else(Default::default, String::as_str);
        System.Id = "dgx".into();
        System.Name = "DGX OS".into();
        System.Version = [Field("DGX_OTA_VERSION"), Field("DGX_SWBUILD_VERSION")]
            .into_iter()
            .find(|Version| !Version.is_empty())
            .map(str::to_owned);
        System.Base = Some(Base);
    } else if let Some(Proxmox) = &Marks.Proxmox {
        // pve-manager/8.2.4/faa83925c9641325 (running kernel: 6.8.8-2-pve)
        System.Id = "proxmox".into();
        System.Name = "Proxmox VE".into();
        System.Version = Proxmox
            .split_whitespace()
            .next()
            .and_then(|Manager| Manager.split('/').nth(1))
            .map(str::to_owned);
        System.Base = Some(Base);
    } else if Marks.RaspberryPi && System.Id == "debian" {
        let Code = Field("VERSION_CODENAME");
        let mut Letters = Code.chars();
        System.Id = "raspios".into();
        System.Name = "Raspberry Pi OS".into();
        System.Version = Letters
            .next()
            .map(|First| First.to_uppercase().chain(Letters).collect());
        System.Base = Some(Base);
    }
    System.Name = match Bounded(&System.Name, 64) {
        Some(Explicit) => Explicit,
        // The platform is known even without a distribution label.
        None => "Linux".into(),
    };
    System.Version = System.Version.and_then(|Version| Bounded(&Version, 64));
    System.Base = System.Base.and_then(|Base| Bounded(&Base, 64));
    System
}

/// The system a Windows device runs, from the tab-separated `ProductName`,
/// `DisplayVersion`, `CurrentBuild`, `UBR` and `InstallationType` of its
/// registry key `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`.
pub fn WindowsSystem(Text: &str) -> Option<DeviceSystem> {
    let mut Fields = Text.trim().split('\t').map(str::trim);
    let Product = Fields.next().filter(|Product| !Product.is_empty())?;
    // Older systems may omit trailing version fields.
    let mut Version = Fields.chain(std::iter::repeat(""));
    let [Display, Build, Revision, Kind] =
        std::array::from_fn(|_| Version.next().expect("padded fields"));
    // Windows 11 keeps the product name of Windows 10.
    let Name = if Build.parse::<u64>().is_ok_and(|Number| Number >= 22000)
        && Product.starts_with("Windows 10")
    {
        Product.replacen("Windows 10", "Windows 11", 1)
    } else {
        Product.to_owned()
    };
    let Server = Kind.starts_with("Server") || Name.starts_with("Windows Server");
    Some(DeviceSystem {
        Id: if Server { "windows-server" } else { "windows" }.into(),
        Name: Bounded(&Name, 64)?,
        Version: Bounded(Display, 64),
        Build: Bounded(
            &if Revision.is_empty() {
                Build.to_owned()
            } else {
                format!("{Build}.{Revision}")
            },
            64,
        ),
        Base: None,
        Kernel: None,
    })
}

/// The operating system this device runs.
fn System() -> Option<DeviceSystem> {
    if cfg!(target_os = "linux") {
        let Release = std::fs::read_to_string("/etc/os-release")
            .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
            .unwrap_or_default();
        let Marks = LinuxMarks {
            Dgx: std::fs::read_to_string("/etc/dgx-release").ok(),
            Proxmox: std::path::Path::new("/usr/bin/pveversion")
                .exists()
                .then(|| Output("pveversion", &[]))
                .flatten(),
            RaspberryPi: std::path::Path::new("/etc/rpi-issue").exists(),
            Kernel: std::fs::read_to_string("/proc/sys/kernel/osrelease").ok(),
        };
        Some(LinuxSystem(&Release, &Marks))
    } else if cfg!(windows) {
        WindowsSystem(&PowerShell(
            "$r=Get-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion'; \"$($r.ProductName)`t$($r.DisplayVersion)`t$($r.CurrentBuild)`t$($r.UBR)`t$($r.InstallationType)\"",
        )?)
    } else if cfg!(target_os = "macos") {
        let Read = |Flag: &str| Output("sw_vers", &[Flag]).and_then(|Text| Bounded(&Text, 64));
        Some(DeviceSystem {
            Id: "macos".into(),
            Name: match Read("-productName") {
                Some(Explicit) => Explicit,
                // The platform is known even without a distribution label.
                None => "macOS".into(),
            },
            Version: Read("-productVersion"),
            Build: Read("-buildVersion"),
            Base: None,
            Kernel: Output("uname", &["-r"]).and_then(|Text| Bounded(&Text, 128)),
        })
    } else {
        None
    }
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
        Memory: MemoryModules(),
        Gpus: Gpus(),
        Disks: Disks(),
        Adapters: cfg!(windows).then(WindowsAdapters),
        System: System(),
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
        System: Hardware.System,
        Shell: Hardware.Shell,
        Cpus: Hardware.Cpus,
        Processors: (!Hardware.Processors.is_empty()).then_some(Hardware.Processors),
        MemoryBytes: Hardware.MemoryBytes,
        Memory: Hardware.Memory,
        Gpus: Hardware.Gpus,
        Adapters: (!Adapters.is_empty()).then_some(Adapters),
        Disks: (!Hardware.Disks.is_empty()).then_some(Hardware.Disks),
        Programs,
        ShellAccess: Some(ShellAccess),
        ScreenRegistration: crate::Screens::Node::Available(),
        Phones: None,
        PhoneDiscovery: None,
    }
}

/// The SHA-256 of a report.
pub fn ReportDigest(Report: &DeviceCapabilities) -> String {
    format!(
        "{:x}",
        sha2::Sha256::digest(serde_json::to_vec(Report).expect("serializable device report"))
    )
}

/// Whether a program runs code it is given, by the name of its file.
pub fn Interprets(Path: &std::path::Path) -> bool {
    let Stem = Path.file_stem().map_or_else(Default::default, |Stem| {
        Stem.to_string_lossy().to_ascii_lowercase()
    });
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
    #[test]
    fn TheDriverDescriptionNamesAGpu() {
        let Gpu =
            super::GpuOfInformation("Model: \t\t NVIDIA GeForce RTX 3090 Ti\nIRQ:   \t\t 274\n")
                .unwrap();
        assert_eq!(Gpu.Model, "NVIDIA GeForce RTX 3090 Ti");
        assert_eq!(Gpu.MemoryBytes, None);
        assert!(super::GpuOfInformation("IRQ: 274\n").is_none());
    }

    use super::*;
    #[test]
    fn LinuxSystemsAreNamedWithTheirVersionAndBase() {
        let Ubuntu = LinuxSystem(
            "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nVERSION=\"24.04.4 LTS (Noble Numbat)\"\nID=ubuntu\nID_LIKE=debian\n",
            &LinuxMarks {
                Kernel: Some("6.8.0-151-generic\n".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            (
                Ubuntu.Id.as_str(),
                Ubuntu.Name.as_str(),
                Ubuntu.Version.as_deref()
            ),
            ("ubuntu", "Ubuntu", Some("24.04.4 LTS"))
        );
        assert_eq!(Ubuntu.Kernel.as_deref(), Some("6.8.0-151-generic"));
        let Debian = "NAME=\"Debian GNU/Linux\"\nVERSION_ID=\"13\"\nVERSION=\"13 (trixie)\"\nVERSION_CODENAME=trixie\nDEBIAN_VERSION_FULL=13.6\nID=debian\n";
        let Plain = LinuxSystem(Debian, &LinuxMarks::default());
        assert_eq!(
            (
                Plain.Id.as_str(),
                Plain.Name.as_str(),
                Plain.Version.as_deref()
            ),
            ("debian", "Debian", Some("13.6"))
        );
        let Pi = LinuxSystem(
            Debian,
            &LinuxMarks {
                RaspberryPi: true,
                ..Default::default()
            },
        );
        assert_eq!(
            (
                Pi.Id.as_str(),
                Pi.Name.as_str(),
                Pi.Version.as_deref(),
                Pi.Base.as_deref()
            ),
            (
                "raspios",
                "Raspberry Pi OS",
                Some("Trixie"),
                Some("Debian 13")
            )
        );
        let Proxmox = LinuxSystem(
            "NAME=\"Debian GNU/Linux\"\nVERSION_ID=\"12\"\nVERSION=\"12 (bookworm)\"\nID=debian\n",
            &LinuxMarks {
                Proxmox: Some(
                    "pve-manager/8.2.4/faa83925c9641325 (running kernel: 6.8.8-2-pve)\n".into(),
                ),
                ..Default::default()
            },
        );
        assert_eq!(
            (
                Proxmox.Id.as_str(),
                Proxmox.Name.as_str(),
                Proxmox.Version.as_deref(),
                Proxmox.Base.as_deref()
            ),
            ("proxmox", "Proxmox VE", Some("8.2.4"), Some("Debian 12"))
        );
        let Dgx = LinuxSystem(
            "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nVERSION=\"24.04.1 LTS (Noble Numbat)\"\nID=ubuntu\n",
            &LinuxMarks {
                Dgx: Some("DGX_NAME=\"DGX Server\"\nDGX_PRETTY_NAME=\"NVIDIA DGX Server\"\nDGX_SWBUILD_VERSION=\"7.0.1\"\nDGX_OTA_VERSION=\"7.1.0\"\n".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            (
                Dgx.Id.as_str(),
                Dgx.Name.as_str(),
                Dgx.Version.as_deref(),
                Dgx.Base.as_deref()
            ),
            ("dgx", "DGX OS", Some("7.1.0"), Some("Ubuntu 24.04"))
        );
        let OpenWrt = LinuxSystem(
            "NAME=\"OpenWrt\"\nVERSION=\"23.05.3\"\nID=\"openwrt\"\nID_LIKE=\"lede openwrt\"\nPRETTY_NAME=\"OpenWrt 23.05.3\"\nVERSION_ID=\"23.05.3\"\n",
            &LinuxMarks::default(),
        );
        assert_eq!(
            (
                OpenWrt.Id.as_str(),
                OpenWrt.Name.as_str(),
                OpenWrt.Version.as_deref()
            ),
            ("openwrt", "OpenWrt", Some("23.05.3"))
        );
        let Rhel = LinuxSystem(
            "NAME=\"Red Hat Enterprise Linux\"\nVERSION=\"9.4 (Plow)\"\nID=\"rhel\"\nVERSION_ID=\"9.4\"\n",
            &LinuxMarks::default(),
        );
        assert_eq!(
            (Rhel.Id.as_str(), Rhel.Version.as_deref()),
            ("rhel", Some("9.4"))
        );
        let Unknown = LinuxSystem("", &LinuxMarks::default());
        assert_eq!(
            (Unknown.Id.as_str(), Unknown.Name.as_str()),
            ("linux", "Linux")
        );
        for System in [Ubuntu, Plain, Pi, Proxmox, Dgx, OpenWrt, Rhel, Unknown] {
            let Report = serde_json::to_value(&System).unwrap();
            ArmillaryProtocol::ValidateDocument("DeviceSystem", &Report).unwrap();
        }
    }
    #[test]
    fn WindowsElevenAndServerAreToldApartByBuildAndInstallation() {
        let Eleven = WindowsSystem("Windows 10 Pro\t24H2\t26100\t2894\tClient\r\n").unwrap();
        assert_eq!(
            (
                Eleven.Id.as_str(),
                Eleven.Name.as_str(),
                Eleven.Version.as_deref(),
                Eleven.Build.as_deref()
            ),
            (
                "windows",
                "Windows 11 Pro",
                Some("24H2"),
                Some("26100.2894")
            )
        );
        let Ten = WindowsSystem("Windows 10 Home\t22H2\t19045\t5247\tClient").unwrap();
        assert_eq!(Ten.Name, "Windows 10 Home");
        let Server =
            WindowsSystem("Windows Server 2022 Datacenter\t\t20348\t2849\tServer Core").unwrap();
        assert_eq!(
            (
                Server.Id.as_str(),
                Server.Name.as_str(),
                Server.Version.as_deref()
            ),
            ("windows-server", "Windows Server 2022 Datacenter", None)
        );
        assert!(WindowsSystem("").is_none());
    }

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
    fn RegisteredModulesAreRdimmsAndEmptySlotsAreLeftOut() {
        let Text = "MEMORY_ARRAY_LOCATION=System Board Or Motherboard
MEMORY_DEVICE_0_SIZE=34359738368
MEMORY_DEVICE_0_FORM_FACTOR=DIMM
MEMORY_DEVICE_0_TYPE=DDR5
MEMORY_DEVICE_0_TYPE_DETAIL=Synchronous Registered (Buffered)
MEMORY_DEVICE_0_SPEED_MTS=4800
MEMORY_DEVICE_0_MANUFACTURER=Micron Technology
MEMORY_DEVICE_0_CONFIGURED_SPEED_MTS=4400
MEMORY_DEVICE_1_PRESENT=0
MEMORY_DEVICE_1_FORM_FACTOR=DIMM
MEMORY_DEVICE_1_TYPE=Unknown
MEMORY_DEVICE_10_SIZE=34359738368
MEMORY_DEVICE_10_FORM_FACTOR=DIMM
MEMORY_DEVICE_10_TYPE=DDR5
MEMORY_DEVICE_10_TYPE_DETAIL=Synchronous Registered (Buffered)
MEMORY_DEVICE_10_SPEED_MTS=4800
";
        let Modules = ModulesOfUdev(Text);
        assert_eq!(Modules.len(), 2);
        assert_eq!(Modules[0].SpeedMts, Some(4400));
        assert_eq!(Modules[1].SpeedMts, Some(4800));
        let Memory = MemoryOfModules(&Modules).unwrap();
        assert_eq!(Memory.Kind.as_deref(), Some("DDR5"));
        assert_eq!(Memory.Module, Some(DeviceMemoryModule::Rdimm));
        assert_eq!(Memory.Modules, Some(2));
    }

    #[test]
    fn WindowsModulesAreKnownByTheirSmbiosCodes() {
        let Desktop = ModulesOfWin32(
            "34\t8\t128\t5200\t5200\t34359738368\r\n34\t8\t128\t5200\t5200\t34359738368\r\n",
        );
        let Memory = MemoryOfModules(&Desktop).unwrap();
        assert_eq!(Memory.Kind.as_deref(), Some("DDR5"));
        assert_eq!(Memory.Module, Some(DeviceMemoryModule::Udimm));
        assert_eq!((Memory.Modules, Memory.SpeedMts), (Some(2), Some(5200)));
        let Laptop = ModulesOfWin32("34\t12\t16512\t5200\t5600\t34359738368");
        assert_eq!(Laptop[0].Module, Some(DeviceMemoryModule::SoDimm));
        let Server = ModulesOfWin32("26\t8\t8320\t0\t3200\t68719476736");
        assert_eq!(Server[0].Module, Some(DeviceMemoryModule::Rdimm));
        assert_eq!(Server[0].SpeedMts, Some(3200));
        assert!(ModulesOfWin32("0\t0\t0\t0\t0\t0").is_empty());
    }

    #[test]
    fn MixedModulesShowTheGroupHoldingTheMostMemory() {
        let Module = |Kind: &str, Bytes: u64| MemoryModule {
            Kind: Kind.into(),
            Module: Some(DeviceMemoryModule::Udimm),
            Bytes,
            SpeedMts: Some(3200),
        };
        let Memory = MemoryOfModules(&[
            Module("DDR4", 8 << 30),
            Module("DDR4", 8 << 30),
            Module("DDR3", 32 << 30),
        ])
        .unwrap();
        assert_eq!(Memory.Kind.as_deref(), Some("DDR3"));
        assert_eq!(Memory.Modules, Some(3));
        assert!(MemoryOfModules(&[]).is_none());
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
