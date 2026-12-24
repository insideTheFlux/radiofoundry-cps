// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

use rfcps_core::iddb::{self, Record, AREA1};
use rfcps_core::image::BLOCK;
use rfcps_core::{Codeplug, Image};
use rfcps_link::fake::FakeRadio;
use rfcps_link::{LinkError, Radio};

const HEAD: usize = AREA1 / 4096 * 4096;

fn records(n: u32) -> Vec<Record> {
    (1..=n)
        .map(|i| Record {
            id: 3_100_000 + i,
            text: format!("Call{i} Name"),
        })
        .collect()
}

fn radio() -> Radio<FakeRadio> {
    let mut f = FakeRadio::new(Image::blank().bytes());
    f.serve_iddb = true;
    Radio::new(f)
}

#[test]
fn the_header_block_goes_first_erased_and_last_as_it_should_be() {
    let mut r = radio();
    let mut img = Image::blank();
    iddb::write_n(&mut img, &records(500), 16, usize::MAX).unwrap();
    let rep = r.write_iddb(&img, &mut |_, _| {}).unwrap();
    let w = r.port_mut().written_blocks.clone();
    assert_eq!(w.first(), Some(&HEAD));
    assert_eq!(w.last(), Some(&HEAD));
    assert_eq!(w.iter().filter(|&&a| a == HEAD).count(), 2);
    assert_eq!(rep.blocks, w.len());
    // the radio now holds the database exactly as the image has it
    let got = Image::from_bytes(r.port_mut().image());
    assert_eq!(iddb::read(got.bytes()).len(), 500);
    assert_eq!(
        &got.bytes()[AREA1..AREA1 + 0x20],
        &img.bytes()[AREA1..AREA1 + 0x20]
    );
}

#[test]
fn the_same_database_writes_nothing_and_a_change_rewrites_the_header() {
    let mut r = radio();
    let mut img = Image::blank();
    iddb::write_n(&mut img, &records(500), 16, usize::MAX).unwrap();
    r.write_iddb(&img, &mut |_, _| {}).unwrap();
    r.port_mut().written_blocks.clear();
    assert_eq!(r.write_iddb(&img, &mut |_, _| {}).unwrap().blocks, 0);
    assert!(r.port_mut().written_blocks.is_empty());
    // one more record: the header's block (the count) twice, plus whatever the record touches
    let mut img2 = img.clone();
    iddb::write_n(&mut img2, &records(501), 16, usize::MAX).unwrap();
    r.write_iddb(&img2, &mut |_, _| {}).unwrap();
    let w = &r.port_mut().written_blocks;
    assert_eq!((w.first(), w.last()), (Some(&HEAD), Some(&HEAD)));
}

#[test]
fn an_erase_leaves_no_database_and_the_codeplug_alone() {
    let mut r = radio();
    let mut img = Image::blank();
    iddb::write_n(&mut img, &records(50), 16, usize::MAX).unwrap();
    r.write_iddb(&img, &mut |_, _| {}).unwrap();
    iddb::erase(&mut img);
    r.write_iddb(&img, &mut |_, _| {}).unwrap();
    let got = Image::from_bytes(r.port_mut().image());
    assert!(iddb::read_header(got.bytes()).is_none());
    assert!(Codeplug::decode(&got).iddb.is_none());
}

#[test]
fn the_radios_bytes_after_the_database_are_kept() {
    let mut r = radio();
    let mut img = Image::blank();
    iddb::write_n(&mut img, &records(100), 16, usize::MAX).unwrap();
    let top = iddb::end(img.bytes());
    r.port_mut().poke(top + 8, 0x5A);
    r.write_iddb(&img, &mut |_, _| {}).unwrap();
    assert_eq!(r.port_mut().image()[top + 8], 0x5A);
}

