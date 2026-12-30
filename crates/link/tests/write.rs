// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

use rfcps_core::fields::put_freq;
use rfcps_core::records::{blank_channel, channel_addr, decode_channel, CH_SIZE};
use rfcps_core::{Codeplug, Image};
use rfcps_link::fake::FakeRadio;
use rfcps_link::{LinkError, Radio};

/// An image with a few channels, as a radio would hold it.
fn image() -> Image {
    let mut cp = Codeplug::decode(&Image::blank());
    for n in 1..=3u16 {
        let mut b = blank_channel();
        put_freq(&mut b, 0x10, 146_000_000 + u64::from(n) * 10_000);
        put_freq(&mut b, 0x14, 146_000_000 + u64::from(n) * 10_000);
        let mut c = decode_channel(n, &b).unwrap();
        c.name = format!("Chan {n}");
        cp.channels.push(c);
    }
    cp.general.radio_name = "N0CALL".into();
    cp.general.dmr_id = 3_100_123;
    cp.encode(&Image::blank())
}

/// A radio holding `base`, the image read from it, and a codeplug to edit.
fn setup() -> (Radio<FakeRadio>, Image, Codeplug) {
    let base = image();
    let mut radio = Radio::new(FakeRadio::new(base.bytes()));
    let read = radio.read_image(&mut |_, _| {}).unwrap();
    let cp = Codeplug::decode(&read);
    (radio, read, cp)
}

fn fake(radio: &mut Radio<FakeRadio>) -> &mut FakeRadio {
    radio.port_mut()
}

#[test]
fn an_edit_writes_only_the_block_it_changes() {
    let (mut radio, base, mut cp) = setup();
    cp.channels[1].name = "Renamed".into();
    let edited = cp.encode(&base);
    let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!(report.blocks, 1);
    assert_eq!(
        fake(&mut radio).written_blocks,
        vec![channel_addr(2) / 4096 * 4096]
    );
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(now.channels[1].name, "Renamed");
    assert_eq!(now.channels[0].name, "Chan 1");
    assert!(radio.verify(&edited).unwrap().is_empty());
}

#[test]
fn nothing_changed_writes_nothing() {
    let (mut radio, base, cp) = setup();
    let same = cp.encode(&base);
    let report = radio.write_image(&base, &same, &mut |_, _| {}).unwrap();
    assert_eq!((report.blocks, report.stream_bytes), (0, 0));
    assert!(fake(&mut radio).written_blocks.is_empty());
}

#[test]
fn a_radio_that_changed_since_it_was_read_is_not_written() {
    let (mut radio, base, mut cp) = setup();
    // someone edits a channel on the radio itself
    let a = channel_addr(3) + CH_SIZE - 1;
    let old = base.bytes()[a];
    fake(&mut radio).poke(a, old ^ 0x01);
    cp.channels[0].name = "Mine".into();
    let edited = cp.encode(&base);
    match radio.write_image(&base, &edited, &mut |_, _| {}) {
        Err(LinkError::RadioChanged(n)) => assert!(n >= 1),
        other => panic!("{other:?}"),
    }
    assert!(fake(&mut radio).written_blocks.is_empty());
}

#[test]
fn the_radios_own_bytes_outside_the_regions_are_kept() {
    let (mut radio, base, mut cp) = setup();
    // block 0 holds codeplug data from 0x80 on and bytes the codeplug doesn't cover before it
    fake(&mut radio).poke(0x10, 0x55);
    fake(&mut radio).poke(0x6F00, 0x77);
    cp.general.radio_name = "NEWNAME".into();
    let edited = cp.encode(&base);
    let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!(report.blocks, 1);
    assert_eq!(fake(&mut radio).image()[0x10], 0x55);
    assert_eq!(fake(&mut radio).image()[0x6F00], 0x77);
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(now.general.radio_name, "NEWNAME");
}

/// INFO says how much of a block a request may carry. A radio that says none, or more than a request holds, gets the block
/// in pieces that fit, and the write doesn't stop halfway.
#[test]
fn a_radio_that_says_an_impossible_piece_size_is_written_all_the_same() {
    for per in [0, 1, 61, 62, 255] {
        let (mut radio, base, mut cp) = setup();
        fake(&mut radio).data_per_write = per;
        cp.channels[0].name = "Pieces".into();
        let edited = cp.encode(&base);
        assert_eq!(radio.write_image(&base, &edited, &mut |_, _| {}).unwrap().blocks, 1, "{per}");
        assert!(radio.verify(&edited).unwrap().is_empty(), "{per}");
    }
}

#[test]
fn a_block_refused_once_is_sent_again() {
    let (mut radio, base, mut cp) = setup();
    cp.channels[0].name = "Again".into();
    let edited = cp.encode(&base);
    fake(&mut radio).refuse_next_end = Some(8); // a corrupt stream: send the block again
    let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!(report.blocks, 1);
    assert_eq!(
        Codeplug::decode(&Image::from_bytes(fake(&mut radio).image())).channels[0].name,
        "Again"
    );
}

#[test]
fn a_refusal_a_resend_cannot_fix_stops_the_write() {
    let (mut radio, base, mut cp) = setup();
    cp.channels[0].name = "Never".into();
    let edited = cp.encode(&base);
    fake(&mut radio).refuse_next_end = Some(9); // a flash failure
    match radio.write_image(&base, &edited, &mut |_, _| {}) {
        Err(LinkError::Status {
            status: 7,
            reason: Some(9),
        }) => {}
        other => panic!("{other:?}"),
    }
    assert!(fake(&mut radio).written_blocks.is_empty());
    // the session was ended: a new write works
    assert_eq!(
        radio
            .write_image(&base, &edited, &mut |_, _| {})
            .unwrap()
            .blocks,
        1
    );
}

