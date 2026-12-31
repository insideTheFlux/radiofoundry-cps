// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! Writing a codeplug image to a radio, safely: only the blocks that differ, the radio's own bytes outside the
//! regions kept, a check that the radio still holds what it did when the image was read, and a read-back after.
//! (RadioFoundry `docs/spec/cps-fast.md` 7; `tools/cps_fast.py` does the same.)

use crate::fast::Block;
use crate::radio::{LinkError, Radio, Result};
use rfcps_core::iddb;
use rfcps_core::image::{Image, BLOCK, REGIONS, SETTINGS_AREA};
use rfcps_core::kv;
use rfcps_core::records::{aprs_for_older, APRS_BASE, APRS_SIZE, MAX_APRS};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The VFO A record: the radio shows its live VFO there, so it can differ between two reads.
const VFO_A: std::ops::Range<usize> = 0x7590..0x75C8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteReport {
    /// Blocks written.
    pub blocks: usize,
    /// LZ4 stream bytes sent.
    pub stream_bytes: usize,
    /// Of the blocks written, how many went as patches of what the radio held (cps-fast.md 3.7).
    pub patched: usize,
}

/// The ID database a radio holds, before it is read: its header, the bytes to read and about how long that takes.
#[derive(Clone, Debug, PartialEq)]
pub struct IddbSeen {
    pub header: iddb::Header,
    pub bytes: usize,
    pub secs: u64,
}

fn incomplete(e: LinkError) -> LinkError {
    LinkError::Incomplete(Box::new(e))
}

/// A block to send, and the radio's bytes of it now when the host knows them (a patch is made against those).
#[derive(Clone, Debug)]
pub struct Job {
    pub addr: usize,
    pub data: Vec<u8>,
    pub base: Option<Vec<u8>>,
}

/// The block of the settings area (codeplug-settings.md): one 4 KB sector no region covers.
const AREA_BLOCK: usize = SETTINGS_AREA.0;

