// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! A software radio: speaks the debug link and the fast codeplug protocol's read side over a byte stream, from an
//! image in memory. For tests and for trying the app without a radio.

use crate::fast::BLANK_CRC;
use crate::frame::{self, Parsed};
use crate::satellites::{ABORT, COMMIT, DATA, FREQS, FREQS_GET, FREQS_PART, INFO, LIST, REPLACE_BEGIN};
use rfcps_core::iddb::AREA1;
use rfcps_core::image::{read_blocks, BLOCK};
use rfcps_core::satellites::{Tle, FREQ_BYTES};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

struct Open {
    addr: usize,
    format: u8,
    crc: u32,
    /// A patch's base CRC-32.
    base_crc: u32,
    stream: Vec<u8>,
}

struct Session {
    staged: bool,
    open: Option<Open>,
    staged_blocks: Vec<(usize, Vec<u8>)>,
    blocks: u16,
}

pub struct FakeRadio {
    image: Vec<u8>,
    session: Option<Session>,
    done: bool,
    rx: Vec<u8>,
    tx: VecDeque<u8>,
    /// Report a wrong CRC-32 on the next block read, once (the host should read the block again).
    pub corrupt_next_read: bool,
    /// Frames received, for tests.
    pub requests: usize,
    /// Offer staged writes (a staging area of this many blocks); 0 for none, as on a DM-32UV.
    pub stage_max: u16,
    /// Report this INFO layout instead (protocol version, EEPROM image size, flash image start, image end), to test an
    /// editor against a radio whose layout differs.
    pub info_layout: Option<(u8, u32, u32, u32)>,
    /// Refuse the next END with this reason, once (the host should send the block again).
    pub refuse_next_end: Option<u8>,
    /// The `features=` list VERSION reports.
    pub features: String,
    /// Serve and take the blocks of the ID database too (a radio whose image reaches that far).
    pub serve_iddb: bool,
    /// The blocks written so far, in order.
    pub written_blocks: Vec<usize>,
    /// How many bytes of a block INFO says a request may carry.
    pub data_per_write: u8,
    /// Take patch blocks (INFO flag bit 2); a radio without it refuses format 3 as a bad argument.
    pub patch_blocks: bool,
    /// The blocks that arrived as patches, in order.
    pub patched_blocks: Vec<usize>,
    /// Change the block at this address the moment its patch's BLOCK is accepted (the VFO moving while a patch decodes).
    pub change_before_end: Option<usize>,
    /// Handle this many requests without sending their replies, as the AT32 AT-D578UV loses the reply to the first
    /// request after a program opens its port.
    pub drop_replies: usize,
    /// Handle the request with this number (1 = the first) without sending its reply, as the AT32 AT-D578UV on
    /// Windows can lose a reply in the middle of a read.
    pub drop_reply_to: Option<usize>,
    /// Never hear the request with this number: it got lost on its way to the radio.
    pub drop_request: Option<usize>,
    /// Handle the next END without sending its reply, once.
    pub drop_next_end_reply: bool,
    /// End a write session this long after its last codeplug request, as a radio does after 10 s (cps-fast.md 3.4); `None`
    /// never does. A ping doesn't count as one.
    pub session_life: Option<Duration>,
    last_codeplug: Instant,
    /// What the settings region holds, as STORAGE INFO says it: 1 RadioFoundry's records, 2 another firmware's data, 0 the
    /// flash did not start. Anything but 1 refuses every write.
    pub region: u8,
    /// Know the STORAGE command.
    pub storage_command: bool,
    /// Hold back the reply to the request with this number until the next reply is sent, then send both: what a
    /// computer's USB driver does with a transfer that never gets its end marker.
    pub hold_reply_to: Option<usize>,
    held: Vec<u8>,
    /// Damage the reply to the request with this number: these bits of this byte of it.
    pub damage_reply_to: Option<(usize, usize, u8)>,
    /// Hear nothing from the request with this number on: the cable is out.
    pub gone_from: Option<usize>,
    /// Hear nothing of the requests with these numbers: a plug that loses its contact for a moment, or a bad line.
    pub deaf: Vec<usize>,
    /// Its satellite tracking.
    pub satellites: FakeSatellites,
}

