//! Durable replacement of private client state files.
use std::{io::Write, path::Path};

/// Replaces `path` with `bytes` so that a crash leaves either the previous or
/// the new content: the bytes reach a private temporary file in the same
/// directory, are synced, renamed over `path`, and the directory is synced.
pub fn ReplaceFile(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "State file has no parent directory",
        )
    })?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    SyncDirectory(parent)
}

/// Windows flushes the file before an atomic same-volume replacement. Opening
/// a directory as a regular file to fsync it is a Unix operation.
#[cfg(unix)]
pub fn SyncDirectory(directory: &Path) -> std::io::Result<()> {
    std::fs::File::open(directory)?.sync_all()
}
#[cfg(not(unix))]
pub fn SyncDirectory(_directory: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn replacementIsCompletePrivateAndLeavesNoTemporaryFile() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.json");
        ReplaceFile(&path, b"first").unwrap();
        ReplaceFile(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }
        // A failed replacement keeps the previous content.
        let missing = directory.path().join("absent/state.json");
        assert!(ReplaceFile(&missing, b"x").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
    }
}
