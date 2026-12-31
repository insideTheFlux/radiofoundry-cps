// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux
//
// The open-firmware codeplug's records (open-firmware-cps.md 7.2-7.3), decoded into plain structs. Ported from
// RadioFoundry's `site/static/js/codeplug/records.js`. References between records (a channel's contact, a zone's
// channels) are 1-based numbers.

use crate::fields::{
    coord_bytes, fit_freq, get_bcd_id, get_coord, get_freq, get_name, get_tone, put16, put_bcd_id, put_freq,
    put_name, put_tone, u16le,
};
use crate::image::{Image, EE, FL};

pub const MAX_CHANNELS: usize = 1024;
pub const MAX_ZONES: usize = 68;
pub const MAX_CONTACTS: usize = 1024;
pub const MAX_RX_LISTS: usize = 76;

pub const CH_SIZE: usize = 56;
pub const CH_PER_BANK: usize = 128;
const BANK0: usize = EE + 0x3780;
const BANK1: usize = FL + 0x7B1B0;
const BANK_STRIDE: usize = 16 + CH_PER_BANK * CH_SIZE;

pub const GENERAL: usize = EE + 0x00E0;
pub const GENERAL_SIZE: usize = 0x28;
pub const BOOT_TEXT: usize = EE + 0x7540;

/// What makes one radio itself (open-firmware-cps.md 7.2, 7.3.2): its name, its DMR ID, and its two lines of boot text.
pub const IDENTITY: [(usize, usize); 4] = [(GENERAL, 8), (GENERAL + 8, 4), (BOOT_TEXT, 16), (BOOT_TEXT + 16, 16)];
const IDENTITY_LEN: usize = 8 + 4 + 16 + 16;

/// The identity an image holds: those fields as stored, and the radio-wide P25 and NXDN unit IDs, which are records of the
/// settings area. Taken when a codeplug is opened or written, it says later which of them were edited since.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    fields: [u8; IDENTITY_LEN],
    pub p25_unit_id: u32,
    pub nxdn_unit_id: u16,
}

impl Identity {
    pub fn of(image: &crate::Image) -> Self {
        let mut fields = [0; IDENTITY_LEN];
        let mut to = 0;
        for (at, len) in IDENTITY {
            fields[to..to + len].copy_from_slice(image.view(at, len));
            to += len;
        }
        let units = crate::modes::unit_ids(image.bytes());
        Self { fields, p25_unit_id: units.p25_unit_id, nxdn_unit_id: units.nxdn_unit_id }
    }

    /// Field `i` of `IDENTITY`.
    fn field(&self, i: usize) -> &[u8] {
        let at: usize = IDENTITY[..i].iter().map(|f| f.1).sum();
        &self.fields[at..at + IDENTITY[i].1]
    }

    /// What differs from the identity `was`.
    pub fn edited(&self, was: &Self) -> Edited {
        Edited {
            fields: [0, 1, 2, 3].map(|i| self.field(i) != was.field(i)),
            p25_unit_id: self.p25_unit_id != was.p25_unit_id,
            nxdn_unit_id: self.nxdn_unit_id != was.nxdn_unit_id,
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        [&self.fields[..], &self.p25_unit_id.to_le_bytes(), &self.nxdn_unit_id.to_le_bytes()].concat()
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        let (fields, units) = b.split_first_chunk::<IDENTITY_LEN>()?;
        let (p25, nxdn) = units.split_first_chunk::<4>()?;
        Some(Self { fields: *fields, p25_unit_id: u32::from_le_bytes(*p25), nxdn_unit_id: u16::from_le_bytes(nxdn.try_into().ok()?) })
    }
}

/// The parts of an identity that were edited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edited {
    /// The fields of `IDENTITY`: the name, the DMR ID, and each line of boot text.
    pub fields: [bool; 4],
    pub p25_unit_id: bool,
    pub nxdn_unit_id: bool,
}

/// An image that keeps a radio's identity.
pub struct Kept {
    pub image: crate::Image,
    /// Its settings area has no room for the radio's unit IDs, so it has the codeplug's own.
    pub units_full: bool,
}

/// `want` with the identity of the radio that holds `have` in place of its own, so one codeplug can go into several
/// radios, as the web editor's `keepFor` does. `opened` is the identity `want` had when it was opened or last written: a
/// field edited since is the user's and stays. The bytes are copied as they are, and the unit IDs go with them.
pub fn keep_identity(want: &crate::Image, have: &crate::Image, opened: Option<&Identity>) -> Kept {
    let mut image = want.clone();
    let edited = opened.map(|was| Identity::of(want).edited(was)).unwrap_or_default();
    for ((at, len), edited) in IDENTITY.into_iter().zip(edited.fields) {
        if !edited {
            image.ensure(at + len);
            image.bytes_mut()[at..at + len].copy_from_slice(have.view(at, len));
        }
    }
    let units_full = !crate::modes::keep_unit_ids(image.bytes_mut(), have.bytes(), opened);
    Kept { image, units_full }
}
pub const VFO: [usize; 2] = [EE + 0x7590, EE + 0x75C8];
pub const LUCZ: usize = EE + 0x6000;
pub const ZONE_BITMAP: usize = EE + 0x8010;
pub const ZONE_DATA: usize = EE + 0x8030;
pub const ZONE_RECORD: usize = 0xB0;
pub const ZONE_LAYOUT: usize = EE + 0x806F;
pub const CONTACTS: usize = FL + 0x87620;
pub const CONTACT_SIZE: usize = 24;
pub const LIST_COUNTS: usize = FL + 0x8D620;
pub const LISTS: usize = FL + 0x8D6A0;
pub const LIST_SIZE: usize = 80;
/// DTMF contacts (open-firmware-cps.md 7.3.7): 63 records of 32 bytes. (A 64th would overlap channel bank 0's bitmap.)
pub const DTMF_CONTACTS: usize = EE + 0x2F88;
pub const DTMF_SIZE: usize = 0x20;
pub const MAX_DTMF: usize = 63;
/// APRS configurations (7.3.8): 8 records of 64 bytes.
pub const APRS_BASE: usize = EE + 0x1588;
pub const APRS_SIZE: usize = 0x40;
pub const MAX_APRS: usize = 8;
/// The longest an APRS configuration's name and comment can be.
pub const APRS_NAME_MAX: usize = 8;
pub const APRS_COMMENT_MAX: usize = 23;

