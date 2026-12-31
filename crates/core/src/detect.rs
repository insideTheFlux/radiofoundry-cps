// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! What a file holds, found out before it is opened as a codeplug: RadioFoundry's layout, a stock TYT-family or DM-32UV
//! codeplug (converted), nothing, or something else (refused). It is decided from the records each layout marks as in use
//! (RadioFoundry `docs/spec/codeplug-stock-tyt.md` 2), so stock bytes that RadioFoundry hasn't overwritten yet don't
//! hide a RadioFoundry codeplug. In a dump of a radio's memory the codeplug is looked for where RadioFoundry's radios keep
//! it, and in a radio's backup where that radio does. Ported from RadioFoundry's `site/static/js/codeplug/detect.js` and
//! `open.js`.

use crate::fields::get_bcd_id;
use crate::image::CODEPLUG_SPAN;
use crate::kv::{self, AreaState};
use crate::records::*;
use crate::stock_dm32::{self, Report, LIST_MEMBERS};
use crate::stock_tyt::{self, Family};
use crate::{iddb, Codeplug, Image};
use std::collections::BTreeMap;

/// The smallest file that can hold a RadioFoundry codeplug: `codeplug.bin` for a radio in USB network mode. Only a stock
/// codeplug of the MD-380 family is smaller.
const MIN_FILE: usize = iddb::TFTP_SIZE;
/// An encrypted firmware file starts with this.
const FIRMWARE_FILE: &[u8] = b"OutSecurityBin";

/// The radio's own settings and their journal in a dump of its memory (RadioFoundry `docs/spec/settings-store.md` 1), where a
/// radio has them whose codeplug starts at address 0. They are no part of a codeplug, and they can hold privacy keys and a
/// copy of the settings area with its keys.
const RADIO_OWN: std::ops::Range<usize> = 0x11000..0x1B000;

/// RadioFoundry's radios, by the board name in a backup: where each keeps the codeplug in its memory chip, and where the room
/// for it ends (RadioFoundry `tools/boards.py`, `Board.codeplug`; `tools/webcompare/run-all.sh` compares them).
pub const RADIOS: [(&str, usize, usize); 11] = [
    ("d578uv", 0, 0x192_0000),
    ("db25d", 0, 0x112_0000),
    ("dm1701", 0, 0xE0_0000),
    ("dm1801pro", 0x70_0000, 0xF0_0000),
    ("dm32", 0x70_0000, 0xF0_0000),
    ("dm36", 0x70_0000, 0xE0_0000),
    ("gd88", 0, 0x212_0000),
    ("md380", 0, 0xE0_0000),
    ("md9600", 0, 0xE0_0000),
    ("mduv380", 0, 0xE0_0000),
    ("rt10", 0x11_0000, 0x1C_0000),
];

/// Where a file can hold a codeplug, from and to: where its radio keeps it when a backup names one of `RADIOS`, else where any of
/// them does. A saved codeplug starts at 0, whatever its radio.
fn places(board: &str) -> Vec<(usize, usize)> {
    if let Some(&(_, base, end)) = RADIOS.iter().find(|r| r.0 == board) {
        return vec![(base, end)];
    }
    let mut ends = BTreeMap::from([(0, usize::MAX)]);
    for (_, base, end) in RADIOS {
        let e = ends.entry(base).or_insert(end);
        *e = end.max(*e);
    }
    ends.into_iter().collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// RadioFoundry's (open-firmware-cps.md 7).
    OpenFw,
    /// No record of any layout.
    Blank,
    Tyt(Family),
    /// TYT's own CPS file (`.rdt`) for the MD-UV380 family, known by its size. It can't be read.
    TytRdt,
    Dm32,
    Unknown,
}

/// The layout, and the records in use that make sense (`good`) or don't (`bad`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub layout: Layout,
    pub good: usize,
    pub bad: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name {
    Empty,
    Good,
    Bad,
}

/// A name field by the firmware's rule (`name_field_ok` in `core/codeplug/codeplug.c`): single bytes the font can show
/// and three-byte UTF-8 (Chinese) up to the first 0x00 or 0xFF, and only those two after it.
pub fn name(f: &[u8]) -> Name {
    let n = f.iter().position(|&c| c == 0x00 || c == 0xFF).unwrap_or(f.len());
    if f[n..].iter().any(|&c| c != 0x00 && c != 0xFF) {
        return Name::Bad;
    }
    let mut i = 0;
    while i < n {
        // an overlong sequence (0xE0, then a byte below 0xA0) is no character: then each byte counts on its own
        let wide = f[i] & 0xF0 == 0xE0
            && i + 2 < n
            && f[i + 1] & 0xC0 == 0x80
            && f[i + 2] & 0xC0 == 0x80
            && (f[i] > 0xE0 || f[i + 1] >= 0xA0);
        if !wide && !matches!(f[i], 0x20..=0x7E | 0x80..=0x85 | 0xA0..=0xFE) {
            return Name::Bad;
        }
        i += if wide { 3 } else { 1 };
    }
    if n == 0 {
        Name::Empty
    } else {
        Name::Good
    }
}

/// The records in use of RadioFoundry's layout.
#[derive(Clone, Copy, Default)]
struct Evidence {
    good: usize,
    bad: usize,
    /// Channels, then other records, with nothing wrong but an empty name. The web editor counts them as bad.
    unnamed_channels: usize,
    unnamed: usize,
    /// Whatever letters the names are in: channels on frequencies a radio may have, then the records with a name that is no text
    /// or with numbers that can't be. Contacts are no sign of a codeplug: programs hold tables that read as some.
    any_text: (usize, usize),
}

/// Whether a name field holds text, in any letters: no control character up to its end. What a program left behind the end isn't
/// shown and doesn't count.
fn is_text(f: &[u8]) -> bool {
    f.iter().take_while(|&&c| c != 0x00 && c != 0xFF).all(|&c| c >= 0x20 && c != 0x7F)
}

