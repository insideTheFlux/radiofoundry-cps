// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Files the person saves: whole, or not at all.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

/// Writes a file. It is written beside its place first and then put there, so that a full disk or a stick pulled out leaves
/// the file that was there as it was. A file that is protected from changes stays too.
pub fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    save_with(path, bytes, |f| f.write_all(bytes))
}

fn save_with(path: &Path, bytes: &[u8], write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let was = fs::metadata(path).ok();
    if was.as_ref().map_or(path.is_symlink(), |m| !m.is_file()) {
        // a device, a pipe, or a link to nothing yet: written to, never replaced
        return fs::write(path, bytes);
    }
    if was.is_some() {
        OpenOptions::new().write(true).open(path)?;
    }
    // where a link points: the file goes there, and the link stays
    let place = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = place.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let beside = place.with_file_name(format!("{name}.{}.part", std::process::id()));
    let f = match OpenOptions::new().write(true).create_new(true).open(&beside) {
        Ok(f) => f,
        Err(e) if takes_no_new_file(&e) => return write_into(path, bytes),
        Err(e) => return Err(e),
    };
    fill_with(f, &beside, bytes, write)?;
    // a file shared with others keeps its owner and its group: it is written into
    let same_owner = was.as_ref().is_none_or(|m| fs::metadata(&beside).is_ok_and(|n| owner(m) == owner(&n)));
    if let Some(m) = &was {
        let _ = fs::set_permissions(&beside, m.permissions());
    }
    if same_owner && fs::rename(&beside, &place).is_ok() {
        return Ok(());
    }
    // Some shares don't put a file in another's place. The copy beside it goes only when this one is whole.
    write_into(path, bytes).map_err(|e| io::Error::new(e.kind(), format!("{e}. The whole file is in {}", beside.display())))?;
    let _ = fs::remove_file(&beside);
    Ok(())
}

/// Fills a file that was just made: written, on the disk and read back. If any of that fails, it doesn't stay.
pub fn fill(f: File, path: &Path, bytes: &[u8]) -> io::Result<()> {
    fill_with(f, path, bytes, |f| f.write_all(bytes))
}

fn fill_with(mut f: File, path: &Path, bytes: &[u8], write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let r = write(&mut f).and_then(|()| flush(&f));
    // closed before it is read: a network drive may find out only now that it is full
    drop(f);
    r.and_then(|()| is_whole(path, bytes)).inspect_err(|_| {
        let _ = fs::remove_file(path);
    })
}

/// Writes into a file that no other can take the place of. When that fails, what was in it goes back.
fn write_into(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let old = match fs::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        old => Some(old?),
    };
    fs::write(path, bytes).and_then(|()| is_whole(path, bytes)).inspect_err(|_| {
        let _ = match &old {
            Some(old) => fs::write(path, old),
            None => fs::remove_file(path),
        };
    })
}

fn is_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(path)? == bytes { Ok(()) } else { Err(io::Error::other("what was written reads back differently")) }
}

/// Puts what was written on the disk itself. Some places have no way to do that, such as a network drive on a Mac: that is no
/// reason to refuse the file.
pub fn flush(f: &File) -> io::Result<()> {
    f.sync_all().or_else(|e| if has_no_flush(&e) { Ok(()) } else { Err(e) })
}

fn has_no_flush(e: &io::Error) -> bool {
    // Rust has no word for these: "incorrect function" and "not supported" on Windows, "inappropriate ioctl" and "not
    // supported" on a Mac
    let codes = if cfg!(windows) { [1, 50] } else { [25, 45] };
    matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput)
        || e.raw_os_error().is_some_and(|c| codes.contains(&c))
}

/// Whether a folder takes no new file, or none with this name: the file there can still be written. On a drive that is full or
/// broken it would be lost.
fn takes_no_new_file(e: &io::Error) -> bool {
    use ErrorKind::*;
    matches!(e.kind(), PermissionDenied | ReadOnlyFilesystem | AlreadyExists | InvalidFilename | InvalidInput | Unsupported)
}

#[cfg(unix)]
fn owner(m: &Metadata) -> (u32, u32) {
    use std::os::unix::fs::MetadataExt;
    (m.uid(), m.gid())
}