/// Address of a channel bank's in-use bitmap (16 bytes, then 128 records).
pub fn bank_bitmap(bank: usize) -> usize {
    if bank == 0 {
        BANK0
    } else {
        BANK1 + (bank - 1) * BANK_STRIDE
    }
}

/// Address of channel `n` (1-based).
pub fn channel_addr(n: usize) -> usize {
    bank_bitmap((n - 1) / CH_PER_BANK) + 16 + ((n - 1) % CH_PER_BANK) * CH_SIZE
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Fm,
    Dmr,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub number: u16,
    pub name: String,
    pub rx_hz: u64,
    pub tx_hz: u64,
    pub mode: Mode,
    pub power: u8,
    pub tot: u16,
    pub rx_tone: String,
    pub tx_tone: String,
    pub bw: f64,
    pub rx_only: bool,
    pub all_skip: bool,
    pub zone_skip: bool,
    pub vox: bool,
    pub squelch: u8,
    pub color_code: u8,
    pub timeslot: u8,
    pub contact: u16,
    pub rx_list: u8,
    pub aprs: u8,
    pub dmr_id: u32,
    pub no_beep: bool,
    pub no_eco: bool,
    pub dmo: bool,
    pub roam: bool,
    pub lat: f64,
    pub lon: f64,
    pub use_location: bool,
    pub alias_ts1: u8,
    pub alias_ts2: u8,
    pub sfr: bool,
    pub sfr_a: u8,
    pub sfr_b: u8,
    pub tone_burst: bool,
    /// Accept a call with an invalid CRC (SFR byte B bits 5-4 = 2).
    pub accept_bad_crc: bool,
    /// What a live tag in the settings area makes of the channel (P25, NXDN, ...); `None` for a plain channel. A
    /// tagged channel's record is a safe stand-in, DMR and receive only (channel-modes.md 2.3).
    pub tagged: Option<crate::modes::Tagged>,
    /// The record as read.
    pub stored: Stored,
}

/// A channel's 56 bytes as read, none for a new channel. They go with it to another number, so the bytes no field covers
/// do too. Not part of what makes two channels the same.
#[derive(Clone, Debug, Default)]
pub struct Stored(pub Option<std::sync::Arc<[u8; CH_SIZE]>>);

impl PartialEq for Stored {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Channel {
    /// The contact the channel calls, if it has one.
    pub fn contact_ref<'a>(&self, contacts: &'a [Contact]) -> Option<&'a Contact> {
        (self.contact != 0).then(|| contacts.iter().find(|k| k.number == self.contact)).flatten()
    }

    /// A new FM channel: wide, radio-default power and squelch, the vendor defaults in the bytes no field covers. The
    /// frequencies are taken as they are, also one that no record holds: the problems list says so.
    pub fn new(number: u16, rx_hz: u64, tx_hz: u64) -> Self {
        let mut r = blank_channel();
        put_freq(&mut r, 0x10, 146_520_000);
        put_freq(&mut r, 0x14, 146_520_000);
        let mut c = decode_channel(number, &r).expect("a blank channel with frequencies decodes");
        (c.rx_hz, c.tx_hz) = (fit_freq(rx_hz).unwrap_or(rx_hz), fit_freq(tx_hz).unwrap_or(tx_hz));
        c.name = format!("Channel {number}");
        c.bw = 25.0;
        c.squelch = 0;
        c.color_code = 1;
        c.timeslot = 1;
        c
    }
}