/// A radio straight from its original firmware (settings-store.md 5) refuses to begin a write with a bare reason code.
#[test]
fn a_radio_that_is_not_prepared_is_told_before_a_write_begins() {
    let edited = |cp: &mut Codeplug, base: &Image| {
        cp.channels[1].name = "Renamed".into();
        cp.encode(base)
    };
    // what STORAGE INFO says, whether the firmware knows it, and whether the message is the one that helps
    for (region, storage_command, unprepared) in [(2, true, true), (2, false, true), (0, true, false)] {
        let (mut radio, base, mut cp) = setup();
        fake(&mut radio).region = region;
        fake(&mut radio).storage_command = storage_command;
        assert_eq!(radio.read_image(&mut |_, _| {}).unwrap().bytes(), base.bytes(), "it can still be read");
        let e = radio.write_image(&base, &edited(&mut cp, &base), &mut |_, _| {}).unwrap_err();
        assert_eq!(matches!(e, LinkError::Unprepared), unprepared, "{e:?}");
        assert_eq!(matches!(e, LinkError::NoFlash), !unprepared, "{e:?}");
        assert_eq!(e.to_string().contains("Choose Write to Radio, then Prepare Radio"), unprepared);
        assert!(e.to_string().contains("Nothing was written."));
        // the same for the ID database, which goes in a write of its own
        let mut db = base.clone();
        rfcps_core::iddb::erase(&mut db);
        assert!(matches!(radio.write_iddb(&db, &mut |_, _| {}), Err(LinkError::Unprepared | LinkError::NoFlash)));
        assert!(fake(&mut radio).written_blocks.is_empty() && fake(&mut radio).image() == base.bytes());
    }
}

#[test]
fn a_lost_answer_does_not_change_what_is_said_of_an_unprepared_radio() {
    for lost in 1..=2 {
        for request in [false, true] {
            let (mut radio, _, _) = setup();
            let f = fake(&mut radio);
            f.region = 2;
            let n = f.requests + lost;
            *(if request { &mut f.drop_request } else { &mut f.drop_reply_to }) = Some(n);
            assert!(matches!(radio.writable_info(), Err(LinkError::Unprepared)), "message {lost} lost, the request: {request}");
        }
    }
}

#[test]
fn a_staged_write_lands_at_the_commit() {
    let base = image();
    let mut f = FakeRadio::new(base.bytes());
    f.stage_max = 8;
    let mut radio = Radio::new(f);
    let read = radio.read_image(&mut |_, _| {}).unwrap();
    let mut cp = Codeplug::decode(&read);
    cp.channels[2].name = "Staged".into();
    cp.general.radio_name = "STAGED".into();
    let edited = cp.encode(&read);
    let report = radio.write_image(&read, &edited, &mut |_, _| {}).unwrap();
    assert_eq!(report.blocks, 2);
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(
        (
            now.channels[2].name.as_str(),
            now.general.radio_name.as_str()
        ),
        ("Staged", "STAGED")
    );
}

#[test]
fn verify_reports_what_the_radio_does_not_hold() {
    let (mut radio, base, mut cp) = setup();
    cp.channels[0].name = "Not written".into();
    let edited = cp.encode(&base);
    assert_eq!(radio.verify(&edited).unwrap().len(), 1);
    assert!(radio.verify(&base).unwrap().is_empty());
}

// --- The settings area (codeplug-settings.md) ---

use rfcps_core::kv::{self, AreaState, Keys, KV_ADDR, KV_SIZE};

/// `image()` with some keys in its settings area, as a radio that has been set up would hold it.
fn image_with_keys(keys: &Keys) -> Image {
    let mut img = image();
    assert!(kv::put_keys(img.bytes_mut(), keys));
    img
}

fn setup_keys(keys: &Keys) -> (Radio<FakeRadio>, Image, Codeplug) {
    let mut radio = Radio::new(FakeRadio::new(image_with_keys(keys).bytes()));
    let read = radio.read_image(&mut |_, _| {}).unwrap();
    let cp = Codeplug::decode(&read);
    (radio, read, cp)
}

fn radio_keys(radio: &mut Radio<FakeRadio>) -> Keys {
    kv::decode_keys(fake(radio).image())
}

#[test]
fn a_key_edit_writes_only_the_settings_block() {
    let (mut radio, base, mut cp) = setup();
    assert_eq!(kv::decode_area(base.bytes()).state, AreaState::Empty);
    cp.general.keys.ars_server = Some(3_100_001);
    cp.general.keys.battery_tone = Some(false);
    let edited = cp.encode(&base);
    let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!(report.blocks, 1);
    assert_eq!(fake(&mut radio).written_blocks, vec![KV_ADDR]);
    let k = radio_keys(&mut radio);
    assert_eq!((k.ars_server, k.battery_tone), (Some(3_100_001), Some(false)));
    assert!(radio.verify(&edited).unwrap().is_empty());
    // And nothing else on the radio moved.
    let now = fake(&mut radio).image().to_vec();
    let diff: Vec<usize> = (0..now.len()).filter(|&i| now[i] != base.bytes()[i]).collect();
    assert!(diff.iter().all(|&i| (KV_ADDR..KV_ADDR + KV_SIZE).contains(&i)));
}

