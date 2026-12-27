// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

use rfcps_core::satellites::{choose, freq_bytes, Entry, Tle, SATELLITES};
use rfcps_link::fake::FakeRadio;
use rfcps_link::{LinkError, Radio, SatError, SatStep};
use std::time::Duration;

/// 2026-11-14 00:00 UTC.
const NOW: i64 = 1_794_614_400;

/// Made-up orbit data of satellite `id`, with right checksums.
fn tle(id: u32, name: &str) -> Tle {
    let sum = |l: String| {
        let s: u32 = l.bytes().map(|c| if c.is_ascii_digit() { u32::from(c - b'0') } else { u32::from(c == b'-') }).sum();
        format!("{l}{}", s % 10)
    };
    Tle {
        id,
        name: name.into(),
        line1: sum(format!("1 {id:05}U 98067A   26317.{:08}  .00008559  00000+0  16132-3 0  999", id * 1000)),
        line2: sum(format!("2 {id:05}  51.6325 282.6584 0007349  20.2588 339.8690 15.49346920{:05}", id % 100_000)),
    }
}

/// The first `n` satellites of the table.
fn set(n: usize) -> Vec<Entry> {
    let data: Vec<Tle> = SATELLITES.iter().map(|s| tle(s.id, s.name)).collect();
    choose(&data, SATELLITES.iter().take(n).map(|s| s.id), NOW).unwrap()
}

/// A radio that holds the last satellite of the table, for a test to see whether it still does.
fn radio() -> Radio<FakeRadio> {
    let mut r = Radio::new(FakeRadio::new(&[0xFF; 16]));
    r.timeout = Duration::from_millis(15);
    let old = SATELLITES[16];
    r.port_mut().satellites.orbits = vec![(old.id, 1)];
    r.port_mut().satellites.freqs = freq_bytes(&old).to_vec();
    r
}

fn holds(r: &mut Radio<FakeRadio>, set: &[Entry]) -> bool {
    let s = &r.port_mut().satellites;
    let orbits: Vec<(u32, u32)> = set.iter().map(|e| (e.tle.id, e.tle.epoch().unwrap() as u32)).collect();
    let freqs: Vec<u8> = set.iter().flat_map(|e| freq_bytes(&e.satellite)).collect();
    s.orbits == orbits && s.freqs == freqs
}

fn untouched(r: &mut Radio<FakeRadio>) -> bool {
    let s = &r.port_mut().satellites;
    s.commits == 0 && s.orbits == [(SATELLITES[16].id, 1)]
}

fn ops(r: &mut Radio<FakeRadio>) -> Vec<u8> {
    r.port_mut().satellites.requests.iter().map(|q| q[0]).collect()
}

#[test]
fn the_radio_holds_what_was_chosen_and_nothing_else() {
    for n in [1, 3, 4, 5, 10] {
        let (mut r, set, mut steps) = (radio(), set(n), Vec::new());
        r.write_satellites(&set, &mut |s| steps.push(s)).unwrap();
        assert!(holds(&mut r, &set), "{n}");
        assert_eq!(steps, [SatStep::Checking, SatStep::Sending, SatStep::ReadingBack]);
        let q = &r.port_mut().satellites.requests;
        assert!(q.iter().all(|q| q.len() <= 64), "the debug link's longest request");
        assert_eq!(q.iter().filter(|q| q[0] == 12).count(), n.div_ceil(4));
        // again, for the next refresh
        r.write_satellites(&set, &mut |_| {}).unwrap();
        assert_eq!(r.port_mut().satellites.commits, 2);
    }
}

#[test]
fn older_firmware_takes_four_or_is_told_apart() {
    let mut r = radio();
    r.port_mut().satellites.version = 5;
    r.write_satellites(&set(4), &mut |_| {}).unwrap();
    assert!(holds(&mut r, &set(4)));
    assert_eq!(ops(&mut r)[..2], [0, 9]);
    assert!(ops(&mut r).contains(&10) && !ops(&mut r).contains(&12));
    for (version, n, want) in [(5, 5, "takes at most 4"), (4, 1, "too old"), (0, 1, "no satellite tracking")] {
        let mut r = radio();
        r.port_mut().satellites.version = version;
        let e = r.write_satellites(&set(n), &mut |_| {}).unwrap_err().to_string();
        assert!(e.contains(want) && e.contains("Nothing was sent."), "{e}");
        assert!(untouched(&mut r) && ops(&mut r) == [0], "only asked what it can do");
    }
}

