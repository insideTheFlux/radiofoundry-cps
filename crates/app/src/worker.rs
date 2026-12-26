// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Serial work on a thread of its own, so the window stays alive while a radio is read.

use crate::report;
use eframe::egui;
use rfcps_core::Image;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// What a read learned about the radio besides its codeplug, for the ID database: whether its firmware reads a format C
/// database (`None`: it did not say) and where its image ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RadioFacts {
    pub compact: Option<bool>,
    pub end: Option<usize>,
}

pub enum Msg {
    Facts(RadioFacts),
    /// The radio's VERSION; `None` when it did not say.
    Version(Option<rfcps_link::Version>),
    Progress(usize, usize),
    Done(Result<Image, String>),
    /// After `Done`: the ID database the radio holds, not read yet.
    Iddb(rfcps_link::IddbSeen),
}

pub enum IddbMsg {
    Progress(usize, usize),
    /// The database in an image that holds nothing else; `None` when the radio has none any more.
    Done(Result<Option<Image>, String>),
}

/// Opens the radio on `port`; its requests go in the problem report's log.
fn open(port: &str) -> Result<rfcps_link::Radio<impl std::io::Read + std::io::Write>, rfcps_link::LinkError> {
    report::note(&format!("opening {port}"));
    rfcps_link::open_watched(port, Some(report::watch()))
}

/// What the radio says it is, for the problem report too; `None` when it doesn't.
fn version<P: std::io::Read + std::io::Write>(radio: &mut rfcps_link::Radio<P>) -> Option<rfcps_link::Version> {
    let v = radio.version().ok()?;
    report::radio(&v);
    Some(v)
}

/// Reads the ID database of the radio on `port`, if it is the one that holds the codeplug `base`, on a new thread.
pub fn read_iddb(port: String, base: Image, ctx: egui::Context, stop: Arc<AtomicBool>) -> Receiver<IddbMsg> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let result = (|| {
            let mut radio = open(&port).map_err(|e| e.to_string())?;
            radio.ping().map_err(|e| e.to_string())?;
            if !radio.holds(&base).map_err(|e| e.to_string())? {
                return Err("the radio's codeplug is not the one that was read (another radio, or changed on the radio since). Read from the radio again first".to_string());
            }
            let end = radio.checked_info().map_err(|e| e.to_string())?.image_end;
            let known = crate::iddb_cache::load(&data_dir(), end);
            let mut progress = |d, t| {
                let _ = tx.send(IddbMsg::Progress(d, t));
                ctx.request_repaint();
            };
            let img = radio.read_iddb_until(&known, &mut progress, &stop).map_err(|e| e.to_string())?;
            if let Some(i) = &img {
                let _ = crate::iddb_cache::save(&data_dir(), end, i); // the next read or write is shorter
            }
            Ok(img)
        })();
        let _ = tx.send(IddbMsg::Done(result));
        ctx.request_repaint();
    });
    rx
}

/// Reads a radio's codeplug on a new thread. The receiver gets progress and then the result.
pub fn read_radio(port: String, ctx: egui::Context, stop: Arc<AtomicBool>) -> Receiver<Msg> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let result: Result<(), String> = (|| {
            let mut radio = open(&port).map_err(|e| e.to_string())?;
            radio.ping().map_err(|e| {
                format!("{e} (is it a RadioFoundry radio, switched on, on this port?)")
            })?;
            // the ID database format, the modes the radio runs and what it is: first, so a report has it if the read fails
            let version = version(&mut radio);
            let img = radio
                .read_image_until(
                    &mut |done, total| {
                        let _ = tx.send(Msg::Progress(done, total));
                        ctx.request_repaint();
                    },
                    &stop,
                )
                .map_err(|e| e.to_string())?;
            let facts = RadioFacts {
                compact: version.as_ref().map(|v| v.features.iter().any(|x| x == "IDDB_COMPACT")),
                end: radio.checked_info().ok().map(|i| i.image_end as usize),
            };
            report::note(&format!("read; the radio's image ends at {:#x}", facts.end.unwrap_or(0)));
            let _ = tx.send(Msg::Facts(facts));
            let _ = tx.send(Msg::Version(version));
            // the codeplug is shown at once; a radio that can't say what database it holds is read without it
            let _ = tx.send(Msg::Done(Ok(img)));
            ctx.request_repaint();
            let known = facts.end.map_or_else(Default::default, |end| crate::iddb_cache::load(&data_dir(), end as u32));
            if let Ok(Some(seen)) = radio.iddb_seen(&known) {
                let _ = tx.send(Msg::Iddb(seen));
            }
            Ok(())
        })();
        if let Err(e) = result {
            let _ = tx.send(Msg::Done(Err(e)));
        }
        drop(tx);
        ctx.request_repaint();
    });
    rx
}

