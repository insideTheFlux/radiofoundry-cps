// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Unsaved work kept across a restart. While the open codeplug has edits in no file and no radio, a copy of it is in
//! `RadioFoundry-CPS/drafts`; it goes when the edits are saved, written or given up. A copy that is still there at the
//! next start (the window was closed, the program or the computer stopped) is offered.
//!
//! Each running program has a draft of its own, named by a lock file it holds: two windows don't overwrite each other's,
//! and a draft whose lock is free belongs to a program that is gone. The copy is the whole codeplug with its secret keys, as
//! the backups are, so only the person's own account may read it.

use crate::doc::{Doc, Draft};
use crate::notice::many;
use eframe::egui;
use rfcps_core::Image;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAGIC: &[u8; 8] = b"RFCPSDR1";
/// How long after an edit the copy is written: typing makes one write, not one a letter.
const WAIT: Duration = Duration::from_millis(1500);
/// The biggest draft read: an image with the biggest ID database is far smaller.
const MAX_FILE: u64 = 256 * 1024 * 1024;

/// This program's own draft.
pub struct Drafts {
    dir: PathBuf,
    id: String,
    /// Held while the program runs.
    lock: Option<File>,
    /// The codeplug and its edit the copy holds.
    kept: Option<(u64, u64)>,
    due: Option<Instant>,
}

/// A draft a program that is gone left behind.
pub struct Found {
    path: PathBuf,
    /// Held while it is offered, so another window doesn't offer it too.
    lock: File,
    pub source: String,
    pub what: String,
    /// Seconds since 1970.
    pub at: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A file only the person's account may read (on Windows the home folder already sees to that).
fn private(path: &Path) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.create(true).write(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path)
}

fn lock_of(draft: &Path) -> PathBuf {
    draft.with_extension("lock")
}

/// The header and the codeplug of a draft; `None` when it is cut short or not one of ours.
fn parse(data: &[u8]) -> Option<(serde_json::Value, &[u8])> {
    let (body, sum) = data.split_at_checked(data.len().checked_sub(4)?)?;
    if rfcps_core::kv::crc32(body).to_le_bytes() != sum {
        return None;
    }
    let rest = body.strip_prefix(MAGIC)?;
    let (len, rest) = rest.split_at_checked(4)?;
    let (head, image) = rest.split_at_checked(u32::from_le_bytes(len.try_into().ok()?) as usize)?;
    Some((serde_json::from_slice(head).ok()?, image))
}

fn read(path: &Path) -> Option<Vec<u8>> {
    std::fs::metadata(path).ok().filter(|m| m.len() <= MAX_FILE)?;
    std::fs::read(path).ok()
}

impl Drafts {
    /// `None` when the folder can't be written: the program works without drafts.
    pub fn open(dir: PathBuf) -> Option<Self> {
        std::fs::create_dir_all(&dir).ok()?;
        for n in 0..100 {
            let id = format!("{}-{}-{n}", now(), std::process::id());
            let path = dir.join(format!("{id}.lock"));
            let Ok(lock) = OpenOptions::new().write(true).create_new(true).open(&path) else { continue };
            lock.try_lock().ok()?;
            return Some(Self { dir, id, lock: Some(lock), kept: None, due: None });
        }
        None
    }

    fn path(&self) -> PathBuf {
        self.dir.join(format!("{}.draft", self.id))
    }

