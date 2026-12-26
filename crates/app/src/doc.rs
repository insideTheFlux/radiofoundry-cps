// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! The open codeplug: the image it came from, the decoded model being edited, and the undo history.

use crate::notice::many;
use eframe::egui;
use rfcps_core::image::SETTINGS_AREA;
use rfcps_core::kv::{decode_sector, AreaState};
use rfcps_core::records::Identity;
use rfcps_core::{Codeplug, Image};
use std::time::{Duration, Instant};

const UNDO_LIMIT: usize = 200;
const COALESCE: Duration = Duration::from_millis(900);

/// One step of history: the model as it was, and the image too when the step changed the ID database (which lives in
/// the base image, so an undo of it has to bring the image back).
struct Snap {
    cp: Codeplug,
    base: Option<Image>,
    opened: Identity,
}

/// A codeplug as a copy of unsaved work keeps it: an image, and beside it what an image can't hold.
pub struct Draft {
    pub image: Image,
    /// The settings area that was there, when the edits can't go into it. They are in an empty one then.
    pub area: Option<Vec<u8>>,
    /// The settings area the edits need, when it is longer than an image's.
    pub long: Option<Vec<u8>>,
}

/// How an edited codeplug stands to its image, at one edit.
struct Look {
    generation: u64,
    differs: bool,
    left_out: Vec<String>,
}

pub struct Doc {
    pub source: String,
    pub base: Image,
    pub cp: Codeplug,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    last_push: Option<(Instant, Option<egui::Id>)>,
    /// Bumped on every edit, undo and redo.
    pub generation: u64,
    dirty_at: Option<(u64, bool)>,
    /// The image last saved to a file (or written to the radio): what "unsaved changes" is measured against. The
    /// write to the radio is measured against `base` instead, so saving a file never switches the write off.
    saved: Image,
    look: Option<Look>,
    /// Opened from a file and not yet written to a radio: the radio's own codeplug is unknown, so writing it is
    /// allowed even with no edits, and the write is measured against what the radio holds at that moment.
    pub from_file: bool,
    /// The ID database is not the one the radio is known to have (or the file had): it was changed or removed here. An undo
    /// takes that back.
    pub iddb_changed: bool,
    /// The image with the ID database the radio is known to have, as this codeplug counts it: none when the radio's was not
    /// read. An undo back to it leaves nothing to send.
    synced: Image,
    /// The radio's name, IDs and boot text as this codeplug was opened, or as it was last written: what was edited since goes
    /// into the next radio even when that one keeps its own. It goes back with an undo: an edit undone is no edit.
    pub opened: Identity,
    /// The firmware features of the radio this codeplug was read from (VERSION's `features=`), which say the channel
    /// modes it runs. `None` for a file, a new codeplug, or a radio that did not say: every mode is then offered.
    pub radio_features: Option<Vec<String>>,
}

impl Doc {
    pub fn from_image(mut image: Image, source: String) -> Self {
        // read from a radio, or a backup or file made from such a read: its database is not here
        rfcps_core::iddb::drop_hollow(&mut image);
        let cp = Codeplug::decode(&image);
        let (base_copy, synced) = (image.clone(), image.clone());
        Self {
            opened: Identity::of(&image),
            source,
            base: image,
            cp,
            undo: Vec::new(),
            redo: Vec::new(),
            last_push: None,
            generation: 0,
            dirty_at: None,
            saved: base_copy,
            look: None,
            from_file: false,
            iddb_changed: false,
            synced,
            radio_features: None,
        }
    }