pub enum WriteMsg {
    Phase(String),
    Progress(usize, usize),
    /// What the radio says of its room for an ID database, before one is sent.
    Facts(RadioFacts),
    Done(Result<WriteDone, WriteFailed>),
}

/// The identity a radio has after a write that kept its own, 0 or empty for none.
pub struct Kept {
    pub name: String,
    pub dmr_id: u32,
    /// The P25 and NXDN unit IDs, when the radio or the codeplug has one.
    pub units: Option<(u32, u16)>,
    /// What of it was edited in the codeplug, and so written as edited.
    pub edited: rfcps_core::records::Edited,
    /// The codeplug has no room for the radio's unit IDs: `units` are the codeplug's.
    pub units_full: bool,
}

pub struct WriteDone {
    pub blocks: usize,
    /// Blocks of the ID database sent (the header's counts twice); `None` when it was not part of the write.
    pub iddb_blocks: Option<usize>,
    /// Something to tell about how the database was written.
    pub iddb_note: Option<String>,
    /// The name and IDs the radio kept, when the write left it its identity.
    pub kept: Option<Kept>,
    /// The encryption keys the codeplug doesn't have: how many the radio kept, and how many went.
    pub keys: (usize, usize),
    pub backup: std::path::PathBuf,
}

/// What a failed write left on the radio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    /// What it held before.
    AsItWas,
    /// Some of the codeplug, perhaps.
    Part,
    /// The codeplug, but not its ID database.
    NoDatabase,
}

/// Why a write failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteFailed {
    /// The error. What follows its first line is more about it.
    pub text: String,
    /// Unless it is as it was, the next write can't ask for the codeplug that was read from the radio.
    pub left: Left,
    /// The codeplug the radio had, when it was saved.
    pub backup: Option<std::path::PathBuf>,
    /// It only stopped to ask: these keys of the radio would go, by the name of their system.
    pub keys: Vec<(String, usize)>,
}

impl From<String> for WriteFailed {
    fn from(text: String) -> Self {
        Self { text, left: Left::AsItWas, backup: None, keys: Vec::new() }
    }
}

/// A write to a radio.
pub struct Write {
    pub port: String,
    /// The codeplug the edits started from: read from the radio, opened from a file, or as it was last written.
    pub base: Image,
    /// `base` is what this radio held when it was read. Otherwise what it holds is unknown.
    pub from_radio: bool,
    pub image: Image,
    /// Its ID database goes along.
    pub iddb: bool,
    /// Leaves the radio its own name, IDs and boot text, but for what was edited in `image` since it had this identity.
    pub keep: Option<rfcps_core::records::Identity>,
    /// Takes keys from the radio whose systems the codeplug doesn't have: the person said so.
    pub drop_keys: bool,
}

pub enum SatMsg {
    Step(rfcps_link::SatStep),
    /// The error is a sentence for the window.
    Done(Result<(), String>),
}

