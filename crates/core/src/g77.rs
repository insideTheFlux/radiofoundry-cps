// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! The OpenGD77 CPS's codeplug file, `.g77` (RadioFoundry `docs/spec/codeplug-g77.md`): fills a codeplug from one. Every
//! position here is from that page. Ported from `site/static/js/codeplug/g77.js`. Its lists are as long as RadioFoundry's, so
//! records keep their numbers.

use crate::counted::counted;
use crate::fields::{bcd, get_coord, get_freq, get_tone, u16le};
use crate::freqs::{follow_listen, listen_band, ListenBand};
use crate::model::Codeplug;
use crate::records::{
    Aprs, CallType, Channel, Contact, DtmfContact, Mode, RxList, Zone, MAX_APRS, MAX_CHANNELS, MAX_CONTACTS, MAX_DTMF, MAX_RX_LISTS,
    MAX_ZONES,
};
use std::collections::BTreeMap;

pub const SIZE: usize = 131_072;

const CALLSIGN: usize = 224;
const DMR_ID: usize = 232;
const BOOT: [usize; 2] = [30_016, 30_032];
const APRS_AT: usize = 5512;
const DTMF_AT: usize = 12_168;
const ZONE_MARKS: usize = 32_784;
const ZONES: usize = 32_816;
const CONTACTS: usize = 95_776;
const LIST_MARKS: usize = 120_352;
const LISTS: usize = 120_480;
/// The marks of each 128 channels; their records start 16 bytes further on.
const CHANNEL_MARKS: [usize; 8] = [14_208, 45_488, 52_672, 59_856, 67_040, 74_224, 81_408, 88_592];
const CHANNEL: usize = 56;
const CONTACT: usize = 24;
const DTMF: usize = 32;
const APRS: usize = 64;
const LIST: usize = 80;
const ZONE: usize = 176;

const DIGITAL: u8 = 1;
const APRS_COMMENT: usize = 23;
const ID_TOP: u32 = 0xFF_FFFF;

/// A file with a value the format doesn't have where the reader needs one: where, never what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bad(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    NameChars,
    ContactId,
    PathChars,
    AprsComment,
    AprsMasking,
    ChannelType,
    BadFrequency,
    BadTone,
    ChannelContact,
    RadioId,
    TotOff,
}

impl Note {
    pub const ALL: [Note; 11] = [
        Note::NameChars, Note::ContactId, Note::PathChars, Note::AprsComment, Note::AprsMasking, Note::ChannelType, Note::BadFrequency,
        Note::BadTone, Note::ChannelContact, Note::RadioId, Note::TotOff,
    ];

