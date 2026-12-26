// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! A radio on a serial port: frames out, frames in, a status byte checked on every reply.

use crate::frame::{self, Frame, Parsed};
use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum LinkError {
    Io(io::Error),
    /// No reply in time.
    Timeout,
    /// The radio answered with a status other than 0 (and a reason byte for a refusal).
    Status {
        status: u8,
        reason: Option<u8>,
    },
    /// A reply that makes no sense (a length, a CRC, a stream that does not decode).
    Protocol(String),
    /// The radio's codeplug is not what it was when it was read, so a write would overwrite someone's change.
    RadioChanged(usize),
    /// A write finished but reading the radio back gave something else.
    VerifyFailed(usize),
    /// A write stopped for this reason when some of it may already be in the radio's codeplug.
    Incomplete(Box<LinkError>),
    /// The radio's image layout is not the one this editor reads and writes (its INFO reply says so), so nothing was
    /// read or written.
    Layout(String),
    /// The codeplug's settings area and the radio's keys don't fit together (the area is full).
    Settings(&'static str),
    /// The ID database reaches past the end of the radio's image (the address it needs, the radio's end).
    IddbTooBig(usize, u32),
    /// The person stopped a read. Nothing was changed on the radio.
    Stopped,
    /// The radio stores no codeplug yet: another firmware's data is where it keeps its settings (settings-store.md 5).
    Unprepared,
    /// The radio stores nothing: its flash memory did not start.
    NoFlash,
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LinkError::Io(e) => write!(f, "serial port: {e}"),
            LinkError::Layout(m) => write!(f, "this radio's codeplug layout is not supported: {m}. Nothing was read or written. If you would like it supported, please report this message with the radio's model and firmware version."),
            LinkError::IddbTooBig(need, end) => write!(
                f,
                "the ID database needs the radio's image up to {need:#x}, which ends at {end:#x}"
            ),
            LinkError::Settings(e) => write!(f, "the codeplug's settings area: {e}"),
            LinkError::Timeout => write!(f, "the radio did not answer"),
            LinkError::Stopped => write!(f, "stopped; nothing was read"),
            LinkError::Unprepared => write!(f, "This radio isn't prepared for RadioFoundry yet, so it can't store a codeplug: the original firmware's data is still where RadioFoundry keeps its settings. Nothing was written.\n\nTo prepare it, open the Codeplug Editor on RadioFoundry's website, choose Write to Radio and then Prepare Radio. It offers a write after that: cancel it. From then on this editor can write to the radio."),
            LinkError::NoFlash => write!(f, "This radio's memory did not start, so it can't store a codeplug. Nothing was written. Turn the radio off and on, then try again."),
            LinkError::Status {
                status,
                reason: None,
            } => write!(f, "the radio answered status {status}"),
            LinkError::Status {
                status,
                reason: Some(r),
            } => write!(f, "the radio refused (status {status}, reason {r})"),
            LinkError::Protocol(m) => write!(f, "unexpected reply: {m}"),
            LinkError::RadioChanged(n) => write!(f, "the radio's codeplug has changed since it was read ({n} blocks differ); read it again"),
            LinkError::VerifyFailed(n) => write!(f, "the radio does not hold what was written ({n} blocks differ)"),
            LinkError::Incomplete(why) => write!(f, "{why}. The codeplug on the radio may be incomplete: check that the radio is on and its cable is in, then write it again"),
        }
    }
}

impl std::error::Error for LinkError {}

impl From<io::Error> for LinkError {
    fn from(e: io::Error) -> Self {
        if matches!(
            e.kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ) {
            LinkError::Timeout
        } else {
            LinkError::Io(e)
        }
    }
}

pub type Result<T> = std::result::Result<T, LinkError>;

const CMD_PING: u8 = 0x01;

/// A radio's answer to VERSION. A line it did not send is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Version {
    pub board: String,
    /// The commit its firmware was built from.
    pub git: String,
    pub features: Vec<String>,
    /// The whole answer.
    pub text: String,
}