/// Sends satellites (`rfcps_core::satellites::choose`) to the radio on `port`, on a new thread.
pub fn send_satellites(port: String, set: Vec<rfcps_core::satellites::Entry>, ctx: egui::Context) -> Receiver<SatMsg> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let say = |m| {
            let _ = tx.send(m);
            ctx.request_repaint();
        };
        let result = (|| {
            let mut radio = open(&port).map_err(|e| format!("Not sent: {e}."))?;
            radio.ping().map_err(|e| format!("Not sent: {e}. Is it a RadioFoundry radio, switched on, on this port?"))?;
            version(&mut radio);
            radio.write_satellites(&set, &mut |s| say(SatMsg::Step(s))).map_err(|e| e.to_string())
        })();
        say(SatMsg::Done(result));
    });
    rx
}

/// The program's own folder in the home folder: `RadioFoundry-CPS`.
pub fn data_dir() -> std::path::PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from);
    home.unwrap_or_else(|| std::path::PathBuf::from(".")).join("RadioFoundry-CPS")
}

/// Where a radio's codeplug is saved before every write: `RadioFoundry-CPS/backups` in the home folder.
pub fn backup_dir() -> std::path::PathBuf {
    data_dir().join("backups")
}

/// Saves a backup as `<name>.bin` in `dir`, or `<name>-2.bin` and so on when that is taken: a backup never replaces
/// another one, also with two writes in the same second. Returns the file it made.
fn save_backup(dir: &std::path::Path, name: &str, bytes: &[u8]) -> Result<std::path::PathBuf, String> {
    let mut n = 1;
    loop {
        let path = dir.join(if n == 1 { format!("{name}.bin") } else { format!("{name}-{n}.bin") });
        // create_new fails on a file that exists, so two running copies of the program can't pick the same name. It can
        // hold keys, so only the person's account may read it (on Windows the home folder sees to that).
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let f = match o.open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                n += 1;
                continue;
            }
            Err(e) => return Err(format!("could not save the backup {}: {e}", path.display())),
        };
        // on the disk before the radio is written. Half a backup is none, and doesn't stay.
        return match crate::files::fill(f, &path, bytes) {
            Ok(()) => Ok(path),
            Err(e) => Err(format!("could not save the backup {}: {e}", path.display())),
        };
    }
}

/// UTC date and time as `YYYYMMDD-HHMMSS`, for file names.
pub fn stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // days since 1970-01-01 to a civil date (H. Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let (y, doy) = (yoe + era * 400, doe - (365 * yoe + yoe / 4 - yoe / 100));
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// The file name a save proposes: the name of the image or backup file that is open (`source`), or "codeplug" for one that came
/// from a radio or is new, then the date and time, so a save doesn't land on an older one. A date an earlier save put at the
/// end, here or in the web editor, is replaced.
pub fn dated_name(source: &str, stamp: &str, end: &str) -> String {
    let path = std::path::Path::new(source);
    let is_image = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin") || e.eq_ignore_ascii_case("zip"));
    let stem = path.file_stem().filter(|_| is_image).map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut name = stem.as_str();
    // YYYYMMDD-HHMMSS, and the web editor's YYYY-MM-DD-HHMM
    for date in ["-00000000-000000", "-0000-00-00-0000"] {
        let at = name.len().saturating_sub(date.len());
        let dated = name.is_char_boundary(at)
            && name.len() >= date.len()
            && name[at..].bytes().zip(date.bytes()).all(|(c, d)| if d == b'0' { c.is_ascii_digit() } else { c == d });
        if dated {
            name = &name[..at];
        }
    }
    format!("{}-{stamp}{end}", if name.is_empty() { "codeplug" } else { name })
}

