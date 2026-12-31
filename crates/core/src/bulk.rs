// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! Duplicate and Bulk Edit, the web editor's table actions. Duplicate copies the records picked under the next free
//! numbers, with " +" added to the name (cut to the name's limit) and as many as the table has room for. Bulk Edit
//! sets one field on all of the records picked, none of them when any record refuses the value. The name and the
//! number can't be bulk edited (they must differ per record), and zones and RX lists have no field to set: their
//! members are edited in their own form.

use crate::fields::{name_bytes, parse_tone};
use crate::freqs::{listen_band, parse_mhz, set_rx, set_tx};
use crate::modes;
use crate::records::{
    valid_dtmf, Aprs, CallType, Mode, APRS_COMMENT_MAX, APRS_NAME_MAX, MAX_APRS, MAX_CHANNELS, MAX_CONTACTS, MAX_DTMF,
    MAX_RX_LISTS, MAX_ZONES,
};
use crate::Codeplug;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Table {
    Channels,
    Zones,
    Contacts,
    RxLists,
    Dtmf,
    Aprs,
}

/// How a field is entered in the Bulk Edit form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Choice,
    Bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: Kind,
}

const fn f(key: &'static str, label: &'static str, kind: Kind) -> Field {
    Field { key, label, kind }
}

/// The power levels a channel offers, as the radio's menu does.
pub const POWERS: [(u8, &str); 6] = [(0, "Default"), (1, "Min"), (3, "Low"), (6, "Mid"), (9, "High"), (10, "Max")];

impl Table {
    pub fn max(self) -> usize {
        match self {
            Table::Channels => MAX_CHANNELS,
            Table::Zones => MAX_ZONES,
            Table::Contacts => MAX_CONTACTS,
            Table::RxLists => MAX_RX_LISTS,
            Table::Dtmf => MAX_DTMF,
            Table::Aprs => MAX_APRS,
        }
    }

    pub fn len(self, cp: &Codeplug) -> usize {
        match self {
            Table::Channels => cp.channels.len(),
            Table::Zones => cp.zones.len(),
            Table::Contacts => cp.contacts.len(),
            Table::RxLists => cp.rx_lists.len(),
            Table::Dtmf => cp.dtmf_contacts.len(),
            Table::Aprs => cp.aprs.len(),
        }
    }

    /// The fields Bulk Edit can set (none for zones and RX lists).
    pub fn fields(self) -> Vec<Field> {
        use Kind::{Bool, Choice, Text};
        match self {
            Table::Channels => vec![
                f("mode", "Mode", Choice),
                f("rx", "RX MHz", Text),
                f("tx", "TX MHz", Text),
                f("power", "Power", Choice),
                f("bw", "Bandwidth", Choice),
                f("rx_tone", "RX Tone", Text),
                f("tx_tone", "TX Tone", Text),
                f("color_code", "Color Code", Choice),
                f("timeslot", "Timeslot", Choice),
                f("contact", "TX Contact", Choice),
                f("rx_list", "RX Group List", Choice),
                f("rx_only", "RX Only", Bool),
                f("zone_skip", "Zone Scan Skip", Bool),
                f("roam", "Roaming Site", Bool),
            ],
            Table::Contacts => vec![f("id", "DMR ID", Text), f("type", "Call Type", Choice), f("timeslot", "Timeslot", Choice)],
            Table::Dtmf => vec![f("code", "Code", Text)],
            Table::Aprs => vec![
                f("ssid", "SSID", Choice),
                f("path1", "Path 1", Text),
                f("path2", "Path 2", Text),
                f("comment", "Comment", Text),
                f("tx", "TX MHz (empty: the radio's)", Text),
            ],
            Table::Zones | Table::RxLists => Vec::new(),
        }
    }
}