impl Evidence {
    fn record(&mut self, readable: bool, field: &[u8]) {
        match name(field) {
            Name::Good if readable => self.good += 1,
            Name::Empty if readable => self.unnamed += 1,
            _ => self.bad += 1,
        }
        self.any_text.1 += usize::from(!readable || !is_text(field));
    }
}

fn evidence(b: &[u8]) -> Evidence {
    let mut e = Evidence::default();
    // an in-use bit over a record of 0xFF is flash that was never written, not a bad record
    let erased = |r: &[u8]| r.iter().all(|&v| v == 0xFF);

    if let Some(g) = b.get(GENERAL..GENERAL + 12) {
        e.any_text.1 += usize::from(!is_text(&g[..8]));
        match name(&g[..8]) {
            Name::Bad => e.bad += 1,
            Name::Good if get_bcd_id(g, 8) != 0 => e.good += 1,
            _ => {}
        }
    }
    for n in 0..MAX_CHANNELS {
        let (a, k) = (channel_addr(n + 1), n % CH_PER_BANK);
        let Some(r) = b.get(a..a + CH_SIZE) else { continue };
        if b[bank_bitmap(n / CH_PER_BANK) + k / 8] & (1 << (k % 8)) == 0 || erased(r) {
            continue;
        }
        let c = decode_channel(n as u16 + 1, r);
        let readable = c.is_some();
        if readable && name(&r[..16]) == Name::Empty {
            e.unnamed_channels += 1;
        } else {
            e.record(readable, &r[..16]);
        }
        e.any_text.0 += usize::from(is_text(&r[..16]) && c.is_some_and(|c| c.rx_hz.min(c.tx_hz) >= 10_000_000));
    }
    if b.len() >= ZONE_DATA + MAX_ZONES * ZONE_RECORD {
        let size = 16 + 2 * zone_layout(b);
        for slot in 0..MAX_ZONES {
            let r = &b[ZONE_DATA + slot * size..][..size];
            if b[ZONE_BITMAP + slot / 8] & (1 << (slot % 8)) != 0 && !erased(r) {
                e.record(true, &r[..16]);
            }
        }
    }
    for n in 0..MAX_CONTACTS {
        let a = CONTACTS + n * CONTACT_SIZE;
        let Some(r) = b.get(a..a + CONTACT_SIZE) else { break };
        if decode_contact(n as u16 + 1, r).is_some() {
            e.record(true, &r[..16]);
        }
    }
    for n in 0..MAX_RX_LISTS {
        let a = LISTS + n * LIST_SIZE;
        let Some(r) = b.get(a..a + LIST_SIZE) else { break };
        match b[LIST_COUNTS + n] {
            0 | 0xFF => {}
            // one more than its contacts
            count => e.record(usize::from(count) <= LIST_MEMBERS + 1, &r[..16]),
        }
    }
    e
}

/// Few enough bad records beside the good ones.
fn enough((good, bad): (usize, usize)) -> bool {
    good > 0 && bad * 4 <= good
}

/// The stock codeplug in these bytes, if there is one.
fn stock(bytes: &[u8]) -> Option<Found> {
    let b = stock_tyt::stock_bytes(bytes);
    let tyt = [Family::Uv380, Family::Md380].map(|f| (Layout::Tyt(f), stock_tyt::evidence(b, f)));
    tyt.into_iter()
        .chain([(Layout::Dm32, stock_dm32::evidence(bytes))])
        .find(|&(_, e)| enough(e))
        .map(|(layout, (good, bad))| Found { layout, good, bad })
}

pub fn classify(bytes: &[u8]) -> Found {
    if bytes.len() == stock_tyt::RDT_UV380 {
        return Found { layout: Layout::TytRdt, good: 0, bad: 0 };
    }
    let e = if bytes.len() == stock_tyt::RDT_MD380 { Evidence::default() } else { evidence(bytes) };
    let (good, bad) = (e.good, e.bad + e.unnamed_channels + e.unnamed);
    if enough((good, bad)) {
        // A radio put back on its stock firmware keeps RadioFoundry's records where the stock codeplug doesn't reach,
        // but both keep their general settings in the chip's first sectors: a stock DMR ID beside none of
        // RadioFoundry's means the stock software wrote last (spec section 2, step 1)
        let ours = bytes.get(GENERAL..GENERAL + 12).is_some_and(|g| get_bcd_id(g, 8) != 0);
        if !ours && stock_tyt::has_dmr_id(stock_tyt::stock_bytes(bytes)) {
            if let Some(found) = stock(bytes) {
                return found;
            }
        }
        return Found { layout: Layout::OpenFw, good, bad };
    }
    let layout = if good + bad > 0 { Layout::Unknown } else { Layout::Blank };
    stock(bytes).unwrap_or(Found { layout, good, bad })
}

/// `classify`, but a codeplug that is unknown only because of its names is one (the web editor refuses it). This editor saves
/// records without a name, and it reads a radio and makes backups whatever the names are, in letters the radio doesn't know,
/// say: another program can have written them. What it wrote it opens again. The channels' frequencies tell a codeplug too.
fn look(bytes: &[u8]) -> Found {
    let found = classify(bytes);
    if found.layout == Layout::Unknown {
        let e = evidence(bytes);
        for (good, bad) in [(e.good + e.unnamed_channels, e.bad), e.any_text] {
            if enough((good, bad)) {
                return Found { layout: Layout::OpenFw, good, bad };
            }
        }
    }
    found
}