/// One request and what became of it, for a log: never the data in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exchange {
    pub cmd: u8,
    /// Which of a command's operations, for the commands that have several.
    pub op: Option<u8>,
    pub outcome: Outcome,
    pub ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// An answer of this many bytes.
    Ok(usize),
    Status(u8, Option<u8>),
    /// The radio is there, but the answer or the request got lost.
    Lost,
    /// The radio said nothing at all.
    Silent,
    /// The port failed, or the answer made no sense.
    Failed,
}

pub struct Radio<P> {
    port: P,
    seq: u8,
    buf: Vec<u8>,
    /// How long to wait for a reply. The end of a block's write is given two and a half times as long.
    pub timeout: Duration,
    /// Where `RFCPS_TRACE` asks for a log of the link's traffic, if anywhere.
    trace: Option<(std::fs::File, Instant)>,
    /// Ping when a reply is late (`exchange`); off while `settle` sends its own pings.
    nudge: bool,
    /// The radio answered the last request, with that reply or a ping's.
    heard: bool,
    watch: Option<Watch>,
}

/// Hears every request on the link when it is over.
pub type Watch = Box<dyn FnMut(Exchange) + Send>;

impl<P: Read + Write> Radio<P> {
    pub fn new(port: P) -> Self {
        Self {
            port,
            seq: 0,
            buf: Vec::new(),
            timeout: Duration::from_secs(2),
            trace: None,
            nudge: true,
            heard: false,
            watch: None,
        }
    }

    /// Tells `f` what became of every request from now on.
    pub fn watch(&mut self, f: Watch) {
        self.watch = Some(f);
    }

    /// Logs the link's traffic to `path` (appended): each frame sent and each run of bytes received, with the time
    /// since the log started. For finding out what a radio does on a computer where the editor can't be debugged.
    pub fn trace_to(&mut self, path: &std::path::Path) -> io::Result<()> {
        let f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
        self.trace = Some((f, Instant::now()));
        self.log(format_args!("trace started"));
        Ok(())
    }

    fn log(&mut self, what: std::fmt::Arguments) {
        if let Some((f, t0)) = &mut self.trace {
            let _ = writeln!(f, "{:>9.3} {what}", t0.elapsed().as_secs_f64());
        }
    }

    fn send(&mut self, cmd: u8, seq: u8, payload: &[u8]) -> Result<()> {
        let frame = frame::encode(cmd, seq, payload);
        self.log(format_args!("send cmd {cmd:#04x} seq {seq} frame {} bytes, first {:02x?}", frame.len(), &payload[..payload.len().min(8)]));
        self.port.write_all(&frame)?;
        self.port.flush()?;
        Ok(())
    }

    pub fn into_inner(self) -> P {
        self.port
    }

    /// The port, for a test to reach the software radio behind it.
    pub fn port_mut(&mut self) -> &mut P {
        &mut self.port
    }

    /// Sends one command and returns the reply payload after its status byte.
    pub fn request(&mut self, cmd: u8, payload: &[u8]) -> Result<Vec<u8>> {
        self.request_once(cmd, payload, self.timeout)?.ok_or(LinkError::Timeout)
    }

    /// `request` for a command that changes nothing on the radio: sent again when its answer got lost, up to twice.
    pub(crate) fn ask(&mut self, cmd: u8, payload: &[u8]) -> Result<Vec<u8>> {
        for _ in 0..3 {
            if let Some(answer) = self.request_once(cmd, payload, self.timeout)? {
                return Ok(answer);
            }
        }
        Err(LinkError::Timeout)
    }

    /// Sends one command and waits `wait` for its answer. `None`: the radio is there, but the answer (or the command) got
    /// lost. A radio that says nothing at all is `LinkError::Timeout`.
    pub(crate) fn request_once(&mut self, cmd: u8, payload: &[u8], wait: Duration) -> Result<Option<Vec<u8>>> {
        let start = Instant::now();
        let result = self.exchange(cmd, payload, wait);
        self.heard = !matches!(result, Err(LinkError::Timeout | LinkError::Io(_)));
        if let Some(f) = &mut self.watch {
            // the storage, codeplug and satellite commands start with an operation; another's first byte is data
            let op = payload.first().copied().filter(|_| matches!(cmd, 0x0F | 0x1C | 0x26));
            let outcome = match &result {
                Ok(Some(answer)) => Outcome::Ok(answer.len()),
                Ok(None) => Outcome::Lost,
                Err(LinkError::Status { status, reason }) => Outcome::Status(*status, *reason),
                Err(LinkError::Timeout) => Outcome::Silent,
                Err(_) => Outcome::Failed,
            };
            f(Exchange { cmd, op, outcome, ms: start.elapsed().as_millis() as u32 });
        }
        result
    }

