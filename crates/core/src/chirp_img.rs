// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux
//
// A CHIRP image file (.img) of a Baofeng UV-5R into the codeplug: a radio's memory, then a footer that names the radio.
// The layout is RadioFoundry's `docs/spec/hardware-uv5r-chirp-image.md` (learned there from one image and the CSV CHIRP
// wrote from it, never from CHIRP's source); only the channel memories and their names are read. Other radios' images
// are refused by name. Ported from RadioFoundry's `site/static/js/codeplug/chirp_img.js`, which fills the codeplug
// through the same row import as a CSV.

use crate::chirp::{import_rows, Note, Report, Row};
use crate::fields::DCS;
use crate::model::Codeplug;

/// "chirp", 0xEE, "img", 0.
const MARK: [u8; 10] = [0x63, 0x68, 0x69, 0x72, 0x70, 0xEE, 0x69, 0x6D, 0x67, 0x00];
/// Where the UV-5R's footer starts: the end of its memory.
const MEM: usize = 0x194A;
const CHANNELS: usize = 128;

/// The offset of the footer marker, searched from the end of the file.
fn footer_at(b: &[u8]) -> Option<usize> {
    (0..b.len().checked_sub(MARK.len() - 1)?)
        .rev()
        .find(|&i| b[i..i + MARK.len()] == MARK)
}

/// Whether the bytes carry a CHIRP image footer.
pub fn is_chirp_img(b: &[u8]) -> bool {
    footer_at(b).is_some()
}

/// Base64 text (padding optional, anything else skipped) as bytes; `None` for a length no base64 has.
fn base64(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for &c in text {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    (bits < 6).then_some(out)
}

/// The radio the footer names: (model, vendor, class).
fn footer(b: &[u8], at: usize) -> Result<(String, String, String), String> {
    let unreadable = || "That file looks like a CHIRP image, but the part that names its radio can't be read.".to_string();
    let json = base64(b.get(at + MARK.len() + 1..).unwrap_or(&[])).ok_or_else(unreadable)?;
    let json = String::from_utf8_lossy(&json);
    let json = json.trim();
    if !(json.starts_with('{') && json.ends_with('}')) {
        return Err(unreadable());
    }
    let text = |k: &str| json_str(json, k);
    Ok((text("model"), text("vendor"), text("rclass")))
}

/// The string value of a key in a flat JSON object (`""` when it is missing or not a string); `\"` and `\\` are read.
fn json_str(json: &str, key: &str) -> String {
    let pat = format!("\"{key}\"");
    let Some(i) = json.find(&pat) else { return String::new() };
    let rest = json[i + pat.len()..].trim_start();
    let Some(rest) = rest.strip_prefix(':').map(str::trim_start).and_then(|r| r.strip_prefix('"')) else {
        return String::new();
    };
    let (mut out, mut chars) = (String::new(), rest.chars());
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out
}

/// A frequency in Hz from four BCD bytes, 10 Hz units, low digits first; `None` for a byte that is no digit pair.
fn bcd(b: &[u8]) -> Option<u64> {
    let mut hz = 0u64;
    for &x in b.iter().rev() {
        let (hi, lo) = (x >> 4, x & 15);
        if hi > 9 || lo > 9 {
            return None;
        }
        hz = hz * 100 + u64::from(hi * 10 + lo);
    }
    Some(hz * 10)
}

/// A tone word as tone text; `None` for one the radio can't use.
fn tone(v: u16) -> Option<String> {
    match v {
        0 | 0xFFFF => Some(String::new()),
        600..=3000 => Some(format!("{:.1}", f64::from(v) / 10.0)),
        1..=104 => Some(format!("D{:03}N", DCS[usize::from(v) - 1])),
        _ => None,
    }
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from(b[o]) | (u16::from(b[o + 1]) << 8)
}

/// Replaces the codeplug's channels and zones with the image's channels, as a CHIRP CSV import does.
pub fn import_chirp_img(cp: &mut Codeplug, bytes: &[u8], zone_name: &str) -> Result<Report, String> {
    let at = footer_at(bytes).ok_or("That file is not a CHIRP image.")?;
    let (model, vendor, class) = footer(bytes, at)?;
    if model != "UV-5R" {
        let who = [vendor, model].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
        return Err(format!(
            "That file is an image for {}. Only the Baofeng UV-5R's CHIRP image can be read; for another radio, export its channels from CHIRP as a CSV file.",
            if who.is_empty() { "?" } else { &who }
        ));
    }
    if class != "BaofengUV5RGeneric" {
        return Err(format!(
            "That file names the {model}, but CHIRP saved it as another kind of radio ({}), whose layout can't be read yet. Export its channels from CHIRP as a CSV file.",
            if class.is_empty() { "?" } else { &class }
        ));
    }
    if at != MEM {
        return Err(format!(
            "That file names the {model}, but it isn't the size of that radio's image: it may be cut short. Save the image from CHIRP again."
        ));
    }
    let mut notes: Vec<(Note, usize)> = Vec::new();
    let mut note = |n: Note| match notes.iter_mut().find(|(k, _)| *k == n) {
        Some((_, c)) => *c += 1,
        None => notes.push((n, 1)),
    };
    let mut rows: Vec<Row> = Vec::new();
    for n in 0..CHANNELS {
        let o = 8 + 16 * n;
        let (rx, tx) = (bcd(&bytes[o..o + 4]), bcd(&bytes[o + 4..o + 8]));
        let Some(rx) = rx.filter(|&r| r != 0) else {
            if bytes[o] != 0xFF {
                note(Note::BadFrequency);
            }
            continue;
        };
        let (a, b) = (tone(u16le(bytes, o + 8)), tone(u16le(bytes, o + 10)));
        let name: String = bytes[0x1008 + 16 * n..0x1008 + 16 * n + 16]
            .iter()
            .take_while(|&&c| c != 0xFF && c != 0)
            .map(|&c| char::from(c))
            .collect();
        let (flags, f3) = (bytes[o + 14], bytes[o + 15]);
        // TX all 0xFF: transmit off, read as CHIRP's duplex "off" (receive only), never as simplex
        let tx_off = bytes[o + 4..o + 8].iter().all(|&x| x == 0xFF);
        let mhz = |hz: u64| format!("{:.6}", hz as f64 / 1e6);
        let row: Row = [
            ("name", name),
            ("frequency", mhz(rx)),
            ("duplex", if tx_off { "off" } else if tx == Some(rx) { "" } else { "split" }.to_string()),
            ("offset", tx.map_or(String::new(), mhz)),
            ("mode", if f3 & 0x40 != 0 { "FM" } else { "NFM" }.to_string()),
            ("skip", if f3 & 0x04 != 0 { "" } else { "S" }.to_string()),
            ("power", if flags & 1 != 0 { "1.0W" } else { "4.0W" }.to_string()),
            ("_rx", a.clone().unwrap_or_default()),
            ("_tx", b.clone().unwrap_or_default()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        rows.push(row);
        if a.is_none() || b.is_none() {
            note(Note::BadTone);
        }
    }
    import_rows(cp, &rows, zone_name, notes)
}