    /// The drafts of programs that are gone, the newest first. Locks no draft goes with are cleared away.
    pub fn found(&self) -> Vec<Found> {
        let Ok(files) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out = Vec::new();
        for path in files.flatten().map(|f| f.path()) {
            if path.file_stem().is_some_and(|s| s == self.id.as_str()) {
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
            if ext == "lock" && !path.with_extension("draft").exists() {
                if OpenOptions::new().write(true).open(&path).is_ok_and(|f| f.try_lock().is_ok()) {
                    let _ = std::fs::remove_file(&path);
                }
                continue;
            }
            if ext != "draft" {
                continue;
            }
            let Ok(lock) = OpenOptions::new().write(true).create(true).truncate(false).open(lock_of(&path)) else { continue };
            if lock.try_lock().is_err() {
                continue; // another window's, at work
            }
            // one that can't be read is left alone: nothing here can say what is in it
            let Some(data) = read(&path) else { continue };
            let Some((head, _)) = parse(&data) else { continue };
            let text = |k: &str| head[k].as_str().unwrap_or_default().to_string();
            out.push(Found { source: text("source"), what: text("what"), at: head["at"].as_u64().unwrap_or(0), path, lock });
        }
        out.sort_by_key(|f| std::cmp::Reverse(f.at));
        out
    }

    /// Call every frame: writes the copy a moment after an edit, and takes it away once nothing is unsaved.
    pub fn follow(&mut self, doc: Option<&mut Doc>, serial: u64, ctx: &egui::Context) -> Result<(), String> {
        let Some(doc) = doc else {
            self.forget();
            return Ok(());
        };
        if !doc.unsaved() {
            self.forget();
            return Ok(());
        }
        if self.kept == Some((serial, doc.generation)) {
            return Ok(());
        }
        let due = *self.due.get_or_insert_with(|| Instant::now() + WAIT);
        let left = due.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            ctx.request_repaint_after(left);
            return Ok(());
        }
        self.keep(doc, serial)
    }

    /// Writes the copy now, when there is something new to keep.
    pub fn keep(&mut self, doc: &mut Doc, serial: u64) -> Result<(), String> {
        self.due = None;
        let key = Some((serial, doc.generation));
        if !doc.unsaved() || self.kept == key {
            return Ok(());
        }
        let cp = &doc.cp;
        let what = format!("{}, {}, {}", many(cp.channels.len(), "channel"), many(cp.zones.len(), "zone"), many(cp.contacts.len(), "contact"));
        let Draft { image, area, long } = doc.to_draft();
        // with what the edits of the radio's name and IDs are counted from: they count after a restart too
        let head = serde_json::json!({ "source": doc.source, "what": what, "at": now(), "opened": doc.opened.to_bytes(), "area": area, "long": long }).to_string();
        let mut data = MAGIC.to_vec();
        data.extend_from_slice(&(head.len() as u32).to_le_bytes());
        data.extend_from_slice(head.as_bytes());
        data.extend_from_slice(image.bytes());
        data.extend_from_slice(&rfcps_core::kv::crc32(&data).to_le_bytes());
        // never half written: made beside the copy, then put in its place
        let (path, tmp) = (self.path(), self.path().with_extension("tmp"));
        let done = private(&tmp).and_then(|mut f| f.write_all(&data).and_then(|()| crate::files::flush(&f))).and_then(|()| std::fs::rename(&tmp, &path));
        // not tried again before the next edit
        self.kept = key;
        done.map_err(|e| format!("Unsaved work could not be kept in {}: {e}", self.dir.display()))
    }

    fn forget(&mut self) {
        self.due = None;
        if self.kept.take().is_some() {
            let _ = std::fs::remove_file(self.path());
        }
    }
}

impl Drop for Drafts {
    fn drop(&mut self) {
        // the lock goes with the program; its file stays only beside a draft
        drop(self.lock.take());
        if !self.path().exists() {
            let _ = std::fs::remove_file(self.dir.join(format!("{}.lock", self.id)));
        }
    }
}

impl Found {
    /// The codeplug of the draft: unsaved, and not known to be what any radio holds.
    pub fn restore(&self) -> Result<Doc, String> {
        let gone = || format!("The unsaved work in {} can't be read.", self.path.display());
        let data = read(&self.path).ok_or_else(gone)?;
        let (head, image) = parse(&data).ok_or_else(gone)?;
        let bytes = |key: &str| -> Option<Vec<u8>> { head[key].as_array()?.iter().map(|x| x.as_u64()?.try_into().ok()).collect() };
        let mut d = Doc::from_draft(Draft { image: Image::from_bytes(image), area: bytes("area"), long: bytes("long") }, self.source.clone());
        // a draft of an older version doesn't have it
        d.opened = bytes("opened").and_then(|b| rfcps_core::records::Identity::from_bytes(&b)).unwrap_or(d.opened);
        Ok(d)
    }

    pub fn delete(self) {
        let _ = std::fs::remove_file(&self.path);
        let path = lock_of(&self.path);
        drop(self.lock);
        let _ = std::fs::remove_file(path);
    }