#[test]
fn an_edit_that_leaves_the_keys_alone_never_writes_the_area() {
    let keys = Keys { ars_server: Some(5), ..Keys::default() };
    let (mut radio, base, mut cp) = setup_keys(&keys);
    cp.channels[1].name = "Renamed".into();
    let edited = cp.encode(&base);
    radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!(fake(&mut radio).written_blocks, vec![channel_addr(2) / 4096 * 4096]);
    assert_eq!(radio_keys(&mut radio), keys);
}

#[test]
fn a_key_changed_on_the_radio_since_the_read_is_kept() {
    let keys = Keys { ars_server: Some(5), ..Keys::default() };
    let (mut radio, base, mut cp) = setup_keys(&keys);
    // The radio's own menu sets the IP gateway and a tone after the read: its area changes.
    let mut now = fake(&mut radio).image().to_vec();
    let theirs = Keys { ars_server: Some(5), ip_gateway: Some(9), tx_deny_tone: Some(true), ..Keys::default() };
    assert!(kv::put_keys(&mut now, &theirs));
    for (i, &v) in now.iter().enumerate().skip(KV_ADDR).take(KV_SIZE) {
        fake(&mut radio).poke(i, v);
    }
    // The edit sets the ARS server and renames a channel.
    cp.general.keys.ars_server = Some(77);
    cp.channels[0].name = "Mine".into();
    let edited = cp.encode(&base);
    radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    let k = radio_keys(&mut radio);
    assert_eq!(k.ars_server, Some(77), "the edit");
    assert_eq!(k.ip_gateway, Some(9), "the radio's own change kept");
    assert_eq!(k.tx_deny_tone, Some(true), "the radio's own change kept");
    let c = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(c.channels[0].name, "Mine");
}

#[test]
fn an_edit_with_no_key_change_does_not_undo_a_key_set_on_the_radio() {
    let (mut radio, base, mut cp) = setup();
    let mut now = fake(&mut radio).image().to_vec();
    assert!(kv::put_keys(&mut now, &Keys { ip_gateway: Some(9), ..Keys::default() }));
    for (i, &v) in now.iter().enumerate().skip(KV_ADDR).take(KV_SIZE) {
        fake(&mut radio).poke(i, v);
    }
    cp.channels[0].name = "Mine".into();
    let edited = cp.encode(&base);
    radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!(radio_keys(&mut radio).ip_gateway, Some(9));
}

#[test]
fn an_area_of_a_newer_version_is_never_overwritten() {
    let keys = Keys { ars_server: Some(5), ..Keys::default() };
    let (mut radio, base, mut cp) = setup_keys(&keys);
    fake(&mut radio).poke(KV_ADDR + 4, 2); // a later version's area
    let sector = fake(&mut radio).image()[KV_ADDR..KV_ADDR + KV_SIZE].to_vec();
    cp.general.keys.ars_server = Some(99); // the edit is lost, by design
    cp.channels[0].name = "Mine".into();
    let edited = cp.encode(&base);
    radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!(fake(&mut radio).image()[KV_ADDR..KV_ADDR + KV_SIZE], sector[..]);
    let c = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(c.channels[0].name, "Mine");
}

#[test]
fn an_image_without_an_area_does_not_erase_the_radios_keys() {
    let keys = Keys { ars_server: Some(5), call_end_tone: Some(false), ..Keys::default() };
    let (mut radio, _read, _cp) = setup_keys(&keys);
    // A file from another tool: the same codeplug with 0xFF where the area goes.
    let base = image();
    let mut cp = Codeplug::decode(&base);
    cp.channels[0].name = "FromFile".into();
    let file = cp.encode(&base);
    assert_eq!(kv::decode_area(file.bytes()).state, AreaState::Empty);
    radio.write_image(&base, &file, &mut |_, _| {}).unwrap();
    assert_eq!(radio_keys(&mut radio), keys);
}

// --- Channel modes (channel-modes.md) ---

use rfcps_core::modes::{self, NxdnConv, P25Conv, Params};
use rfcps_core::records::Mode;

#[test]
fn a_p25_channel_writes_its_record_and_its_tag() {
    let (mut radio, base, mut cp) = setup();
    modes::set_kind(&mut cp.channels[1], modes::KIND_P25, Mode::Dmr, &[]);
    cp.channels[1].tagged.as_mut().unwrap().params = Params::P25(P25Conv { squelch: 1, rx_nac: 0x123, tx_nac: 0x123 });
    cp.mode_settings.p25_unit_id = 3_100_001;
    let edited = cp.encode(&base);
    let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    // The channel's block and the settings area's: the record first, then its tag.
    assert_eq!(report.blocks, 2);
    assert_eq!(fake(&mut radio).written_blocks, vec![channel_addr(2) / 4096 * 4096, KV_ADDR]);
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    let c = now.channel(2).unwrap();
    assert_eq!(c.kind(), modes::KIND_P25);
    assert_eq!(c.tagged.as_ref().unwrap().params, Params::P25(P25Conv { squelch: 1, rx_nac: 0x123, tx_nac: 0x123 }));
    // The record a reader without tags sees is receive-only DMR: it can't transmit.
    assert!(c.rx_only && c.mode == Mode::Dmr);
    assert_eq!(now.mode_settings.p25_unit_id, 3_100_001);
    assert!(radio.verify(&edited).unwrap().is_empty());
}

