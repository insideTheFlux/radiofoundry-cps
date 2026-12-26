// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! A radio's backup from RadioFoundry's web installer: a `.zip` with copies of its memories, and `backup.json`, which says what
//! each of them is. Only the copy that can hold a codeplug is read. Ported from RadioFoundry's
//! `site/static/js/flasher/backup.js`.

use serde_json::Value;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

const INDEX: &str = "backup.json";
const MAX_INDEX: u64 = 1024 * 1024;
/// More than any memory chip whose copy can be opened.
const MAX_CHIP: u64 = 64 * 1024 * 1024;

pub struct Backup {
    /// The radio's name; empty when the file doesn't say.
    pub radio: String,
    /// RadioFoundry's name for it, such as `dm32`.
    pub board: String,
    /// Whether it ran RadioFoundry when the backup was made.
    pub rfoundry: bool,
    pub chip: Chip,
}

/// The copy of the memory chip with the radio's codeplug.
pub enum Chip {
    None,
    /// A NAND, whose sectors the firmware moves about: a copy of it can't be opened.
    Nand,
    /// From address 0. `spi`: the backup calls it `spi-flash`.
    Copy { bytes: Vec<u8>, spi: bool },
}

pub fn is_zip(path: &Path) -> bool {
    let mut head = [0; 4];
    File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == *b"PK\x03\x04"
}

/// Reads a `.zip` as a backup. The error says what it is instead, or what is wrong with it.
pub fn read(path: &Path) -> Result<Backup, String> {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    let damaged = |e: String| format!("{name} is damaged: {e}.");
    let f = File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let mut z = zip::ZipArchive::new(BufReader::new(f)).map_err(|e| damaged(e.to_string()))?;
    let files: Vec<String> = z.file_names().filter_map(Result::ok).map(|n| n.into_owned()).collect();
    let Some(folder) = folder(&files) else {
        // the memory of a stock DM-32UV, zipped alone
        if files.iter().any(|f| f == "data-memory.bin") {
            let bytes = entry(&mut z, "data-memory.bin", MAX_CHIP).map_err(damaged)?;
            return Ok(Backup { radio: String::new(), board: String::new(), rfoundry: false, chip: Chip::Copy { bytes, spi: false } });
        }
        return Err(if files.iter().any(|f| f.to_ascii_lowercase().ends_with(".csv")) {
            format!("{name} holds CSV tables, not a codeplug. They go through Import.")
        } else {
            format!("{name} is a .zip file, but not a radio's backup from RadioFoundry's web installer.")
        });
    };
    let index = entry(&mut z, &format!("{folder}{INDEX}"), MAX_INDEX).map_err(damaged)?;
    let meta: Value = serde_json::from_slice(&index).map_err(|_| damaged(format!("its {INDEX} can't be read")))?;
    let text = |v: &Value| v.as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(60).collect::<String>();
    // the second is the project's old name
    if !["rfoundry-backup/1", "odr-backup/1"].contains(&meta["format"].as_str().unwrap_or_default()) {
        return Err(format!("{name} is a backup of a kind this editor doesn't know ({}). A newer version may.", text(&meta["format"])));
    }
    let part = |what: &str| meta["parts"].as_array()?.iter().rev().find(|p| p["what"] == what);
    let copy = [("spi-flash", true), ("c7000-data", false), ("c7000-data-start", false)].iter().find_map(|&(what, spi)| Some((part(what)?, spi)));
    let chip = match copy {
        Some((p, spi)) => {
            let file = p["file"].as_str().unwrap_or_default();
            let bytes = entry(&mut z, &format!("{folder}{file}"), MAX_CHIP).map_err(damaged)?;
            if p["sha256"] != sha256(&bytes).as_str() {
                return Err(damaged(format!("{file} is not what its checksum says")));
            }
            Chip::Copy { bytes, spi }
        }
        None if part("nand").or(part("c7000-nand")).is_some() => Chip::Nand,
        None => Chip::None,
    };
    Ok(Backup {
        radio: text(&meta["radio"]["name"]),
        board: text(&meta["radio"]["board"]),
        rfoundry: ["rfoundry", "odr"].contains(&meta["firmware_now"]["kind"].as_str().unwrap_or_default()),
        chip,
    })
}

