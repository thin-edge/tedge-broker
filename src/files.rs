//! The file operations that differ between platforms

use camino::Utf8Path;
use std::fs::File;
use std::fs::OpenOptions;
use std::io::Result;
use std::io::Write;

/// Reads at an offset, without moving a shared position that others read from
#[cfg(unix)]
pub(crate) fn read_at(file: &File, buf: &mut [u8], offset: u64) -> Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}

/// Reads at an offset. It moves the position of `file`, which nothing uses
#[cfg(windows)]
pub(crate) fn read_at(file: &File, buf: &mut [u8], offset: u64) -> Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

/// What the system says about a damaged disk or file system. The last two are for a
/// wrong checksum or structure, of ext4 for example
#[cfg(any(target_os = "linux", target_os = "android"))]
const DAMAGED: &[i32] = &[
    nix::errno::Errno::EIO as i32,
    nix::errno::Errno::EBADMSG as i32,
    nix::errno::Errno::EUCLEAN as i32,
];
#[cfg(all(unix, not(any(target_os = "linux", target_os = "android"))))]
const DAMAGED: &[i32] = &[nix::errno::Errno::EIO as i32];
/// ERROR_CRC, ERROR_FILE_CORRUPT and ERROR_DISK_CORRUPT
#[cfg(not(unix))]
const DAMAGED: &[i32] = &[23, 1392, 1393];

/// Whether a file could not be read because it is damaged, or not a file. Anything
/// else, such as too many open files, may be over at the next start
pub(crate) fn is_unreadable(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::IsADirectory
        || e.raw_os_error().is_some_and(|code| DAMAGED.contains(&code))
}

/// Makes file creations, renames and removals in `dir` durable
#[cfg(unix)]
pub(crate) fn sync_dir(dir: &Utf8Path) -> Result<()> {
    File::open(dir)?.sync_all()
}

/// Windows cannot sync a directory: NTFS journals changes to it itself
#[cfg(not(unix))]
pub(crate) fn sync_dir(_dir: &Utf8Path) -> Result<()> {
    Ok(())
}

/// Files created with these options are for the user of the broker only: they
/// hold messages that not every local user may read
#[cfg(unix)]
pub(crate) fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600)
}

/// On Windows, files have the permissions of the directory they are in
#[cfg(not(unix))]
pub(crate) fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}

/// The directories to sync after `dir` is created, so that it and those above it
/// that do not exist yet are still there after a power cut: the parent of each,
/// from the top
fn parents_of_missing(dir: &Utf8Path) -> Vec<&Utf8Path> {
    let missing = dir
        .ancestors()
        .take_while(|dir| !dir.as_str().is_empty() && !dir.exists());
    let mut parents: Vec<&Utf8Path> = parents(dir)
        .zip(missing)
        .map(|(parent, _)| parent)
        .collect();
    parents.reverse();
    parents
}

/// The directories above `dir`, from the bottom
pub(crate) fn parents(dir: &Utf8Path) -> impl Iterator<Item = &Utf8Path> {
    dir.ancestors()
        .filter_map(Utf8Path::parent)
        .map(|parent| match parent.as_str() {
            "" => Utf8Path::new("."),
            _ => parent,
        })
}

/// Creates a directory and those above it; they are still there after a power cut
pub(crate) fn create_dir_all(dir: &Utf8Path) -> Result<()> {
    let parents = parents_of_missing(dir);
    std::fs::create_dir_all(dir)?;
    parents.into_iter().try_for_each(sync_dir)
}

/// Creates a directory and those above it, for the user of the broker only. An
/// existing one that others can read, of an earlier version, is closed to them
pub(crate) fn create_private_dir(dir: &Utf8Path) -> Result<()> {
    create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(dir)?.permissions();
        if permissions.mode() & 0o077 != 0 {
            permissions.set_mode(permissions.mode() & 0o700);
            // Someone else's directory works too, as it did before
            let _ = std::fs::set_permissions(dir, permissions);
        }
    }
    Ok(())
}

/// Replaces the content of `path`: after a crash or a power cut, the file has
/// either the old or the new content
pub(crate) fn write_atomically(path: &Utf8Path, content: &[u8]) -> Result<()> {
    // One writer per file, so a fixed name is enough, and a crash leaves at
    // most one temporary file behind, which the next write replaces
    let tmp = path.with_file_name(format!(".{}.tmp", path.file_name().unwrap_or("state")));
    let written = private(OpenOptions::new().create(true).write(true).truncate(true))
        .open(&tmp)
        .and_then(|mut file| {
            file.write_all(content)?;
            file.sync_data()
        });
    if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    match path.parent() {
        Some(dir) if !dir.as_str().is_empty() => sync_dir(dir),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_atomic_write_replaces_the_content_and_leaves_no_other_file() {
        let dir = tempfile::tempdir().unwrap();
        let dir = Utf8Path::from_path(dir.path()).unwrap();
        let path = dir.join("state.json");
        write_atomically(&path, b"a longer first version").unwrap();
        write_atomically(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(dir.read_dir_utf8().unwrap().count(), 1);
    }

    #[test]
    fn a_failed_atomic_write_keeps_the_old_content() {
        let dir = tempfile::tempdir().unwrap();
        let dir = Utf8Path::from_path(dir.path()).unwrap();
        // A directory in place of the file cannot be replaced
        let path = dir.join("state.json");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("kept"), b"x").unwrap();
        assert!(write_atomically(&path, b"new").is_err());
        assert!(path.join("kept").exists());
        assert_eq!(dir.read_dir_utf8().unwrap().count(), 1);
    }

    #[test]
    fn every_directory_that_gets_a_new_one_is_synced() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp = Utf8Path::from_path(tmp.path()).unwrap();
        let dir = tmp.join("a/b/c");
        let parents = [tmp.to_owned(), tmp.join("a"), tmp.join("a/b")];
        assert_eq!(parents_of_missing(&dir), parents);
        create_dir_all(&dir).unwrap();
        assert!(dir.is_dir());
        // No writes to the disk for directories that are there
        assert!(parents_of_missing(&dir).is_empty());
        assert_eq!(parents_of_missing(&dir.join("d")), [&dir]);

        let relative = Utf8Path::new("no-such-directory/state");
        assert_eq!(
            parents_of_missing(relative),
            [".", "no-such-directory"].map(Utf8Path::new)
        );
    }

    #[test]
    fn reads_at_an_offset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        std::fs::write(&path, b"0123456789").unwrap();
        let file = File::open(&path).unwrap();
        let mut buf = [0; 4];
        assert_eq!(read_at(&file, &mut buf, 3).unwrap(), 4);
        assert_eq!(&buf, b"3456");
        assert_eq!(read_at(&file, &mut buf, 8).unwrap(), 2);
    }

    #[test]
    #[cfg(unix)]
    fn only_a_failing_disk_makes_a_file_unreadable() {
        use nix::errno::Errno;
        let unreadable = |errno: Errno| is_unreadable(&errno.into());
        assert!(unreadable(Errno::EIO));
        for errno in [Errno::EMFILE, Errno::ENFILE, Errno::ENOMEM, Errno::EACCES] {
            assert!(!unreadable(errno), "{errno}");
        }
    }
}