#[test]
fn an_nxdn_tag_follows_a_rename_and_is_removed_with_its_channel() {
    let (mut radio, base, mut cp) = setup();
    modes::set_kind(&mut cp.channels[0], modes::KIND_NXDN, Mode::Dmr, &[]);
    cp.channels[0].tagged.as_mut().unwrap().params = Params::Nxdn(NxdnConv { rate9600: false, squelch: 0, rx_ran: 5, tx_ran: 5, tx_key_id: None });
    let one = cp.encode(&base);
    radio.write_image(&base, &one, &mut |_, _| {}).unwrap();
    assert_eq!(radio.read_image(&mut |_, _| {}).unwrap().bytes(), one.bytes());

    // Renamed: the tag follows, so the channel is still NXDN.
    let mut cp = Codeplug::decode(&one);
    cp.channels[0].name = "Renamed".into();
    let two = cp.encode(&one);
    radio.write_image(&one, &two, &mut |_, _| {}).unwrap();
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(now.channels[0].name, "Renamed");
    assert_eq!(now.channels[0].kind(), modes::KIND_NXDN);

    // Deleted: its tag goes with it.
    let mut cp = Codeplug::decode(&two);
    cp.channels.remove(0);
    let three = cp.encode(&two);
    radio.write_image(&two, &three, &mut |_, _| {}).unwrap();
    let area = rfcps_core::kv::decode_area(fake(&mut radio).image());
    assert!(area.entries.iter().all(|e| !(0x0400..0x0800).contains(&e.key)), "{:?}", area.entries);
}

#[test]
fn an_nxdn_system_with_scrambler_keys_writes_and_a_deleted_key_leaves_the_area() {
    use rfcps_core::systems::{self as sys, System, TrafficKey};
    let (mut radio, base, mut cp) = setup();
    let mut s = System::new(sys::SYSTEM_NXDN, "Net");
    s.traffic_keys = vec![
        TrafficKey { slot: None, id: 5, seed: 99, flags: 0 },
        TrafficKey { slot: None, id: 9, seed: 31000, flags: 0 },
    ];
    cp.systems.push(s);
    modes::set_kind(&mut cp.channels[0], modes::KIND_NXDN, Mode::Dmr, &cp.systems.clone());
    {
        let t = cp.channels[0].tagged.as_mut().unwrap();
        t.system = 0;
        t.params = Params::Nxdn(NxdnConv { tx_key_id: Some(9), ..NxdnConv::default() });
    }
    let one = cp.encode(&base);
    radio.write_image(&base, &one, &mut |_, _| {}).unwrap();
    assert!(radio.verify(&one).unwrap().is_empty());
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(now.systems.len(), 1);
    let keys: Vec<(u16, u16)> = now.systems[0].traffic_keys.iter().map(|k| (k.id, k.seed)).collect();
    assert_eq!(keys, vec![(5, 99), (9, 31000)]);
    match &now.channels[0].tagged.as_ref().unwrap().params {
        Params::Nxdn(p) => assert_eq!(p.tx_key_id, Some(9)),
        other => panic!("{other:?}"),
    }

    // A key taken out goes; the other keeps its slot.
    let mut cp = Codeplug::decode(&one);
    cp.systems[0].traffic_keys.remove(0);
    let two = cp.encode(&one);
    radio.write_image(&one, &two, &mut |_, _| {}).unwrap();
    let area = rfcps_core::kv::decode_area(fake(&mut radio).image());
    let slots: Vec<u16> = area.entries.iter().map(|e| e.key).filter(|k| (0x1900..0x1D00).contains(k)).collect();
    assert_eq!(slots.len(), 1, "{slots:?}");
    // Deleted with its system: no traffic key stays.
    let mut cp = Codeplug::decode(&two);
    cp.remove_system(1);
    let three = cp.encode(&two);
    radio.write_image(&two, &three, &mut |_, _| {}).unwrap();
    let area = rfcps_core::kv::decode_area(fake(&mut radio).image());
    assert!(area.entries.iter().all(|e| !(0x1900..0x1D00).contains(&e.key)), "{:?}", area.entries);
    // The channel stays NXDN, on no system.
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(now.channels[0].kind(), modes::KIND_NXDN);
    assert_eq!(now.channels[0].tagged.as_ref().unwrap().system, 0xFF);
}

#[test]
fn a_file_without_an_area_keeps_the_radios_tags() {
    // The radio holds a P25 channel 2.
    let mut cp = Codeplug::decode(&image());
    modes::set_kind(&mut cp.channels[1], modes::KIND_P25, Mode::Dmr, &[]);
    let with_tag = cp.encode(&image());
    let mut radio = Radio::new(FakeRadio::new(with_tag.bytes()));
    let read = radio.read_image(&mut |_, _| {}).unwrap();
    // A file from another tool: what was read (channel 2's record is the stand-in), nothing in the area, one channel
    // edited.
    let mut cp = Codeplug::decode(&read);
    cp.channels[2].name = "From file".into();
    let mut file = cp.encode(&read);
    file.bytes_mut()[KV_ADDR..KV_ADDR + KV_SIZE].fill(0xFF);
    radio.write_image(&read, &file, &mut |_, _| {}).unwrap();
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(now.channel(2).unwrap().kind(), modes::KIND_P25, "the radio's tag is kept");
    assert_eq!(now.channel(3).unwrap().name, "From file");
}