    /// Call after the UI ran, with the model as it was before: records the edit for undo. Typing in one field
    /// counts as one edit.
    pub fn note(&mut self, before: Codeplug, focus: Option<egui::Id>) {
        if self.cp == before {
            return;
        }
        // so the window shows what a file and a radio get
        rfcps_core::modes::sync(&mut self.cp);
        if self.cp == before {
            return;
        }
        let now = Instant::now();
        let same = matches!(self.last_push, Some((t, f)) if now.duration_since(t) < COALESCE && f == focus && focus.is_some());
        if !same {
            self.undo.push(Snap { cp: before, base: None, opened: self.opened });
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.last_push = Some((now, focus));
        self.redo.clear();
        self.generation += 1;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// A codeplug that came from no radio: a file, a new one, restored work. What the radio holds is unknown.
    pub fn from_file(image: Image, source: String) -> Self {
        Self { from_file: true, ..Self::from_image(image, source) }
    }

    /// Whether a write has the ID database to deal with: it was changed here, or the codeplug has one and the radio may
    /// hold another. A codeplug without one, from a file, leaves the radio's alone. Only the blocks that differ are sent.
    pub fn iddb_pending(&self) -> bool {
        self.iddb_changed || (self.from_file && self.cp.iddb.is_some())
    }

    /// Takes the history step `snap` back, returning what it replaces (for the other stack).
    fn swap(&mut self, snap: Snap) -> Snap {
        let now = Snap {
            cp: std::mem::replace(&mut self.cp, snap.cp),
            base: snap.base.as_ref().map(|_| self.base.clone()),
            opened: std::mem::replace(&mut self.opened, snap.opened),
        };
        if let Some(b) = snap.base {
            self.base = b;
            self.iddb_changed = !same_iddb(&self.base, &self.synced);
        }
        self.last_push = None;
        self.generation += 1;
        now
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            let now = self.swap(prev);
            self.redo.push(now);
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let now = self.swap(next);
            self.undo.push(now);
        }
    }

    /// Changes the ID database, which lives in the base image: `f` edits a copy of the image, and the step can be
    /// undone like any edit. The model's header follows.
    pub fn change_iddb<R>(&mut self, f: impl FnOnce(&mut Image) -> R) -> R {
        let (cp, base) = (self.cp.clone(), self.base.clone());
        let r = f(&mut self.base);
        self.cp.iddb = rfcps_core::iddb::read_header(self.base.bytes());
        self.undo.push(Snap { cp, base: Some(base), opened: self.opened });
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.last_push = None;
        self.iddb_changed = true;
        self.generation += 1;
        r
    }

    /// Takes in the ID database read from the radio this codeplug came from (`db`, an image that holds only that). It is what
    /// the radio has: no edit, nothing unsaved and nothing to write. Not after an edit of the database here.
    pub fn take_iddb(&mut self, db: &Image) -> bool {
        if self.iddb_changed || self.from_file {
            return false;
        }
        for img in [&mut self.base, &mut self.saved, &mut self.synced] {
            for (a, b) in rfcps_core::iddb::ranges(db.bytes()) {
                img.ensure(b);
                img.bytes_mut()[a..b].copy_from_slice(&db.bytes()[a..b]);
            }
        }
        self.cp.iddb = rfcps_core::iddb::read_header(self.base.bytes());
        for s in self.undo.iter_mut().chain(&mut self.redo) {
            s.cp.iddb.clone_from(&self.cp.iddb);
        }
        self.dirty_at = None;
        self.look = None;
        self.generation += 1;
        true
    }

    /// The edited image: the model written onto the image it came from.
    pub fn encoded(&self) -> Image {
        self.cp.encode(&self.base)
    }

    /// Whether the edits change the image (cached per edit).
    pub fn dirty(&mut self) -> bool {
        if let Some((g, d)) = self.dirty_at {
            if g == self.generation {
                return d;
            }
        }
        let d = self.encoded().bytes() != self.base.bytes();
        self.dirty_at = Some((self.generation, d));
        d
    }

    /// Whether the edits are not in a saved file (or the radio) yet.
    pub fn unsaved(&mut self) -> bool {
        let at = self.look();
        at.differs || !at.left_out.is_empty()
    }

    /// What a file of this codeplug doesn't have, because it can't: a sentence for each, with what to do. Such edits stay unsaved.
    pub fn left_out(&mut self) -> Vec<String> {
        self.look().left_out.clone()
    }

    /// Compares the codeplug with the image saved last, and with what its own image gives back (cached per edit).
    fn look(&mut self) -> &Look {
        if self.look.as_ref().is_none_or(|l| l.generation != self.generation) {
            let image = self.encoded();
            let differs = image.bytes() != self.saved.bytes();
            self.look = Some(Look { generation: self.generation, differs, left_out: self.lacks(&image) });
        }
        self.look.as_ref().unwrap()
    }

    fn lacks(&self, image: &Image) -> Vec<String> {
        let mut out = Vec::new();
        let area = rfcps_core::problems::area_problems(&self.cp, &self.base);
        let mut missing = self.cp.missing_in(&Codeplug::decode(image));
        missing.retain(|m| area.is_empty() || !m.1.starts_with("system"));
        if !missing.is_empty() {
            let (total, list) = (missing.iter().map(|m| m.0).sum::<usize>(), missing.iter().map(|&(n, what)| many(n, what)).collect::<Vec<_>>());
            out.push(format!("Not in the file: {}. Correct what the Problems list says about {} and save again.", list.join(", "), if total == 1 { "it" } else { "them" }));
        }
        if self.refused_by_area() {
            out.push("Not in the file: systems, channel modes and other settings you added. This codeplug has a settings area from a newer RadioFoundry, which this editor can't change. A qdmr file (Export) can hold the systems and channel modes, without their keys.".into());
        } else if !area.is_empty() {
            out.push("Not in the file: your changes of systems, channel modes and other settings, because the settings area is full. Remove some and save again.".into());
        }
        out
    }

    /// Whether some edits belong in a settings area this editor can't change (`problems::area_refuses`).
    fn refused_by_area(&self) -> bool {
        rfcps_core::problems::area_refuses(&self.cp, &self.base)
    }

    /// The codeplug for a draft, with what a file doesn't have (`left_out`). A record without a name gets one.
    pub fn to_draft(&self) -> Draft {
        let cp = self.cp.named();
        let mut base = self.base.clone();
        let area = self.refused_by_area().then(|| {
            let area = &mut base.bytes_mut()[SETTINGS_AREA.0..SETTINGS_AREA.1];
            let was = area.to_vec();
            area.fill(0xFF);
            was
        });
        Draft { image: cp.encode(&base), area, long: cp.long_area(&base) }
    }

    pub fn from_draft(draft: Draft, source: String) -> Self {
        let mut d = Self::from_file(draft.image, source);
        if let Some(long) = draft.long.map(|l| decode_sector(&l)).filter(|l| l.state == AreaState::Valid) {
            d.cp = Codeplug::decode_with(&d.base, &long);
        }
        if let Some(area) = draft.area.filter(|a| a.len() == SETTINGS_AREA.1 - SETTINGS_AREA.0) {
            d.base.bytes_mut()[SETTINGS_AREA.0..SETTINGS_AREA.1].copy_from_slice(&area);
        }
        d.mark_unsaved();
        d
    }

    /// For a codeplug restored from a draft: it is in no file and in no radio, whatever the edits after it.
    fn mark_unsaved(&mut self) {
        self.saved = Image::from_bytes(&[]);
        self.look = None;
    }

    /// After the image was written to the radio: the edited image becomes the base, and counts as saved. `iddb`: the ID
    /// database went along; else the radio kept its own.
    pub fn mark_written(&mut self, iddb: bool) {
        self.base = self.encoded();
        self.opened = Identity::of(&self.base);
        self.saved = self.base.clone();
        if iddb {
            self.synced = self.base.clone();
            self.iddb_changed = false;
        }
        self.dirty_at = None;
        self.look = None;
        self.from_file = false;
    }

    /// After a write to a radio succeeded: the next radio is unknown (it may hold anything), so the write is offered
    /// again, measured against what that radio holds when it is written. Also after a write that stopped halfway: the
    /// radio no longer holds what was read from it. A plain write of the same radio finds
    /// nothing to change and says so. The ID database goes out again too if the codeplug has one.
    pub fn offer_next_radio(&mut self) {
        self.from_file = true;
    }

    /// After the image was saved to a file. The radio still holds the old image, so the base stays as it is.
    pub fn mark_file_saved(&mut self) {
        self.saved = self.encoded();
        self.look = None;
    }
}

fn same_iddb(a: &Image, b: &Image) -> bool {
    let of = |i: &Image| -> Vec<Vec<u8>> {
        rfcps_core::iddb::ranges(i.bytes()).into_iter().map(|(s, e)| i.bytes()[s.min(i.len())..e.min(i.len())].to_vec()).collect()
    };
    of(a) == of(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rfcps_core::records::{CallType, Contact};

    fn doc() -> Doc {
        Doc::from_image(Image::blank(), "test".into())
    }

    fn add_contact(d: &mut Doc, focus: Option<egui::Id>) {
        let before = d.cp.clone();
        d.cp.contacts.push(Contact {
            number: 1,
            name: "A".into(),
            id: 5,
            call_type: CallType::Group,
            timeslot: 0,
        });
        d.note(before, focus);
    }

    #[test]
    fn an_edit_makes_the_document_dirty_and_undo_takes_it_back() {
        let mut d = doc();
        assert!(!d.dirty());
        add_contact(&mut d, None);
        assert!(d.dirty() && d.can_undo() && !d.can_redo());
        d.undo();
        assert!(!d.dirty() && !d.can_undo() && d.can_redo());
        assert!(d.cp.contacts.is_empty());
        d.redo();
        assert!(d.dirty() && d.cp.contacts.len() == 1);
    }

    #[test]
    fn typing_in_one_field_is_one_undo_step() {
        let mut d = doc();
        add_contact(&mut d, None);
        let id = Some(egui::Id::unique("name"));
        for name in ["B", "Bo", "Bob"] {
            let before = d.cp.clone();
            d.cp.contacts[0].name = name.into();
            d.note(before, id);
        }
        // the add and one coalesced rename
        d.undo();
        assert_eq!(d.cp.contacts[0].name, "A");
        d.undo();
        assert!(d.cp.contacts.is_empty());
    }

    /// What is written into the next radio that keeps its own: a name edited since the codeplug was opened or last written.
    #[test]
    fn an_edit_of_the_name_counts_until_it_is_written_or_undone() {
        let mut d = doc();
        let edited = |d: &Doc| Identity::of(&d.encoded()).edited(&d.opened).fields[0];
        let name = |d: &mut Doc, n: &str| {
            let before = d.cp.clone();
            d.cp.general.radio_name = n.into();
            d.note(before, None);
        };
        assert!(!edited(&d));
        name(&mut d, "Q1BBB");
        assert!(edited(&d));
        d.mark_written(true);
        assert!(!edited(&d), "written: the next radio keeps its own");
        d.undo();
        assert!(!edited(&d) && d.cp.general.radio_name.is_empty(), "undone after the write: as opened, no edit");
        d.redo();
        assert!(!edited(&d), "as after the write");
        name(&mut d, "Q1DDD");
        assert!(edited(&d));
        d.mark_file_saved();
        assert!(edited(&d), "a file is no radio");
    }

    #[test]
    fn saving_makes_the_edited_image_the_base() {
        let mut d = doc();
        add_contact(&mut d, None);
        assert!(d.dirty());
        d.mark_written(true);
        assert!(!d.dirty());
    }

    #[test]
    fn no_change_records_nothing() {
        let mut d = doc();
        let before = d.cp.clone();
        d.note(before, None);
        assert!(!d.can_undo());
    }

    #[test]
    fn setting_weather_channels_rx_only_makes_the_document_dirty() {
        // Real data stays out of the repo: the test runs only when RFCPS_TEST_IMAGE names a codeplug image.
        let Some(path) = std::env::var_os("RFCPS_TEST_IMAGE") else {
            return;
        };
        let mut d = Doc::from_image(Image::from_bytes(&std::fs::read(path).unwrap()), "real".into());
        assert!(!d.dirty());
        d.mark_written(true);
        let before = d.cp.clone();
        let n = rfcps_core::freqs::set_weather_rx_only(&mut d.cp);
        d.note(before, None);
        assert!(n > 0, "no weather channels found");
        assert!(d.dirty(), "the edit did not make the document dirty");
    }

    #[test]
    fn saving_a_file_does_not_switch_off_the_write_to_the_radio() {
        let mut d = doc();
        add_contact(&mut d, None);
        assert!(d.dirty() && d.unsaved());
        d.mark_file_saved();
        assert!(d.dirty(), "the radio still lacks the edit");
        assert!(!d.unsaved());
        d.mark_written(true);
        assert!(!d.dirty() && !d.unsaved());
    }

    #[test]
    fn a_file_opened_document_stays_writable_until_it_is_written() {
        let mut d = doc();
        d.from_file = true;
        assert!(!d.dirty(), "no edits, yet the main window enables the write by from_file");
        d.mark_file_saved();
        assert!(d.from_file, "saving a file does not count as writing to the radio");
        d.mark_written(true);
        assert!(!d.from_file);
    }

    #[test]
    fn after_a_write_the_next_radio_can_be_written_with_the_same_codeplug() {
        let mut d = doc();
        put_db(&mut d, 2);
        d.mark_written(true);
        assert!(!d.from_file && !d.iddb_pending(), "a read-back radio with nothing changed is not writable");
        d.offer_next_radio();
        assert!(d.from_file, "the second radio's codeplug is unknown, so the write is measured against it");
        assert!(d.iddb_pending(), "the second radio has not been sent the ID database");
        assert!(!d.dirty() && !d.unsaved(), "offering it does not count as an edit");
        d.mark_written(true);
        assert!(!d.from_file);
    }

    #[test]
    fn undoing_a_change_of_the_id_database_leaves_nothing_to_send() {
        // the radio has one that was not read: removing it here is a change to send, and undone it isn't
        let mut d = doc();
        d.change_iddb(rfcps_core::iddb::erase);
        assert!(d.iddb_pending());
        d.undo();
        assert!(!d.iddb_pending(), "else a write would erase the radio's");
        put_db(&mut d, 3);
        d.mark_written(true);
        put_db(&mut d, 5);
        d.undo();
        assert!(!d.iddb_pending());
        d.redo();
        assert!(d.iddb_pending());
        // another radio may hold anything
        d.mark_written(true);
        d.offer_next_radio();
        d.undo();
        assert!(d.iddb_pending());
    }

    #[test]
    fn a_files_id_database_goes_along_and_a_file_without_one_leaves_the_radios_alone() {
        use rfcps_core::iddb::{self, Record};
        let mut img = Image::blank();
        iddb::write_n(&mut img, &[Record { id: 9_990_001, text: "N0CALL".into() }], 16, usize::MAX).unwrap();
        let mut d = Doc::from_file(img, "club.bin".into());
        assert!(d.iddb_pending() && !d.iddb_changed && !d.unsaved(), "the radio may hold another one");
        d.change_iddb(iddb::erase);
        assert!(d.iddb_pending() && d.iddb_changed, "removed here: the radio's goes too");
        d.undo();
        assert!(d.iddb_pending() && !d.iddb_changed);

        let mut d = Doc::from_file(Image::blank(), "club.bin".into());
        assert!(!d.iddb_pending());
        put_db(&mut d, 2);
        assert!(d.iddb_pending());
        d.undo();
        assert!(!d.iddb_pending(), "else a write would erase the radio's");
        // written without it, the radio kept its own: it is offered again, and undone there is nothing to take away
        d.redo();
        d.mark_written(false);
        d.offer_next_radio();
        assert!(d.iddb_pending() && d.iddb_changed);
        d.undo();
        assert!(!d.iddb_pending(), "the radio never had it");
    }

    #[test]
    fn a_radio_read_without_its_id_database_never_offers_to_write_one() {
        use rfcps_core::iddb::{self, Record};
        let recs: Vec<Record> = (1..=3000).map(|i| Record { id: 1000 + i, text: format!("Name {i}") }).collect();
        let mut radio = Image::blank();
        iddb::write(&mut radio, &recs, iddb::Options { format: b'C', ..Default::default() }).unwrap();
        let mut read = Image::blank();
        read.bytes_mut()[iddb::AREA1..iddb::AREA1 + 0x1000].copy_from_slice(radio.view(iddb::AREA1, 0x1000));
        let mut d = Doc::from_image(read, "radio on COM3".into());
        assert!(d.cp.iddb.is_none() && !d.unsaved() && !d.dirty());
        add_contact(&mut d, None);
        d.mark_written(true);
        d.offer_next_radio();
        assert!(!d.iddb_pending(), "a second write would wipe the radio's names");
    }

    fn put_db(d: &mut Doc, n: u32) {
        use rfcps_core::iddb::{write_n, Record};
        let recs: Vec<Record> = (1..=n).map(|i| Record { id: 1000 + i, text: format!("Name {i}") }).collect();
        d.change_iddb(|img| write_n(img, &recs, 16, usize::MAX)).unwrap();
    }

    #[test]
    fn an_id_database_lives_in_the_image_and_undo_brings_the_old_one_back() {
        let mut d = doc();
        assert!(d.cp.iddb.is_none() && !d.iddb_pending());
        put_db(&mut d, 3);
        assert_eq!(d.cp.iddb.as_ref().map(|h| h.count), Some(3));
        assert!(d.iddb_pending() && d.can_undo());
        assert_eq!(rfcps_core::iddb::read(d.encoded().bytes()).len(), 3);
        // replacing it, then undoing, brings the three back
        put_db(&mut d, 5);
        d.undo();
        assert_eq!(d.cp.iddb.as_ref().map(|h| h.count), Some(3));
        assert_eq!(rfcps_core::iddb::read(d.base.bytes()).len(), 3);
        d.redo();
        assert_eq!(rfcps_core::iddb::read(d.base.bytes()).len(), 5);
        d.undo();
        d.undo();
        assert!(d.cp.iddb.is_none());
        assert!(rfcps_core::iddb::read(d.base.bytes()).is_empty());
    }

    #[test]
    fn an_id_database_does_not_make_the_codeplug_dirty_but_writing_clears_the_pending_flag() {
        let mut d = doc();
        put_db(&mut d, 2);
        assert!(!d.dirty(), "the codeplug records did not change");
        assert!(d.iddb_pending());
        d.mark_written(true);
        assert!(!d.iddb_pending());
        assert_eq!(d.cp.iddb.as_ref().map(|h| h.count), Some(2));
    }

    #[test]
    fn a_codeplug_edit_between_database_changes_undoes_in_order() {
        let mut d = doc();
        put_db(&mut d, 2);
        add_contact(&mut d, None);
        put_db(&mut d, 4);
        d.undo();
        assert_eq!(d.cp.iddb.as_ref().map(|h| h.count), Some(2));
        assert_eq!(d.cp.contacts.len(), 1);
        d.undo();
        assert!(d.cp.contacts.is_empty());
        assert_eq!(d.cp.iddb.as_ref().map(|h| h.count), Some(2));
    }
}