impl FakeRadio {
    pub fn new(image: &[u8]) -> Self {
        Self {
            image: image.to_vec(),
            session: None,
            done: false,
            rx: Vec::new(),
            tx: VecDeque::new(),
            corrupt_next_read: false,
            requests: 0,
            stage_max: 0,
            info_layout: None,
            refuse_next_end: None,
            features: "FM,DMR,CPS_FAST".into(),
            serve_iddb: false,
            written_blocks: Vec::new(),
            data_per_write: 61,
            patch_blocks: false,
            patched_blocks: Vec::new(),
            change_before_end: None,
            drop_replies: 0,
            drop_reply_to: None,
            drop_request: None,
            drop_next_end_reply: false,
            session_life: None,
            last_codeplug: Instant::now(),
            region: 1,
            storage_command: true,
            hold_reply_to: None,
            held: Vec::new(),
            damage_reply_to: None,
            gone_from: None,
            deaf: Vec::new(),
            satellites: FakeSatellites::default(),
        }
    }

    /// The radio's image as it is now.
    pub fn image(&self) -> &[u8] {
        &self.image
    }

    /// Changes a byte of the radio's image, as a person using the radio would.
    pub fn poke(&mut self, addr: usize, v: u8) {
        self.image[addr] = v;
    }

    fn block(&self, addr: usize) -> Option<&[u8]> {
        (addr.is_multiple_of(BLOCK)
            && addr + BLOCK <= self.image.len()
            && (read_blocks().contains(&addr) || (self.serve_iddb && addr >= AREA1)))
        .then(|| &self.image[addr..addr + BLOCK])
    }

    fn reply(&mut self, cmd: u8, seq: u8, payload: Vec<u8>) {
        if self.drop_replies > 0 {
            self.drop_replies -= 1;
            return;
        }
        if self.drop_reply_to == Some(self.requests) {
            self.drop_reply_to = None;
            return;
        }
        if self.hold_reply_to == Some(self.requests) {
            self.hold_reply_to = None;
            self.held = frame::encode(cmd | 0x80, seq, &payload);
            return;
        }
        let held = std::mem::take(&mut self.held);
        self.tx.extend(held);
        let mut reply = frame::encode(cmd | 0x80, seq, &payload);
        if let Some((_, byte, bits)) = self.damage_reply_to.take_if(|(n, ..)| *n == self.requests) {
            let last = reply.len() - 1;
            reply[byte.min(last)] ^= bits;
        }
        self.tx.extend(reply);
    }