#[test]
fn a_system_and_a_channel_on_it_write_and_read_back() {
    use rfcps_core::systems::{self, EntryBody, SysEntry, System, SystemFields};
    let (mut radio, base, mut cp) = setup();
    let mut s = System::new(systems::SYSTEM_P25_TRUNK, "Test Net");
    s.number = 1;
    s.entries.push(SysEntry {
        cls: 0,
        group: 0,
        control: true,
        flags: 0,
        body: EntryBody::P25Control { iden: 1, chan_no: 5, rx_hz: 851_012_500, tx_hz: 806_012_500 },
        raw: Vec::new(),
    });
    cp.systems.push(s);
    let systems = cp.systems.clone();
    modes::set_kind(&mut cp.channels[2], modes::KIND_P25_TRUNK, Mode::Dmr, &systems);
    let edited = cp.encode(&base);
    radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(now.systems.len(), 1);
    assert_eq!(now.systems[0].name, "Test Net");
    assert!(!now.systems[0].tx, "a new system is listen only");
    assert!(matches!(now.systems[0].fields, SystemFields::P25Trunk(_)));
    let c = now.channel(3).unwrap();
    assert_eq!(c.kind(), modes::KIND_P25_TRUNK);
    assert_eq!((c.rx_hz, c.tx_hz), (851_012_500, 806_012_500));
    assert!(c.rx_only && !c.tagged.as_ref().unwrap().tx, "receive only on both counts");
    assert!(radio.verify(&edited).unwrap().is_empty());

    // Deleting the system takes its entries and the tag's system away, and the channel is plain and receive only.
    let mut cp = Codeplug::decode(&edited);
    cp.remove_system(1);
    let gone = cp.encode(&edited);
    radio.write_image(&edited, &gone, &mut |_, _| {}).unwrap();
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert!(now.systems.is_empty());
    assert_eq!(now.channel(3).unwrap().kind(), 0);
    let area = rfcps_core::kv::decode_area(fake(&mut radio).image());
    assert!(area.entries.iter().all(|e| !(0x0100..0x0400).contains(&e.key) || (0x0400..0x0800).contains(&e.key)), "{:?}", area.entries);
}

#[test]
fn a_tier_iii_system_with_a_key_writes_and_a_delete_takes_its_secret_and_records() {
    use rfcps_core::kv;
    use rfcps_core::systems::{self, EntryBody, SysEntry, System, SystemFields, T3Key, T3System};
    let (mut radio, base, mut cp) = setup();
    let mut s = System::new(systems::SYSTEM_T3, "T3 Net");
    s.number = 1;
    s.fields = SystemFields::T3(T3System { model: 1, net: 5, ..T3System::default() });
    s.needs_key = true;
    s.secret = Some(systems::encode_t3_key(&T3Key { key: [7; 16], psn: 0 }, None));
    s.entries.push(SysEntry {
        cls: 0,
        group: 0xFF,
        control: true,
        flags: 0,
        body: EntryBody::T3Channel { lcn: 1, rx_hz: 438_100_000, tx_hz: 443_100_000, cc: None },
        raw: Vec::new(),
    });
    cp.systems.push(s);
    let systems = cp.systems.clone();
    modes::set_kind(&mut cp.channels[2], modes::KIND_T3, Mode::Dmr, &systems);
    let edited = cp.encode(&base);
    radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!(now.systems.len(), 1);
    assert!(now.systems[0].needs_key && now.systems[0].secret.is_some());
    assert_eq!(now.channel(3).unwrap().kind(), modes::KIND_T3);
    assert!(radio.verify(&edited).unwrap().is_empty());

    // The system's own records, put in as another tool would have, go with it when the system is deleted.
    let mut bytes = fake(&mut radio).image().to_vec();
    let entries = kv::entries_for_write(&bytes).unwrap();
    let with = kv::set_value(&kv::set_value(&entries, systems::T3_POLL_KEY, &[1]), systems::T3_SUPL_KEY, &[2]);
    assert!(kv::put_entries(&mut bytes, &entries, &with));
    for (i, &v) in bytes.iter().enumerate().skip(kv::KV_ADDR).take(kv::KV_SIZE) {
        fake(&mut radio).poke(i, v);
    }
    let read = radio.read_image(&mut |_, _| {}).unwrap();
    let mut cp = Codeplug::decode(&read);
    cp.remove_system(1);
    let gone = cp.encode(&read);
    radio.write_image(&read, &gone, &mut |_, _| {}).unwrap();
    let area = kv::decode_area(fake(&mut radio).image());
    let keys: Vec<u16> = area.entries.iter().map(|e| e.key).collect();
    assert!(keys.iter().all(|k| !(0x0100..0x0400).contains(k) && *k != 0x0800 && *k != 0x0900 || (0x0400..0x0800).contains(k)), "{keys:?}");
}

// --- DTMF contacts and APRS configurations ---

