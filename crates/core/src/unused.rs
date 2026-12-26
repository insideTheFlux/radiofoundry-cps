// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! What an image holds that is no part of its codeplug: bytes the layout has no field for (RadioFoundry
//! `docs/spec/open-firmware-cps.md` 7.2-7.5), records not in use, and what follows the end of a list or a code. Other firmware
//! can have left its data there, keys among it, and a record that was deleted leaves its remains. Also the passwords only
//! other firmware uses. A file is cleared of all that (`kv::for_file`); the backup before a write keeps every byte.
//! Ported from RadioFoundry's `site/static/js/codeplug/unused.js`.

use crate::fields::u16le;
use crate::iddb::{self, AREA1, AREA1_SIZE, AREA2, HEADER};
use crate::image::{EE, FL, SETTINGS_AREA};
use crate::records::*;

const PIN_ON: usize = EE + 0x7519;
const PIN: usize = EE + 0x751C;

/// Where the layout has fields, in address order.
fn fields() -> [(usize, usize); 14] {
    [
        (EE + 0x0080, GENERAL + GENERAL_SIZE), // device info, general settings
        (EE + 0x1400, EE + 0x1478),            // DTMF settings
        (APRS_BASE, APRS_BASE + MAX_APRS * APRS_SIZE),
        (DTMF_CONTACTS, DTMF_CONTACTS + MAX_DTMF * DTMF_SIZE),
        (bank_bitmap(0), channel_addr(CH_PER_BANK) + CH_SIZE),
        (EE + 0x7518, EE + 0x751A), // boot screen, boot PIN on
        (PIN, PIN + 3),
        (EE + 0x7524, EE + 0x7538), // quick keys
        (BOOT_TEXT, BOOT_TEXT + 32),
        (VFO[0], VFO[1] + CH_SIZE),
        (ZONE_BITMAP, ZONE_DATA + MAX_ZONES * ZONE_RECORD),
        SETTINGS_AREA,
        (bank_bitmap(1), LIST_COUNTS + MAX_RX_LISTS), // channels 129-1024, contacts, the lists' counts
        (LISTS, LISTS + MAX_RX_LISTS * LIST_SIZE),
    ]
}

/// The last used channels (7.3.10), with their tag only: other firmware's settings start right after (7.7).
fn last_used(b: &[u8]) -> Option<(usize, usize)> {
    b[LUCZ..].starts_with(b"LUCZ").then_some((LUCZ, LUCZ + 4 + 70))
}

/// Custom data (7.4): a tag, a version, then blocks of type, length and data, of types 1 to 5. The data of another type goes;
/// its header stays, so that the blocks after it are still found.
fn custom_data(b: &[u8]) -> Vec<(usize, usize)> {
    const TAG: [u8; 8] = [0x4F, 0x70, 0x65, 0x6E, 0x47, 0x44, 0x37, 0x37];
    const MAX: usize = 0x10000;
    if !b[FL..].starts_with(&TAG) {
        return Vec::new();
    }
    let word = |at: usize| u32::from_le_bytes([b[FL + at], b[FL + at + 1], b[FL + at + 2], b[FL + at + 3]]);
    let (mut at, mut from, mut out) = (12, FL, Vec::new());
    while at + 8 <= MAX {
        let (kind, len) = (word(at), word(at + 4) as usize);
        if kind == u32::MAX || len == 0 || len > MAX - at - 8 {
            break;
        }
        if !(1..=5).contains(&kind) {
            out.push((from, FL + at + 8));
            from = FL + at + 8 + len;
        }
        at += 8 + len;
    }
    out.push((from, FL + at));
    out
}

/// The DMR ID database (7.5): its header and records. Format n has its second area where the voice prompts are. A header this
/// editor can't read leaves both areas as they are; one that counts more than the largest radio holds is no database.
fn database(b: &[u8]) -> Vec<(usize, usize)> {
    const SPACE_END: usize = 0x212_0000;
    if iddb::unreadable(b) {
        return vec![(AREA1, AREA1 + AREA1_SIZE), (AREA2, b.len())];
    }
    let Some(h) = iddb::read_header(b) else { return Vec::new() };
    let (first, rest) = if h.format == b'C' {
        (h.size.min(AREA1_SIZE), h.size.saturating_sub(AREA1_SIZE))
    } else {
        let (count, room) = (h.count as usize, (AREA1_SIZE - HEADER) / h.rec);
        (HEADER + count.min(room) * h.rec, count.saturating_sub(room) * h.rec)
    };
    let second = if h.format == b'n' { FL + 0x8F400 } else { AREA2 };
    if second + rest > SPACE_END {
        return Vec::new();
    }
    vec![(AREA1, AREA1 + first), (second, second + rest)]
}