/// Whether a codeplug without channels, zones, contacts or lists still holds settings: the settings area, an ID database or an
/// APRS configuration, which each have a mark of their own, else the radio's name, DMR ID, hang times or boot text, a VFO's
/// channel or a DTMF contact. For those every text must make sense, so that other data doesn't pass.
fn has_settings(b: &[u8]) -> bool {
    if b.len() < MIN_FILE {
        return false;
    }
    if matches!(kv::decode_area(b).state, AreaState::Valid | AreaState::Newer) || iddb::extent(b) > 0 {
        return true;
    }
    if b[APRS_BASE..].as_chunks::<APRS_SIZE>().0[..MAX_APRS].iter().any(|r| decode_aprs(1, r).is_some()) {
        return true;
    }
    let texts = [(GENERAL, 8), (BOOT_TEXT, 16), (BOOT_TEXT + 16, 16)].map(|(a, n)| name(&b[a..a + n]));
    if texts.contains(&Name::Bad) {
        return false;
    }
    let g = decode_general(b);
    if texts.contains(&Name::Good) || g.dmr_id != 0 || g.group_hang != 0 || g.private_hang != 0 {
        return true;
    }
    let named = |r: &[u8]| name(&r[..16]) != Name::Bad;
    VFO.iter().map(|&a| &b[a..a + CH_SIZE]).any(|r| decode_channel(0, r).is_some() && named(r))
        || b[DTMF_CONTACTS..].as_chunks::<DTMF_SIZE>().0[..MAX_DTMF].iter().any(|r| decode_dtmf(1, r).is_some_and(|d| !d.code.is_empty()) && named(r))
}

/// A codeplug that was found: its layout, and from where to where it can reach.
#[derive(Clone, Copy, Debug)]
struct At {
    found: Found,
    base: usize,
    end: usize,
}

/// The codeplug in a file, at one of `places`. In this order:
/// - a stock codeplug of the TYT family at 0: its radios keep RadioFoundry's at 0 too, and `classify` chose between them;
/// - the place with the most RadioFoundry records;
/// - another stock codeplug at 0;
/// - a place with settings only;
/// - what the first place holds: nothing, or nothing known.
fn locate(bytes: &[u8], places: &[(usize, usize)]) -> At {
    let part = |base: usize, end: usize| &bytes[base.min(bytes.len())..end.min(bytes.len())];
    let nothing = Found { layout: Layout::Blank, good: 0, bad: 0 };
    let all: Vec<At> = places
        .iter()
        .map(|&(base, end)| {
            let b = part(base, end);
            // a stock codeplug shorter than RadioFoundry's starts at 0
            At { found: if base > 0 && b.len() < MIN_FILE { nothing } else { look(b) }, base, end }
        })
        .collect();
    let zero = all.iter().find(|a| a.base == 0);
    if let Some(at) = zero.filter(|a| matches!(a.found.layout, Layout::Tyt(_) | Layout::TytRdt)) {
        return *at;
    }
    let ours = all.iter().filter(|a| a.found.layout == Layout::OpenFw);
    if let Some(at) = ours.reduce(|best, a| if a.found.good > best.found.good { a } else { best }) {
        return *at;
    }
    if let Some(at) = zero.filter(|a| a.found.layout == Layout::Dm32) {
        return *at;
    }
    match all.iter().find(|a| a.found.layout == Layout::Blank && has_settings(part(a.base, a.end))) {
        Some(at) => At { found: Found { layout: Layout::OpenFw, ..at.found }, ..*at },
        None => all[0],
    }
}

/// What a file opens as.
pub enum Opened {
    /// A codeplug in RadioFoundry's layout. `ids_left_out`: the file has only a part of its ID database, which stays out.
    Codeplug { image: Image, ids_left_out: bool },
    /// A stock codeplug, converted: the image, the layout it had, and what came along or didn't.
    Converted(Image, Layout, Report),
    /// A codeplug of the OpenGD77 CPS (.g77), converted.
    G77(Image, crate::g77::Report),
}

/// Why a file wasn't opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Firmware,
    TytRdt,
    /// Nothing is in it: a dump of an erased chip, say.
    Blank,
    /// A radio's backup without a codeplug where that radio keeps it.
    NoCodeplug,
    Unknown,
}

/// Opens a file: a saved codeplug, or a dump of a radio's memory chip from address 0.
pub fn open(bytes: &[u8]) -> Result<Opened, Refused> {
    if bytes.starts_with(FIRMWARE_FILE) {
        return Err(Refused::Firmware);
    }
    if bytes.len() == crate::g77::SIZE {
        let blank = Image::blank();
        let mut cp = Codeplug::decode(&blank);
        let report = crate::g77::import(&mut cp, bytes).map_err(|_| Refused::Unknown)?;
        return Ok(Opened::G77(cp.encode(&blank), report));
    }
    if bytes.len() >= MIN_FILE {
        let at = locate(bytes, &places(""));
        if at.found.layout == Layout::Blank && !is_empty_save(bytes) {
            return Err(Refused::Blank);
        }
        return open_at(bytes, at);
    }
    // shorter: a CPS file or a memory image of the MD-380 family, or a dump of a small memory chip
    if bytes.len() >= stock_tyt::MD380_SIZE {
        let at = locate(bytes, &[(0, usize::MAX)]);
        if matches!(at.found.layout, Layout::Tyt(_)) {
            return open_at(bytes, at);
        }
    }
    Err(Refused::Unknown)
}

/// Opens the codeplug in a radio's backup. `chip` is the copy of its memory chip from address 0, `board` RadioFoundry's name of
/// the radio, `spi` whether the backup calls the copy `spi-flash` (every radio that runs RadioFoundry, and those that keep their
/// stock codeplug on such a chip), and `rfoundry` whether the radio ran RadioFoundry when it was made.
pub fn open_backup(chip: &[u8], board: &str, spi: bool, rfoundry: bool) -> Result<Opened, Refused> {
    if chip.len() < MIN_FILE {
        return Err(Refused::NoCodeplug);
    }
    let zero = At { found: look(chip), base: 0, end: usize::MAX };
    let stock = matches!(zero.found.layout, Layout::Tyt(_) | Layout::Dm32);
    // An HR_C7000 radio's memory can hold both codeplugs: a backup made while it ran its stock firmware never gives
    // RadioFoundry's, which may be an old one
    if !spi && !rfoundry {
        return if stock { open_at(chip, zero) } else { Err(Refused::NoCodeplug) };
    }
    let at = locate(chip, &places(board));
    match at.found.layout {
        Layout::OpenFw | Layout::Unknown => open_at(chip, at),
        // A radio that has no RadioFoundry codeplug yet keeps the stock one in its memory chip. It is never given for one that
        // is there and can't be read
        Layout::Blank if spi && stock => open_at(chip, zero),
        Layout::Blank => Err(Refused::NoCodeplug),
        _ if spi => open_at(chip, at),
        _ => Err(Refused::NoCodeplug),
    }
}

