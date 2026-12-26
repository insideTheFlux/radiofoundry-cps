// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! What became of a write: its window, and the bar that stays under the toolbar when the window is closed.

use crate::notice::{self, many, Fact};
use crate::worker::{Left, WriteDone, WriteFailed};
use crate::writeflow::{identity, list};
use eframe::egui;
use rfcps_core::modes::nxdn_unit_fallback;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    ok: bool,
    /// What became of it, in a sentence.
    head: String,
    /// More about it: the steps to put it right, say.
    more: Vec<String>,
    /// What the radio holds now, and what to do.
    then: Vec<String>,
    facts: Vec<Fact>,
    notes: Vec<String>,
    backup: Option<PathBuf>,
}

/// The bar after a write or a failed read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub ok: bool,
    pub text: String,
    /// All of it, when that is more.
    pub all: String,
    /// The codeplug the radio had.
    pub backup: Option<PathBuf>,
}

impl Bar {
    pub fn failed(text: String) -> Self {
        Self { ok: false, text, all: String::new(), backup: None }
    }
}

impl Outcome {
    /// The bar has what is still of use when the window is closed: the table is not.
    pub fn bar(&self) -> Bar {
        let text = if self.ok {
            self.head.clone()
        } else {
            let mut rest = self.head.chars();
            let head: String = rest.next().map(|c| c.to_lowercase().chain(rest).collect()).unwrap_or_default();
            format!("Write failed: {head} {}", self.then.join(" ")).trim_end().to_string()
        };
        let all = if self.more.is_empty() { String::new() } else { [std::slice::from_ref(&self.head), &self.more, &self.then].concat().join("\n") };
        Bar { ok: self.ok, text, all, backup: self.backup.clone() }
    }