/// Zeros after the last of at most `max` numbers of a record: the first that is 0 or above `top` ends them.
fn end_numbers(r: &mut [u8], max: usize, top: u16) {
    let n = (0..max).take_while(|&i| (1..=top).contains(&u16le(r, 16 + 2 * i))).count();
    r[16 + 2 * n..].fill(0);
}

/// The records that `decode` leaves out, and what follows the end of the others.
fn clear_slots(b: &mut [u8]) {
    for n in 1..=MAX_CHANNELS {
        let (a, i) = (channel_addr(n), (n - 1) % CH_PER_BANK);
        let in_use = b[bank_bitmap((n - 1) / CH_PER_BANK) + i / 8] & (1 << (i % 8)) != 0;
        if !in_use || decode_channel(n as u16, &b[a..a + CH_SIZE]).is_none() {
            b[a..a + CH_SIZE].fill(0xFF);
        }
    }
    // an unused zone as an empty codeplug has it, so the table still reads as its layout
    let per = zone_layout(b);
    let size = 16 + 2 * per;
    for slot in 0..MAX_ZONES {
        let (a, bit) = (ZONE_DATA + slot * size, 1u8 << (slot % 8));
        if b[ZONE_BITMAP + slot / 8] & bit != 0 && !matches!(b[a], 0x00 | 0xFF) {
            end_numbers(&mut b[a..a + size], per, u16::MAX);
        } else {
            // one marked in use without a zone too: a blank record there would count as a bad one
            b[ZONE_BITMAP + slot / 8] &= !bit;
            b[a..a + size].fill(if per == 80 { 0 } else { 0xFF });
        }
    }
    b[ZONE_DATA + MAX_ZONES * size..ZONE_DATA + MAX_ZONES * ZONE_RECORD].fill(0xFF);
    b[ZONE_BITMAP + MAX_ZONES / 8] &= (1 << (MAX_ZONES % 8)) - 1;
    b[ZONE_BITMAP + MAX_ZONES / 8 + 1..ZONE_DATA].fill(0);
    for r in &mut b[CONTACTS..].as_chunks_mut::<CONTACT_SIZE>().0[..MAX_CONTACTS] {
        if decode_contact(1, r).is_none() {
            r.fill(0xFF);
        }
    }
    for i in 0..MAX_RX_LISTS {
        let (a, count) = (LISTS + i * LIST_SIZE, b[LIST_COUNTS + i]);
        if matches!(count, 0 | 0xFF) {
            b[a..a + LIST_SIZE].fill(0xFF);
        } else {
            end_numbers(&mut b[a..a + LIST_SIZE], usize::from(count - 1).min(32), MAX_CONTACTS as u16);
        }
    }
    for r in &mut b[DTMF_CONTACTS..].as_chunks_mut::<DTMF_SIZE>().0[..MAX_DTMF] {
        let end = decode_dtmf(1, r).map_or(0, |d| 16 + d.code.len());
        r[end..].fill(0xFF);
    }
    for r in &mut b[APRS_BASE..].as_chunks_mut::<APRS_SIZE>().0[..MAX_APRS] {
        if decode_aprs(1, r).is_none() {
            r.fill(0xFF);
        }
    }
    for a in VFO {
        if decode_channel(0, &b[a..a + CH_SIZE]).is_none() {
            b[a..a + CH_SIZE].fill(0xFF);
        }
    }
}

/// The programming password (7.3.2), the DTMF kill and wake codes (7.3.9) and the boot PIN (7.2), which RadioFoundry and this
/// editor don't use. The PIN is turned off too, or the firmware that set it would ask for an empty one.
fn clear_passwords(b: &mut [u8]) {
    b[GENERAL + 0x20..GENERAL + GENERAL_SIZE].fill(0xFF);
    b[EE + 0x1408..EE + 0x1428].fill(0xFF);
    if b[PIN..PIN + 3] != [0xFF; 3] {
        b[PIN..PIN + 3].fill(0xFF);
        b[PIN_ON] &= !1;
    }
}