/// The values a choice field offers: (value, label). `offered` are the channel kinds the radio offers.
pub fn choices(cp: &Codeplug, table: Table, key: &str, offered: &[u8]) -> Vec<(String, String)> {
    let s = |v: &str, l: &str| (v.to_string(), l.to_string());
    match (table, key) {
        (Table::Channels, "mode") => {
            let mut v = vec![s("fm", "FM"), s("dmr", "DMR")];
            v.extend(offered.iter().map(|k| (format!("k{k}"), modes::kind_name(*k).to_string())));
            v
        }
        (Table::Channels, "power") => POWERS.iter().map(|(p, n)| (p.to_string(), (*n).to_string())).collect(),
        (Table::Channels, "bw") => vec![s("12.5", "12.5 kHz"), s("25", "25 kHz")],
        (Table::Channels, "color_code") | (Table::Aprs, "ssid") => {
            (0..=15).map(|n| (n.to_string(), n.to_string())).collect()
        }
        (Table::Channels, "timeslot") => vec![s("1", "1"), s("2", "2")],
        (Table::Channels, "contact") => {
            let mut v = vec![s("0", "none")];
            v.extend(cp.contacts.iter().map(|c| (c.number.to_string(), label(c.number, &c.name))));
            v
        }
        (Table::Channels, "rx_list") => {
            let mut v = vec![s("0", "none")];
            v.extend(cp.rx_lists.iter().map(|l| (l.number.to_string(), label(l.number, &l.name))));
            v
        }
        (Table::Contacts, "type") => vec![s("group", "Group"), s("private", "Private"), s("all", "All call")],
        (Table::Contacts, "timeslot") => vec![s("0", "Either"), s("1", "1"), s("2", "2")],
        _ => Vec::new(),
    }
}

/// An APRS path as the radio holds it: a callsign of up to six letters and digits and an optional `-0` to `-15`, in
/// capitals; empty is allowed. `None` if it is no path.
pub fn path_ok(s: &str) -> Option<String> {
    let t = s.trim().to_uppercase();
    if t.is_empty() {
        return Some(t);
    }
    let (call, ssid) = t.split_once('-').map_or((t.as_str(), None), |(c, d)| (c, Some(d)));
    let ok = (1..=6).contains(&call.chars().count())
        && call.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && ssid.is_none_or(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) && d.parse::<u8>().is_ok_and(|v| v <= 15));
    ok.then_some(t)
}

/// How a list of choices shows a record: its name, or its number while it has none.
pub fn label(number: impl std::fmt::Display, name: &str) -> String {
    if name.trim().is_empty() { format!("#{number}") } else { name.into() }
}

/// `name` with " +" added, cut to what a name field holds (16 bytes, `max` for an APRS name).
fn plus(name: &str, max: usize) -> String {
    let mut s = format!("{name} +");
    while name_bytes(&s) > max {
        s.pop();
    }
    s
}

fn lowest_free(taken: impl Fn(u16) -> bool, max: usize) -> Option<u16> {
    (1..=max as u16).find(|n| !taken(*n))
}

/// Copies the records `ids` (numbers; a zone's position in the list) in ascending order, as many as there is room
/// for. Returns the new records' ids, in the same order. A copy is in no zone and is the same in everything else.
pub fn duplicate(cp: &mut Codeplug, table: Table, ids: &[u16]) -> Vec<u16> {
    let mut ids: Vec<u16> = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let mut made = Vec::new();
    for id in ids {
        if table.len(cp) >= table.max() {
            break;
        }
        match table {
            Table::Channels => {
                let Some(c) = cp.channels.iter().find(|c| c.number == id).cloned() else { continue };
                let Some(n) = lowest_free(|n| cp.channels.iter().any(|c| c.number == n), MAX_CHANNELS) else { break };
                let mut c = c;
                c.number = n;
                c.name = plus(&c.name, 16);
                cp.channels.push(c);
                made.push(n);
            }
            Table::Contacts => {
                let Some(c) = cp.contacts.iter().find(|c| c.number == id).cloned() else { continue };
                let Some(n) = lowest_free(|n| cp.contacts.iter().any(|c| c.number == n), MAX_CONTACTS) else { break };
                let mut c = c;
                c.number = n;
                c.name = plus(&c.name, 16);
                cp.contacts.push(c);
                made.push(n);
            }
            Table::Zones => {
                let Some(z) = cp.zones.get(usize::from(id)).cloned() else { continue };
                let mut z = z;
                z.slot = cp.zones.len();
                z.name = plus(&z.name, 16);
                cp.zones.push(z);
                made.push((cp.zones.len() - 1) as u16);
            }
            Table::RxLists => {
                let Some(l) = cp.rx_lists.iter().find(|l| u16::from(l.number) == id).cloned() else { continue };
                let Some(n) = lowest_free(|n| cp.rx_lists.iter().any(|l| u16::from(l.number) == n), MAX_RX_LISTS) else { break };
                let mut l = l;
                l.number = n as u8;
                l.name = plus(&l.name, 16);
                cp.rx_lists.push(l);
                made.push(n);
            }
            Table::Dtmf => {
                let Some(d) = cp.dtmf_contacts.iter().find(|d| u16::from(d.number) == id).cloned() else { continue };
                let Some(n) = lowest_free(|n| cp.dtmf_contacts.iter().any(|d| u16::from(d.number) == n), MAX_DTMF) else { break };
                let mut d = d;
                d.number = n as u8;
                d.name = plus(&d.name, 16);
                cp.dtmf_contacts.push(d);
                made.push(n);
            }
            Table::Aprs => {
                let Some(a) = cp.aprs.iter().find(|a| u16::from(a.number) == id).cloned() else { continue };
                let Some(n) = lowest_free(|n| cp.aprs.iter().any(|a| u16::from(a.number) == n), MAX_APRS) else { break };
                let mut a: Aprs = a;
                a.number = n as u8;
                a.name = plus(&a.name, APRS_NAME_MAX);
                cp.aprs.push(a);
                made.push(n);
            }
        }
    }
    made
}

