// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! The encryption keys a radio holds, in a write of a codeplug that didn't come from it.
//!
//! A saved file has no keys unless the person asked for them (channel-modes.md 8), and such a write replaces the radio's
//! settings area (codeplug-settings.md 7): the keys went from the radio without a word. Here the radio's stay for every
//! system the codeplug has too, and those that would still go are named, for a question before the write.

use crate::fields::get_name;
use crate::kv::{self, AreaState, Entry};
use crate::systems::{MAX_TRAFFIC, SECRET_KEY, SYSTEM_KEY, TRAFFIC_KEY};

/// What a write does to the radio's keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RadioKeys {
    /// How many the codeplug doesn't have and the radio keeps.
    pub kept: usize,
    /// How many go, by the name of their system: the codeplug has no such system.
    pub gone: Vec<(String, usize)>,
}

fn is_traffic(e: &Entry) -> bool {
    (TRAFFIC_KEY..TRAFFIC_KEY + MAX_TRAFFIC as u16).contains(&e.key)
}

/// The system (0-based) a secret belongs to.
fn owner(e: &Entry) -> Option<u8> {
    if is_traffic(e) { e.value.first().copied() } else { u8::try_from(e.key - SECRET_KEY).ok() }
}

/// Which of its system's secrets it is: a traffic key's algorithm and ID, or the system's own secret.
fn which(e: &Entry) -> &[u8] {
    if is_traffic(e) { e.value.get(1..4).unwrap_or_default() } else { &[] }
}

/// A system's type and name; `None` without such a system.
fn system(entries: &[Entry], n: u8) -> Option<(u8, String)> {
    let v = kv::get_value(entries, SYSTEM_KEY + u16::from(n)).filter(|v| v.len() >= 28 && v[0] != 0 && v[0] != 0xFF)?;
    Some((v[0], get_name(v, 12, 16)))
}

fn entries(bytes: &[u8]) -> Option<Vec<Entry>> {
    let area = kv::decode_area(bytes);
    (area.state == AreaState::Valid).then(|| kv::dedupe(&area.entries))
}