fn open_at(bytes: &[u8], at: At) -> Result<Opened, Refused> {
    let blank = Image::blank();
    let mut cp = Codeplug::decode(&blank);
    let report = match at.found.layout {
        Layout::OpenFw | Layout::Blank => {
            let part = &bytes[at.base.min(bytes.len())..at.end.min(bytes.len())];
            let mut image = codeplug_part(part);
            // a database's header with none of the names, as in the backup before a write, or with some of them
            let (hollow, cut) = (iddb::drop_hollow(&mut image), iddb::extent(part) > part.len());
            if cut {
                iddb::erase(&mut image);
            }
            return Ok(Opened::Codeplug { image, ids_left_out: hollow || cut });
        }
        Layout::Tyt(family) => stock_tyt::import_stock(&mut cp, bytes, family),
        Layout::Dm32 => stock_dm32::import_stock(&mut cp, bytes).map_err(|_| Refused::Unknown)?,
        Layout::TytRdt => return Err(Refused::TytRdt),
        Layout::Unknown => return Err(Refused::Unknown),
    };
    Ok(Opened::Converted(cp.encode(&blank), at.found.layout, report))
}

/// The part of these bytes that a saved codeplug has: to the end of its ID database, at least the codeplug's own size.
pub fn saved(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.len().min(CODEPLUG_SPAN.max(iddb::extent(bytes)))]
}

/// Whether bytes without a record are an empty codeplug as it is saved, or as `codeplug.bin`: whole, or cut before its ID
/// database. Nothing found in a file of another size only says that.
fn is_empty_save(bytes: &[u8]) -> bool {
    [CODEPLUG_SPAN, iddb::TFTP_SIZE].iter().any(|&n| bytes.len() == n || bytes.len() == n.max(iddb::extent(bytes)))
}