/// Erases all of it in a whole image. The codeplug reads the same afterwards.
pub fn clear(b: &mut [u8]) {
    let mut keep = fields().to_vec();
    keep.extend(last_used(b));
    keep.extend(custom_data(b));
    keep.extend(database(b));
    keep.sort_unstable();
    let (mut at, len) = (0, b.len());
    for (from, to) in keep {
        if from > at {
            b[at..from.min(len)].fill(0xFF);
        }
        at = at.max(to).min(len);
    }
    b[at..].fill(0xFF);
    clear_slots(b);
    clear_passwords(b);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kv::{self, Entry, KV_ADDR, KV_SIZE};
    use crate::{Codeplug, Image};

    const LEFT: [u8; 16] = *b"\xA1\xB2\xC3\xD4LEFT-BEHIND!";

    fn holds(b: &[u8]) -> Option<usize> {
        b.windows(LEFT.len()).position(|w| w == LEFT)
    }

    /// A codeplug with a record of every kind and a settings area.
    fn codeplug() -> Image {
        let mut cp = Codeplug::decode(&Image::blank());
        cp.general.radio_name = "Q1ABC".into();
        cp.general.dmr_id = 9_990_001;
        for n in [1, 2, 200] {
            let mut c = Channel::new(n, 146_520_000, 146_520_000);
            c.name = format!("Channel {n}");
            cp.channels.push(c);
        }
        cp.vfo[0] = Some(cp.channels[0].clone());
        cp.contacts.push(Contact { number: 1, name: "Local".into(), id: 9, call_type: CallType::Group, timeslot: 0 });
        cp.rx_lists.push(RxList { number: 1, name: "List".into(), contacts: vec![1] });
        cp.zones.push(Zone { slot: 0, name: "Home".into(), channels: vec![1, 200], last: 0 });
        cp.dtmf_contacts.push(DtmfContact { number: 1, name: "Gate".into(), code: "123".into() });
        let mut img = cp.encode(&Image::blank());
        let area = kv::encode_area(&[Entry { key: 1, value: vec![6, 0, 0, 0] }], None).unwrap();
        img.bytes_mut()[KV_ADDR..KV_ADDR + KV_SIZE].copy_from_slice(&area);
        img
    }

    fn cleared(img: &Image) -> Image {
        let mut out = img.clone();
        clear(out.bytes_mut());
        out
    }

    #[test]
    fn a_codeplug_with_nothing_left_in_it_stays_as_it_is() {
        for img in [codeplug(), Image::blank()] {
            assert!(cleared(&img).bytes() == img.bytes());
        }
    }

    #[test]
    fn what_was_left_where_the_codeplug_has_nothing_goes() {
        let clean = codeplug();
        // gaps, then slots that are not in use, then where the last used channels go, without their tag
        for a in [
            0x0000, 0x0108, 0x1000, 0x1480, 0x1790, 0x2F00, 0x5390, 0x5800, 0x5FC0, 0x6060, 0x7560, 0x7600, 0x8019, 0xAEF0, 0xC000, 0xF000,
            0x10000, 0x1B000, 0x20000, 0x31000, 0x50000, 0x90000, 0x9B000, 0xAD66C, 0xAEE60, 0x110000, 0x11FFF0, // gaps
            0x5000, 0xA0000, 0xA8000, 0xAE000, 0x1700, 0xA000, 0x75E0, 0x36F0, // slots
            0x6000, 0x604B,
        ] {
            let mut img = clean.clone();
            img.bytes_mut()[a..a + LEFT.len()].copy_from_slice(&LEFT);
            assert!(cleared(&img).bytes() == clean.bytes(), "{a:#x}");
        }
    }

    #[test]
    fn nothing_stays_after_the_end_of_a_zone_a_list_or_a_code() {
        let clean = codeplug();
        let mut img = clean.clone();
        let b = img.bytes_mut();
        for a in [ZONE_DATA + 16 + 6, LISTS + 16 + 4] {
            b[a..a + LEFT.len()].copy_from_slice(&LEFT);
        }
        b[DTMF_CONTACTS + 20..DTMF_CONTACTS + 32].copy_from_slice(&LEFT[..12]);
        // a zone and a list slot marked in use: one erased, the other ended by a number that is no contact
        b[ZONE_BITMAP] |= 2;
        b[ZONE_DATA + ZONE_RECORD..ZONE_DATA + 2 * ZONE_RECORD].fill(0xFF);
        b[LIST_COUNTS + 1] = 33;
        b[LISTS + LIST_SIZE..LISTS + LIST_SIZE + 4].copy_from_slice(b"Two\0");
        b[LISTS + LIST_SIZE + 16..LISTS + LIST_SIZE + 20].copy_from_slice(&[1, 0, 0xFF, 0xFF]);
        b[LISTS + LIST_SIZE + 20..LISTS + LIST_SIZE + 36].copy_from_slice(&LEFT);
        let was = Codeplug::decode(&img);
        let out = cleared(&img);
        assert_eq!(holds(out.bytes()), None);
        assert!(out.bytes()[DTMF_CONTACTS + 19..DTMF_CONTACTS + 32].iter().all(|&v| v == 0xFF));
        assert_eq!(out.bytes()[ZONE_BITMAP] & 3, 1, "a slot without a zone isn't marked in use");
        assert_eq!(was.rx_lists[1].contacts, [1]);
        assert!(Codeplug::decode(&out) == was);
    }

    #[test]
    fn a_zone_table_of_16_channels_keeps_its_layout() {
        let mut img = codeplug();
        let b = img.bytes_mut();
        b[ZONE_BITMAP..ZONE_DATA].fill(0);
        b[ZONE_BITMAP] = 0b101;
        b[ZONE_DATA..ZONE_DATA + MAX_ZONES * ZONE_RECORD].fill(0xFF);
        for (slot, name) in [(0, b"First\xFF"), (1, b"GoneXY"), (2, b"Third\xFF")] {
            let r = &mut b[ZONE_DATA + slot * 48..][..48];
            r[..6].copy_from_slice(name);
            r[16..20].copy_from_slice(&[1, 0, 0, 0]);
        }
        b[0xA000..0xA010].copy_from_slice(&LEFT);
        let was = Codeplug::decode(&img);
        assert_eq!(was.zones.iter().map(|z| z.name.as_str()).collect::<Vec<_>>(), ["First", "Third"]);
        let out = cleared(&img);
        assert_eq!((zone_layout(out.bytes()), holds(out.bytes())), (16, None));
        assert!(Codeplug::decode(&out) == was && !out.bytes().windows(6).any(|w| w == b"GoneXY"));
    }

    #[test]
    fn the_last_used_channels_stay_and_other_settings_after_them_go() {
        let mut img = codeplug();
        let b = img.bytes_mut();
        b[LUCZ..LUCZ + 4].copy_from_slice(b"LUCZ");
        b[LUCZ + 4..LUCZ + 74].fill(2);
        b[LUCZ + 74..LUCZ + 90].copy_from_slice(&LEFT);
        let out = cleared(&img);
        assert_eq!((out.bytes()[LUCZ..LUCZ + 74] == img.bytes()[LUCZ..LUCZ + 74], holds(out.bytes())), (true, None));
        assert_eq!(Codeplug::decode(&out).zones[0].last, 2);
    }

    #[test]
    fn custom_data_stays_but_for_a_block_of_no_known_type() {
        let mut img = codeplug();
        let b = &mut img.bytes_mut()[FL..];
        b[..12].copy_from_slice(&[0x4F, 0x70, 0x65, 0x6E, 0x47, 0x44, 0x37, 0x37, 1, 0, 0, 0]);
        b[12..20].copy_from_slice(&[9, 0, 0, 0, 16, 0, 0, 0]);
        b[20..36].copy_from_slice(&LEFT);
        b[36..48].copy_from_slice(&[2, 0, 0, 0, 4, 0, 0, 0, 1, 2, 3, 4]);
        b[48..64].copy_from_slice(&LEFT); // its length would reach past the end: no block
        let out = cleared(&img);
        assert_eq!(holds(out.bytes()), None);
        assert_eq!(out.bytes()[FL..FL + 20], img.bytes()[FL..FL + 20]);
        assert_eq!(out.bytes()[FL + 20..FL + 36], [0xFF; 16]);
        assert_eq!(out.bytes()[FL + 36..FL + 48], img.bytes()[FL + 36..FL + 48]);
    }

    #[test]
    fn other_firmwares_passwords_go_and_its_pin_is_turned_off() {
        let mut img = codeplug();
        let b = img.bytes_mut();
        b[0x7518..0x751F].copy_from_slice(&[1, 0x03, 0xFF, 0xFF, 0x12, 0x34, 0xFF]);
        b[0x0100..0x0108].copy_from_slice(b"12345678");
        b[0x1400..0x1478].fill(5);
        let was = img.clone();
        let out = cleared(&img);
        let o = out.bytes();
        assert_eq!(o[0x7518..0x751F], [1, 0x02, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!((&o[0x0100..0x0108], &o[0x1408..0x1428]), (&[0xFF; 8][..], &[0xFF; 32][..]));
        assert_eq!((&o[0x1400..0x1408], &o[0x1428..0x1478]), (&[5; 8][..], &[5; 80][..]), "the other DTMF settings");
        assert!(Codeplug::decode(&out) == Codeplug::decode(&was));
        // no PIN: whether it is asked for stays as it was
        img.bytes_mut()[0x7519..0x751F].copy_from_slice(&[0x03, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(cleared(&img).bytes()[0x7519], 0x03);
    }

    #[test]
    fn an_id_database_stays_whole_and_what_lies_past_it_goes() {
        for (format, count) in [(b'N', 100), (b'N', 60_000), (b'C', 100), (b'C', 60_000), (b'n', 100), (b'n', 40_000)] {
            let mut img = codeplug();
            let recs: Vec<_> = (0..count).map(|i| iddb::Record { id: 1_000_001 + i, text: format!("N{}CALL", (i * 7919) % 99_991) }).collect();
            iddb::write(&mut img, &recs, iddb::Options { format: format.to_ascii_uppercase(), ..Default::default() }).unwrap();
            let end = iddb::extent(img.bytes());
            let mut kept = vec![(AREA1, end.min(AREA1 + AREA1_SIZE)), (AREA2, end.max(AREA2))];
            if format == b'n' {
                img.bytes_mut()[AREA1 + 2] = b'n';
                // its second area is where the voice prompts go
                let len = end.saturating_sub(AREA2);
                img.bytes_mut().copy_within(AREA2..AREA2 + len, FL + 0x8F400);
                kept[1] = (FL + 0x8F400, FL + 0x8F400 + len);
            }
            img.ensure(end + 0x1000);
            let len = img.len();
            img.bytes_mut()[len - 16..].copy_from_slice(&LEFT);
            let out = cleared(&img);
            for (a, b) in kept {
                assert!(out.bytes()[a..b] == img.bytes()[a..b], "{} {count} {a:#x}", char::from(format));
            }
            assert_eq!(holds(out.bytes()), None);
            assert!(iddb::read(out.bytes()) == iddb::read(img.bytes()));
        }
        // a header that can't be read may still be one: both areas stay as they are
        let mut img = codeplug();
        img.bytes_mut()[AREA1..AREA1 + 4].copy_from_slice(&[0x49, 0x64, 0x5A, 0x01]);
        img.bytes_mut()[AREA2..AREA2 + 16].copy_from_slice(&LEFT);
        assert!(cleared(&img).bytes() == img.bytes());
        // so does a plain text database, of any letter
        for &letter in b"-C" {
            let mut img = codeplug();
            img.bytes_mut()[AREA1..AREA1 + 12].copy_from_slice(&[0x49, 0x64, letter, 0x4A + 20, 0, 0, 0, 0, 10, 0, 0, 0]);
            img.bytes_mut()[AREA1 + 12..AREA1 + 212].fill(0x37);
            let whole = img.clone();
            img.bytes_mut()[AREA1 + 212..AREA1 + 228].copy_from_slice(&LEFT);
            assert!(cleared(&img).bytes() == whole.bytes());
        }
        // one that counts more than any radio holds is none
        img.bytes_mut()[AREA1..AREA1 + 12].copy_from_slice(&[0x49, 0x64, b'N', 0x4A + 15, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0x7F]);
        assert_eq!(holds(cleared(&img).bytes()), None);
    }

    /// Whatever the bytes are: nothing the editor shows is touched, and a second time finds nothing.
    #[test]
    fn any_image_reads_the_same_afterwards() {
        let mut seed = 20_261_226u32;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 8) as usize % n
        };
        let start = codeplug();
        for round in 0..150 {
            let mut img = if round % 3 == 0 { Image::blank() } else { start.clone() };
            let b = img.bytes_mut();
            for _ in 0..40 + rnd(400) {
                // where records are, and anywhere
                let at = match rnd(9) {
                    0 => bank_bitmap(rnd(8)) + rnd(16),
                    1 => channel_addr(1 + rnd(300)) + rnd(CH_SIZE),
                    2 => ZONE_BITMAP + rnd(16),
                    3 => ZONE_DATA + rnd(3 * ZONE_RECORD),
                    4 => CONTACTS + rnd(8 * CONTACT_SIZE),
                    5 => LIST_COUNTS + rnd(4),
                    6 => LISTS + rnd(4 * LIST_SIZE),
                    7 => [APRS_BASE, DTMF_CONTACTS, VFO[0], LUCZ, GENERAL][rnd(5)] + rnd(120),
                    _ => rnd(b.len()),
                };
                b[at] = [0x00, 0x01, 0x03, 0x41, 0x7F, 0xFF, rnd(256) as u8][rnd(7)];
            }
            let out = cleared(&img);
            assert!(Codeplug::decode(&out) == Codeplug::decode(&img), "round {round}");
            assert!(cleared(&out).bytes() == out.bytes(), "round {round}: once is enough");
        }
    }
}