/// Refuses an ID database the radio has no room for before anything is written: the codeplug goes first, so it would be
/// on the radio when the database fails. A compact one for a radio that reads only the older format is cut on the way
/// (`send_iddb`).
fn iddb_fits<P: std::io::Read + std::io::Write>(
    radio: &mut rfcps_link::Radio<P>,
    image: &Image,
    end: usize,
    from_file: bool,
    say: &dyn Fn(WriteMsg),
) -> Result<(), String> {
    use rfcps_core::iddb;
    let compact = radio.reads_compact_iddb().ok();
    say(WriteMsg::Facts(RadioFacts { compact, end: Some(end) }));
    let h = iddb::read_header(image.bytes());
    let converted = compact == Some(false) && h.as_ref().is_some_and(|h| h.format == b'C');
    match h {
        Some(h) if !converted && iddb::overflow(image.bytes(), end).is_some() => Err(format!(
            "This codeplug's DMR ID database ({} names) is too big for this radio. Nothing was written.\n{}{}",
            h.count,
            if matches!(h.format, b'N' | b'C') { "On the ID Database tab, Cut to fit now keeps the names that fit." } else { "In its format it can only be removed, on the ID Database tab." },
            if from_file { " Or untick the ID database in the write window: the radio then keeps its own." } else { "" }
        )),
        _ => Ok(()),
    }
}

/// The ID database goes in a session of its own after the codeplug (iddb-compact.md 4.3). It is not part of the backup:
/// it can be megabytes, and the radio keeps its own copy only until it is replaced. `cache` is the folder that keeps the
/// last database written, so a refresh can go as patches of it (`iddb_cache`); `None` keeps none. Returns the blocks sent,
/// how many were patches, and a note.
fn send_iddb<P: std::io::Read + std::io::Write>(
    radio: &mut rfcps_link::Radio<P>,
    image: &Image,
    say: &dyn Fn(WriteMsg),
    cache: Option<&std::path::Path>,
) -> Result<(usize, usize, Option<String>), String> {
    use rfcps_core::iddb;
    let mut note = None;
    let mut image = std::borrow::Cow::Borrowed(image);
    // A compact database goes to a radio that reads only format N as format N (iddb-compact.md 6)
    let compact = iddb::read_header(image.bytes()).is_some_and(|h| h.format == b'C');
    if compact && radio.reads_compact_iddb().is_ok_and(|c| !c) {
        let end = radio.checked_info().map_or(usize::MAX, |i| i.image_end as usize);
        let mut n = image.clone().into_owned();
        if let Some(w) = iddb::convert(&mut n, b'N', end) {
            note = Some(if w.dropped > 0 {
                format!(
                    "This radio's firmware reads only the older ID database format, so it was written in that format.\n{} did not fit and {} left out. A firmware update makes room.",
                    crate::notice::many(w.dropped, "name"),
                    if w.dropped == 1 { "was" } else { "were" }
                )
            } else {
                "This radio's firmware reads only the older ID database format, so it was written in that format.".to_string()
            });
            image = std::borrow::Cow::Owned(n);
        }
    }
    say(WriteMsg::Phase("Writing the ID database…".into()));
    let end = radio.checked_info().ok().map(|i| i.image_end);
    let known = match (cache, end) {
        (Some(dir), Some(end)) => crate::iddb_cache::load(dir, end),
        _ => Default::default(),
    };
    let report = radio
        .write_iddb_with(&image, &known, &mut |d, t| say(WriteMsg::Progress(d, t)))
        .map_err(|e| e.to_string())?;
    // the radio holds this database now (the write was read back): keep it for the next refresh. A failure to keep it
    // costs only the saving.
    if let (Some(dir), Some(end)) = (cache, end) {
        let _ = crate::iddb_cache::save(dir, end, &image);
    }
    Ok((report.blocks, report.patched, note))
}

