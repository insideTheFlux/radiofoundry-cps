// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! Sends FM satellites to a radio's satellite tracking: the debug link's SATELLITE command (RadioFoundry
//! `docs/spec/satellite.md` 6), as RadioFoundry's `site/static/js/satellite-radio.js` does. The radio takes the new set as a
//! whole at the end, or keeps the one it has. Its codeplug is not touched.

use crate::radio::{LinkError, Radio};
use rfcps_core::satellites::{freq_bytes, orbit_bytes, Entry};
use std::io::{Read, Write};

const SATELLITE: u8 = 0x26;
pub(crate) const INFO: u8 = 0;
pub(crate) const LIST: u8 = 1;
pub(crate) const DATA: u8 = 3;
pub(crate) const COMMIT: u8 = 4;
pub(crate) const ABORT: u8 = 5;
pub(crate) const REPLACE_BEGIN: u8 = 9;
/// Version 5's frequencies: all of them in one request.
pub(crate) const FREQS: u8 = 10;
pub(crate) const FREQS_GET: u8 = 11;
/// Version 6's: at most `FREQS_AT_ONCE` a request.
pub(crate) const FREQS_PART: u8 = 12;

const DATA_AT_ONCE: usize = 59;
const FREQS_AT_ONCE: usize = 4;
/// Answers of the radio that get lost cost a new start; this many starts, then it is an error.
const TRIES: usize = 3;

/// What a send is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SatStep {
    Checking,
    Sending,
    ReadingBack,
}

#[derive(Debug)]
pub enum SatError {
    /// The firmware was built without satellite tracking, or the radio has no memory for it.
    NotSupported,
    /// The firmware is from before frequencies could be sent.
    Old,
    /// More satellites than the radio takes at a time (this many).
    TooMany(usize),
    /// The satellites need bands the radio doesn't have; what it covers.
    Bands(String),
    /// The radio took the satellites, but gives back something else.
    Differs,
    /// The satellites were sent, but the radio could not be asked what it holds.
    Unchecked(LinkError),
    Link(LinkError),
}

impl std::fmt::Display for SatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SatError::NotSupported => write!(f, "This radio's firmware has no satellite tracking. Nothing was sent."),
            SatError::Old => write!(f, "This radio's firmware is too old to take satellites from here. Nothing was sent. Update it on RadioFoundry's website."),
            SatError::TooMany(n) => write!(f, "This radio takes at most {n} satellites. Nothing was sent. Choose fewer, or update the radio's firmware."),
            SatError::Bands(has) => write!(f, "These satellites need a radio with both 2 m and 70 cm, and this one covers {has}. Nothing was sent."),
            SatError::Differs => write!(f, "The radio took the satellites, but gives back something else. Send them again."),
            SatError::Unchecked(e) => write!(f, "The satellites were sent, but the radio could not be asked whether it has them: {e}."),
            SatError::Link(e) => write!(f, "Not sent: {e}. The radio still has the satellites it had."),
        }
    }
}

impl std::error::Error for SatError {}

impl From<LinkError> for SatError {
    fn from(e: LinkError) -> Self {
        SatError::Link(e)
    }
}

fn odd(what: &str, answer: &[u8]) -> SatError {
    SatError::Link(LinkError::Protocol(format!("{what} of {} bytes", answer.len())))
}

/// The frequency ranges in a view's `board.bands=` or `bands=` line; `None` when they can't be read.
fn ranges(text: &str) -> Option<Vec<(u32, u32)>> {
    let one = |r: &str| {
        let (low, high) = r.split_once('-')?;
        Some((low.parse().ok()?, high.parse().ok()?))
    };
    text.split(',').map(one).collect()
}

impl<P: Read + Write> Radio<P> {
    /// Replaces the radio's satellites with `set` (`rfcps_core::satellites::choose`) and reads them back. `step` hears what
    /// it is doing.
    pub fn write_satellites(&mut self, set: &[Entry], step: &mut dyn FnMut(SatStep)) -> Result<(), SatError> {
        step(SatStep::Checking);
        let info = match self.ask(SATELLITE, &[INFO]) {
            Err(LinkError::Status { status: 1 | 4, .. }) => return Err(SatError::NotSupported),
            r => r?,
        };
        let [version, low, high, _, _] = info[..] else { return Err(odd("a satellite INFO", &info)) };
        // a number with a letter in the lines (above 99999) is refused by the store before version 8
        if version < 5 || (version < 8 && set.iter().any(|e| e.tle.id > 99_999)) {
            return Err(SatError::Old);
        }
        let room = usize::from(u16::from_le_bytes([low, high])).min(if version < 6 { FREQS_AT_ONCE } else { usize::MAX });
        if set.len() > room {
            return Err(SatError::TooMany(room));
        }
        self.satellite_bands(set)?;
        let data = orbit_bytes(set);
        for _ in 0..TRIES {
            step(SatStep::Sending);
            // `None`: an answer got lost on its way. The radio changes nothing before COMMIT, and a new start drops what
            // it was sent so far.
            let Some(id) = self.send_satellites(version, set, &data)? else { continue };
            let mut commit = vec![COMMIT, id[0], id[1]];
            commit.extend_from_slice(&crc32fast::hash(&data).to_le_bytes());
            let answered = match self.request_once(SATELLITE, &commit, self.timeout) {
                Ok(a) => a.is_some(),
                Err(e @ LinkError::Status { .. }) => return Err(self.give_up(id, e)),
                // gone at the worst moment: the radio may have them or not
                Err(e) => return Err(SatError::Unchecked(e)),
            };
            step(SatStep::ReadingBack);
            if self.holds_satellites(set).map_err(SatError::Unchecked)? {
                return Ok(());
            }
            if answered {
                return Err(SatError::Differs);
            }
        }
        Err(LinkError::Timeout.into())
    }