#[cfg(not(unix))]
fn owner(_: &Metadata) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rfcps-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn a_file_is_made_and_replaced() {
        let dir = folder("save");
        let p = dir.join("plug.bin");
        for bytes in [&b"first"[..], b"second, which is longer", b"3"] {
            save(&p, bytes).unwrap();
            assert_eq!(fs::read(&p).unwrap(), bytes);
        }
        assert_eq!(names(&dir), ["plug.bin"], "nothing is left beside it");
        assert!(save(&dir.join("no/such/folder.bin"), b"x").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// The disk is full halfway: the old file is as it was, and nothing is left over.
    #[test]
    fn a_save_that_fails_leaves_the_old_file() {
        let dir = folder("full");
        let p = dir.join("plug.bin");
        save(&p, b"the only copy").unwrap();
        let full = |f: &mut File| f.write_all(b"half of").and(Err(io::Error::new(ErrorKind::StorageFull, "no space left")));
        assert_eq!(save_with(&p, b"half of it", full).unwrap_err().kind(), ErrorKind::StorageFull);
        // a network drive that takes everything and keeps half of it
        assert!(save_with(&p, b"half of it", |f| f.write_all(b"half of")).is_err());
        assert_eq!(fs::read(&p).unwrap(), b"the only copy");
        assert_eq!(names(&dir), ["plug.bin"]);
        fs::remove_dir_all(dir).unwrap();
    }

    /// Someone protected the file from changes: saving over it says so, and it stays.
    #[test]
    fn a_file_protected_from_changes_stays() {
        let dir = folder("protected");
        let p = dir.join("plug.bin");
        save(&p, b"the only copy").unwrap();
        let open = fs::metadata(&p).unwrap().permissions();
        let mut closed = open.clone();
        closed.set_readonly(true);
        fs::set_permissions(&p, closed).unwrap();
        let r = save(&p, b"something else");
        let (left, there) = (names(&dir), fs::read(&p).unwrap());
        fs::set_permissions(&p, open).unwrap();
        assert_eq!(there, b"the only copy");
        assert_eq!(r.unwrap_err().kind(), ErrorKind::PermissionDenied);
        assert_eq!(left, ["plug.bin"]);
        fs::remove_dir_all(dir).unwrap();
    }

    /// What isn't a file (a device such as /dev/null, a pipe) is written to or refused, never replaced by a file.
    #[cfg(unix)]
    #[test]
    fn what_is_no_file_is_not_replaced() {
        use std::os::unix::fs::FileTypeExt;
        let dir = folder("device");
        let p = dir.join("socket");
        let _open = std::os::unix::net::UnixListener::bind(&p).unwrap();
        assert!(save(&p, b"x").is_err());
        assert!(fs::symlink_metadata(&p).unwrap().file_type().is_socket());
        assert_eq!(names(&dir), ["socket"]);
        // a link to a file that isn't there yet: the file is made, the link stays
        let (link, real) = (dir.join("link.bin"), dir.join("real.bin"));
        std::os::unix::fs::symlink(&real, &link).unwrap();
        save(&link, b"new").unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"new");
        fs::remove_dir_all(dir).unwrap();
    }

    /// The group of a file in a shared folder. Only where this account is in a second group to try it with.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_shared_file_keeps_its_group() {
        let dir = folder("group");
        let p = dir.join("plug.bin");
        save(&p, b"old").unwrap();
        let mine = owner(&fs::metadata(&p).unwrap());
        let status = fs::read_to_string("/proc/self/status").unwrap();
        let groups = status.lines().find_map(|l| l.strip_prefix("Groups:")).unwrap_or_default();
        for g in groups.split_whitespace().filter_map(|g| g.parse().ok()).filter(|g| *g != mine.1) {
            if std::os::unix::fs::chown(&p, None, Some(g)).is_ok() {
                save(&p, b"new").unwrap();
                assert_eq!((owner(&fs::metadata(&p).unwrap()), fs::read(&p).unwrap()), ((mine.0, g), b"new".to_vec()));
                assert_eq!(names(&dir), ["plug.bin"]);
                break;
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    /// /dev/null has no way to flush either.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_place_that_cannot_flush_is_no_error() {
        let f = OpenOptions::new().write(true).open("/dev/null").unwrap();
        assert!(f.sync_all().is_err());
        flush(&f).unwrap();
    }

    #[test]
    fn errors_that_mean_no_harm_and_those_that_do() {
        let os = io::Error::from_raw_os_error;
        let (no_way, full, broken) = if cfg!(windows) { ([1, 50], 112, 1117) } else { ([25, 45], 28, 5) };
        for code in no_way {
            assert!(has_no_flush(&os(code)), "{}", os(code));
        }
        for code in [full, broken] {
            assert!(!has_no_flush(&os(code)) && !takes_no_new_file(&os(code)), "{}", os(code));
        }
        assert!(takes_no_new_file(&ErrorKind::PermissionDenied.into()));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link_and_the_permissions_stay() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("link");
        let (real, link) = (dir.join("real.bin"), dir.join("link.bin"));
        save(&real, b"old").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        save(&link, b"new").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!((fs::read(&real).unwrap(), fs::metadata(&real).unwrap().permissions().mode() & 0o777), (b"new".to_vec(), 0o600));
        // a folder that takes no new files
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
        let r = save(&real, b"newer");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        r.unwrap();
        assert_eq!(fs::read(&real).unwrap(), b"newer");
        fs::remove_dir_all(dir).unwrap();
    }
}
