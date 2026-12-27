// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! FM satellites for a radio's satellite tracking: their frequencies, the orbit data (TLE) of a bulletin or a file, the
//! checks before any of it goes to a radio, and the bytes the radio stores (RadioFoundry `docs/spec/satellite.md` 6). None
//! of it is part of a codeplug. Ported from RadioFoundry's `site/static/js/satellite-tle.js` and `satellite-radio.js`.

/// An FM satellite: what the radio receives and transmits on, and its uplink's tone in tenths of a hertz (0 for none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Satellite {
    /// Its NORAD catalog number.
    pub id: u32,
    pub name: &'static str,
    pub rx_hz: u32,
    pub tx_hz: u32,
    pub tone: u16,
}

const fn sat(id: u32, name: &'static str, rx_hz: u32, tx_hz: u32, tone: u16) -> Satellite {
    Satellite { id, name, rx_hz, tx_hz, tone }
}

/// The satellites the radio has frequencies for (RadioFoundry's `core/satellite/frequency.c`, from AMSAT's list of FM
/// satellites as of October 31, 2026).
pub const SATELLITES: [Satellite; 17] = [
    sat(25544, "ISS", 437_800_000, 145_990_000, 670),
    sat(27607, "SO-50", 436_795_000, 145_850_000, 670),
    sat(40908, "LILACSAT-2", 437_200_000, 144_350_000, 0),
    sat(40931, "IO-86", 435_880_000, 145_880_000, 885),
    sat(43017, "AO-91", 145_960_000, 435_250_000, 0),
    sat(43678, "PO-101", 145_900_000, 437_500_000, 1413),
    sat(61781, "AO-123", 435_400_000, 145_850_000, 670),
    sat(63213, "TEVEL2-4", 436_400_000, 145_970_000, 0),
    sat(63214, "TEVEL2-5", 436_400_000, 145_970_000, 0),
    sat(63215, "TEVEL2-6", 436_400_000, 145_970_000, 0),
    sat(63217, "TEVEL2-1", 436_400_000, 145_970_000, 0),
    sat(63218, "TEVEL2-3", 436_400_000, 145_970_000, 0),
    sat(63219, "TEVEL2-2", 436_400_000, 145_970_000, 0),
    sat(63237, "TEVEL2-9", 436_400_000, 145_970_000, 0),
    sat(63238, "TEVEL2-7", 436_400_000, 145_970_000, 0),
    sat(63239, "TEVEL2-8", 436_400_000, 145_970_000, 0),
    sat(67291, "RS95S", 436_950_000, 145_920_000, 670),
];

/// Chosen until the person chooses: ISS, SO-50 and AO-91.
pub const DEFAULT_CHOSEN: [u32; 3] = [25544, 27607, 43017];
/// The most satellites a radio holds.
pub const MAX_CHOSEN: usize = 10;
/// AMSAT's orbit data for amateur satellites, new every day.
pub const BULLETIN: &str = "https://www.amsat.org/tle/daily-bulletin.txt";
/// A bulletin or a file larger than this is not read.
pub const MAX_FILE: usize = 1_000_000;

const MAX_NAME: usize = 48;
const LINE: usize = 69;
const DAY: i64 = 86_400;
/// Older orbit data isn't sent: a pass worked out from it would be minutes off.
pub const MAX_AGE_DAYS: i64 = 30;

/// One satellite's orbit data: its catalog number, its name in the bulletin and its two lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tle {
    pub id: u32,
    pub name: String,
    pub line1: String,
    pub line2: String,
}

/// Why a text can't be read as orbit data. It is refused as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// A second line without its first.
    NoFirstLine,
    /// A first line without its second.
    NoSecondLine,
    Number,
    Twice(u32),
    NoName(u32),
    Nothing,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unreadable::NoFirstLine | Unreadable::NoSecondLine => write!(f, "a satellite has only one of its two lines of orbit data"),
            Unreadable::Number => write!(f, "a satellite's catalog number can't be read"),
            Unreadable::Twice(id) => write!(f, "satellite {id} is in it twice"),
            Unreadable::NoName(id) => write!(f, "satellite {id} has no name on the line above its orbit data"),
            Unreadable::Nothing => write!(f, "it holds no orbit data (TLE)"),
        }
    }
}

/// `String.prototype.trim`, which the web page uses.
fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{FEFF}')
}

