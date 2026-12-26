// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! What a file holds, found out before it is opened as a codeplug: RadioFoundry's layout, a stock TYT-family or DM-32UV
//! codeplug (converted), nothing, or something else (refused). It is decided from the records each layout marks as in use
//! (RadioFoundry `docs/spec/codeplug-stock-tyt.md` 2), so stock bytes that RadioFoundry hasn't overwritten yet don't
//! hide a RadioFoundry codeplug. Ported from RadioFoundry's `site/static/js/codeplug/detect.js` and `editor/files.js`.

use crate::fields::get_bcd_id;
use crate::image::CODEPLUG_SPAN;
use crate::records::*;
use crate::stock_dm32::{self, Report, LIST_MEMBERS};
use crate::stock_tyt::{self, Family};
use crate::{iddb, Codeplug, Image};

/// The smallest file taken as a codeplug or a dump: `codeplug.bin` for a radio in USB network mode. Only an MD-380's
/// stock codeplug is smaller, and then of a known size, so a file that was cut short isn't read in part.
const MIN_FILE: usize = iddb::TFTP_SIZE;
/// An encrypted firmware file starts with this.
const FIRMWARE_FILE: &[u8] = b"OutSecurityBin";

/// The radio's own settings and their journal in a dump of its memory (RadioFoundry `docs/spec/settings-store.md` 1), where a
/// radio has them whose codeplug starts at address 0. They are no part of a codeplug, and they can hold privacy keys and a
/// copy of the settings area with its keys.
const RADIO_OWN: std::ops::Range<usize> = 0x11000..0x1B000;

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
}

impl Evidence {
    fn record(&mut self, readable: bool, field: &[u8]) {
        match name(field) {
            Name::Good if readable => self.good += 1,
            Name::Empty if readable => self.unnamed += 1,
            _ => self.bad += 1,
        }
    }
}

fn evidence(b: &[u8]) -> Evidence {
    let mut e = Evidence::default();
    // an in-use bit over a record of 0xFF is flash that was never written, not a bad record
    let erased = |r: &[u8]| r.iter().all(|&v| v == 0xFF);

    if let Some(g) = b.get(GENERAL..GENERAL + 12) {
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
        let readable = decode_channel(n as u16 + 1, r).is_some();
        if readable && name(&r[..16]) == Name::Empty {
            e.unnamed_channels += 1;
        } else {
            e.record(readable, &r[..16]);
        }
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

/// What a file opens as.
pub enum Opened {
    Codeplug(Image),
    /// A stock codeplug, converted: the image, the layout it had, and what came along or didn't.
    Converted(Image, Layout, Report),
}

/// Why a file wasn't opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Firmware,
    TytRdt,
    Unknown,
}

pub fn open(bytes: &[u8]) -> Result<Opened, Refused> {
    if bytes.starts_with(FIRMWARE_FILE) {
        return Err(Refused::Firmware);
    }
    let md380 = matches!(bytes.len(), stock_tyt::RDT_MD380 | stock_tyt::MD380_SIZE);
    if bytes.len() < MIN_FILE && !md380 {
        return Err(Refused::Unknown);
    }
    let layout = classify(bytes).layout;
    let blank = Image::blank();
    let mut cp = Codeplug::decode(&blank);
    let report = match layout {
        Layout::Tyt(family) => stock_tyt::import_stock(&mut cp, bytes, family),
        Layout::Dm32 => stock_dm32::import_stock(&mut cp, bytes).map_err(|_| Refused::Unknown)?,
        Layout::TytRdt => return Err(Refused::TytRdt),
        _ if md380 => return Err(Refused::Unknown),
        Layout::Unknown if !work_in_progress(bytes) => return Err(Refused::Unknown),
        _ => return Ok(Opened::Codeplug(codeplug_part(bytes))),
    };
    Ok(Opened::Converted(cp.encode(&blank), layout, report))
}

/// A codeplug that is unknown only because of records without a name. This editor saves those, so it opens them again
/// (the web editor refuses its own). A channel without a name counts as good: its frequencies make sense.
fn work_in_progress(bytes: &[u8]) -> bool {
    let e = evidence(bytes);
    enough((e.good + e.unnamed_channels, e.bad))
}

/// The codeplug in a file: a dump of a radio's whole flash is cut after it, or after its ID database.
fn codeplug_part(bytes: &[u8]) -> Image {
    let mut image = Image::from_bytes(&bytes[..bytes.len().min(CODEPLUG_SPAN.max(iddb::extent(bytes)))]);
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
            Ok(Opened::Codeplug(image)) => image,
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
            Ok(Opened::Converted(image, from, report)) => (from, report.channels, Codeplug::decode(&image).channels.len()),
            Ok(Opened::Codeplug(_)) => panic!("opened as it is"),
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
        // a stock file that was cut short is not read in part
        assert_eq!(open(&md380[..md380.len() - 1]).err(), Some(Refused::Unknown));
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
        // but not with that many names that can't be read
        let mut b = b;
        for n in 1..=3 {
            b[channel_addr(n)..channel_addr(n) + 2].copy_from_slice(&[0x41, 0x90]);
        }
        assert_eq!(open(&b).err(), Some(Refused::Unknown));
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
