// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

use rfcps_core::image::{read_blocks, BLOCK};
use rfcps_core::records::{channel_addr, CH_SIZE};
use rfcps_core::{Codeplug, Image};
use rfcps_link::fake::FakeRadio;
use rfcps_link::{Block, LinkError, Radio};

/// An image with one channel on it, so the blocks are not all blank.
fn image() -> Image {
    let mut img = Image::blank();
    let b = img.bytes_mut();
    b[rfcps_core::records::bank_bitmap(0)] |= 1;
    let a = channel_addr(1);
    let r = &mut b[a..a + CH_SIZE];
    r.fill(0);
    r[..16].fill(0xFF);
    r[..4].copy_from_slice(b"Test");
    r[0x10..0x14].copy_from_slice(&[0x00, 0x20, 0x65, 0x14]);
    r[0x14..0x18].copy_from_slice(&[0x00, 0x20, 0x65, 0x14]);
    r[0x20..0x24].fill(0xFF);
    img
}

#[test]
fn ping_and_info() {
    let mut radio = Radio::new(FakeRadio::new(image().bytes()));
    radio.ping().unwrap();
    let info = radio.codeplug_info().unwrap();
    assert_eq!(
        (
            info.version,
            info.block,
            info.sums_per_request,
            info.stream_per_read
        ),
        (1, 4096, 16, 1000)
    );
    assert_eq!(
        (info.eeprom_size, info.flash_start, info.eeprom_base),
        (0x10000, 0x20000, 0x700000)
    );
}

#[test]
fn sums_match_the_blocks() {
    let img = image();
    let mut radio = Radio::new(FakeRadio::new(img.bytes()));
    let sums = radio.codeplug_sums(0x3000, 4).unwrap();
    for (i, crc) in sums.crcs.iter().enumerate() {
        let a = 0x3000 + i * BLOCK;
        assert_eq!(*crc, crc32fast::hash(&img.bytes()[a..a + BLOCK]));
    }
}

#[test]
fn reads_the_image_the_editor_needs() {
    let img = image();
    let mut radio = Radio::new(FakeRadio::new(img.bytes()));
    let mut steps = 0;
    let got = radio.read_image(&mut |_, _| steps += 1).unwrap();
    assert_eq!(steps, read_blocks().len() + 1);
    for addr in read_blocks() {
        assert_eq!(
            &got.bytes()[addr..addr + BLOCK],
            &img.bytes()[addr..addr + BLOCK],
            "block {addr:#x}"
        );
    }
    // and the codeplug decodes from it
    let cp = Codeplug::decode(&got);
    assert_eq!(cp.channels.len(), 1);
    assert_eq!(cp.channels[0].name, "Test");
}

#[test]
fn a_blank_block_reads_as_blank() {
    let mut radio = Radio::new(FakeRadio::new(image().bytes()));
    assert_eq!(radio.codeplug_read_block(0xE000).unwrap(), Block::Blank);
}

#[test]
fn a_block_with_a_bad_crc_is_read_again() {
    let img = image();
    let mut fake = FakeRadio::new(img.bytes());
    fake.corrupt_next_read = true;
    let mut radio = Radio::new(fake);
    let addr = channel_addr(1) / BLOCK * BLOCK;
    match radio.codeplug_read_block(addr as u32).unwrap() {
        Block::Data(d) => assert_eq!(d, &img.bytes()[addr..addr + BLOCK]),
        Block::Blank => panic!("not blank"),
    }
}

