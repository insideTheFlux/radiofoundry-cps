// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux
//
// Stock TYT-family codeplugs (RadioFoundry's `docs/spec/codeplug-stock-tyt.md`): the MD-UV380 family (DM-1701, RT84,
// MD-UV380/390, RT3S, MD-2017) and the MD-380 family, as they sit in the radio's SPI flash. Recognizes one, reads its
// records and fills the codeplug from it the way the stock DM-32UV import does. Ported from RadioFoundry's
// `site/static/js/codeplug/stock_tyt.js`, with the same note codes; nothing is taken from any other source.

use crate::fields::{get_freq, get_tone, u16le};
use crate::model::Codeplug;
use crate::records::{
    CallType, Channel, Contact, Mode, RxList, Zone, MAX_CHANNELS, MAX_CONTACTS, MAX_RX_LISTS,
    MAX_ZONES,
};
use crate::stock_dm32::{keep_wanted, shorten, Note, Notes, Report};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// The MD-UV380 family: a two-region codeplug with 3000 channels.
    Uv380,
    /// The 256 KB family: one 256 KB codeplug image with 1000 channels.
    Md380,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Uv380 => "MD-UV380 family",
            Family::Md380 => "MD-380 family",
        }
    }
}

/// Table addresses and counts per family (spec 3.2).
struct Layout {
    channels: usize,
    n_channels: usize,
    contacts: usize,
    n_contacts: usize,
    lists: usize,
    n_lists: usize,
    zones: usize,
    n_zones: usize,
    zone_ext: usize,
}

const UV380: Layout = Layout {
    channels: 0x110000,
    n_channels: 3000,
    contacts: 0x140000,
    n_contacts: 10000,
    lists: 0xEC20,
    n_lists: 250,
    zones: 0x149E0,
    n_zones: 250,
    zone_ext: 0x31000,
};
const MD380: Layout = Layout {
    channels: 0x1EE00,
    n_channels: 1000,
    contacts: 0x5F80,
    n_contacts: 1000,
    lists: 0xEC20,
    n_lists: 250,
    zones: 0x149E0,
    n_zones: 250,
    zone_ext: 0,
};

fn layout(f: Family) -> &'static Layout {
    match f {
        Family::Uv380 => &UV380,
        Family::Md380 => &MD380,
    }
}

const CH: usize = 64;
const CONTACT: usize = 36;
const LIST: usize = 96;
const ZONE: usize = 64;
const ZONE_EXT: usize = 224;

const BOOT1: usize = 0x2040;
const BOOT2: usize = 0x2054;
const BOOT_LEN: usize = 10;
const DMR_ID: usize = 0x2084;
const RADIO_NAME: usize = 0x20B0;
const RADIO_NAME_LEN: usize = 16;

/// RadioFoundry's settings ring and sector journal on these radios: once RadioFoundry has claimed the area, stock
/// records there are gone, and RadioFoundry's own bytes must not read as records.
const RFOUNDRY_AREA: (usize, usize) = (0x11000, 0x1B000);
const MAGICS: [&[u8; 4]; 3] = [b"OSET", b"OJNL", b"OJN2"];

/// A TYT MD-380 CPS file (`.rdt`): its size and the header it puts before the codeplug.
pub const RDT_MD380: usize = 262_709;
/// The size of the MD-UV380 family's `.rdt`, whose layout isn't read.
pub const RDT_UV380: usize = 852_533;
const RDT_HEADER: usize = 549;
pub const MD380_SIZE: usize = 0x40000;
#[cfg(test)]
const UV380_SIZE: usize = 0x1A0000;

const HIGH: u8 = 9;
const LOW: u8 = 3;

/// The codeplug bytes at their flash addresses: a TYT MD-380 CPS file loses its header.
pub fn stock_bytes(bytes: &[u8]) -> &[u8] {
    if bytes.len() == RDT_MD380 {
        &bytes[RDT_HEADER..RDT_HEADER + MD380_SIZE]
    } else {
        bytes
    }
}

/// Whether the stock settings hold a DMR ID a radio can have.
pub fn has_dmr_id(b: &[u8]) -> bool {
    b.get(DMR_ID..DMR_ID + 3)
        .is_some_and(|id| (1..=16_776_415).contains(&u32::from_le_bytes([id[0], id[1], id[2], 0])))
}