/// Where in the `.zip` the backup is: at its top, or in the folder it gets when it was unpacked and zipped again (a Mac unpacks a
/// download by itself, and adds the folder and `__MACOSX` when it zips). `None` without a backup, or with several.
fn folder(files: &[String]) -> Option<&str> {
    if files.iter().any(|f| f == INDEX) {
        return Some("");
    }
    let mut found = files.iter().filter(|f| !f.starts_with("__MACOSX/")).filter_map(|f| f.strip_suffix(INDEX)).filter(|d| d.ends_with('/'));
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

fn entry(z: &mut zip::ZipArchive<BufReader<File>>, file: &str, max: u64) -> Result<Vec<u8>, String> {
    let bad = |e: &dyn std::fmt::Display| format!("{file} in it can't be read ({e})");
    let mut data = Vec::new();
    // read to its end, where the .zip's own checksum is looked at
    z.by_name(file).map_err(|e| bad(&e))?.take(max + 1).read_to_end(&mut data).map_err(|e| bad(&e))?;
    if data.len() as u64 > max {
        return Err(bad(&"it is too big"));
    }
    Ok(data)
}

fn sha256(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use std::path::PathBuf;

    pub(crate) fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// A backup as the web installer makes it, with one part, in `folder`.
    pub(crate) fn backup_of(folder: &str, board: &str, kind: &str, what: &str, data: &[u8]) -> Vec<u8> {
        let index = serde_json::json!({
            "format": "rfoundry-backup/1", "created": "2026-12-26T12:00:00.000Z",
            "radio": { "board": board, "name": format!("Made-up {board}"), "chip": null }, "firmware_now": { "kind": kind },
            "parts": [{ "file": "part.bin", "what": what, "addr": "0x0", "size": data.len(), "sha256": sha256(data), "complete": true }],
        });
        zip_of(&[(&format!("{folder}{INDEX}"), index.to_string().as_bytes()), (&format!("{folder}README.txt"), b"x"), (&format!("{folder}part.bin"), data)])
    }

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("rfcps-backup-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn read(&self, bytes: &[u8]) -> Result<Backup, String> {
            let p = self.0.join("b.zip");
            std::fs::write(&p, bytes).unwrap();
            assert!(is_zip(&p));
            read(&p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_checksum_is_the_one_everyone_else_makes() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn a_backup_gives_the_copy_that_can_hold_a_codeplug() {
        let dir = Dir::new("parts");
        for folder in ["", "DM32UV_Backup_2026-12-26/", "a/b/"] {
            for (what, spi) in [("spi-flash", true), ("c7000-data", false), ("c7000-data-start", false)] {
                let b = dir.read(&backup_of(folder, "dm32", "rfoundry", what, b"memory")).unwrap();
                assert_eq!((b.radio.as_str(), b.board.as_str(), b.rfoundry), ("Made-up dm32", "dm32", true));
                assert!(matches!(b.chip, Chip::Copy { bytes, spi: s } if bytes == b"memory" && s == spi), "{folder} {what}");
            }
        }
        assert!(!dir.read(&backup_of("", "dm32", "stock", "c7000-data", b"x")).unwrap().rfoundry);
        for what in ["nand", "c7000-nand"] {
            assert!(matches!(dir.read(&backup_of("", "d578uv", "rfoundry", what, b"x")).unwrap().chip, Chip::Nand));
        }
        assert!(matches!(dir.read(&backup_of("", "dm32", "rfoundry", "internal-flash", b"x")).unwrap().chip, Chip::None));
        // a backup of before the project had its name, zipped again by a Mac
        let old = r#"{"format":"odr-backup/1","radio":{"board":"dm32"},"firmware_now":{"kind":"odr"},"parts":[]}"#;
        let b = dir.read(&zip_of(&[("__MACOSX/b/._backup.json", b"x"), ("__MACOSX/b/backup.json", b"x"), ("b/backup.json", old.as_bytes())])).unwrap();
        assert!(b.rfoundry && b.board == "dm32");
        // the memory alone, without the index
        let b = dir.read(&zip_of(&[("data-memory.bin", b"memory")])).unwrap();
        assert!(matches!(b.chip, Chip::Copy { bytes, spi: false } if bytes == b"memory") && !b.rfoundry);
    }

    #[test]
    fn what_is_no_backup_or_a_damaged_one_says_so() {
        let dir = Dir::new("refused");
        let refused = |bytes: &[u8]| dir.read(bytes).err().unwrap();
        assert_eq!(refused(&zip_of(&[("channels.csv", b"x")])), "b.zip holds CSV tables, not a codeplug. They go through Import.");
        assert!(refused(&zip_of(&[("notes.txt", b"x")])).contains("not a radio's backup"));
        // two backups in one file: neither
        assert!(refused(&zip_of(&[("a/backup.json", b"{}"), ("b/backup.json", b"{}")])).contains("not a radio's backup"));
        assert!(refused(&zip_of(&[("backup.json", br#"{"format":"rfoundry-backup/9"}"#)])).contains("doesn't know (rfoundry-backup/9)"));
        assert!(refused(&zip_of(&[("backup.json", b"not JSON")])).contains("b.zip is damaged"));
        assert!(refused(b"PK\x03\x04broken").contains("b.zip is damaged"));
        // a part that is missing, and one that is not what the index says
        let good = backup_of("", "dm32", "rfoundry", "spi-flash", b"the memory");
        let index = String::from_utf8(entry_of(&good, INDEX)).unwrap();
        assert!(refused(&zip_of(&[(INDEX, index.as_bytes())])).contains("part.bin in it can't be read"));
        assert!(refused(&zip_of(&[(INDEX, index.as_bytes()), ("part.bin", b"the memorx")])).contains("part.bin is not what its checksum says"));
        assert!(!is_zip(Path::new("/nonexistent/b.zip")));
    }

    fn entry_of(zip: &[u8], name: &str) -> Vec<u8> {
        let mut out = Vec::new();
        zip::ZipArchive::new(Cursor::new(zip)).unwrap().by_name(name).unwrap().read_to_end(&mut out).unwrap();
        out
    }
}