/// Puts the keys the radio holds (`have`, its image) into `want`, the codeplug on its way to it, for every system both have:
/// one of the same type and name, under any number. The codeplug's own keys go before the radio's, and a key that was
/// removed since the codeplug was `opened` stays removed. A codeplug without a settings area leaves the radio's as it is.
pub fn keep(want: &mut [u8], have: &[u8], opened: &[u8]) -> RadioKeys {
    let mut told = RadioKeys::default();
    let (Some(radio), Some(before)) = (entries(have), entries(want)) else { return told };
    let was = entries(opened).unwrap_or_default();
    let secrets = |list: &[Entry]| list.iter().filter(|e| kv::is_secret(e.key)).cloned().collect::<Vec<_>>();
    let has = |list: &[Entry], n: u8, secret: &Entry| {
        list.iter().any(|e| kv::is_secret(e.key) && is_traffic(e) == is_traffic(secret) && owner(e) == Some(n) && which(e) == which(secret))
    };
    let mut goes = |name: String| match told.gone.iter_mut().find(|(n, _)| *n == name) {
        Some((_, count)) => *count += 1,
        None => told.gone.push((name, 1)),
    };
    let mut out = before.clone();
    for secret in secrets(&radio) {
        let Some(n) = owner(&secret) else { continue };
        let ours = system(&radio, n);
        // the same system in the codeplug, under its number or another
        let twin = ours.as_ref().and_then(|s| std::iter::once(n).chain(0..=u8::MAX).find(|&m| system(&before, m).as_ref() == Some(s)));
        let Some(m) = twin else {
            goes(ours.map_or_else(|| format!("system {}", u16::from(n) + 1), |s| s.1));
            continue;
        };
        if has(&before, m, &secret) || has(&was, m, &secret) {
            continue;
        }
        let mut value = secret.value.clone();
        let key = if is_traffic(&secret) {
            value[0] = m;
            let free = |k: &u16| kv::get_value(&out, *k).is_none();
            std::iter::once(secret.key).chain(TRAFFIC_KEY..TRAFFIC_KEY + MAX_TRAFFIC as u16).find(free)
        } else {
            Some(SECRET_KEY + u16::from(m))
        };
        let Some(key) = key else { continue };
        let more = kv::set_value(&out, key, &value);
        // the area can be full
        if kv::encode_area(&more, None).is_ok() {
            out = more;
            told.kept += 1;
        } else if let Some(s) = ours {
            goes(s.1);
        }
    }
    if told.kept > 0 && !kv::put_entries(want, &before, &out) {
        // not written after all, so none is kept
        let lost = std::mem::take(&mut told.kept);
        told.gone.push(("others".into(), lost));
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kv::{KV_ADDR, KV_SIZE};
    use crate::systems::{SYSTEM_AES, SYSTEM_NXDN, SYSTEM_T3};

    /// A system's record, as short as one can be.
    fn sys(n: u8, type_id: u8, name: &str) -> Entry {
        let mut v = vec![0xFFu8; 32];
        (v[0], v[1], v[2]) = (type_id, 0, 1);
        v[4..12].fill(0);
        v[12..12 + name.len()].copy_from_slice(name.as_bytes());
        Entry { key: SYSTEM_KEY + u16::from(n), value: v }
    }

    fn aes(slot: u16, n: u8, id: u8, fill: u8) -> Entry {
        let mut value = vec![n, 0x25, id, 0, 0];
        value.extend([fill; 32]);
        Entry { key: TRAFFIC_KEY + slot, value }
    }

    fn own(n: u8, fill: u8) -> Entry {
        Entry { key: SECRET_KEY + u16::from(n), value: vec![fill; 16] }
    }

    fn image(list: &[Entry]) -> Vec<u8> {
        let mut b = vec![0xFF; crate::image::CODEPLUG_SPAN];
        b[KV_ADDR..KV_ADDR + KV_SIZE].copy_from_slice(&kv::encode_area(list, None).unwrap());
        b
    }

    fn get(b: &[u8], key: u16) -> Option<Vec<u8>> {
        kv::get_value(&kv::decode_area(b).entries, key).map(<[u8]>::to_vec)
    }

    /// The case it is for: the radio's own codeplug, saved without its keys, opened later and written back.
    #[test]
    fn a_file_saved_without_its_keys_takes_none_from_the_radio() {
        let radio = image(&[sys(0, SYSTEM_AES, "Home"), sys(1, SYSTEM_T3, "County"), aes(0, 0, 7, 0xA1), aes(1, 0, 8, 0xA2), own(1, 0xB1)]);
        let mut file = radio.clone();
        kv::for_file(&mut file, false);
        assert_eq!(kv::count_secrets(&file), 0);
        let opened = file.clone();
        assert_eq!(keep(&mut file, &radio, &opened), RadioKeys { kept: 3, gone: vec![] });
        for key in [TRAFFIC_KEY, TRAFFIC_KEY + 1, SECRET_KEY + 1] {
            assert_eq!(get(&file, key), get(&radio, key), "{key:#x}");
        }
        assert_eq!(kv::count_secrets(&file), 3);
    }

    #[test]
    fn keys_of_a_system_the_codeplug_lacks_are_named() {
        let radio = image(&[sys(0, SYSTEM_AES, "Home"), sys(1, SYSTEM_NXDN, "Club"), aes(0, 0, 7, 0xA1), aes(1, 0, 8, 0xA2), own(1, 0xB1)]);
        // another name, another type, and none at all
        for other in [vec![sys(0, SYSTEM_AES, "Work"), sys(1, SYSTEM_T3, "Club")], vec![sys(4, SYSTEM_NXDN, "Else")]] {
            let mut file = image(&other);
            let before = file.clone();
            let told = keep(&mut file, &radio, &before);
            assert_eq!(told, RadioKeys { kept: 0, gone: vec![("Home".into(), 2), ("Club".into(), 1)] });
            assert!(file == before, "nothing is put into it");
        }
    }

    #[test]
    fn the_codeplugs_own_key_goes_before_the_radios() {
        let radio = image(&[sys(0, SYSTEM_AES, "Home"), aes(0, 0, 7, 0xA1), aes(1, 0, 8, 0xA2)]);
        let mut file = image(&[sys(0, SYSTEM_AES, "Home"), aes(0, 0, 7, 0xC1)]);
        let opened = file.clone();
        assert_eq!(keep(&mut file, &radio, &opened), RadioKeys { kept: 1, gone: vec![] });
        assert_eq!((get(&file, TRAFFIC_KEY).unwrap()[5], get(&file, TRAFFIC_KEY + 1).unwrap()[5]), (0xC1, 0xA2));
    }

    #[test]
    fn a_key_removed_in_the_editor_stays_removed() {
        let radio = image(&[sys(0, SYSTEM_AES, "Home"), aes(0, 0, 7, 0xA1), aes(1, 0, 8, 0xA2)]);
        let opened = radio.clone();
        let mut file = image(&[sys(0, SYSTEM_AES, "Home"), aes(1, 0, 8, 0xA2)]);
        assert_eq!(keep(&mut file, &radio, &opened), RadioKeys::default());
        assert_eq!(get(&file, TRAFFIC_KEY), None);
    }

    /// The codeplug has the system under another number, and its own key where the radio's stood.
    #[test]
    fn a_system_with_another_number_gets_its_keys_there() {
        let radio = image(&[sys(0, SYSTEM_AES, "Home"), sys(1, SYSTEM_T3, "County"), aes(0, 0, 7, 0xA1), own(1, 0xB1)]);
        let mut file = image(&[sys(0, SYSTEM_AES, "New"), sys(3, SYSTEM_T3, "County"), sys(5, SYSTEM_AES, "Home"), aes(0, 0, 7, 0xC1)]);
        let opened = file.clone();
        assert_eq!(keep(&mut file, &radio, &opened), RadioKeys { kept: 2, gone: vec![] });
        assert_eq!(get(&file, TRAFFIC_KEY).unwrap()[..6], [0, 0x25, 7, 0, 0, 0xC1], "its own stays");
        assert_eq!(get(&file, TRAFFIC_KEY + 1).unwrap()[..6], [5, 0x25, 7, 0, 0, 0xA1]);
        assert_eq!(get(&file, SECRET_KEY + 3), Some(vec![0xB1; 16]));
    }

    #[test]
    fn without_an_area_on_either_side_nothing_is_done() {
        let area = image(&[sys(0, SYSTEM_AES, "Home"), aes(0, 0, 7, 0xA1)]);
        let blank = vec![0xFF; crate::image::CODEPLUG_SPAN];
        for (want, have) in [(&blank, &area), (&area, &blank)] {
            let mut file = want.clone();
            assert_eq!(keep(&mut file, have, want), RadioKeys::default());
            assert!(&file == want);
        }
    }

    /// No room for all of them: those that don't fit are named, and nothing else is lost.
    #[test]
    fn keys_that_do_not_fit_are_named() {
        let many: Vec<Entry> = (0..90).map(|i| aes(i, 0, i as u8, 0xA0)).collect();
        let radio = image(&[vec![sys(0, SYSTEM_AES, "Home")], many].concat());
        let filler: Vec<Entry> = (0..8).map(|i| Entry { key: 0x0200 + i, value: vec![9; 60] }).collect();
        let mut file = image(&[vec![sys(0, SYSTEM_AES, "Home")], filler.clone()].concat());
        let opened = file.clone();
        let told = keep(&mut file, &radio, &opened);
        assert!(told.kept > 50 && told.gone == [("Home".to_string(), 90 - told.kept)], "{told:?}");
        assert_eq!(kv::count_secrets(&file), told.kept);
        assert!(filler.iter().all(|e| get(&file, e.key).as_ref() == Some(&e.value)));
    }
}