#[test]
fn dtmf_contacts_and_aprs_configurations_write_only_their_blocks_and_delete_cleanly() {
    use rfcps_core::records::{Aprs, DtmfContact, APRS_BASE, DTMF_CONTACTS};
    let (mut radio, base, mut cp) = setup();
    fake(&mut radio).features = "FM,DMR,CPS_FAST,APRS_CPS".into();
    cp.dtmf_contacts.push(DtmfContact { number: 1, name: "Gate".into(), code: "1234A#*".into() });
    let mut a = Aprs::new(1, "Mobile");
    a.ssid = 9;
    a.path1 = "WIDE1-1".into();
    a.comment = "A comment".into();
    a.tx_hz = 144_390_000;
    a.lat = 37.7749;
    a.lon = -122.4194;
    a.use_fixed = true;
    cp.aprs.push(a);
    let edited = cp.encode(&base);
    let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    // The APRS record and the DTMF record are in different 4 KB blocks.
    let blocks = [APRS_BASE / 4096 * 4096, DTMF_CONTACTS / 4096 * 4096];
    assert_eq!(report.blocks, 2);
    assert_eq!(fake(&mut radio).written_blocks, blocks.to_vec());
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert_eq!((now.dtmf_contacts[0].name.as_str(), now.dtmf_contacts[0].code.as_str()), ("Gate", "1234A#*"));
    assert_eq!((now.aprs[0].name.as_str(), now.aprs[0].path1.as_str(), now.aprs[0].tx_hz), ("Mobile", "WIDE1-1", 144_390_000));
    assert!(radio.verify(&edited).unwrap().is_empty());

    // Taking them out erases their records.
    let mut cp = Codeplug::decode(&edited);
    cp.dtmf_contacts.clear();
    rfcps_core::order::remove(&mut cp, rfcps_core::bulk::Table::Aprs, &[1]);
    let gone = cp.encode(&edited);
    radio.write_image(&edited, &gone, &mut |_, _| {}).unwrap();
    let now = Codeplug::decode(&Image::from_bytes(fake(&mut radio).image()));
    assert!(now.dtmf_contacts.is_empty() && now.aprs.is_empty());
}

/// Any one message of a write may get lost, on its way to the radio or back: the write goes through, and says so. On a radio
/// that writes each block as it ends, on one that stages them, and with blocks sent as patches.
#[test]
fn a_write_survives_the_loss_of_any_one_message() {
    let base = image();
    let mut cp = Codeplug::decode(&base);
    cp.channels[1].name = "Renamed".into();
    cp.general.radio_name = "N1CALL".into();
    let edited = cp.encode(&base);
    for (stage_max, patch_blocks) in [(0, false), (8, false), (0, true), (8, true)] {
        // `lose` picks what the radio loses; returns how many messages there were
        let write = |lose: &dyn Fn(&mut FakeRadio), what: &str| {
            let mut f = FakeRadio::new(base.bytes());
            (f.stage_max, f.patch_blocks) = (stage_max, patch_blocks);
            lose(&mut f);
            let mut radio = Radio::new(f);
            radio.timeout = std::time::Duration::from_millis(10);
            let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!(report.blocks, 2, "{what}");
            let all = fake(&mut radio).requests;
            assert_eq!((fake(&mut radio).drop_request, fake(&mut radio).drop_reply_to), (None, None), "{what}: it was lost");
            assert!(radio.verify(&edited).unwrap().is_empty(), "{what}");
            all
        };
        let all = write(&|_| {}, "nothing lost");
        for lost in 1..=all {
            let what = format!("message {lost} of {all}, staging {stage_max}, patches {patch_blocks}");
            write(&|f| f.drop_request = Some(lost), &format!("{what}, to the radio"));
            write(&|f| f.drop_reply_to = Some(lost), &format!("{what}, from the radio"));
            // damaged on its way: the command, the length (both ways) and the last byte
            for (byte, bits) in [(2, 1), (4, 0x80), (5, 1), (5, 0x40), (usize::MAX, 1)] {
                write(&|f| f.damage_reply_to = Some((lost, byte, bits)), &format!("{what}, damaged: byte {byte}, bits {bits:#x}"));
            }
        }
    }
}

/// A plug may lose its contact for a moment: a request and the ping behind it are lost, the second ping is answered. On a bad
/// line the ping may be answered and what is sent next is lost.
#[test]
fn a_write_survives_two_losses_in_a_row() {
    let base = image();
    let mut cp = Codeplug::decode(&base);
    cp.channels[1].name = "Renamed".into();
    cp.general.radio_name = "N1CALL".into();
    let edited = cp.encode(&base);
    for stage_max in [0, 8] {
        let write = |deaf: Vec<usize>| {
            let mut f = FakeRadio::new(base.bytes());
            f.stage_max = stage_max;
            let mut radio = Radio::new(f);
            radio.timeout = std::time::Duration::from_millis(10);
            radio.ping().unwrap(); // the radio was there a moment ago
            fake(&mut radio).deaf = deaf.clone();
            let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap_or_else(|e| panic!("messages {deaf:?}, staging {stage_max}: {e}"));
            assert_eq!(report.blocks, 2);
            let all = fake(&mut radio).requests;
            assert!(radio.verify(&edited).unwrap().is_empty(), "messages {deaf:?}, staging {stage_max}");
            all
        };
        for n in 2..=write(vec![]) {
            write(vec![n, n + 1]);
            write(vec![n, n + 2]);
        }
    }
}