    /// Sends the orbit data and the frequencies, but not the COMMIT that puts them in place. The transfer's number, or
    /// `None` when an answer got lost.
    fn send_satellites(&mut self, version: u8, set: &[Entry], data: &[u8]) -> Result<Option<[u8; 2]>, SatError> {
        let mut begin = vec![REPLACE_BEGIN];
        begin.extend_from_slice(&(set.len() as u16).to_le_bytes());
        begin.extend_from_slice(&(data.len() as u16).to_le_bytes());
        begin.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
        let Some(id) = self.request_once(SATELLITE, &begin, self.timeout)? else { return Ok(None) };
        let id: [u8; 2] = id[..].try_into().map_err(|_| odd("a transfer number", &id))?;
        let mut requests: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        for (i, part) in data.chunks(DATA_AT_ONCE).enumerate() {
            let at = i * DATA_AT_ONCE;
            let mut r = vec![DATA, id[0], id[1]];
            r.extend_from_slice(&(at as u16).to_le_bytes());
            r.extend_from_slice(part);
            requests.push((r, ((at + part.len()) as u16).to_le_bytes().to_vec()));
        }
        for (i, part) in set.chunks(FREQS_AT_ONCE).enumerate() {
            let mut r = if version < 6 {
                vec![FREQS, id[0], id[1], part.len() as u8]
            } else {
                vec![FREQS_PART, id[0], id[1], set.len() as u8, (i * FREQS_AT_ONCE) as u8, part.len() as u8]
            };
            r.extend(part.iter().flat_map(|e| freq_bytes(&e.satellite)));
            requests.push((r, Vec::new()));
        }
        for (request, want) in requests {
            match self.request_once(SATELLITE, &request, self.timeout) {
                Ok(None) => return Ok(None),
                Ok(Some(answer)) if answer == want => {}
                Ok(Some(answer)) => {
                    let e = LinkError::Protocol(format!("the answer {answer:02x?} to satellite request {}", request[0]));
                    return Err(self.give_up(id, e));
                }
                Err(e) => return Err(self.give_up(id, e)),
            }
        }
        Ok(Some(id))
    }

    /// Ends a transfer that can't go on. The radio drops it with the next one or when it is turned off, too.
    fn give_up(&mut self, id: [u8; 2], e: LinkError) -> SatError {
        if matches!(e, LinkError::Status { .. } | LinkError::Protocol(_)) {
            let _ = self.request(SATELLITE, &[ABORT, id[0], id[1]]);
        }
        e.into()
    }

    /// Refuses satellites outside the radio's bands. A radio that doesn't tell them refuses such frequencies itself.
    fn satellite_bands(&mut self, set: &[Entry]) -> Result<(), SatError> {
        let mut bands = None;
        // in the board section, and in the core section before view version 7 (debuglink.md 3.7)
        for (section, key) in [(28, "board.bands="), (0, "bands=")] {
            let text = match self.view(section) {
                Err(LinkError::Status { .. } | LinkError::Protocol(_)) => continue,
                t => t?,
            };
            if let Some(line) = text.lines().find_map(|l| l.strip_prefix(key)) {
                bands = ranges(line.trim());
                break;
            }
        }
        let Some(bands) = bands.filter(|b| !b.is_empty()) else { return Ok(()) };
        let covered = |hz: u32| bands.iter().any(|(low, high)| (*low..=*high).contains(&hz));
        if set.iter().all(|e| covered(e.satellite.rx_hz) && covered(e.satellite.tx_hz)) {
            return Ok(());
        }
        let mhz = |hz: u32| f64::from(hz) / 1e6;
        let list: Vec<String> = bands.iter().map(|(low, high)| format!("{} to {} MHz", mhz(*low), mhz(*high))).collect();
        Err(SatError::Bands(list.join(", ")))
    }

    /// Whether the radio's satellites are `set`: their numbers, the moments of their orbit data and their frequencies.
    fn holds_satellites(&mut self, set: &[Entry]) -> Result<bool, LinkError> {
        let mut orbits = vec![set.len() as u8];
        let mut freqs = orbits.clone();
        for e in set {
            orbits.extend_from_slice(&e.tle.id.to_le_bytes());
            orbits.extend_from_slice(&(e.tle.epoch().unwrap_or(0) as u32).to_le_bytes());
            freqs.extend_from_slice(&freq_bytes(&e.satellite));
        }
        Ok(self.ask(SATELLITE, &[LIST, 0, 0])? == orbits && self.ask(SATELLITE, &[FREQS_GET])? == freqs)
    }
}
