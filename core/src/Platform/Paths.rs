use cap_std::fs::OpenOptions;
use std::{
    io,
    path::{Component, Path, PathBuf},
};
fn Invalid(Message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, Message)
}
pub(crate) fn ProjectPath(Text: &str) -> io::Result<PathBuf> {
    let Path = Path::new(Text);
    if Text.is_empty()
        || Path
            .components()
            .any(|C| !matches!(C, Component::Normal(_) | Component::CurDir))
    {
        return Err(Invalid("Expected a relative project file path"));
    }
    #[cfg(windows)]
    for Part in Text.split(['/', '\\']) {
        let Device = Part
            .split('.')
            .next()
            .expect("split always yields the first segment")
            .trim_end()
            .to_uppercase();
        if Part.contains(':')
            || (Part != "." && Part.ends_with([' ', '.']))
            || matches!(
                Device.as_str(),
                "NUL" | "CON" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
            )
            || (Device.starts_with("COM") || Device.starts_with("LPT"))
                && Device.chars().count() == 4
        {
            return Err(Invalid("Invalid Windows project file name"));
        }
    }
    Ok(Path.to_owned())
}

pub(crate) fn NewFile() -> OpenOptions {
    let mut Options = OpenOptions::new();
    Options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        Options.mode(0o600);
    }
    Options
}
/// The interpreter of the project's virtual environment, else the one on the path.
pub(crate) fn Python(Root: &Path) -> PathBuf {
    let Inside = if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    };
    let Own = [".venv", "venv"]
        .map(|Environment| Root.join(Environment).join(Inside))
        .into_iter()
        .find(|Path| Path.is_file());
    match Own {
        Some(Path) => Path,
        None => PathBuf::from(if cfg!(windows) { "python" } else { "python3" }),
    }
}
