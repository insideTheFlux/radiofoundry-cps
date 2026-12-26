// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Files the person saves: whole, or not at all.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

/// Writes a file. It is written beside its place first and then put there, so that a full disk or a stick pulled out leaves
/// the file that was there as it was.
pub fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    save_with(path, bytes, |f| f.write_all(bytes).and_then(|()| f.sync_all()))
}

fn save_with(path: &Path, bytes: &[u8], write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    // where a link points: the file goes there, and the link stays
    let place = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = place.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let beside = place.with_file_name(format!("{name}.{}.part", std::process::id()));
    let Ok(mut f) = OpenOptions::new().write(true).create_new(true).open(&beside) else {
        // no new file may be made in this folder: the one there can still be written
        return fs::write(path, bytes);
    };
    if let Err(e) = write(&mut f) {
        drop(f);
        let _ = fs::remove_file(&beside);
        return Err(e);
    }
    drop(f);
    if let Ok(was) = fs::metadata(&place) {
        let _ = fs::set_permissions(&beside, was.permissions());
    }
    if fs::rename(&beside, &place).is_ok() {
        return Ok(());
    }
    // Some shares don't put a file in another's place. The copy beside it goes only when this one is whole.
    fs::write(path, bytes).map_err(|e| io::Error::new(e.kind(), format!("{e}. The whole file is in {}", beside.display())))?;
    let _ = fs::remove_file(&beside);
    Ok(())
}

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
        let full = |f: &mut File| f.write_all(b"half of").and(Err(io::Error::new(io::ErrorKind::StorageFull, "no space left")));
        assert_eq!(save_with(&p, b"half of it", full).unwrap_err().kind(), io::ErrorKind::StorageFull);
        assert_eq!(fs::read(&p).unwrap(), b"the only copy");
        assert_eq!(names(&dir), ["plug.bin"]);
        fs::remove_dir_all(dir).unwrap();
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