/// The satellites in a bulletin or a file: a line with the name, then the two lines of orbit data. Other lines are skipped.
/// The orbit data is not checked yet (`Tle::check`).
pub fn parse(text: &str) -> Result<Vec<Tle>, Unreadable> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut lines: Vec<&str> = text.split('\n').collect();
    let last = lines.len() - 1;
    for l in &mut lines[..last] {
        *l = l.strip_suffix('\r').unwrap_or(l);
    }
    let mut lines = lines.into_iter().filter(|l| !trim(l).is_empty());
    let (mut found, mut name) = (Vec::<Tle>::new(), "");
    while let Some(line) = lines.next() {
        if line.starts_with("2 ") {
            return Err(Unreadable::NoFirstLine);
        }
        if !line.starts_with("1 ") {
            name = trim(line.strip_prefix("0 ").unwrap_or(line));
            continue;
        }
        let line2 = lines.next().filter(|l| l.starts_with("2 ")).ok_or(Unreadable::NoSecondLine)?;
        let id = line.get(2..7).and_then(catalog_number).ok_or(Unreadable::Number)?;
        if found.iter().any(|t| t.id == id) {
            return Err(Unreadable::Twice(id));
        }
        if name.is_empty() {
            return Err(Unreadable::NoName(id));
        }
        found.push(Tle { id, name: name.into(), line1: line.into(), line2: line2.into() });
        name = "";
    }
    if found.is_empty() {
        return Err(Unreadable::Nothing);
    }
    Ok(found)
}

/// What is wrong with a satellite's orbit data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// The catalog number or the name.
    Name,
    /// A line's length or its checksum.
    Checksum,
    /// The two lines are not of the same satellite.
    Numbers,
    Line1,
    Line2,
    Epoch,
    /// Older than `MAX_AGE_DAYS`.
    Old,
    /// From more than a day ahead of this computer's clock.
    Future,
    /// An orbit that can't be.
    Orbit,
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// The highest catalog number a line has room for (Z9999).
const MAX_ID: u32 = 339_999;

/// The catalog number in columns 3 to 7 of a line: five digits, or for the numbers above 99999 a letter in place of the first
/// two (Alpha-5: A is 10 and Z is 33, without I and O, so A1101 is 101101).
fn catalog_number(field: &str) -> Option<u32> {
    let (first, rest) = (*field.as_bytes().first()?, field.get(1..).filter(|r| r.len() == 4 && digits(r))?);
    let lead = match first {
        b'0'..=b'9' => first - b'0',
        _ => 10 + b"ABCDEFGHJKLMNPQRSTUVWXYZ".iter().position(|l| *l == first)? as u8,
    };
    Some(u32::from(lead) * 10_000 + rest.parse::<u32>().ok()?)
}

/// The last of a line's 69 characters is the sum of its digits, a minus sign counting as 1.
fn checksum_ok(line: &str) -> bool {
    let b = line.as_bytes();
    if !line.is_ascii() || b.len() != LINE || !b[LINE - 1].is_ascii_digit() {
        return false;
    }
    let sum: u32 = b[..LINE - 1].iter().map(|&c| if c.is_ascii_digit() { u32::from(c - b'0') } else { u32::from(c == b'-') }).sum();
    sum % 10 == u32::from(b[LINE - 1] - b'0')
}

/// ` 00000+0`: a sign, five digits and an exponent.
fn small_number(s: &str) -> bool {
    let b = s.as_bytes();
    matches!(b[0], b' ' | b'+' | b'-') && digits(&s[1..6]) && matches!(b[6], b'+' | b'-') && b[7].is_ascii_digit()
}

/// ` 51.6325`: an angle with four digits after the point.
fn angle(s: &str) -> Option<f64> {
    let s = s.trim_start_matches(' ');
    let (whole, part) = s.split_once('.')?;
    ((1..=3).contains(&whole.len()) && digits(whole) && part.len() == 4 && digits(part)).then(|| s.parse().ok())?
}

/// `15.49346920`: turns a day.
fn mean_motion(s: &str) -> Option<f64> {
    let (whole, part) = s.split_once('.')?;
    let ok = whole.len() == 2 && (digits(whole) || (whole.starts_with(' ') && digits(&whole[1..]))) && part.len() == 8 && digits(part);
    ok.then(|| s.trim_start().parse().ok())?
}

fn days_before_year(year: i64) -> i64 {
    let y = year - 1;
    365 * (year - 1970) + (y / 4 - y / 100 + y / 400) - 477
}