    pub fn age(&self) -> String {
        ago(now().saturating_sub(self.at))
    }
}

fn ago(secs: u64) -> String {
    let n = |n: u64, one: &str| if n == 1 { format!("1 {one} ago") } else { format!("{n} {one}s ago") };
    match secs {
        0..60 => "just now".into(),
        60..3600 => n(secs / 60, "minute"),
        3600..86_400 => n(secs / 3600, "hour"),
        _ => n(secs / 86_400, "day"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rfcps_core::records::Channel;
    use rfcps_core::Codeplug;

    pub fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rfcps-drafts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn edited(name: &str) -> Doc {
        let mut d = Doc::from_image(Image::blank(), "club.bin".into());
        edit(&mut d, name);
        d
    }

    fn edit(d: &mut Doc, name: &str) {
        let before = d.cp.clone();
        let mut c = Channel::new(d.cp.channels.len() as u16 + 1, 146_520_000, 146_520_000);
        c.name = name.into();
        d.cp.channels.push(c);
        d.note(before, None);
    }

    fn files(d: &Path) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(d).unwrap().flatten().map(|f| f.path().extension().unwrap().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn restored_work_offers_its_id_database_with_a_write() {
        use rfcps_core::iddb;
        let dir = dir("iddb");
        let mut img = Image::blank();
        iddb::write_n(&mut img, &[iddb::Record { id: 9_990_001, text: "N0CALL".into() }], 16, usize::MAX).unwrap();
        let mut doc = Doc::from_image(img, "radio on x".into());
        edit(&mut doc, "Alpha");
        assert!(!doc.iddb_pending(), "the radio it was read from has it");
        let mut a = Drafts::open(dir.clone()).unwrap();
        a.keep(&mut doc, 1).unwrap();
        drop(a);
        let back = Drafts::open(dir.clone()).unwrap().found()[0].restore().unwrap();
        assert!(back.from_file && back.iddb_pending() && !back.iddb_changed);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn work_left_unsaved_is_found_and_restored_by_the_next_program() {
        let dir = dir("left");
        let mut a = Drafts::open(dir.clone()).unwrap();
        let mut doc = edited("Alpha");
        a.keep(&mut doc, 1).unwrap();
        // while it runs, another window leaves its draft alone
        let b = Drafts::open(dir.clone()).unwrap();
        assert!(b.found().is_empty());
        drop(a);
        let mut found = b.found();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].source.as_str(), found[0].what.as_str()), ("club.bin", "1 channel, 0 zones, 0 contacts"));
        assert_eq!(found[0].age(), "just now");
        // and a third doesn't offer what the second is offering
        assert!(Drafts::open(dir.clone()).unwrap().found().is_empty());
        let mut back = found[0].restore().unwrap();
        assert_eq!(back.cp, doc.cp);
        assert!(back.unsaved() && back.from_file);
        back.mark_file_saved();
        assert!(!back.unsaved());
        found.remove(0).delete();
        assert!(b.found().is_empty());
        drop(b);
        assert!(files(&dir).is_empty(), "nothing is left behind");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// More systems than the settings area holds: a file has none of that edit, a restart keeps it.
    #[test]
    fn settings_too_many_for_a_file_are_restored() {
        use rfcps_core::systems::{EntryBody, SysEntry, System, SYSTEM_P25_TRUNK};
        let dir = dir("long");
        let mut a = Drafts::open(dir.clone()).unwrap();
        let mut doc = edited("Alpha");
        let before = doc.cp.clone();
        for n in 1..=3 {
            let mut s = System::new(SYSTEM_P25_TRUNK, &format!("Sys {n}"));
            s.number = n;
            for k in 0..80u8 {
                let body = EntryBody::P25Control { iden: 1, chan_no: u16::from(k), rx_hz: 851_000_000, tx_hz: 0 };
                s.entries.push(SysEntry { cls: 0, group: 0, control: k == 0, flags: 0, body, raw: Vec::new() });
            }
            doc.cp.systems.push(s);
        }
        doc.note(before, None);
        assert!(Codeplug::decode(&doc.encoded()).systems.is_empty());
        assert!(doc.left_out()[0].contains("the settings area is full"), "{:?}", doc.left_out());
        a.keep(&mut doc, 1).unwrap();
        drop(a);
        let mut back = Drafts::open(dir.clone()).unwrap().found()[0].restore().unwrap();
        let sizes = |d: &Doc| d.cp.systems.iter().map(|s| (s.name.clone(), s.number, s.entries.len())).collect::<Vec<_>>();
        assert_eq!((sizes(&back), back.cp.channels.len()), (sizes(&doc), 1));
        assert!(back.unsaved() && !back.left_out().is_empty());
        // with two of them gone it fits, and a file has the third
        let before = back.cp.clone();
        back.cp.systems.truncate(1);
        back.cp.systems[0].entries.truncate(20);
        back.note(before, None);
        assert!(back.left_out().is_empty());
        assert_eq!(Codeplug::decode(&back.encoded()).systems[0].entries.len(), 20);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_restored_draft_knows_which_name_and_ids_were_edited() {
        let dir = dir("identity");
        let mut a = Drafts::open(dir.clone()).unwrap();
        let mut doc = edited("Alpha");
        let before = doc.cp.clone();
        doc.cp.general.radio_name = "Q1BBB".into();
        doc.note(before, None);
        a.keep(&mut doc, 1).unwrap();
        let path = a.path();
        drop(a);
        let b = Drafts::open(dir.clone()).unwrap();
        let back = b.found()[0].restore().unwrap();
        assert_eq!(back.opened, doc.opened);
        assert!(rfcps_core::records::Identity::of(&back.encoded()).edited(&back.opened).fields[0]);
        // one of an older version doesn't say: counted from what it holds
        let data = std::fs::read(&path).unwrap();
        let (mut head, image) = parse(&data).unwrap();
        head.as_object_mut().unwrap().remove("opened");
        let head = head.to_string();
        let mut old = [&MAGIC[..], &(head.len() as u32).to_le_bytes(), head.as_bytes(), image].concat();
        old.extend_from_slice(&rfcps_core::kv::crc32(&old).to_le_bytes());
        std::fs::write(&path, old).unwrap();
        let back = b.found()[0].restore().unwrap();
        assert_eq!((back.cp.general.radio_name.as_str(), back.opened), ("Q1BBB", rfcps_core::records::Identity::of(&back.encoded())));
        drop(b);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_copy_goes_once_the_edits_are_saved_or_undone() {
        let dir = dir("goes");
        let ctx = egui::Context::default();
        let mut a = Drafts::open(dir.clone()).unwrap();
        let mut doc = edited("Alpha");
        a.follow(Some(&mut doc), 1, &ctx).unwrap();
        assert_eq!(files(&dir), ["lock"], "not at once");
        a.due = Some(Instant::now());
        a.follow(Some(&mut doc), 1, &ctx).unwrap();
        assert_eq!(files(&dir), ["draft", "lock"]);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(a.path()).unwrap().permissions()) & 0o777, 0o600);
        doc.mark_file_saved();
        a.follow(Some(&mut doc), 1, &ctx).unwrap();
        assert_eq!(files(&dir), ["lock"]);
        edit(&mut doc, "Bravo");
        a.keep(&mut doc, 1).unwrap();
        doc.undo();
        a.follow(Some(&mut doc), 1, &ctx).unwrap();
        assert_eq!(files(&dir), ["lock"]);
        drop(a);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_draft_is_not_offered_and_not_deleted() {
        let dir = dir("damaged");
        let mut a = Drafts::open(dir.clone()).unwrap();
        a.keep(&mut edited("Alpha"), 1).unwrap();
        let path = a.path();
        drop(a);
        let whole = std::fs::read(&path).unwrap();
        for bad in [whole[..whole.len() / 2].to_vec(), Vec::new(), { let mut b = whole.clone(); b[5000] ^= 1; b }] {
            std::fs::write(&path, bad).unwrap();
            assert!(Drafts::open(dir.clone()).unwrap().found().is_empty());
            assert!(path.exists());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_age_is_said_in_words() {
        for (s, t) in [(5, "just now"), (60, "1 minute ago"), (7199, "1 hour ago"), (7200, "2 hours ago"), (200_000, "2 days ago")] {
            assert_eq!(ago(s), t);
        }
    }
}