/// The codeplug at the start of these bytes: a dump of a radio's whole memory is cut after it, or after its ID database.
fn codeplug_part(bytes: &[u8]) -> Image {
    let mut image = Image::from_bytes(saved(bytes));
    image.bytes_mut()[RADIO_OWN].fill(0xFF);
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(bytes: &[u8]) -> [u8; 16] {
        let mut f = [0xFF; 16];
        f[..bytes.len()].copy_from_slice(bytes);
        f
    }

    /// A codeplug whose radio name, channels, contacts, list and zone all have a name.
    fn codeplug(names: &[&str]) -> Codeplug {
        let mut cp = Codeplug::decode(&Image::blank());
        cp.general.radio_name = "N0CALL".into();
        cp.general.dmr_id = 9_991_234;
        for (i, name) in names.iter().enumerate() {
            let n = i as u16 + 1;
            let mut c = Channel::new(n, 146_520_000, 146_520_000);
            c.name = (*name).into();
            cp.channels.push(c);
            cp.contacts.push(Contact { number: n, name: (*name).into(), id: 9000 + u32::from(n), call_type: CallType::Group, timeslot: 0 });
        }
        let all: Vec<u16> = (1..=names.len() as u16).collect();
        cp.rx_lists.push(RxList { number: 1, name: names[0].into(), contacts: all.iter().copied().take(32).collect() });
        cp.zones.push(Zone { slot: 0, name: names[0].into(), channels: all, last: 0 });
        cp
    }

    fn bytes(cp: &Codeplug) -> Vec<u8> {
        cp.encode(&Image::blank()).bytes().to_vec()
    }

    const CHINESE: [&str; 4] = ["\u{5317}\u{4eac}\u{4e2d}\u{7ee7}", "\u{4e0a}\u{6d77}\u{4e2d}\u{7ee7}", "\u{81fa}\u{7063}\u{8f49}\u{767c}", "BJ\u{4e2d}\u{7ee7} 1"];

    fn image(o: Result<Opened, Refused>) -> Image {
        match o {
            Ok(Opened::G77(..)) => panic!("converted from a .g77 file"),
            Ok(Opened::Codeplug { image, .. }) => image,
            Ok(Opened::Converted(_, from, _)) => panic!("converted from {from:?}"),
            Err(e) => panic!("refused: {e:?}"),
        }
    }

    #[test]
    fn a_name_counts_by_the_firmwares_rule() {
        let good: [&[u8]; 12] = [
            b"Simplex 1",
            b"ABCDEFGHIJKLMNOP",
            CHINESE[0].as_bytes(),
            CHINESE[3].as_bytes(),
            &[0x43, 0x61, 0x66, 0xE9],       // Latin-1
            &[0x58, 0x80, 0x85],             // the font's glyphs
            &[0xE0, 0x20, 0x6C],             // a lead byte before a space
            &[0xE4, 0xB8],                   // a character cut by the end of the text
            &[0xE0, 0xA0, 0x80],             // U+0800
            &[0xE0, 0x80, 0x80],             // overlong, its bytes valid alone
            &[0x4F, 0x4B, 0x00, 0xFF, 0x00], // what may follow the end
            &[0xED, 0xA0, 0x80],             // a surrogate, which the firmware doesn't single out
        ];
        for f in good {
            assert_eq!(name(&field(f)), Name::Good, "{f:02X?}");
        }
        let bad: [&[u8]; 9] = [
            &[0x41, 0x07],
            &[0x41, 0x7F],
            &[0x41, 0x90],
            &[0xE4, 0xB8, 0xAD, 0x8B], // a continuation byte after a whole character
            &[0xE0, 0x9F, 0xBF],       // overlong with a stray byte
            &[0xF0, 0x9F, 0x98, 0x80], // four bytes
            &[0x4F, 0x4B, 0x00, 0x58], // text after the end
            &[0x00, 0x58],
            &[0x41, 0x00, 0x42, 0x00], // UTF-16
        ];
        for f in bad {
            assert_eq!(name(&field(f)), Name::Bad, "{f:02X?}");
        }
        assert_eq!((name(&[0xFF; 16]), name(&[0; 16])), (Name::Empty, Name::Empty));
        // a character counts only when it ends inside the field
        let mut cut = *b"ABCDEFGHIJKLMN\xE4\x90";
        assert_eq!(name(&cut), Name::Bad);
        cut[15] = 0xB8;
        assert_eq!(name(&cut), Name::Good);
    }

    #[test]
    fn a_codeplug_opens_whatever_its_names() {
        for names in [&CHINESE[..], &["Caf\u{e9}", "K\u{f6}ln \u{2026}", "A \u{2192} B"], &["Repeater", "Simplex"]] {
            let b = bytes(&codeplug(names));
            assert_eq!(classify(&b), Found { layout: Layout::OpenFw, good: 2 * names.len() + 3, bad: 0 });
            assert_eq!(image(open(&b)).bytes(), b);
            // codeplug.bin for a radio in USB network mode: shorter, and opened with the rest blank
            let cp = Codeplug::decode(&image(open(&b[..iddb::TFTP_SIZE])));
            assert_eq!(cp.channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), names);
        }
        assert_eq!(classify(Image::blank().bytes()), Found { layout: Layout::Blank, good: 0, bad: 0 });
        assert!(Codeplug::decode(&image(open(Image::blank().bytes()))).channels.is_empty());
    }

    /// A dump of a radio's memory has the radio's own settings, with its privacy keys, between the codeplug's parts.
    #[test]
    fn the_radios_own_settings_do_not_come_along() {
        let saved = bytes(&codeplug(&["Repeater", "Simplex"]));
        for len in [saved.len(), 0x100_0000] {
            let mut dump = saved.clone();
            dump.resize(len, 0xFF);
            for at in [0x10FFF, 0x11000, 0x18123, 0x1AFFF, 0x1B000] {
                dump[at] = 0x4B;
            }
            let opened = image(open(&dump));
            assert_eq!(opened.view(0x11000, 0xA000), [0xFF; 0xA000]);
            assert_eq!((opened.bytes()[0x10FFF], opened.bytes()[0x1B000]), (0x4B, 0x4B), "only those");
            assert_eq!(Codeplug::decode(&opened), Codeplug::decode(&Image::from_bytes(&saved)));
        }
    }

    #[test]
    fn a_stock_codeplug_is_converted() {
        let from = |b: &[u8]| match open(b) {
            Ok(Opened::G77(..)) => panic!("converted from a .g77 file"),
            Ok(Opened::Converted(image, from, report)) => (from, report.channels, Codeplug::decode(&image).channels.len()),
            Ok(Opened::Codeplug { .. }) => panic!("opened as it is"),
            Err(e) => panic!("refused: {e:?}"),
        };
        let md380 = stock_tyt::tests::md380();
        assert_eq!(from(&md380), (Layout::Tyt(Family::Md380), 2, 2));
        let mut dump = vec![0xFF; 0x10_0000];
        dump[..md380.len()].copy_from_slice(&md380);
        assert_eq!(from(&dump), (Layout::Tyt(Family::Md380), 2, 2));
        let mut rdt = vec![0; stock_tyt::RDT_MD380];
        rdt[549..549 + md380.len()].copy_from_slice(&md380);
        assert_eq!(from(&rdt), (Layout::Tyt(Family::Md380), 2, 2));
        // one of the DM-32UV's three channels has no frequency: too many for so few, until it has one
        let mut dm32 = stock_dm32::tests::flash();
        assert_eq!(classify(&dm32).layout, Layout::Unknown);
        let broken = 0x1000 + 0x10 + 2 * 0x30;
        dm32.copy_within(broken - 0x30 + 0x10..broken - 0x30 + 0x18, broken + 0x10);
        assert_eq!(from(&dm32), (Layout::Dm32, 3, 3));
        // a stock file that was cut short is not read in part, and a dump of a small memory chip has it whole
        assert_eq!(open(&md380[..md380.len() - 1]).err(), Some(Refused::Unknown));
        assert_eq!(from(&dump[..0x8_0000]), (Layout::Tyt(Family::Md380), 2, 2));
    }

    #[test]
    fn the_codeplug_written_last_wins() {
        // RadioFoundry's records beside stock bytes it hasn't overwritten
        let mut both = vec![0xFF; 0x10_0000 + CODEPLUG_SPAN];
        let md380 = stock_tyt::tests::md380();
        both[..md380.len()].copy_from_slice(&md380);
        let ours = bytes(&codeplug(&CHINESE));
        both[..ours.len()].copy_from_slice(&ours);
        assert_eq!(classify(&both).layout, Layout::OpenFw);
        // a radio put back on its stock firmware: RadioFoundry's channels 129 and up are still there
        let names: Vec<String> = (1..=140).map(|n| format!("Channel {n}")).collect();
        let mut back = bytes(&codeplug(&names.iter().map(String::as_str).collect::<Vec<_>>()));
        back[..0x2000].fill(0xFF);
        back[0x2000..md380.len()].copy_from_slice(&md380[0x2000..]);
        let left = evidence(&back);
        assert!(enough((left.good, left.bad + left.unnamed_channels + left.unnamed)));
        assert_eq!(classify(&back).layout, Layout::Tyt(Family::Md380));
    }

    #[test]
    fn what_is_no_codeplug_is_refused() {
        let mut seed = 7u32;
        let noise: Vec<u8> = std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        })
        .take(CODEPLUG_SPAN)
        .collect();
        assert_eq!(open(&noise).err(), Some(Refused::Unknown));
        let mut firmware = noise.clone();
        firmware[..14].copy_from_slice(b"OutSecurityBin");
        assert_eq!(open(&firmware).err(), Some(Refused::Firmware));
        assert_eq!(open(&vec![0xFF; stock_tyt::RDT_UV380]).err(), Some(Refused::TytRdt));
        assert_eq!(open(b"a text file").err(), Some(Refused::Unknown));
        assert_eq!(open(&[]).err(), Some(Refused::Unknown));
        assert_eq!(open(&vec![0xFF; stock_tyt::MD380_SIZE]).err(), Some(Refused::Unknown));
        // cut anywhere, a codeplug is looked at without a fault
        let b = bytes(&codeplug(&CHINESE));
        for n in [1, GENERAL + 7, GENERAL + 12, channel_addr(1) + 1, channel_addr(2) + CH_SIZE, ZONE_DATA, 0x20000, iddb::TFTP_SIZE - 1] {
            assert_eq!(classify(&b[..n]).bad, 0, "{n} bytes");
            assert_eq!(open(&b[..n]).err(), Some(Refused::Unknown), "{n} bytes");
        }
    }

    #[test]
    fn a_codeplug_saved_with_unnamed_channels_opens_again() {
        let mut cp = codeplug(&["A", "B", "C"]);
        cp.channels[0].name.clear();
        cp.channels[1].name.clear();
        cp.zones[0].name.clear();
        let b = bytes(&cp);
        assert_eq!(classify(&b), Found { layout: Layout::Unknown, good: 6, bad: 3 });
        assert_eq!(Codeplug::decode(&image(open(&b))).channels.len(), 3);
        // but not with that many records that can't be read
        let mut b = b;
        for n in 1..=3 {
            b[channel_addr(n)..channel_addr(n) + 0x18].fill(0xBB);
        }
        assert_eq!(open(&b).err(), Some(Refused::Unknown));
    }

    /// Another program wrote the names into the radio, in letters it doesn't know. The CPS reads that radio and backs it up, so
    /// it opens the file again: the frequencies tell that it is a codeplug.
    #[test]
    fn a_codeplug_with_names_in_other_letters_opens() {
        for names in [
            &["\u{421}\u{432}\u{44f}\u{437}\u{44c}", "\u{420}\u{435}\u{43f}\u{438}\u{442}\u{435}\u{440}", "\u{41f}\u{440}\u{44f}\u{43c}\u{43e}\u{439}"][..],
            &["\u{391}\u{3b8}\u{3ae}\u{3bd}\u{3b1}", "\u{3a0}\u{3ac}\u{3c4}\u{3c1}\u{3b1}"],
            &["\u{1F600} Net", "\u{1F4E1} RPT", "\u{1F600}"],
        ] {
            let mut b = bytes(&codeplug(&vec!["x"; names.len()]));
            for (i, n) in names.iter().enumerate() {
                for a in [channel_addr(i + 1), CONTACTS + i * CONTACT_SIZE] {
                    b[a..a + 16].copy_from_slice(&field(&n.as_bytes()[..n.len().min(16)]));
                }
            }
            assert_eq!(classify(&b).layout, Layout::Unknown, "as in the web editor, which refuses it");
            assert!(image(open(&b)).bytes() == b, "every byte as it was");
            assert_eq!(Codeplug::decode(&image(open_backup(&dump(&b, 0x70_0000, 0x90_0000), "dm32", true, true))).channels.len(), names.len());
            // but not when the frequencies make no sense either, or when the names are no text at all
            let with = |base: fn(usize) -> usize, at: std::ops::Range<usize>, v: u8| {
                let mut b = b.clone();
                (1..=names.len()).for_each(|n| b[base(n)..][at.clone()].fill(v));
                open(&b).err()
            };
            let contact = |n| CONTACTS + (n - 1) * CONTACT_SIZE;
            for (base, at, v) in [(channel_addr as fn(usize) -> usize, 0x10..0x18, 0xBB), (channel_addr, 0x10..0x18, 0), (channel_addr, 0..1, 1), (contact, 0..1, 1)] {
                assert_eq!(with(base, at.clone(), v), Some(Refused::Unknown), "{at:?} {v}");
            }
            // 10 Hz: small numbers in a table are no channels
            (1..=names.len()).for_each(|n| b[channel_addr(n) + 0x10..][..8].copy_from_slice(&[1, 0, 0, 0, 1, 0, 0, 0]));
            assert_eq!(open(&b).err(), Some(Refused::Unknown));
        }
        // what a program left behind the end of a name is no part of it
        let mut b = bytes(&codeplug(&["A", "B"]));
        for a in [channel_addr(1), channel_addr(2), CONTACTS, CONTACTS + CONTACT_SIZE] {
            b[a + 2..a + 6].copy_from_slice(&[1, 2, 0x90, b'x']);
        }
        assert_eq!((classify(&b).layout, names(open(&b))), (Layout::Unknown, vec!["A".to_string(), "B".into()]));
    }

    /// Of any size: where a stock codeplug has its channels, a big one has zones, and it isn't taken for a stock one.
    #[test]
    fn a_healthy_codeplug_of_any_size_opens_with_names_in_other_letters() {
        let name = field("\u{420}\u{435}\u{43f}\u{438}\u{442}\u{435}\u{440}".as_bytes());
        for channels in [1u16, 5, 200, 1024] {
            for (zones, contacts, lists) in [(0, 0, 0), (3, 1, 1), (68, 0, 76), (68, 1024, 76), (0, 1024, 0)] {
                let mut cp = Codeplug::decode(&Image::blank());
                for n in 1..=channels {
                    let hz = [28_400_000, 146_520_000, 446_000_000, 927_012_500][usize::from(n) % 4];
                    let mut c = Channel::new(n, hz, hz);
                    c.name = "x".into();
                    cp.channels.push(c);
                }
                let members: Vec<u16> = (1..=channels.min(80)).collect();
                cp.zones = (0..zones).map(|slot| Zone { slot, name: "x".into(), channels: members.clone(), last: 0 }).collect();
                cp.contacts = (1..=contacts).map(|number| Contact { number, name: "x".into(), id: 9000 + u32::from(number), call_type: CallType::Group, timeslot: 0 }).collect();
                cp.rx_lists = (1..=lists).map(|number| RxList { number, name: "x".into(), contacts: vec![1, 2] }).collect();
                let mut b = bytes(&cp);
                let used = cp.channels.iter().map(|c| channel_addr(c.number.into())).chain((0..zones).map(|z| ZONE_DATA + z * ZONE_RECORD));
                let used = used.chain((0..contacts).map(|c| CONTACTS + usize::from(c) * CONTACT_SIZE)).chain((0..lists).map(|l| LISTS + usize::from(l) * LIST_SIZE));
                used.for_each(|a| b[a..a + 16].copy_from_slice(&name));
                assert_eq!(Codeplug::decode(&image(open(&b))).channels.len(), usize::from(channels), "{channels} {zones} {contacts} {lists}");
            }
        }
    }

    /// A copy of a memory chip of `size` bytes with `image` at `base`.
    fn dump(image: &[u8], base: usize, size: usize) -> Vec<u8> {
        let mut d = vec![0xFF; size];
        let n = image.len().min(size - base);
        d[base..base + n].copy_from_slice(&image[..n]);
        d
    }

    fn names(o: Result<Opened, Refused>) -> Vec<String> {
        Codeplug::decode(&image(o)).channels.iter().map(|c| c.name.clone()).collect()
    }

    const OURS: [&str; 2] = ["Made Up 1", "Made Up 2"];

    /// A stock DM-32UV's memory, with a frequency in each of its three channels.
    fn stock_dm32_flash(size: usize) -> Vec<u8> {
        let mut d = stock_dm32::tests::flash();
        let broken = 0x1000 + 0x10 + 2 * 0x30;
        d.copy_within(broken - 0x30 + 0x10..broken - 0x30 + 0x18, broken + 0x10);
        d.resize(size, 0xFF);
        d
    }

    #[test]
    fn each_radios_place_is_looked_at() {
        assert_eq!(places("dm32"), [(0x70_0000, 0xF0_0000)]);
        assert_eq!(places("mduv380"), [(0, 0xE0_0000)]);
        let all = places("no-such-board");
        assert_eq!(all, [(0, usize::MAX), (0x11_0000, 0x1C_0000), (0x70_0000, 0xF0_0000)]);
        assert_eq!(all, places(""));
        assert!(RADIOS.iter().all(|&(_, base, end)| end - base >= MIN_FILE));
    }

    #[test]
    fn a_dump_or_a_backup_of_any_radio_opens_where_that_radio_keeps_its_codeplug() {
        let ours = bytes(&codeplug(&OURS));
        for (board, base, end) in RADIOS {
            let mut d = dump(&ours, base, base.max(0x10_0000) + CODEPLUG_SPAN);
            // the radio's own settings, and what comes after the room for the codeplug
            d[base + 0x1_1000..base + 0x1_B000].fill(0x5A);
            if end < d.len() {
                d[end..].fill(0x5A);
            }
            for o in [open(&d), open_backup(&d, board, true, true), open_backup(&d, board, false, true)] {
                let img = image(o);
                assert_eq!(Codeplug::decode(&img).channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), OURS, "{board}");
                assert!(!img.bytes().contains(&0x5A), "{board}");
            }
            // a backup without one: refused, never opened as an empty codeplug
            for chip in [vec![0xFF; d.len()], vec![0; d.len()], vec![0xFF; MIN_FILE - 1]] {
                assert_eq!(open_backup(&chip, board, true, true).err(), Some(Refused::NoCodeplug), "{board}");
            }
        }
    }

    /// A DM-32UV that runs RadioFoundry still has its old stock codeplug at 0.
    #[test]
    fn radiofoundrys_codeplug_is_opened_and_not_the_radios_old_stock_one() {
        let both = |ours: &Codeplug| {
            let mut d = stock_dm32_flash(0x100_0000);
            let b = bytes(ours);
            d[0x70_0000..0x70_0000 + b.len()].copy_from_slice(&b);
            d
        };
        let d = both(&codeplug(&OURS));
        assert_eq!((names(open(&d)), names(open_backup(&d, "dm32", true, true))), (OURS.map(String::from).to_vec(), OURS.map(String::from).to_vec()));
        let from = |o: Result<Opened, Refused>| match o {
            Ok(Opened::G77(..)) => panic!("converted from a .g77 file"),
            Ok(Opened::Converted(_, from, r)) => Ok((from, r.channels)),
            Ok(Opened::Codeplug { .. }) => panic!("opened as it is"),
            Err(e) => Err(e),
        };
        // made while it ran its stock firmware, a backup gives that one's
        assert_eq!(from(open_backup(&d, "dm32", false, false)), Ok((Layout::Dm32, 3)));
        assert_eq!(open_backup(&dump(&bytes(&codeplug(&OURS)), 0x70_0000, 0x90_0000), "dm32", false, false).err(), Some(Refused::NoCodeplug));
        // with nothing of RadioFoundry's there, the stock one is all there is
        let stock = stock_dm32_flash(0x100_0000);
        assert_eq!((from(open(&stock)), from(open_backup(&stock, "dm32", true, true))), (Ok((Layout::Dm32, 3)), Ok((Layout::Dm32, 3))));
        assert_eq!(from(open_backup(&stock, "dm32", false, true)), Err(Refused::NoCodeplug));
        // channels without a name yet are this editor's too
        let mut unnamed = codeplug(&OURS);
        unnamed.channels.iter_mut().for_each(|c| c.name.clear());
        assert_eq!(names(open(&both(&unnamed))), ["", ""]);
        // one that can't be read is said to be so, in a backup: the old one is no answer
        let mut d = both(&codeplug(&["A", "B", "C", "D"]));
        for n in 1..=4 {
            d[0x70_0000 + channel_addr(n)..][..0x18].fill(0xBB);
            d[0x70_0000 + CONTACTS + (n - 1) * CONTACT_SIZE] = 0xFF;
        }
        assert_eq!(open_backup(&d, "dm32", true, true).err(), Some(Refused::Unknown));
    }

    #[test]
    fn the_codeplug_with_the_most_records_wins_and_a_stock_tyt_one_at_0_decides_alone() {
        let stray = bytes(&codeplug(&["Stray"]));
        let ours = bytes(&codeplug(&OURS));
        for (real, other) in [(0, 0x70_0000), (0x70_0000, 0)] {
            let mut d = dump(&ours, real, 0x90_0000);
            d[other..other + stray.len()].copy_from_slice(&stray);
            assert_eq!(names(open(&d)), OURS, "{real:#x}");
        }
        let mut d = dump(&ours, 0x70_0000, 0x90_0000);
        let md380 = stock_tyt::tests::md380();
        d[..md380.len()].copy_from_slice(&md380);
        assert!(matches!(open(&d), Ok(Opened::Converted(_, Layout::Tyt(Family::Md380), _))));
    }

    #[test]
    fn a_codeplug_with_settings_only_is_found_in_a_dump() {
        let blank = || Codeplug::decode(&Image::blank());
        let mut all: Vec<(&str, Image)> = Vec::new();
        let mut with = |what, set: &dyn Fn(&mut Codeplug)| {
            let mut cp = blank();
            set(&mut cp);
            all.push((what, cp.encode(&Image::blank())));
        };
        with("name", &|cp| cp.general.radio_name = "MADEUP".into());
        with("DMR ID", &|cp| cp.general.dmr_id = 1_234_567);
        with("hang time", &|cp| cp.general.group_hang = 5);
        with("private hang time", &|cp| cp.general.private_hang = 5);
        with("boot text", &|cp| cp.general.boot_line2 = "Made up".into());
        with("tone setting", &|cp| cp.general.keys.call_end_tone = Some(false));
        with("VFO", &|cp| cp.vfo[1] = Some(Channel::new(0, 146_520_000, 146_520_000)));
        with("DTMF contact", &|cp| cp.dtmf_contacts.push(DtmfContact { number: 1, name: "Gate".into(), code: "123".into() }));
        let mut db = Image::blank();
        iddb::write(&mut db, &[iddb::Record { id: 1_234_567, text: "Made Up".into() }], iddb::Options::default()).unwrap();
        all.push(("ID database", db));
        for (what, img) in &all {
            assert!(has_settings(img.bytes()), "{what}");
            for (base, _) in places("") {
                assert!(image(open(&dump(img.bytes(), base, 0x100_0000))).bytes()[..MIN_FILE] == img.bytes()[..MIN_FILE], "{what} {base:#x}");
            }
        }
        assert!(!has_settings(Image::blank().bytes()) && !has_settings(&vec![0; CODEPLUG_SPAN]) && !has_settings(&all[0].1.bytes()[..MIN_FILE - 1]));
        // text where the name goes is no setting when the boot text makes no sense
        let mut other = all[0].1.clone();
        other.bytes_mut()[BOOT_TEXT] = 0x01;
        assert!(!has_settings(other.bytes()));
    }

    #[test]
    fn nothing_in_a_file_is_told_apart_from_an_empty_codeplug() {
        for b in [vec![0xFF; 0x20_0000], vec![0xFF; 0x100_0000], vec![0; 0x30_0000]] {
            assert_eq!(open(&b).err(), Some(Refused::Blank));
        }
        for b in [Image::blank().bytes(), &Image::blank().bytes()[..iddb::TFTP_SIZE]] {
            assert!(Codeplug::decode(&image(open(b))).channels.is_empty());
        }
        // text in an erased chip
        let mut b = vec![0xFF; 0x20_0000];
        b[0x3000..0x3024].copy_from_slice(b"Some ordinary text, not a codeplug. ");
        assert_eq!(open(&b).err(), Some(Refused::Blank));
    }

    /// The names of an ID database that lie past the end of the file, or were never in it.
    #[test]
    fn a_part_of_an_id_database_stays_out() {
        let recs: Vec<iddb::Record> = (1..=60_000).map(|i| iddb::Record { id: 9_990_000 + i, text: format!("N0{i:06}") }).collect();
        for cp in [codeplug(&OURS), Codeplug::decode(&Image::blank())] {
            let mut img = cp.encode(&Image::blank());
            iddb::write(&mut img, &recs, iddb::Options { format: b'N', ..Default::default() }).unwrap();
            let opened = |b: &[u8]| match open(b) {
                Ok(Opened::Codeplug { image, ids_left_out }) => (iddb::read(image.bytes()).len(), ids_left_out, Codeplug::decode(&image).channels.len()),
                _ => panic!("not opened"),
            };
            let n = cp.channels.len();
            assert_eq!(opened(img.bytes()), (60_000, false, n));
            for size in [CODEPLUG_SPAN, iddb::TFTP_SIZE] {
                assert_eq!(opened(&img.bytes()[..size]), (0, true, n), "{size:#x}");
            }
            // the backup before a write has the header's block only
            let mut b = img.bytes()[..CODEPLUG_SPAN].to_vec();
            b[iddb::AREA1 + crate::image::BLOCK..].fill(0xFF);
            assert_eq!(opened(&b), (0, true, n));
        }
    }

    #[test]
    fn a_dump_opens_as_its_codeplug_and_id_database_only() {
        let mut dump = bytes(&codeplug(&["A"]));
        dump.resize(0x20_0000, 0x5A);
        assert_eq!(image(open(&dump)).len(), CODEPLUG_SPAN);
        let mut img = codeplug(&["A"]).encode(&Image::blank());
        let records: Vec<iddb::Record> = (1..=30_000).map(|i| iddb::Record { id: 9_990_000 + i, text: format!("N0{i:06} Somebody") }).collect();
        iddb::write(&mut img, &records, iddb::Options { format: b'N', ..Default::default() }).unwrap();
        let end = iddb::extent(img.bytes());
        assert!(end > CODEPLUG_SPAN, "{end:#x}");
        let mut dump = img.bytes().to_vec();
        dump.resize(0x20_0000, 0x5A);
        let got = image(open(&dump));
        assert_eq!((got.len(), iddb::read(got.bytes()).len()), (end, 30_000));
    }
}
