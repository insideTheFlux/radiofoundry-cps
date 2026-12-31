// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux
//
// Codeplug tables as CSV (RFC 4180), the format of RadioFoundry's web editor (`site/static/js/codeplug/csv.js`): one
// file per table, a header row of fixed English names, references by name (a channel's contact, a zone's channels).
// Import matches rows to the records already there by number, then by name; records missing from the file are removed
// and their references cleared. A file may hold only some columns: the others keep their values.

use crate::fields::parse_tone;
use crate::model::Codeplug;
use crate::records::{
    valid_dtmf, Aprs, CallType, Channel, Contact, DtmfContact, Mode, RxList, Zone, APRS_COMMENT_MAX, APRS_NAME_MAX,
    MAX_APRS, MAX_CHANNELS, MAX_CONTACTS, MAX_DTMF, MAX_RX_LISTS,
};

// --- RFC 4180 ---

/// Whether text GBK reads is Chinese: at least half of its two-byte characters are punctuation or GB2312's first level,
/// the common ones. Two accented small letters in a row ("Estação") and one before a plain letter ("Zürich") read as
/// rare characters. Two accented capitals ("ESTAÇÃO") read as a common one, so a character that could be those, alone in
/// a word of plain letters, isn't counted as common.
fn is_chinese(bytes: &[u8]) -> bool {
    let capital = |b: u8| (0xC0..=0xDF).contains(&b) && b != 0xD7; // or ß, which has no capital
    let (mut common, mut all) = (0usize, 0usize);
    let mut i = 0;
    while i + 1 < bytes.len() {
        let lead = bytes[i];
        if lead <= 0x80 {
            i += 1;
            continue;
        }
        let before = if i > 0 { bytes[i - 1] } else { 0 };
        let next = bytes[i + 1];
        let after = bytes.get(i + 2).copied().unwrap_or(0);
        i += 2;
        all += 1;
        if capital(lead)
            && capital(next)
            && before < 0x80
            && after < 0x80
            && (before.is_ascii_alphabetic() || after.is_ascii_alphabetic())
        {
            continue;
        }
        if ((0xA1..=0xA9).contains(&lead) || (0xB0..=0xD7).contains(&lead)) && next >= 0xA1 {
            common += 1;
        }
    }
    common * 2 >= all
}

/// A CSV file's text. UTF-8 when the file is valid UTF-8, starts with its byte order mark (which is dropped), or most of
/// what isn't ASCII is valid UTF-8 (a program can cut a long name in the middle of a character); else what a spreadsheet
/// saves in the system's code page: GBK (Chinese) or Windows-1252 (Western). The same rules as the web editor's
/// `decodeText`.
pub fn decode_text(bytes: &[u8]) -> String {
    let text = encoding_rs::UTF_8.decode_with_bom_removal(bytes).0;
    // valid as a whole: a replacement character in it is one the file holds, not a byte that could not be read
    if std::str::from_utf8(bytes).is_ok() || bytes.starts_with(b"\xEF\xBB\xBF") {
        return text.into_owned();
    }
    let bad = text.chars().filter(|&c| c == '\u{FFFD}').count();
    let good = text.chars().filter(|&c| c > '\u{7F}' && c != '\u{FFFD}').count();
    if good > 2 * bad {
        return text.into_owned();
    }
    if let Some(s) = encoding_rs::GBK.decode_without_bom_handling_and_without_replacement(bytes) {
        if is_chinese(bytes) {
            return s.into_owned();
        }
    }
    // Windows-1252 text hardly ever holds valid UTF-8 characters
    if good >= bad {
        return text.into_owned();
    }
    encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned()
}

/// Rows of fields. The delimiter is the first of `,` `;` or tab found outside quotes in the first line (Excel writes `;`
/// in locales with a decimal comma). A leading byte order mark is dropped; blank lines are skipped.
pub fn parse(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let delim = sniff(text);
    let (mut rows, mut row, mut field) = (Vec::new(), Vec::new(), String::new());
    let (mut quoted, mut any) = (false, false);
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let end_row =
        |rows: &mut Vec<Vec<String>>, row: &mut Vec<String>, field: &mut String, any: &mut bool| {
            row.push(std::mem::take(field));
            if row.len() > 1 || !row[0].is_empty() || *any {
                rows.push(std::mem::take(row));
            } else {
                row.clear();
            }
            *any = false;
        };
    while i < chars.len() {
        let c = chars[i];
        if quoted {
            if c == '"' {
                if chars.get(i + 1) == Some(&'"') {
                    field.push('"');
                    i += 1;
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
            any = true;
        } else if c == delim {
            row.push(std::mem::take(&mut field));
        } else if c == '\r' || c == '\n' {
            if c == '\r' && chars.get(i + 1) == Some(&'\n') {
                i += 1;
            }
            end_row(&mut rows, &mut row, &mut field, &mut any);
        } else {
            field.push(c);
        }
        i += 1;
    }
    if !field.is_empty() || !row.is_empty() || any {
        end_row(&mut rows, &mut row, &mut field, &mut any);
    }
    rows
}

fn sniff(text: &str) -> char {
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' | ';' | '\t' if !quoted => return c,
            '\n' | '\r' if !quoted => break,
            _ => {}
        }
    }
    ','
}