/// The cable comes out at every point of a write. Whenever the radio's codeplug is not what it was, the error says that it may
/// be incomplete, and the same codeplug can be written again; an error that doesn't say so means that nothing was written. A
/// radio with a staging area copies the blocks in at COMMIT: before that nothing was.
#[test]
fn a_write_that_stopped_halfway_says_so_and_can_be_written_again() {
    let base = image();
    let mut cp = Codeplug::decode(&base);
    cp.channels[1].name = "Renamed".into();
    cp.general.radio_name = "N1CALL".into();
    let edited = cp.encode(&base);
    let life = std::time::Duration::from_millis(60);
    for stage_max in [0, 8] {
        // the number of the message with COMMIT
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut plain = Radio::new(FakeRadio::new(base.bytes()));
        fake(&mut plain).stage_max = stage_max;
        let log = seen.clone();
        plain.watch(Box::new(move |e| log.lock().unwrap().push((e.cmd, e.op))));
        plain.write_image(&base, &edited, &mut |_, _| {}).unwrap();
        let commit = seen.lock().unwrap().iter().position(|m| *m == (0x1C, Some(7))).unwrap() + 1;
        let (mut halfway, mut untouched) = (0, 0);
        for n in 1.. {
            let mut f = FakeRadio::new(base.bytes());
            (f.stage_max, f.gone_from, f.session_life) = (stage_max, Some(n), Some(life));
            let mut radio = Radio::new(f);
            radio.timeout = std::time::Duration::from_millis(5);
            let Err(e) = radio.write_image(&base, &edited, &mut |_, _| {}) else { break };
            let changed = fake(&mut radio).image() != base.bytes();
            match &e {
                LinkError::Incomplete(why) => {
                    halfway += 1;
                    assert!(stage_max == 0 || n >= commit, "message {n}: COMMIT is number {commit}, so nothing is in the codeplug");
                    assert!(matches!(**why, LinkError::Timeout), "{n}: {why}");
                    assert!(e.to_string().starts_with("the radio did not answer. The codeplug on the radio may be incomplete: "), "{e}");
                }
                e => {
                    untouched += 1;
                    assert!(!changed, "from message {n}, staging {stage_max}: the codeplug changed, but the error is only \"{e}\"");
                }
            }
            // the cable is back, and the radio has ended the session: what it holds is the base of the next write
            fake(&mut radio).gone_from = None;
            std::thread::sleep(life);
            let holds = radio.read_image(&mut |_, _| {}).unwrap();
            radio.write_image(&holds, &edited, &mut |_, _| {}).unwrap_or_else(|e| panic!("again, after message {n}, staging {stage_max}: {e}"));
            assert!(radio.verify(&edited).unwrap().is_empty());
        }
        assert!(halfway > 3 && untouched > 3, "staging {stage_max}: {halfway} halfway, {untouched} untouched");
    }
}

/// A radio that refuses the first block has not changed anything.
#[test]
fn a_refused_first_block_leaves_the_codeplug_as_it_was() {
    let (mut radio, base, mut cp) = setup();
    cp.general.radio_name = "N1CALL".into();
    let edited = cp.encode(&base);
    fake(&mut radio).refuse_next_end = Some(2);
    let e = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap_err();
    assert!(matches!(e, LinkError::Status { status: 7, reason: Some(2) }), "{e:?}");
    assert_eq!(fake(&mut radio).image(), base.bytes());
}

/// The radio ends a write session 10 s after its last request, five times what a reply is waited for. When the reply to a
/// block's END is lost, the block goes out again before that: else a radio without staging is left with half a codeplug.
#[test]
fn a_block_whose_end_is_not_answered_goes_out_again_in_the_same_session() {
    let (radio, base, mut cp) = setup();
    let mut f = radio.into_inner();
    let timeout = std::time::Duration::from_millis(100);
    (f.session_life, f.drop_next_end_reply) = (Some(timeout * 5), true);
    let mut radio = Radio::new(f);
    radio.timeout = timeout;
    cp.channels[1].name = "Renamed".into();
    cp.general.radio_name = "N1CALL".into();
    let edited = cp.encode(&base);
    let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!((report.blocks, fake(&mut radio).written_blocks.len()), (2, 3), "the first block twice");
    assert!(radio.verify(&edited).unwrap().is_empty());
}

/// A write on a fresh connection to a radio that loses the first reply: `settle` takes it, the write goes through.
#[test]
fn settle_takes_a_lost_first_reply_before_a_write() {
    let (radio, base, mut cp) = setup();
    let mut fake = radio.into_inner();
    fake.drop_replies = 1;
    let mut radio = Radio::new(fake);
    radio.settle();
    cp.channels[1].name = "Renamed".into();
    let edited = cp.encode(&base);
    let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!(report.blocks, 1);
    assert!(radio.verify(&edited).unwrap().is_empty());
}

#[test]
fn a_kept_identity_has_the_radio_s_p25_and_nxdn_unit_ids() {
    use rfcps_core::records::keep_identity;
    let with = |p25, nxdn, ars| {
        let mut cp = Codeplug::decode(&image());
        (cp.mode_settings.p25_unit_id, cp.mode_settings.nxdn_unit_id) = (p25, nxdn);
        cp.mode_settings.ysf_callsign = if ars == Some(200) { "N0CALL".into() } else { String::new() };
        cp.general.keys.ars_server = ars;
        cp.encode(&Image::blank())
    };
    let units = |i: &Image| {
        let s = Codeplug::decode(i).mode_settings;
        (s.p25_unit_id, s.nxdn_unit_id)
    };
    let file = with(1111, 2222, Some(200));
    // (the radio's own, the file's): a radio without one stays without, a file without one doesn't take the radio's away,
    // and a radio with no settings area gets the file's area without its IDs
    let none = with(0, 0, Some(200));
    let cases = [
        (with(3333, 4444, None), &file, (3333, 4444)),
        (with(3333, 0, None), &file, (3333, 0)),
        (image(), &file, (0, 0)),
        (with(3333, 4444, None), &none, (3333, 4444)),
    ];
    for (own, file, expect) in cases {
        let mut radio = Radio::new(FakeRadio::new(own.bytes()));
        let current = radio.read_image(&mut |_, _| {}).unwrap();
        let want = keep_identity(file, &current, None).image;
        radio.write_image(&current, &want, &mut |_, _| {}).unwrap();
        let now = Image::from_bytes(fake(&mut radio).image());
        assert_eq!(units(&now), expect);
        // the file's other settings arrive
        let cp = Codeplug::decode(&now);
        assert_eq!((cp.general.keys.ars_server, cp.mode_settings.ysf_callsign.as_str()), (Some(200), "N0CALL"));
    }
    // a file without a settings area leaves the radio's as it is
    let own = with(3333, 4444, Some(5));
    let mut radio = Radio::new(FakeRadio::new(own.bytes()));
    let current = radio.read_image(&mut |_, _| {}).unwrap();
    let want = keep_identity(&image(), &current, None).image;
    radio.write_image(&current, &want, &mut |_, _| {}).unwrap();
    assert_eq!(units(&Image::from_bytes(fake(&mut radio).image())), (3333, 4444));
}