#[test]
fn a_database_past_the_radios_image_is_refused_before_anything_is_written() {
    let mut f = FakeRadio::new(Image::blank().bytes());
    f.serve_iddb = true;
    f.info_layout = Some((1, 0x10000, 0x20000, 0xB0000));
    let mut r = Radio::new(f);
    let mut img = Image::blank();
    iddb::write_n(&mut img, &records(20000), 16, usize::MAX).unwrap();
    assert!(matches!(
        r.write_iddb(&img, &mut |_, _| {}),
        Err(LinkError::IddbTooBig(..))
    ));
    assert!(r.port_mut().written_blocks.is_empty());
}

#[test]
fn the_radio_says_whether_it_reads_a_compact_database() {
    let mut r = radio();
    assert!(!r.reads_compact_iddb().unwrap());
    r.port_mut().features = "FM,DMR,IDDB_COMPACT,CPS_FAST".into();
    assert!(r.reads_compact_iddb().unwrap());
    assert!(r.features().unwrap().contains(&"DMR".to_string()));
}

#[test]
fn a_compact_database_writes_and_reads_back_through_the_link() {
    let mut r = radio();
    let mut img = Image::blank();
    iddb::write(&mut img, &records(3000), iddb::Options { format: b'C', ..Default::default() }).unwrap();
    r.write_iddb(&img, &mut |_, _| {}).unwrap();
    let got = Image::from_bytes(r.port_mut().image());
    assert_eq!(iddb::read(got.bytes()), iddb::read(img.bytes()));
    assert_eq!(iddb::read(got.bytes()).len(), 3000);
    // a refresh writes only the pages that changed, with the header's block first and last
    let mut next = img.clone();
    let mut recs = records(3000);
    recs[10].text = "Changed Name".into();
    iddb::write(&mut next, &recs, iddb::Options { format: b'C', ..Default::default() }).unwrap();
    r.port_mut().written_blocks.clear();
    let rep = r.write_iddb(&next, &mut |_, _| {}).unwrap();
    assert!(rep.blocks < 12, "only the changed pages and the header's block twice: {}", rep.blocks);
    let w = &r.port_mut().written_blocks;
    assert_eq!((w.first(), w.last()), (Some(&HEAD), Some(&HEAD)));
}

#[test]
fn the_radios_own_lookup_finds_a_name_in_what_was_written() {
    let mut r = radio();
    let mut img = Image::blank();
    iddb::write(&mut img, &records(300), iddb::Options { format: b'C', ..Default::default() }).unwrap();
    r.write_iddb(&img, &mut |_, _| {}).unwrap();
    let a = r.iddb_lookup(3_100_007).unwrap();
    assert_eq!((a.format, a.records, a.found), (b'C', 300, true));
    assert_eq!(a.text, "Call7 Name");
    assert!(!r.iddb_lookup(9).unwrap().found);
    assert_eq!(r.iddb_lookup(0).unwrap().records, 300);
}

#[test]
fn the_radios_database_is_read_whole_and_kept_blocks_need_no_reading() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let go = AtomicBool::new(false);
    for format in [b'N', b'C'] {
        let mut r = radio();
        assert_eq!(r.iddb_seen(&Default::default()).unwrap(), None, "a radio without one");
        assert!(r.read_iddb_until(&Default::default(), &mut |_, _| {}, &go).unwrap().is_none());
        let mut img = Image::blank();
        iddb::write(&mut img, &records(6000), iddb::Options { format, ..Default::default() }).unwrap();
        let top = iddb::end(img.bytes());
        r.port_mut().poke(top + 8, 0x5A);
        r.write_iddb(&img, &mut |_, _| {}).unwrap();
        let seen = r.iddb_seen(&Default::default()).unwrap().unwrap();
        assert_eq!((seen.header.count, seen.header.format), (6000, format));
        let mut last = (0, 0);
        let got = r.read_iddb_until(&Default::default(), &mut |d, t| last = (d, t), &go).unwrap().unwrap();
        assert!(last.0 == last.1 && last.1 * BLOCK >= seen.bytes);
        assert_eq!(iddb::read(got.bytes()), iddb::read(img.bytes()));
        assert_eq!(got.bytes().get(top + 8).copied().unwrap_or(0xFF), 0xFF, "the radio's bytes after it are not part of it");
        // with every block known, only the headers move
        let known = iddb::ranges(got.bytes()).into_iter().flat_map(|(a, b)| (a / BLOCK * BLOCK..b).step_by(BLOCK))
            .map(|a| (a, r.port_mut().image()[a..a + BLOCK].to_vec())).collect();
        assert_eq!(r.iddb_seen(&known).unwrap().unwrap().bytes, 0);
        let before = r.port_mut().requests;
        assert_eq!(r.read_iddb_until(&known, &mut |_, _| {}, &go).unwrap().unwrap().bytes(), got.bytes());
        assert!(r.port_mut().requests - before < 12);
        // stopped
        let stop = AtomicBool::new(true);
        assert!(matches!(r.read_iddb_until(&Default::default(), &mut |_, _| stop.store(true, Ordering::Relaxed), &stop), Err(LinkError::Stopped)));
    }
}

