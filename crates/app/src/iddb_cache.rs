// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! A copy of the ID database as last written to a radio, kept so the next write can send each changed block as a patch of
//! the one the radio holds (cps-fast.md 3.7): a monthly refresh then sends a few kilobytes instead of about a megabyte.
//!
//! The copy is only a hint. Each block is used as a base only where its CRC-32 is the one the radio reports, so a copy of
//! another radio's database, an older one, or a damaged file costs nothing but a plain block. One file per image size
//! (a radio model), in `RadioFoundry-CPS` in the home folder; it holds public RadioID data only.

use rfcps_core::iddb;
use rfcps_core::image::{Image, BLOCK};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"RFCPSDB1";
/// More than this is not kept: a database of that size is not one this editor writes.
const MAX_BLOCKS: usize = 8192;

/// The cache file for radios whose image ends at `image_end`.
pub fn file(dir: &Path, image_end: u32) -> PathBuf {
    dir.join(format!("iddb-cache-{image_end:08x}.bin"))
}

/// The blocks the database in `image` fills completely, by address: the ones a radio holds exactly as the image does.
fn full_blocks(image: &Image) -> Vec<(usize, &[u8])> {
    let ranges = iddb::ranges(image.bytes());
    let mut out: Vec<(usize, &[u8])> = Vec::new();
    for &(s, e) in &ranges {
        let mut a = s.div_ceil(BLOCK) * BLOCK;
        while a + BLOCK <= e && a + BLOCK <= image.bytes().len() {
            out.push((a, image.view(a, BLOCK)));
            a += BLOCK;
        }
    }
    out.sort_by_key(|(a, _)| *a);
    out.dedup_by_key(|(a, _)| *a);
    out
}

/// Keeps the blocks of the database in `image`, which has just been written to a radio. Replaces any earlier copy.
pub fn save(dir: &Path, image_end: u32, image: &Image) -> std::io::Result<()> {
    let blocks = full_blocks(image);
    if blocks.is_empty() || blocks.len() > MAX_BLOCKS {
        // nothing worth keeping: the next write finds no copy and sends plain blocks
        return match std::fs::remove_file(file(dir, image_end)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(dir)?;
    let mut data = Vec::with_capacity(12 + blocks.len() * (4 + BLOCK));
    data.extend_from_slice(MAGIC);
    data.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
    for (a, b) in &blocks {
        data.extend_from_slice(&(*a as u32).to_le_bytes());
        data.extend_from_slice(b);
    }
    // a file that is never half written: made beside the copy, then put in its place
    let path = file(dir, image_end);
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, &path)
}

/// The kept blocks by address; empty when there is no copy or the file is not one this editor wrote.
pub fn load(dir: &Path, image_end: u32) -> HashMap<usize, Vec<u8>> {
    let mut out = HashMap::new();
    let Ok(data) = std::fs::read(file(dir, image_end)) else { return out };
    if data.len() < 12 || &data[..8] != MAGIC {
        return out;
    }
    let n = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
    if n > MAX_BLOCKS || data.len() != 12 + n * (4 + BLOCK) {
        return out;
    }
    for k in 0..n {
        let at = 12 + k * (4 + BLOCK);
        let a = u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
        out.insert(a, data[at + 4..at + 4 + BLOCK].to_vec());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rfcps_core::iddb::{Options, Record};

    fn db(n: u32) -> Image {
        let recs: Vec<Record> = (0..n).map(|i| Record { id: 3_100_000 + i, text: format!("Call{i} Name {i}") }).collect();
        let mut img = Image::blank();
        iddb::write(&mut img, &recs, Options { format: b'C', ..Default::default() }).unwrap();
        img
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rfcps-iddbcache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_saved_database_loads_back_block_for_block() {
        let dir = temp("roundtrip");
        let img = db(3000);
        save(&dir, 0x80_0000, &img).unwrap();
        let got = load(&dir, 0x80_0000);
        assert!(!got.is_empty());
        for (a, b) in &got {
            assert_eq!(b.as_slice(), img.view(*a, BLOCK), "block {a:#x}");
        }
        // another image size has its own file
        assert!(load(&dir, 0x192_0000).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_missing_short_or_foreign_file_loads_as_no_copy() {
        let dir = temp("bad");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(load(&dir, 1).is_empty());
        std::fs::write(file(&dir, 1), b"not a cache").unwrap();
        assert!(load(&dir, 1).is_empty());
        // right magic, a count that does not match the length
        let mut d = MAGIC.to_vec();
        d.extend_from_slice(&5u32.to_le_bytes());
        std::fs::write(file(&dir, 1), d).unwrap();
        assert!(load(&dir, 1).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn saving_an_empty_database_removes_the_copy() {
        let dir = temp("empty");
        save(&dir, 7, &db(3000)).unwrap();
        assert!(file(&dir, 7).exists());
        save(&dir, 7, &Image::blank()).unwrap();
        assert!(!file(&dir, 7).exists());
        // and nothing to remove is not an error
        save(&dir, 7, &Image::blank()).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }
}