    pub fn show(&self, ui: &mut egui::Ui) {
        ui.heading(if self.ok { "Written" } else { "The write did not complete" });
        ui.add_space(6.0);
        ui.label(&self.head);
        for l in self.more.iter().chain(&self.then) {
            ui.label(l);
        }
        if !self.facts.is_empty() {
            ui.add_space(8.0);
            notice::facts(ui, &self.facts);
        }
        if !self.notes.is_empty() {
            ui.add_space(8.0);
            notice::section(ui, "Good to know");
            for n in &self.notes {
                notice::note(ui, n);
            }
        }
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.trim().chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// An error as a sentence.
fn sentence(text: &str) -> String {
    let mut s = capital(text);
    if !s.ends_with(['.', '!', '?', ':']) {
        s.push('.');
    }
    s
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// A backup's name, and its folder in small print. `home` is written as `~`.
fn backup_fact(path: &Path, home: Option<&str>) -> Fact {
    let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let short = home.filter(|h| h.len() > 1).and_then(|h| folder.strip_prefix(h)).filter(|rest| rest.starts_with('/'));
    Fact { what: "Backup", value: file_name(path), more: short.map_or(folder.clone(), |rest| format!("~{rest}")) }
}

fn home() -> Option<String> {
    if cfg!(windows) { None } else { std::env::var("HOME").ok() }
}

pub fn done(w: &WriteDone) -> Outcome {
    let blocks = |n| format!("{} written and checked", many(n, "block"));
    let fact = |what, value: String| Fact { what, value, more: String::new() };
    let mut o = Outcome { ok: true, ..Default::default() };
    if w.blocks == 0 {
        o.head = "The radio already holds this codeplug.".into();
        o.then.push("Nothing in it needed writing, so no backup was made.".into());
    } else {
        o.head = "The radio now holds this codeplug.".into();
        o.facts.push(fact("Codeplug", blocks(w.blocks)));
        o.backup = Some(w.backup.clone());
    }
    match w.iddb_blocks {
        None => {}
        Some(0) => o.facts.push(fact("ID database", "The radio had it already".into())),
        Some(n) => o.facts.push(fact("ID database", blocks(n))),
    }
    if let Some(k) = &w.kept {
        let part = |edited| identity(&k.edited, edited, &k.name, k.dmr_id, k.units.filter(|_| edited || !k.units_full));
        for (what, parts) in [("Kept", part(false)), ("As you edited", part(true))] {
            if !parts.is_empty() {
                o.facts.push(fact(what, capital(&list(&parts))));
            }
        }
        if k.units_full {
            o.notes.push("The radio's P25 and NXDN unit IDs were not kept.\nThis codeplug has no room for them, so its own were written.".into());
        } else if k.units.is_some_and(|(_, nxdn)| nxdn == 0) && nxdn_unit_fallback(k.dmr_id) != k.dmr_id {
            o.notes.push("This radio transmits as NXDN unit 1, like every other radio set up this way.\nIt has no NXDN unit ID of its own, and no DMR ID short enough to use as one. To tell such radios apart on NXDN, give each its own NXDN unit ID.".into());
        }
    }
    match w.keys {
        (0, 0) => {}
        (1, 0) => o.facts.push(fact("Keys", "The radio kept its encryption key".into())),
        (kept, 0) => o.facts.push(fact("Keys", format!("The radio kept its {}", many(kept, "encryption key")))),
        (kept, gone) => {
            let kept = if kept > 0 { format!("{kept} kept, ") } else { String::new() };
            o.facts.push(Fact { what: "Keys", value: format!("{kept}{gone} removed from the radio"), more: "Still in the backup.".into() });
        }
    }
    o.facts.extend(o.backup.as_deref().map(|b| backup_fact(b, home().as_deref())));
    o.notes.extend(w.iddb_note.clone());
    o
}

pub fn failed(e: &WriteFailed) -> Outcome {
    let mut lines = e.text.lines().filter(|l| !l.trim().is_empty()).map(String::from);
    let mut o = Outcome { head: sentence(&lines.next().unwrap_or_default()), more: lines.collect(), backup: e.backup.clone(), ..Default::default() };
    match e.left {
        Left::AsItWas if e.text.contains("Nothing was") => {}
        Left::AsItWas => o.then.push("Nothing was written.".into()),
        Left::Part => o.then.extend([
            "The radio may hold only part of this codeplug.".to_string(),
            "Check that it is on and its cable is in, then write again.".to_string(),
        ]),
        Left::NoDatabase => o.then.extend([
            "The codeplug is on the radio, but not all of its ID database.".to_string(),
            "Check that the radio is on and its cable is in, then write again.".to_string(),
        ]),
    }
    o.facts.extend(o.backup.as_deref().map(|b| backup_fact(b, home().as_deref())));
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::Kept;
    use rfcps_core::records::Edited;

    const BACKUP: &str = "/home/u/RadioFoundry-CPS/backups/codeplug-20261212-012848-ttyUSB0.bin";

    fn write(blocks: usize) -> WriteDone {
        WriteDone { blocks, iddb_blocks: None, iddb_note: None, kept: None, keys: (0, 0), backup: BACKUP.into() }
    }

    /// The table, a line for each.
    fn table(o: &Outcome) -> Vec<String> {
        o.facts.iter().map(|f| format!("{}: {}", f.what, f.value)).collect()
    }

    #[test]
    fn a_write_says_what_was_written_and_where_the_backup_is() {
        let o = done(&write(1));
        assert_eq!((o.ok, o.head.as_str()), (true, "The radio now holds this codeplug."));
        assert_eq!(table(&o), ["Codeplug: 1 block written and checked", "Backup: codeplug-20261212-012848-ttyUSB0.bin"]);
        assert!(o.then.is_empty() && o.notes.is_empty());
        // the bar keeps the sentence and the backup
        assert_eq!(o.bar(), Bar { ok: true, text: "The radio now holds this codeplug.".into(), all: String::new(), backup: Some(BACKUP.into()) });
        assert_eq!(table(&done(&write(9)))[0], "Codeplug: 9 blocks written and checked");
    }

    #[test]
    fn a_backups_folder_is_told_from_home_on() {
        let f = |home| backup_fact(Path::new(BACKUP), home).more;
        assert_eq!(f(Some("/home/u")), "~/RadioFoundry-CPS/backups");
        assert_eq!(f(None), "/home/u/RadioFoundry-CPS/backups");
        // another person's, or a home that is no folder of it
        for h in ["/home/us", "/home/", "/", "/h"] {
            assert_eq!(f(Some(h)), "/home/u/RadioFoundry-CPS/backups", "{h}");
        }
    }

    #[test]
    fn nothing_to_write_has_no_backup() {
        let o = done(&write(0));
        assert_eq!((o.head.as_str(), o.then[0].as_str()), ("The radio already holds this codeplug.", "Nothing in it needed writing, so no backup was made."));
        assert!(o.facts.is_empty() && o.bar().backup.is_none());
    }

    #[test]
    fn an_id_database_has_its_own_line() {
        let mut w = write(2);
        (w.iddb_blocks, w.iddb_note) = (Some(19), Some("One name was left out.".into()));
        let o = done(&w);
        assert_eq!(table(&o)[1], "ID database: 19 blocks written and checked");
        assert_eq!(o.notes, ["One name was left out."]);
        w.iddb_blocks = Some(0);
        assert_eq!(table(&done(&w))[1], "ID database: The radio had it already");
    }

    #[test]
    fn the_radios_keys_are_told_of() {
        let told = |keys| {
            let mut w = write(3);
            w.keys = keys;
            table(&done(&w)).into_iter().find(|l| l.starts_with("Keys: "))
        };
        assert_eq!(told((0, 0)), None);
        assert_eq!(told((1, 0)).unwrap(), "Keys: The radio kept its encryption key");
        assert_eq!(told((3, 0)).unwrap(), "Keys: The radio kept its 3 encryption keys");
        assert_eq!(told((0, 2)).unwrap(), "Keys: 2 removed from the radio");
        assert_eq!(told((1, 2)).unwrap(), "Keys: 1 kept, 2 removed from the radio");
    }

    #[test]
    fn what_was_kept_and_what_was_edited_are_told_apart() {
        let kept = |name: &str, dmr_id, units| Kept { name: name.into(), dmr_id, units, edited: Edited::default(), units_full: false };
        let told = |k| {
            let mut w = write(1);
            w.kept = Some(k);
            done(&w)
        };
        let o = told(kept("N0CALL", 3_100_123, None));
        assert_eq!(table(&o)[1], "Kept: Name (N0CALL), DMR ID (3100123) and boot text");
        assert_eq!(table(&told(kept("", 0, None)))[1], "Kept: Name (none), DMR ID (none) and boot text");
        // a unit ID that isn't set: what the radio transmits then
        let o = told(kept("N0CALL", 4321, Some((0, 0))));
        assert_eq!(table(&o)[1], "Kept: Name (N0CALL), DMR ID (4321), P25 unit ID (4321, the DMR ID), NXDN unit ID (4321, the DMR ID) and boot text");
        assert!(o.notes.is_empty());
        let o = told(kept("N0CALL", 3_100_123, Some((3_100_124, 0))));
        assert_eq!(table(&o)[1], "Kept: Name (N0CALL), DMR ID (3100123), P25 unit ID (3100124), NXDN unit ID (1) and boot text");
        assert!(o.notes.len() == 1 && o.notes[0].starts_with("This radio transmits as NXDN unit 1,"), "{o:?}");
        assert!(told(kept("N0CALL", 3_100_123, Some((0, 44)))).notes.is_empty());

        let mut k = kept("Q1BBB", 9_991_234, Some((1234, 77)));
        (k.edited.fields, k.edited.p25_unit_id) = ([true, false, false, true], true);
        let o = told(k);
        assert_eq!(table(&o)[1], "Kept: DMR ID (9991234), NXDN unit ID (77) and first line of the boot text");
        assert_eq!(table(&o)[2], "As you edited: Name (Q1BBB), P25 unit ID (1234) and second line of the boot text");
        // no room for the radio's unit IDs: they are the codeplug's, not kept
        let mut k = kept("Q1BBB", 9_991_234, Some((1234, 77)));
        k.units_full = true;
        let o = told(k);
        assert_eq!(table(&o)[1], "Kept: Name (Q1BBB), DMR ID (9991234) and boot text");
        assert!(o.notes[0].contains("its own were written"), "{o:?}");
    }

    #[test]
    fn a_failed_write_says_what_the_radio_holds_and_what_to_do() {
        let fail = |text: &str, left| failed(&WriteFailed { left, backup: Some(BACKUP.into()), ..String::from(text).into() });
        let o = fail("the radio did not answer", Left::Part);
        assert_eq!((o.ok, o.head.as_str()), (false, "The radio did not answer."));
        assert_eq!(o.then, ["The radio may hold only part of this codeplug.", "Check that it is on and its cable is in, then write again."]);
        assert_eq!(table(&o), ["Backup: codeplug-20261212-012848-ttyUSB0.bin"]);
        assert_eq!(o.bar().text, "Write failed: the radio did not answer. The radio may hold only part of this codeplug. Check that it is on and its cable is in, then write again.");
        assert_eq!((o.bar().backup, o.bar().all), (Some(BACKUP.into()), String::new()));
        assert!(fail("x", Left::NoDatabase).then[0].starts_with("The codeplug is on the radio, but not all"));
        assert_eq!(fail("the radio refused (status 7, reason 6)", Left::AsItWas).then, ["Nothing was written."]);
        // an error that says so itself, with steps on lines of their own
        let o = fail(&rfcps_link::LinkError::Unprepared.to_string(), Left::AsItWas);
        assert_eq!(o.head, "This radio isn't prepared for RadioFoundry yet. Nothing was written.");
        assert!(o.more.len() == 5 && o.more[1].starts_with("1. ") && o.then.is_empty(), "{o:?}");
        // the bar has the first line, and all of it for the pointer
        assert_eq!(o.bar().text, "Write failed: this radio isn't prepared for RadioFoundry yet. Nothing was written.");
        assert_eq!(o.bar().all.lines().count(), 6);
    }
}