#[test]
fn a_database_that_claims_to_go_past_the_radio_is_not_read() {
    let mut r = radio();
    let mut img = Image::blank();
    iddb::write_n(&mut img, &records(20000), 16, usize::MAX).unwrap();
    r.write_iddb(&img, &mut |_, _| {}).unwrap();
    let held = r.port_mut().image().to_vec();
    let mut f = FakeRadio::new(&held);
    f.serve_iddb = true;
    f.info_layout = Some((1, 0x10000, 0x20000, 0xB0000));
    assert_eq!(Radio::new(f).iddb_seen(&Default::default()).unwrap(), None);
}

#[test]
fn another_radio_on_the_cable_is_noticed() {
    let mut r = radio();
    let img = r.read_image(&mut |_, _| {}).unwrap();
    assert!(r.holds(&img).unwrap());
    r.port_mut().poke(0x3790, 0x41);
    assert!(!r.holds(&img).unwrap());
}

#[test]
fn a_database_that_is_only_a_header_is_never_written() {
    let mut r = radio();
    let mut img = Image::blank();
    iddb::write(&mut img, &records(3000), iddb::Options { format: b'C', ..Default::default() }).unwrap();
    r.write_iddb(&img, &mut |_, _| {}).unwrap();
    let read = r.read_image(&mut |_, _| {}).unwrap();
    assert!(Codeplug::decode(&read).iddb.is_some(), "a read takes the header");
    let held = r.port_mut().image().to_vec();
    assert!(r.write_iddb(&read, &mut |_, _| {}).is_err());
    assert_eq!(r.port_mut().image(), held);
}

/// Any one message may get lost while an ID database is written and read back.
#[test]
fn an_id_database_survives_the_loss_of_any_one_message() {
    let mut img = Image::blank();
    iddb::write_n(&mut img, &records(400), 16, usize::MAX).unwrap();
    let go = std::sync::atomic::AtomicBool::new(false);
    let run = |lose: &dyn Fn(&mut FakeRadio), what: &str| {
        let mut r = radio();
        r.timeout = std::time::Duration::from_millis(10);
        lose(r.port_mut());
        r.write_iddb(&img, &mut |_, _| {}).unwrap_or_else(|e| panic!("{what}, write: {e}"));
        let seen = r.iddb_seen(&Default::default()).unwrap_or_else(|e| panic!("{what}, header: {e}")).unwrap();
        assert_eq!(seen.header.count, 400, "{what}");
        let got = r.read_iddb_until(&Default::default(), &mut |_, _| {}, &go).unwrap_or_else(|e| panic!("{what}, read: {e}")).unwrap();
        assert_eq!(iddb::read(got.bytes()), iddb::read(img.bytes()), "{what}");
        r.port_mut().requests
    };
    let all = run(&|_| {}, "nothing lost");
    for lost in 1..=all {
        run(&|f| f.drop_request = Some(lost), &format!("message {lost} of {all}, to the radio"));
        run(&|f| f.drop_reply_to = Some(lost), &format!("message {lost} of {all}, from the radio"));
    }
}