/// Whether RadioFoundry has claimed its settings area in these bytes.
pub fn rfoundry_claimed(b: &[u8]) -> bool {
    if b.len() < RFOUNDRY_AREA.1 {
        return false;
    }
    let at = |a: usize| &b[a..a + 4];
    let mut a = RFOUNDRY_AREA.0;
    while a < 0x19000 {
        if at(a) == b"OSET" {
            return true;
        }
        a += 256;
    }
    MAGICS.iter().any(|m| at(0x19000) == &m[..] || at(0x1A000) == &m[..])
}

/// UTF-16LE text of up to `n` characters, and whether it is valid: every character 0x20 or above and not 0xFFFF,
/// with only 0x0000 after the first 0x0000.
pub fn utf16(b: &[u8], off: usize, n: usize) -> (String, bool) {
    let mut units: Vec<u16> = Vec::new();
    let (mut ok, mut end) = (true, false);
    for i in 0..n {
        let c = u16le(b, off + 2 * i);
        if end {
            if c != 0 {
                ok = false;
            }
        } else if c == 0 {
            end = true;
        } else {
            if c < 0x20 || c == 0xFFFF {
                ok = false;
            }
            units.push(c);
        }
    }
    (String::from_utf16_lossy(&units), ok)
}

/// The text of a valid name; "" for an erased or broken one (RadioFoundry's settings area overlaps the lists and
/// zones, spec 3.2).
fn ok_text(b: &[u8], off: usize, n: usize) -> String {
    let (t, ok) = utf16(b, off, n);
    if ok {
        t
    } else {
        String::new()
    }
}

#[derive(Clone, Debug)]
struct StockChannel {
    index: usize,
    name: String,
    name_ok: bool,
    rx_hz: Option<u64>,
    tx_hz: Option<u64>,
    dmr: bool,
    wide: bool,
    rx_only: bool,
    timeslot: u8,
    color_code: u8,
    vox: bool,
    high: bool,
    contact: u16,
    tot: u16,
    scan_list: u8,
    rx_list: u8,
    rx_tone: String,
    tx_tone: String,
}

/// The fields of a channel record, or `None` when it isn't in use.
fn read_channel(r: &[u8]) -> Option<StockChannel> {
    let mode = r[0] & 3;
    let (name, name_ok) = utf16(r, 0x20, 16);
    if name.is_empty() || (mode != 1 && mode != 2) {
        return None;
    }
    Some(StockChannel {
        index: 0,
        name,
        name_ok,
        rx_hz: get_freq(r, 0x10),
        tx_hz: get_freq(r, 0x14),
        dmr: mode == 2,
        wide: r[0] & 0x08 != 0,
        rx_only: r[1] & 0x02 != 0,
        timeslot: if (r[1] >> 2) & 3 == 2 { 2 } else { 1 },
        color_code: r[1] >> 4,
        vox: r[4] & 0x10 != 0,
        high: r[4] & 0x20 != 0,
        contact: u16le(r, 6),
        tot: u16::from(r[8]) * 15,
        scan_list: r[0x0A],
        rx_list: r[0x0C],
        rx_tone: get_tone(r, 0x18),
        tx_tone: get_tone(r, 0x1A),
    })
}

/// Good and bad in-use channels of a family's table (spec section 2, step 2).
pub fn evidence(bytes: &[u8], family: Family) -> (usize, usize) {
    let l = layout(family);
    let (mut good, mut bad) = (0, 0);
    for i in 0..l.n_channels {
        let a = l.channels + i * CH;
        if a + CH > bytes.len() {
            break;
        }
        let Some(c) = read_channel(&bytes[a..a + CH]) else { continue };
        if c.name_ok && c.rx_hz.is_some() && c.tx_hz.is_some() {
            good += 1;
        } else {
            bad += 1;
        }
    }
    (good, bad)
}

/// The family a stock codeplug belongs to, if the bytes are one.
pub fn detect(bytes: &[u8]) -> Option<Family> {
    let b = stock_bytes(bytes);
    for f in [Family::Uv380, Family::Md380] {
        let (good, bad) = evidence(b, f);
        if good > 0 && bad * 4 <= good {
            return Some(f);
        }
    }
    None
}

#[derive(Clone, Debug)]
struct Row<T> {
    index: usize,
    v: T,
}

#[derive(Clone)]
struct StockContact {
    name: String,
    call_type: CallType,
    id: u32,
}

#[derive(Clone)]
struct StockList {
    name: String,
    contacts: Vec<usize>,
}

struct StockZone {
    name: String,
    a: Vec<usize>,
    b: Vec<usize>,
}