#[test]
fn a_number_with_a_letter_goes_only_to_firmware_that_stores_it() {
    // no satellite of the table has one yet
    let line = |l: &str| {
        let l = l[..68].replacen("25544", "A1101", 1);
        let s: u32 = l.bytes().map(|c| if c.is_ascii_digit() { u32::from(c - b'0') } else { u32::from(c == b'-') }).sum();
        format!("{l}{}", s % 10)
    };
    let old = tle(25544, "NEW");
    let new = Entry {
        tle: Tle { id: 101_101, name: "NEW".into(), line1: line(&old.line1), line2: line(&old.line2) },
        satellite: rfcps_core::satellites::Satellite { id: 101_101, ..SATELLITES[0] },
    };
    assert_eq!(new.tle.check(NOW), Ok(()));
    let mut set = set(2);
    set.push(new);
    for (version, takes) in [(7, false), (8, true)] {
        let mut r = radio();
        r.port_mut().satellites.version = version;
        match r.write_satellites(&set, &mut |_| {}) {
            Ok(()) => assert!(takes && holds(&mut r, &set)),
            Err(e) => assert!(!takes && matches!(e, SatError::Old) && untouched(&mut r) && ops(&mut r) == [0], "{version}: {e}"),
        }
    }
}

#[test]
fn a_radio_without_both_bands_is_told_before_anything_is_sent() {
    for (section, line, covers) in [
        (28, "board.bands=400000000-480000000", "400 to 480 MHz"),
        (0, "bands=136000000-174000000", "136 to 174 MHz"),
        (28, "board.bands=136000000-174000000,220000000-222500000", "136 to 174 MHz, 220 to 222.5 MHz"),
    ] {
        let mut r = radio();
        r.port_mut().satellites.bands = (section, line.into());
        let e = r.write_satellites(&set(1), &mut |_| {}).unwrap_err();
        assert!(matches!(&e, SatError::Bands(b) if b == covers), "{e}");
        assert!(untouched(&mut r) && ops(&mut r) == [0]);
    }
    // a radio that doesn't tell its bands, or not in a way this editor reads, checks them itself
    for line in ["", "board.bands=", "board.bands=all"] {
        let mut r = radio();
        r.port_mut().satellites.bands = (28, line.into());
        r.write_satellites(&set(1), &mut |_| {}).unwrap();
        assert!(holds(&mut r, &set(1)), "{line}");
    }
}

/// Whichever request or answer gets lost, the radio has the whole set in the end.
#[test]
fn any_one_lost_answer_or_request_is_made_good() {
    let set = set(6);
    let all = {
        let mut r = radio();
        r.write_satellites(&set, &mut |_| {}).unwrap();
        r.port_mut().requests
    };
    assert!(all > 20, "{all}");
    for n in 1..=all {
        for request in [false, true] {
            let mut r = radio();
            if request {
                r.port_mut().drop_request = Some(n);
            } else {
                r.port_mut().drop_reply_to = Some(n);
            }
            r.write_satellites(&set, &mut |_| {}).unwrap_or_else(|e| panic!("{n} of {all} lost ({request}): {e}"));
            assert!(holds(&mut r, &set), "{n} of {all}");
            assert!(r.port_mut().satellites.commits <= 1, "{n}: put in place once");
        }
    }
}

#[test]
fn a_refusal_leaves_the_radio_with_what_it_had() {
    for op in [9, 3, 12, 4] {
        let mut r = radio();
        r.port_mut().satellites.refuse = Some((op, 7));
        let e = r.write_satellites(&set(2), &mut |_| {}).unwrap_err();
        assert!(matches!(e, SatError::Link(LinkError::Status { status: 7, .. })), "{op}: {e}");
        assert!(e.to_string().contains("still has the satellites it had"), "{e}");
        assert!(untouched(&mut r), "{op}");
        // the transfer is ended, unless it never began
        assert_eq!(ops(&mut r).last(), Some(&if op == 9 { 9 } else { 5 }), "{op}");
    }
}