#[test]
fn one_codeplug_goes_into_two_radios_and_each_keeps_its_own_identity() {
    use rfcps_core::records::{decode_general, keep_identity};
    let mut cp = Codeplug::decode(&image());
    cp.channels[0].name = "Shared".into();
    (cp.general.boot_line1, cp.general.boot_line2) = ("File".into(), "Boot".into());
    cp.general.group_hang = 7;
    let file = cp.encode(&Image::blank());
    // the second radio has no identity yet: that is what it keeps
    for (name, id, boot) in [("ALPHA", 3_100_001, "Radio A"), ("", 0, "")] {
        let mut own = Codeplug::decode(&image());
        (own.general.radio_name, own.general.dmr_id) = (name.into(), id);
        own.general.boot_line1 = boot.into();
        let mut radio = Radio::new(FakeRadio::new(own.encode(&Image::blank()).bytes()));
        let current = radio.read_image(&mut |_, _| {}).unwrap();
        let want = keep_identity(&file, &current, None).image;
        radio.write_image(&current, &want, &mut |_, _| {}).unwrap();
        let now = Image::from_bytes(fake(&mut radio).image());
        let g = decode_general(now.bytes());
        assert_eq!((g.radio_name.as_str(), g.dmr_id), (name, id));
        assert_eq!((g.boot_line1.as_str(), g.boot_line2.as_str()), (boot, ""));
        // everything else is the file's
        assert_eq!(g.group_hang, 7);
        assert_eq!(Codeplug::decode(&now).channels[0].name, "Shared");
        // a second write of the same finds nothing to change
        let current = radio.read_image(&mut |_, _| {}).unwrap();
        let want = keep_identity(&file, &current, None).image;
        assert_eq!(radio.write_image(&current, &want, &mut |_, _| {}).unwrap().blocks, 0);
    }
}

/// An APRS configuration goes to a radio in the form its firmware reads, and a second write finds the radio as the first
/// one left it.
#[test]
fn aprs_goes_in_the_form_the_radio_reads() {
    use rfcps_core::records::{Aprs, APRS_BASE, APRS_SIZE};
    let table = |r: &mut Radio<FakeRadio>| fake(r).image()[APRS_BASE + 0x1D];
    let held = |r: &mut Radio<FakeRadio>| Codeplug::decode(&Image::from_bytes(fake(r).image())).aprs;
    for (features, form) in [("FM,DMR,CPS_FAST", b'/'), ("FM,DMR,CPS_FAST,APRS_CPS", 0)] {
        let (mut radio, base, mut cp) = setup();
        fake(&mut radio).features = features.into();
        let mut a = Aprs::new(1, "Car");
        (a.lat, a.lon, a.tx_hz) = (51.5, -0.12, 144_800_000);
        cp.aprs.push(a);
        let first = cp.encode(&base);
        assert_eq!(first.bytes()[APRS_BASE + 0x1D], 0, "the codeplug has the OpenGD77 CPS's form");
        assert!(radio.write_image(&base, &first, &mut |_, _| {}).unwrap().blocks > 0);
        assert_eq!(table(&mut radio), form, "{features}");
        assert_eq!(held(&mut radio), cp.aprs, "{features}: the same settings");
        assert!(radio.holds(&first).unwrap());
        // Again, with nothing changed and with another edit.
        assert_eq!(radio.write_image(&first, &first, &mut |_, _| {}).unwrap().blocks, 0, "{features}");
        cp.aprs[0].comment = "Mobile".into();
        let second = cp.encode(&first);
        assert_eq!(radio.write_image(&first, &second, &mut |_, _| {}).unwrap().blocks, 1, "{features}");
        assert_eq!((table(&mut radio), held(&mut radio)), (form, cp.aprs.clone()), "{features}");
    }
    // One an older radio got from the OpenGD77 CPS stays as it is when something else is edited.
    let (mut radio, base, mut cp) = setup();
    cp.aprs.push(Aprs { tx_hz: 144_800_000, ..Aprs::new(1, "Car") });
    let theirs = cp.encode(&base);
    fake(&mut radio).features = "FM,DMR,CPS_FAST".into();
    for (i, b) in theirs.bytes()[APRS_BASE..APRS_BASE + APRS_SIZE].iter().enumerate() {
        fake(&mut radio).poke(APRS_BASE + i, *b);
    }
    let base = radio.read_image(&mut |_, _| {}).unwrap();
    let mut cp = Codeplug::decode(&base);
    cp.channels[0].name = "Mine".into();
    radio.write_image(&base, &cp.encode(&base), &mut |_, _| {}).unwrap();
    assert_eq!(fake(&mut radio).image()[APRS_BASE..APRS_BASE + APRS_SIZE], theirs.bytes()[APRS_BASE..APRS_BASE + APRS_SIZE]);
}