impl Tle {
    /// The moment the orbit data is of, in seconds since 1970 (UTC), rounded down as the radio does.
    pub fn epoch(&self) -> Result<i64, Bad> {
        let s = self.line1.get(18..32).filter(|s| s.as_bytes()[5] == b'.' && digits(&s[..5]) && digits(&s[6..])).ok_or(Bad::Epoch)?;
        let number = |s: &str| s.parse::<i64>().map_err(|_| Bad::Epoch);
        let (short, day, part) = (number(&s[..2])?, number(&s[2..5])?, number(&s[6..])?);
        let year = if short >= 57 { 1900 + short } else { 2000 + short };
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        if day < 1 || day > if leap { 366 } else { 365 } {
            return Err(Bad::Epoch);
        }
        Ok((days_before_year(year) + day - 1) * DAY + part * DAY / 100_000_000)
    }

    /// How many whole days old the orbit data is at `now` (seconds since 1970).
    pub fn age_days(&self, now: i64) -> Result<i64, Bad> {
        Ok(((now - self.epoch()?) / DAY).max(0))
    }

    /// Whether this can go to a radio at `now` (seconds since 1970): the form and checksum of both lines, its age, and an
    /// orbit that can be.
    pub fn check(&self, now: i64) -> Result<(), Bad> {
        let (l1, l2) = (self.line1.as_str(), self.line2.as_str());
        if !(1..=MAX_ID).contains(&self.id) || self.name.is_empty() || self.name.len() > MAX_NAME || self.name.bytes().any(|b| b < 0x20 || b == 0x7F) {
            return Err(Bad::Name);
        }
        if !l1.starts_with("1 ") || !l2.starts_with("2 ") || !checksum_ok(l1) || !checksum_ok(l2) {
            return Err(Bad::Checksum);
        }
        if [l1, l2].iter().any(|l| catalog_number(&l[2..7]) != Some(self.id)) {
            return Err(Bad::Numbers);
        }
        let blank = |l: &str, at: &[usize]| at.iter().all(|&i| l.as_bytes()[i] == b' ');
        let set = l1[64..68].trim();
        let ok = matches!(l1.as_bytes()[7], b'U' | b'C' | b'S')
            && blank(l1, &[8, 17, 32, 43, 52, 61, 63])
            && l1[9..17].bytes().all(|b| b == b' ' || b.is_ascii_alphanumeric())
            && matches!(l1.as_bytes()[33], b' ' | b'+' | b'-')
            && l1.as_bytes()[34] == b'.'
            && digits(&l1[35..43])
            && small_number(&l1[44..52])
            && small_number(&l1[53..61])
            && digits(&l1[62..63])
            && digits(set);
        if !ok {
            return Err(Bad::Line1);
        }
        let turn = l2[63..68].trim_start_matches(' ');
        let angles = [angle(&l2[8..16]), angle(&l2[17..25]), angle(&l2[34..42]), angle(&l2[43..51])];
        let ([Some(inclination), Some(node), Some(perigee), Some(anomaly)], Some(motion)) = (angles, mean_motion(&l2[52..63])) else {
            return Err(Bad::Line2);
        };
        if !blank(l2, &[7, 16, 25, 33, 42, 51]) || !digits(&l2[26..33]) || !digits(turn) {
            return Err(Bad::Line2);
        }
        let age = now - self.epoch()?;
        if age < -DAY {
            return Err(Bad::Future);
        }
        if age > MAX_AGE_DAYS * DAY {
            return Err(Bad::Old);
        }
        if inclination >= 180.0 || [node, perigee, anomaly].iter().any(|a| *a >= 360.0) || motion <= 0.0 {
            return Err(Bad::Orbit);
        }
        Ok(())
    }
}

/// A satellite as it goes to the radio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub tle: Tle,
    pub satellite: Satellite,
}

/// Why the chosen satellites can't go to a radio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    NoneChosen,
    TooMany,
    /// No orbit data for these.
    Missing(Vec<u32>),
    Bad(u32, Bad),
}

/// The chosen satellites with their orbit data and frequencies, in the order of their numbers (the order the radio
/// stores), when every one of them can go to a radio at `now`.
pub fn choose(data: &[Tle], ids: impl IntoIterator<Item = u32>, now: i64) -> Result<Vec<Entry>, Refused> {
    let ids: std::collections::BTreeSet<u32> = ids.into_iter().collect();
    if ids.is_empty() {
        return Err(Refused::NoneChosen);
    }
    if ids.len() > MAX_CHOSEN {
        return Err(Refused::TooMany);
    }
    let find = |id: u32| Some(Entry { tle: data.iter().find(|t| t.id == id)?.clone(), satellite: *SATELLITES.iter().find(|s| s.id == id)? });
    let missing: Vec<u32> = ids.iter().copied().filter(|id| find(*id).is_none()).collect();
    if !missing.is_empty() {
        return Err(Refused::Missing(missing));
    }
    let entries: Vec<Entry> = ids.into_iter().filter_map(find).collect();
    for e in &entries {
        e.tle.check(now).map_err(|b| Refused::Bad(e.tle.id, b))?;
    }
    Ok(entries)
}