/// Writes a codeplug to a radio on a new thread: the radio's current codeplug is read and saved first (and the write
/// does not start if that fails), then the changed blocks are written and the radio is read back.
pub fn write_radio(write: Write, ctx: egui::Context) -> Receiver<WriteMsg> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let say = |m: WriteMsg| {
            if let WriteMsg::Phase(p) = &m {
                report::note(p);
            }
            let _ = tx.send(m);
            ctx.request_repaint();
        };
        let result: Result<WriteDone, WriteFailed> = (|| {
            let Write { port, base, from_radio, image, iddb, keep, drop_keys } = write;
            let from = if from_radio { "read from the radio" } else { "from a file, new or for the next radio" };
            report::note(&format!("writing a codeplug {from}; ID database too: {iddb}; keep the radio's identity: {}", keep.is_some()));
            let mut radio = open(&port).map_err(|e| e.to_string())?;
            radio.ping().map_err(|e| {
                format!("{e} (is it a RadioFoundry radio, switched on, on this port?)")
            })?;
            version(&mut radio);
            // a radio that can't store a codeplug: told before a backup is made
            let info = radio.writable_info().map_err(|e| e.to_string())?;
            if iddb {
                iddb_fits(&mut radio, &image, info.image_end as usize, !from_radio, &say)?;
            }
            // What the radio holds now, which is also the backup. The image to send keeps the radio's settings area
            // unless the edit changed a key (codeplug-settings.md 6), so a key changed from the radio's own menu does
            // not count as a difference.
            let mut current = radio
                .read_image(&mut |_, _| {})
                .map_err(|e| e.to_string())?;
            // the backup says nothing of a database it doesn't hold
            rfcps_core::iddb::drop_hollow(&mut current);
            let current = current;
            let (image, kept) = if let Some(opened) = keep {
                use rfcps_core::{modes::unit_ids, records};
                let sent = records::keep_identity(&image, &current, Some(&opened));
                // what goes to the radio: its own, with what was edited as edited
                let g = records::decode_general(sent.image.bytes());
                let (own, file) = (unit_ids(sent.image.bytes()), unit_ids(image.bytes()));
                let units = [&own, &file].iter().any(|s| s.p25_unit_id != 0 || s.nxdn_unit_id != 0);
                let kept = Kept {
                    name: g.radio_name,
                    dmr_id: g.dmr_id,
                    units: units.then_some((own.p25_unit_id, own.nxdn_unit_id)),
                    edited: records::Identity::of(&image).edited(&opened),
                    units_full: sent.units_full,
                };
                (sent.image, Some(kept))
            } else {
                (image, None)
            };
            // A codeplug from a file mostly has no keys: the radio keeps its own, and none goes without a word. One read
            // from this radio changes only the keys that were edited.
            let mut image = image;
            let keys = if from_radio { Default::default() } else { rfcps_core::radio_keys::keep(image.bytes_mut(), current.bytes(), base.bytes()) };
            let gone: usize = keys.gone.iter().map(|(_, n)| n).sum();
            report::note(&format!("keys the codeplug doesn't have: {} kept, {gone} would go", keys.kept));
            if gone > 0 && !drop_keys {
                return Err(WriteFailed { keys: keys.gone, ..String::from("Keys of the radio would go. Nothing was written.").into() });
            }
            let (image, keys) = (image, (keys.kept, gone));
            // The blocks of the ID database sent, when it goes along, and something to tell about it.
            let send_db = |radio: &mut rfcps_link::Radio<_>, backup: Option<&std::path::PathBuf>| {
                if !iddb {
                    return Ok((None, None));
                }
                match send_iddb(radio, &image, &say, Some(&data_dir())) {
                    Ok((blocks, patched, note)) => {
                        report::note(&format!("of the ID database: {blocks} blocks, {patched} of them as patches"));
                        Ok((Some(blocks), note))
                    }
                    Err(text) => Err(WriteFailed { left: Left::NoDatabase, backup: backup.cloned(), ..text.into() }),
                }
            };
            let basis = if from_radio { &base } else { &current };
            let sent = radio.image_for_write(basis, &image).map_err(|e| e.to_string())?;
            // Nothing differs: no backup and no write. (The blocks' checksums are compared, which is quick.)
            let differs = radio.verify(&sent).map_err(|e| e.to_string())?;
            // The ID database goes in a session of its own after the codeplug (iddb-compact.md 4.3). It is not part of
            // the backup: it can be megabytes, and the radio keeps its own copy only until it is replaced.
            if differs.is_empty() {
                let (iddb_blocks, iddb_note) = send_db(&mut radio, None)?;
                return Ok(WriteDone {
                    blocks: 0,
                    iddb_blocks,
                    iddb_note,
                    kept,
                    keys,
                    backup: std::path::PathBuf::new(),
                });
            }
            say(WriteMsg::Phase(
                "Saving a backup of the radio's codeplug…".into(),
            ));
            let dir = backup_dir();
            std::fs::create_dir_all(&dir)
                .map_err(|e| format!("could not make {}: {e}", dir.display()))?;
            let name = port
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("radio")
                .to_string();
            let backup = save_backup(&dir, &format!("codeplug-{}-{name}", stamp()), current.bytes())?;
            say(WriteMsg::Phase("Writing to the radio…".into()));
            let report = radio
                .write_image(basis, &image, &mut |d, t| say(WriteMsg::Progress(d, t)))
                .map_err(|e| {
                    let (text, left) = match e {
                        rfcps_link::LinkError::Incomplete(why) => (why.to_string(), Left::Part),
                        e => (e.to_string(), Left::AsItWas),
                    };
                    WriteFailed { left, backup: Some(backup.clone()), ..text.into() }
                })?;
            report::note(&format!("written: {} blocks", report.blocks));
            let (iddb_blocks, iddb_note) = send_db(&mut radio, Some(&backup))?;
            Ok(WriteDone {
                blocks: report.blocks,
                iddb_blocks,
                iddb_note,
                kept,
                keys,
                backup,
            })
        })();
        say(WriteMsg::Done(result));
    });
    rx
}