#[test]
fn a_radio_that_goes_away_is_an_error_that_says_what_is_known() {
    // the radio hears nothing from request `n` on
    let gone = |n: usize| {
        let (set, mut r) = (set(2), radio());
        r.port_mut().gone_from = Some(n);
        (r.write_satellites(&set, &mut |_| {}).unwrap_err(), untouched(&mut r))
    };
    let whole = {
        let mut r = radio();
        r.write_satellites(&set(2), &mut |_| {}).unwrap();
        assert!(ops(&mut r).ends_with(&[4, 1, 11]), "put in place, then read back");
        r.port_mut().requests
    };
    for n in 1..=whole {
        let (e, same) = gone(n);
        if n < whole - 2 {
            assert!(same && matches!(e, SatError::Link(LinkError::Timeout)), "{n} of {whole}: {e}");
        } else {
            // from the request that puts them in place on: they may be there, or not
            assert!(matches!(e, SatError::Unchecked(LinkError::Timeout)) && same == (n == whole - 2), "{n} of {whole}: {e}");
        }
    }
}

#[test]
fn a_radio_that_gives_back_something_else_is_an_error() {
    let mut r = radio();
    r.port_mut().satellites.keep_old = true;
    let e = r.write_satellites(&set(2), &mut |_| {}).unwrap_err();
    assert!(matches!(e, SatError::Differs), "{e}");
}

/// Every request to the radio is the one RadioFoundry's page Satellite TLE Update sends (`RFCPS_SAT_DIR`,
/// `tools/webcompare/satellite_js.mjs`), for each version of the radio's side and with or without the bands.
#[test]
fn the_requests_are_the_web_pages() {
    let Ok(dir) = std::env::var("RFCPS_SAT_DIR") else {
        eprintln!("RFCPS_SAT_DIR not set: skipped");
        return;
    };
    let hex = |cmd: u8, b: &[u8]| std::iter::once(&cmd).chain(b).map(|x| format!("{x:02x}")).collect::<String>();
    let mut sends = 0;
    for line in std::fs::read_to_string(format!("{dir}/radio.jsonl")).unwrap().lines() {
        let c: serde_json::Value = serde_json::from_str(line).unwrap();
        let text = |v: &serde_json::Value| v.as_str().unwrap().to_string();
        let number = |v: &serde_json::Value| v.as_u64().unwrap() as u32;
        let data: Vec<Tle> = c["orbits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| Tle { id: number(&o["catalog_id"]), name: text(&o["name"]), line1: text(&o["line1"]), line2: text(&o["line2"]) })
            .collect();
        let now = data.iter().map(|t| t.epoch().unwrap()).max().unwrap();
        let set = choose(&data, c["ids"].as_array().unwrap().iter().map(number), now).unwrap();
        let mut r = radio();
        let s = &mut r.port_mut().satellites;
        (s.version, s.bands) = (number(&c["version"]) as u8, (number(&c["view"]) as u8, text(&c["bands"])));
        let result = match r.write_satellites(&set, &mut |_| {}) {
            Ok(()) => "ok",
            Err(SatError::Old) => "Old",
            Err(SatError::TooMany(4)) => "TooMany",
            Err(SatError::Bands(_)) => "Bands",
            Err(e) => panic!("{e}"),
        };
        assert_eq!(result, text(&c["result"]), "{line}");
        let s = &r.port_mut().satellites;
        let mut got: Vec<String> = s.requests.iter().map(|q| hex(0x26, q)).collect();
        // what the page asks between INFO and the rest
        got.splice(1..1, s.views.iter().map(|v| hex(0x09, &[*v])));
        let want: Vec<String> = c["requests"].as_array().unwrap().iter().map(text).collect();
        assert_eq!(got, want, "{line}");
        sends += 1;
    }
    assert!(sends > 100, "{sends}");
    eprintln!("{sends} sends as from the web page");
}
