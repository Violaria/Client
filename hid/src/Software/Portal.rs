//! Keyboard and mouse events for the desktops that take them only with the
//! consent of the person. The client holds that consent; it delivers the
//! events that this process hands over, and releases them when it goes away.
use super::{Desktop, Event};
use std::{
    io::{self, BufRead, BufReader, ErrorKind, Write},
    os::unix::net::UnixStream,
    path::Path,
};

/// The variable that names the socket of the client.
pub const DoorName: &str = "ARMILLARY_DESKTOP";
/// What the client answers to a line of events.
pub const Done: &str = "done";
pub const Refused: &str = "refused";

pub(super) struct Screen {
    Client: BufReader<UnixStream>,
}
impl Screen {
    pub(super) fn Open(Door: &Path) -> io::Result<Self> {
        Ok(Self {
            Client: BufReader::new(UnixStream::connect(Door)?),
        })
    }
}
impl Desktop for Screen {
    fn Deliver(&mut self, Events: &[Event]) -> io::Result<()> {
        let mut Line = serde_json::to_vec(Events)?;
        Line.push(b'\n');
        self.Client.get_mut().write_all(&Line)?;
        let mut Answer = String::new();
        self.Client.read_line(&mut Answer)?;
        match Answer.trim_end() {
            Done => Ok(()),
            Refused => Err(ErrorKind::PermissionDenied.into()),
            _ => Err(ErrorKind::BrokenPipe.into()),
        }
    }
    /// A desktop that withdraws the consent releases everything by itself.
    fn Defer(&mut self, _: &[Event]) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod Tests {
    use super::{super::Part, *};
    use std::os::unix::net::UnixListener;

    #[test]
    fn TheClientAnswersEveryLine() {
        let Name = std::env::temp_dir().join(format!("armillary-door-{}", std::process::id()));
        let Listener = UnixListener::bind(&Name).unwrap();
        let Client = std::thread::spawn(move || {
            let mut Link = BufReader::new(Listener.accept().unwrap().0);
            let mut Seen = vec![];
            for Answer in [Done, Refused] {
                let mut Line = String::new();
                Link.read_line(&mut Line).unwrap();
                Seen.extend(serde_json::from_str::<Vec<Event>>(&Line).unwrap());
                writeln!(Link.get_mut(), "{Answer}").unwrap();
            }
            Seen
        });
        let mut Here = Screen::Open(&Name).unwrap();
        let Events = [Event::To(5, 6), Event::Press(Part::Letter('中'))];
        Here.Deliver(&Events[..1]).unwrap();
        let Cause = Here.Deliver(&Events[1..]).unwrap_err();
        assert_eq!(Cause.kind(), ErrorKind::PermissionDenied);
        assert_eq!(Client.join().unwrap(), Events);
        // The client is gone.
        assert!(Here.Deliver(&Events).is_err());
        std::fs::remove_file(Name).unwrap();
    }
}