pub fn stringify(rows: &[Vec<String>]) -> String {
    let cell = |s: &str| -> String {
        let needs = s.contains(['"', ',', '\r', '\n'])
            || s.starts_with(char::is_whitespace)
            || s.ends_with(char::is_whitespace);
        if needs {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let mut out = String::new();
    for r in rows {
        out.push_str(&r.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    out
}

// --- Values ---

/// A cell that does not hold what its column needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bad(pub String);

fn bad<T>(m: impl Into<String>) -> Result<T, Bad> {
    Err(Bad(m.into()))
}

fn as_bool(s: &str) -> Result<bool, Bad> {
    match s.trim().to_lowercase().as_str() {
        "yes" | "y" | "true" | "1" | "on" | "x" => Ok(true),
        "no" | "n" | "false" | "0" | "off" | "" => Ok(false),
        _ => bad("not yes or no"),
    }
}

fn yes_no(v: bool) -> String {
    if v { "Yes" } else { "No" }.into()
}

fn as_int(s: &str, lo: i64, hi: i64, blank: Option<i64>) -> Result<i64, Bad> {
    let s = s.trim();
    if s.is_empty() {
        if let Some(b) = blank {
            return Ok(b);
        }
    }
    match s.parse::<i64>() {
        Ok(n) if (lo..=hi).contains(&n) => Ok(n),
        _ => bad(format!("not a whole number from {lo} to {hi}")),
    }
}

fn as_num(s: &str, lo: f64, hi: f64) -> Result<f64, Bad> {
    let s = s.trim().replace(',', ".");
    if s.is_empty() {
        return Ok(0.0);
    }
    match s.parse::<f64>() {
        Ok(n) if n.is_finite() && (lo..=hi).contains(&n) => Ok(n),
        _ => bad(format!("not a number from {lo} to {hi}")),
    }
}

fn as_name(s: &str, max: usize, required: bool) -> Result<String, Bad> {
    let s = s.trim();
    if required && s.is_empty() {
        return bad("no name");
    }
    if s.chars().count() > max {
        return bad(format!("longer than {max} characters"));
    }
    Ok(s.to_string())
}

/// "446.00625" or "446006250" (Hz) to Hz on the 10 Hz grid; `None` if it isn't a frequency below 1 GHz.
pub fn parse_freq(text: &str) -> Option<u64> {
    let s = text.trim();
    let (whole, frac) = s.split_once('.').map_or((s, None), |(w, f)| (w, Some(f)));
    if whole.is_empty()
        || !whole.chars().all(|c| c.is_ascii_digit())
        || frac.is_some_and(|f| f.is_empty() || !f.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let n: f64 = s.parse().ok()?;
    crate::freqs::on_grid(if n < 1e4 { n * 1e5 } else { n / 10.0 })
}

/// MHz as the web editor writes it: five decimals with up to two trailing zeros dropped.
pub fn mhz(hz: u64) -> String {
    let s = format!("{:.5}", hz as f64 / 1e6);
    if let Some(t) = s.strip_suffix("00") {
        t.to_string()
    } else if let Some(t) = s.strip_suffix('0') {
        t.to_string()
    } else {
        s
    }
}

fn as_freq(s: &str, blank: Option<u64>) -> Result<u64, Bad> {
    if s.trim().is_empty() {
        if let Some(b) = blank {
            return Ok(b);
        }
    }
    parse_freq(&s.trim().replace(',', ".")).ok_or_else(|| Bad("not a frequency".into()))
}

fn as_tone(s: &str) -> Result<String, Bad> {
    parse_tone(&s.trim().replace(',', ".")).ok_or_else(|| Bad("not a CTCSS or DCS tone".into()))
}

fn as_id(s: &str) -> Result<u32, Bad> {
    let s = s.trim();
    if s.is_empty() || s == "0" {
        return Ok(0);
    }
    match s.parse::<u32>() {
        Ok(n) if (1..=0xFF_FFFF).contains(&n) => Ok(n),
        _ => bad("not an ID from 1 to 16777215"),
    }
}

const POWER_NAMES: [(u8, &str); 6] = [
    (0, "Default"),
    (1, "Min"),
    (3, "Low"),
    (6, "Mid"),
    (9, "High"),
    (10, "Max"),
];

fn power_text(n: u8) -> String {
    POWER_NAMES
        .iter()
        .find(|(v, _)| *v == n)
        .map_or_else(|| n.to_string(), |(_, s)| (*s).to_string())
}

fn as_power(s: &str) -> Result<u8, Bad> {
    let v = s.trim().to_lowercase();
    if v.is_empty() {
        return Ok(0);
    }
    if let Some((n, _)) = POWER_NAMES.iter().find(|(_, w)| w.to_lowercase() == v) {
        return Ok(*n);
    }
    match v.parse::<u8>() {
        Ok(n) if n <= 10 => Ok(n),
        _ => bad("not a power: Default, Min, Low, Mid, High, Max or 0 to 10"),
    }
}

fn coord_text(x: f64) -> String {
    if x == 0.0 {
        return String::new();
    }
    let s = format!("{x:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// --- References by name ---

const SEP: char = '|';

/// A record's name in a file: its name, or "#n" when the name can't stand for it (another record has it, or it holds
/// the member list separator, or looks like "#n" itself).
fn ref_text(number: u16, name: &str, same_name: usize) -> String {
    let like_number = name
        .trim()
        .strip_prefix('#')
        .is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit()));
    if !name.contains(SEP) && !like_number && same_name == 1 {
        name.to_string()
    } else {
        format!("#{number}")
    }
}

fn find_ref(text: &str, pool: &[(u16, String)]) -> Result<Option<u16>, Bad> {
    let s = text.trim();
    if s.is_empty() {
        return Ok(None);
    }
    if let Some(n) = s.strip_prefix('#').and_then(|r| r.parse::<u16>().ok()) {
        return pool
            .iter()
            .find(|(m, _)| *m == n)
            .map(|(m, _)| Some(*m))
            .ok_or_else(|| Bad(format!("no record {s}")));
    }
    let exact: Vec<_> = pool.iter().filter(|(_, n)| n == s).collect();
    if exact.len() == 1 {
        return Ok(Some(exact[0].0));
    }
    let loose: Vec<_> = if exact.is_empty() {
        pool.iter()
            .filter(|(_, n)| n.to_lowercase() == s.to_lowercase())
            .collect()
    } else {
        exact
    };
    match loose.len() {
        1 => Ok(Some(loose[0].0)),
        0 => bad(format!("no record named {s}")),
        _ => bad(format!("more than one record named {s}")),
    }
}

fn pool_text(n: u16, name: &str, pool: &[(u16, String)]) -> String {
    ref_text(n, name, pool.iter().filter(|(_, x)| x == name).count())
}

fn refs_text(numbers: &[u16], pool: &[(u16, String)]) -> String {
    numbers
        .iter()
        .map(|n| {
            pool.iter()
                .find(|(m, _)| m == n)
                .map_or_else(|| format!("#{n}"), |(_, name)| pool_text(*n, name, pool))
        })
        .collect::<Vec<_>>()
        .join(&SEP.to_string())
}

fn find_refs(
    text: &str,
    pool: &[(u16, String)],
    max: usize,
    problems: &mut Vec<String>,
) -> Vec<u16> {
    let mut out = Vec::new();
    for part in text.split(SEP) {
        if part.trim().is_empty() {
            continue;
        }
        match find_ref(part, pool) {
            Ok(Some(n)) => out.push(n),
            Ok(None) => {}
            Err(e) => problems.push(e.0),
        }
    }
    if out.len() > max {
        problems.push(format!("{} members; the most is {max}", out.len()));
        out.truncate(max);
    }
    out
}

// --- Tables ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableKind {
    Contacts,
    RxLists,
    Dtmf,
    Aprs,
    Channels,
    Zones,
}

/// Import order: what a table refers to comes first.
pub const ORDER: [TableKind; 6] = [
    TableKind::Contacts,
    TableKind::RxLists,
    TableKind::Dtmf,
    TableKind::Aprs,
    TableKind::Channels,
    TableKind::Zones,
];

impl TableKind {
    pub fn file(self) -> &'static str {
        match self {
            TableKind::Contacts => "contacts.csv",
            TableKind::RxLists => "rx-group-lists.csv",
            TableKind::Dtmf => "dtmf-contacts.csv",
            TableKind::Aprs => "aprs.csv",
            TableKind::Channels => "channels.csv",
            TableKind::Zones => "zones.csv",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TableKind::Contacts => "Contacts",
            TableKind::RxLists => "RX group lists",
            TableKind::Dtmf => "DTMF contacts",
            TableKind::Aprs => "APRS configurations",
            TableKind::Channels => "Channels",
            TableKind::Zones => "Zones",
        }
    }

    fn required(self) -> &'static [&'static str] {
        match self {
            TableKind::Contacts => &["name", "id"],
            TableKind::RxLists => &["name", "contacts"],
            TableKind::Dtmf => &["name", "code"],
            TableKind::Aprs => &["name"],
            TableKind::Channels => &["name", "rxHz"],
            TableKind::Zones => &["name", "channels"],
        }
    }

    /// Columns the file may leave out or blank, but where a value that can't be read skips a new record: a channel
    /// of another mode (NXDN) must not become an FM channel (web editor, RadioFoundry #2093).
    fn strict(self) -> &'static [&'static str] {
        match self {
            TableKind::Channels => &["mode"],
            _ => &[],
        }
    }
}

struct Col {
    header: &'static str,
    aliases: &'static [&'static str],
    key: &'static str,
}

const fn col(header: &'static str, key: &'static str, aliases: &'static [&'static str]) -> Col {
    Col {
        header,
        aliases,
        key,
    }
}

const NUMBER: Col = col("Number", "number", &["No", "#", "Index"]);

const CONTACT_COLS: &[Col] = &[
    NUMBER,
    col("Name", "name", &["Contact Name", "Contact"]),
    col(
        "ID",
        "id",
        &["DMR ID", "Call ID", "Radio ID", "TG", "Talkgroup"],
    ),
    col("Call Type", "type", &["Type"]),
    col("Timeslot", "timeslot", &["TS", "Timeslot Override"]),
];
const LIST_COLS: &[Col] = &[
    NUMBER,
    col("Name", "name", &["Group List", "RX Group List"]),
    col("Contacts", "contacts", &["Members", "Talkgroups"]),
];
const DTMF_COLS: &[Col] = &[
    NUMBER,
    col("Name", "name", &[]),
    col("Code", "code", &["DTMF", "DTMF Code", "Number String"]),
];
const APRS_COLS: &[Col] = &[
    NUMBER,
    col("Name", "name", &[]),
    col("SSID", "ssid", &[]),
    col("Path 1", "path1", &["Path1"]),
    col("Path 2", "path2", &["Path2"]),
    col("Symbol Table", "symTable", &[]),
    col("Symbol", "symCode", &["Symbol Code"]),
    col("Comment", "comment", &[]),
    col("TX Frequency (MHz)", "txHz", &["TX Frequency", "Frequency"]),
    col("300 Baud", "baud300", &[]),
    col("Fixed Position", "useFixed", &["Use Fixed Position"]),
    col("Latitude", "lat", &[]),
    col("Longitude", "lon", &[]),
    col("QSY", "qsy", &[]),
    col("Silent", "silent", &[]),
    col("Ambiguity", "ambiguity", &["Position Ambiguity"]),
];
const ZONE_COLS: &[Col] = &[
    col("Name", "name", &["Zone Name", "Zone"]),
    col("Channels", "channels", &["Members", "Channel Members"]),
];
const CHANNEL_COLS: &[Col] = &[
    NUMBER,
    col("Name", "name", &["Channel Name", "Channel"]),
    col("Mode", "mode", &["Channel Mode", "Channel Type", "Type"]),
    col(
        "RX Frequency (MHz)",
        "rxHz",
        &["RX Frequency", "RX Freq", "Receive Frequency", "RX"],
    ),
    col(
        "TX Frequency (MHz)",
        "txHz",
        &["TX Frequency", "TX Freq", "Transmit Frequency", "TX"],
    ),
    col("Power", "power", &["TX Power"]),
    col("Timeout (s)", "tot", &["Timeout", "TOT"]),
    col("Bandwidth (kHz)", "bw", &["Bandwidth", "BW"]),
    col("RX Tone", "rxTone", &["RX CTCSS/DCS", "Decode", "RX CTCSS"]),
    col("TX Tone", "txTone", &["TX CTCSS/DCS", "Encode", "TX CTCSS"]),
    col("Squelch", "squelch", &[]),
    col("Color Code", "colorCode", &["CC", "Colour Code"]),
    col("Timeslot", "timeslot", &["TS", "Time Slot", "Slot"]),
    col("TX Contact", "contact", &["Contact"]),
    col("RX Group List", "rxList", &["Group List", "RX List"]),
    col("APRS", "aprs", &["APRS Configuration"]),
    col("DMR ID", "dmrId", &["Channel DMR ID"]),
    col("RX Only", "rxOnly", &[]),
    col("All Skip", "allSkip", &["Scan Skip"]),
    col("Zone Skip", "zoneSkip", &[]),
    col("VOX", "vox", &[]),
    col("Tone Burst", "toneBurst", &["1750 Hz"]),
    col("No Beep", "noBeep", &[]),
    col("No Eco", "noEco", &[]),
    col("DMO", "dmo", &[]),
    col("Accept Invalid CRC", "acceptBadCrc", &[]),
    col("Roaming", "roam", &[]),
    col("Talker Alias TS1", "aliasTs1", &[]),
    col("Talker Alias TS2", "aliasTs2", &[]),
    col("Use Location", "useLocation", &[]),
    col("Latitude", "lat", &[]),
    col("Longitude", "lon", &[]),
    col("SFR", "sfr", &[]),
    col("SFR A", "sfrA", &[]),
    col("SFR B", "sfrB", &[]),
];

fn columns(t: TableKind) -> &'static [Col] {
    match t {
        TableKind::Contacts => CONTACT_COLS,
        TableKind::RxLists => LIST_COLS,
        TableKind::Dtmf => DTMF_COLS,
        TableKind::Aprs => APRS_COLS,
        TableKind::Channels => CHANNEL_COLS,
        TableKind::Zones => ZONE_COLS,
    }
}