    pub fn text(self, n: usize) -> String {
        counted(n, match self {
            Note::NameChars => "text(s) had characters that can't be read. A question mark is in their place.",
            Note::ContactId => "contact(s) had no valid DMR ID and were left out.",
            Note::PathChars => "text(s) of an APRS path had characters it can't have.\nSmall letters are capitals now. A text with others is left out.",
            Note::AprsComment => "APRS comment(s) were longer than 23 characters and were shortened.",
            Note::AprsMasking => "APRS configuration(s) lost the position masking they had.\nThe exact position is sent. Set the ambiguity here if you don't want that.",
            Note::ChannelType => "channel(s) of a type RadioFoundry has no channel for were left out.",
            Note::BadFrequency => "channel(s) had no usable frequency and were left out.",
            Note::BadTone => "tone(s) the radio can't hold were left out.",
            Note::ChannelContact => "channel(s) lost the contact they had.\nCheck them before you transmit: they call the first talkgroup of their RX group list.",
            Note::RadioId => "radio ID(s) were not valid and were left out.",
            Note::TotOff => "channel(s) had no TX timeout. The radio's own is used now.\nOn the radio: Settings > Talk & listen > TX timeout. It can be Off there.",
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub channels: usize,
    pub contacts: usize,
    pub rx_lists: usize,
    pub zones: usize,
    pub notes: Vec<(Note, usize)>,
}

fn note(notes: &mut Vec<(Note, usize)>, n: Note) {
    match notes.iter_mut().find(|(k, _)| *k == n) {
        Some((_, c)) => *c += 1,
        None => notes.push((n, 1)),
    }
}

/// The bytes of a text, up to its end (0x00 or 0xFF).
fn chars(b: &[u8], at: usize, len: usize) -> &[u8] {
    let raw = &b[at..at + len];
    &raw[..raw.iter().position(|c| matches!(c, 0x00 | 0xFF)).unwrap_or(len)]
}

/// `latin1`: whether bytes from 0xA0 on are known to be Latin-1; elsewhere only ASCII is sure.
fn text(b: &[u8], at: usize, len: usize, latin1: bool, notes: &mut Vec<(Note, usize)>) -> String {
    let mut unknown = false;
    let s = chars(b, at, len)
        .iter()
        .map(|&c| {
            if (0x20..0x7F).contains(&c) || (latin1 && c >= 0xA0) {
                char::from(c)
            } else {
                unknown = true;
                '?'
            }
        })
        .collect();
    if unknown {
        note(notes, Note::NameChars);
    }
    s
}

fn id_at(b: &[u8], at: usize) -> Option<u32> {
    bcd(u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]), 8)
}

/// Fills `cp` from the file `b`. Checks exactly the values it imports: other bytes can differ in a good file. On an error
/// `cp` is as it was.
pub fn import(cp: &mut Codeplug, b: &[u8]) -> Result<Report, Bad> {
    if b.len() != SIZE {
        return Err(Bad("file: size".into()));
    }
    if CHANNEL_MARKS.iter().all(|&at| b[at..at + 16].iter().all(|x| *x == 0)) {
        return Err(Bad("file: channels".into()));
    }
    let bit = |at: usize, n: usize| b[at + n / 8] & (1 << (n % 8)) != 0;
    let mut notes = Vec::new();
    // The record numbers that `n` references name, 0 (none) left out.
    let refs = |rec: &str, at: usize, n: usize, max: usize, field: &str| -> Result<Vec<u16>, Bad> {
        let all: Vec<u16> = (0..n).map(|i| u16le(b, at + 2 * i)).collect();
        if all.iter().any(|x| usize::from(*x) > max) {
            return Err(Bad(format!("{rec}: {field}")));
        }
        Ok(all.into_iter().filter(|x| *x != 0).collect())
    };

    let mut contacts: BTreeMap<u16, Contact> = BTreeMap::new();
    for n in 1..=MAX_CONTACTS {
        let at = CONTACTS + (n - 1) * CONTACT;
        if b[at] == 0xFF {
            continue;
        }
        let bad = |field: &str| Bad(format!("contact {n}: {field}"));
        let name = text(b, at, 16, true, &mut notes);
        if name.is_empty() {
            return Err(bad("name"));
        }
        let call_type = match b[at + 20] & 3 {
            0 => CallType::Group,
            1 => CallType::Private,
            2 => CallType::All,
            _ => return Err(bad("type")),
        };
        let id = if call_type == CallType::All { ID_TOP } else { id_at(b, at + 16).ok_or_else(|| bad("ID"))? };
        let timeslot = *[1u8, 0, 2].get(usize::from(b[at + 23] & 3)).ok_or_else(|| bad("timeslot"))?;
        if (1..=ID_TOP).contains(&id) {
            contacts.insert(n as u16, Contact { number: n as u16, name, id, call_type, timeslot });
        } else {
            note(&mut notes, Note::ContactId);
        }
    }

    let mut rx_lists: BTreeMap<u8, RxList> = BTreeMap::new();
    for n in 1..=MAX_RX_LISTS {
        let (at, mark) = (LISTS + (n - 1) * LIST, usize::from(b[LIST_MARKS + n - 1]));
        if mark == 0 {
            continue;
        }
        let rec = format!("TG list {n}");
        let members = refs(&rec, at + 16, 32, MAX_CONTACTS, "contact")?;
        if members.len() != mark - 1 {
            return Err(Bad(format!("{rec}: number of contacts")));
        }
        let name = text(b, at, 16, true, &mut notes);
        if name.is_empty() {
            return Err(Bad(format!("{rec}: name")));
        }
        let contacts = members.into_iter().filter(|c| contacts.contains_key(c)).collect();
        rx_lists.insert(n as u8, RxList { number: n as u8, name, contacts });
    }

    let mut aprs: BTreeMap<u8, Aprs> = BTreeMap::new();
    for n in 1..=MAX_APRS {
        let at = APRS_AT + (n - 1) * APRS;
        let r = &b[at..at + APRS];
        if r[0] == 0xFF {
            continue;
        }
        let bad = |field: &str| Bad(format!("APRS configuration {n}: {field}"));
        let (lat, lon) = (get_coord(r[11], r[10], r[9]), get_coord(r[14], r[13], r[12]));
        let mut comment = text(b, at + 31, 24, false, &mut notes);
        if lat.abs() > 90.0 || lon.abs() > 180.0 || [9, 12].iter().any(|&o| u16le(r, o) & 0x7FFF > 9999) {
            return Err(bad("position"));
        }
        if comment.chars().count() > APRS_COMMENT {
            note(&mut notes, Note::AprsComment);
            comment.truncate(APRS_COMMENT); // ASCII only
        }
        // the steps of the CPS's position masking are not RadioFoundry's
        if r[61] >> 5 != 0 {
            note(&mut notes, Note::AprsMasking);
        }
        let mut a = Aprs::new(n as u8, &text(b, at, 8, false, &mut notes));
        if a.name.is_empty() {
            return Err(bad("name"));
        }
        if r[8] > 15 {
            return Err(bad("SSID"));
        }
        // A path entry as the editor takes it: capitals and digits, then the SSID.
        let mut via = |o: usize| -> Result<String, Bad> {
            let call = chars(r, o, 6);
            if call.is_empty() {
                return Ok(String::new());
            }
            let ok = call.iter().all(u8::is_ascii_alphanumeric);
            if !ok || call.iter().any(u8::is_ascii_lowercase) {
                note(&mut notes, Note::PathChars);
            }
            if !ok {
                return Ok(String::new());
            }
            let upper: String = call.iter().map(|c| char::from(c.to_ascii_uppercase())).collect();
            match r[o + 6] {
                0 => Ok(upper),
                s @ 1..=15 => Ok(format!("{upper}-{s}")),
                _ => Err(bad("path SSID")),
            }
        };
        (a.path1, a.path2) = (via(15)?, via(22)?);
        let freq = u32::from_le_bytes([r[55], r[56], r[57], r[58]]);
        if r[30] > 93 {
            return Err(bad("icon"));
        }
        if freq > 99_999_999 {
            return Err(bad("TX frequency"));
        }
        (a.ssid, a.lat, a.lon, a.comment, a.tx_hz) = (r[8], lat, lon, comment, u64::from(freq) * 10);
        (a.sym_table, a.sym_code) = (if r[29] & 1 != 0 { '\\' } else { '/' }, char::from(0x21 + r[30]));
        (a.baud300, a.use_fixed, a.qsy, a.silent) = (r[61] & 1 != 0, r[61] & 2 != 0, r[61] & 4 != 0, r[61] & 8 != 0);
        aprs.insert(n as u8, a);
    }

    let mut channels: BTreeMap<u16, Channel> = BTreeMap::new();
    for n in 1..=MAX_CHANNELS {
        let (marks, k) = (CHANNEL_MARKS[(n - 1) / 128], (n - 1) % 128);
        if !bit(marks, k) {
            continue;
        }
        let rec = format!("channel {n}");
        let bad = |field: &str| Bad(format!("{rec}: {field}"));
        let upto = |v: u8, max: u8, field: &str| if v <= max { Ok(v) } else { Err(bad(field)) };
        let at = marks + 16 + k * CHANNEL;
        let r = &b[at..at + CHANNEL];
        let name = text(b, at, 16, true, &mut notes);
        if name.is_empty() {
            return Err(bad("name"));
        }
        let mode = r[24] & 3;
        let rx_hz = get_freq(r, 16).ok_or_else(|| bad("RX frequency"))?;
        let band = listen_band(rx_hz);
        // RadioFoundry chooses broadcast FM and AM by the frequency, so elsewhere these modes have no channel
        let needs = match mode {
            2 => Some(ListenBand::Broadcast),
            3 => Some(ListenBand::Air),
            _ => None,
        };
        if needs.is_some() && needs != band {
            note(&mut notes, Note::ChannelType);
            continue;
        }
        let Some(tx_hz) = (if band.is_some() { Some(rx_hz) } else { get_freq(r, 20) }) else {
            note(&mut notes, Note::BadFrequency);
            continue;
        };
        let mut c = Channel::new(n as u16, rx_hz, tx_hz);
        c.name = name;
        c.mode = if mode == DIGITAL { Mode::Dmr } else { Mode::Fm };
        c.power = upto(r[25] & 0x0F, 10, "power")?;
        c.tot = u16::from(upto(r[27], 33, "TOT")?) * 15;
        (c.rx_only, c.all_skip, c.zone_skip, c.vox) = (r[51] & 0x04 != 0, r[51] & 0x10 != 0, r[51] & 0x20 != 0, r[51] & 0x40 != 0);
        (c.no_beep, c.no_eco, c.use_location) = (r[38] & 0x40 != 0, r[38] & 0x20 != 0, r[38] & 0x08 != 0);
        (c.lat, c.lon) = (get_coord(r[29], r[28], r[26]), get_coord(r[36], r[31], r[30]));
        c.aprs = Some(upto(r[45], MAX_APRS as u8, "APRS")?).filter(|a| aprs.contains_key(a)).unwrap_or(0);
        c.bw = 12.5;
        // the CPS fills these in for one kind of channel only: the other kind's bytes mean nothing
        if mode == DIGITAL {
            let contact = refs(&rec, at + 46, 1, MAX_CONTACTS, "contact")?.first().copied();
            c.contact = contact.filter(|x| contacts.contains_key(x)).unwrap_or(0);
            // the radio then calls the first talkgroup of the TG list (dmr-voice.md 2)
            if contact.is_some() && c.contact == 0 {
                note(&mut notes, Note::ChannelContact);
            }
            if r[38] & 0x80 != 0 {
                c.dmr_id = u32::from_be_bytes([0, r[39], r[40], r[41]]);
                if c.dmr_id == 0 {
                    note(&mut notes, Note::RadioId);
                }
            }
            c.color_code = upto(r[44], 15, "color code")?;
            c.timeslot = if r[49] & 0x40 != 0 { 2 } else { 1 };
            c.rx_list = Some(upto(r[43], MAX_RX_LISTS as u8, "TG list")?).filter(|l| rx_lists.contains_key(l)).unwrap_or(0);
            c.dmo = r[38] & 0x04 != 0;
            (c.alias_ts1, c.alias_ts2) = (r[48] & 3, (r[48] >> 2) & 3);
        } else {
            c.color_code = 0;
            if r[51] & 0x02 != 0 {
                c.bw = 25.0;
            }
            c.squelch = upto(r[55] & 0x1F, 21, "squelch")?;
            let mut tone = |o: usize| {
                let t = get_tone(r, o);
                if t.is_empty() && u16le(r, o) != 0xFFFF {
                    note(&mut notes, Note::BadTone);
                }
                t
            };
            (c.rx_tone, c.tx_tone) = (tone(32), tone(34));
        }
        if c.tot == 0 {
            note(&mut notes, Note::TotOff);
        }
        follow_listen(&mut c);
        channels.insert(n as u16, c);
    }

    let mut zones = Vec::new();
    for n in 1..=MAX_ZONES {
        if !bit(ZONE_MARKS, n - 1) {
            continue;
        }
        let (rec, at) = (format!("zone {n}"), ZONES + (n - 1) * ZONE);
        let name = text(b, at, 16, true, &mut notes);
        if name.is_empty() {
            return Err(Bad(format!("{rec}: name")));
        }
        let members = refs(&rec, at + 16, 80, MAX_CHANNELS, "channel")?;
        zones.push(Zone { slot: zones.len(), name, channels: members.into_iter().filter(|c| channels.contains_key(c)).collect(), last: 0 });
    }

    let mut dtmf_contacts = Vec::new();
    for n in 1..=MAX_DTMF {
        let at = DTMF_AT + (n - 1) * DTMF;
        if b[at] == 0xFF {
            continue;
        }
        let name = text(b, at, 16, true, &mut notes);
        if name.is_empty() {
            return Err(Bad(format!("DTMF contact {n}: name")));
        }
        let digits = b[at + 16..at + DTMF].iter().take_while(|d| **d != 0xFF);
        let code: Option<String> = digits.map(|d| b"0123456789ABCD*#".get(usize::from(*d)).map(|c| char::from(*c))).collect();
        let code = code.ok_or_else(|| Bad(format!("DTMF contact {n}: code")))?;
        if !code.is_empty() {
            dtmf_contacts.push(DtmfContact { number: n as u8, name, code });
        }
    }

    let dmr_id = id_at(b, DMR_ID).filter(|id| (1..=ID_TOP).contains(id));
    if dmr_id.is_none() {
        note(&mut notes, Note::RadioId);
    }
    let g = &mut cp.general;
    g.dmr_id = dmr_id.unwrap_or(0);
    g.radio_name = text(b, CALLSIGN, 8, false, &mut notes);
    g.boot_line1 = text(b, BOOT[0], 16, false, &mut notes);
    g.boot_line2 = text(b, BOOT[1], 16, false, &mut notes);
    cp.channels = channels.into_values().collect();
    cp.contacts = contacts.into_values().collect();
    cp.rx_lists = rx_lists.into_values().collect();
    cp.aprs = aprs.into_values().collect();
    (cp.zones, cp.dtmf_contacts) = (zones, dtmf_contacts);
    Ok(Report { channels: cp.channels.len(), contacts: cp.contacts.len(), rx_lists: cp.rx_lists.len(), zones: cp.zones.len(), notes })
}