    fn exchange(&mut self, cmd: u8, payload: &[u8], wait: Duration) -> Result<Option<Vec<u8>>> {
        if payload.len() > frame::MAX_REQUEST {
            return Err(LinkError::Protocol(format!(
                "request of {} bytes",
                payload.len()
            )));
        }
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        self.send(cmd, seq, payload)?;
        let mut end = Instant::now() + wait;
        let mut pings: Vec<u8> = Vec::new();
        // One more for a radio that was there a moment ago: a plug can lose its contact for a second or two. No more than
        // that: the radio ends a write session 10 s after its last request.
        let most = if self.heard { 2 } else { 1 };
        loop {
            let f = match self.next_frame(end) {
                Ok(f) => f,
                // No reply in time: send a ping (not the request again, so nothing is done twice). A reply the computer is
                // holding back is let through by the next one behind it. The radio answers in order, so a ping's reply that
                // comes first says that this one is lost.
                Err(LinkError::Timeout) if !pings.is_empty() && self.skip_unfinished() => continue,
                Err(LinkError::Timeout) if self.nudge && pings.len() < most => {
                    self.log(format_args!("no reply to seq {seq}: nudge"));
                    self.seq = self.seq.wrapping_add(1);
                    pings.push(self.seq);
                    self.send(CMD_PING, self.seq, b"nudge")?;
                    end = Instant::now() + self.timeout;
                    continue;
                }
                Err(e) => return Err(e),
            };
            self.log(format_args!("frame cmd {:#04x} seq {} payload {} bytes", f.cmd, f.seq, f.payload.len()));
            if f.cmd == 0xFF && f.seq == seq {
                // an error frame: status 5 (bad CRC) or 6 (too long)
                return Err(LinkError::Status {
                    status: f.payload.first().copied().unwrap_or(0xFF),
                    reason: None,
                });
            }
            if f.cmd == (CMD_PING | 0x80) && pings.contains(&f.seq) {
                self.log(format_args!("the reply to seq {seq} is lost"));
                return Ok(None);
            }
            if f.cmd != (cmd | 0x80) || f.seq != seq {
                continue; // a late answer to an earlier request
            }
            let Some((&status, rest)) = f.payload.split_first() else {
                return Err(LinkError::Protocol("a reply without a status".into()));
            };
            if status != 0 {
                return Err(LinkError::Status {
                    status,
                    reason: rest.first().copied(),
                });
            }
            return Ok(Some(rest.to_vec()));
        }
    }

    /// Gives up on an answer whose end never came: when its length was damaged on the way, whole answers (the ping's) stand
    /// behind it in what was received. `false`: there is nothing more.
    fn skip_unfinished(&mut self) -> bool {
        self.buf.drain(..self.buf.len().min(2));
        !self.buf.is_empty()
    }