fn num<T: std::str::FromStr + PartialOrd>(v: &str, lo: T, hi: T, what: &str) -> Result<T, String> {
    v.trim()
        .parse::<T>()
        .ok()
        .filter(|n| *n >= lo && *n <= hi)
        .ok_or_else(|| format!("{what} is not a valid value."))
}

fn mhz(v: &str) -> Result<u64, String> {
    parse_mhz(v).ok_or_else(|| format!("\"{}\" is not a frequency below 1000 MHz.", v.trim()))
}

fn tone(v: &str) -> Result<String, String> {
    parse_tone(v).ok_or_else(|| format!("\"{}\" is not a CTCSS tone or DCS code.", v.trim()))
}

/// Sets field `key` of the records `ids` to `value` (see [`Table::fields`]; a choice's value is one of [`choices`],
/// a check box's is "1" or "0"). When a record refuses it, nothing changes and the reason is returned.
pub fn apply(cp: &mut Codeplug, table: Table, ids: &[u16], key: &str, value: &str, offered: &[u8]) -> Result<(), String> {
    if !table.fields().iter().any(|f| f.key == key) {
        return Err("That field can't be set on all of them.".into());
    }
    let mut work = cp.clone();
    let on = value == "1";
    match table {
        Table::Channels => {
            let systems = work.systems.clone();
            for c in work.channels.iter_mut().filter(|c| ids.contains(&c.number)) {
                match key {
                    "mode" => {
                        let (kind, mode) = match value {
                            "fm" => (0, Mode::Fm),
                            "dmr" => (0, Mode::Dmr),
                            k => match k.strip_prefix('k').and_then(|n| n.parse::<u8>().ok()) {
                                Some(n) if offered.contains(&n) => (n, Mode::Dmr),
                                _ => return Err("That mode is not offered.".into()),
                            },
                        };
                        modes::set_kind(c, kind, mode, &systems);
                    }
                    "rx" => set_rx(c, mhz(value)?),
                    "tx" => {
                        let h = mhz(value)?;
                        if listen_band(h).is_some() && listen_band(c.rx_hz).is_none() {
                            return Err(format!("{:.3} MHz is not a supported transmit frequency.", h as f64 / 1e6));
                        }
                        set_tx(c, h);
                    }
                    "power" => c.power = value.parse::<u8>().ok().filter(|p| POWERS.iter().any(|(v, _)| v == p)).ok_or("Not a power level.")?,
                    "bw" => c.bw = if value == "12.5" { 12.5 } else { 25.0 },
                    "rx_tone" => c.rx_tone = tone(value)?,
                    "tx_tone" => c.tx_tone = tone(value)?,
                    "color_code" => c.color_code = num(value, 0u8, 15, "Color code")?,
                    "timeslot" => c.timeslot = num(value, 1u8, 2, "Timeslot")?,
                    "contact" => c.contact = num(value, 0u16, u16::MAX, "Contact")?,
                    "rx_list" => c.rx_list = num(value, 0u8, u8::MAX, "RX group list")?,
                    "rx_only" => match &mut c.tagged {
                        Some(t) => t.tx = !on,
                        None => c.rx_only = on,
                    },
                    "zone_skip" => c.zone_skip = on,
                    // roaming hunts repeaters by a channel's own frequencies; one of another mode follows its system
                    "roam" if on && c.tagged.is_some() => {
                        return Err(format!("Channel {} can't be a roaming site: only FM and DMR channels can.", label(c.number, &c.name)));
                    }
                    "roam" => c.roam = on,
                    _ => {}
                }
            }
        }
        Table::Contacts => {
            for c in work.contacts.iter_mut().filter(|c| ids.contains(&c.number)) {
                match key {
                    "id" => c.id = num(value, 1u32, 0xFF_FFFF, "A DMR ID")?,
                    "type" => {
                        c.call_type = match value {
                            "group" => CallType::Group,
                            "private" => CallType::Private,
                            "all" => CallType::All,
                            _ => return Err("Not a call type.".into()),
                        }
                    }
                    "timeslot" => c.timeslot = num(value, 0u8, 2, "Timeslot")?,
                    _ => {}
                }
            }
        }
        Table::Dtmf => {
            let code = value.trim().to_uppercase();
            if !valid_dtmf(&code) {
                return Err("A DTMF code is 1 to 16 of 0-9, A-D, * and #.".into());
            }
            for d in work.dtmf_contacts.iter_mut().filter(|d| ids.contains(&u16::from(d.number))) {
                d.code = code.clone();
            }
        }
        Table::Aprs => {
            for a in work.aprs.iter_mut().filter(|a| ids.contains(&u16::from(a.number))) {
                match key {
                    "ssid" => a.ssid = num(value, 0u8, 15, "SSID")?,
                    "path1" => a.path1 = path_ok(value).ok_or("A path is a callsign with an optional -0 to -15.")?,
                    "path2" => a.path2 = path_ok(value).ok_or("A path is a callsign with an optional -0 to -15.")?,
                    "comment" => {
                        if value.chars().count() > APRS_COMMENT_MAX {
                            return Err(format!("A comment is up to {APRS_COMMENT_MAX} characters."));
                        }
                        a.comment = value.to_string();
                    }
                    "tx" => a.tx_hz = if value.trim().is_empty() { 0 } else { mhz(value)? },
                    _ => {}
                }
            }
        }
        Table::Zones | Table::RxLists => unreachable!("no fields"),
    }
    *cp = work;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::{CallType, Channel, Contact, DtmfContact, RxList, Zone};
    use crate::Image;

    fn cp() -> Codeplug {
        let mut cp = Codeplug::decode(&Image::blank());
        cp.channels.clear();
        cp.zones.clear();
        cp.contacts.clear();
        for n in [1u16, 2, 3, 5] {
            let mut c = Channel::new(n, 146_520_000 + u64::from(n) * 25_000, 146_520_000 + u64::from(n) * 25_000);
            c.name = format!("Ch {n}");
            cp.channels.push(c);
        }
        cp.zones.push(Zone { slot: 0, name: "Local".into(), channels: vec![1, 2], last: 0 });
        cp.contacts.push(Contact { number: 1, name: "TG 9".into(), id: 9, call_type: CallType::Group, timeslot: 0 });
        cp
    }

    #[test]
    fn duplicates_take_the_next_free_numbers_and_a_plus_in_the_name() {
        let mut cp = cp();
        let made = duplicate(&mut cp, Table::Channels, &[5, 2]);
        // ids go in ascending order: 2 then 5; the free numbers are 4 and 6
        assert_eq!(made, vec![4, 6]);
        let c = |n: u16| cp.channels.iter().find(|c| c.number == n).unwrap();
        assert_eq!((c(4).name.as_str(), c(4).rx_hz), ("Ch 2 +", c(2).rx_hz));
        assert_eq!(c(6).name, "Ch 5 +");
        // a copy is in no zone
        assert_eq!(cp.zones[0].channels, vec![1, 2]);
    }

    #[test]
    fn a_long_name_is_cut_and_a_full_table_takes_no_more() {
        let mut cp = cp();
        cp.channels[0].name = "Sixteen chars!!!".into();
        assert_eq!(duplicate(&mut cp, Table::Channels, &[1]).len(), 1);
        assert_eq!(cp.channels.last().unwrap().name, "Sixteen chars!!!");
        // fill the table, then nothing is copied
        while cp.channels.len() < MAX_CHANNELS {
            let n = lowest_free(|n| cp.channels.iter().any(|c| c.number == n), MAX_CHANNELS).unwrap();
            cp.channels.push(Channel::new(n, 146_520_000, 146_520_000));
        }
        assert!(duplicate(&mut cp, Table::Channels, &[1, 2]).is_empty());
        assert_eq!(cp.channels.len(), MAX_CHANNELS);
    }

    #[test]
    fn room_for_only_some_copies_only_some() {
        let mut cp = cp();
        while cp.channels.len() < MAX_CHANNELS - 1 {
            let n = lowest_free(|n| cp.channels.iter().any(|c| c.number == n), MAX_CHANNELS).unwrap();
            cp.channels.push(Channel::new(n, 146_520_000, 146_520_000));
        }
        assert_eq!(duplicate(&mut cp, Table::Channels, &[1, 2, 3]).len(), 1);
    }

    #[test]
    fn zones_lists_contacts_dtmf_and_aprs_duplicate_too() {
        let mut cp = cp();
        assert_eq!(duplicate(&mut cp, Table::Zones, &[0]), vec![1]);
        assert_eq!((cp.zones[1].name.as_str(), cp.zones[1].slot, cp.zones[1].channels.clone()), ("Local +", 1, vec![1, 2]));
        assert_eq!(duplicate(&mut cp, Table::Contacts, &[1]), vec![2]);
        assert_eq!((cp.contacts[1].name.as_str(), cp.contacts[1].id), ("TG 9 +", 9));
        cp.rx_lists.push(RxList { number: 1, name: "List".into(), contacts: vec![1] });
        assert_eq!(duplicate(&mut cp, Table::RxLists, &[1]), vec![2]);
        assert_eq!(cp.rx_lists[1].contacts, vec![1]);
        cp.dtmf_contacts.push(DtmfContact { number: 1, name: "Gate".into(), code: "123".into() });
        assert_eq!(duplicate(&mut cp, Table::Dtmf, &[1]), vec![2]);
        cp.aprs.push(Aprs::new(1, "Mobile 1"));
        assert_eq!(duplicate(&mut cp, Table::Aprs, &[1]), vec![2]);
        // an APRS name holds 8
        assert_eq!(cp.aprs[1].name, "Mobile 1");
    }

    #[test]
    fn bulk_edit_sets_one_field_on_the_picked_channels_only() {
        let mut cp = cp();
        apply(&mut cp, Table::Channels, &[1, 3], "rx_tone", "100", &[]).unwrap();
        apply(&mut cp, Table::Channels, &[1, 3], "power", "10", &[]).unwrap();
        apply(&mut cp, Table::Channels, &[1, 3], "zone_skip", "1", &[]).unwrap();
        let tones: Vec<_> = cp.channels.iter().map(|c| (c.number, c.rx_tone.as_str(), c.power, c.zone_skip)).collect();
        assert_eq!(tones, vec![(1, "100.0", 10, true), (2, "", 0, false), (3, "100.0", 10, true), (5, "", 0, false)]);
    }

    #[test]
    fn roaming_site_is_set_on_fm_and_dmr_channels_only() {
        let mut cp = cp();
        apply(&mut cp, Table::Channels, &[1, 3], "roam", "1", &[]).unwrap();
        let on = |cp: &Codeplug| cp.channels.iter().filter(|c| c.roam).map(|c| c.number).collect::<Vec<_>>();
        assert_eq!(on(&cp), vec![1, 3]);
        modes::set_kind(&mut cp.channels[1], modes::KIND_P25, Mode::Dmr, &[]);
        let e = apply(&mut cp, Table::Channels, &[1, 2, 3, 5], "roam", "1", &[]).unwrap_err();
        assert!(e.contains("Ch 2"), "{e}");
        assert_eq!(on(&cp), vec![1, 3], "nothing changes");
        apply(&mut cp, Table::Channels, &[1, 2, 3, 5], "roam", "0", &[]).unwrap();
        assert!(on(&cp).is_empty());
    }

    #[test]
    fn a_record_without_a_name_is_offered_by_its_number() {
        let mut cp = cp();
        for (number, name) in [(2, ""), (3, " ")] {
            cp.contacts.push(Contact { number, name: name.into(), id: 9, call_type: CallType::Group, timeslot: 0 });
        }
        let shown: Vec<_> = choices(&cp, Table::Channels, "contact", &[]).into_iter().map(|c| c.1).collect();
        assert_eq!(shown, ["none", "TG 9", "#2", "#3"]);
    }

    #[test]
    fn a_refused_value_changes_nothing() {
        let mut cp = cp();
        let before = cp.clone();
        assert!(apply(&mut cp, Table::Channels, &[1, 2], "rx_tone", "nonsense", &[]).is_err());
        assert!(apply(&mut cp, Table::Channels, &[1, 2], "rx", "1296", &[]).is_err());
        // a TX frequency in a receive-only band is refused on a channel whose RX is outside one
        assert!(apply(&mut cp, Table::Channels, &[1], "tx", "118.3", &[]).is_err());
        assert_eq!(cp, before);
    }

    #[test]
    fn the_receive_frequency_keeps_simplex_simplex_and_the_air_band_receive_only() {
        let mut cp = cp();
        apply(&mut cp, Table::Channels, &[1, 2], "rx", "446.0", &[]).unwrap();
        assert!(cp.channels[..2].iter().all(|c| c.rx_hz == 446_000_000 && c.tx_hz == 446_000_000));
        apply(&mut cp, Table::Channels, &[3], "rx", "118.3", &[]).unwrap();
        let c = cp.channels.iter().find(|c| c.number == 3).unwrap();
        assert!(c.rx_only && c.tx_hz == c.rx_hz);
    }

    #[test]
    fn mode_and_rx_only_follow_the_form() {
        let mut cp = cp();
        apply(&mut cp, Table::Channels, &[2], "mode", "dmr", &[]).unwrap();
        assert_eq!(cp.channels[1].mode, Mode::Dmr);
        assert!(apply(&mut cp, Table::Channels, &[2], "mode", "k9", &[]).is_err());
        apply(&mut cp, Table::Channels, &[1, 2], "rx_only", "1", &[]).unwrap();
        assert!(cp.channels[0].rx_only && cp.channels[1].rx_only);
        apply(&mut cp, Table::Channels, &[1], "rx_only", "0", &[]).unwrap();
        assert!(!cp.channels[0].rx_only);
    }

    #[test]
    fn the_other_tables_bulk_edit_and_zones_have_nothing_to_set() {
        let mut cp = cp();
        apply(&mut cp, Table::Contacts, &[1], "type", "private", &[]).unwrap();
        assert_eq!(cp.contacts[0].call_type, CallType::Private);
        assert!(apply(&mut cp, Table::Contacts, &[1], "id", "0", &[]).is_err());
        cp.dtmf_contacts.push(DtmfContact { number: 1, name: "Gate".into(), code: "1".into() });
        apply(&mut cp, Table::Dtmf, &[1], "code", "12a#", &[]).unwrap();
        assert_eq!(cp.dtmf_contacts[0].code, "12A#");
        assert!(apply(&mut cp, Table::Dtmf, &[1], "code", "xyz", &[]).is_err());
        cp.aprs.push(Aprs::new(1, "APRS 1"));
        apply(&mut cp, Table::Aprs, &[1], "path1", "wide1-1", &[]).unwrap();
        assert_eq!(cp.aprs[0].path1, "WIDE1-1");
        assert!(apply(&mut cp, Table::Aprs, &[1], "path1", "TOOLONGCALL", &[]).is_err());
        assert!(Table::Zones.fields().is_empty() && Table::RxLists.fields().is_empty());
        assert!(apply(&mut cp, Table::Zones, &[0], "name", "x", &[]).is_err());
        // name and number are never offered
        for t in [Table::Channels, Table::Contacts, Table::Dtmf, Table::Aprs] {
            assert!(t.fields().iter().all(|f| f.key != "name" && f.key != "number"));
        }
    }
}
