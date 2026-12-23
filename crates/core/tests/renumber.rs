// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
//! A system whose number changes takes its records with it: the traffic keys (web #1890) and a Tier III system's
//! short data poll setting and supplementary data (web #1998).

use rfcps_core::kv;
use rfcps_core::qdmr::{export_qdmr, import_qdmr};
use rfcps_core::systems::{
    AesKey, System, TrafficKey, SYSTEM_AES, SYSTEM_NXDN, SYSTEM_T3, T3_POLL_KEY, T3_SUPL_KEY, TRAFFIC_KEY,
};
use rfcps_core::{Codeplug, Image};

fn value(img: &Image, key: u16) -> Option<Vec<u8>> {
    kv::get_value(&kv::decode_area(img.bytes()).entries, key).map(<[u8]>::to_vec)
}

fn with_systems(systems: &[(u8, &str)]) -> Image {
    let base = Image::blank();
    let mut cp = Codeplug::decode(&base);
    for (i, (type_id, name)) in systems.iter().enumerate() {
        let mut s = System::new(*type_id, name);
        s.number = i as u16 + 1;
        if *type_id == SYSTEM_AES {
            s.aes_keys.push(AesKey { slot: None, id: 9, key: [0x55; 32], flags: 0 });
        }
        if *type_id == SYSTEM_NXDN {
            s.traffic_keys.push(TrafficKey { slot: None, id: 1, seed: 99, flags: 0 });
        }
        cp.systems.push(s);
    }
    cp.encode(&base)
}

/// The systems, with each Tier III one given its own two records at its number.
fn with_t3_records(systems: &[(u8, &str)]) -> Image {
    let mut img = with_systems(systems);
    let entries = kv::entries_for_write(img.bytes_mut()).unwrap();
    let mut with = entries.clone();
    for (i, (type_id, _)) in systems.iter().enumerate() {
        if *type_id == SYSTEM_T3 {
            with = kv::set_value(&with, T3_POLL_KEY + i as u16, &[0xA0 + i as u8, 1]);
            with = kv::set_value(&with, T3_SUPL_KEY + i as u16, &[0xB0 + i as u8]);
        }
    }
    assert!(kv::put_entries(img.bytes_mut(), &entries, &with));
    img
}

fn t3_records(img: &Image, number: u16) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    (value(img, T3_POLL_KEY + number - 1), value(img, T3_SUPL_KEY + number - 1))
}

/// Every traffic key record's (system number, key ID octets), sorted.
fn traffic(img: &Image) -> Vec<(u8, Vec<u8>)> {
    let mut v: Vec<(u8, Vec<u8>)> = (0..64)
        .filter_map(|i| value(img, TRAFFIC_KEY + i))
        .map(|r| (r[0] + 1, r[1..].to_vec()))
        .collect();
    v.sort();
    v
}

#[test]
fn a_renumbered_system_keeps_its_traffic_keys() {
    let img = with_systems(&[(SYSTEM_AES, "Fire"), (SYSTEM_NXDN, "Site")]);
    let was = traffic(&img);
    assert_eq!(was.len(), 2);
    let mut cp = Codeplug::decode(&img);
    cp.systems[0].number = 5;
    let moved = traffic(&cp.encode(&img));
    assert_eq!(moved, vec![(2, was[1].1.clone()), (5, was[0].1.clone())]);
}

#[test]
fn swapped_systems_take_their_traffic_keys() {
    let img = with_systems(&[(SYSTEM_AES, "Fire"), (SYSTEM_NXDN, "Site")]);
    let was = traffic(&img);
    let mut cp = Codeplug::decode(&img);
    cp.systems[0].number = 2;
    cp.systems[1].number = 1;
    let swapped = traffic(&cp.encode(&img));
    assert_eq!(swapped, vec![(1, was[1].1.clone()), (2, was[0].1.clone())]);
}

#[test]
fn a_renumbered_tier_iii_system_keeps_its_records() {
    let img = with_t3_records(&[(SYSTEM_T3, "Trunk")]);
    let was = t3_records(&img, 1);
    let mut cp = Codeplug::decode(&img);
    cp.systems[0].number = 4;
    let out = cp.encode(&img);
    assert_eq!(t3_records(&out, 4), was);
    assert_eq!(t3_records(&out, 1), (None, None));
}

#[test]
fn swapped_tier_iii_systems_swap_their_records() {
    let img = with_t3_records(&[(SYSTEM_T3, "One"), (SYSTEM_T3, "Two")]);
    let (one, two) = (t3_records(&img, 1), t3_records(&img, 2));
    let mut cp = Codeplug::decode(&img);
    cp.systems[0].number = 2;
    cp.systems[1].number = 1;
    let out = cp.encode(&img);
    assert_eq!((t3_records(&out, 1), t3_records(&out, 2)), (two, one));
}

#[test]
fn a_new_system_at_a_removed_ones_number_has_none_of_its_records() {
    let img = with_t3_records(&[(SYSTEM_T3, "Old")]);
    let mut cp = Codeplug::decode(&img);
    cp.systems.clear();
    let mut s = System::new(SYSTEM_T3, "New");
    s.number = 1;
    cp.systems.push(s);
    assert_eq!(t3_records(&cp.encode(&img), 1), (None, None));
}

#[test]
fn a_qdmr_import_keeps_a_matched_systems_records() {
    let img = with_t3_records(&[(SYSTEM_NXDN, "Ahead"), (SYSTEM_T3, "Trunk")]);
    let was = t3_records(&img, 2);
    let mut cp = Codeplug::decode(&img);
    // the file drops the system listed ahead of the Tier III one, which moves it to number 1
    let mut fewer = cp.clone();
    fewer.systems.remove(0);
    let (yaml, _) = export_qdmr(&fewer);
    import_qdmr(&mut cp, &yaml).unwrap();
    assert_eq!(cp.systems.len(), 1);
    assert_eq!(t3_records(&cp.encode(&img), 1), was);
}