/// The orbit data as the radio takes it: for each satellite its number, its name's length and the name, and the two lines.
pub fn orbit_bytes(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    for Entry { tle, .. } in entries {
        out.extend_from_slice(&tle.id.to_le_bytes());
        out.push(tle.name.len() as u8);
        for text in [&tle.name, &tle.line1, &tle.line2] {
            out.extend_from_slice(text.as_bytes());
        }
    }
    out
}

/// The bytes of a satellite's frequencies in the radio's commands.
pub const FREQ_BYTES: usize = 14;

/// A satellite's frequencies as the radio takes and gives them: its number, RX and TX in Hz, the tone.
pub fn freq_bytes(s: &Satellite) -> [u8; FREQ_BYTES] {
    let mut out = [0; FREQ_BYTES];
    out[..4].copy_from_slice(&s.id.to_le_bytes());
    out[4..8].copy_from_slice(&s.rx_hz.to_le_bytes());
    out[8..12].copy_from_slice(&s.tx_hz.to_le_bytes());
    out[12..].copy_from_slice(&s.tone.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made-up orbit data (RadioFoundry's own test sample).
    const SAMPLE: &str = "ISS (ZARYA)\n1 25544U 98067A   26317.20662175  .00008559  00000+0  16132-3 0  9990\n2 25544  51.6325 282.6584 0007349  20.2588 339.8690 15.49346920594859\nSO-50\n1 27607U 02058C   26316.49281663  .00001582  00000+0  20311-3 0  9999\n2 27607  64.5539  30.0380 0068124 235.0518 124.4178 14.83333417286454\nAO-91\n1 43017U 17073E   26317.60524444  .00008151  00000+0  33970-3 0  9990\n2 43017  97.4443 181.7665 0144887 171.0350 189.3523 15.14807395487992\n";
    /// 2026-11-14 00:00 UTC.
    const NOW: i64 = 1_794_614_400;

    /// `line` with a right checksum.
    fn sum(line: &str) -> String {
        let s: u32 = line[..LINE - 1].bytes().map(|c| if c.is_ascii_digit() { u32::from(c - b'0') } else { u32::from(c == b'-') }).sum();
        format!("{}{}", &line[..LINE - 1], s % 10)
    }

    fn iss() -> Tle {
        parse(SAMPLE).unwrap().remove(0)
    }

    #[test]
    fn a_bulletin_gives_its_satellites_with_their_names() {
        let text = format!("\u{FEFF}SB KEPS @ AMSAT\r\n\r\nTo all radio amateurs\r\n\r\n{}/EX\r\n", SAMPLE.replace("SO-50\n", "0 SO-50 \n\n").replace('\n', "\r\n"));
        let t = parse(&text).unwrap();
        assert_eq!(t.iter().map(|t| (t.id, t.name.as_str())).collect::<Vec<_>>(), [(25544, "ISS (ZARYA)"), (27607, "SO-50"), (43017, "AO-91")]);
        assert_eq!(t, parse(SAMPLE).unwrap());
        assert!(t.iter().all(|t| t.check(NOW) == Ok(())));
    }

    #[test]
    fn a_text_that_is_not_orbit_data_is_refused_with_the_reason() {
        let iss: Vec<&str> = SAMPLE.lines().take(3).collect();
        for (text, want) in [
            (String::new(), Unreadable::Nothing),
            ("Channel,Name\n1,Local\n".into(), Unreadable::Nothing),
            (format!("{}\n{}\n", iss[0], iss[1]), Unreadable::NoSecondLine),
            (format!("{}\n{}\nAO-91\n{}\n", iss[0], iss[1], iss[2]), Unreadable::NoSecondLine),
            (format!("{}\n{}\n", iss[0], iss[2]), Unreadable::NoFirstLine),
            (SAMPLE.replace("1 27607U", "1 I7607U"), Unreadable::Number),
            (format!("{SAMPLE}{SAMPLE}"), Unreadable::Twice(25544)),
            (SAMPLE.replace("SO-50\n", ""), Unreadable::NoName(27607)),
        ] {
            assert_eq!(parse(&text), Err(want), "{text}");
        }
    }

    /// `t` with its number written as `field` in both lines, and right checksums.
    fn numbered(t: &Tle, field: &str) -> Tle {
        let line = |l: &str| sum(&format!("{}{field}{}", &l[..2], &l[7..]));
        Tle { id: catalog_number(field).unwrap_or(0), name: "NEW".into(), line1: line(&t.line1), line2: line(&t.line2) }
    }

    #[test]
    fn a_catalog_number_above_99999_has_a_letter_in_front() {
        // RadioFoundry's own examples (satellite.md)
        for (field, id) in [("00005", 5), ("99999", 99_999), ("A0000", 100_000), ("A1101", 101_101), ("H9999", 179_999), ("J0000", 180_000), ("N9999", 229_999), ("P0000", 230_000), ("Z9999", MAX_ID)] {
            assert_eq!(catalog_number(field), Some(id), "{field}");
        }
        for field in ["I0000", "O0000", "a1101", "AA101", "1A101", "A110", "A11011", " 1101", "\u{c9}101", "", "A 101"] {
            assert_eq!(catalog_number(field), None, "{field}");
        }
    }

    #[test]
    fn a_satellite_with_a_letter_in_its_number_does_not_keep_the_others_out() {
        let new = numbered(&iss(), "A1101");
        let text = format!("NEW\n{}\n{}\n{SAMPLE}", new.line1, new.line2);
        let t = parse(&text).unwrap();
        assert_eq!(t.iter().map(|t| t.id).collect::<Vec<_>>(), [101_101, 25544, 27607, 43017]);
        assert_eq!((&t[0], t[0].check(NOW)), (&new, Ok(())));
        assert_eq!(choose(&t, DEFAULT_CHOSEN, NOW), choose(&parse(SAMPLE).unwrap(), DEFAULT_CHOSEN, NOW));
        // the number is still the one of both lines
        assert_eq!(Tle { line2: numbered(&iss(), "A1102").line2, ..new.clone() }.check(NOW), Err(Bad::Numbers));
        assert_eq!(Tle { id: 1101, ..new.clone() }.check(NOW), Err(Bad::Numbers));
        assert_eq!(Tle { id: MAX_ID + 1, ..new }.check(NOW), Err(Bad::Name));
        assert_eq!(parse(&text.replace("SO-50", "").replace("1 27607U", "1 A1101U")), Err(Unreadable::Twice(101_101)));
    }

    #[test]
    fn the_moment_of_the_orbit_data_is_the_radios() {
        // the value RadioFoundry's own tests expect of the radio
        assert_eq!(iss().epoch(), Ok(1_794_545_852));
        let at = |epoch: &str| Tle { line1: format!("1 25544U 98067A   {epoch}  .00008559"), ..iss() }.epoch();
        assert_eq!(at("70001.00000000"), Ok(0));
        assert_eq!(at("00060.50000000"), Ok(951_825_600), "2000-02-29, a leap year");
        assert_eq!(at("24366.99999999"), Ok(1_735_689_599));
        assert_eq!(at("57001.00000000"), Ok(-410_227_200));
        for bad in ["26366.00000000", "26000.00000000", "24367.00000000", "26 17.20662175", "26317,20662175", "26317.2066217 "] {
            assert_eq!(at(bad), Err(Bad::Epoch), "{bad}");
        }
        assert_eq!(Tle { line1: "1 25544U".into(), ..iss() }.epoch(), Err(Bad::Epoch));
    }

    #[test]
    fn orbit_data_is_checked_before_it_goes_anywhere() {
        let t = iss();
        let check = |f: &dyn Fn(&mut Tle)| {
            let mut t = t.clone();
            f(&mut t);
            t.check(NOW)
        };
        let line1 = |from: &str, to: &str| check(&|t| t.line1 = sum(&t.line1.replacen(from, to, 1)));
        let line2 = |from: &str, to: &str| check(&|t| t.line2 = sum(&t.line2.replacen(from, to, 1)));
        assert_eq!(check(&|_| ()), Ok(()));
        assert_eq!(check(&|t| t.name = "x".repeat(49)), Err(Bad::Name));
        assert_eq!(check(&|t| t.name = "x".repeat(48)), Ok(()));
        assert_eq!(check(&|t| t.name = "a\tb".into()), Err(Bad::Name));
        assert_eq!(check(&|t| t.line1 = t.line1.replacen("9990", "9991", 1)), Err(Bad::Checksum));
        assert_eq!(check(&|t| t.line2.push(' ')), Err(Bad::Checksum));
        assert_eq!(check(&|t| t.line2 = t.line2.replace("20.2588", "20.25\u{e9}")), Err(Bad::Checksum));
        assert_eq!(line2("25544", "25545"), Err(Bad::Numbers));
        assert_eq!(line1("25544U", "25544X"), Err(Bad::Line1));
        assert_eq!(line1(".00008559", "0.0008559"), Err(Bad::Line1));
        assert_eq!(line1("16132-3", "16132 3"), Err(Bad::Line1));
        assert_eq!(line2("51.6325", "5 .6325"), Err(Bad::Line2));
        assert_eq!(line2("0007349", " 007349"), Err(Bad::Line2));
        assert_eq!(line2("15.49346920", " 0.00000000"), Err(Bad::Orbit));
        assert_eq!(line2(" 51.6325", "180.0000"), Err(Bad::Orbit));
        assert_eq!(line2("282.6584", "360.0000"), Err(Bad::Orbit));
        assert_eq!(line1("26317.", "26366."), Err(Bad::Epoch));
    }

    #[test]
    fn old_orbit_data_and_data_from_ahead_of_the_clock_are_told_apart() {
        let (t, epoch) = (iss(), 1_794_545_852);
        for (now, want, days) in [
            (epoch - DAY - 1, Err(Bad::Future), 0),
            (epoch - DAY, Ok(()), 0),
            (epoch + DAY - 1, Ok(()), 0),
            (epoch + 2 * DAY, Ok(()), 2),
            (epoch + 30 * DAY, Ok(()), 30),
            (epoch + 30 * DAY + 1, Err(Bad::Old), 30),
            (epoch + 160 * DAY, Err(Bad::Old), 160),
        ] {
            assert_eq!((t.check(now), t.age_days(now)), (want, Ok(days)));
        }
    }

    #[test]
    fn the_chosen_satellites_come_in_the_order_the_radio_stores() {
        let data = parse(SAMPLE).unwrap();
        let e = choose(&data, [43017, 25544, 43017], NOW).unwrap();
        assert_eq!(e.iter().map(|e| (e.tle.id, e.satellite.name)).collect::<Vec<_>>(), [(25544, "ISS"), (43017, "AO-91")]);
        assert_eq!(choose(&data, [], NOW), Err(Refused::NoneChosen));
        assert_eq!(choose(&data, SATELLITES.iter().take(11).map(|s| s.id), NOW), Err(Refused::TooMany));
        assert_eq!(choose(&data, [25544, 40908, 67291], NOW), Err(Refused::Missing(vec![40908, 67291])));
        assert_eq!(choose(&data, [25544, 27607], NOW + 40 * DAY), Err(Refused::Bad(25544, Bad::Old)));
        // orbit data of a satellite the radio has no frequencies for
        let other = Tle { id: 7530, name: "AO-07".into(), ..iss() };
        assert_eq!(choose(&[other], [7530], NOW), Err(Refused::Missing(vec![7530])));
    }

    #[test]
    fn the_radios_bytes() {
        let e = choose(&parse(SAMPLE).unwrap(), DEFAULT_CHOSEN, NOW).unwrap();
        let b = orbit_bytes(&e);
        assert_eq!(b.len(), 3 * (5 + 2 * LINE) + "ISS (ZARYA)SO-50AO-91".len());
        assert_eq!(&b[..16], b"\xC8\x63\0\0\x0BISS (ZARYA)");
        assert_eq!(&b[16..16 + LINE], e[0].tle.line1.as_bytes());
        assert_eq!(freq_bytes(&e[0].satellite)[..], [0xC8, 0x63, 0, 0, 0x40, 0x4C, 0x18, 0x1A, 0x70, 0xA1, 0xB3, 0x08, 0x9E, 0x02]);
    }

    #[test]
    fn the_table_is_in_the_order_of_the_numbers_and_the_first_choice_is_in_it() {
        assert!(SATELLITES.windows(2).all(|w| w[0].id < w[1].id));
        assert!(DEFAULT_CHOSEN.iter().all(|id| SATELLITES.iter().any(|s| s.id == *id)));
        assert!(SATELLITES.iter().all(|s| s.tone == 0 || (600..=2600).contains(&s.tone)));
    }
}