/// A channel record (56 bytes); `None` if its frequencies are malformed or zero.
pub fn decode_channel(number: u16, r: &[u8]) -> Option<Channel> {
    let rx_hz = get_freq(r, 0x10)?;
    let tx_hz = get_freq(r, 0x14)?;
    let (l1, f4) = (r[0x26], r[0x33]);
    Some(Channel {
        number,
        name: get_name(r, 0, 16),
        rx_hz,
        tx_hz,
        mode: if r[0x18] == 1 { Mode::Dmr } else { Mode::Fm },
        power: r[0x19],
        tot: u16::from(r[0x1B]) * 15,
        rx_tone: get_tone(r, 0x20),
        tx_tone: get_tone(r, 0x22),
        bw: if f4 & 0x02 != 0 { 25.0 } else { 12.5 },
        rx_only: f4 & 0x04 != 0,
        all_skip: f4 & 0x10 != 0,
        zone_skip: f4 & 0x20 != 0,
        vox: f4 & 0x40 != 0,
        squelch: if r[0x37] <= 21 { r[0x37] } else { 10 },
        color_code: r[0x2C] & 0x0F,
        timeslot: if r[0x31] & 0x40 != 0 { 2 } else { 1 },
        contact: u16le(r, 0x2E),
        rx_list: r[0x2B],
        aprs: r[0x2D],
        dmr_id: if l1 & 0x80 != 0 {
            (u32::from(r[0x27]) << 16) | (u32::from(r[0x28]) << 8) | u32::from(r[0x29])
        } else {
            0
        },
        no_beep: l1 & 0x40 != 0,
        no_eco: l1 & 0x20 != 0,
        dmo: l1 & 0x04 != 0,
        roam: l1 & 0x01 != 0,
        lat: get_coord(r[0x1D], r[0x1C], r[0x1A]),
        lon: get_coord(r[0x24], r[0x1F], r[0x1E]),
        use_location: l1 & 0x08 != 0,
        alias_ts1: r[0x30] & 0x03,
        alias_ts2: (r[0x30] >> 2) & 0x03,
        sfr: l1 & 0x02 != 0,
        sfr_a: r[0x25],
        sfr_b: r[0x2A] & !0x70,
        tone_burst: r[0x2A] != 0xFF && r[0x2A] & 0x40 != 0,
        accept_bad_crc: r[0x2A] & 0x30 == 0x20, // 0xFF and 0xBF read as off
        tagged: None,
        stored: Stored::default(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    pub slot: usize,
    pub name: String,
    pub channels: Vec<u16>,
    /// The place of the channel last used in it (7.3.10), from 0: it goes with the zone to another place in the list.
    pub last: u8,
}

/// Channels per zone record: 80 normally, 16 in the old layout.
pub fn zone_layout(b: &[u8]) -> usize {
    if b[ZONE_LAYOUT] <= 0x04 {
        80
    } else {
        16
    }
}

pub fn decode_zone(slot: usize, r: &[u8], per: usize) -> Zone {
    let mut channels = Vec::new();
    for i in 0..per {
        let n = u16le(r, 16 + 2 * i);
        if n == 0 {
            break;
        }
        channels.push(n);
    }
    Zone {
        slot,
        name: get_name(r, 0, 16),
        channels,
        last: 0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallType {
    Group,
    Private,
    All,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub number: u16,
    pub name: String,
    pub id: u32,
    pub call_type: CallType,
    /// 0 = either, 1 or 2.
    pub timeslot: u8,
}

pub fn decode_contact(number: u16, r: &[u8]) -> Option<Contact> {
    if r[0] == 0xFF || r[0x14] > 2 {
        return None;
    }
    let call_type = [CallType::Group, CallType::Private, CallType::All][usize::from(r[0x14])];
    let id = if call_type == CallType::All {
        0xFF_FFFF
    } else {
        get_bcd_id(r, 0x10)
    };
    if id == 0 {
        return None;
    }
    let t = r[0x17];
    let timeslot = if t != 0xFF && t & 1 == 0 {
        if t & 2 != 0 {
            2
        } else {
            1
        }
    } else {
        0
    };
    Some(Contact {
        number,
        name: get_name(r, 0, 16),
        id,
        call_type,
        timeslot,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RxList {
    pub number: u8,
    pub name: String,
    pub contacts: Vec<u16>,
}

pub fn decode_list(number: u8, r: &[u8], count: u8) -> RxList {
    let mut contacts = Vec::new();
    for i in 0..usize::from(count.saturating_sub(1)).min(32) {
        let c = u16le(r, 16 + 2 * i);
        if c == 0 || c > 1024 {
            break;
        }
        contacts.push(c);
    }
    RxList {
        number,
        name: get_name(r, 0, 16),
        contacts,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct General {
    pub radio_name: String,
    pub dmr_id: u32,
    pub group_hang: u8,
    pub private_hang: u8,
    pub boot_line1: String,
    pub boot_line2: String,
    /// The settings area's keys (codeplug-settings.md): `None` is an absent key, which leaves the radio's own value.
    pub keys: crate::kv::Keys,
}

pub fn decode_general(b: &[u8]) -> General {
    let g = &b[GENERAL..GENERAL + GENERAL_SIZE];
    let hang = |v: u8| if v == 0xFF { 0 } else { v };
    General {
        radio_name: get_name(g, 0, 8),
        dmr_id: get_bcd_id(g, 8),
        group_hang: hang(g[0x18]),
        private_hang: hang(g[0x19]),
        boot_line1: get_name(b, BOOT_TEXT, 16),
        boot_line2: get_name(b, BOOT_TEXT + 16, 16),
        keys: crate::kv::decode_keys(b),
    }
}

// --- Writing ---
//
// An encoder writes only the fields it owns onto the record as stored, so vendor bytes and flags no field covers
// survive an edit.

/// A blank channel record: the vendor defaults the per-channel DMR ID bytes replaced.
pub fn blank_channel() -> [u8; CH_SIZE] {
    let mut r = [0u8; CH_SIZE];
    r[..16].fill(0xFF);
    put16(&mut r, 0x20, 0xFFFF);
    put16(&mut r, 0x22, 0xFFFF);
    r[0x28] = 0x16;
    r
}

/// Two channels hold the same settings (the number is not compared; locations to 0.00005 degree).
pub fn same_channel(a: &Channel, b: &Channel) -> bool {
    let mut x = a.clone();
    x.number = b.number;
    x.lat = b.lat;
    x.lon = b.lon;
    x == *b && (a.lat - b.lat).abs() < 0.00005 && (a.lon - b.lon).abs() < 0.00005
}

/// Writes a channel's fields onto its stored record `r` (a blank one if `r` doesn't decode).
pub fn encode_channel(c: &Channel, r: &mut [u8]) {
    if get_freq(r, 0x10).is_none() {
        r[..CH_SIZE].copy_from_slice(&blank_channel());
    }
    put_name(r, 0, 16, &c.name);
    put_freq(r, 0x10, c.rx_hz);
    put_freq(r, 0x14, c.tx_hz);
    r[0x18] = u8::from(c.mode == Mode::Dmr);
    r[0x19] = c.power;
    r[0x1B] = c.tot.div_ceil(15).min(255) as u8;
    put_tone(r, 0x20, &c.rx_tone);
    put_tone(r, 0x22, &c.tx_tone);
    r[0x33] = (r[0x33] & !0x76)
        | if c.bw == 25.0 { 0x02 } else { 0 }
        | if c.rx_only { 0x04 } else { 0 }
        | if c.all_skip { 0x10 } else { 0 }
        | if c.zone_skip { 0x20 } else { 0 }
        | if c.vox { 0x40 } else { 0 };
    r[0x37] = c.squelch.min(21);
    r[0x2C] = (r[0x2C] & 0xF0) | (c.color_code & 0x0F);
    r[0x31] = (r[0x31] & !0x40) | if c.timeslot == 2 { 0x40 } else { 0 };
    put16(r, 0x2E, c.contact);
    r[0x2B] = c.rx_list;
    r[0x2D] = c.aprs;
    r[0x26] = (r[0x26] & !0xEF)
        | if c.dmr_id != 0 { 0x80 } else { 0 }
        | if c.no_beep { 0x40 } else { 0 }
        | if c.no_eco { 0x20 } else { 0 }
        | if c.use_location { 0x08 } else { 0 }
        | if c.dmo { 0x04 } else { 0 }
        | if c.sfr { 0x02 } else { 0 }
        | if c.roam { 0x01 } else { 0 };
    if c.dmr_id != 0 {
        r[0x27] = (c.dmr_id >> 16) as u8;
        r[0x28] = (c.dmr_id >> 8) as u8;
        r[0x29] = c.dmr_id as u8;
    } else if r[0x27] != 0x00 || r[0x28] != 0x16 || r[0x29] != 0x00 {
        r[0x27] = 0x00;
        r[0x28] = 0x16;
        r[0x29] = 0x00;
    }
    r[0x30] = (r[0x30] & !0x0F) | (c.alias_ts1 & 3) | ((c.alias_ts2 & 3) << 2);
    // Location bytes only when they change, so a record whose location bytes hold something else keeps them
    let old_lat = get_coord(r[0x1D], r[0x1C], r[0x1A]);
    let old_lon = get_coord(r[0x24], r[0x1F], r[0x1E]);
    if (old_lat - c.lat).abs() > 0.00005 || (old_lon - c.lon).abs() > 0.00005 {
        let [ah, am, al] = coord_bytes(c.lat);
        let [oh, om, ol] = coord_bytes(c.lon);
        (r[0x1D], r[0x1C], r[0x1A]) = (ah, am, al);
        (r[0x24], r[0x1F], r[0x1E]) = (oh, om, ol);
    }
    r[0x25] = c.sfr_a;
    r[0x2A] = (c.sfr_b & 0x8F) | (if c.tone_burst { 0x40 } else { 0 }) | (if c.accept_bad_crc { 0x20 } else { 0 }); // bits 5-4 always written: never 0xFF
}

/// The 80-channel layout: name, channel numbers, zeros after the last.
pub fn encode_zone(z: &Zone, r: &mut [u8]) {
    r[..ZONE_RECORD].fill(0);
    put_name(r, 0, 16, &z.name);
    for (i, &n) in z.channels.iter().take(80).enumerate() {
        put16(r, 16 + 2 * i, n);
    }
}

pub fn encode_contact(c: &Contact, r: &mut [u8]) {
    let was = decode_contact(c.number, r);
    put_name(r, 0, 16, &c.name);
    put_bcd_id(
        r,
        0x10,
        if c.call_type == CallType::All {
            0xFF_FFFF
        } else {
            c.id
        },
    );
    r[0x14] = match c.call_type {
        CallType::Group => 0,
        CallType::Private => 1,
        CallType::All => 2,
    };
    if was.is_none() {
        r[0x15] = 0;
        r[0x16] = 0;
    }
    if was.as_ref().is_none_or(|w| w.timeslot != c.timeslot) {
        r[0x17] = if c.timeslot != 0 {
            (c.timeslot - 1) << 1
        } else {
            0x01
        };
    }
}

pub fn encode_list(l: &RxList, r: &mut [u8]) {
    r[..LIST_SIZE].fill(0);
    put_name(r, 0, 16, &l.name);
    for (i, &n) in l.contacts.iter().take(32).enumerate() {
        put16(r, 16 + 2 * i, n);
    }
}

/// The general settings, each written only when it differs from what the image holds.
pub fn encode_general(s: &General, b: &mut [u8]) {
    let was = decode_general(b);
    if was.radio_name != s.radio_name {
        put_name(b, GENERAL, 8, &s.radio_name);
    }
    if was.dmr_id != s.dmr_id {
        if s.dmr_id != 0 {
            put_bcd_id(b, GENERAL + 8, s.dmr_id);
        } else {
            b[GENERAL + 8..GENERAL + 12].fill(0xFF);
        }
    }
    if was.group_hang != s.group_hang {
        b[GENERAL + 0x18] = s.group_hang;
    }
    if was.private_hang != s.private_hang {
        b[GENERAL + 0x19] = s.private_hang;
    }
    if was.boot_line1 != s.boot_line1 {
        put_name(b, BOOT_TEXT, 16, &s.boot_line1);
    }
    if was.boot_line2 != s.boot_line2 {
        put_name(b, BOOT_TEXT + 16, 16, &s.boot_line2);
    }
    // The settings area is touched only when a key changed, and never over an area of a newer version. (`put_keys`
    // says so with false; the editor warns about such an area where it knows the image.)
    crate::kv::put_keys(b, &s.keys);
}

// --- DTMF contacts (7.3.7) ---

const DTMF_DIGITS: &str = "0123456789ABCD*#";

/// A DTMF contact: a name and a code of up to 16 digits (`0`-`9`, `A`-`D`, `*`, `#`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DtmfContact {
    pub number: u8,
    pub name: String,
    pub code: String,
}

/// Whether `code` is a DTMF code: 1 to 16 of `0`-`9`, `A`-`D`, `*`, `#` (either case).
pub fn valid_dtmf(code: &str) -> bool {
    let n = code.chars().count();
    (1..=16).contains(&n) && code.chars().all(|c| DTMF_DIGITS.contains(c.to_ascii_uppercase()))
}

/// A record's contact; `None` when it is empty (a first byte of 0xFF or 0x00).
pub fn decode_dtmf(number: u8, r: &[u8]) -> Option<DtmfContact> {
    if r[0] == 0xFF || r[0] == 0x00 {
        return None;
    }
    let code: String = r[16..32]
        .iter()
        .take_while(|&&b| b < 16)
        .map(|&b| DTMF_DIGITS.as_bytes()[usize::from(b)] as char)
        .collect();
    Some(DtmfContact { number, name: get_name(r, 0, 16), code })
}

pub fn encode_dtmf(d: &DtmfContact, r: &mut [u8]) {
    put_name(r, 0, 16, &d.name);
    r[16..32].fill(0xFF);
    let mut n = 0;
    for ch in d.code.to_uppercase().chars() {
        if let Some(v) = DTMF_DIGITS.find(ch) {
            if n < 16 {
                r[16 + n] = v as u8;
                n += 1;
            }
        }
    }
}

// --- APRS configurations (7.3.8) ---

const APRS_MAGIC: u16 = 0x4153;

/// An APRS configuration: the sender, a fixed position, the digipeater path, the symbol, a comment, the frequency it
/// transmits on and the beacon's flags.
#[derive(Clone, Debug, PartialEq)]
pub struct Aprs {
    pub number: u8,
    pub name: String,
    pub ssid: u8,
    pub lat: f64,
    pub lon: f64,
    pub path1: String,
    pub path2: String,
    pub sym_table: char,
    pub sym_code: char,
    pub comment: String,
    /// 0 = none.
    pub tx_hz: u64,
    pub baud300: bool,
    pub use_fixed: bool,
    pub qsy: bool,
    pub silent: bool,
    /// Position ambiguity, 0-4.
    pub ambiguity: u8,
}

impl Aprs {
    /// A new configuration, as the web editor starts one: symbol `/>` (a car), 1200 baud.
    pub fn new(number: u8, name: &str) -> Self {
        Self {
            number,
            name: name.to_string(),
            ssid: 0,
            lat: 0.0,
            lon: 0.0,
            path1: String::new(),
            path2: String::new(),
            sym_table: '/',
            sym_code: '>',
            comment: String::new(),
            tx_hz: 0,
            baud300: false,
            use_fixed: false,
            qsy: false,
            silent: false,
            ambiguity: 0,
        }
    }
}

/// Symbol table bytes 0 and 1 of a record in the OpenGD77 CPS's form.
const APRS_TABLES: [char; 2] = ['/', '\\'];

/// The symbol table byte tells a record's form (open-firmware-cps.md 7.3.8). 0 or 1: the OpenGD77 CPS's, with the symbol a
/// number, the position low byte first and the frequency binary. A character: RadioFoundry's earlier one, with the symbol a
/// character, the position high byte first and the frequency BCD.
fn cps_form(r: &[u8]) -> bool {
    usize::from(r[0x1D]) < APRS_TABLES.len()
}

fn swap_position(r: &mut [u8]) {
    r[0x09..0x0C].reverse();
    r[0x0C..0x0F].reverse();
}

fn get_path(r: &[u8], off: usize) -> String {
    let call = get_name(r, off, 6);
    let call = call.trim_end_matches(' ');
    if call.is_empty() {
        return String::new();
    }
    let ssid = r[off + 6];
    if (1..=15).contains(&ssid) {
        format!("{call}-{ssid}")
    } else {
        call.to_string()
    }
}

fn put_path(r: &mut [u8], off: usize, text: &str) {
    let up = text.to_uppercase();
    let mut parts = up.split('-');
    let call = parts.next().unwrap_or("");
    let ssid = parts.next().map_or(0, |s| s.trim().parse::<u32>().unwrap_or(0));
    r[off..off + 6].fill(0);
    for (i, ch) in call.chars().take(6).enumerate() {
        r[off + i] = (u32::from(ch) & 0x7F) as u8;
    }
    r[off + 6] = if (1..=15).contains(&ssid) { ssid as u8 } else { 0 };
}

/// A record's configuration; `None` when it is empty or not an APRS record (the magic is the current or the older one).
pub fn decode_aprs(number: u8, r: &[u8]) -> Option<Aprs> {
    let magic = u16le(r, 0x3E);
    if r[0] == 0xFF || r[0] == 0x00 || (magic != APRS_MAGIC && magic != APRS_MAGIC - 1) {
        return None;
    }
    let flags = r[0x3D];
    // The older layout (0x4152) has the ambiguity field one bit lower.
    let amb = if magic == APRS_MAGIC { flags >> 5 } else { (flags >> 4) & 7 };
    let cps = cps_form(r);
    let coord = |at: usize| if cps { get_coord(r[at + 2], r[at + 1], r[at]) } else { get_coord(r[at], r[at + 1], r[at + 2]) };
    let freq = u32::from_le_bytes([r[0x37], r[0x38], r[0x39], r[0x3A]]);
    Some(Aprs {
        number,
        name: get_name(r, 0, 8),
        ssid: if r[0x08] <= 15 { r[0x08] } else { 0 },
        lat: coord(0x09),
        lon: coord(0x0C),
        path1: get_path(r, 0x0F),
        path2: get_path(r, 0x16),
        sym_table: if cps { APRS_TABLES[usize::from(r[0x1D])] } else { char::from(r[0x1D]) },
        sym_code: char::from(if cps { r[0x1E].wrapping_add(0x21) } else { r[0x1E] }),
        comment: get_name(r, 0x1F, 23),
        // above the CPS's maximum it is BCD, which earlier versions put in its record
        tx_hz: if cps && freq <= 99_999_999 { u64::from(freq) * 10 } else { get_freq(r, 0x37).unwrap_or(0) },
        baud300: flags & 0x01 != 0,
        use_fixed: flags & 0x02 != 0,
        qsy: flags & 0x04 != 0,
        silent: flags & 0x08 != 0,
        ambiguity: amb.min(4),
    })
}

/// Writes a configuration over the record: only the fields that changed are rewritten (the position, the paths and
/// the comment), the bytes no field covers stay, and an older record is upgraded to the current layout, as the
/// firmware does. The record is written in the OpenGD77 CPS's form, but for an overlay symbol, which that form can't hold.
pub fn encode_aprs(a: &Aprs, r: &mut [u8]) {
    put_aprs(a, r, false);
}

/// `earlier`: in RadioFoundry's earlier form, which holds every value the CPS's does.
fn put_aprs(a: &Aprs, r: &mut [u8], earlier: bool) {
    let was = decode_aprs(a.number, r);
    if was.is_none() {
        r.fill(0);
    }
    put_name(r, 0, 8, &a.name);
    r[0x08] = a.ssid & 0x0F;
    if cps_form(r) {
        swap_position(r); // high byte first here, put in the record's form below
    }
    if was.as_ref().is_none_or(|w| w.lat != a.lat || w.lon != a.lon) {
        r[0x09..0x0C].copy_from_slice(&coord_bytes(a.lat));
        r[0x0C..0x0F].copy_from_slice(&coord_bytes(a.lon));
    }
    if was.as_ref().is_none_or(|w| w.path1 != a.path1) {
        put_path(r, 0x0F, &a.path1);
    }
    if was.as_ref().is_none_or(|w| w.path2 != a.path2) {
        put_path(r, 0x16, &a.path2);
    }
    // Earlier versions padded the callsigns with spaces, which the OpenGD77 CPS shows.
    for at in [0x0F, 0x16] {
        for b in r[at..at + 6].iter_mut().rev().take_while(|b| **b == 0x20) {
            *b = 0;
        }
    }
    let table = if earlier { None } else { APRS_TABLES.iter().position(|t| *t == a.sym_table) };
    r[0x1D] = table.map_or((u32::from(a.sym_table) & 0xFF) as u8, |t| t as u8);
    let cps = cps_form(r);
    r[0x1E] = ((u32::from(a.sym_code) & 0xFF) as u8).wrapping_sub(if cps { 0x21 } else { 0 });
    if cps {
        swap_position(r);
    }
    if was.as_ref().is_none_or(|w| w.comment != a.comment) {
        put_name(r, 0x1F, 24, &a.comment);
    }
    if cps {
        r[0x37..0x3B].copy_from_slice(&(((a.tx_hz + 5) / 10) as u32).to_le_bytes());
    } else if a.tx_hz != 0 {
        put_freq(r, 0x37, a.tx_hz);
    } else {
        r[0x37..0x3B].fill(0);
    }
    r[0x3D] = u8::from(a.baud300)
        | (u8::from(a.use_fixed) << 1)
        | (u8::from(a.qsy) << 2)
        | (u8::from(a.silent) << 3)
        | ((a.ambiguity & 7) << 5);
    put16(r, 0x3E, APRS_MAGIC);
}

/// `want` for a radio whose firmware reads only the earlier form (its features lack APRS_CPS): the records in the OpenGD77
/// CPS's form are put in the earlier one. One the radio (`have`) holds in the CPS's form with the same frequency bytes
/// stays: that firmware reads its other fields, and in the earlier form the frequency would suddenly count.
pub fn aprs_for_older(want: &Image, have: &Image) -> Image {
    let mut out = want.clone();
    for n in 0..MAX_APRS {
        let at = APRS_BASE + n * APRS_SIZE;
        let (r, h) = (&want.bytes()[at..at + APRS_SIZE], &have.bytes()[at..at + APRS_SIZE]);
        let Some(a) = decode_aprs(n as u8 + 1, r).filter(|_| cps_form(r)) else { continue };
        if cps_form(h) && decode_aprs(1, h).is_some() && r[0x37..0x3B] == h[0x37..0x3B] {
            continue;
        }
        put_aprs(&a, &mut out.bytes_mut()[at..at + APRS_SIZE], true);
    }
    out
}

/// Two configurations hold the same settings (locations to 0.00005 degree, as the web editor compares them).
pub fn same_aprs(a: &Aprs, b: &Aprs) -> bool {
    let mut x = a.clone();
    x.lat = b.lat;
    x.lon = b.lon;
    x == *b && (a.lat - b.lat).abs() < 0.00005 && (a.lon - b.lon).abs() < 0.00005
}

#[cfg(test)]
mod aprs_dtmf_tests {
    use super::*;

    #[test]
    fn a_dtmf_code_is_one_digit_per_byte_ended_by_ff() {
        let d = DtmfContact { number: 1, name: "Gate".into(), code: "09AD*#".into() };
        let mut r = [0u8; DTMF_SIZE];
        encode_dtmf(&d, &mut r);
        assert_eq!(&r[16..24], &[0, 9, 10, 13, 14, 15, 0xFF, 0xFF]);
        assert_eq!(decode_dtmf(1, &r), Some(d));
        // Lower case is stored as upper case; characters that are not digits are dropped; 16 digits at most.
        let d = DtmfContact { number: 1, name: "x".into(), code: "ab-1Z2".into() };
        encode_dtmf(&d, &mut r);
        assert_eq!(decode_dtmf(1, &r).unwrap().code, "AB12");
        let long = DtmfContact { number: 1, name: "x".into(), code: "1".repeat(20) };
        encode_dtmf(&long, &mut r);
        assert_eq!(decode_dtmf(1, &r).unwrap().code.len(), 16);
    }

    #[test]
    fn an_empty_dtmf_record_is_none_and_the_code_check_is_one_to_sixteen() {
        assert_eq!(decode_dtmf(1, &[0xFF; DTMF_SIZE]), None);
        assert_eq!(decode_dtmf(1, &[0x00; DTMF_SIZE]), None);
        for ok in ["1", "a", "0123456789ABCD*#", "*#"] {
            assert!(valid_dtmf(ok), "{ok}");
        }
        for bad in ["", "E", "12 34", "12345678901234567", "1-2"] {
            assert!(!valid_dtmf(bad), "{bad}");
        }
    }

    fn sample() -> Aprs {
        let mut a = Aprs::new(3, "Mobile");
        a.ssid = 9;
        a.lat = 37.7749;
        a.lon = -122.4194;
        a.path1 = "WIDE1-1".into();
        a.path2 = "WIDE2".into();
        a.comment = "A comment".into();
        a.tx_hz = 144_390_000;
        a.qsy = true;
        a.ambiguity = 4;
        a
    }

    #[test]
    fn an_aprs_configuration_round_trips() {
        let a = sample();
        let mut r = [0xFFu8; APRS_SIZE];
        encode_aprs(&a, &mut r);
        let back = decode_aprs(3, &r).unwrap();
        assert_eq!(back.name, "Mobile");
        assert_eq!((back.path1.as_str(), back.path2.as_str()), ("WIDE1-1", "WIDE2"));
        assert_eq!((back.sym_table, back.sym_code), ('/', '>'));
        assert!(same_aprs(&back, &a), "{back:?}");
        // The record always carries the current magic.
        assert_eq!(u16::from_le_bytes([r[0x3E], r[0x3F]]), 0x4153);
    }

    #[test]
    fn a_path_keeps_its_callsign_and_only_an_ssid_from_1_to_15() {
        let mut r = [0u8; APRS_SIZE];
        put_path(&mut r, 0x0F, "wide2-2");
        assert_eq!(get_path(&r, 0x0F), "WIDE2-2");
        put_path(&mut r, 0x0F, "relay-0");
        assert_eq!(get_path(&r, 0x0F), "RELAY");
        put_path(&mut r, 0x0F, "relay-16");
        assert_eq!(get_path(&r, 0x0F), "RELAY");
        put_path(&mut r, 0x0F, "");
        assert_eq!(get_path(&r, 0x0F), "");
        // A callsign longer than 6 is cut.
        put_path(&mut r, 0x0F, "TOOLONGCALL-3");
        assert_eq!(get_path(&r, 0x0F), "TOOLON-3");
    }

    #[test]
    fn the_ambiguity_field_is_read_where_the_layout_puts_it_and_clamped_to_4() {
        let mut r = [0u8; APRS_SIZE];
        encode_aprs(&sample(), &mut r);
        r[0x3D] = 7 << 5; // the current layout
        assert_eq!(decode_aprs(3, &r).unwrap().ambiguity, 4);
        r[0x3E..0x40].copy_from_slice(&0x4152u16.to_le_bytes());
        r[0x3D] = 3 << 4; // the older layout, one bit lower
        assert_eq!(decode_aprs(3, &r).unwrap().ambiguity, 3);
        // Not an APRS record: another magic, or an empty first byte.
        r[0x3E] = 0;
        assert_eq!(decode_aprs(3, &r), None);
    }

    /// A record as bytes (open-firmware-cps.md 7.3.8, the cases of RadioFoundry's site/tests/codeplug.test.mjs).
    #[derive(Clone, Copy)]
    struct Form {
        pos: [u8; 6],
        sym: [u8; 2],
        freq: [u8; 4],
        pad: u8,
    }
    const CPS: Form = Form { pos: [0xD3, 0x82, 0x19, 0xB9, 0x08, 0xCD], sym: [1, 29], freq: [0x58, 0x52, 0xDC, 0], pad: 0 };
    const OLD: Form = Form { pos: [0x19, 0x82, 0xD3, 0xCD, 0x08, 0xB9], sym: [0x5C, 0x3E], freq: [0, 0x90, 0x43, 0x14], pad: 0x20 };

    fn bytes(f: Form) -> Vec<u8> {
        let mut r = b"Car\xFF\xFF\xFF\xFF\xFF\x09".to_vec();
        r.extend(f.pos);
        for (call, ssid) in [(b"WIDE1", 1), (b"WIDE2", 2)] {
            r.extend(call);
            r.extend([f.pad, ssid]);
        }
        r.extend(f.sym);
        r.extend(b"Mobile");
        r.extend([0xFF; 18]);
        r.extend(f.freq);
        r.extend([0x11, 0x22, 0x62, 0x53, 0x41]);
        assert_eq!(r.len(), APRS_SIZE);
        r
    }

    fn edit(f: Form, change: impl Fn(&mut Aprs)) -> Vec<u8> {
        let mut r = bytes(f);
        let mut a = decode_aprs(1, &r).unwrap();
        change(&mut a);
        encode_aprs(&a, &mut r);
        r
    }

    #[test]
    fn a_record_reads_the_same_in_both_forms() {
        for f in [CPS, OLD] {
            let a = decode_aprs(1, &bytes(f)).unwrap();
            assert_eq!((a.lat, a.lon, a.sym_table, a.sym_code), (51.0723, -154.2233, '\\', '>'));
            assert_eq!((a.tx_hz, a.use_fixed, a.ambiguity), (144_390_000, true, 3));
            assert_eq!((a.path1.as_str(), a.path2.as_str(), a.comment.as_str()), ("WIDE1-1", "WIDE2-2", "Mobile"));
        }
        let hz = |freq, f: Form| decode_aprs(1, &bytes(Form { freq, ..f })).unwrap().tx_hz;
        assert_eq!(hz([0x31, 0x23, 0x90, 0x02], CPS), 430_006_250);
        assert_eq!(hz([0xFF, 0xE0, 0xF5, 0x05], CPS), 999_999_990);
        // Above it: BCD that an earlier version put into the CPS's record.
        assert_eq!(hz([0x00, 0xE1, 0xF5, 0x05], CPS), 0);
        assert_eq!(hz([0x00, 0x00, 0x00, 0x06], CPS), 60_000_000);
        assert_eq!(hz([0xFF; 4], CPS), 0);
        assert_eq!(hz([0x00, 0x00, 0x96, 0x02], OLD), 29_600_000);
    }

    #[test]
    fn an_edited_record_is_written_in_the_cps_form() {
        for f in [CPS, OLD] {
            let mut want = bytes(CPS);
            want[0x08] = 5;
            assert_eq!(edit(f, |a| a.ssid = 5), want, "nothing else changes: the frequency and the position stay");
            assert_eq!(edit(f, |a| a.tx_hz = 432_500_000), bytes(Form { freq: [0x50, 0xF1, 0x93, 0x02], ..CPS }));
            assert_eq!(edit(f, |a| a.tx_hz = 0), bytes(Form { freq: [0; 4], ..CPS }));
            assert_eq!(
                edit(f, |a| (a.lat, a.lon) = (-1.5, 2.0001)),
                bytes(Form { pos: [0x88, 0x93, 0x80, 0x01, 0x00, 0x01], ..CPS })
            );
            assert_eq!(edit(f, |a| (a.sym_table, a.sym_code) = ('/', '[')), bytes(Form { sym: [0, 58], ..CPS }));
        }
        // A position no decimal value gives back keeps its bits, in the other order.
        let r = edit(Form { pos: [0x19, 0xFF, 0xFE, 0x80, 0, 0], ..OLD }, |a| a.comment = "Mobil".into());
        assert_eq!(r[0x09..0x0F], [0xFE, 0xFF, 0x19, 0, 0, 0x80]);
        // A path taken out is 0x00, not spaces.
        let mut want = bytes(CPS);
        want[0x16..0x1D].fill(0);
        assert_eq!(edit(OLD, |a| a.path2.clear()), want);
        // A new record.
        let mut r = vec![0xFF; APRS_SIZE];
        encode_aprs(&decode_aprs(1, &bytes(OLD)).unwrap(), &mut r);
        let mut want = bytes(CPS);
        want[0x3B..0x3D].fill(0);
        assert_eq!(r, want);
    }

    #[test]
    fn an_overlay_symbol_keeps_the_earlier_form() {
        let overlay = Form { sym: [0x33, 0x23], ..OLD };
        let want = bytes(Form { freq: [0, 0, 0x25, 0x43], pad: 0, ..overlay });
        assert_eq!(edit(overlay, |a| a.tx_hz = 432_500_000), want);
        assert_eq!(edit(CPS, |a| (a.sym_table, a.sym_code) = ('3', '#')), bytes(Form { pad: 0, ..overlay }));
        let mut r = want;
        let mut a = decode_aprs(1, &r).unwrap();
        (a.sym_table, a.sym_code) = ('\\', '>');
        encode_aprs(&a, &mut r);
        assert_eq!(r, bytes(Form { freq: [0x50, 0xF1, 0x93, 0x02], ..CPS }), "taken off again");
    }

    #[test]
    fn older_firmware_gets_the_earlier_form() {
        let image = |f: Option<Form>| {
            let mut i = Image::blank();
            if let Some(f) = f {
                i.bytes_mut()[APRS_BASE..APRS_BASE + APRS_SIZE].copy_from_slice(&bytes(f));
            }
            i
        };
        let sent = |want, have| aprs_for_older(&image(Some(want)), &image(have)).bytes()[APRS_BASE..APRS_BASE + APRS_SIZE].to_vec();
        let old = bytes(Form { pad: 0, ..OLD });
        assert_eq!(sent(CPS, None), old);
        assert_eq!(sent(CPS, Some(OLD)), old);
        assert_eq!(sent(OLD, None), bytes(OLD), "one in the earlier form goes as it is");
        // The radio holds it in the CPS's form with the same frequency: it stays so.
        assert_eq!(sent(CPS, Some(CPS)), bytes(CPS));
        assert_eq!(sent(CPS, Some(Form { freq: [0; 4], ..CPS })), old);
    }

    #[test]
    fn an_older_record_is_upgraded_only_when_it_is_rewritten() {
        let a = sample();
        let mut r = [0u8; APRS_SIZE];
        encode_aprs(&a, &mut r);
        r[0x3E..0x40].copy_from_slice(&0x4152u16.to_le_bytes());
        r[0x3D] = (3 << 4) | 0x04;
        let was = decode_aprs(3, &r).unwrap();
        // Nothing changed: the model leaves the record alone (same_aprs), so it stays in the older layout.
        assert!(same_aprs(&was, &decode_aprs(3, &r).unwrap()));
        let mut changed = was.clone();
        changed.comment = "New".into();
        encode_aprs(&changed, &mut r);
        assert_eq!(u16::from_le_bytes([r[0x3E], r[0x3F]]), 0x4153);
        assert_eq!(decode_aprs(3, &r).unwrap().ambiguity, 3, "the ambiguity is kept");
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;
    use crate::{kv, Codeplug, Image};

    fn image(name: &str, dmr_id: u32, p25: u32) -> Image {
        let mut cp = Codeplug::decode(&Image::blank());
        (cp.general.radio_name, cp.general.dmr_id) = (name.into(), dmr_id);
        cp.general.boot_line1 = format!("Boot {name}");
        (cp.mode_settings.p25_unit_id, cp.mode_settings.nxdn_unit_id) = (p25, 77);
        cp.encode(&Image::blank())
    }

    fn who(i: &Image) -> (String, u32, u32, String) {
        let cp = Codeplug::decode(i);
        (cp.general.radio_name, cp.general.dmr_id, cp.mode_settings.p25_unit_id, cp.general.boot_line1)
    }

    fn is(name: &str, dmr_id: u32, p25: u32, boot: &str) -> (String, u32, u32, String) {
        (name.into(), dmr_id, p25, boot.into())
    }

    // The web editor's own cases (site/tests/codeplug.test.mjs, "keeping a radio's identity").
    #[test]
    fn a_kept_identity_is_the_radios_but_for_what_was_edited() {
        let (file, radio) = (image("BASE", 9_990_001, 1111), image("Q1AAA", 9_991_234, 3333));
        let opened = Identity::of(&file);
        let keep = |want: &Image, opened: Option<Identity>| keep_identity(want, &radio, opened.as_ref()).image;
        assert_eq!(who(&keep(&file, Some(opened))), is("Q1AAA", 9_991_234, 3333, "Boot Q1AAA"));
        let mut cp = Codeplug::decode(&file);
        cp.general.radio_name = "Q1BBB".into();
        cp.mode_settings.p25_unit_id = 1234;
        let edited = cp.encode(&file);
        assert_eq!(who(&keep(&edited, Some(opened))), is("Q1BBB", 9_991_234, 1234, "Boot Q1AAA"));
        assert_eq!(Codeplug::decode(&keep(&edited, Some(opened))).mode_settings.nxdn_unit_id, 77, "the radio's own");
        let e = Identity::of(&edited).edited(&opened);
        assert_eq!((e.fields, e.p25_unit_id, e.nxdn_unit_id), ([true, false, false, false], true, false));
        // counted from the edited one, as after a write, nothing is edited
        assert_eq!(who(&keep(&edited, Some(Identity::of(&edited)))), is("Q1AAA", 9_991_234, 3333, "Boot Q1AAA"));
        // with nothing to count from, everything is the radio's
        assert_eq!(who(&keep(&edited, None)), is("Q1AAA", 9_991_234, 3333, "Boot Q1AAA"));
    }

    #[test]
    fn a_codeplug_with_no_room_for_the_radios_unit_ids_keeps_its_name_and_dmr_id() {
        let radio = image("Q1AAA", 9_991_234, 3333);
        let mut cp = Codeplug::decode(&Image::blank());
        (cp.general.radio_name, cp.general.dmr_id) = ("BASE".into(), 9_990_001);
        cp.general.keys.ars_server = Some(200);
        let mut file = cp.encode(&Image::blank());
        // the largest filler the area takes: no room left for a unit ID
        let entries = kv::decode_area(file.bytes()).entries;
        let with = |n: usize| [entries.clone(), vec![kv::Entry { key: 0x7003, value: vec![0; n] }]].concat();
        let n = (0..13).rev().fold(0, |n, k| if kv::put_entries(file.clone().bytes_mut(), &entries, &with(n + (1 << k))) { n + (1 << k) } else { n });
        assert!(kv::put_entries(file.bytes_mut(), &entries, &with(n)));
        let kept = keep_identity(&file, &radio, None);
        assert!(kept.units_full);
        assert_eq!(who(&kept.image), is("Q1AAA", 9_991_234, 0, "Boot Q1AAA"));
        assert!(!keep_identity(&radio, &radio, None).units_full);
    }

    #[test]
    fn an_identity_goes_through_its_bytes() {
        let i = Identity::of(&image("Q1AAA", 9_991_234, 3333));
        let b = i.to_bytes();
        assert_eq!(Identity::from_bytes(&b), Some(i));
        for bad in [&b[1..], &[][..], &[&b[..], &[0]].concat()[..]] {
            assert_eq!(Identity::from_bytes(bad), None);
        }
    }
}
