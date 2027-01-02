use super::{Blend, Steady};
use ArmillaryHid::Software::Myself;
use screencapturekit::prelude::{
    CMSampleBuffer, SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration,
    SCStreamOutputType,
};
use std::{
    collections::VecDeque,
    io::{self, Write},
    sync::mpsc::{RecvTimeoutError, channel},
    time::Duration,
};
use tokio::process::Command;

const Listener: &str = "--record-sound";

pub(super) fn Run(Arguments: &[String]) -> Option<io::Result<()>> {
    match Arguments {
        [Part] if Part == Listener => Some(Listen()),
        _ => None,
    }
}
pub(crate) fn Recorder() -> Option<Command> {
    let mut Program = Myself().ok()?;
    Program.arg(Listener);
    Some(Program.into())
}
/// Writes what this Mac plays to standard output, as 48 kHz stereo in 16 bits.
/// The right to record the screen covers its sound.
fn Listen() -> io::Result<()> {
    let Failed = |Cause: screencapturekit::error::SCError| io::Error::other(Cause.to_string());
    // A program without windows has to open the connection to the screen itself.
    core_graphics::display::CGDisplay::main();
    let Shared = SCShareableContent::get().map_err(Failed)?;
    let Displays = Shared.displays();
    let Display = Displays.first().ok_or(io::ErrorKind::NotConnected)?;
    let Filter = SCContentFilter::create()
        .with_display(Display)
        .with_excluding_windows(&[])
        .build()
        .map_err(Failed)?;
    let Setup = SCStreamConfiguration::new()
        .with_width(2)
        .with_height(2)
        .with_captures_audio(true)
        .with_sample_rate(48_000)
        .with_channel_count(2);
    let (Tell, Told) = channel();
    let mut Stream = SCStream::new(&Filter, &Setup).map_err(Failed)?;
    let Take = move |Sample: CMSampleBuffer, _: SCStreamOutputType| {
        if let Ok(Buffers) = Sample.audio_buffer_list() {
            let Parts: Vec<_> = Buffers
                .iter()
                .map(|Buffer| (Buffer.number_channels as usize, Buffer.data()))
                .collect();
            // Nobody listens any more once the other end is gone.
            drop(Tell.send(Blend(&Parts)));
        }
    };
    Stream
        .add_output_handler(Take, SCStreamOutputType::Audio)
        .map_err(Failed)?;
    Stream.start_capture().map_err(Failed)?;
    let (mut Out, mut Heard) = (io::stdout().lock(), VecDeque::new());
    let mut Clock = Steady::Start();
    loop {
        match Told.recv_timeout(Duration::from_millis(10)) {
            Ok(Bytes) => Heard.extend(Bytes),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(io::ErrorKind::BrokenPipe.into()),
        }
        Clock.Fill(&mut Heard);
        Out.write_all(Heard.make_contiguous())?;
        Out.flush()?;
        Heard.clear();
    }
}
