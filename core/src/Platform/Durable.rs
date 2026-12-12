//! Durable replacement of private client state files.
use std::{io::Write, path::Path};

fn ParentOf(Path: &Path) -> std::io::Result<&Path> {
    Path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "State file has no parent directory",
        )
    })
}

/// Replaces `path` with `bytes` so that a crash leaves either the previous or
/// the new content: the bytes reach a private temporary file in the same
/// directory, are synced, renamed over `path`, and the directory is synced.
pub fn ReplaceFile(Path: &Path, Bytes: &[u8]) -> std::io::Result<()> {
    let Parent = ParentOf(Path)?;
    // The first file of a fresh profile also makes its directory.
    super::CreateDirectories(Parent)?;
    ReplaceInDirectory(Path, Bytes)
}

/// Replacing an existing ledger entry must not recreate a missing claim.
pub(crate) fn ReplaceInDirectory(Path: &Path, Bytes: &[u8]) -> std::io::Result<()> {
    let Parent = ParentOf(Path)?;
    let mut Temp = tempfile::NamedTempFile::new_in(Parent)?;
    Temp.write_all(Bytes)?;
    Temp.as_file().sync_all()?;
    Temp.persist(Path).map_err(|Error| Error.error)?;
    SyncDirectory(Parent)
}

/// Windows flushes the file before an atomic same-volume replacement. Opening
/// a directory as a regular file to fsync it is a Unix operation.
#[cfg(unix)]
pub fn SyncDirectory(Directory: &Path) -> std::io::Result<()> {
    std::fs::File::open(Directory)?.sync_all()
}
#[cfg(not(unix))]
pub fn SyncDirectory(_Directory: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn ReplacementIsCompletePrivateAndLeavesNoTemporaryFile() {
        let Directory = tempfile::tempdir().unwrap();
        let Path = Directory.path().join("state.json");
        ReplaceFile(&Path, b"First").unwrap();
        ReplaceFile(&Path, b"Second").unwrap();
        assert_eq!(std::fs::read(&Path).unwrap(), b"Second");
        assert_eq!(std::fs::read_dir(Directory.path()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let Mode = std::fs::metadata(&Path).unwrap().permissions().mode();
            assert_eq!(Mode & 0o077, 0);
        }
        // A failed replacement keeps the previous content.
        let InvalidChild = Path.join("child.json");
        assert!(ReplaceFile(&InvalidChild, b"X").is_err());
        assert_eq!(std::fs::read(&Path).unwrap(), b"Second");
    }
}
