use super::Steady;
use ArmillaryHid::Software::{
    Myself,
    Windows::{Release, Releaser},
};
use std::{
    collections::VecDeque,
    io::{self, Write},
    time::Duration,
};
use tokio::process::Command;
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

const Listener: &str = "--record-sound";

pub(super) fn Run(Arguments: &[String]) -> Option<io::Result<()>> {
    Some(match Arguments {
        [Part, Events] if Part == Releaser => Release(Events),
        [Part] if Part == Listener => Listen(),
        _ => return None,
    })
}
pub(crate) fn Recorder() -> Option<Command> {
    let mut Program = Myself().ok()?;
    Program.arg(Listener);
    Some(Program.into())
}

/// Writes what this computer plays to standard output, as 48 kHz stereo in 16
/// bits.
fn Listen() -> io::Result<()> {
    let Failed = |Cause: wasapi::WasapiError| io::Error::other(Cause.to_string());
    windows_capture::windows_core::init_mta()
        .map_err(|Cause| io::Error::other(Cause.to_string()))?;
    let Device = DeviceEnumerator::new()
        .and_then(|Devices| Devices.get_default_device(Direction::Render))
        .map_err(Failed)?;
    let mut Client = Device.get_iaudioclient().map_err(Failed)?;
    let Format = WaveFormat::new(16, 16, SampleType::Int, Steady::Rate, 2, None);
    let Mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: 2_000_000,
    };
    // Capturing from a device that plays is its loopback.
    Client
        .initialize_client(&Format, Direction::Capture, Mode, None)
        .map_err(Failed)?;
    let Capture = Client.get_audiocaptureclient().map_err(Failed)?;
    Client.start_stream().map_err(Failed)?;
    let mut Clock = Steady::Start();
    let (mut Out, mut Heard) = (io::stdout().lock(), VecDeque::new());
    loop {
        while Capture
            .get_next_packet_size()
            .map_err(Failed)?
            .is_some_and(|Count| Count > 0)
        {
            Capture
                .read_from_device_to_deque(&mut Heard)
                .map_err(Failed)?;
        }
        Clock.Fill(&mut Heard);
        Out.write_all(Heard.make_contiguous())?;
        Out.flush()?;
        Heard.clear();
        std::thread::sleep(Duration::from_millis(10));
    }
}