#[cfg(test)]
mod tests {
    use rfcps_core::iddb::{self, Options, Record};
    use rfcps_core::Image;
    use rfcps_link::{fake::FakeRadio, Radio};

    #[test]
    fn a_save_proposes_the_open_files_name_with_a_new_date() {
        let name = |source| super::dated_name(source, "20261222-101500", ".bin");
        // not from an image file
        for source in ["", "new codeplug", "radio on /dev/ttyUSB0", "radio on COM3", "CSV import"] {
            assert_eq!(name(source), "codeplug-20261222-101500.bin", "{source:?}");
        }
        assert_eq!(name("/home/u/Club radios.bin"), "Club radios-20261222-101500.bin");
        assert_eq!(name("DM32UV_Backup_2026-12-20.zip"), "DM32UV_Backup_2026-12-20-20261222-101500.bin");
        // an earlier save's date goes, this editor's or the web editor's; other digits stay
        assert_eq!(name("/home/u/club-20261221-235959.BIN"), "club-20261222-101500.bin");
        assert_eq!(name("dm32-codeplug-2026-12-21-2359.bin"), "dm32-codeplug-20261222-101500.bin");
        assert_eq!(name("-20261221-235959.bin"), "codeplug-20261222-101500.bin");
        assert_eq!(name("field day 2026.bin"), "field day 2026-20261222-101500.bin");
        assert_eq!(name("\u{4e2d}\u{7ee7}\u{53f0}\u{4e2d}\u{7ee7}\u{53f0}.bin"), "\u{4e2d}\u{7ee7}\u{53f0}\u{4e2d}\u{7ee7}\u{53f0}-20261222-101500.bin");
        assert_eq!(super::dated_name("a.bin", "20261222-101500", "-chirp.csv"), "a-20261222-101500-chirp.csv");
    }