fn pool_contacts(cp: &Codeplug) -> Vec<(u16, String)> {
    cp.contacts
        .iter()
        .map(|c| (c.number, c.name.clone()))
        .collect()
}
fn pool_lists(cp: &Codeplug) -> Vec<(u16, String)> {
    cp.rx_lists
        .iter()
        .map(|l| (u16::from(l.number), l.name.clone()))
        .collect()
}
fn pool_aprs(cp: &Codeplug) -> Vec<(u16, String)> {
    cp.aprs.iter().map(|a| (u16::from(a.number), a.name.clone())).collect()
}
fn pool_channels(cp: &Codeplug) -> Vec<(u16, String)> {
    cp.channels
        .iter()
        .map(|c| (c.number, c.name.clone()))
        .collect()
}

// --- Export ---

pub fn export_table(cp: &Codeplug, t: TableKind) -> String {
    let cols = columns(t);
    let mut rows = vec![cols
        .iter()
        .map(|c| c.header.to_string())
        .collect::<Vec<_>>()];
    let (contacts, lists, channels, aprs) =
        (pool_contacts(cp), pool_lists(cp), pool_channels(cp), pool_aprs(cp));
    match t {
        TableKind::Contacts => {
            for r in &cp.contacts {
                rows.push(vec![
                    r.number.to_string(),
                    r.name.clone(),
                    r.id.to_string(),
                    match r.call_type {
                        CallType::Group => "Group",
                        CallType::Private => "Private",
                        CallType::All => "All",
                    }
                    .into(),
                    if r.timeslot == 0 {
                        String::new()
                    } else {
                        r.timeslot.to_string()
                    },
                ]);
            }
        }
        TableKind::RxLists => {
            for l in &cp.rx_lists {
                rows.push(vec![
                    l.number.to_string(),
                    l.name.clone(),
                    refs_text(&l.contacts, &contacts),
                ]);
            }
        }
        TableKind::Zones => {
            for z in &cp.zones {
                rows.push(vec![z.name.clone(), refs_text(&z.channels, &channels)]);
            }
        }
        TableKind::Dtmf => {
            for d in &cp.dtmf_contacts {
                rows.push(vec![d.number.to_string(), d.name.clone(), d.code.clone()]);
            }
        }
        TableKind::Aprs => {
            for a in &cp.aprs {
                rows.push(vec![
                    a.number.to_string(),
                    a.name.clone(),
                    a.ssid.to_string(),
                    a.path1.clone(),
                    a.path2.clone(),
                    a.sym_table.to_string(),
                    a.sym_code.to_string(),
                    a.comment.clone(),
                    if a.tx_hz == 0 { String::new() } else { mhz(a.tx_hz) },
                    yes_no(a.baud300),
                    yes_no(a.use_fixed),
                    coord_text(a.lat),
                    coord_text(a.lon),
                    yes_no(a.qsy),
                    yes_no(a.silent),
                    a.ambiguity.to_string(),
                ]);
            }
        }
        TableKind::Channels => {
            let one = |n: u16, pool: &[(u16, String)]| -> String {
                if n == 0 {
                    String::new()
                } else {
                    pool.iter()
                        .find(|(m, _)| *m == n)
                        .map_or_else(|| format!("#{n}"), |(_, name)| pool_text(n, name, pool))
                }
            };
            for c in &cp.channels {
                rows.push(vec![
                    c.number.to_string(),
                    c.name.clone(),
                    if c.mode == Mode::Dmr { "DMR" } else { "FM" }.into(),
                    mhz(c.rx_hz),
                    mhz(c.tx_hz),
                    power_text(c.power),
                    if c.tot == 0 {
                        "0".into()
                    } else {
                        c.tot.to_string()
                    },
                    if c.bw == 25.0 { "25" } else { "12.5" }.into(),
                    c.rx_tone.clone(),
                    c.tx_tone.clone(),
                    c.squelch.to_string(),
                    c.color_code.to_string(),
                    c.timeslot.to_string(),
                    one(c.contact, &contacts),
                    one(u16::from(c.rx_list), &lists),
                    one(u16::from(c.aprs), &aprs),
                    if c.dmr_id == 0 {
                        String::new()
                    } else {
                        c.dmr_id.to_string()
                    },
                    yes_no(c.rx_only),
                    yes_no(c.all_skip),
                    yes_no(c.zone_skip),
                    yes_no(c.vox),
                    yes_no(c.tone_burst),
                    yes_no(c.no_beep),
                    yes_no(c.no_eco),
                    yes_no(c.dmo),
                    yes_no(c.accept_bad_crc),
                    yes_no(c.roam),
                    c.alias_ts1.to_string(),
                    c.alias_ts2.to_string(),
                    yes_no(c.use_location),
                    coord_text(c.lat),
                    coord_text(c.lon),
                    yes_no(c.sfr),
                    c.sfr_a.to_string(),
                    c.sfr_b.to_string(),
                ]);
            }
        }
    }
    stringify(&rows)
}

/// Every table, as `(file name, text)`; the text starts with a byte order mark so a spreadsheet reads it as UTF-8.
pub fn export_all(cp: &Codeplug) -> Vec<(&'static str, String)> {
    ORDER
        .iter()
        .map(|&t| (t.file(), format!("\u{feff}{}", export_table(cp, t))))
        .collect()
}

// --- Import ---

fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in s.to_lowercase().chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 && (c.is_ascii_alphanumeric() || c == '#') => out.push(c),
            _ => {}
        }
    }
    out
}