#[test]
fn a_block_outside_the_image_is_refused() {
    let mut radio = Radio::new(FakeRadio::new(image().bytes()));
    match radio.codeplug_read_block(0x10000) {
        Err(LinkError::Status {
            status: 7,
            reason: Some(1),
        }) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_read_brings_the_id_database_header() {
    use rfcps_core::iddb::{write_n, Record};
    let mut img = image();
    let recs = [Record { id: 3100001, text: "Test One".into() }];
    write_n(&mut img, &recs, 16, usize::MAX).unwrap();
    let mut radio = Radio::new(FakeRadio::new(img.bytes()));
    let got = radio.read_image(&mut |_, _| {}).unwrap();
    let h = Codeplug::decode(&got).iddb.expect("a header");
    assert_eq!((h.format, h.count), (b'N', 1));
    // without a database there is none
    let mut radio = Radio::new(FakeRadio::new(image().bytes()));
    let got = radio.read_image(&mut |_, _| {}).unwrap();
    assert!(Codeplug::decode(&got).iddb.is_none());
}

/// Any one message of a read may get lost, on its way to the radio or back: it is asked for again. The first one too, which
/// the AT32 AT-D578UV loses after its port opens.
#[test]
fn a_read_survives_the_loss_of_any_one_message() {
    let base = image();
    let mut plain = Radio::new(FakeRadio::new(base.bytes()));
    plain.read_image(&mut |_, _| {}).unwrap();
    let all = plain.port_mut().requests;
    for lost in 1..=all {
        for to_the_radio in [true, false] {
            let mut fake = FakeRadio::new(base.bytes());
            *(if to_the_radio { &mut fake.drop_request } else { &mut fake.drop_reply_to }) = Some(lost);
            let mut radio = Radio::new(fake);
            radio.timeout = std::time::Duration::from_millis(10);
            let got = radio.read_image(&mut |_, _| {});
            let got = got.unwrap_or_else(|e| panic!("message {lost} of {all}, to the radio: {to_the_radio}: {e}"));
            assert_eq!(got.bytes(), base.bytes());
        }
    }
}

/// A plug may lose its contact for a moment: a request and the ping behind it are lost, the second ping is answered. On a bad
/// line the ping may be answered and the same request lost again.
#[test]
fn a_read_survives_two_losses_in_a_row() {
    let base = image();
    let mut plain = Radio::new(FakeRadio::new(base.bytes()));
    plain.read_image(&mut |_, _| {}).unwrap();
    for n in 2..=plain.port_mut().requests + 1 {
        for also in [n + 1, n + 2] {
            let mut radio = Radio::new(FakeRadio::new(base.bytes()));
            radio.timeout = std::time::Duration::from_millis(5);
            radio.ping().unwrap();
            radio.port_mut().deaf = vec![n, also];
            let got = radio.read_image(&mut |_, _| {}).unwrap_or_else(|e| panic!("messages {n} and {also}: {e}"));
            assert_eq!(got.bytes(), base.bytes());
        }
    }
}

/// Any one answer may arrive damaged. A damaged length used to end the read: the program waited for bytes that never come
/// and didn't see the next answer behind it.
#[test]
fn a_read_survives_damage_to_any_one_answer() {
    let base = image();
    let mut plain = Radio::new(FakeRadio::new(base.bytes()));
    plain.read_image(&mut |_, _| {}).unwrap();
    let all = plain.port_mut().requests;
    for n in 1..=all {
        for (byte, bits) in [(0, 1), (1, 0x80), (2, 1), (3, 2), (4, 1), (4, 0x80), (5, 1), (5, 2), (5, 0x40), (6, 1), (usize::MAX, 1)] {
            let mut fake = FakeRadio::new(base.bytes());
            fake.damage_reply_to = Some((n, byte, bits));
            let mut radio = Radio::new(fake);
            radio.timeout = std::time::Duration::from_millis(5);
            let got = radio.read_image(&mut |_, _| {});
            let got = got.unwrap_or_else(|e| panic!("answer {n} of {all}, byte {byte}, bits {bits:#x}: {e}"));
            assert_eq!(got.bytes(), base.bytes());
            assert_eq!(radio.port_mut().damage_reply_to, None, "it was damaged");
        }
    }
}

/// A radio that says nothing, not to the ping either, is not asked again: a wrong port is reported as soon as before.
#[test]
fn a_silent_radio_is_asked_only_once() {
    let mut fake = FakeRadio::new(image().bytes());
    fake.drop_replies = usize::MAX;
    let mut radio = Radio::new(fake);
    radio.timeout = std::time::Duration::from_millis(20);
    assert!(matches!(radio.codeplug_info(), Err(LinkError::Timeout)));
    assert_eq!(radio.port_mut().requests, 2, "the request and the ping");
}

/// `settle` (what `open` does after opening the port) takes the lost reply, so the read that follows works.
#[test]
fn settle_takes_a_lost_first_reply() {
    let base = image();
    let mut fake = FakeRadio::new(base.bytes());
    fake.drop_replies = 1;
    let mut radio = Radio::new(fake);
    radio.settle();
    assert_eq!(radio.port_mut().requests, 2, "a ping, unanswered, then a second");
    let got = radio.read_image(&mut |_, _| {}).unwrap();
    assert_eq!(got.bytes(), base.bytes());
}

/// On a radio that answers the first time, `settle` costs one ping.
#[test]
fn settle_costs_one_ping_on_a_radio_that_answers() {
    let mut radio = Radio::new(FakeRadio::new(image().bytes()));
    radio.settle();
    assert_eq!(radio.port_mut().requests, 1);
}

/// A radio that never answers: `settle` gives up after two pings and the next request reports it.
#[test]
fn settle_gives_up_on_a_radio_that_never_answers() {
    let mut fake = FakeRadio::new(image().bytes());
    fake.drop_replies = usize::MAX;
    let mut radio = Radio::new(fake);
    radio.timeout = std::time::Duration::from_millis(100);
    radio.settle();
    assert_eq!(radio.port_mut().requests, 2);
    assert!(matches!(radio.ping(), Err(LinkError::Timeout)));
}

/// A reply lost in the middle of a read (seen with the AT32 AT-D578UV on Windows): the block is asked for again and
/// the read completes.
#[test]
fn a_reply_lost_mid_read_is_asked_for_again() {
    let base = image();
    let mut fake = FakeRadio::new(base.bytes());
    fake.drop_reply_to = Some(5);
    let mut radio = Radio::new(fake);
    radio.timeout = std::time::Duration::from_millis(100);
    let got = radio.read_image(&mut |_, _| {}).unwrap();
    assert_eq!(got.bytes(), base.bytes());
    assert!(radio.port_mut().drop_reply_to.is_none(), "the reply was dropped");
}

/// A radio that stops answering mid-read still fails, after three tries of the block.
#[test]
fn a_radio_that_stops_answering_mid_read_fails() {
    let fake = FakeRadio::new(image().bytes());
    let mut radio = Radio::new(fake);
    radio.timeout = std::time::Duration::from_millis(50);
    radio.codeplug_info().unwrap();
    radio.port_mut().drop_replies = usize::MAX;
    assert!(matches!(radio.read_image(&mut |_, _| {}), Err(LinkError::Timeout)));
}

/// A reply the computer holds back until the next one arrives (Windows with the AT32 AT-D578UV stopped every read
/// at the same block): the nudge's ping lets it through, and the block is not asked for again.
#[test]
fn a_held_reply_is_let_through_by_the_nudge() {
    let base = image();
    let mut fake = FakeRadio::new(base.bytes());
    fake.hold_reply_to = Some(5);
    let mut radio = Radio::new(fake);
    radio.timeout = std::time::Duration::from_millis(100);
    let got = radio.read_image(&mut |_, _| {}).unwrap();
    assert_eq!(got.bytes(), base.bytes());
    let mut plain = Radio::new(FakeRadio::new(base.bytes()));
    plain.read_image(&mut |_, _| {}).unwrap();
    assert_eq!(radio.port_mut().requests, plain.port_mut().requests + 1, "one ping more, nothing sent twice");
}

/// Stop ends a read at its next block, and the same radio reads the whole image on the next try (a read opens no
/// session, so nothing is left to close).
#[test]
fn a_stopped_read_ends_at_the_next_block_and_the_next_read_completes() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let base = image();
    let mut radio = Radio::new(FakeRadio::new(base.bytes()));
    let stop = AtomicBool::new(false);
    let mut seen = 0;
    let r = radio.read_image_until(
        &mut |done, _| {
            seen = done;
            if done == 3 {
                stop.store(true, Ordering::Relaxed);
            }
        },
        &stop,
    );
    assert!(matches!(r, Err(LinkError::Stopped)), "stopped, not a failure");
    assert_eq!(seen, 3, "no block was started after Stop");
    let got = radio.read_image(&mut |_, _| {}).unwrap();
    assert_eq!(got.bytes(), base.bytes());
}

/// A flag set before the first block reads nothing.
#[test]
fn a_read_stopped_before_it_starts_reads_no_block() {
    use std::sync::atomic::AtomicBool;
    let mut radio = Radio::new(FakeRadio::new(image().bytes()));
    let mut steps = 0;
    let r = radio.read_image_until(&mut |_, _| steps += 1, &AtomicBool::new(true));
    assert!(matches!(r, Err(LinkError::Stopped)));
    assert_eq!(steps, 0);
}

/// A log hears what became of every request, and nothing of what was in it.
#[test]
fn what_became_of_each_request_can_be_watched() {
    use rfcps_link::{Exchange, Outcome};
    use std::sync::{Arc, Mutex};
    let mut fake = FakeRadio::new(rfcps_core::Image::blank().bytes());
    fake.drop_reply_to = Some(2);
    let mut radio = Radio::new(fake);
    radio.timeout = std::time::Duration::from_millis(20);
    let seen = Arc::new(Mutex::new(Vec::<Exchange>::new()));
    let log = seen.clone();
    radio.watch(Box::new(move |e| log.lock().unwrap().push(e)));
    radio.ping().unwrap();
    radio.checked_info().unwrap(); // its answer gets lost once
    assert!(radio.request(0x1C, &[0x55]).is_err());
    assert!(radio.request(0x77, &[1, 2, 3]).is_err());
    radio.iddb_lookup(3_100_123).unwrap();
    let got: Vec<_> = seen.lock().unwrap().iter().map(|e| (e.cmd, e.op, e.outcome)).collect();
    assert_eq!(
        got,
        [
            (0x01, None, Outcome::Ok(5)),
            (0x1C, Some(0), Outcome::Lost),
            (0x1C, Some(0), Outcome::Ok(got_len(&got, 2))),
            (0x1C, Some(0x55), Outcome::Status(2, None)),
            (0x77, None, Outcome::Status(1, None)),
            // the ID that was asked for is not in it
            (0x1F, None, Outcome::Ok(6)),
        ]
    );
}

fn got_len(got: &[(u8, Option<u8>, rfcps_link::Outcome)], i: usize) -> usize {
    if let rfcps_link::Outcome::Ok(n) = got[i].2 { n } else { panic!("{got:?}") }
}