    #[test]
    fn a_backup_never_replaces_another() {
        let dir = std::env::temp_dir().join(format!("rfcps-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let name = "codeplug-20261222-101500-ttyUSB0";
        for (bytes, file) in [(b"one", ""), (b"two", "-2"), (b"thr", "-3")] {
            assert_eq!(super::save_backup(&dir, name, bytes).unwrap(), dir.join(format!("{name}{file}.bin")));
        }
        assert_eq!(std::fs::read(dir.join(format!("{name}.bin"))).unwrap(), b"one");
        assert_eq!(std::fs::read(dir.join(format!("{name}-2.bin"))).unwrap(), b"two");
        // a folder that isn't there is an error, not another try
        // it can hold keys
        #[cfg(unix)]
        for f in std::fs::read_dir(&dir).unwrap() {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(f.unwrap().metadata().unwrap().permissions().mode() & 0o077, 0, "only the person's account reads it");
        }
        assert!(super::save_backup(&dir.join("gone"), name, b"x").unwrap_err().contains("could not save the backup"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn compact_image() -> Image {
        let recs: Vec<Record> = (1..=200).map(|i| Record { id: 5000 + i, text: format!("K{i}ABC Name {i}") }).collect();
        let mut img = Image::blank();
        iddb::write(&mut img, &recs, Options { format: b'C', ..Default::default() }).unwrap();
        img
    }

    fn radio(features: &str) -> Radio<FakeRadio> {
        let mut f = FakeRadio::new(Image::blank().bytes());
        f.serve_iddb = true;
        f.features = features.into();
        Radio::new(f)
    }

    fn big_db(change: bool) -> Image {
        let mut recs: Vec<Record> = (0..3000).map(|i| Record { id: 5000 + i, text: format!("K{i}ABC Name {i}") }).collect();
        if change {
            recs[10].text = "Changed Name".into();
            recs.remove(40);
        }
        let mut img = Image::blank();
        iddb::write(&mut img, &recs, Options { format: b'C', ..Default::default() }).unwrap();
        img
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rfcps-worker-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// The codeplug goes first, so a database that can't follow has to be known before.
    #[test]
    fn a_database_without_room_in_the_radio_is_refused_before_anything_is_written() {
        let facts = std::cell::Cell::new(None);
        let say = |m: super::WriteMsg| {
            if let super::WriteMsg::Facts(f) = m {
                facts.set(Some(f));
            }
        };
        let db = big_db(false);
        let end = iddb::extent(db.bytes());
        let mut r = radio("FM,DMR,CPS_FAST,IDDB_COMPACT");
        assert!(super::iddb_fits(&mut r, &db, end, true, &say).is_ok());
        let e = super::iddb_fits(&mut r, &db, end - 1, true, &say).unwrap_err();
        assert!(e.contains("(3000 names) is too big for this radio. Nothing was written.") && e.contains("Cut to fit") && e.contains("untick"), "{e}");
        assert!(!super::iddb_fits(&mut r, &db, end - 1, false, &say).unwrap_err().contains("untick"), "read from this radio: no box");
        // the ID Database tab learns the radio's room from it
        assert_eq!(facts.get(), Some(super::RadioFacts { compact: Some(true), end: Some(end - 1) }));
        // no database at all: an erase always fits
        assert!(super::iddb_fits(&mut r, &Image::blank(), 0x5_0000, true, &say).is_ok());
        // a radio that reads only the older format gets it converted and cut on the way
        let mut old = radio("FM,DMR,CPS_FAST");
        assert!(super::iddb_fits(&mut old, &db, end - 1, true, &say).is_ok());
        assert!(r.port_mut().written_blocks.is_empty() && old.port_mut().written_blocks.is_empty());
    }

    #[test]
    fn a_refresh_goes_as_patches_of_the_database_written_before() {
        let dir = temp_dir("refresh");
        let mut r = radio("FM,DMR,CPS_FAST,IDDB_COMPACT");
        r.port_mut().patch_blocks = true;
        let (first_blocks, first_patched, _) = super::send_iddb(&mut r, &big_db(false), &|_| {}, Some(&dir)).unwrap();
        assert!(first_blocks > 2);
        assert_eq!(first_patched, 0, "nothing was kept yet, so the first write is plain");
        let end = r.checked_info().unwrap().image_end;
        assert!(crate::iddb_cache::file(&dir, end).exists(), "the written database is kept");
        let next = big_db(true);
        let (blocks, patched, _) = super::send_iddb(&mut r, &next, &|_| {}, Some(&dir)).unwrap();
        assert!(patched > 0 && blocks > 2, "{patched} of {blocks} as patches");
        let got = Image::from_bytes(r.port_mut().image());
        assert_eq!(iddb::read(got.bytes()), iddb::read(next.bytes()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_radio_without_patches_or_a_cache_is_sent_plain_blocks() {
        let dir = temp_dir("plain");
        // no patches on the radio: the cache is kept but not used as a base
        let mut r = radio("FM,DMR,CPS_FAST,IDDB_COMPACT");
        super::send_iddb(&mut r, &big_db(false), &|_| {}, Some(&dir)).unwrap();
        let (_, patched, _) = super::send_iddb(&mut r, &big_db(true), &|_| {}, Some(&dir)).unwrap();
        assert_eq!(patched, 0);
        // a radio that takes patches but no cache folder
        let mut r = radio("FM,DMR,CPS_FAST,IDDB_COMPACT");
        r.port_mut().patch_blocks = true;
        super::send_iddb(&mut r, &big_db(false), &|_| {}, None).unwrap();
        let (_, patched, _) = super::send_iddb(&mut r, &big_db(true), &|_| {}, None).unwrap();
        assert!(patched <= 1, "only the header block's second write may be a patch: {patched}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_cache_of_another_database_is_not_trusted() {
        let dir = temp_dir("stale");
        let mut r = radio("FM,DMR,CPS_FAST,IDDB_COMPACT");
        r.port_mut().patch_blocks = true;
        super::send_iddb(&mut r, &big_db(false), &|_| {}, Some(&dir)).unwrap();
        let end = r.checked_info().unwrap().image_end;
        // the radio's database is replaced by something else (another program wrote it): the kept copy no longer matches
        let mut other = Image::blank();
        let recs: Vec<Record> = (0..3000).map(|i| Record { id: 9000 + i, text: format!("X{i}ZZZ Other {i}") }).collect();
        iddb::write(&mut other, &recs, Options { format: b'C', ..Default::default() }).unwrap();
        r.write_iddb(&other, &mut |_, _| {}).unwrap();
        assert!(crate::iddb_cache::file(&dir, end).exists());
        let next = big_db(true);
        let (_, patched, _) = super::send_iddb(&mut r, &next, &|_| {}, Some(&dir)).unwrap();
        assert!(patched <= 1, "{patched}");
        let got = Image::from_bytes(r.port_mut().image());
        assert_eq!(iddb::read(got.bytes()), iddb::read(next.bytes()), "the write is right whatever the copy said");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_compact_database_goes_to_an_old_radio_as_format_n() {
        let mut r = radio("FM,DMR,CPS_FAST");
        let (blocks, _, note) = super::send_iddb(&mut r, &compact_image(), &|_| {}, None).unwrap();
        assert!(blocks > 0);
        assert!(note.unwrap().contains("older ID database format"));
        let got = Image::from_bytes(r.port_mut().image());
        let h = iddb::read_header(got.bytes()).unwrap();
        assert_eq!((h.format, h.count), (b'N', 200));
        assert_eq!(iddb::read(got.bytes()).len(), 200);
    }

    #[test]
    fn a_compact_database_goes_to_a_radio_that_reads_it_as_it_is() {
        let mut r = radio("FM,DMR,CPS_FAST,IDDB_COMPACT");
        let (_, _, note) = super::send_iddb(&mut r, &compact_image(), &|_| {}, None).unwrap();
        assert!(note.is_none());
        let got = Image::from_bytes(r.port_mut().image());
        assert_eq!(iddb::read_header(got.bytes()).unwrap().format, b'C');
    }

    #[test]
    fn the_stamp_is_a_date_and_a_time() {
        let s = super::stamp();
        assert_eq!(s.len(), 15);
        assert_eq!(&s[8..9], "-");
        assert!(s[..4].parse::<u32>().unwrap() >= 2026);
    }
}