struct Stock {
    radio_name: String,
    dmr_id: u32,
    boot1: String,
    boot2: String,
    channels: Vec<StockChannel>,
    contacts: Vec<Row<StockContact>>,
    lists: Vec<Row<StockList>>,
    zones: Vec<StockZone>,
    claimed: bool,
}

fn read_stock(bytes: &[u8], family: Family) -> Stock {
    let b = stock_bytes(bytes);
    let l = layout(family);
    let claimed = rfoundry_claimed(b);
    let rec = |base: usize, size: usize, i: usize| -> Option<&[u8]> {
        let a = base + i * size;
        if a + size > b.len() {
            return None;
        }
        if claimed && a < RFOUNDRY_AREA.1 && a + size > RFOUNDRY_AREA.0 {
            return None;
        }
        Some(&b[a..a + size])
    };
    let indexes = |r: &[u8], off: usize, n: usize| -> Vec<usize> {
        let mut out = Vec::new();
        for i in 0..n {
            let x = u16le(r, off + 2 * i);
            if x == 0 {
                break;
            }
            out.push(usize::from(x));
        }
        out
    };
    let mut dmr_id =
        u32::from(b[DMR_ID]) | (u32::from(b[DMR_ID + 1]) << 8) | (u32::from(b[DMR_ID + 2]) << 16);
    if dmr_id == 0xFF_FFFF {
        dmr_id = 0;
    }
    let mut s = Stock {
        radio_name: ok_text(b, RADIO_NAME, RADIO_NAME_LEN),
        dmr_id,
        boot1: ok_text(b, BOOT1, BOOT_LEN),
        boot2: ok_text(b, BOOT2, BOOT_LEN),
        channels: Vec::new(),
        contacts: Vec::new(),
        lists: Vec::new(),
        zones: Vec::new(),
        claimed,
    };
    for i in 0..l.n_channels {
        if let Some(r) = rec(l.channels, CH, i) {
            if let Some(mut c) = read_channel(r) {
                c.index = i + 1;
                s.channels.push(c);
            }
        }
    }
    for i in 0..l.n_contacts {
        let Some(r) = rec(l.contacts, CONTACT, i) else { break };
        let call_type = match r[3] & 3 {
            1 => CallType::Group,
            2 => CallType::Private,
            3 => CallType::All,
            _ => continue,
        };
        let name = ok_text(r, 4, 16);
        if name.is_empty() {
            continue;
        }
        let id = u32::from(r[0]) | (u32::from(r[1]) << 8) | (u32::from(r[2]) << 16);
        s.contacts.push(Row { index: i + 1, v: StockContact { name, call_type, id } });
    }
    for i in 0..l.n_lists {
        let Some(r) = rec(l.lists, LIST, i) else { continue };
        let name = ok_text(r, 0, 16);
        if name.is_empty() {
            continue;
        }
        s.lists.push(Row { index: i + 1, v: StockList { name, contacts: indexes(r, 0x20, 32) } });
    }
    for i in 0..l.n_zones {
        let Some(r) = rec(l.zones, ZONE, i) else { continue };
        let name = ok_text(r, 0, 16);
        if name.is_empty() {
            continue;
        }
        let mut a = indexes(r, 0x20, 16);
        let mut bl = Vec::new();
        let x = if l.zone_ext != 0 { rec(l.zone_ext, ZONE_EXT, i) } else { None };
        if let Some(x) = x {
            if a.len() == 16 {
                a.extend(indexes(x, 0, 48));
            }
            bl = indexes(x, 0x60, 64);
        }
        s.zones.push(StockZone { name, a, b: bl });
    }
    s
}