/// The columns a header row names: `(column index in the table, index in the file)`, and the headers not recognized.
fn map_header(t: TableKind, head: &[String]) -> (Vec<(&'static Col, usize)>, Vec<String>) {
    let (mut found, mut unknown): (Vec<(&Col, usize)>, Vec<String>) = (Vec::new(), Vec::new());
    // prepared once: a file that is no table can have a hundred thousand of them in its first line
    let names: Vec<(&Col, Vec<String>)> = columns(t)
        .iter()
        .map(|c| (c, std::iter::once(c.header).chain(c.aliases.iter().copied()).map(norm).collect()))
        .collect();
    for (index, h) in head.iter().enumerate() {
        let n = norm(h);
        if n.is_empty() {
            continue;
        }
        let hit = names.iter().find(|(c, a)| a.contains(&n) && !found.iter().any(|(f, _)| std::ptr::eq(*f, *c)));
        match hit {
            Some((c, _)) => found.push((c, index)),
            None => unknown.push(h.trim().to_string()),
        }
    }
    (found, unknown)
}

/// Which table a header row is for: the one whose columns it names most, among those whose required columns it has.
pub fn detect(text: &str) -> Option<TableKind> {
    let rows = parse(text);
    let head = rows.first()?;
    let (mut best, mut score) = (None, 0);
    for t in ORDER {
        let (found, _) = map_header(t, head);
        if !t
            .required()
            .iter()
            .all(|k| found.iter().any(|(c, _)| c.key == *k))
        {
            continue;
        }
        if found.len() > score {
            best = Some(t);
            score = found.len();
        }
    }
    best
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvProblem {
    pub row: usize,
    pub column: String,
    pub message: String,
    pub skipped: bool,
}

#[derive(Clone, Debug)]
pub struct ImportResult {
    pub table: TableKind,
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub problems: Vec<CsvProblem>,
    pub unknown: Vec<String>,
}

fn set_channel(
    c: &mut Channel,
    key: &str,
    s: &str,
    cp: &Codeplug,
) -> Result<(), Bad> {
    match key {
        "name" => c.name = as_name(s, 16, true)?,
        "mode" => {
            c.mode = match s.trim().to_lowercase().as_str() {
                // "analog" and "digital": what a CPS writes under Channel Type; an export writes FM and DMR
                "" | "fm" | "analog" => Mode::Fm,
                "dmr" | "digital" => Mode::Dmr,
                _ => return bad("not FM or DMR"),
            }
        }
        "rxHz" => c.rx_hz = as_freq(s, None)?,
        "txHz" => c.tx_hz = as_freq(s, None)?,
        "power" => c.power = as_power(s)?,
        // the timeout rounds up to the 15 s steps the record stores, as the editor shows it
        "tot" => c.tot = (as_int(s, 0, 3825, Some(0))? as u16).div_ceil(15) * 15,
        "bw" => {
            let v = s.trim().replace(',', ".").to_lowercase();
            let v = v.trim_end_matches("khz").trim();
            c.bw = match v {
                "" | "12.5" => 12.5,
                "25" => 25.0,
                _ => return bad("not 12.5 or 25"),
            }
        }
        "rxTone" => c.rx_tone = as_tone(s)?,
        "txTone" => c.tx_tone = as_tone(s)?,
        "squelch" => c.squelch = as_int(s, 0, 21, Some(0))? as u8,
        "colorCode" => c.color_code = as_int(s, 0, 15, Some(1))? as u8,
        "timeslot" => c.timeslot = as_int(s, 1, 2, Some(1))? as u8,
        "contact" => c.contact = find_ref(s, &pool_contacts(cp))?.unwrap_or(0),
        "rxList" => c.rx_list = find_ref(s, &pool_lists(cp))?.map_or(0, |n| n as u8),
        "aprs" => c.aprs = find_ref(s, &pool_aprs(cp))?.map_or(0, |n| n as u8),
        "dmrId" => c.dmr_id = as_id(s)?,
        "rxOnly" => c.rx_only = as_bool(s)?,
        "allSkip" => c.all_skip = as_bool(s)?,
        "zoneSkip" => c.zone_skip = as_bool(s)?,
        "vox" => c.vox = as_bool(s)?,
        "toneBurst" => c.tone_burst = as_bool(s)?,
        "noBeep" => c.no_beep = as_bool(s)?,
        "noEco" => c.no_eco = as_bool(s)?,
        "dmo" => c.dmo = as_bool(s)?,
        "acceptBadCrc" => c.accept_bad_crc = as_bool(s)?,
        "roam" => c.roam = as_bool(s)?,
        "aliasTs1" => c.alias_ts1 = as_int(s, 0, 3, Some(0))? as u8,
        "aliasTs2" => c.alias_ts2 = as_int(s, 0, 3, Some(0))? as u8,
        "useLocation" => c.use_location = as_bool(s)?,
        "lat" => c.lat = as_num(s, -90.0, 90.0)?,
        "lon" => c.lon = as_num(s, -180.0, 180.0)?,
        "sfr" => c.sfr = as_bool(s)?,
        "sfrA" => c.sfr_a = as_int(s, 0, 255, Some(0))? as u8,
        "sfrB" => c.sfr_b = as_int(s, 0, 255, Some(0))? as u8,
        _ => {}
    }
    Ok(())
}

fn set_contact(c: &mut Contact, key: &str, s: &str) -> Result<(), Bad> {
    match key {
        "name" => c.name = as_name(s, 16, true)?,
        "id" => c.id = as_int(s, 1, 0xFF_FFFF, None)? as u32,
        "type" => {
            c.call_type = match s.trim().to_lowercase().as_str() {
                "" | "group" => CallType::Group,
                "private" => CallType::Private,
                "all" => CallType::All,
                _ => return bad("not Group, Private or All"),
            }
        }
        "timeslot" => c.timeslot = as_int(s, 0, 2, Some(0))? as u8,
        _ => {}
    }
    Ok(())
}

/// Imports one table's CSV into `cp` (changed in place).
pub fn import_table(
    cp: &mut Codeplug,
    text: &str,
    table: Option<TableKind>,
) -> Result<ImportResult, String> {
    let t = table
        .or_else(|| detect(text))
        .ok_or("That file is not one of the codeplug tables (no table's columns match).")?;
    let rows = parse(text);
    let (found, unknown) = map_header(t, rows.first().map_or(&[][..], |r| &r[..]));
    let has_number = found.iter().any(|(c, _)| c.key == "number");
    let mut problems: Vec<CsvProblem> = Vec::new();
    let (mut added, mut updated) = (0, 0);

    macro_rules! cell {
        ($row:expr, $key:expr) => {
            found
                .iter()
                .find(|(c, _)| c.key == $key)
                .map(|(_, i)| $row.get(*i).map_or("", |s| s.as_str()))
        };
    }

    match t {
        TableKind::Contacts => {
            let old = cp.contacts.clone();
            let mut taken = vec![false; old.len()];
            let mut out: Vec<Contact> = Vec::new();
            for (i, row) in rows.iter().enumerate().skip(1) {
                if row.iter().all(|v| v.trim().is_empty()) {
                    continue;
                }
                let n_text = if has_number {
                    cell!(row, "number").unwrap_or("").trim().to_string()
                } else {
                    String::new()
                };
                let name_text = cell!(row, "name").unwrap_or("").trim().to_string();
                let idx = (!n_text.is_empty())
                    .then(|| {
                        old.iter()
                            .enumerate()
                            .position(|(k, x)| !taken[k] && x.number.to_string() == n_text)
                    })
                    .flatten()
                    .or_else(|| {
                        (!name_text.is_empty())
                            .then(|| {
                                old.iter()
                                    .enumerate()
                                    .position(|(k, x)| !taken[k] && x.name == name_text)
                            })
                            .flatten()
                    });
                let fresh = idx.is_none();
                let mut work = match idx {
                    Some(k) => {
                        taken[k] = true;
                        old[k].clone()
                    }
                    None => Contact {
                        number: 0,
                        name: String::new(),
                        id: 1,
                        call_type: CallType::Group,
                        timeslot: 0,
                    },
                };
                let mut skip = false;
                for (c, ix) in &found {
                    if c.key == "number" {
                        match as_int(
                            row.get(*ix).map_or("", |s| s.as_str()),
                            1,
                            MAX_CONTACTS as i64,
                            None,
                        ) {
                            Ok(n) => work.number = n as u16,
                            Err(e) if fresh && !n_text.is_empty() => problems.push(CsvProblem {
                                row: i + 1,
                                column: c.header.into(),
                                message: e.0,
                                skipped: false,
                            }),
                            Err(_) => {}
                        }
                        continue;
                    }
                    if let Err(e) =
                        set_contact(&mut work, c.key, row.get(*ix).map_or("", |s| s.as_str()))
                    {
                        let lost = fresh && t.required().contains(&c.key);
                        problems.push(CsvProblem {
                            row: i + 1,
                            column: c.header.into(),
                            message: e.0,
                            skipped: lost,
                        });
                        skip |= lost;
                    }
                }
                if skip {
                    continue;
                }
                if work.name.is_empty() {
                    problems.push(CsvProblem {
                        row: i + 1,
                        column: "Name".into(),
                        message: "no name".into(),
                        skipped: true,
                    });
                    continue;
                }
                if fresh {
                    added += 1;
                } else {
                    updated += 1;
                }
                out.push(work);
            }
            let gone: Vec<u16> = old
                .iter()
                .enumerate()
                .filter(|(k, _)| !taken[*k])
                .map(|(_, c)| c.number)
                .collect();
            assign_numbers(
                &mut out.iter_mut().map(|c| &mut c.number).collect::<Vec<_>>(),
                MAX_CONTACTS as u16,
            );
            cp.contacts = out;
            for n in &gone {
                for c in &mut cp.channels {
                    if c.contact == *n {
                        c.contact = 0;
                    }
                }
                for l in &mut cp.rx_lists {
                    l.contacts.retain(|m| m != n);
                }
            }
            if cp.contacts.len() > MAX_CONTACTS {
                problems.push(CsvProblem {
                    row: 0,
                    column: String::new(),
                    message: format!("{} contacts; the most is {MAX_CONTACTS}", cp.contacts.len()),
                    skipped: false,
                });
            }
            Ok(ImportResult {
                table: t,
                added,
                updated,
                removed: gone.len(),
                problems,
                unknown,
            })
        }
        TableKind::RxLists => {
            let pool = pool_contacts(cp);
            let old = cp.rx_lists.clone();
            let mut taken = vec![false; old.len()];
            let mut out: Vec<RxList> = Vec::new();
            for (i, row) in rows.iter().enumerate().skip(1) {
                if row.iter().all(|v| v.trim().is_empty()) {
                    continue;
                }
                let n_text = if has_number {
                    cell!(row, "number").unwrap_or("").trim().to_string()
                } else {
                    String::new()
                };
                let name_text = cell!(row, "name").unwrap_or("").trim().to_string();
                let idx = (!n_text.is_empty())
                    .then(|| {
                        old.iter()
                            .enumerate()
                            .position(|(k, x)| !taken[k] && x.number.to_string() == n_text)
                    })
                    .flatten()
                    .or_else(|| {
                        (!name_text.is_empty())
                            .then(|| {
                                old.iter()
                                    .enumerate()
                                    .position(|(k, x)| !taken[k] && x.name == name_text)
                            })
                            .flatten()
                    });
                let fresh = idx.is_none();
                let mut work = match idx {
                    Some(k) => {
                        taken[k] = true;
                        old[k].clone()
                    }
                    None => RxList {
                        number: 0,
                        name: String::new(),
                        contacts: Vec::new(),
                    },
                };
                let mut skip = false;
                for (c, ix) in &found {
                    let s = row.get(*ix).map_or("", |s| s.as_str());
                    match c.key {
                        "number" => {
                            if let Ok(n) = as_int(s, 1, MAX_RX_LISTS as i64, None) {
                                work.number = n as u8;
                            }
                        }
                        "name" => match as_name(s, 16, true) {
                            Ok(v) => work.name = v,
                            Err(e) => {
                                let lost = fresh;
                                problems.push(CsvProblem {
                                    row: i + 1,
                                    column: c.header.into(),
                                    message: e.0,
                                    skipped: lost,
                                });
                                skip |= lost;
                            }
                        },
                        "contacts" => {
                            let mut msgs = Vec::new();
                            work.contacts = find_refs(s, &pool, 32, &mut msgs);
                            for m in msgs {
                                problems.push(CsvProblem {
                                    row: i + 1,
                                    column: c.header.into(),
                                    message: m,
                                    skipped: false,
                                });
                            }
                        }
                        _ => {}
                    }
                }
                if skip || work.name.is_empty() {
                    continue;
                }
                if fresh {
                    added += 1;
                } else {
                    updated += 1;
                }
                out.push(work);
            }
            let gone: Vec<u8> = old
                .iter()
                .enumerate()
                .filter(|(k, _)| !taken[*k])
                .map(|(_, l)| l.number)
                .collect();
            let mut nums: Vec<u16> = out.iter().map(|l| u16::from(l.number)).collect();
            assign_numbers(
                &mut nums.iter_mut().collect::<Vec<_>>(),
                MAX_RX_LISTS as u16,
            );
            for (l, n) in out.iter_mut().zip(nums) {
                l.number = n as u8;
            }
            cp.rx_lists = out;
            for n in &gone {
                for c in &mut cp.channels {
                    if c.rx_list == *n {
                        c.rx_list = 0;
                    }
                }
            }
            Ok(ImportResult {
                table: t,
                added,
                updated,
                removed: gone.len(),
                problems,
                unknown,
            })
        }
        TableKind::Dtmf => import_dtmf(cp, &rows, &found, has_number, unknown),
        TableKind::Aprs => import_aprs(cp, &rows, &found, has_number, unknown),
        TableKind::Channels => {
            let old = cp.channels.clone();
            let mut taken = vec![false; old.len()];
            let mut out: Vec<Channel> = Vec::new();
            let snapshot = cp.clone();
            for (i, row) in rows.iter().enumerate().skip(1) {
                if row.iter().all(|v| v.trim().is_empty()) {
                    continue;
                }
                let n_text = if has_number {
                    cell!(row, "number").unwrap_or("").trim().to_string()
                } else {
                    String::new()
                };
                let name_text = cell!(row, "name").unwrap_or("").trim().to_string();
                let idx = (!n_text.is_empty())
                    .then(|| {
                        old.iter()
                            .enumerate()
                            .position(|(k, x)| !taken[k] && x.number.to_string() == n_text)
                    })
                    .flatten()
                    .or_else(|| {
                        (!name_text.is_empty())
                            .then(|| {
                                old.iter()
                                    .enumerate()
                                    .position(|(k, x)| !taken[k] && x.name == name_text)
                            })
                            .flatten()
                    });
                let fresh = idx.is_none();
                let mut work = match idx {
                    Some(k) => {
                        taken[k] = true;
                        old[k].clone()
                    }
                    None => Channel::new(0, 146_520_000, 146_520_000),
                };
                let mut skip = false;
                // whether this row gave a usable TX frequency, and whether it gave a TX cell that could not be read
                let (mut tx_given, mut tx_bad) = (false, false);
                for (c, ix) in &found {
                    let s = row.get(*ix).map_or("", |s| s.as_str());
                    if c.key == "number" {
                        if let Ok(n) = as_int(s, 1, MAX_CHANNELS as i64, None) {
                            work.number = n as u16;
                        }
                        continue;
                    }
                    let set = set_channel(&mut work, c.key, s, &snapshot);
                    if c.key == "txHz" {
                        (tx_given, tx_bad) = (set.is_ok(), set.is_err());
                    }
                    if let Err(e) = set {
                        let lost = fresh
                            && (t.required().contains(&c.key) || t.strict().contains(&c.key));
                        problems.push(CsvProblem {
                            row: i + 1,
                            column: c.header.into(),
                            message: e.0,
                            skipped: lost,
                        });
                        skip |= lost;
                    }
                }
                if skip {
                    continue;
                }
                if work.name.is_empty() {
                    problems.push(CsvProblem {
                        row: i + 1,
                        column: "Name".into(),
                        message: "no name".into(),
                        skipped: true,
                    });
                    continue;
                }
                if fresh {
                    // A new channel's TX follows RX unless the row gave one, never the blank channel's default (web
                    // editor, RadioFoundry #1506). A TX cell that is empty or can't be read is listed above and
                    // leaves the channel receive only.
                    if !tx_given {
                        work.tx_hz = work.rx_hz;
                        if tx_bad {
                            work.rx_only = true;
                        }
                    }
                    added += 1;
                } else {
                    updated += 1;
                }
                out.push(work);
            }
            let gone: Vec<u16> = old
                .iter()
                .enumerate()
                .filter(|(k, _)| !taken[*k])
                .map(|(_, c)| c.number)
                .collect();
            let mut nums: Vec<u16> = out.iter().map(|c| c.number).collect();
            assign_numbers(
                &mut nums.iter_mut().collect::<Vec<_>>(),
                MAX_CHANNELS as u16,
            );
            for (c, n) in out.iter_mut().zip(nums) {
                c.number = n;
            }
            cp.channels = out;
            // a renumbered channel keeps its place in the zones: zones refer by number, so map old to new
            let remap: std::collections::HashMap<u16, u16> = old
                .iter()
                .enumerate()
                .filter(|(k, _)| taken[*k])
                .filter_map(|(_, o)| {
                    cp.channels
                        .iter()
                        .find(|c| c.name == o.name)
                        .map(|c| (o.number, c.number))
                })
                .collect();
            for z in &mut cp.zones {
                z.channels = z
                    .channels
                    .iter()
                    .filter(|n| !gone.contains(n))
                    .map(|n| remap.get(n).copied().unwrap_or(*n))
                    .collect();
            }
            crate::modes::fallbacks_follow(cp, &|n| (!gone.contains(&n)).then(|| remap.get(&n).copied().unwrap_or(n)));
            if cp.channels.len() > MAX_CHANNELS {
                problems.push(CsvProblem {
                    row: 0,
                    column: String::new(),
                    message: format!("{} channels; the most is {MAX_CHANNELS}", cp.channels.len()),
                    skipped: false,
                });
            }
            Ok(ImportResult {
                table: t,
                added,
                updated,
                removed: gone.len(),
                problems,
                unknown,
            })
        }
        TableKind::Zones => {
            let pool = pool_channels(cp);
            let old = cp.zones.clone();
            let mut taken = vec![false; old.len()];
            let mut out: Vec<Zone> = Vec::new();
            for (i, row) in rows.iter().enumerate().skip(1) {
                if row.iter().all(|v| v.trim().is_empty()) {
                    continue;
                }
                let name_text = cell!(row, "name").unwrap_or("").trim().to_string();
                let idx = (!name_text.is_empty())
                    .then(|| {
                        old.iter()
                            .enumerate()
                            .position(|(k, x)| !taken[k] && x.name == name_text)
                    })
                    .flatten();
                let fresh = idx.is_none();
                let mut work = match idx {
                    Some(k) => {
                        taken[k] = true;
                        old[k].clone()
                    }
                    None => Zone {
                        slot: 0,
                        name: String::new(),
                        channels: Vec::new(),
                        last: 0,
                    },
                };
                let mut skip = false;
                for (c, ix) in &found {
                    let s = row.get(*ix).map_or("", |s| s.as_str());
                    match c.key {
                        "name" => match as_name(s, 16, true) {
                            Ok(v) => work.name = v,
                            Err(e) => {
                                problems.push(CsvProblem {
                                    row: i + 1,
                                    column: c.header.into(),
                                    message: e.0,
                                    skipped: fresh,
                                });
                                skip |= fresh;
                            }
                        },
                        "channels" => {
                            let mut msgs = Vec::new();
                            work.channels = find_refs(s, &pool, 80, &mut msgs);
                            for m in msgs {
                                problems.push(CsvProblem {
                                    row: i + 1,
                                    column: c.header.into(),
                                    message: m,
                                    skipped: false,
                                });
                            }
                        }
                        _ => {}
                    }
                }
                if skip || work.name.is_empty() {
                    continue;
                }
                if fresh {
                    added += 1;
                } else {
                    updated += 1;
                }
                work.slot = out.len();
                out.push(work);
            }
            let removed = taken.iter().filter(|t| !**t).count();
            cp.zones = out;
            Ok(ImportResult {
                table: t,
                added,
                updated,
                removed,
                problems,
                unknown,
            })
        }
    }
}

/// Rows the file numbered twice keep the first; the rest, and rows without a number, get free numbers.
/// How one row of a table matches a record already there: by its number, else by its name.
fn match_row(
    old_numbers: &[u16],
    old_names: &[&str],
    taken: &[bool],
    n_text: &str,
    name_text: &str,
) -> Option<usize> {
    (!n_text.is_empty())
        .then(|| old_numbers.iter().enumerate().position(|(k, n)| !taken[k] && n.to_string() == n_text))
        .flatten()
        .or_else(|| {
            (!name_text.is_empty())
                .then(|| old_names.iter().enumerate().position(|(k, x)| !taken[k] && *x == name_text))
                .flatten()
        })
}

/// A path: up to six letters or digits and an SSID of 0-15, upper case.
fn as_path(s: &str) -> Result<String, Bad> {
    let t = s.trim().to_uppercase();
    if t.is_empty() {
        return Ok(t);
    }
    let (call, ssid) = t.split_once('-').map_or((t.as_str(), None), |(c, d)| (c, Some(d)));
    let ok = (1..=6).contains(&call.chars().count())
        && call.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && ssid.is_none_or(|d| d.parse::<u8>().is_ok_and(|v| v <= 15) && !d.starts_with('+') && d.chars().all(|c| c.is_ascii_digit()));
    if ok {
        Ok(t)
    } else {
        bad("not a path like WIDE1-1")
    }
}

/// One printable character (a symbol), or `blank` when the cell is empty.
fn as_char(s: &str, blank: char) -> Result<char, Bad> {
    let v = s.trim();
    let mut it = v.chars();
    match (it.next(), it.next()) {
        (None, _) => Ok(blank),
        (Some(c), None) if u32::from(c) <= 0x7E => Ok(c),
        _ => bad("not one character"),
    }
}

fn set_dtmf(d: &mut DtmfContact, key: &str, s: &str) -> Result<(), Bad> {
    match key {
        "name" => d.name = as_name(s, 16, true)?,
        "code" => {
            let c = s.trim().to_uppercase();
            if !valid_dtmf(&c) {
                return bad("not a DTMF code (1 to 16 of 0-9, A-D, *, #)");
            }
            d.code = c;
        }
        _ => {}
    }
    Ok(())
}

fn set_aprs(a: &mut Aprs, key: &str, s: &str) -> Result<(), Bad> {
    match key {
        "name" => a.name = as_name(s, APRS_NAME_MAX, true)?,
        "ssid" => a.ssid = as_int(s, 0, 15, Some(0))? as u8,
        "path1" => a.path1 = as_path(s)?,
        "path2" => a.path2 = as_path(s)?,
        "symTable" => a.sym_table = as_char(s, '/')?,
        "symCode" => a.sym_code = as_char(s, '>')?,
        "comment" => a.comment = as_name(s, APRS_COMMENT_MAX, false)?,
        "txHz" => a.tx_hz = as_freq(s, Some(0))?,
        "baud300" => a.baud300 = as_bool(s)?,
        "useFixed" => a.use_fixed = as_bool(s)?,
        "lat" => a.lat = as_num(s, -90.0, 90.0)?,
        "lon" => a.lon = as_num(s, -180.0, 180.0)?,
        "qsy" => a.qsy = as_bool(s)?,
        "silent" => a.silent = as_bool(s)?,
        "ambiguity" => a.ambiguity = as_int(s, 0, 4, Some(0))? as u8,
        _ => {}
    }
    Ok(())
}

/// The rows of a table with a number and a name, matched to the records there and set from their cells. Returns the
/// records, which of the old ones a row took, and how many rows added and updated.
#[allow(clippy::too_many_arguments)]
fn import_rows<T: Clone>(
    t: TableKind,
    rows: &[Vec<String>],
    found: &[(&'static Col, usize)],
    has_number: bool,
    old: &[T],
    number_of: impl Fn(&T) -> u16,
    name_of: impl Fn(&T) -> String,
    fresh_record: impl Fn() -> T,
    set_number: impl Fn(&mut T, u16),
    set: impl Fn(&mut T, &str, &str) -> Result<(), Bad>,
    max: usize,
    problems: &mut Vec<CsvProblem>,
) -> (Vec<T>, Vec<bool>, usize, usize) {
    let numbers: Vec<u16> = old.iter().map(&number_of).collect();
    let names: Vec<String> = old.iter().map(&name_of).collect();
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut taken = vec![false; old.len()];
    let mut out: Vec<T> = Vec::new();
    let (mut added, mut updated) = (0, 0);
    'rows: for (i, row) in rows.iter().enumerate().skip(1) {
        if row.iter().all(|v| v.trim().is_empty()) {
            continue;
        }
        let cell = |key: &str| {
            found.iter().find(|(c, _)| c.key == key).map(|(_, ix)| row.get(*ix).map_or("", |s| s.as_str()))
        };
        let n_text = if has_number { cell("number").unwrap_or("").trim().to_string() } else { String::new() };
        let name_text = cell("name").unwrap_or("").trim().to_string();
        let idx = match_row(&numbers, &name_refs, &taken, &n_text, &name_text);
        let fresh = idx.is_none();
        let mut work = match idx {
            Some(k) => {
                taken[k] = true;
                old[k].clone()
            }
            None => fresh_record(),
        };
        let mut skip = false;
        for (c, ix) in found {
            let s = row.get(*ix).map_or("", |s| s.as_str());
            if c.key == "number" {
                match as_int(s, 1, max as i64, None) {
                    Ok(n) => set_number(&mut work, n as u16),
                    Err(e) if fresh && !n_text.is_empty() => problems.push(CsvProblem {
                        row: i + 1,
                        column: c.header.into(),
                        message: e.0,
                        skipped: false,
                    }),
                    Err(_) => {}
                }
                continue;
            }
            if let Err(e) = set(&mut work, c.key, s) {
                let lost = fresh && t.required().contains(&c.key);
                problems.push(CsvProblem { row: i + 1, column: c.header.into(), message: e.0, skipped: lost });
                skip |= lost;
            }
        }
        if skip {
            continue 'rows;
        }
        if name_of(&work).is_empty() {
            problems.push(CsvProblem { row: i + 1, column: "Name".into(), message: "no name".into(), skipped: true });
            continue;
        }
        if fresh {
            added += 1;
        } else {
            updated += 1;
        }
        out.push(work);
    }
    (out, taken, added, updated)
}

fn import_dtmf(
    cp: &mut Codeplug,
    rows: &[Vec<String>],
    found: &[(&'static Col, usize)],
    has_number: bool,
    unknown: Vec<String>,
) -> Result<ImportResult, String> {
    let mut problems = Vec::new();
    let old = cp.dtmf_contacts.clone();
    let (mut out, taken, added, updated) = import_rows(
        TableKind::Dtmf,
        rows,
        found,
        has_number,
        &old,
        |d: &DtmfContact| u16::from(d.number),
        |d| d.name.clone(),
        || DtmfContact { number: 0, name: String::new(), code: String::new() },
        |d, n| d.number = n as u8,
        set_dtmf,
        MAX_DTMF,
        &mut problems,
    );
    let mut nums: Vec<u16> = out.iter().map(|d| u16::from(d.number)).collect();
    assign_numbers(&mut nums.iter_mut().collect::<Vec<_>>(), MAX_DTMF as u16);
    for (d, n) in out.iter_mut().zip(nums) {
        d.number = n as u8;
    }
    let removed = taken.iter().filter(|t| !**t).count();
    cp.dtmf_contacts = out;
    if cp.dtmf_contacts.len() > MAX_DTMF {
        problems.push(CsvProblem {
            row: 0,
            column: String::new(),
            message: format!("{} DTMF contacts; the most is {MAX_DTMF}", cp.dtmf_contacts.len()),
            skipped: false,
        });
    }
    Ok(ImportResult { table: TableKind::Dtmf, added, updated, removed, problems, unknown })
}

fn import_aprs(
    cp: &mut Codeplug,
    rows: &[Vec<String>],
    found: &[(&'static Col, usize)],
    has_number: bool,
    unknown: Vec<String>,
) -> Result<ImportResult, String> {
    let mut problems = Vec::new();
    let old = cp.aprs.clone();
    let (mut out, taken, added, updated) = import_rows(
        TableKind::Aprs,
        rows,
        found,
        has_number,
        &old,
        |a: &Aprs| u16::from(a.number),
        |a| a.name.clone(),
        || Aprs::new(0, ""),
        |a, n| a.number = n as u8,
        set_aprs,
        MAX_APRS,
        &mut problems,
    );
    let mut nums: Vec<u16> = out.iter().map(|a| u16::from(a.number)).collect();
    assign_numbers(&mut nums.iter_mut().collect::<Vec<_>>(), MAX_APRS as u16);
    for (a, n) in out.iter_mut().zip(nums) {
        a.number = n as u8;
    }
    let gone: Vec<u8> = old.iter().enumerate().filter(|(k, _)| !taken[*k]).map(|(_, a)| a.number).collect();
    cp.aprs = out;
    // A configuration that went takes its place on a channel with it.
    for n in &gone {
        for c in cp.channels.iter_mut().chain(cp.vfo.iter_mut().flatten()) {
            if c.aprs == *n {
                c.aprs = 0;
            }
        }
    }
    if cp.aprs.len() > MAX_APRS {
        problems.push(CsvProblem {
            row: 0,
            column: String::new(),
            message: format!("{} APRS configurations; the most is {MAX_APRS}", cp.aprs.len()),
            skipped: false,
        });
    }
    Ok(ImportResult { table: TableKind::Aprs, added, updated, removed: gone.len(), problems, unknown })
}

fn assign_numbers(nums: &mut [&mut u16], max: u16) {
    let mut used = std::collections::HashSet::new();
    let mut need: Vec<usize> = Vec::new();
    for (i, n) in nums.iter().enumerate() {
        if **n >= 1 && **n <= max && used.insert(**n) {
            continue;
        }
        need.push(i);
    }
    let mut next = 1u16;
    for i in need {
        while used.contains(&next) && next <= max {
            next += 1;
        }
        *nums[i] = next;
        used.insert(next);
    }
}

/// Several tables (a folder of CSV files): `(name, text)` in dependency order. Files that match no table are listed.
pub fn import_all(
    cp: &mut Codeplug,
    files: &[(String, String)],
) -> (Vec<(String, ImportResult)>, Vec<String>) {
    let tagged: Vec<(&(String, String), Option<TableKind>)> =
        files.iter().map(|f| (f, detect(&f.1))).collect();
    let mut results = Vec::new();
    for t in ORDER {
        for (f, k) in &tagged {
            if *k == Some(t) {
                if let Ok(r) = import_table(cp, &f.1, Some(t)) {
                    results.push((f.0.clone(), r));
                }
            }
        }
    }
    let skipped = tagged
        .iter()
        .filter(|(_, k)| k.is_none())
        .map(|(f, _)| f.0.clone())
        .collect();
    (results, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Image;

    /// The web editor's test for the same rules (site/tests/csv.test.mjs, "decodeText").
    #[test]
    fn decode_text_reads_utf8_gbk_and_windows_1252() {
        let zhongji = [0xD6u8, 0xD0, 0xBC, 0xCC]; // 中继 in GBK
        let cat = |parts: &[&[u8]]| decode_text(&parts.concat());
        assert_eq!(decode_text("\u{FEFF}Name\n中继 Café".as_bytes()), "Name\n中继 Café");
        assert_eq!(cat(&[b"Name\n", &zhongji, b",438.25\n"]), "Name\n中继,438.25\n");
        assert_eq!(cat(&[&zhongji]), "中继", "at the very end of the file");
        assert_eq!(
            cat(&[b"Caf", &[0xE9], b"\nZ", &[0xFC], b"rich,Ni", &[0xF1], b"o"]),
            "Café\nZürich,Niño"
        );
        assert_eq!(cat(&[b"Ren", &[0xE9]]), "René");
        // two accented letters in a row are valid GBK too, but not Chinese
        assert_eq!(cat(&[b"Esta", &[0xE7, 0xE3], b"o,ESTA", &[0xC7, 0xC3], b"O"]), "Estação,ESTAÇÃO");
        // UTF-8 with one name cut in the middle of a character stays UTF-8
        assert_eq!(cat(&["中继北京,上".as_bytes(), &[0xE4, 0xB8]]), "中继北京,上\u{FFFD}");
        // valid UTF-8 that holds a replacement character is read as it is
        assert_eq!(cat(&["Caf\u{FFFD}\nBar".as_bytes()]), "Caf\u{FFFD}\nBar");
        // a byte order mark says UTF-8, however many names were cut
        assert_eq!(cat(&["\u{FEFF}é,".as_bytes(), &[0xE4, 0xB8], b",x,", &[0xC3], b"\n"]), "é,\u{FFFD},x,\u{FFFD}\n");
    }

    fn sample() -> Codeplug {
        let mut cp = Codeplug::decode(&Image::blank());
        cp.contacts.push(Contact {
            number: 1,
            name: "Local".into(),
            id: 2,
            call_type: CallType::Group,
            timeslot: 0,
        });
        cp.contacts.push(Contact {
            number: 2,
            name: "Friend".into(),
            id: 3_100_999,
            call_type: CallType::Private,
            timeslot: 2,
        });
        cp.rx_lists.push(RxList {
            number: 1,
            name: "FAV".into(),
            contacts: vec![1, 2],
        });
        let mut a = Channel::new(1, 146_805_000, 146_205_000);
        a.name = "Rpt, \"2m\"".into();
        a.rx_tone = "100.0".into();
        a.tx_tone = "D265N".into();
        let mut b = Channel::new(2, 445_720_000, 440_720_000);
        b.name = "DMR One".into();
        b.mode = Mode::Dmr;
        b.contact = 2;
        b.rx_list = 1;
        b.color_code = 3;
        b.timeslot = 2;
        cp.channels = vec![a, b];
        cp.zones.push(Zone {
            slot: 0,
            name: "Main".into(),
            channels: vec![1, 2],
            last: 0,
        });
        cp
    }

    #[test]
    fn parse_handles_quotes_delimiters_and_blank_lines() {
        let rows = parse("\u{feff}a;b;c\r\n1;\"x;y\";\"he said \"\"hi\"\"\"\r\n\r\n");
        assert_eq!(
            rows,
            vec![vec!["a", "b", "c"], vec!["1", "x;y", "he said \"hi\""]]
        );
        assert_eq!(parse("a,b\n1,2"), vec![vec!["a", "b"], vec!["1", "2"]]);
        assert_eq!(parse("a\tb\n1\t2"), vec![vec!["a", "b"], vec!["1", "2"]]);
        let text = stringify(&[vec!["a,b".into(), " x".into(), "q\"".into()]]);
        assert_eq!(text, "\"a,b\",\" x\",\"q\"\"\"\r\n");
        assert_eq!(parse(&text), vec![vec!["a,b", " x", "q\""]]);
    }

    #[test]
    fn frequencies_are_written_and_read_as_the_web_editor_does() {
        assert_eq!(mhz(146_520_000), "146.520");
        assert_eq!(mhz(446_006_250), "446.00625");
        assert_eq!(mhz(146_805_000), "146.805");
        assert_eq!(parse_freq("446.00625"), Some(446_006_250));
        assert_eq!(parse_freq("446006250"), Some(446_006_250));
        assert_eq!(parse_freq("146,5"), None); // the caller turns a decimal comma into a point first
        assert_eq!(parse_freq("abc"), None);
        assert_eq!(parse_freq("0"), None);
        assert_eq!((parse_freq("999999994"), parse_freq("999.99999")), (Some(999_999_990), Some(999_999_990)));
        for t in ["1296", "1296000000", "999999995", "1000", "0.000001", &"9".repeat(400)] {
            assert_eq!(parse_freq(t), None, "{t}");
        }
    }

    #[test]
    fn every_table_exports_and_imports_back() {
        let cp = sample();
        let mut other = Codeplug::decode(&Image::blank());
        let files: Vec<(String, String)> = export_all(&cp)
            .into_iter()
            .map(|(n, t)| (n.to_string(), t))
            .collect();
        let (results, skipped) = import_all(&mut other, &files);
        assert!(skipped.is_empty());
        assert!(
            results.iter().all(|(_, r)| r.problems.is_empty()),
            "{results:?}"
        );
        assert_eq!(other.contacts, cp.contacts);
        assert_eq!(other.rx_lists, cp.rx_lists);
        assert_eq!(other.channels.len(), 2);
        for (a, b) in other.channels.iter().zip(&cp.channels) {
            assert_eq!(
                (&a.name, a.rx_hz, a.tx_hz, a.mode, &a.rx_tone, &a.tx_tone),
                (&b.name, b.rx_hz, b.tx_hz, b.mode, &b.rx_tone, &b.tx_tone)
            );
            assert_eq!(
                (a.contact, a.rx_list, a.color_code, a.timeslot),
                (b.contact, b.rx_list, b.color_code, b.timeslot)
            );
        }
        assert_eq!(
            other
                .zones
                .iter()
                .map(|z| (z.name.clone(), z.channels.clone()))
                .collect::<Vec<_>>(),
            vec![("Main".to_string(), vec![1, 2])]
        );
    }

    #[test]
    fn detects_the_table_from_the_header() {
        assert_eq!(
            detect("Name,RX Frequency\nA,146.52\n"),
            Some(TableKind::Channels)
        );
        assert_eq!(
            detect("Name,ID,Call Type\nA,1,Group\n"),
            Some(TableKind::Contacts)
        );
        assert_eq!(detect("Name,Channels\nZ,A|B\n"), Some(TableKind::Zones));
        assert_eq!(detect("foo,bar\n1,2\n"), None);
    }

    #[test]
    fn a_partial_file_changes_only_its_columns_and_matches_by_name() {
        let mut cp = sample();
        let r = import_table(
            &mut cp,
            "Name,RX Tone\nDMR One,88.5\nNew one,\n",
            Some(TableKind::Channels),
        )
        .unwrap();
        // "DMR One" kept its number and its other settings; the channel not in the file is gone; a new one was made
        assert_eq!((r.added, r.updated, r.removed), (1, 1, 1));
        assert_eq!(cp.channels.len(), 2);
        let one = cp.channels.iter().find(|c| c.name == "DMR One").unwrap();
        assert_eq!(
            (one.number, one.rx_tone.as_str(), one.rx_hz, one.color_code),
            (2, "88.5", 445_720_000, 3)
        );
        // the zone lost the removed channel
        assert_eq!(cp.zones[0].channels, vec![2]);
    }

    #[test]
    fn a_new_row_without_a_usable_required_value_is_skipped() {
        let mut cp = sample();
        let r = import_table(
            &mut cp,
            "Name,RX Frequency\nBad,abc\nGood,146.52\n",
            Some(TableKind::Channels),
        )
        .unwrap();
        assert!(r
            .problems
            .iter()
            .any(|p| p.skipped && p.row == 2 && p.column == "RX Frequency (MHz)"));
        assert!(
            cp.channels.iter().any(|c| c.name == "Good")
                && !cp.channels.iter().any(|c| c.name == "Bad")
        );
    }

    #[test]
    fn references_resolve_by_name_or_number_and_bad_ones_are_reported() {
        let mut cp = sample();
        let csv = "Name,RX Frequency (MHz),Mode,TX Contact\nNew DMR,446.0,DMR,Friend\nAnother,446.1,DMR,#1\nBad,446.2,DMR,Nobody\n";
        let r = import_table(&mut cp, csv, Some(TableKind::Channels)).unwrap();
        assert_eq!(r.added, 3);
        let by = |n: &str| cp.channels.iter().find(|c| c.name == n).unwrap().clone();
        assert_eq!(
            (
                by("New DMR").contact,
                by("Another").contact,
                by("Bad").contact
            ),
            (2, 1, 0)
        );
        assert!(r
            .problems
            .iter()
            .any(|p| p.column == "TX Contact" && p.message.contains("Nobody")));
        // a new channel's TX follows RX when the file has no TX column
        assert_eq!(by("New DMR").tx_hz, 446_000_000);
    }

    // The web editor's rule (RadioFoundry #1506): a new channel the file gave no TX frequency transmits where it
    // listens, never on the blank channel's default; a TX cell that is empty or unreadable lists a problem and makes
    // the channel receive only; an existing channel keeps its TX frequency either way.
    #[test]
    fn a_new_channel_without_a_tx_frequency_transmits_where_it_listens() {
        let mut cp = Codeplug::decode(&Image::blank());
        let r = import_table(
            &mut cp,
            "Name,RX Frequency\nCalling,145.500\n",
            Some(TableKind::Channels),
        )
        .unwrap();
        assert_eq!(r.added, 1);
        let c = &cp.channels[0];
        assert_eq!((c.rx_hz, c.tx_hz, c.rx_only), (145_500_000, 145_500_000, false));
    }

    // The web editor's rules for the Mode column (RadioFoundry #2093, #2122).
    #[test]
    fn a_new_channel_whose_mode_cannot_be_read_is_skipped() {
        // no Mode column, or an empty cell: an FM channel
        for csv in ["Name,RX Frequency\nCalling,446.3\n", "Name,RX Frequency,Mode\nCalling,446.3,\n"] {
            let mut cp = Codeplug::decode(&Image::blank());
            let r = import_table(&mut cp, csv, Some(TableKind::Channels)).unwrap();
            assert!(r.problems.is_empty(), "{:?}", r.problems);
            assert_eq!((cp.channels.len(), cp.channels[0].mode), (1, Mode::Fm));
        }
        for word in ["NXDN", "NFM", "D-Digital"] {
            let csv = format!("Name,RX Frequency,TX Frequency,Mode\nCalling,446.3,446.3,{word}\nLocal,145.5,145.5,FM\n");
            // a new one is listed and skipped, and the row after it is still added
            let mut cp = Codeplug::decode(&Image::blank());
            let r = import_table(&mut cp, &csv, Some(TableKind::Channels)).unwrap();
            assert_eq!((r.added, r.problems.len()), (1, 1), "{word}");
            assert_eq!((r.problems[0].row, r.problems[0].column.as_str(), r.problems[0].skipped), (2, "Mode", true));
            assert_eq!(cp.channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Local"], "{word}");
            // an existing channel stays, in its own mode
            let mut cp = Codeplug::decode(&Image::blank());
            let mut c = Channel::new(1, 446_300_000, 446_300_000);
            c.name = "Calling".into();
            c.mode = Mode::Dmr;
            cp.channels.push(c);
            let r = import_table(&mut cp, &csv, Some(TableKind::Channels)).unwrap();
            assert_eq!((r.added, r.updated, r.problems.len()), (1, 1, 1), "{word}");
            assert!(!r.problems[0].skipped, "{word}");
            assert_eq!((cp.channels[0].name.as_str(), cp.channels[0].mode), ("Calling", Mode::Dmr), "{word}");
        }
    }

    #[test]
    fn analog_and_digital_are_read_as_fm_and_dmr() {
        let csv = "Name,RX Frequency,TX Frequency,Channel Type\nA,446.1,446.1,Analog\nB,446.2,446.2,Digital\n\
                   C,446.3,446.3, ANALOG \nD,446.4,446.4,digital\n";
        let want = [Mode::Fm, Mode::Dmr, Mode::Fm, Mode::Dmr];
        let mut cp = Codeplug::decode(&Image::blank());
        let r = import_table(&mut cp, csv, Some(TableKind::Channels)).unwrap();
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert_eq!(cp.channels.iter().map(|c| c.mode).collect::<Vec<_>>(), want);
        // the export keeps the editor's own words
        let out = export_table(&cp, TableKind::Channels);
        assert!(out.contains(",FM,") && out.contains(",DMR,") && !out.contains("nalog") && !out.contains("igital"), "{out}");
        // an existing channel switches mode
        for c in &mut cp.channels {
            c.mode = if c.mode == Mode::Fm { Mode::Dmr } else { Mode::Fm };
        }
        let r = import_table(&mut cp, csv, Some(TableKind::Channels)).unwrap();
        assert_eq!((r.updated, r.problems.len()), (4, 0));
        assert_eq!(cp.channels.iter().map(|c| c.mode).collect::<Vec<_>>(), want);
    }

    #[test]
    fn a_new_channel_with_an_empty_or_bad_tx_cell_is_receive_only() {
        for cell in ["", "abc"] {
            let mut cp = Codeplug::decode(&Image::blank());
            let csv = format!("Name,RX Frequency,TX Frequency,RX Only\nCalling,145.500,{cell},No\n");
            let r = import_table(&mut cp, &csv, Some(TableKind::Channels)).unwrap();
            assert_eq!(r.added, 1, "cell {cell:?}");
            assert!(
                r.problems.iter().any(|p| p.column.starts_with("TX Frequency") && !p.skipped),
                "cell {cell:?}: {:?}",
                r.problems.iter().map(|p| (&p.column, &p.message)).collect::<Vec<_>>()
            );
            let c = &cp.channels[0];
            assert_eq!(c.tx_hz, 145_500_000, "cell {cell:?}");
            assert!(c.rx_only, "cell {cell:?}");
        }
    }

    #[test]
    fn an_existing_channel_keeps_its_tx_frequency_when_the_cell_is_empty() {
        let mut cp = Codeplug::decode(&Image::blank());
        let mut ch = Channel::new(1, 444_000_000, 449_000_000);
        ch.name = "Rpt".into();
        cp.channels.push(ch);
        import_table(
            &mut cp,
            "Name,RX Frequency,TX Frequency\nRpt,444.1,\n",
            Some(TableKind::Channels),
        )
        .unwrap();
        let c = cp.channels.iter().find(|c| c.name == "Rpt").unwrap();
        assert_eq!((c.rx_hz, c.tx_hz, c.rx_only), (444_100_000, 449_000_000, false));
    }

    #[test]
    fn a_fallback_follows_its_channel_through_an_import() {
        use crate::modes::Fallback;
        use crate::systems::{System, SYSTEM_T3};
        let mut cp = Codeplug::decode(&crate::Image::blank());
        for (n, name) in [(1, "One"), (2, "Two"), (5, "Five")] {
            let mut c = Channel::new(n, 146_520_000 + u64::from(n) * 10_000, 146_520_000);
            c.name = name.into();
            cp.channels.push(c);
        }
        for k in [5, 2] {
            let mut s = System::new(SYSTEM_T3, "Net");
            s.fallback = Fallback::Channel(k);
            cp.systems.push(s);
        }
        crate::systems::number_systems(&mut cp.systems);
        let head = export_table(&cp, TableKind::Channels).lines().next().unwrap().to_string();
        let number = head.split(',').next().unwrap();
        // the row with number 2 is the old "Two" with another name; the old number 5 isn't in the file
        let mut by_csv = cp.clone();
        import_table(&mut by_csv, &format!("{number},Name\n1,One\n2,Five\n"), Some(TableKind::Channels)).unwrap();
        let of = |cp: &Codeplug| cp.systems.iter().map(|s| s.fallback.clone()).collect::<Vec<_>>();
        assert_eq!(by_csv.channel(2).unwrap().name, "Five");
        assert_eq!(of(&by_csv), [Fallback::None, Fallback::Channel(2)]);
        // a CHIRP file replaces every channel
        let csv = "Location,Name,Frequency,Duplex,Offset,Tone,rToneFreq,cToneFreq,DtcsCode,DtcsPolarity,Mode\n5,New,146.520000,,0.000000,,88.5,88.5,023,NN,FM\n";
        crate::chirp::import_chirp(&mut cp, csv, "CHIRP").unwrap();
        assert_eq!(of(&cp), [Fallback::None, Fallback::None]);
    }

    #[test]
    fn deleting_a_contact_clears_its_references() {
        let mut cp = sample();
        import_table(&mut cp, "Name,ID\nLocal,2\n", Some(TableKind::Contacts)).unwrap();
        assert_eq!(cp.contacts.len(), 1);
        assert_eq!(cp.channels[1].contact, 0);
        assert_eq!(cp.rx_lists[0].contacts, vec![1]);
    }

    #[test]
    fn duplicate_numbers_keep_the_first_and_renumber_the_rest() {
        let mut cp = Codeplug::decode(&Image::blank());
        import_table(
            &mut cp,
            "Number,Name,RX Frequency\n5,A,146.52\n5,B,146.53\n,C,146.54\n",
            Some(TableKind::Channels),
        )
        .unwrap();
        let nums: Vec<u16> = cp.channels.iter().map(|c| c.number).collect();
        assert_eq!(nums[0], 5);
        let mut sorted = nums.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 3);
    }

    #[test]
    fn a_file_that_is_no_table_is_refused() {
        let mut cp = sample();
        assert!(import_table(&mut cp, "foo,bar\n1,2\n", None).is_err());
    }

    fn aprs_dtmf_codeplug() -> Codeplug {
        use crate::records::{Aprs, DtmfContact};
        let mut cp = Codeplug::decode(&crate::Image::blank());
        cp.dtmf_contacts.push(DtmfContact { number: 1, name: "Home Gate".into(), code: "1234A#*".into() });
        cp.dtmf_contacts.push(DtmfContact { number: 5, name: "Other".into(), code: "9".into() });
        let mut a = Aprs::new(1, "Mobile");
        a.ssid = 9;
        a.lat = 37.7749;
        a.lon = -122.4194;
        a.path1 = "WIDE1-1".into();
        a.comment = "A comment".into();
        a.tx_hz = 144_390_000;
        a.use_fixed = true;
        a.ambiguity = 2;
        let mut b = Aprs::new(2, "Fixed");
        b.sym_table = '\\';
        b.sym_code = '-';
        b.silent = true;
        cp.aprs = vec![a, b];
        let mut c = Channel::new(1, 144_390_000, 144_390_000);
        c.name = "APRS 2m".into();
        c.aprs = 2;
        cp.channels.push(c);
        cp
    }

    #[test]
    fn dtmf_contacts_and_aprs_configurations_round_trip_through_their_csv_files() {
        let cp = aprs_dtmf_codeplug();
        let mut back = Codeplug::decode(&crate::Image::blank());
        for (file, text) in export_all(&cp) {
            let t = detect(&text).unwrap_or_else(|| panic!("{file} is not recognized"));
            let r = import_table(&mut back, &text, Some(t)).unwrap();
            assert!(r.problems.is_empty(), "{file}: {:?}", r.problems);
        }
        assert_eq!(back.dtmf_contacts, cp.dtmf_contacts);
        assert_eq!(back.aprs.len(), 2);
        for (a, b) in back.aprs.iter().zip(&cp.aprs) {
            assert!(crate::records::same_aprs(a, b), "{a:?} vs {b:?}");
        }
        // The channel finds its configuration by name.
        assert_eq!(back.channels[0].aprs, 2);
    }

    #[test]
    fn a_dtmf_table_is_recognized_and_a_bad_code_skips_the_row() {
        let text = "Number,Name,Code\n1,Good,12AB\n2,Bad,12E4\n3,Lower,*#ab\n";
        assert_eq!(detect(text), Some(TableKind::Dtmf));
        let mut cp = Codeplug::decode(&crate::Image::blank());
        let r = import_table(&mut cp, text, None).unwrap();
        assert_eq!((r.added, r.problems.len()), (2, 1));
        assert!(r.problems[0].skipped && r.problems[0].message.contains("DTMF"));
        assert_eq!(cp.dtmf_contacts.len(), 2);
        assert_eq!(cp.dtmf_contacts[1].code, "*#AB");
    }

    #[test]
    fn aprs_paths_symbols_and_limits_are_checked_and_a_removed_row_clears_the_channel() {
        let mut cp = aprs_dtmf_codeplug();
        let text = "Name,SSID,Path 1,Symbol,Comment\nNew,3,TOO LONG PATH,>,c\nOK,4,wide2-2,k,\n";
        let r = import_table(&mut cp, text, Some(TableKind::Aprs)).unwrap();
        // Both old ones went (the file names neither). A bad path is a problem, but only a bad required cell (the name)
        // skips a row, so the row stays with an empty path.
        assert_eq!(r.removed, 2);
        assert!(r.problems.iter().any(|p| p.column == "Path 1" && !p.skipped), "{:?}", r.problems);
        assert_eq!(cp.aprs.len(), 2);
        assert_eq!((cp.aprs[0].name.as_str(), cp.aprs[0].path1.as_str()), ("New", ""));
        assert_eq!((cp.aprs[1].name.as_str(), cp.aprs[1].path1.as_str(), cp.aprs[1].sym_code), ("OK", "WIDE2-2", 'k'));
        assert_eq!(cp.channels[0].aprs, 0, "the channel's configuration went");
    }
}