    fn next_frame(&mut self, end: Instant) -> Result<Frame> {
        loop {
            match frame::parse(&self.buf, frame::MAX_REPLY) {
                Parsed::Frame(f, used) => {
                    self.buf.drain(..used);
                    return Ok(f);
                }
                Parsed::Bad(n) => {
                    self.buf.drain(..n);
                    continue;
                }
                Parsed::Need => {}
            }
            if Instant::now() >= end {
                return Err(LinkError::Timeout);
            }
            let mut chunk = [0u8; 1100];
            match self.port.read(&mut chunk) {
                Ok(0) => return Err(LinkError::Timeout),
                Ok(n) => {
                    self.buf.extend_from_slice(&chunk[..n]);
                    self.log(format_args!("read {n} bytes"));
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// One section of the radio's live view (GET_VIEW, debuglink.md 3.7): its `key=value` text. Read only.
    pub fn view(&mut self, section: u8) -> Result<String> {
        let d = self.ask(0x09, &[section])?;
        if d.len() < 5 {
            return Err(LinkError::Protocol("GET_VIEW reply too short".into()));
        }
        Ok(String::from_utf8_lossy(&d[5..]).into_owned())
    }

    /// What the radio says it is and runs: VERSION (debuglink.md 3.1).
    pub fn version(&mut self) -> Result<Version> {
        let text = self.ask(0x02, &[])?;
        let text = String::from_utf8_lossy(&text);
        let line = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("").trim().to_string();
        Ok(Version {
            board: line("board="),
            git: line("git="),
            features: line("features=").split(',').filter(|s| !s.is_empty()).map(String::from).collect(),
            text: text.to_string(),
        })
    }

    /// The build's feature names from VERSION, e.g. `IDDB_COMPACT`.
    pub fn features(&mut self) -> Result<Vec<String>> {
        Ok(self.version()?.features)
    }

    /// Does the radio's firmware read a format C DMR ID database (iddb-compact.md 6)?
    pub fn reads_compact_iddb(&mut self) -> Result<bool> {
        Ok(self.features()?.iter().any(|f| f == "IDDB_COMPACT"))
    }

    /// The radio's own lookup of a DMR ID in the ID database it holds (debuglink.md 3.23). ID 0 asks only about the
    /// database. Read only.
    pub fn iddb_lookup(&mut self, id: u32) -> Result<IddbAnswer> {
        let d = self.ask(0x1F, &id.to_le_bytes())?;
        if d.len() < 6 {
            return Err(LinkError::Protocol("IDDB reply too short".into()));
        }
        Ok(IddbAnswer {
            format: d[0],
            records: u32::from_le_bytes([d[1], d[2], d[3], d[4]]),
            found: d[5] != 0,
            text: String::from_utf8_lossy(&d[6..]).into_owned(),
        })
    }

    /// After the port opens: a ping, and a second if the first goes unanswered, whose answers aren't needed, so the
    /// first real request isn't the one lost. The AT32 AT-D578UV loses the reply to the first request after a
    /// program opens its port (about 3 times in 4; the radio handles the request, and the second always comes back).
    /// Errors are ignored: the next request reports a radio that doesn't answer.
    pub fn settle(&mut self) {
        let keep = self.timeout;
        self.timeout = SETTLE_TIMEOUT;
        self.nudge = false;
        for _ in 0..2 {
            if self.ping().is_ok() {
                break;
            }
        }
        self.nudge = true;
        self.timeout = keep;
    }

    /// Asks the radio to echo some bytes; proves a RadioFoundry debug link is on the other end.
    pub fn ping(&mut self) -> Result<()> {
        let echo = self.ask(CMD_PING, b"rfcps")?;
        if echo == b"rfcps" {
            Ok(())
        } else {
            Err(LinkError::Protocol("the echo differs".into()))
        }
    }
}

/// What the radio answers to a DMR ID lookup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IddbAnswer {
    /// The header's letter (`N`, `n`, `C`); 0 for no database, or one this build does not read.
    pub format: u8,
    pub records: u32,
    pub found: bool,
    pub text: String,
}

/// A serial port, described for a chooser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortInfo {
    pub name: String,
    /// What the port is, for a person: the USB product name and ids, or "serial port".
    pub description: String,
    /// A USB serial port (a programming cable or a radio's USB port), as opposed to a legacy or built-in one.
    pub usb: bool,
    /// A USB serial chip programming cables and radios use (FTDI, CH340, CP210x, Prolific, the radios' own).
    pub likely: bool,
}

/// USB vendor and product ids of the serial chips radios and their cables use. `None` for a product matches every
/// product of the vendor.
const CABLE_CHIPS: [(u16, Option<u16>); 9] = [
    (0x0403, None),         // FTDI
    (0x2100, None),         // RT Systems cables: an FTDI chip under the vendor's own id
    (0x1A86, Some(0x7523)), // CH340
    (0x1A86, Some(0x55D4)), // CH9102
    (0x10C4, Some(0xEA60)), // CP210x
    (0x067B, None),         // Prolific
    (0x1FC9, Some(0x0094)), // the open-firmware radios' USB serial
    (0x1209, Some(0x7388)), // AIOC (0x1209 is the shared pid.codes vendor id, so only this product)
    (0x0483, Some(0x5740)), // STM32 virtual COM port
];

fn is_cable_chip(vid: u16, pid: u16) -> bool {
    CABLE_CHIPS
        .iter()
        .any(|&(v, p)| v == vid && p.is_none_or(|x| x == pid))
}

/// The serial ports on this computer: likely radio cables first, then other USB ports, then the rest.
pub fn ports() -> Vec<PortInfo> {
    let mut v: Vec<PortInfo> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(u) => PortInfo {
                likely: is_cable_chip(u.vid, u.pid),
                description: format!(
                    "{} ({:04X}:{:04X})",
                    u.product
                        .or(u.manufacturer)
                        .unwrap_or_else(|| "USB serial".into()),
                    u.vid,
                    u.pid
                ),
                name: p.port_name,
                usb: true,
            },
            _ => PortInfo {
                description: "serial port".into(),
                name: p.port_name,
                usb: false,
                likely: false,
            },
        })
        .collect();
    v.sort_by(|a, b| {
        b.likely
            .cmp(&a.likely)
            .then(b.usb.cmp(&a.usb))
            .then_with(|| a.name.cmp(&b.name))
    });
    v
}