/// The 4 KB blocks the regions touch, in address order.
fn blocks_of(regions: &[(usize, usize)]) -> Vec<usize> {
    let mut v: Vec<usize> = Vec::new();
    for &(a, b) in regions {
        let mut s = a / BLOCK * BLOCK;
        while s < b {
            v.push(s);
            s += BLOCK;
        }
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// Does one region hold the whole block?
fn covers(regions: &[(usize, usize)], a: usize) -> bool {
    regions.iter().any(|&(s, e)| s <= a && a + BLOCK <= e)
}

/// The block list with the settings area's block added, in address order.
fn with_area(mut v: Vec<usize>) -> Vec<usize> {
    v.push(AREA_BLOCK);
    v.sort_unstable();
    v.dedup();
    v
}

/// A copy of `block` when its CRC-32 is `crc` (what the radio's SUMS said), else `None`: only then is it the radio's.
fn known_block(block: Option<&[u8]>, crc: u32) -> Option<Vec<u8>> {
    block.filter(|b| b.len() == BLOCK && crc32fast::hash(b) == crc).map(<[u8]>::to_vec)
}

fn same_but_vfo(a: &[u8], b: &[u8], base: usize) -> bool {
    a.iter()
        .zip(b)
        .enumerate()
        .all(|(i, (x, y))| x == y || VFO_A.contains(&(base + i)))
}

impl<P: Read + Write> Radio<P> {
    /// CRC-32 and blank flag of each block, asking for runs of consecutive blocks together.
    fn sums_of(&mut self, addrs: &[usize]) -> Result<HashMap<usize, (u32, bool)>> {
        // the mask of blank blocks has 16 bits, whatever the radio says it takes
        let per = usize::from(self.checked_info()?.sums_per_request.clamp(1, 16));
        let mut out = HashMap::new();
        let mut i = 0;
        while i < addrs.len() {
            let mut n = 1;
            while i + n < addrs.len() && n < per && addrs[i + n] == addrs[i] + n * BLOCK {
                n += 1;
            }
            let s = self.codeplug_sums(addrs[i] as u32, n as u8)?;
            for k in 0..n {
                out.insert(addrs[i + k], (s.crcs[k], s.blank_mask & (1 << k) != 0));
            }
            i += n;
        }
        Ok(out)
    }

    fn block_bytes(&mut self, addr: usize, blank: bool) -> Result<Vec<u8>> {
        if blank {
            return Ok(vec![0xFF; BLOCK]);
        }
        match self.codeplug_read_block(addr as u32)? {
            Block::Blank => Ok(vec![0xFF; BLOCK]),
            Block::Data(d) => Ok(d),
        }
    }

    /// The blocks to send: each block the regions touch where what the image says differs from what the radio holds.
    /// A block the regions only partly cover keeps the radio's bytes outside them.
    pub fn plan_write(&mut self, image: &Image) -> Result<Vec<(usize, Vec<u8>)>> {
        Ok(self
            .plan_write_jobs(image, None)?
            .into_iter()
            .map(|j| (j.addr, j.data))
            .collect())
    }

    /// `plan_write`, with each block's base where the host knows what the radio holds: a blank block, one it just
    /// read to merge, or the block of `seen` (the image the edits started from) when its CRC-32 is the radio's.
    pub fn plan_write_jobs(&mut self, image: &Image, seen: Option<&Image>) -> Result<Vec<Job>> {
        let addrs = with_area(blocks_of(&REGIONS));
        let sums = self.sums_of(&addrs)?;
        let mut jobs = Vec::new();
        for a in addrs {
            let (crc, blank) = sums[&a];
            let (want, mut base) = if a == AREA_BLOCK || covers(&REGIONS, a) {
                (image.view(a, BLOCK).to_vec(), None)
            } else {
                let held = self.block_bytes(a, blank)?;
                let mut merged = held.clone();
                for &(s, e) in &REGIONS {
                    let (lo, hi) = (s.max(a), e.min(a + BLOCK));
                    if lo < hi {
                        merged[lo - a..hi - a].copy_from_slice(&image.bytes()[lo..hi]);
                    }
                }
                (merged, Some(held))
            };
            if crc32fast::hash(&want) == crc {
                continue;
            }
            if base.is_none() {
                base = if blank {
                    Some(vec![0xFF; BLOCK])
                } else {
                    known_block(seen.map(|i| i.view(a, BLOCK)), crc)
                };
            }
            jobs.push(Job { addr: a, data: want, base });
        }
        Ok(jobs)
    }

    /// The blocks whose bytes inside the regions and the settings area differ from `image` (the VFO A record aside).
    pub fn verify(&mut self, image: &Image) -> Result<Vec<usize>> {
        self.verify_with(image, true)
    }

    /// `verify`, with or without the settings area. The check that the radio still holds what was read leaves the
    /// area out: the radio's own menu changes its keys, and a write keeps those (`image_for_write`).
    fn verify_with(&mut self, image: &Image, area: bool) -> Result<Vec<usize>> {
        let mut addrs = blocks_of(&REGIONS);
        if area {
            addrs = with_area(addrs);
        }
        let sums = self.sums_of(&addrs)?;
        let mut bad = Vec::new();
        for a in addrs {
            let (crc, blank) = sums[&a];
            let want = image.view(a, BLOCK);
            if crc32fast::hash(want) == crc {
                continue;
            }
            let got = self.block_bytes(a, blank)?;
            let differs = a == AREA_BLOCK
                || REGIONS.iter().any(|&(s, e)| {
                    let (lo, hi) = (s.max(a), e.min(a + BLOCK));
                    lo < hi && !same_but_vfo(&got[lo - a..hi - a], &want[lo - a..hi - a], lo)
                });
            if differs {
                bad.push(a);
            }
        }
        Ok(bad)
    }

    /// `image` with its APRS records in a form this radio's firmware reads: before RadioFoundry's APRS_CPS it reads no
    /// frequency from one in the OpenGD77 CPS's form (open-firmware-cps.md 7.3.8). What was read from the radio stays as it is.
    fn with_its_aprs(&mut self, image: &Image) -> Result<Image> {
        if aprs_for_older(image, &Image::blank()).bytes() == image.bytes() || self.features()?.iter().any(|f| f == "APRS_CPS") {
            return Ok(image.clone());
        }
        let mut have = Image::blank();
        let addrs = blocks_of(&[(APRS_BASE, APRS_BASE + MAX_APRS * APRS_SIZE)]);
        let sums = self.sums_of(&addrs)?;
        for a in addrs {
            let held = self.block_bytes(a, sums[&a].1)?;
            have.bytes_mut()[a..a + BLOCK].copy_from_slice(&held);
        }
        Ok(aprs_for_older(image, &have))
    }

    /// `image` with the settings area as the radio should end up holding it (codeplug-settings.md 6, 7): the radio's
    /// own when the edit didn't change the area or the codeplug has none, or when the radio's is of a newer version;
    /// otherwise the radio's with only the keys the edit changed. `base` is the image the edits started from. Its APRS
    /// records are in a form the radio reads (`with_its_aprs`).
    pub fn image_for_write(&mut self, base: &Image, image: &Image) -> Result<Image> {
        let (_, blank) = self.sums_of(&[AREA_BLOCK])?[&AREA_BLOCK];
        let radio = self.block_bytes(AREA_BLOCK, blank)?;
        let mut out = self.with_its_aprs(image)?;
        kv::area_for_write(out.bytes_mut(), &radio, base.view(AREA_BLOCK, BLOCK))
            .map_err(LinkError::Settings)?;
        Ok(out)
    }

    /// Writes `image` to the radio. `base` is the image the edits started from (what was read): if the radio no longer
    /// holds it, nothing is written. After the write the radio is read back and checked against what was sent.
    /// `progress(done, total)` is called per block.
    pub fn write_image(
        &mut self,
        base: &Image,
        image: &Image,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<WriteReport> {
        let info = self.writable_info()?;
        let base = &self.with_its_aprs(base)?; // what an earlier write put there
        let changed = self.verify_with(base, false)?;
        if !changed.is_empty() {
            return Err(LinkError::RadioChanged(changed.len()));
        }
        let image = &self.image_for_write(base, image)?;
        let jobs = self.plan_write_jobs(image, Some(base))?;
        if jobs.is_empty() {
            return Ok(WriteReport {
                blocks: 0,
                stream_bytes: 0,
                patched: 0,
            });
        }
        let staged = info.staged_writes && jobs.len() <= usize::from(info.stage_max);
        self.codeplug_begin(staged)?;
        let (mut bytes, mut patched) = (0, 0);
        for (i, job) in jobs.iter().enumerate() {
            progress(i, jobs.len());
            let base = job.base.as_deref().filter(|_| info.patch_blocks);
            match self.codeplug_write_block_from(job.addr as u32, &job.data, usize::from(info.data_per_write), base) {
                Ok((n, was_patch)) => {
                    bytes += n;
                    patched += usize::from(was_patch);
                }
                Err(e) => {
                    let _ = self.codeplug_abort();
                    // Staged blocks are dropped. Without staging each block goes straight into the codeplug: those before
                    // this one are there, and this one may be, unless the radio refused it.
                    let untouched = staged || (i == 0 && matches!(e, LinkError::Status { .. }));
                    return Err(if untouched { e } else { incomplete(e) });
                }
            }
        }
        progress(jobs.len(), jobs.len());
        self.codeplug_commit(Duration::from_secs(10 + 2 * jobs.len() as u64)).map_err(incomplete)?;
        let bad = self.verify(image).map_err(incomplete)?;
        if !bad.is_empty() {
            return Err(incomplete(LinkError::VerifyFailed(bad.len())));
        }
        Ok(WriteReport {
            blocks: jobs.len(),
            stream_bytes: bytes,
            patched,
        })
    }

    /// Whether the radio still holds the codeplug it was read with (`image`), but for the VFO it is on and its own settings:
    /// that it is the same radio, not another on the cable.
    pub fn holds(&mut self, image: &Image) -> Result<bool> {
        let image = self.with_its_aprs(image)?;
        Ok(self.verify_with(&image, false)?.is_empty())
    }

    /// An image with only the header block of the radio's ID database; `None` without a database this editor can read, or
    /// with one that says it goes on past the radio's image.
    fn iddb_head(&mut self) -> Result<Option<(Image, iddb::Header)>> {
        let end = self.checked_info()?.image_end as usize;
        let mut img = Image::blank();
        let head = self.block_bytes(iddb::AREA1, false)?;
        img.bytes_mut()[iddb::AREA1..iddb::AREA1 + BLOCK].copy_from_slice(&head);
        let header = iddb::read_header(img.bytes());
        Ok(header.filter(|_| iddb::extent(img.bytes()) <= end).map(|h| (img, h)))
    }

    /// What reading the ID database would take: only its header and a few blocks are read, for the speed. Blocks in `known`
    /// (by address, `iddb_cache`) that the radio still holds need no reading.
    pub fn iddb_seen(&mut self, known: &HashMap<usize, Vec<u8>>) -> Result<Option<IddbSeen>> {
        let Some((img, header)) = self.iddb_head()? else { return Ok(None) };
        let addrs = blocks_of(&iddb::ranges(img.bytes()));
        let sums = self.sums_of(&addrs)?;
        let to_read: Vec<usize> = addrs
            .into_iter()
            .filter(|a| !sums[a].1 && known_block(known.get(a).map(Vec::as_slice), sums[a].0).is_none())
            .collect();
        // from all over it: its index at the front packs smaller than the names, and reads faster
        let n = to_read.len().min(5);
        let t = Instant::now();
        for i in 0..n {
            self.block_bytes(to_read[(2 * i + 1) * to_read.len() / (2 * n)], false)?;
        }
        let each = t.elapsed().as_secs_f64() / n.max(1) as f64;
        Ok(Some(IddbSeen { header, bytes: to_read.len() * BLOCK, secs: (each * to_read.len() as f64).ceil() as u64 }))
    }

    /// The radio's ID database, in an image that holds nothing else; `None` without one. `progress(done, total)` is called per
    /// block; `stop` ends it with `LinkError::Stopped`.
    pub fn read_iddb_until(
        &mut self,
        known: &HashMap<usize, Vec<u8>>,
        progress: &mut dyn FnMut(usize, usize),
        stop: &AtomicBool,
    ) -> Result<Option<Image>> {
        let Some((mut img, _)) = self.iddb_head()? else { return Ok(None) };
        let ranges = iddb::ranges(img.bytes());
        img.ensure(iddb::end(img.bytes()));
        let addrs = blocks_of(&ranges);
        let sums = self.sums_of(&addrs)?;
        for (i, &a) in addrs.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                return Err(LinkError::Stopped);
            }
            progress(i, addrs.len());
            let (crc, blank) = sums[&a];
            let block = match known_block(known.get(&a).map(Vec::as_slice), crc) {
                Some(b) if !blank => b,
                _ => self.block_bytes(a, blank)?,
            };
            // only the database's own bytes: what else is in its last block is the radio's
            for &(s, e) in &ranges {
                let (lo, hi) = (s.max(a), e.min(a + BLOCK));
                if lo < hi {
                    img.bytes_mut()[lo..hi].copy_from_slice(&block[lo - a..hi - a]);
                }
            }
        }
        progress(addrs.len(), addrs.len());
        // rewritten meanwhile, or not whole: better none than half of one
        let same = self.iddb_head()?.is_some_and(|(now, _)| {
            now.view(iddb::AREA1, 0x20) == img.view(iddb::AREA1, 0x20)
        });
        if !same {
            return Err(LinkError::Protocol("the ID database changed while it was read; read it again".into()));
        }
        Ok(Some(img))
    }

    /// The blocks of the ID database to send: each block its ranges touch where what the image says differs from
    /// what the radio holds (a block the database only partly fills keeps the radio's bytes after it). When anything
    /// changes the header's block is in the list (iddb-compact.md 4.3). The database is never read back first: it can
    /// be megabytes.
    pub fn plan_iddb(&mut self, image: &Image) -> Result<Vec<(usize, Vec<u8>)>> {
        Ok(self
            .plan_iddb_jobs(image, &HashMap::new())?
            .into_iter()
            .map(|j| (j.addr, j.data))
            .collect())
    }

    /// `plan_iddb`, with each block's base where the host knows what the radio holds: a blank block, one it read to
    /// merge, or one in `known` (an older copy of the radio's database, by address) whose CRC-32 is the radio's.
    pub fn plan_iddb_jobs(&mut self, image: &Image, known: &HashMap<usize, Vec<u8>>) -> Result<Vec<Job>> {
        let ranges = iddb::ranges(image.bytes());
        let addrs = blocks_of(&ranges);
        let sums = self.sums_of(&addrs)?;
        let held_base = |a: usize, crc: u32, blank: bool| -> Option<Vec<u8>> {
            if blank {
                Some(vec![0xFF; BLOCK])
            } else {
                known_block(known.get(&a).map(Vec::as_slice), crc)
            }
        };
        let mut jobs = Vec::new();
        for a in addrs {
            let (crc, blank) = sums[&a];
            let want = |lo: usize, hi: usize| -> Vec<u8> {
                (lo..hi).map(|i| image.bytes().get(i).copied().unwrap_or(0xFF)).collect()
            };
            let (next, base) = if covers(&ranges, a) {
                (want(a, a + BLOCK), held_base(a, crc, blank))
            } else {
                let held = self.block_bytes(a, blank)?;
                let mut merged = held.clone();
                for &(s, e) in &ranges {
                    let (lo, hi) = (s.max(a), e.min(a + BLOCK));
                    if lo < hi {
                        merged[lo - a..hi - a].copy_from_slice(&want(lo, hi));
                    }
                }
                (merged, Some(held))
            };
            if crc32fast::hash(&next) != crc {
                jobs.push(Job { addr: a, data: next, base });
            }
        }
        let head = iddb::AREA1 / BLOCK * BLOCK;
        if !jobs.is_empty() && !jobs.iter().any(|j| j.addr == head) {
            let (crc, blank) = match sums.get(&head) {
                Some(&s) => s,
                None => self.sums_of(&[head])?[&head],
            };
            let base = if blank {
                Some(vec![0xFF; BLOCK])
            } else {
                known_block(known.get(&head).map(Vec::as_slice), crc)
            };
            jobs.insert(0, Job { addr: head, data: image.view(head, BLOCK).to_vec(), base });
        }
        Ok(jobs)
    }

    /// Writes the ID database in `image` (what `iddb::write_n` or `erase` left there) in one direct session: the
    /// header's block first with the header erased, the rest, then the header's block as it should be, so a write cut
    /// short leaves no database rather than a new header over old records (iddb-compact.md 4.3). Read back after.
    /// `progress(done, total)` is called per block (the header's block counts twice).
    pub fn write_iddb(
        &mut self,
        image: &Image,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<WriteReport> {
        self.write_iddb_with(image, &HashMap::new(), progress)
    }

    /// `write_iddb`, sending a block as a patch of its entry in `known` (an older copy of the radio's database, by
    /// block address) when the radio takes patches and that copy's CRC-32 is the radio's.
    pub fn write_iddb_with(
        &mut self,
        image: &Image,
        known: &HashMap<usize, Vec<u8>>,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<WriteReport> {
        if iddb::hollow(image.bytes()) {
            return Err(LinkError::Protocol("the codeplug has only the header of an ID database, not its names; it was not written".into()));
        }
        let info = self.writable_info()?;
        let need = iddb::end(image.bytes());
        if need > info.image_end as usize {
            return Err(LinkError::IddbTooBig(need, info.image_end));
        }
        let jobs = self.plan_iddb_jobs(image, known)?;
        if jobs.is_empty() {
            return Ok(WriteReport {
                blocks: 0,
                stream_bytes: 0,
                patched: 0,
            });
        }
        let head = iddb::AREA1 / BLOCK * BLOCK;
        let (heads, rest): (Vec<_>, Vec<_>) = jobs.iter().cloned().partition(|j| j.addr == head);
        let last = heads.into_iter().next().expect("the header's block is planned");
        let mut first = last.data.clone();
        first[iddb::AREA1 - head..iddb::AREA1 - head + 0x20].fill(0xFF);
        // the header's block goes twice: its second write is a patch of the first
        let order: Vec<Job> = std::iter::once(Job { addr: head, data: first.clone(), base: last.base.clone() })
            .chain(rest)
            .chain(std::iter::once(Job { addr: head, data: last.data.clone(), base: Some(first) }))
            .collect();
        self.codeplug_begin(false)?;
        let (mut bytes, mut patched) = (0, 0);
        for (i, job) in order.iter().enumerate() {
            progress(i, order.len());
            let base = job.base.as_deref().filter(|_| info.patch_blocks);
            match self.codeplug_write_block_from(job.addr as u32, &job.data, usize::from(info.data_per_write), base) {
                Ok((n, was_patch)) => {
                    bytes += n;
                    patched += usize::from(was_patch);
                }
                Err(e) => {
                    let _ = self.codeplug_abort();
                    return Err(e);
                }
            }
        }
        progress(order.len(), order.len());
        self.codeplug_commit(Duration::from_secs(10))?;
        let addrs: Vec<usize> = jobs.iter().map(|j| j.addr).collect();
        let sums = self.sums_of(&addrs)?;
        let bad = jobs
            .iter()
            .filter(|j| sums[&j.addr].0 != crc32fast::hash(&j.data))
            .count();
        if bad > 0 {
            return Err(LinkError::VerifyFailed(bad));
        }
        Ok(WriteReport {
            blocks: order.len(),
            stream_bytes: bytes,
            patched,
        })
    }
}