/// Fills `cp` from a stock codeplug (the flash's bytes, or an MD-380 `.rdt`). Every table the stock codeplug has is
/// replaced; DTMF contacts and APRS configurations are emptied, and the VFOs lose their references.
pub fn import_stock(cp: &mut Codeplug, bytes: &[u8], family: Family) -> Report {
    let s = read_stock(bytes, family);
    let mut notes = Notes::default();

    let mut stock_channels: Vec<&StockChannel> = Vec::new();
    for c in &s.channels {
        if c.rx_hz.is_some() && c.tx_hz.is_some() {
            stock_channels.push(c);
        } else {
            notes.add(Note::BadFrequency, 1);
        }
    }
    if stock_channels.len() > MAX_CHANNELS {
        notes.add(Note::TooManyChannels, stock_channels.len() - MAX_CHANNELS);
        stock_channels.truncate(MAX_CHANNELS);
    }
    if stock_channels.iter().any(|c| c.scan_list != 0) {
        notes.add(Note::ScanLists, 1);
    }
    // the stock 0 is "off"; RadioFoundry's 0 is the radio's TX timeout
    let tot_off = stock_channels.iter().filter(|c| c.tot == 0).count();
    if tot_off > 0 {
        notes.add(Note::TotOff, tot_off);
    }
    if s.claimed {
        notes.add(Note::SettingsArea, 1);
    }

    // RX group lists, then contacts: the ones kept channels and lists refer to come first when a table is too long
    let list_refs: HashSet<usize> = stock_channels
        .iter()
        .filter(|c| c.dmr && c.rx_list != 0)
        .map(|c| usize::from(c.rx_list))
        .collect();
    let stock_lists = keep_wanted(s.lists.clone(), MAX_RX_LISTS, |l| l.index, &list_refs);
    if s.lists.len() > stock_lists.len() {
        notes.add(Note::TooManyRxLists, s.lists.len() - stock_lists.len());
    }
    let mut contact_refs: HashSet<usize> = stock_channels
        .iter()
        .filter(|c| c.dmr && c.contact != 0)
        .map(|c| usize::from(c.contact))
        .collect();
    for l in &stock_lists {
        contact_refs.extend(l.v.contacts.iter().copied());
    }
    let stock_contacts = keep_wanted(s.contacts.clone(), MAX_CONTACTS, |c| c.index, &contact_refs);
    if s.contacts.len() > stock_contacts.len() {
        notes.add(Note::TooManyContacts, s.contacts.len() - stock_contacts.len());
    }

    let mut contact_of: HashMap<usize, u16> = HashMap::new();
    let mut contacts = Vec::new();
    for (i, c) in stock_contacts.iter().enumerate() {
        let number = i as u16 + 1;
        contact_of.insert(c.index, number);
        contacts.push(Contact {
            number,
            name: shorten(&mut notes, &c.v.name, 16),
            id: if c.v.call_type == CallType::All { 0xFF_FFFF } else { c.v.id },
            call_type: c.v.call_type,
            timeslot: 0,
        });
    }
    let mut list_of: HashMap<usize, u8> = HashMap::new();
    let mut rx_lists = Vec::new();
    for (i, l) in stock_lists.iter().enumerate() {
        let members: Vec<u16> = l.v.contacts.iter().filter_map(|n| contact_of.get(n).copied()).collect();
        if members.len() > 32 {
            notes.add(Note::ListCut, 1);
        }
        let number = i as u8 + 1;
        list_of.insert(l.index, number);
        rx_lists.push(RxList {
            number,
            name: shorten(&mut notes, &l.v.name, 16),
            contacts: members.into_iter().take(32).collect(),
        });
    }

    let mut channel_of: HashMap<usize, u16> = HashMap::new();
    let mut channels = Vec::new();
    for (i, c) in stock_channels.iter().enumerate() {
        let number = i as u16 + 1;
        let mut x = Channel::new(number, c.rx_hz.unwrap_or(0), c.tx_hz.unwrap_or(0));
        x.name = shorten(&mut notes, &c.name, 16);
        x.mode = if c.dmr { Mode::Dmr } else { Mode::Fm };
        x.power = if c.high { HIGH } else { LOW };
        x.tot = c.tot;
        if !c.dmr {
            x.rx_tone = c.rx_tone.clone();
            x.tx_tone = c.tx_tone.clone();
        } else {
            x.rx_tone = String::new();
            x.tx_tone = String::new();
        }
        x.bw = if c.dmr { 12.5 } else if c.wide { 25.0 } else { 12.5 };
        x.rx_only = c.rx_only;
        x.vox = c.vox;
        x.squelch = 0;
        x.color_code = if c.dmr { c.color_code } else { 0 };
        x.timeslot = if c.dmr { c.timeslot } else { 1 };
        x.contact = if c.dmr { contact_of.get(&usize::from(c.contact)).copied().unwrap_or(0) } else { 0 };
        x.rx_list = if c.dmr { list_of.get(&usize::from(c.rx_list)).copied().unwrap_or(0) } else { 0 };
        channel_of.insert(c.index, number);
        channels.push(x);
    }

    // Zones: a B list makes two zones, "<name> A" and "<name> B", as a qdmr import does
    let pick = |list: &[usize]| -> Vec<u16> {
        list.iter().filter_map(|n| channel_of.get(n).copied()).collect()
    };
    let mut zones: Vec<(String, Vec<u16>)> = Vec::new();
    for z in &s.zones {
        let (a, b) = (pick(&z.a), pick(&z.b));
        if !b.is_empty() {
            zones.push((shorten(&mut notes, &format!("{} A", z.name), 16), a));
            zones.push((shorten(&mut notes, &format!("{} B", z.name), 16), b));
        } else {
            zones.push((shorten(&mut notes, &z.name, 16), a));
        }
    }
    for z in zones.iter_mut() {
        if z.1.len() > 80 {
            notes.add(Note::ZoneCut, 1);
            z.1.truncate(80);
        }
    }
    if zones.len() > MAX_ZONES {
        notes.add(Note::TooManyZones, zones.len() - MAX_ZONES);
        zones.truncate(MAX_ZONES);
    }

    cp.channels = channels;
    cp.contacts = contacts;
    cp.rx_lists = rx_lists;
    cp.zones = zones
        .into_iter()
        .enumerate()
        .map(|(slot, (name, channels))| Zone { slot, name, channels, last: 0 })
        .collect();
    cp.dtmf_contacts.clear();
    cp.aprs.clear();
    for v in cp.vfo.iter_mut().flatten() {
        v.contact = 0;
        v.rx_list = 0;
        v.aprs = 0;
    }
    cp.general.dmr_id = s.dmr_id;
    cp.general.radio_name = shorten(&mut notes, &s.radio_name, 8);
    cp.general.boot_line1 = shorten(&mut notes, &s.boot1, 16);
    cp.general.boot_line2 = shorten(&mut notes, &s.boot2, 16);

    Report {
        channels: cp.channels.len(),
        contacts: cp.contacts.len(),
        rx_lists: cp.rx_lists.len(),
        zones: cp.zones.len(),
        notes: notes.0,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fields::{put16, put_freq, put_tone};
    use crate::Image;

    fn put_text(b: &mut [u8], off: usize, chars: usize, text: &str) {
        b[off..off + 2 * chars].fill(0);
        for (i, u) in text.encode_utf16().take(chars).enumerate() {
            b[off + 2 * i] = u as u8;
            b[off + 2 * i + 1] = (u >> 8) as u8;
        }
    }

    /// A made-up MD-380 image: the records stock software leaves unused, two channels, a contact, a list and a zone.
    pub(crate) fn md380() -> Vec<u8> {
        let l = &MD380;
        let mut b = vec![0xFF; MD380_SIZE];
        for i in 0..l.n_channels {
            let r = &mut b[l.channels + i * CH..l.channels + (i + 1) * CH];
            r[..0x0F].fill(0);
            r[0] = 0x43;
            r[0x20..].fill(0);
        }
        for i in 0..l.n_contacts {
            let a = l.contacts + i * CONTACT;
            b[a..a + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xC0]);
            b[a + 4..a + 36].fill(0);
        }
        b[l.lists..l.lists + l.n_lists * LIST].fill(0);
        b[l.zones..l.zones + l.n_zones * ZONE].fill(0);
        put_text(&mut b, RADIO_NAME, 16, "TESTRAD");
        b[DMR_ID..DMR_ID + 3].copy_from_slice(&[0x39, 0x30, 0x00]); // 12345
        put_text(&mut b, BOOT1, 10, "Hello");
        let ch = |b: &mut Vec<u8>, n: usize, name: &str, dmr: bool, rx: u64, high: bool| {
            let a = l.channels + (n - 1) * CH;
            let r = &mut b[a..a + CH];
            r.fill(0);
            r[0] = if dmr { 2 } else { 1 } | 0x08 | 0x60;
            r[1] = (3 << 4) | (1 << 2);
            r[4] = if high { 0x20 } else { 0 } | 0x04;
            r[6] = 1;
            r[8] = 4; // 60 s
            r[0x0F] = 0xFF;
            put_freq(r, 0x10, rx);
            put_freq(r, 0x14, rx);
            put_tone(r, 0x18, "88.5");
            put_text(r, 0x20, 16, name);
        };
        ch(&mut b, 1, "Simplex", false, 146_520_000, false);
        ch(&mut b, 2, "Digital", true, 446_000_000, true);
        let a = l.contacts;
        b[a..a + 4].copy_from_slice(&[9, 0, 0, 0xC1]);
        put_text(&mut b, a + 4, 16, "TG 9");
        let a = l.lists;
        put_text(&mut b, a, 16, "Local");
        put16(&mut b, a + 0x20, 1);
        let a = l.zones;
        put_text(&mut b, a, 16, "Home");
        put16(&mut b, a + 0x20, 1);
        put16(&mut b, a + 0x22, 2);
        b
    }

    #[test]
    fn a_stock_md380_image_is_recognized_and_read() {
        let b = md380();
        assert_eq!(detect(&b), Some(Family::Md380));
        let mut cp = Codeplug::decode(&Image::blank());
        let r = import_stock(&mut cp, &b, Family::Md380);
        assert_eq!((r.channels, r.contacts, r.rx_lists, r.zones), (2, 1, 1, 1));
        let (c1, c2) = (&cp.channels[0], &cp.channels[1]);
        assert_eq!((c1.name.as_str(), c1.mode, c1.rx_hz, c1.power), ("Simplex", Mode::Fm, 146_520_000, LOW));
        assert_eq!((c1.rx_tone.as_str(), c1.bw, c1.tot), ("88.5", 25.0, 60));
        assert_eq!((c2.mode, c2.power, c2.color_code, c2.timeslot), (Mode::Dmr, HIGH, 3, 1));
        assert_eq!((c2.contact, c2.rx_tone.as_str(), c2.bw), (1, "", 12.5));
        assert_eq!(cp.zones[0].channels, vec![1, 2]);
        assert_eq!((cp.general.dmr_id, cp.general.radio_name.as_str()), (12345, "TESTRAD"));
    }

    #[test]
    fn an_rdt_file_loses_its_header() {
        let mut rdt = vec![0u8; RDT_MD380];
        rdt[RDT_HEADER..RDT_HEADER + MD380_SIZE].copy_from_slice(&md380());
        assert_eq!(detect(&rdt), Some(Family::Md380));
    }

    #[test]
    fn blank_and_noise_are_not_stock_codeplugs() {
        assert_eq!(detect(&vec![0xFF; 0x1A0000]), None);
        assert_eq!(detect(Image::blank().bytes()), None);
        let mut x: u32 = 12345;
        let noise: Vec<u8> = (0..0x1A0000)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (x >> 24) as u8
            })
            .collect();
        assert_eq!(detect(&noise), None);
    }

    #[test]
    fn a_zone_with_a_b_list_becomes_two_zones_and_one_with_a_claimed_area_notes_it() {
        let mut b = vec![0xFF; UV380_SIZE];
        let l = &UV380;
        for i in 0..l.n_channels {
            let r = &mut b[l.channels + i * CH..l.channels + (i + 1) * CH];
            r[..0x0F].fill(0);
            r[0] = 0x43;
            r[0x20..].fill(0);
        }
        b[l.zones..l.zones + l.n_zones * ZONE].fill(0);
        b[l.zone_ext..l.zone_ext + l.n_zones * ZONE_EXT].fill(0);
        let a = l.channels;
        let r = &mut b[a..a + CH];
        r.fill(0);
        r[0] = 1 | 0x60;
        r[0x0F] = 0xFF;
        put_freq(r, 0x10, 146_520_000);
        put_freq(r, 0x14, 146_520_000);
        put_text(r, 0x20, 16, "One");
        put_text(&mut b, l.zones, 16, "Both");
        put16(&mut b, l.zones + 0x20, 1);
        put16(&mut b, l.zone_ext + 0x60, 1);
        let mut cp = Codeplug::decode(&Image::blank());
        let r = import_stock(&mut cp, &b, Family::Uv380);
        let names: Vec<&str> = cp.zones.iter().map(|z| z.name.as_str()).collect();
        assert_eq!(names, vec!["Both A", "Both B"]);
        assert!(!r.notes.iter().any(|(n, _)| *n == Note::SettingsArea));
        b[0x11000..0x11004].copy_from_slice(b"OSET");
        assert!(rfoundry_claimed(&b));
        let mut cp = Codeplug::decode(&Image::blank());
        let r = import_stock(&mut cp, &b, Family::Uv380);
        assert!(r.notes.iter().any(|(n, _)| *n == Note::SettingsArea));
    }

    #[test]
    fn utf16_names_need_printable_characters_and_zeros_after_the_end() {
        let mut b = vec![0u8; 32];
        put_text(&mut b, 0, 16, "AB");
        assert_eq!(utf16(&b, 0, 16), ("AB".to_string(), true));
        b[10] = 0x41; // a character after the first 0x0000
        assert!(!utf16(&b, 0, 16).1);
        let mut c = vec![0u8; 32];
        c[0] = 0x41;
        c[2] = 0x07; // below 0x20
        assert!(!utf16(&c, 0, 16).1);
    }
}