/// Names of the serial ports on this computer, for the port chooser.
pub fn port_names() -> Vec<String> {
    serialport::available_ports()
        .map(|p| p.into_iter().map(|p| p.port_name).collect())
        .unwrap_or_default()
}

/// How long `Radio::settle` waits for each answer: a radio that answers at all does within milliseconds.
const SETTLE_TIMEOUT: Duration = Duration::from_millis(500);

/// Opens a serial port at the debug link's 115200 baud, 8N1, DTR on, and settles the link (`Radio::settle`).
pub fn open(name: &str) -> Result<Radio<Box<dyn serialport::SerialPort>>> {
    open_watched(name, None)
}

/// `open`, with every request told to `watch` from the first on (`Radio::watch`).
pub fn open_watched(name: &str, watch: Option<Watch>) -> Result<Radio<Box<dyn serialport::SerialPort>>> {
    // DTR on, as Linux sets it anyway: RadioFoundry's USB serial port (TinyUSB) counts a host without DTR as gone,
    // and stops a reply when its 512-byte transmit buffer fills. On Windows, where DTR stays off unless asked, every
    // reply longer than about 576 bytes was cut there and the read stopped at the first full block.
    let port = serialport::new(name, 115_200)
        .timeout(Duration::from_millis(100))
        .dtr_on_open(true)
        .open()
        .map_err(|e| LinkError::Io(io::Error::other(e.to_string())))?;
    let mut radio = Radio::new(port);
    radio.watch = watch;
    if let Some(path) = std::env::var_os("RFCPS_TRACE") {
        let _ = radio.trace_to(std::path::Path::new(&path));
    }
    radio.settle();
    Ok(radio)
}

#[cfg(test)]
mod cable_tests {
    use super::is_cable_chip;

    #[test]
    fn cable_chips_are_ranked_as_likely() {
        assert!(is_cable_chip(0x0403, 0x6001), "FTDI, any product");
        assert!(
            is_cable_chip(0x2100, 0x9E5D),
            "RT Systems USB-K4Y: FTDI under its own vendor id"
        );
        assert!(is_cable_chip(0x1A86, 0x7523), "CH340");
        assert!(is_cable_chip(0x1209, 0x7388), "AIOC");
        assert!(!is_cable_chip(0x1209, 0x0001), "the shared vendor id with another product");
        assert!(
            !is_cable_chip(0x1A86, 0x0001),
            "CH340's vendor, not a listed product"
        );
        assert!(!is_cable_chip(0x046D, 0xC52B), "a mouse receiver");
    }
}