    fn handle(&mut self, cmd: u8, seq: u8, p: &[u8]) {
        self.requests += 1;
        if self.gone_from.is_some_and(|n| self.requests >= n) || self.deaf.contains(&self.requests) {
            return;
        }
        if self.drop_request == Some(self.requests) {
            self.drop_request = None;
            return;
        }
        if cmd == 0x1C {
            if self.session_life.is_some_and(|life| self.last_codeplug.elapsed() > life) {
                self.session = None;
            }
            self.last_codeplug = Instant::now();
        }
        match (cmd, p.first()) {
            (0x01, _) => {
                let mut r = vec![0];
                r.extend_from_slice(p);
                self.reply(cmd, seq, r);
            }
            (0x02, _) => {
                let mut r = vec![0];
                r.extend_from_slice(format!("proto=1\nboard=FAKE\nfeatures={}\n", self.features).as_bytes());
                self.reply(cmd, seq, r);
            }
            (0x1F, _) if p.len() == 4 => {
                // the radio's lookup in the database its image holds
                let id = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                let h = rfcps_core::iddb::read_header(&self.image);
                let mut r = vec![0, h.as_ref().map_or(0, |h| h.format)];
                r.extend_from_slice(&h.as_ref().map_or(0, |h| h.count).to_le_bytes());
                let hit = if id == 0 { None } else { rfcps_core::iddb::read(&self.image).into_iter().find(|x| x.id == id) };
                r.push(u8::from(hit.is_some()));
                if let Some(x) = hit {
                    r.extend_from_slice(x.text.as_bytes());
                }
                self.reply(cmd, seq, r);
            }
            (0x1C, Some(0)) => {
                let (ver, ee, fl, end) =
                    self.info_layout
                        .unwrap_or((1, 0x10000, 0x20000, self.image.len() as u32));
                let mut r = vec![0, ver, (u8::from(self.region == 1) << 1) | u8::from(self.stage_max > 0) | (u8::from(self.patch_blocks) << 2)];
                r.extend_from_slice(&(BLOCK as u16).to_le_bytes());
                r.extend_from_slice(&[16, self.data_per_write]);
                r.extend_from_slice(&1000u16.to_le_bytes());
                for v in [ee, fl, end, 0x700000] {
                    r.extend_from_slice(&v.to_le_bytes());
                }
                r.extend_from_slice(&self.stage_max.to_le_bytes());
                self.reply(cmd, seq, r);
            }
            (0x1C, Some(1)) if p.len() == 6 => {
                let addr = u32::from_le_bytes([p[1], p[2], p[3], p[4]]) as usize;
                let n = usize::from(p[5]);
                let blocks: Option<Vec<&[u8]>> =
                    (0..n).map(|i| self.block(addr + i * BLOCK)).collect();
                let Some(blocks) = blocks.filter(|_| (1..=16).contains(&n)) else {
                    return self.reply(cmd, seq, vec![7, 1]);
                };
                let mut mask = 0u16;
                let mut crcs = Vec::new();
                for (i, b) in blocks.iter().enumerate() {
                    if b.iter().all(|&x| x == 0xFF) {
                        mask |= 1 << i;
                    }
                    crcs.push(crc32fast::hash(b));
                }
                let mut r = vec![0];
                r.extend_from_slice(&(addr as u32).to_le_bytes());
                r.push(n as u8);
                r.extend_from_slice(&mask.to_le_bytes());
                for c in crcs {
                    r.extend_from_slice(&c.to_le_bytes());
                }
                self.reply(cmd, seq, r);
            }
            (0x1C, Some(2)) if p.len() == 7 => {
                let addr = u32::from_le_bytes([p[1], p[2], p[3], p[4]]) as usize;
                let offset = usize::from(u16::from_le_bytes([p[5], p[6]]));
                let Some(block) = self.block(addr) else {
                    return self.reply(cmd, seq, vec![7, 1]);
                };
                let mut r = vec![0];
                r.extend_from_slice(&(addr as u32).to_le_bytes());
                if block.iter().all(|&x| x == 0xFF) {
                    r.push(2);
                    r.extend_from_slice(&0u16.to_le_bytes());
                    r.extend_from_slice(&BLANK_CRC.to_le_bytes());
                    r.extend_from_slice(&0u16.to_le_bytes());
                    r.push(0);
                } else {
                    let stream = lz4_flex::block::compress(block);
                    if offset > stream.len() {
                        return self.reply(cmd, seq, vec![2]);
                    }
                    let mut crc = crc32fast::hash(block);
                    if self.corrupt_next_read {
                        self.corrupt_next_read = false;
                        crc ^= 1;
                    }
                    r.push(1);
                    r.extend_from_slice(&(stream.len() as u16).to_le_bytes());
                    r.extend_from_slice(&crc.to_le_bytes());
                    r.extend_from_slice(&(offset as u16).to_le_bytes());
                    r.push(0);
                    r.extend_from_slice(&stream[offset..stream.len().min(offset + 1000)]);
                }
                self.reply(cmd, seq, r);
            }
            (0x0F, Some(0)) if self.storage_command => {
                let mut r = vec![0, self.region, 0];
                r.extend_from_slice(&[0; 25]);
                self.reply(cmd, seq, r);
            }
            (0x1C, Some(3)) if p.len() == 2 => {
                if self.session.is_some() {
                    return self.reply(cmd, seq, vec![7, 6]);
                }
                if self.region != 1 {
                    return self.reply(cmd, seq, vec![7, 2]);
                }
                if p[1] == 1 && self.stage_max == 0 {
                    return self.reply(cmd, seq, vec![7, 3]);
                }
                self.session = Some(Session {
                    staged: p[1] == 1,
                    open: None,
                    staged_blocks: Vec::new(),
                    blocks: 0,
                });
                self.done = false;
                let mut r = vec![0];
                r.extend_from_slice(&(if p[1] == 1 { self.stage_max } else { 0 }).to_le_bytes());
                self.reply(cmd, seq, r);
            }
            (0x1C, Some(4)) if p.len() == 12 || p.len() == 16 => {
                let addr = u32::from_le_bytes([p[1], p[2], p[3], p[4]]) as usize;
                let allowed = self.block(addr).is_some();
                if self.session.is_none() {
                    return self.reply(cmd, seq, vec![7, 6]);
                }
                if !allowed {
                    return self.reply(cmd, seq, vec![7, 1]);
                }
                let crc = u32::from_le_bytes([p[8], p[9], p[10], p[11]]);
                let format = p[5];
                let patch = format == 3;
                // a patch needs 4 more bytes and a radio that takes patches; any other format has exactly 12
                if patch != (p.len() == 16) || (patch && !self.patch_blocks) {
                    return self.reply(cmd, seq, vec![2]);
                }
                let base_crc = if patch { u32::from_le_bytes([p[12], p[13], p[14], p[15]]) } else { 0 };
                if patch && crc32fast::hash(&self.image[addr..addr + BLOCK]) != base_crc {
                    return self.reply(cmd, seq, vec![7, 10]);
                }
                let sess = self.session.as_mut().expect("checked above");
                sess.open = Some(Open {
                    addr,
                    format,
                    crc,
                    base_crc,
                    stream: Vec::new(),
                });
                if patch && self.change_before_end == Some(addr) {
                    self.change_before_end = None;
                    self.image[addr] ^= 0xFF;
                }
                self.reply(cmd, seq, vec![0]);
            }
            (0x1C, Some(5)) if p.len() >= 3 => {
                let offset = usize::from(u16::from_le_bytes([p[1], p[2]]));
                let Some(open) = self.session.as_mut().and_then(|s| s.open.as_mut()) else {
                    return self.reply(cmd, seq, vec![7, 6]);
                };
                if offset > open.stream.len() {
                    return self.reply(cmd, seq, vec![7, 8]);
                }
                if offset + p[3..].len() > open.stream.len() {
                    open.stream.truncate(offset);
                    open.stream.extend_from_slice(&p[3..]);
                }
                let got = open.stream.len() as u16;
                let mut r = vec![0];
                r.extend_from_slice(&got.to_le_bytes());
                self.reply(cmd, seq, r);
            }
            (0x1C, Some(6)) => {
                if let Some(reason) = self.refuse_next_end.take() {
                    if let Some(s) = self.session.as_mut() {
                        s.open = None;
                    }
                    return self.reply(cmd, seq, vec![7, reason]);
                }
                let Some(open) = self.session.as_mut().and_then(|s| s.open.take()) else {
                    return self.reply(cmd, seq, vec![7, 6]);
                };
                let data = if open.format == 2 {
                    vec![0xFF; BLOCK]
                } else if open.format == 3 {
                    // the base is read again as the stream decodes: a block that changed since BLOCK is refused as BASE
                    let base = &self.image[open.addr..open.addr + BLOCK];
                    if crc32fast::hash(base) != open.base_crc {
                        return self.reply(cmd, seq, vec![7, 10]);
                    }
                    match lz4_flex::block::decompress_with_dict(&open.stream, BLOCK, base) {
                        Ok(d) if d.len() == BLOCK => d,
                        _ => return self.reply(cmd, seq, vec![7, 8]),
                    }
                } else {
                    match lz4_flex::block::decompress(&open.stream, BLOCK) {
                        Ok(d) if d.len() == BLOCK => d,
                        _ => return self.reply(cmd, seq, vec![7, 8]),
                    }
                };
                if crc32fast::hash(&data) != open.crc {
                    return self.reply(cmd, seq, vec![7, 7]);
                }
                if open.format == 3 {
                    self.patched_blocks.push(open.addr);
                }
                let sess = self.session.as_mut().unwrap();
                sess.blocks += 1;
                if sess.staged {
                    sess.staged_blocks.push((open.addr, data));
                } else {
                    self.image[open.addr..open.addr + BLOCK].copy_from_slice(&data);
                    self.written_blocks.push(open.addr);
                }
                if std::mem::take(&mut self.drop_next_end_reply) {
                    return;
                }
                self.reply(cmd, seq, vec![0]);
            }
            (0x1C, Some(7)) => {
                let Some(sess) = self.session.take() else {
                    return self.reply(cmd, seq, vec![7, 6]);
                };
                for (addr, data) in sess.staged_blocks {
                    self.image[addr..addr + BLOCK].copy_from_slice(&data);
                    self.written_blocks.push(addr);
                }
                self.done = true;
                self.reply(cmd, seq, vec![0]);
            }
            (0x1C, Some(8)) => {
                let (state, mode, blocks) = match &self.session {
                    Some(s) => (
                        if s.open.is_some() { 2 } else { 1 },
                        u8::from(s.staged),
                        s.blocks,
                    ),
                    None => (if self.done { 4 } else { 0 }, 0, 0),
                };
                let mut r = vec![0, state, mode];
                r.extend_from_slice(&blocks.to_le_bytes());
                r.extend_from_slice(&0u16.to_le_bytes());
                r.push(0);
                self.reply(cmd, seq, r);
            }
            (0x1C, Some(9)) => {
                self.session = None;
                self.reply(cmd, seq, vec![0]);
            }
            (0x1C, _) => self.reply(cmd, seq, vec![2]),
            (0x09, Some(&section)) => {
                let r = self.satellites.view(section);
                self.reply(cmd, seq, r);
            }
            (0x26, _) => {
                let r = self.satellites.answer(p);
                self.reply(cmd, seq, r);
            }
            _ => self.reply(cmd, seq, vec![1]),
        }
    }
}

