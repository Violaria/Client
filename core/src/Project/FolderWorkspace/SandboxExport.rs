//! Snapshot one explicitly approved result. Publication and lifecycle
//! decisions belong to the Host, never to this file reader.
use super::{Digest, Dir, Fault, Folder, Outcome, Place};
use ArmillaryProtocol::LimitArtifactBytes;
use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
use std::{
    fs::File,
    io::Read,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
};

impl Folder {
    pub async fn SandboxExport(
        &self,
        Relative: String,
        Size: u64,
        Sha256: String,
    ) -> Outcome<Vec<u8>> {
        let Directory = self.Directory.clone();
        tokio::task::spawn_blocking(move || Snapshot(&Directory, &Relative, Size, &Sha256))
            .await
            .map_err(|_| Fault("File.Io", "Could not read the approved result"))?
    }
}

fn Snapshot(Directory: &Dir, Relative: &str, Size: u64, Sha256: &str) -> Outcome<Vec<u8>> {
    let Denied = || {
        Fault(
            "Workspace.PathDenied",
            "Expected a single file beneath the workspace",
        )
    };
    let Changed = || {
        Fault(
            "File.Conflict",
            "Result differs from the approved size or digest",
        )
    };
    let Inside = Place(Relative)?;
    if Relative
        .split('/')
        .any(|Part| matches!(Part, "" | "." | ".."))
        || Relative.contains(['\\', ':'])
        || Relative.chars().any(char::is_control)
    {
        return Err(Denied());
    }
    if Size > LimitArtifactBytes
        || Sha256.len() != 64
        || !Sha256
            .bytes()
            .all(|Byte| Byte.is_ascii_digit() || (b'a'..=b'f').contains(&Byte))
    {
        return Err(Changed());
    }
    // O_PATH cannot activate a device or wait for a FIFO writer.
    let Pin = File::from(
        openat2(
            Directory,
            Inside.as_path(),
            OFlags::PATH | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
        )
        .map_err(|_| Denied())?,
    );
    let Before = Pin.metadata().map_err(|_| Denied())?;
    if !Before.is_file() || Before.nlink() != 1 {
        return Err(Denied());
    }
    if Before.len() != Size {
        return Err(Changed());
    }
    // Reopen the pinned inode, never the user-controlled spelling.
    let mut Input =
        File::open(format!("/proc/self/fd/{}", Pin.as_raw_fd())).map_err(|_| Denied())?;
    let mut Bytes = Vec::with_capacity(Size as usize);
    (&mut Input)
        .take(Size + 1)
        .read_to_end(&mut Bytes)
        .map_err(|_| Changed())?;
    let After = Input.metadata().map_err(|_| Changed())?;
    if After.nlink() != 1
        || After.dev() != Before.dev()
        || After.ino() != Before.ino()
        || After.ctime() != Before.ctime()
        || After.ctime_nsec() != Before.ctime_nsec()
        || After.len() != Size
        || Bytes.len() as u64 != Size
        || Digest(&Bytes) != Sha256
    {
        return Err(Changed());
    }
    Ok(Bytes)
}

#[cfg(test)]
mod Tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    const Abc: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[tokio::test]
    async fn UsesTheAlreadyOpenedWorkspace() {
        let Temp = tempfile::tempdir().unwrap();
        let Root = Temp.path().join("work");
        fs::create_dir_all(Root.join("out")).unwrap();
        fs::write(Root.join("out/file"), b"abc").unwrap();
        let Work = Folder::Open(&Root).unwrap();
        fs::rename(&Root, Temp.path().join("old")).unwrap();
        fs::create_dir_all(Root.join("out")).unwrap();
        fs::write(Root.join("out/file"), b"new").unwrap();
        assert_eq!(
            Work.SandboxExport("out/file".into(), 3, Abc.into())
                .await
                .unwrap(),
            b"abc"
        );
    }

    #[tokio::test]
    async fn DeniesAliasesAndLinksEvenWithMatchingContent() {
        let Temp = tempfile::tempdir().unwrap();
        let Root = Temp.path().join("work");
        fs::create_dir_all(Root.join("out")).unwrap();
        fs::write(Root.join("out/file"), b"abc").unwrap();
        fs::write(Temp.path().join("outside"), b"abc").unwrap();
        symlink("../outside", Root.join("escape")).unwrap();
        symlink("out", Root.join("alias")).unwrap();
        symlink("out/file", Root.join("link")).unwrap();
        fs::hard_link(Temp.path().join("outside"), Root.join("hard")).unwrap();
        let Work = Folder::Open(&Root).unwrap();
        for Name in [
            "../outside",
            "/outside",
            "alias/file",
            "link",
            "escape",
            "hard",
            "out/./file",
            "out//file",
            "out/file/",
            "out",
            "out/file\n",
        ] {
            assert_eq!(
                Work.SandboxExport(Name.into(), 3, Abc.into())
                    .await
                    .unwrap_err()
                    .Code,
                "Workspace.PathDenied",
                "{Name}"
            );
        }
    }

    #[tokio::test]
    async fn DeniesSpecialFilesAndNestedMounts() {
        let Temp = tempfile::tempdir().unwrap();
        let Work = Folder::Open(Temp.path()).unwrap();
        rustix::fs::mkfifoat(Work.Directory.as_ref(), "pipe", Mode::RUSR | Mode::WUSR).unwrap();
        assert_eq!(
            Work.SandboxExport("pipe".into(), 0, Abc.into())
                .await
                .unwrap_err()
                .Code,
            "Workspace.PathDenied"
        );
        let Root = Folder::Open(std::path::Path::new("/")).unwrap();
        assert_eq!(
            Root.SandboxExport("proc/version".into(), 0, Abc.into())
                .await
                .unwrap_err()
                .Code,
            "Workspace.PathDenied"
        );
    }

    #[tokio::test]
    async fn RejectsUnapprovedSizeAndDigestWithoutChangingTheOriginal() {
        let Temp = tempfile::tempdir().unwrap();
        fs::write(Temp.path().join("file"), b"abc").unwrap();
        let Work = Folder::Open(Temp.path()).unwrap();
        let Wrong = "0".repeat(64);
        for (Size, Hash) in [
            (2, Abc),
            (4, Abc),
            (3, Wrong.as_str()),
            (LimitArtifactBytes + 1, Abc),
        ] {
            assert_eq!(
                Work.SandboxExport("file".into(), Size, Hash.into())
                    .await
                    .unwrap_err()
                    .Code,
                "File.Conflict"
            );
        }
        assert_eq!(fs::read(Temp.path().join("file")).unwrap(), b"abc");
    }
}