impl Write for FakeRadio {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.rx.extend_from_slice(buf);
        loop {
            match frame::parse(&self.rx, frame::MAX_REQUEST) {
                Parsed::Frame(f, used) => {
                    self.rx.drain(..used);
                    self.handle(f.cmd, f.seq, &f.payload);
                }
                Parsed::Bad(n) => {
                    self.rx.drain(..n);
                }
                Parsed::Need => break,
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for FakeRadio {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.tx.is_empty() {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        let n = buf.len().min(self.tx.len());
        for b in buf.iter_mut().take(n) {
            *b = self.tx.pop_front().unwrap();
        }
        Ok(n)
    }
}

/// The radio's side of the SATELLITE command (RadioFoundry `docs/spec/satellite.md` 6).
#[derive(Clone, Debug)]
pub struct FakeSatellites {
    /// The protocol version INFO gives; 0 for firmware without the command.
    pub version: u8,
    /// The `(section, line)` that gives the bands.
    pub bands: (u8, String),
    /// Its satellites' numbers and the moments of their orbit data, as LIST gives them.
    pub orbits: Vec<(u32, u32)>,
    /// Its satellites' frequencies, as FREQS_GET gives them.
    pub freqs: Vec<u8>,
    /// How many sets were put in place.
    pub commits: usize,
    /// Every request, in order.
    pub requests: Vec<Vec<u8>>,
    /// The view sections asked for, in order.
    pub views: Vec<u8>,
    /// Answer this request of the command (its first byte) with this status.
    pub refuse: Option<(u8, u8)>,
    /// Say a set is in place, but keep the old one.
    pub keep_old: bool,
    next: u16,
    open: Option<Transfer>,
}

#[derive(Clone, Debug, Default)]
struct Transfer {
    id: u16,
    count: usize,
    len: usize,
    crc: u32,
    data: Vec<u8>,
    freqs: Vec<u8>,
}

impl Default for FakeSatellites {
    fn default() -> Self {
        Self {
            version: 7,
            bands: (28, "board.bands=136000000-174000000,400000000-480000000".into()),
            orbits: Vec::new(),
            freqs: Vec::new(),
            commits: 0,
            requests: Vec::new(),
            views: Vec::new(),
            refuse: None,
            keep_old: false,
            next: 41,
            open: None,
        }
    }
}

impl FakeSatellites {
    pub fn view(&mut self, section: u8) -> Vec<u8> {
        self.views.push(section);
        let mut r = vec![0; 6];
        let line = if self.bands.0 == section { self.bands.1.as_str() } else { "" };
        r.extend_from_slice(format!("section={section}\nx=1\n{line}\n").as_bytes());
        r
    }

    /// The satellites in a transfer's orbit data, when it is whole and in order.
    fn orbits_of(t: &Transfer) -> Option<Vec<(u32, u32)>> {
        let (mut out, mut d) = (Vec::new(), &t.data[..]);
        while let [a, b, c, e, n, rest @ ..] = d {
            let (name, rest) = rest.split_at_checked(usize::from(*n))?;
            let (lines, rest) = rest.split_at_checked(138)?;
            let text = |b: &[u8]| String::from_utf8(b.to_vec()).ok();
            let id = u32::from_le_bytes([*a, *b, *c, *e]);
            let tle = Tle { id, name: text(name)?, line1: text(&lines[..69])?, line2: text(&lines[69..])? };
            out.push((id, u32::try_from(tle.epoch().ok()?).ok()?));
            d = rest;
        }
        let ordered = out.windows(2).all(|w| w[0].0 < w[1].0);
        (d.is_empty() && ordered && out.len() == t.count && crc32fast::hash(&t.data) == t.crc).then_some(out)
    }

    pub fn answer(&mut self, p: &[u8]) -> Vec<u8> {
        self.requests.push(p.to_vec());
        let Some(&op) = p.first().filter(|_| self.version > 0) else { return vec![1] };
        if let Some((_, status)) = self.refuse.filter(|(o, _)| *o == op) {
            return vec![status];
        }
        let word = |at: usize| u16::from_le_bytes([p[at], p[at + 1]]);
        let mine = |t: &Option<Transfer>| t.as_ref().is_some_and(|t| p.len() >= 3 && t.id == word(1));
        let mut r = vec![0];
        match op {
            INFO if p.len() == 1 => r.extend_from_slice(&[self.version, 10, 0, self.orbits.len() as u8, 0]),
            LIST if p == [LIST, 0, 0] => {
                r.push(self.orbits.len() as u8);
                for (id, epoch) in &self.orbits {
                    r.extend_from_slice(&id.to_le_bytes());
                    r.extend_from_slice(&epoch.to_le_bytes());
                }
            }
            REPLACE_BEGIN if p.len() == 9 => {
                self.next += 1;
                let crc = u32::from_le_bytes([p[5], p[6], p[7], p[8]]);
                self.open = Some(Transfer { id: self.next, count: word(1).into(), len: word(3).into(), crc, ..Default::default() });
                r.extend_from_slice(&self.next.to_le_bytes());
            }
            DATA if p.len() > 5 && p.len() <= 64 && mine(&self.open) => {
                let t = self.open.as_mut().unwrap();
                if usize::from(word(3)) != t.data.len() || t.data.len() + p.len() - 5 > t.len {
                    return vec![2];
                }
                t.data.extend_from_slice(&p[5..]);
                r.extend_from_slice(&(t.data.len() as u16).to_le_bytes());
            }
            FREQS | FREQS_PART if mine(&self.open) && p.len() > 4 => {
                let t = self.open.as_mut().unwrap();
                let (total, start, n, bytes) = if op == FREQS { (p[3], 0, p[3], &p[4..]) } else { (p[3], p[4], p[5], &p[6..]) };
                let fits = usize::from(total) == t.count
                    && t.freqs.len() == usize::from(start) * FREQ_BYTES
                    && (1..=4).contains(&n)
                    && bytes.len() == usize::from(n) * FREQ_BYTES
                    && (op == FREQS || self.version >= 6);
                if !fits || t.data.len() != t.len {
                    return vec![2];
                }
                t.freqs.extend_from_slice(bytes);
            }
            COMMIT if p.len() == 7 && mine(&self.open) => {
                let t = self.open.take().unwrap();
                let ids: Vec<u32> = t.freqs.as_chunks::<FREQ_BYTES>().0.iter().map(|f| u32::from_le_bytes([f[0], f[1], f[2], f[3]])).collect();
                match Self::orbits_of(&t) {
                    Some(o) if p[3..] == t.crc.to_le_bytes() && o.iter().map(|x| x.0).eq(ids) => {
                        if !self.keep_old {
                            (self.orbits, self.freqs) = (o, t.freqs);
                        }
                        self.commits += 1;
                    }
                    _ => return vec![7],
                }
            }
            ABORT if mine(&self.open) => self.open = None,
            FREQS_GET if p.len() == 1 => {
                r.push((self.freqs.len() / FREQ_BYTES) as u8);
                r.extend_from_slice(&self.freqs);
            }
            _ => return vec![7],
        }
        r
    }
}
