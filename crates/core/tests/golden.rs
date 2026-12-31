// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Compares the Rust decoder with RadioFoundry's web editor on a real radio image. Runs only when
//! `RFCPS_IMAGE` (the image) and `RFCPS_GOLDEN` (the web editor's decode of it, as JSON) are set; otherwise it
//! passes without checking anything, so it never needs a radio or personal data in this repository.

use rfcps_core::{records::Mode, Codeplug, Image};
use serde_json::Value;

#[test]
fn matches_the_web_editor_on_a_real_image() {
    let (Ok(img_path), Ok(gold_path)) =
        (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_GOLDEN"))
    else {
        eprintln!("RFCPS_IMAGE / RFCPS_GOLDEN not set: skipped");
        return;
    };
    let image = Image::from_bytes(&std::fs::read(img_path).unwrap());
    let gold: Value = serde_json::from_slice(&std::fs::read(gold_path).unwrap()).unwrap();
    let cp = Codeplug::decode(&image);

    let g = &gold["general"];
    assert_eq!(cp.general.radio_name, g["radioName"].as_str().unwrap());
    assert_eq!(u64::from(cp.general.dmr_id), g["dmrId"].as_u64().unwrap());
    assert_eq!(
        u64::from(cp.general.group_hang),
        g["groupHang"].as_u64().unwrap()
    );
    assert_eq!(
        u64::from(cp.general.private_hang),
        g["privateHang"].as_u64().unwrap()
    );
    assert_eq!(cp.general.boot_line1, g["bootLine1"].as_str().unwrap());
    assert_eq!(cp.general.boot_line2, g["bootLine2"].as_str().unwrap());

    let chs = gold["channels"].as_array().unwrap();
    assert_eq!(cp.channels.len(), chs.len(), "channel count");
    for (c, j) in cp.channels.iter().zip(chs) {
        let at = format!("channel {} {}", c.number, c.name);
        assert_eq!(u64::from(c.number), j["number"].as_u64().unwrap(), "{at}");
        assert_eq!(c.name, j["name"].as_str().unwrap(), "{at}");
        assert_eq!(c.rx_hz, j["rxHz"].as_u64().unwrap(), "{at} rx");
        assert_eq!(c.tx_hz, j["txHz"].as_u64().unwrap(), "{at} tx");
        assert_eq!(c.mode == Mode::Dmr, j["mode"] == "dmr", "{at} mode");
        assert_eq!(
            u64::from(c.power),
            j["power"].as_u64().unwrap(),
            "{at} power"
        );
        assert_eq!(u64::from(c.tot), j["tot"].as_u64().unwrap(), "{at} tot");
        assert_eq!(c.rx_tone, j["rxTone"].as_str().unwrap(), "{at} rx tone");
        assert_eq!(c.tx_tone, j["txTone"].as_str().unwrap(), "{at} tx tone");
        assert_eq!(c.bw, j["bw"].as_f64().unwrap(), "{at} bw");
        assert_eq!(c.rx_only, j["rxOnly"].as_bool().unwrap(), "{at} rx only");
        assert_eq!(
            u64::from(c.squelch),
            j["squelch"].as_u64().unwrap(),
            "{at} squelch"
        );
        assert_eq!(
            u64::from(c.color_code),
            j["colorCode"].as_u64().unwrap(),
            "{at} cc"
        );
        assert_eq!(
            u64::from(c.timeslot),
            j["timeslot"].as_u64().unwrap(),
            "{at} ts"
        );
        assert_eq!(
            u64::from(c.dmr_id),
            j["dmrId"].as_u64().unwrap(),
            "{at} dmr id"
        );
        let contact = j["contact"].as_u64().unwrap_or(0);
        assert_eq!(u64::from(c.contact), contact, "{at} contact");
        assert_eq!(
            u64::from(c.rx_list),
            j["rxList"].as_u64().unwrap_or(0),
            "{at} rx list"
        );
    }

    let zs = gold["zones"].as_array().unwrap();
    assert_eq!(cp.zones.len(), zs.len(), "zone count");
    for (z, j) in cp.zones.iter().zip(zs) {
        assert_eq!(z.slot as u64, j["slot"].as_u64().unwrap());
        assert_eq!(z.name, j["name"].as_str().unwrap());
        let want: Vec<u64> = j["channels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        let got: Vec<u64> = z.channels.iter().map(|&n| u64::from(n)).collect();
        assert_eq!(got, want, "zone {}", z.name);
    }

    let cs = gold["contacts"].as_array().unwrap();
    assert_eq!(cp.contacts.len(), cs.len(), "contact count");
    for (c, j) in cp.contacts.iter().zip(cs) {
        assert_eq!(u64::from(c.number), j["number"].as_u64().unwrap());
        assert_eq!(c.name, j["name"].as_str().unwrap());
        assert_eq!(u64::from(c.id), j["id"].as_u64().unwrap());
        assert_eq!(u64::from(c.timeslot), j["timeslot"].as_u64().unwrap());
    }

    assert_eq!(
        cp.rx_lists.len(),
        gold["rxLists"].as_array().unwrap().len(),
        "rx list count"
    );
    eprintln!(
        "matched: {} channels, {} zones, {} contacts, {} rx lists",
        cp.channels.len(),
        cp.zones.len(),
        cp.contacts.len(),
        cp.rx_lists.len()
    );
}

/// Decoding a real image and encoding it again, unedited, gives the same bytes: nothing is lost or invented.
#[test]
fn a_real_image_round_trips_byte_for_byte() {
    let Ok(img_path) = std::env::var("RFCPS_IMAGE") else {
        eprintln!("RFCPS_IMAGE not set: skipped");
        return;
    };
    let image = Image::from_bytes(&std::fs::read(img_path).unwrap());
    let out = Codeplug::decode(&image).encode(&image);
    let diff: Vec<usize> = image
        .bytes()
        .iter()
        .zip(out.bytes())
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| i)
        .collect();
    assert!(
        diff.is_empty(),
        "{} bytes differ, first at {:#x}",
        diff.len(),
        diff[0]
    );
    assert_eq!(image.len(), out.len());
}

/// The same edits made with the web editor's encoder and with this one give the same image, byte for byte.
/// `RFCPS_EDITED_JS` is the web editor's result (see `docs/testing.md`).
#[test]
fn edits_encode_like_the_web_editor() {
    use rfcps_core::records::{CallType, Contact};
    let (Ok(img_path), Ok(js_path)) = (
        std::env::var("RFCPS_IMAGE"),
        std::env::var("RFCPS_EDITED_JS"),
    ) else {
        eprintln!("RFCPS_IMAGE / RFCPS_EDITED_JS not set: skipped");
        return;
    };
    let image = Image::from_bytes(&std::fs::read(img_path).unwrap());
    let want = Image::from_bytes(&std::fs::read(js_path).unwrap());
    let mut cp = Codeplug::decode(&image);
    let ch = |cp: &mut Codeplug, n: u16| cp.channels.iter().position(|c| c.number == n).unwrap();
    let i = ch(&mut cp, 7);
    cp.channels[i].rx_tone = "D023I".into();
    let i = ch(&mut cp, 3);
    cp.channels[i].squelch = 3;
    let i = ch(&mut cp, 9);
    cp.channels[i].name = "Test_Chan".into();
    cp.channels[i].power = 3;
    let mut new = cp.channels[0].clone();
    new.number = 40;
    new.name = "NewFM".into();
    new.rx_hz = 146_520_000;
    new.tx_hz = 146_520_000;
    new.rx_tone = String::new();
    new.tx_tone = "88.5".into();
    new.bw = 12.5;
    new.color_code = 1;
    cp.channels.push(new);
    cp.contacts.push(Contact {
        number: 11,
        name: "Test".into(),
        id: 4242,
        call_type: CallType::Group,
        timeslot: 2,
    });
    cp.zones[2].name = "Biz".into();
    cp.zones[2].channels.push(40);
    cp.general.radio_name = "TESTCALL".into();
    cp.general.boot_line1 = "Hello".into();
    let got = cp.encode(&image);
    let diff: Vec<usize> = got
        .bytes()
        .iter()
        .zip(want.bytes())
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| i)
        .collect();
    assert!(
        diff.is_empty(),
        "{} bytes differ from the web editor's, first at {:#x}",
        diff.len(),
        diff[0]
    );
    eprintln!("edits encode identically to the web editor");
}

/// The stock DM-32UV import gives what the web editor's gives.
/// `RFCPS_STOCK_DATA` is a stock radio's data flash, `RFCPS_STOCK_GOLDEN` the web editor's import of it (JSON).
#[test]
fn the_stock_import_matches_the_web_editor() {
    use rfcps_core::stock_dm32;
    let (Ok(data_path), Ok(gold_path)) = (
        std::env::var("RFCPS_STOCK_DATA"),
        std::env::var("RFCPS_STOCK_GOLDEN"),
    ) else {
        eprintln!("RFCPS_STOCK_DATA / RFCPS_STOCK_GOLDEN not set: skipped");
        return;
    };
    let data = std::fs::read(data_path).unwrap();
    let gold: Value = serde_json::from_slice(&std::fs::read(gold_path).unwrap()).unwrap();
    assert!(stock_dm32::detect(&data));
    let mut cp = Codeplug::decode(&Image::blank());
    let report = stock_dm32::import_stock(&mut cp, &data).unwrap();
    assert_eq!(
        report.channels as u64,
        gold["counts"]["channels"].as_u64().unwrap()
    );
    assert_eq!(
        report.contacts as u64,
        gold["counts"]["contacts"].as_u64().unwrap()
    );
    assert_eq!(
        report.rx_lists as u64,
        gold["counts"]["rxLists"].as_u64().unwrap()
    );
    assert_eq!(
        report.zones as u64,
        gold["counts"]["zones"].as_u64().unwrap()
    );
    assert_eq!(
        u64::from(cp.general.dmr_id),
        gold["general"]["dmrId"].as_u64().unwrap()
    );
    assert_eq!(
        cp.general.radio_name,
        gold["general"]["radioName"].as_str().unwrap()
    );
    let mut tones = 0;
    for (c, j) in cp.channels.iter().zip(gold["channels"].as_array().unwrap()) {
        let at = format!("channel {} {}", c.number, c.name);
        assert_eq!(c.name, j["name"].as_str().unwrap(), "{at}");
        assert_eq!(c.rx_hz, j["rxHz"].as_u64().unwrap(), "{at}");
        assert_eq!(c.tx_hz, j["txHz"].as_u64().unwrap(), "{at}");
        assert_eq!(c.mode == Mode::Dmr, j["mode"] == "dmr", "{at}");
        assert_eq!(u64::from(c.power), j["power"].as_u64().unwrap(), "{at}");
        assert_eq!(c.bw, j["bw"].as_f64().unwrap(), "{at}");
        assert_eq!(
            u64::from(c.color_code),
            j["colorCode"].as_u64().unwrap(),
            "{at}"
        );
        assert_eq!(
            u64::from(c.timeslot),
            j["timeslot"].as_u64().unwrap(),
            "{at}"
        );
        assert_eq!(
            u64::from(c.contact),
            j["contact"].as_u64().unwrap_or(0),
            "{at}"
        );
        assert_eq!(
            u64::from(c.rx_list),
            j["rxList"].as_u64().unwrap_or(0),
            "{at}"
        );
        for (mine, theirs) in [(&c.rx_tone, &j["rxTone"]), (&c.tx_tone, &j["txTone"])] {
            assert_eq!(mine, theirs.as_str().unwrap(), "{at}");
            tones += usize::from(!mine.is_empty());
        }
    }
    for (z, j) in cp.zones.iter().zip(gold["zones"].as_array().unwrap()) {
        assert_eq!(z.name, j["name"].as_str().unwrap());
        let want: Vec<u64> = j["channels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        assert_eq!(
            z.channels.iter().map(|&n| u64::from(n)).collect::<Vec<_>>(),
            want
        );
    }
    for (c, j) in cp.contacts.iter().zip(gold["contacts"].as_array().unwrap()) {
        assert_eq!(
            (c.name.as_str(), u64::from(c.id)),
            (j["name"].as_str().unwrap(), j["id"].as_u64().unwrap())
        );
    }
    eprintln!(
        "stock import matches the web editor ({} channels, {} tones)",
        cp.channels.len(),
        tones
    );
}

/// The CSV export of a real image is, byte for byte, the web editor's. `RFCPS_CSV_DIR` holds the web editor's files
/// (`channels.csv`, `contacts.csv`, `rx-group-lists.csv`, `zones.csv`) for `RFCPS_IMAGE`.
#[test]
fn the_csv_export_matches_the_web_editor() {
    use rfcps_core::csv::{export_table, TableKind};
    let (Ok(img_path), Ok(dir)) = (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_CSV_DIR"))
    else {
        eprintln!("RFCPS_IMAGE / RFCPS_CSV_DIR not set: skipped");
        return;
    };
    let cp = Codeplug::decode(&Image::from_bytes(&std::fs::read(img_path).unwrap()));
    for t in rfcps_core::csv::ORDER {
        let want = std::fs::read_to_string(format!("{dir}/{}", t.file())).unwrap();
        assert_eq!(export_table(&cp, t), want, "{}", t.file());
    }
    let _ = TableKind::Zones;
    eprintln!("csv export identical to the web editor's");
}

/// The same for an image that holds DTMF contacts and APRS configurations, with a channel using one
/// (`RFCPS_APRS_DIR`: `aprs1.bin` and the web editor's `csv/` of it).
#[test]
fn the_csv_export_with_aprs_and_dtmf_matches_the_web_editor() {
    use rfcps_core::csv::export_table;
    let Ok(dir) = std::env::var("RFCPS_APRS_DIR") else {
        eprintln!("RFCPS_APRS_DIR not set: skipped");
        return;
    };
    let cp = Codeplug::decode(&Image::from_bytes(&std::fs::read(format!("{dir}/aprs1.bin")).unwrap()));
    assert_eq!((cp.aprs.len(), cp.dtmf_contacts.len()), (2, 2));
    for t in rfcps_core::csv::ORDER {
        let want = std::fs::read_to_string(format!("{dir}/csv/{}", t.file())).unwrap();
        assert_eq!(export_table(&cp, t), want, "{}", t.file());
    }
}

/// Files of every encoding (names in UTF-8, cut UTF-8, GBK, Windows-1252, and random bytes) are read as the same text as
/// in the web editor (`RFCPS_DECODE`, one "hex bytes<tab>hex UTF-8 text" per line).
#[test]
fn text_in_any_encoding_is_read_as_in_the_web_editor() {
    let Ok(path) = std::env::var("RFCPS_DECODE") else {
        eprintln!("RFCPS_DECODE not set: skipped");
        return;
    };
    let mut n = 0;
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let (bytes, text) = line.split_once('\t').unwrap();
        let want = String::from_utf8(unhex(text)).unwrap();
        assert_eq!(rfcps_core::csv::decode_text(&unhex(bytes)), want, "bytes {bytes}");
        n += 1;
    }
    assert!(n > 1000, "only {n} texts");
    eprintln!("{n} texts read as in the web editor");
}

/// A file is taken for what the web editor takes it for, and gives the same image, byte for byte (`RFCPS_DETECT_DIR`,
/// `detect_js.mjs`): name fields one by one, then whole files with random edits and cuts. One difference is meant: a
/// codeplug the web editor refuses only because of names, missing or in letters the radio doesn't know, opens here.
#[test]
fn a_file_is_recognized_as_in_the_web_editor() {
    use rfcps_core::detect::{self, Layout, Name, Opened, Refused};
    use rfcps_core::stock_tyt::Family;
    let Ok(dir) = std::env::var("RFCPS_DETECT_DIR") else {
        eprintln!("RFCPS_DETECT_DIR not set: skipped");
        return;
    };
    let mut names = 0;
    for line in std::fs::read_to_string(format!("{dir}/names.txt")).unwrap().lines() {
        let (field, want) = line.split_once('\t').unwrap();
        let got = match detect::name(&unhex(field)) {
            Name::Good => "good",
            Name::Bad => "bad",
            Name::Empty => "empty",
        };
        assert_eq!(got, want, "the name {field}");
        names += 1;
    }
    let mut files = std::collections::HashMap::new();
    let (mut cases, mut by_names) = (0, 0);
    for line in std::fs::read_to_string(format!("{dir}/cases.jsonl")).unwrap().lines() {
        let c: serde_json::Value = serde_json::from_str(line).unwrap();
        let base = c["base"].as_str().unwrap();
        let file = files.entry(base.to_string()).or_insert_with(|| std::fs::read(format!("{dir}/{base}.bin")).unwrap());
        // cut to a length, or zeros up to it
        let mut b = file.clone();
        b.resize(c["len"].as_u64().unwrap() as usize, 0);
        let b = patched(b, &c["edits"]);
        let found = detect::classify(&b);
        let layout = match found.layout {
            Layout::OpenFw => "openfw",
            Layout::Blank => "blank",
            Layout::Tyt(Family::Uv380) => "tyt-uv380",
            Layout::Tyt(Family::Md380) => "tyt-md380",
            Layout::TytRdt => "tyt-uv380-rdt",
            Layout::Dm32 => "baofeng-dm32",
            Layout::Unknown => "unknown",
        };
        let what = &line[..line.len().min(300)];
        assert_eq!(layout, c["layout"].as_str().unwrap(), "{what}");
        assert_eq!((found.good as u64, found.bad as u64), (c["good"].as_u64().unwrap(), c["bad"].as_u64().unwrap()), "{what}");
        let (kind, at) = (c["kind"].as_str().unwrap(), c["sum"].as_u64().unwrap());
        match detect::open(&b) {
            Ok(Opened::Codeplug { image, .. }) if kind == "foreign" => {
                assert_eq!((layout, c["named"].as_str().unwrap()), ("unknown", "openfw"), "{what}");
                // but for the radio's own settings, which stay behind
                let at = |i: usize| if (0x11000..0x1B000).contains(&i) { 0xFF } else { b[i] };
                assert!((0..b.len().min(image.len())).all(|i| image.bytes()[i] == at(i)), "{what}");
                by_names += 1;
            }
            Ok(Opened::Codeplug { image, .. }) => assert_eq!(("image", u64::from(sum(image.bytes()))), (kind, at), "{what}"),
            Ok(Opened::G77(..)) => panic!("a .g77 file: {what}"),
            Ok(Opened::Converted(image, ..)) => assert_eq!(("converted", u64::from(sum(image.bytes()))), (kind, at), "{what}"),
            Err(Refused::Firmware) => assert_eq!(kind, "firmware_not_codeplug", "{what}"),
            Err(Refused::TytRdt) => assert_eq!((kind, layout), ("foreign", "tyt-uv380-rdt"), "{what}"),
            Err(Refused::Blank) => assert_eq!(kind, "unknown_file", "{what}"),
            Err(Refused::NoCodeplug) => assert_eq!(kind, "backup_no_codeplug", "{what}"),
            Err(Refused::Unknown) => assert!(kind == "unknown_file" || (kind == "foreign" && layout == "unknown"), "{what}"),
        }
        cases += 1;
    }
    assert!(names > 10_000 && cases > 500, "{names} names, {cases} files");
    eprintln!("{names} names and {cases} files recognized as in the web editor ({by_names} opened here in spite of their names)");
}

fn unhex(h: &str) -> Vec<u8> {
    (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()
}

/// Made-up codeplug files of the OpenGD77 CPS, some with wrong values: each opens or is refused, for the same reason and with
/// the same notes, as in the web editor, and becomes the same image (`g77_js.mjs`; `RFCPS_G77_DIR`).
#[test]
fn g77_files_convert_as_in_the_web_editor() {
    use rfcps_core::detect::{self, Opened, Refused};
    use rfcps_core::g77::{self, Note};
    let Ok(dir) = std::env::var("RFCPS_G77_DIR") else {
        eprintln!("RFCPS_G77_DIR not set: skipped");
        return;
    };
    let code = |n: Note| match n {
        Note::NameChars => "name_chars",
        Note::ContactId => "contact_id",
        Note::PathChars => "path_chars",
        Note::AprsComment => "aprs_comment",
        Note::AprsMasking => "aprs_masking",
        Note::ChannelType => "channel_type",
        Note::BadFrequency => "bad_frequency",
        Note::BadTone => "bad_tone",
        Note::ChannelContact => "channel_contact",
        Note::RadioId => "radio_id_type",
        Note::TotOff => "tot_off",
    };
    let (mut open, mut refused, mut seen) = (0, 0, std::collections::HashSet::new());
    for (i, line) in std::fs::read_to_string(format!("{dir}/cases.jsonl")).unwrap().lines().enumerate() {
        let c: serde_json::Value = serde_json::from_str(line).unwrap();
        let b = patched(vec![0xFF; g77::SIZE], &c["writes"]);
        let mut cp = Codeplug::decode(&Image::blank());
        match g77::import(&mut cp, &b) {
            Err(e) => {
                assert_eq!(e.0, c["error"].as_str().unwrap(), "file {i}");
                assert!(cp.channels.is_empty() && cp.contacts.is_empty(), "file {i}: nothing changes");
                assert!(matches!(detect::open(&b), Err(Refused::Unknown)), "file {i}");
                refused += 1;
            }
            Ok(r) => {
                assert_eq!(c["error"], "", "file {i}");
                let n = |k: &str| c["counts"][k].as_u64().unwrap() as usize;
                assert_eq!((r.channels, r.contacts, r.rx_lists, r.zones), (n("channels"), n("contacts"), n("rxLists"), n("zones")), "file {i}");
                let web: Vec<(&str, usize)> =
                    c["notes"].as_array().unwrap().iter().map(|x| (x["code"].as_str().unwrap(), x["n"].as_u64().unwrap() as usize)).collect();
                let ours: Vec<(&str, usize)> = r.notes.iter().map(|(x, k)| (code(*x), *k)).collect();
                assert_eq!(ours, web, "file {i}");
                seen.extend(web.iter().map(|x| x.0.to_string()));
                let image = cp.encode(&Image::blank());
                let h = image.bytes().iter().fold(0x811C_9DC5u32, |h, x| (h ^ u32::from(*x)).wrapping_mul(0x0100_0193));
                assert_eq!(u64::from(h), c["sum"].as_u64().unwrap(), "file {i}: the image");
                let Ok(Opened::G77(by_size, _)) = detect::open(&b) else { panic!("file {i}: not recognized") };
                assert!(by_size.bytes() == image.bytes(), "file {i}");
                open += 1;
            }
        }
    }
    assert!(open > 2000 && refused > 500 && seen.len() == Note::ALL.len(), "{open} open, {refused} refused, {seen:?}");
    eprintln!("{open} .g77 files converted and {refused} refused as in the web editor");
}

/// Pairs of codeplugs merged: the same image, names, duplicates and notes as in the web editor (`merge_js.mjs`; `RFCPS_MERGE_DIR`).
#[test]
fn a_merge_gives_what_the_web_editor_makes() {
    use rfcps_core::merge::{merge, Note, Options};
    let cases = std::env::var("RFCPS_MERGE_DIR").ok().and_then(|d| Some((std::fs::read_to_string(format!("{d}/cases.jsonl")).ok()?, d)));
    let Some((cases, dir)) = cases else {
        eprintln!("RFCPS_MERGE_DIR not set, or a RadioFoundry without a merge: skipped");
        return;
    };
    let code = |n: Note| match n {
        Note::EntriesFull => "entries_full",
        Note::SystemUnknown => "system_unknown",
        Note::SystemsFull => "systems_full",
        Note::AuthKeys => "auth_keys",
        Note::ContactsFull => "contacts_full",
        Note::ListsFull => "lists_full",
        Note::NoSystem => "no_system",
        Note::ChannelsFull => "channels_full",
        Note::OwnIds => "own_ids",
        Note::Aprs => "aprs",
        Note::NoContact => "no_contact",
        Note::SystemMissing => "system_missing",
        Note::NoTalkgroup => "no_talkgroup",
        Note::Fallback => "fallback",
        Note::DtmfFull => "dtmf_full",
        Note::ZonesFull => "zones_full",
        Note::ZoneEmpty => "zone_empty",
        Note::ZoneSame => "zone_same",
    };
    let image = |name: String| {
        let mut img = Image::blank();
        for block in std::fs::read(format!("{dir}/{name}")).unwrap().chunks(4098) {
            let at = (usize::from(block[0]) | usize::from(block[1]) << 8) * 4096;
            img.bytes_mut()[at..at + 4096].copy_from_slice(&block[2..]);
        }
        img
    };
    let mut n = 0;
    for line in cases.lines() {
        let c: serde_json::Value = serde_json::from_str(line).unwrap();
        let what = format!("pair {} {}", c["pair"], c["unused"]);
        let base = image(format!("{}-mine.bin", c["pair"]));
        let mine = Codeplug::decode(&base);
        let theirs = Codeplug::decode(&image(format!("{}-theirs.bin", c["pair"])));
        let include = c["include"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u16).collect();
        let (cp, m) = merge(&mine, &theirs, &Options { zone_name: c["zoneName"].as_str().unwrap(), include: &include, unused: c["unused"] == true });
        let web: Vec<(&str, usize)> = c["notes"].as_array().unwrap().iter().map(|x| (x["code"].as_str().unwrap(), x["n"].as_u64().unwrap() as usize)).filter(|x| x.0 != "area_full").collect();
        let ours: Vec<(&str, usize)> = m.notes.iter().map(|(x, k)| (code(*x), *k)).collect();
        let dups = |v: &serde_json::Value| -> Vec<(u16, String)> { v.as_array().unwrap().iter().map(|x| (x[0].as_u64().unwrap() as u16, x[1].as_str().unwrap().into())).collect() };
        assert_eq!(m.duplicates.iter().map(|d| (d.number, d.here.clone())).collect::<Vec<_>>(), dups(&c["duplicates"]), "{what}");
        let renamed: Vec<(String, String)> = c["renamed"].as_array().unwrap().iter().map(|r| (r["from"].as_str().unwrap().into(), r["to"].as_str().unwrap().into())).collect();
        assert_eq!(m.renamed.iter().map(|r| (r.1.clone(), r.2.clone())).collect::<Vec<_>>(), renamed, "{what}");
        let added = ["channels", "zones", "contacts", "rxLists", "dtmfContacts", "systems"].map(|k| c["added"][k].as_u64().unwrap() as usize);
        assert_eq!((m.added, m.grown.iter().map(|g| g.1).sum::<usize>()), (added, c["grown"].as_u64().unwrap() as usize), "{what}");
        assert_eq!(m.mapped, ["contacts", "rxLists", "dtmfContacts", "systems"].map(|k| c["mapped"][k].as_u64().unwrap() as usize), "{what}");
        assert_eq!(ours, web, "{what}");
        if c["full"] == false {
            let img = cp.encode(&base);
            let h = img.bytes().iter().fold(0x811C_9DC5u32, |h, x| (h ^ u32::from(*x)).wrapping_mul(0x0100_0193));
            assert_eq!(u64::from(h), c["sum"].as_u64().unwrap(), "{what}: the image");
        }
        n += 1;
    }
    assert!(n > 100);
    eprintln!("{n} merges as in the web editor");
}

/// The checksum the scripts make of an image or a file.
fn sum(b: &[u8]) -> u32 {
    b.as_chunks().0.iter().fold(0u32, |h, w| h.wrapping_mul(31).wrapping_add(u32::from_le_bytes(*w)))
}

fn patched(mut b: Vec<u8>, edits: &serde_json::Value) -> Vec<u8> {
    for e in edits.as_array().unwrap() {
        let (at, bytes) = (e[0].as_u64().unwrap() as usize, unhex(e[1].as_str().unwrap()));
        b[at..at + bytes.len()].copy_from_slice(&bytes);
    }
    b
}

/// Copies of a radio's memory and radio backups, with one or two codeplugs at the places where the radios keep theirs, are opened
/// as the web editor opens them; the radios and the places are RadioFoundry's (`detect_js.mjs`, `radios.py`; `RFCPS_DETECT_DIR`,
/// `RFCPS_RADIOS`).
#[test]
fn a_memory_or_a_backup_opens_as_in_the_web_editor() {
    use rfcps_core::detect::{self, Layout, Opened, Refused, RADIOS};
    use rfcps_core::stock_tyt::Family;
    let (Ok(dir), Ok(radios)) = (std::env::var("RFCPS_DETECT_DIR"), std::env::var("RFCPS_RADIOS")) else {
        eprintln!("RFCPS_DETECT_DIR / RFCPS_RADIOS not set: skipped");
        return;
    };
    let radios: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(radios).unwrap()).unwrap();
    let mut theirs: Vec<(String, usize, usize)> = radios["radios"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| !r["codeplug"].is_null())
        .map(|r| (r["id"].as_str().unwrap().into(), r["codeplug"]["base"].as_u64().unwrap() as usize, r["codeplug"]["end"].as_u64().unwrap() as usize))
        .collect();
    theirs.sort();
    let mine: Vec<(String, usize, usize)> = RADIOS.iter().map(|&(id, base, end)| (id.to_string(), base, end)).collect();
    assert_eq!(mine, theirs, "RadioFoundry's radios: detect::RADIOS needs the new ones");

    let mut files = std::collections::HashMap::new();
    let mut seen = std::collections::BTreeMap::new();
    for line in std::fs::read_to_string(format!("{dir}/chips.jsonl")).unwrap().lines() {
        let c: serde_json::Value = serde_json::from_str(line).unwrap();
        let mut b = vec![c["fill"].as_u64().unwrap() as u8; c["size"].as_u64().unwrap() as usize];
        for p in c["parts"].as_array().unwrap() {
            let (at, name) = (p[0].as_u64().unwrap() as usize, p[1].as_str().unwrap());
            let file = files.entry(name.to_string()).or_insert_with(|| std::fs::read(format!("{dir}/{name}.bin")).unwrap());
            let n = file.len().min(b.len().saturating_sub(at));
            b[at..at + n].copy_from_slice(&file[..n]);
        }
        let b = patched(b, &c["edits"]);
        let backup = c["board"].as_str();
        let got = match backup {
            Some(board) => detect::open_backup(&b, board, c["spi"].as_bool().unwrap(), c["rfoundry"].as_bool().unwrap()),
            None => detect::open(&b),
        };
        let what = &line[..line.len().min(400)];
        // not refused here for its names: this editor saves records without one, and backs up a radio whatever they are
        let w = if matches!(got, Ok(Opened::Codeplug { .. })) && !c["named"].is_null() { &c["named"] } else { &c };
        let (kind, want) = (w["kind"].as_str().unwrap(), w["sum"].as_u64().unwrap() as u32);
        match got {
            Ok(Opened::G77(..)) => panic!("a .g77 file"),
            Ok(Opened::Codeplug { image, ids_left_out }) => {
                assert_eq!(("image", sum(image.bytes()), ids_left_out), (kind, want, c["cut"].as_bool().unwrap()), "{what}");
            }
            Ok(Opened::Converted(image, layout, _)) => {
                let from = match layout {
                    Layout::Tyt(Family::Uv380) => "tyt-uv380",
                    Layout::Tyt(Family::Md380) => "tyt-md380",
                    _ => "baofeng-dm32",
                };
                assert_eq!(("converted", from, sum(image.bytes())), (kind, c["from"].as_str().unwrap(), want), "{what}");
            }
            Err(Refused::Blank) => assert_eq!(kind, "unknown_file", "{what}"),
            Err(Refused::NoCodeplug) => assert_eq!(kind, "backup_no_codeplug", "{what}"),
            // one with records that make no sense, or a file too short to be a codeplug
            Err(e) => assert!(e == Refused::Unknown && kind == if b.len() < 0xAEE60 && backup.is_none() { "unknown_file" } else { "foreign" }, "{e:?} {what}"),
        }
        *seen.entry((backup.is_some(), if w == &c { kind.to_string() } else { "image, in spite of its names".into() })).or_insert(0) += 1;
    }
    assert!(seen.len() >= 8, "{seen:?}");
    eprintln!("{} radios, and memories and backups opened as in the web editor: {seen:?}", RADIOS.len());
}

/// A saved file, and `codeplug.bin`, of a codeplug with leftovers of every kind is the web editor's byte for byte, with the
/// secret keys and without (`saved_js.mjs`; `RFCPS_SAVED_DIR`).
#[test]
fn a_saved_file_leaves_out_what_the_web_editors_does() {
    use rfcps_core::{detect, iddb, kv};
    let Ok(dir) = std::env::var("RFCPS_SAVED_DIR") else {
        eprintln!("RFCPS_SAVED_DIR not set: skipped");
        return;
    };
    let mut bases = std::collections::HashMap::new();
    let mut n = 0;
    for line in std::fs::read_to_string(format!("{dir}/cases.jsonl")).unwrap().lines() {
        let c: serde_json::Value = serde_json::from_str(line).unwrap();
        let name = c["base"].as_str().unwrap();
        let base = bases.entry(name.to_string()).or_insert_with(|| std::fs::read(format!("{dir}/{name}.bin")).unwrap());
        let b = patched(base.clone(), &c["edits"]);
        for f in c["files"].as_array().unwrap() {
            let mut img = Image::from_bytes(&b);
            kv::for_file(img.bytes_mut(), f[0].as_bool().unwrap());
            let file = if f[1].as_bool().unwrap() { iddb::tftp_file(&img, usize::MAX).0 } else { detect::saved(img.bytes()).to_vec() };
            assert_eq!((file.len() as u64, u64::from(sum(&file))), (f[2].as_u64().unwrap(), f[3].as_u64().unwrap()), "{f} {}", &line[..line.len().min(300)]);
            n += 1;
        }
    }
    assert!(n > 1000, "{n}");
    eprintln!("{n} files with what the web editor's have in them");
}

/// The CHIRP export of a real image is, byte for byte, the web editor's (`RFCPS_CHIRP_CSV`).
#[test]
fn the_chirp_export_matches_the_web_editor() {
    let (Ok(img_path), Ok(csv)) = (
        std::env::var("RFCPS_IMAGE"),
        std::env::var("RFCPS_CHIRP_CSV"),
    ) else {
        eprintln!("RFCPS_IMAGE / RFCPS_CHIRP_CSV not set: skipped");
        return;
    };
    let cp = Codeplug::decode(&Image::from_bytes(&std::fs::read(img_path).unwrap()));
    let (text, dmr) = rfcps_core::chirp::export_chirp(&cp);
    assert_eq!(text, std::fs::read_to_string(csv).unwrap());
    eprintln!("chirp export identical to the web editor's ({dmr} DMR channel(s) left out)");
}

#[test]
fn the_qdmr_yaml_matches_the_web_editor() {
    let (Ok(img_path), Ok(dir)) = (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_QDMR_DIR"))
    else {
        eprintln!("RFCPS_IMAGE / RFCPS_QDMR_DIR not set: skipped");
        return;
    };
    let image = Image::from_bytes(&std::fs::read(img_path).unwrap());
    let read = |n: &str| std::fs::read_to_string(format!("{dir}/{n}")).unwrap();
    let cp = Codeplug::decode(&image);

    // The export is the web editor's, character for character
    let (text, _) = rfcps_core::qdmr::export_qdmr(&cp);
    let gold = read("qdmr_js.yaml");
    if text != gold {
        let (a, b): (Vec<&str>, Vec<&str>) = (text.lines().collect(), gold.lines().collect());
        let at = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
        panic!("export differs at line {}:\nrust: {:?}\nweb:  {:?}", at + 1, a.get(at), b.get(at));
    }

    // Importing the web editor's file and exporting again gives the web editor's result
    let mut again = Codeplug::decode(&image);
    let report = rfcps_core::qdmr::import_qdmr(&mut again, &gold).unwrap();
    assert_eq!(report.channels, cp.channels.len());
    let (round, _) = rfcps_core::qdmr::export_qdmr(&again);
    assert!(round == read("qdmr_js_roundtrip.yaml"), "the round trip differs from the web editor's");
    assert_eq!(again.channels.len(), cp.channels.len());
    assert_eq!(again.zones, cp.zones);
}

/// The settings area (codeplug-settings.md): the same edits with the web editor's `kv.js` and with this port give the
/// same sector, byte for byte. `RFCPS_KV_DIR` holds the web editor's sectors (see `docs/testing.md`).
#[test]
fn the_settings_area_matches_the_web_editor() {
    use rfcps_core::kv::{self, Keys, SigRecord, KV_ADDR, KV_SIZE};
    let (Ok(img_path), Ok(dir)) = (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_KV_DIR")) else {
        eprintln!("RFCPS_IMAGE / RFCPS_KV_DIR not set: skipped");
        return;
    };
    let read = |n: &str| std::fs::read(format!("{dir}/{n}")).unwrap();
    let sector = |b: &[u8]| b[KV_ADDR..KV_ADDR + KV_SIZE].to_vec();
    let raw = Image::from_bytes(&std::fs::read(img_path).unwrap()).bytes().to_vec();

    let mut sig = SigRecord { dmr: 2, fm: 1, ..SigRecord::default() };
    sig.hz[0] = 1000;
    sig.ms[0] = 200;
    sig.hz[6] = 3400;
    sig.ms[6] = 900;

    // 1: a set of edits on the image as read
    let mut a = raw.clone();
    let keys = Keys {
        ars_server: Some(3_100_001),
        ip_gateway: Some(4242),
        call_end_tone: Some(false),
        battery_tone: Some(true),
        sig: [Some(sig), None, None],
        ..Keys::default()
    };
    assert!(kv::put_keys(&mut a, &keys));
    assert_eq!(sector(&a), read("kv1.bin"), "first edit");

    // 2: a second edit on that: remove the gateway, set another tone
    let mut b = a.clone();
    let mut keys2 = kv::decode_keys(&b);
    keys2.ip_gateway = None;
    keys2.tot_warn_tone = Some(true);
    assert!(kv::put_keys(&mut b, &keys2));
    assert_eq!(sector(&b), read("kv2.bin"), "second edit");

    // 3: the radio's menu changed key 2 and a tone since the file was read; the edit set the ARS server
    let mut file = a.clone();
    let mut k3 = kv::decode_keys(&file);
    k3.ars_server = Some(77);
    assert!(kv::put_keys(&mut file, &k3));
    assert_eq!(sector(&file), read("file3_before.bin"));
    let radio = read("radio3.bin");
    kv::area_for_write(&mut file, &radio, &sector(&a)).unwrap();
    assert_eq!(sector(&file), read("kv3.bin"), "area for a write");
}

/// One codeplug into another radio that keeps its name, IDs and boot text: the image equals the web editor's
/// `keepIdentity` (`edit_modes.mjs`, `keepAB.bin`: image A to a radio that holds image B).
#[test]
fn a_kept_identity_gives_the_web_editors_image() {
    let (Ok(img_path), Ok(dir)) = (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_MODES_DIR")) else {
        eprintln!("RFCPS_IMAGE / RFCPS_MODES_DIR not set: skipped");
        return;
    };
    let read = |p: &str| Image::from_bytes(&std::fs::read(p).unwrap());
    let image = |n: u8| read(&if n == 0 { img_path.clone() } else { format!("{dir}/modes{n}.bin") });
    for (a, b) in [(1, 4), (4, 1), (2, 1), (1, 2), (1, 0), (0, 1)] {
        let got = rfcps_core::records::keep_identity(&image(a), &image(b), None).image;
        let want = read(&format!("{dir}/keep{a}{b}.bin"));
        let first = (0..got.bytes().len()).find(|&i| got.bytes()[i] != want.bytes()[i]);
        assert_eq!(first, None, "image {a} to a radio with image {b}: first difference at {first:#x?}");
    }
    // edited since it was opened (a name and unit IDs; the DMR ID and a line of boot text), and one with no room for the
    // radio's unit IDs, each to the radio that holds image 4 (`keepFor`)
    for (n, opened, full) in [(1, 1, false), (2, 1, false), (3, 0, true)] {
        let opened = rfcps_core::records::Identity::of(&image(opened));
        let kept = rfcps_core::records::keep_identity(&read(&format!("{dir}/edited{n}.bin")), &image(4), Some(&opened));
        let want = read(&format!("{dir}/keepedited{n}.bin"));
        let first = (0..want.bytes().len()).find(|&i| kept.image.bytes()[i] != want.bytes()[i]);
        assert_eq!((first, kept.units_full), (None, full), "edited image {n}: first difference at {first:#x?}");
    }
}

/// `codeplug.bin` for USB network mode equals the web editor's `tftpBytes` (`tftp_js.mjs`), without an ID database, with one
/// in either format, and with one cut to the radio's room.
#[test]
fn codeplug_bin_equals_the_web_editors() {
    let Ok(dir) = std::env::var("RFCPS_TFTP_DIR") else {
        eprintln!("RFCPS_TFTP_DIR not set: skipped");
        return;
    };
    for (n, end) in [(0, usize::MAX), (1, usize::MAX), (2, usize::MAX), (3, 0x100000)] {
        let img = Image::from_bytes(&std::fs::read(format!("{dir}/{n}.img")).unwrap());
        let want = std::fs::read(format!("{dir}/{n}.bin")).unwrap();
        let (got, dropped) = rfcps_core::iddb::tftp_file(&img, end);
        assert_eq!((got.len(), dropped > 0), (want.len(), n == 3), "file {n}");
        assert!(got == want, "file {n} differs at {:#x?}", (0..got.len()).find(|&i| got[i] != want[i]));
    }
}

/// Delete, Move up and down, Move to and Renumber on every table give the web editor's images (`order_js.mjs`).
#[test]
fn delete_move_and_renumber_like_the_web_editor() {
    use rfcps_core::{bulk::Table, order};
    let Ok(dir) = std::env::var("RFCPS_ORDER_DIR") else {
        eprintln!("RFCPS_ORDER_DIR not set: skipped");
        return;
    };
    let read = |n: &str| Image::from_bytes(&std::fs::read(format!("{dir}/{n}.bin")).unwrap());
    type Edit = fn(&mut Codeplug);
    let steps: [(&str, &str, Edit); 6] = [
        ("start", "removed", |cp| {
            order::remove(cp, Table::Channels, &[2, 7, 8, 20]);
            order::remove(cp, Table::Contacts, &[1, 5]);
            order::remove(cp, Table::RxLists, &[1]);
            order::remove(cp, Table::Aprs, &[1]);
            order::remove(cp, Table::Zones, &[1]);
        }),
        ("removed", "renumbered", |cp| {
            for t in [Table::Channels, Table::Contacts, Table::RxLists, Table::Dtmf, Table::Aprs] {
                order::renumber(cp, t);
            }
        }),
        ("removed", "movedto", |cp| {
            order::move_to(cp, Table::Channels, &[30, 12, 13], 4);
            order::move_to(cp, Table::Contacts, &[2], 9);
            order::move_to(cp, Table::Zones, &[0, 2], 4);
        }),
        ("removed", "movedfree", |cp| {
            order::move_to(cp, Table::Channels, &[30, 12, 13], 7);
            order::move_to(cp, Table::Contacts, &[4, 2], 5);
            let turned: Vec<u16> = order::ids(cp, Table::Dtmf).into_iter().rev().collect();
            order::move_to(cp, Table::Dtmf, &turned, 1);
            order::move_to(cp, Table::Zones, &[2, 0], 2);
        }),
        ("movedfree", "movedagain", |cp| {
            order::move_to(cp, Table::Channels, &[12, 7], 30);
            order::move_to(cp, Table::Channels, &[1], 12);
            order::move_to(cp, Table::Zones, &[1], 1);
        }),
        ("removed", "moved", |cp| {
            order::move_by_one(cp, Table::Channels, &[9, 10, 39], true);
            order::move_by_one(cp, Table::Channels, &[1, 3], false);
            order::move_by_one(cp, Table::Contacts, &[4, 6], false);
            order::move_by_one(cp, Table::Zones, &[0, 1], true);
            order::move_by_one(cp, Table::Zones, &[1], false);
        }),
    ];
    for (from, to, edit) in steps {
        let base = read(from);
        let mut cp = Codeplug::decode(&base);
        edit(&mut cp);
        let (got, want) = (cp.encode(&base), read(to));
        assert_ne!(want.bytes(), base.bytes());
        let first = (0..got.bytes().len()).find(|&i| got.bytes()[i] != want.bytes()[i]);
        assert_eq!(first, None, "{to}: first difference at {first:#x?}");
    }
}

/// Channel modes (channel-modes.md, p25-codeplug.md, nxdn-codeplug.md): the same edits made with the web editor's
/// `channelmodes.js` and with this port give the same image, byte for byte. `RFCPS_MODES_DIR` holds the web editor's
/// images (`edit_modes.mjs`, see `docs/testing.md`).
#[test]
fn channel_modes_encode_like_the_web_editor() {
    use rfcps_core::modes::{self, NxdnConv, P25Conv, Params, YsfChan};
    use rfcps_core::records::Mode;
    let (Ok(img_path), Ok(dir)) = (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_MODES_DIR")) else {
        eprintln!("RFCPS_IMAGE / RFCPS_MODES_DIR not set: skipped");
        return;
    };
    let want = |n: &str| Image::from_bytes(&std::fs::read(format!("{dir}/{n}")).unwrap());
    let base = Image::from_bytes(&std::fs::read(img_path).unwrap());
    let pos = |cp: &Codeplug, n: u16| cp.channels.iter().position(|c| c.number == n).unwrap();
    let same = |got: &Image, w: &Image, what: &str| {
        let diff: Vec<usize> = (0..got.bytes().len()).filter(|&i| got.bytes()[i] != w.bytes()[i]).collect();
        assert!(diff.is_empty(), "{what}: {} bytes differ, first at {:#x}", diff.len(), diff[0]);
    };

    // 1: two channels made P25 and NXDN, and both unit IDs set
    let mut cp = Codeplug::decode(&base);
    let (i3, i5) = (pos(&cp, 3), pos(&cp, 5));
    modes::set_kind(&mut cp.channels[i3], modes::KIND_P25, Mode::Dmr, &[]);
    cp.channels[i3].tagged.as_mut().unwrap().params = Params::P25(P25Conv { squelch: 1, rx_nac: 0x123, tx_nac: 0x456 });
    modes::set_kind(&mut cp.channels[i5], modes::KIND_NXDN, Mode::Dmr, &[]);
    cp.channels[i5].tagged.as_mut().unwrap().params =
        Params::Nxdn(NxdnConv { rate9600: false, squelch: 1, rx_ran: 5, tx_ran: 9, tx_key_id: None });
    cp.mode_settings.p25_unit_id = 3_100_001;
    cp.mode_settings.nxdn_unit_id = 4242;
    let i7 = pos(&cp, 7);
    modes::set_kind(&mut cp.channels[i7], modes::KIND_YSF, Mode::Dmr, &[]);
    cp.channels[i7].tagged.as_mut().unwrap().params = Params::Ysf(YsfChan { tx_dgid: 12, rx_dgid: 0, tx_vw: true });
    cp.mode_settings.ysf_callsign = "N0CALL".into();
    let one = cp.encode(&base);
    same(&one, &want("modes1.bin"), "first edit");

    // The decoded image reads back as the same modes.
    let back = Codeplug::decode(&one);
    assert_eq!(back.channel(3).unwrap().kind(), modes::KIND_P25);
    assert_eq!(back.channel(5).unwrap().kind(), modes::KIND_NXDN);
    assert_eq!(back.channel(7).unwrap().kind(), modes::KIND_YSF);
    assert_eq!(back.mode_settings, cp.mode_settings);
    assert_eq!(back.encode(&one).bytes(), one.bytes(), "re-encoding the decoded image changes nothing");

    // 2: the tagged channel 3 renamed, tagged channel 5 deleted, the P25 unit ID removed
    let mut cp = Codeplug::decode(&one);
    let i3 = pos(&cp, 3);
    cp.channels[i3].name = "Renamed_P25".into();
    cp.channels.retain(|c| c.number != 5);
    cp.mode_settings.p25_unit_id = 0;
    cp.mode_settings.ysf_callsign.clear();
    same(&cp.encode(&one), &want("modes2.bin"), "rename and delete");

    // 3: channel 3 made a plain FM channel again, channel 5's TX RAN edited
    let mut cp = Codeplug::decode(&one);
    let (i3, i5) = (pos(&cp, 3), pos(&cp, 5));
    modes::set_kind(&mut cp.channels[i3], 0, Mode::Fm, &[]);
    if let Some(Params::Nxdn(p)) = cp.channels[i5].tagged.as_mut().map(|t| &mut t.params) {
        p.tx_ran = 12;
    }
    let i7 = pos(&cp, 7);
    cp.channels[i7].tagged.as_mut().unwrap().params = Params::Ysf(YsfChan { tx_dgid: 12, rx_dgid: 5, tx_vw: false });
    cp.mode_settings.ysf_callsign = "W1AW-7".into();
    same(&cp.encode(&one), &want("modes3.bin"), "plain again, TX RAN and the YSF channel edited");
}

/// Systems (channel-modes.md 7, p25-codeplug.md 3): a P25 trunked system with a site, a control channel and a plan row,
/// a channel on it, edits, and the system deleted, as whole images against the web editor's. `RFCPS_SYS_DIR` holds
/// the web editor's images (`edit_systems.mjs`, see `docs/testing.md`).
#[test]
fn systems_encode_like_the_web_editor() {
    use rfcps_core::modes::{self, P25TrunkChan, Params};
    use rfcps_core::records::Mode;
    use rfcps_core::systems::{self, EntryBody, P25Trunk, SysEntry, System, SystemFields};
    let (Ok(img_path), Ok(dir)) = (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_SYS_DIR")) else {
        eprintln!("RFCPS_IMAGE / RFCPS_SYS_DIR not set: skipped");
        return;
    };
    let want = |n: &str| Image::from_bytes(&std::fs::read(format!("{dir}/{n}")).unwrap());
    let base = Image::from_bytes(&std::fs::read(img_path).unwrap());
    let same = |got: &Image, w: &Image, what: &str| {
        let diff: Vec<usize> = (0..got.bytes().len()).filter(|&i| got.bytes()[i] != w.bytes()[i]).collect();
        assert!(diff.is_empty(), "{what}: {} bytes differ, first at {:#x}", diff.len(), diff[0]);
    };
    let entry = |cls, group, control, body| SysEntry { cls, group, control, flags: 0, body, raw: Vec::new() };
    let pos = |cp: &Codeplug, n: u16| cp.channels.iter().position(|c| c.number == n).unwrap();

    // 1: a system and channel 6 on it
    let mut cp = Codeplug::decode(&base);
    let mut s = System::new(systems::SYSTEM_P25_TRUNK, "TestSys P25T");
    s.number = 1;
    s.fields = SystemFields::P25Trunk(P25Trunk {
        wacn: Some(0xBEE00),
        sysid: Some(0x3AB),
        cc_nac: Some(0x293),
        skip_enc: true,
        plan_only: false,
        no_reg: false,
        hold_s: 5,
        roam_dbm: -90,
    });
    s.entries.push(entry(1, 0, false, EntryBody::P25Site { rfss: Some(1), site: Some(1) }));
    s.entries.push(entry(0, 0, true, EntryBody::P25Control { iden: 1, chan_no: 5, rx_hz: 851_012_500, tx_hz: 806_012_500 }));
    s.entries.push(entry(
        2,
        1,
        false,
        EntryBody::P25Plan { base_hz: 851_006_250, spacing_hz: 12_500, tx_offset_hz: -45_000_000, bw_hz: 12_500, tdma: false, slots: 2 },
    ));
    cp.systems.push(s);
    let i6 = pos(&cp, 6);
    let systems = cp.systems.clone();
    modes::set_kind(&mut cp.channels[i6], modes::KIND_P25_TRUNK, Mode::Dmr, &systems);
    cp.channels[i6].tagged.as_mut().unwrap().params = Params::P25Trunk(P25TrunkChan { follow_all: true });
    let one = cp.encode(&base);
    same(&one, &want("sys1.bin"), "a system and a channel on it");

    // It reads back as it was written, and writing the decoded codeplug again changes nothing.
    let back = Codeplug::decode(&one);
    assert_eq!(back.systems.len(), 1);
    assert_eq!(back.systems[0].name, "TestSys P25T");
    assert_eq!(back.systems[0].entries.len(), 3);
    assert_eq!(back.channel(6).unwrap().kind(), modes::KIND_P25_TRUNK);
    assert_eq!(back.encode(&one).bytes(), one.bytes(), "re-encoding the decoded image changes nothing");

    // 2: renamed, transmit side on, a second control channel, follow-all off
    let mut cp = Codeplug::decode(&one);
    cp.systems[0].name = "Renamed Sys".into();
    cp.systems[0].tx = true;
    if let SystemFields::P25Trunk(f) = &mut cp.systems[0].fields {
        f.hold_s = 9;
    }
    cp.systems[0].entries.push(entry(0, 0, true, EntryBody::P25Control { iden: 1, chan_no: 9, rx_hz: 851_312_500, tx_hz: 0 }));
    let i6 = pos(&cp, 6);
    cp.channels[i6].tagged.as_mut().unwrap().params = Params::P25Trunk(P25TrunkChan { follow_all: false });
    same(&cp.encode(&one), &want("sys2.bin"), "edits");

    // 3: the system deleted: its channel is a plain receive-only DMR channel
    let mut cp = Codeplug::decode(&one);
    cp.remove_system(1);
    assert_eq!(cp.channel(6).unwrap().kind(), 0);
    same(&cp.encode(&one), &want("sys3.bin"), "the system deleted");
}

/// Tier III (dmr-trunking-codeplug.md): a system with every field set, two channels and a key (with a PSN), a channel on
/// it, edits and a delete that also takes the system's own records, as whole images against the web editor's.
/// `RFCPS_T3_DIR` holds the web editor's images (`edit_t3.mjs`, see `docs/testing.md`).
#[test]
fn tier_iii_systems_encode_like_the_web_editor() {
    use rfcps_core::kv;
    use rfcps_core::modes;
    use rfcps_core::records::Mode;
    use rfcps_core::systems::{self, EntryBody, SysEntry, System, SystemFields, T3Key, T3System};
    let (Ok(img_path), Ok(dir)) = (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_T3_DIR")) else {
        eprintln!("RFCPS_IMAGE / RFCPS_T3_DIR not set: skipped");
        return;
    };
    let want = |n: &str| Image::from_bytes(&std::fs::read(format!("{dir}/{n}")).unwrap());
    let base = Image::from_bytes(&std::fs::read(img_path).unwrap());
    let same = |got: &Image, w: &Image, what: &str| {
        let diff: Vec<usize> = (0..got.bytes().len()).filter(|&i| got.bytes()[i] != w.bytes()[i]).collect();
        assert!(diff.is_empty(), "{what}: {} bytes differ, first at {:#x}", diff.len(), diff[0]);
    };
    let pos = |cp: &Codeplug, n: u16| cp.channels.iter().position(|c| c.number == n).unwrap();
    let chan = |control, lcn, rx_hz, tx_hz, cc| SysEntry {
        cls: 0,
        group: 0xFF,
        control,
        flags: 0,
        body: EntryBody::T3Channel { lcn, rx_hz, tx_hz, cc },
        raw: Vec::new(),
    };
    let key = |psn| T3Key { key: systems::parse_key_hex("00112233445566778899AABBCCDDEEFF").unwrap(), psn };

    // 1: a system with every field set, two channels and a key; channel 6 on it
    let mut cp = Codeplug::decode(&base);
    let mut s = System::new(systems::SYSTEM_T3, "TestT3");
    s.number = 1;
    assert!(s.tx, "a new Tier III system is transmit-capable, as in the web editor");
    s.fields = SystemFields::T3(T3System {
        model: 1,
        net: 5,
        category_b: true,
        color_code: 3,
        all_calls: true,
        private_calls: true,
        register_talkgroups: true,
        no_roaming: true,
        fallback_hold: 7,
        plan_base_hz: 440_000_000,
        plan_first_lcn: 2,
        plan_sep: 3,
        plan_tx_low: true,
        plan_split_hz: 5_000_000,
        leave_dbm: -85,
        power_save: 2,
        sites: vec![3, 7],
        ..T3System::default()
    });
    s.needs_key = true;
    s.entries.push(chan(true, 1, 438_100_000, 443_100_000, None));
    s.entries.push(chan(false, 2, 438_125_000, 443_125_000, Some(5)));
    s.secret = Some(systems::encode_t3_key(&key(0x010203), None));
    cp.systems.push(s);
    let i6 = pos(&cp, 6);
    let sys = cp.systems.clone();
    modes::set_kind(&mut cp.channels[i6], modes::KIND_T3, Mode::Dmr, &sys);
    assert!(cp.channels[i6].tagged.as_ref().unwrap().tx, "a new Tier III channel may transmit, as in the web editor");
    let one = cp.encode(&base);
    same(&one, &want("t3_1.bin"), "a Tier III system and a channel on it");

    // It reads back as written; re-encoding changes nothing.
    let back = Codeplug::decode(&one);
    assert_eq!(back.systems[0].fields, cp.systems[0].fields);
    assert_eq!(systems::decode_t3_key(back.systems[0].secret.as_deref().unwrap()), Some(key(0x010203)));
    assert_eq!(back.channel(6).unwrap().kind(), modes::KIND_T3);
    assert_eq!(back.encode(&one).bytes(), one.bytes(), "re-encoding the decoded image changes nothing");

    // The system's own records, as another tool would have put them.
    let mut b = one.bytes().to_vec();
    let entries = kv::entries_for_write(&b).unwrap();
    let mut with = kv::set_value(&entries, systems::T3_POLL_KEY, &[1, 2, 3]);
    with = kv::set_value(&with, systems::T3_SUPL_KEY, &[4, 5, 6, 7]);
    assert!(kv::put_entries(&mut b, &entries, &with));
    let owned = Image::from_bytes(&b);
    same(&owned, &want("t3_1b.bin"), "the system's own records");

    // 2: renamed, listen only, more options, a third channel, the PSN dropped, no fallback on the channel
    let mut cp = Codeplug::decode(&owned);
    cp.systems[0].name = "RenamedT3".into();
    cp.systems[0].tx = false;
    if let SystemFields::T3(f) = &mut cp.systems[0].fields {
        f.accept_kill = true;
        f.sites = vec![3];
        f.leave_dbm = -70;
    }
    cp.systems[0].entries.push(chan(false, 3, 438_150_000, 443_150_000, None));
    cp.systems[0].secret = Some(systems::encode_t3_key(&key(0), cp.systems[0].secret.as_deref()));
    let i6 = pos(&cp, 6);
    cp.channels[i6].tagged.as_mut().unwrap().no_fallback = true;
    same(&cp.encode(&owned), &want("t3_2.bin"), "edits");

    // 3: the system deleted: its secret and own records go with it
    let mut cp = Codeplug::decode(&owned);
    cp.remove_system(1);
    let gone = cp.encode(&owned);
    same(&gone, &want("t3_3.bin"), "the system deleted");
    let area = kv::decode_area(gone.bytes());
    assert!(area.entries.iter().all(|e| !(0x0100..0x0400).contains(&e.key) && e.key != 0x0800 && e.key != 0x0900 || (0x0400..0x0800).contains(&e.key)));

    // 4: a fallback channel for the system, another for the channel, and the whole system shared
    use rfcps_core::bulk::Table;
    use rfcps_core::modes::Fallback;
    let own = |cp: &mut Codeplug, f: Fallback| {
        let i = pos(cp, 6);
        cp.channels[i].tagged.as_mut().unwrap().fallback = f;
    };
    let mut cp = Codeplug::decode(&owned);
    cp.systems[0].fallback = Fallback::Channel(1);
    cp.systems[0].sharing = systems::SHARE_WHOLE;
    own(&mut cp, Fallback::Channel(2));
    let four = cp.encode(&owned);
    same(&four, &want("t3_4.bin"), "fallback channels and sharing");

    // 5: the system's fallback renamed, the channel's deleted
    let mut cp = Codeplug::decode(&four);
    let i = pos(&cp, 1);
    cp.channels[i].name = "Renamed".into();
    rfcps_core::order::remove(&mut cp, Table::Channels, &[2]);
    same(&cp.encode(&four), &want("t3_5.bin"), "a fallback renamed, another deleted");

    // 6: the system's fallback moved to a free number, the channel's own taken away, nothing shared
    let mut cp = Codeplug::decode(&four);
    rfcps_core::order::move_to(&mut cp, Table::Channels, &[1], 60);
    own(&mut cp, Fallback::None);
    cp.systems[0].sharing = systems::SHARE_OFF;
    same(&cp.encode(&four), &want("t3_6.bin"), "a fallback moved");

    // 7: both renamed by another tool: the numbers are kept as they are stored
    let other = want("t3_7in.bin");
    let mut cp = Codeplug::decode(&other);
    assert_eq!(cp.systems[0].fallback, Fallback::Stale(1));
    cp.systems[0].name = "Edited".into();
    same(&cp.encode(&other), &want("t3_7.bin"), "fallbacks whose names no longer match");

    // What the lists offer, after "none"
    let lists: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/t3_lists.json")).unwrap()).unwrap();
    let offered = |cp: &Codeplug, current: &Fallback| -> Vec<serde_json::Value> {
        let mut v = vec![serde_json::Value::Null];
        v.extend(cp.fallback_channels(current).into_iter().map(|(f, _)| match f {
            Fallback::Channel(n) => i64::from(n).into(),
            Fallback::Stale(n) => (-i64::from(n)).into(),
            Fallback::None => serde_json::Value::Null,
        }));
        v
    };
    let mut cp = Codeplug::decode(&four);
    let tag = cp.channel(6).unwrap().tagged.clone().unwrap();
    assert_eq!(offered(&cp, &cp.systems[0].fallback), *lists["system"].as_array().unwrap());
    assert_eq!(offered(&cp, &tag.fallback), *lists["channel"].as_array().unwrap());
    let stale = Codeplug::decode(&other);
    assert_eq!(offered(&stale, &stale.systems[0].fallback), *lists["stale"].as_array().unwrap());
    let (i1, sys) = (pos(&cp, 1), cp.systems.clone());
    modes::set_kind(&mut cp.channels[i1], modes::KIND_T3, Mode::Dmr, &sys);
    assert_eq!(offered(&cp, &cp.systems[0].fallback), *lists["kind"].as_array().unwrap());
}

/// DTMF contacts and APRS configurations (open-firmware-cps.md 7.3.7, 7.3.8): created, edited and deleted, and an APRS
/// record in the older layout, as whole images against the web editor's. `RFCPS_APRS_DIR` holds the web editor's
/// images (`edit_aprs.mjs`, see `docs/testing.md`).
#[test]
fn dtmf_and_aprs_encode_like_the_web_editor() {
    use rfcps_core::records::{Aprs, DtmfContact};
    let (Ok(img_path), Ok(dir)) = (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_APRS_DIR")) else {
        eprintln!("RFCPS_IMAGE / RFCPS_APRS_DIR not set: skipped");
        return;
    };
    let want = |n: &str| Image::from_bytes(&std::fs::read(format!("{dir}/{n}")).unwrap());
    let base = Image::from_bytes(&std::fs::read(img_path).unwrap());
    let same = |got: &Image, w: &Image, what: &str| {
        let diff: Vec<usize> = (0..got.bytes().len()).filter(|&i| got.bytes()[i] != w.bytes()[i]).collect();
        assert!(diff.is_empty(), "{what}: {} bytes differ, first at {:#x}", diff.len(), diff[0]);
    };

    // 1: two DTMF contacts (one lower case), two APRS configurations, channel 3 using the first
    let mut cp = Codeplug::decode(&base);
    cp.dtmf_contacts.push(DtmfContact { number: 1, name: "Home Gate".into(), code: "1234A#*".into() });
    cp.dtmf_contacts.push(DtmfContact { number: 2, name: "Lowercase".into(), code: "ab12".into() });
    let mut a = Aprs::new(1, "Mobile");
    a.ssid = 9;
    a.lat = 37.7749;
    a.lon = -122.4194;
    a.path1 = "WIDE1-1".into();
    a.path2 = "WIDE2-2".into();
    a.comment = "RadioFoundry test".into();
    a.tx_hz = 144_390_000;
    a.use_fixed = true;
    a.qsy = true;
    a.ambiguity = 2;
    cp.aprs.push(a);
    let mut b = Aprs::new(2, "Fixed");
    b.lat = -33.8688;
    b.lon = 151.2093;
    b.sym_table = '\\';
    b.sym_code = '-';
    b.baud300 = true;
    b.silent = true;
    cp.aprs.push(b);
    let i3 = cp.channels.iter().position(|c| c.number == 3).unwrap();
    cp.channels[i3].aprs = 1;
    let one = cp.encode(&base);
    same(&one, &want("aprs1.bin"), "created");
    // It reads back, with the lower case code in upper case, and re-encoding changes nothing.
    let back = Codeplug::decode(&one);
    assert_eq!(back.dtmf_contacts[1].code, "AB12");
    assert_eq!((back.aprs.len(), back.aprs[0].ambiguity, back.aprs[0].path2.as_str()), (2, 2, "WIDE2-2"));
    assert_eq!(back.encode(&one).bytes(), one.bytes(), "re-encoding the decoded image changes nothing");

    // 2: a code changed, a DTMF contact removed, the first APRS edited, the second deleted
    let mut cp = Codeplug::decode(&one);
    cp.dtmf_contacts[0].code = "9999".into();
    cp.dtmf_contacts.remove(1);
    cp.aprs[0].comment = "Edited comment".into();
    cp.aprs[0].lat = 38.5;
    cp.aprs[0].ssid = 7;
    rfcps_core::order::remove(&mut cp, rfcps_core::bulk::Table::Aprs, &[2]);
    same(&cp.encode(&one), &want("aprs2.bin"), "edits and deletes");

    // 3: the older layout reads as it is and is upgraded only when the record is rewritten
    let old = want("aprs_old.bin");
    let mut cp = Codeplug::decode(&old);
    assert_eq!((cp.aprs[0].ambiguity, cp.aprs[0].baud300), (3, true));
    same(&cp.encode(&old), &want("aprs3_unchanged.bin"), "the older layout, unchanged");
    cp.aprs[0].comment = "Upgraded".into();
    same(&cp.encode(&old), &want("aprs3_edited.bin"), "the older layout, rewritten");
}

/// qdmr YAML with APRS and DTMF: the export of an image that holds them, and the import of a file with awkward APRS
/// systems (a three entry path, an unknown icon, a beacon period, a revert channel, a fixed position, a DMR position
/// entry) are the web editor's. `RFCPS_APRS_DIR/qdmr/` holds its files (`qdmr_aprs_js.mjs`, see `docs/testing.md`).
#[test]
fn qdmr_with_aprs_and_dtmf_matches_the_web_editor() {
    use rfcps_core::qdmr::{export_qdmr, import_qdmr, Note};
    use serde_json::Value;
    let (Ok(img_path), Ok(dir)) = (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_APRS_DIR")) else {
        eprintln!("RFCPS_IMAGE / RFCPS_APRS_DIR not set: skipped");
        return;
    };
    let q = format!("{dir}/qdmr");
    let read = |n: &str| std::fs::read_to_string(format!("{q}/{n}")).unwrap();
    let same = |got: &str, want: &str, what: &str| {
        if got != want {
            let (a, b): (Vec<&str>, Vec<&str>) = (got.lines().collect(), want.lines().collect());
            let at = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
            panic!("{what} differs at line {}:\nrust: {:?}\nweb:  {:?}", at + 1, a.get(at), b.get(at));
        }
    };
    let code = |n: Note| match n {
        Note::Shortened => "shortened",
        Note::PathCut => "path_cut",
        Note::AprsPeriod => "aprs_period",
        Note::IconUnknown => "icon_unknown",
        Note::DmrPositioning => "dmr_positioning",
        Note::TooManyAprs => "too_many_aprs",
        Note::TooManyDtmf => "too_many_dtmfContacts",
        Note::AprsNoChannel => "aprs_no_channel",
        Note::AprsFlags => "aprs_flags",
        Note::IconExport => "icon_export",
        other => panic!("a note the test does not name: {other:?}"),
    };
    let notes_json = |notes: &[(Note, usize)]| -> Vec<(String, u64)> {
        notes.iter().map(|(n, c)| (code(*n).to_string(), *c as u64)).collect()
    };
    let web_notes = |json: &str| -> Vec<(String, u64)> {
        serde_json::from_str::<Vec<Value>>(json)
            .unwrap()
            .iter()
            .map(|v| (v["code"].as_str().unwrap().to_string(), v["n"].as_u64().unwrap()))
            .collect()
    };

    // 1: the export of an image that holds APRS and DTMF, its notes, and the round trip through the import
    let aprs_img = Image::from_bytes(&std::fs::read(format!("{dir}/aprs1.bin")).unwrap());
    let cp = Codeplug::decode(&aprs_img);
    let (text, notes) = export_qdmr(&cp);
    same(&text, &read("export.yaml"), "the export");
    assert_eq!(notes_json(&notes), web_notes(&read("export_notes.json")));
    let mut again = Codeplug::decode(&aprs_img);
    import_qdmr(&mut again, &text).unwrap();
    same(&export_qdmr(&again).0, &read("export_roundtrip.yaml"), "the round trip");

    // 2: a rich file imported into the real image's codeplug: its export, its notes and the tables
    let base = Image::from_bytes(&std::fs::read(img_path).unwrap());
    let mut cp = Codeplug::decode(&base);
    let report = import_qdmr(&mut cp, &read("rich.yaml")).unwrap();
    let web: Value = serde_json::from_str(&read("rich_import.json")).unwrap();
    assert_eq!(
        notes_json(&report.notes),
        web["notes"].as_array().unwrap().iter().map(|v| (v["code"].as_str().unwrap().to_string(), v["n"].as_u64().unwrap())).collect::<Vec<_>>(),
        "the import's notes"
    );
    assert_eq!((report.aprs as u64, report.dtmf_contacts as u64), (web["counts"]["aprs"].as_u64().unwrap(), web["counts"]["dtmfContacts"].as_u64().unwrap()));
    let (text, notes) = export_qdmr(&cp);
    same(&text, &read("rich_export.yaml"), "the export of the imported file");
    assert_eq!(notes_json(&notes), web_notes(&read("rich_export_notes.json")));
    // The tables, field by field.
    let gold: Value = serde_json::from_str(&read("rich_aprs.json")).unwrap();
    for (a, g) in cp.aprs.iter().zip(gold["aprs"].as_array().unwrap()) {
        assert_eq!(u64::from(a.number), g["n"].as_u64().unwrap());
        assert_eq!(a.name, g["name"].as_str().unwrap());
        assert_eq!(u64::from(a.ssid), g["ssid"].as_u64().unwrap());
        assert!((a.lat - g["lat"].as_f64().unwrap()).abs() < 1e-9 && (a.lon - g["lon"].as_f64().unwrap()).abs() < 1e-9);
        assert_eq!((a.path1.as_str(), a.path2.as_str()), (g["p1"].as_str().unwrap(), g["p2"].as_str().unwrap()));
        assert_eq!((a.sym_table.to_string(), a.sym_code.to_string()), (g["st"].as_str().unwrap().to_string(), g["sc"].as_str().unwrap().to_string()));
        assert_eq!(a.comment, g["comment"].as_str().unwrap());
        assert_eq!(a.tx_hz, g["tx"].as_u64().unwrap());
        assert_eq!((a.baud300, a.use_fixed, a.qsy, a.silent), (g["b3"].as_bool().unwrap(), g["fx"].as_bool().unwrap(), g["q"].as_bool().unwrap(), g["s"].as_bool().unwrap()));
    }
    assert_eq!(cp.aprs.len(), gold["aprs"].as_array().unwrap().len());
    for (d, g) in cp.dtmf_contacts.iter().zip(gold["dtmf"].as_array().unwrap()) {
        assert_eq!((d.name.as_str(), d.code.as_str()), (g["name"].as_str().unwrap(), g["code"].as_str().unwrap()));
    }
    let ch_aprs: Vec<Option<u64>> = cp.channels.iter().map(|c| (c.aprs != 0).then_some(u64::from(c.aprs))).collect();
    let want: Vec<Option<u64>> = gold["chAprs"].as_array().unwrap().iter().map(Value::as_u64).collect();
    assert_eq!(ch_aprs, want, "which channel uses which configuration");
}

/// The DMR ID database in format N (open-firmware-cps.md 7.5): for fixed and random record sets (accents, duplicates,
/// out-of-range IDs, area 2, a limited end) the bytes written, the header, the count and what is read back are the web
/// editor's. `RFCPS_IDDB_DIR` holds its `<case>.json` and `<case>.bin` (`iddb_gold.mjs`, see `docs/testing.md`).
#[test]
fn the_id_database_in_format_n_matches_the_web_editor() {
    use rfcps_core::iddb::{self, Record};
    let Ok(dir) = std::env::var("RFCPS_IDDB_DIR") else {
        eprintln!("RFCPS_IDDB_DIR not set: skipped");
        return;
    };
    let names: Vec<String> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/index.json")).unwrap()).unwrap();
    assert!(names.len() >= 10);
    for name in names {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{name}.json")).unwrap()).unwrap();
        let want_bytes = std::fs::read(format!("{dir}/{name}.bin")).unwrap();
        let recs: Vec<Record> =
            v["recs"].as_array().unwrap().iter().map(|r| Record { id: r["id"].as_u64().unwrap() as u32, text: r["text"].as_str().unwrap().into() }).collect();
        let end = v["end"].as_u64().map_or(usize::MAX, |e| e as usize);
        let mut img = Image::blank();
        let w = iddb::write_n(&mut img, &recs, v["textLen"].as_u64().unwrap() as usize, end).unwrap();
        let e = &v["expect"];
        assert_eq!((w.count as u64, w.top as u64, w.dropped as u64, w.rec as u64), (e["count"].as_u64().unwrap(), e["top"].as_u64().unwrap(), e["dropped"].as_u64().unwrap(), e["rec"].as_u64().unwrap()), "{name}: counts");
        let got = &img.bytes()[iddb::AREA1..w.top];
        let diff = (0..got.len().max(want_bytes.len())).find(|&i| got.get(i) != want_bytes.get(i));
        assert!(diff.is_none(), "{name}: bytes differ, first at +{:#x}", diff.unwrap());
        let h = iddb::read_header(img.bytes());
        match (&e["header"], h) {
            (serde_json::Value::Null, None) => {}
            (jh, Some(h)) => assert_eq!(
                (jh["format"].as_str().unwrap().as_bytes()[0], jh["rec"].as_u64().unwrap() as usize, jh["count"].as_u64().unwrap() as u32, jh["textLen"].as_u64().unwrap() as usize),
                (h.format, h.rec, h.count, h.text_len),
                "{name}: header"
            ),
            (jh, h) => panic!("{name}: header {jh} vs {h:?}"),
        }
        let want_read: Vec<(u32, String)> = e["read"].as_array().unwrap().iter().map(|r| (r["id"].as_u64().unwrap() as u32, r["text"].as_str().unwrap().into())).collect();
        let got_read: Vec<(u32, String)> = iddb::read(img.bytes()).into_iter().map(|r| (r.id, r.text)).collect();
        assert_eq!(got_read, want_read, "{name}: read back");
        assert_eq!(iddb::extent(img.bytes()) as u64, e["extent"].as_u64().unwrap(), "{name}: extent");
    }
}

/// The RadioID source (user.csv parsing, region and prefix selection, name templates, region counts) on random files
/// with header variants, bad rows, duplicates and odd names. `RFCPS_RID_DIR` holds the web editor's `rid.json`
/// (`rid_gold.mjs`, see `docs/testing.md`).
#[test]
fn the_radioid_source_matches_the_web_editor() {
    use rfcps_core::radioid::{self, Selection};
    let Ok(dir) = std::env::var("RFCPS_RID_DIR") else {
        eprintln!("RFCPS_RID_DIR not set: skipped");
        return;
    };
    let cases: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/rid.json")).unwrap()).unwrap();
    assert!(cases.len() >= 6);
    let s = |v: &serde_json::Value| v.as_str().unwrap().to_string();
    for c in cases {
        let name = s(&c["name"]);
        let users = radioid::parse_users(c["text"].as_str().unwrap());
        let want: Vec<radioid::User> = c["users"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| radioid::User {
                id: u["id"].as_u64().unwrap() as u32,
                call: s(&u["call"]),
                name: s(&u["name"]),
                last: s(&u["last"]),
                city: s(&u["city"]),
                state: s(&u["state"]),
                country: s(&u["country"]),
            })
            .collect();
        assert_eq!(users, want, "{name}: users");
        for f in c["fmts"].as_array().unwrap() {
            let (t, upper, max) = (s(&f["t"]), f["upper"].as_bool().unwrap(), f["max"].as_u64().unwrap() as usize);
            for (u, w) in users.iter().zip(f["out"].as_array().unwrap()) {
                assert_eq!(radioid::format(u, &t, upper, max), s(w), "{name}: template {t:?} upper {upper} max {max} for {u:?}");
            }
        }
        for sel in c["sels"].as_array().unwrap() {
            let j = &sel["sel"];
            let d = Selection::default();
            let sel_in = Selection {
                regions: j["regions"].as_array().map_or(vec![], |a| a.iter().map(|r| (s(&r["country"]), r["state"].as_str().map(String::from))).collect()),
                prefixes: j["prefixes"].as_array().map_or(vec![], |a| a.iter().map(s).collect()),
                id_min: j["idMin"].as_u64().map_or(d.id_min, |v| v as u32),
                id_max: j["idMax"].as_u64().map_or(d.id_max, |v| v as u32),
            };
            let got: Vec<u64> = radioid::select(&users, &sel_in).iter().map(|u| u64::from(u.id)).collect();
            let want: Vec<u64> = sel["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
            assert_eq!(got, want, "{name}: selection {j}");
        }
        for a in c["adds"].as_array().unwrap() {
            use rfcps_core::records::{CallType, Contact};
            let ct = |v: &serde_json::Value| Contact {
                number: v["number"].as_u64().unwrap() as u16,
                name: s(&v["name"]),
                id: v["id"].as_u64().unwrap() as u32,
                call_type: if v["type"] == "private" { CallType::Private } else { CallType::Group },
                timeslot: v["timeslot"].as_u64().unwrap() as u8,
            };
            let mut list: Vec<Contact> = a["before"].as_array().unwrap().iter().map(ct).collect();
            let take = a["take"].as_u64().unwrap() as usize;
            let sel: Vec<&radioid::User> = users.iter().take(take).collect();
            let r = radioid::add_contacts(&mut list, &sel, &s(&a["t"]), a["upper"].as_bool().unwrap());
            let w = &a["r"];
            assert_eq!(
                (r.added as u64, r.existing as u64, r.full as u64),
                (w["added"].as_u64().unwrap(), w["existing"].as_u64().unwrap(), w["full"].as_u64().unwrap()),
                "{name}: add_contacts counts for {}",
                a["t"]
            );
            let want: Vec<Contact> = a["after"].as_array().unwrap().iter().map(ct).collect();
            assert_eq!(list, want, "{name}: contacts after adding with {}", a["t"]);
        }
        type Regions = Vec<(String, u64, Vec<(String, u64)>)>;
        let got: Regions =
            radioid::regions_of(&users).into_iter().map(|r| (r.country, r.count as u64, r.states.into_iter().map(|(s, n)| (s, n as u64)).collect())).collect();
        let want: Regions = c["regions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (s(&r["country"]), r["count"].as_u64().unwrap(), r["states"].as_array().unwrap().iter().map(|x| (s(&x["name"]), x["count"].as_u64().unwrap())).collect()))
            .collect();
        assert_eq!(got, want, "{name}: regions");
    }
}

/// Format C of the ID database and the conversion between formats: steps (write C or N, fresh or against what is in the
/// image, convert, erase) on one image, compared with the web editor's whole image after the steps, each step's answer,
/// the read-back, the extent and the size estimate. `RFCPS_IDDBC_DIR` holds `<case>.json` and `<case>.bin`
/// (`iddbc_gold.mjs`, see `docs/testing.md`).
#[test]
fn the_id_database_in_format_c_matches_the_web_editor() {
    use rfcps_core::iddb::{self, Options, Record};
    let Ok(dir) = std::env::var("RFCPS_IDDBC_DIR") else {
        eprintln!("RFCPS_IDDBC_DIR not set: skipped");
        return;
    };
    let names: Vec<String> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/index.json")).unwrap()).unwrap();
    assert!(names.len() >= 15);
    let recs = |v: &serde_json::Value| -> Vec<Record> {
        v.as_array().unwrap().iter().map(|r| Record { id: r["id"].as_u64().unwrap() as u32, text: r["text"].as_str().unwrap().into() }).collect()
    };
    let end_of = |v: &serde_json::Value| v.as_u64().map_or(usize::MAX, |e| e as usize);
    for name in names {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{name}.json")).unwrap()).unwrap();
        let want_bytes = std::fs::read(format!("{dir}/{name}.bin")).unwrap();
        let e = &v["expect"];
        let mut img = Image::blank();
        for (i, st) in v["steps"].as_array().unwrap().iter().enumerate() {
            let want = &e["results"][i];
            let got = match st["op"].as_str().unwrap() {
                "write" => {
                    let o = Options {
                        format: st["format"].as_str().unwrap().as_bytes()[0],
                        text_len: st["textLen"].as_u64().unwrap() as usize,
                        end: end_of(&st["end"]),
                        fresh: st["fresh"].as_bool().unwrap(),
                    };
                    Some(iddb::write(&mut img, &recs(&st["records"]), o).unwrap())
                }
                "convert" => iddb::convert(&mut img, st["format"].as_str().unwrap().as_bytes()[0], end_of(&st["end"])),
                _ => {
                    iddb::erase(&mut img);
                    None
                }
            };
            match (got, want) {
                (None, serde_json::Value::Null) => {}
                (Some(g), w) => assert_eq!(
                    (g.count as u64, g.top as u64, g.dropped as u64, g.format),
                    (w["count"].as_u64().unwrap(), w["top"].as_u64().unwrap(), w["dropped"].as_u64().unwrap(), w["format"].as_str().unwrap().as_bytes()[0]),
                    "{name}: step {i} answer"
                ),
                (g, w) => panic!("{name}: step {i}: {g:?} vs {w}"),
            }
        }
        let got = img.bytes();
        let diff = (0..got.len().max(want_bytes.len())).find(|&i| got.get(i) != want_bytes.get(i));
        assert!(diff.is_none(), "{name}: image differs, first at {:#x}", diff.unwrap());
        match (&e["header"], iddb::read_header(img.bytes())) {
            (serde_json::Value::Null, None) => {}
            (jh, Some(h)) => assert_eq!(
                (jh["format"].as_str().unwrap().as_bytes()[0], jh["count"].as_u64().unwrap() as u32, jh["textLen"].as_u64().unwrap() as usize),
                (h.format, h.count, h.text_len),
                "{name}: header"
            ),
            (jh, h) => panic!("{name}: header {jh} vs {h:?}"),
        }
        let want_read: Vec<(u32, String)> = e["read"].as_array().unwrap().iter().map(|r| (r["id"].as_u64().unwrap() as u32, r["text"].as_str().unwrap().into())).collect();
        let got_read: Vec<(u32, String)> = iddb::read(img.bytes()).into_iter().map(|r| (r.id, r.text)).collect();
        assert_eq!(got_read, want_read, "{name}: read back");
        assert_eq!(iddb::extent(img.bytes()) as u64, e["extent"].as_u64().unwrap(), "{name}: extent");
        if !e["est"].is_null() {
            let (bytes, fit) = iddb::estimate_compact(&recs(&e["estRecs"]), end_of(&e["estEnd"]));
            let want_fit = e["est"]["fit"].as_u64().map_or(usize::MAX, |f| f as usize);
            assert_eq!((bytes as u64, fit), (e["est"]["bytes"].as_u64().unwrap(), want_fit), "{name}: estimate");
        }
    }
}

/// CHIRP images of a UV-5R (RadioFoundry's `hardware-uv5r-chirp-image.md`): the web editor's import of made-up images and
/// this port's give the same codeplug image, byte for byte, with the same notes, and refuse the same files.
/// `RFCPS_CHIRPIMG_DIR` holds the images and what the web editor made of them (`chirp_img_js.mjs`, see `docs/testing.md`).
#[test]
fn chirp_image_import_matches_the_web_editor() {
    use rfcps_core::chirp::Note;
    use rfcps_core::chirp_img;
    let Ok(dir) = std::env::var("RFCPS_CHIRPIMG_DIR") else {
        eprintln!("RFCPS_CHIRPIMG_DIR not set: skipped");
        return;
    };
    let code = |n: Note| match n {
        Note::Shortened => "shortened",
        Note::BadFrequency => "bad_frequency",
        Note::BadTone => "bad_tone",
        Note::TooManyChannels => "too_many_channels",
        Note::TooManyZones => "too_many_zones",
        other => panic!("a note the web editor's image import has no code for: {other:?}"),
    };
    let index: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/index.json")).unwrap()).unwrap();
    let (mut imported, mut refused) = (0, 0);
    for f in index.as_array().unwrap() {
        let name = f["name"].as_str().unwrap();
        let bytes = std::fs::read(format!("{dir}/{name}.img")).unwrap();
        let base = Image::blank();
        let mut cp = Codeplug::decode(&base);
        let before = cp.channels.len();
        let res = chirp_img::import_chirp_img(&mut cp, &bytes, "CHIRP");
        if let Some(err) = f["error"].as_str() {
            let e = res.expect_err(name);
            // the web editor's error code and the words this editor's message has for it
            let want = match err {
                "not_chirp" => "not a CHIRP image",
                "img_footer" => "can't be read",
                "img_model" => "Only the Baofeng UV-5R's CHIRP image",
                "img_class" => "another kind of radio",
                "img_size" => "cut short",
                "empty" => "no FM channel",
                other => panic!("{name}: error code {other}"),
            };
            assert!(e.contains(want), "{name}: {e}");
            assert_eq!(cp.channels.len(), before, "{name}: a refused file changes nothing");
            refused += 1;
            continue;
        }
        let report = res.unwrap_or_else(|e| panic!("{name}: {e}"));
        let got = cp.encode(&base);
        let want = std::fs::read(format!("{dir}/{name}.expected.bin")).unwrap();
        let diff: Vec<usize> = (0..want.len()).filter(|&i| got.bytes()[i] != want[i]).collect();
        assert!(diff.is_empty(), "{name}: {} bytes differ, first at {:#x}", diff.len(), diff[0]);
        let mut mine: Vec<(String, u64)> = report.notes.iter().map(|(n, c)| (code(*n).to_string(), *c as u64)).collect();
        let mut theirs: Vec<(String, u64)> = f["notes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| (n["code"].as_str().unwrap().to_string(), n["n"].as_u64().unwrap()))
            .collect();
        mine.sort();
        theirs.sort();
        assert_eq!(mine, theirs, "{name}: the notes");
        imported += 1;
    }
    assert!(imported >= 2 && refused >= 5, "checked {imported} imports and {refused} refusals");
}

/// Stock TYT-family codeplugs (RadioFoundry's `codeplug-stock-tyt.md`): the web editor's import of made-up stock images
/// and this port's give the same codeplug image, byte for byte, with the same notes, and recognize the same family.
/// `RFCPS_STOCKTYT_DIR` holds the stock images and what the web editor made of them (`stock_tyt_js.mjs`, see
/// `docs/testing.md`).
#[test]
fn stock_tyt_import_matches_the_web_editor() {
    use rfcps_core::stock_dm32::Note;
    use rfcps_core::stock_tyt::{self, Family};
    let Ok(dir) = std::env::var("RFCPS_STOCKTYT_DIR") else {
        eprintln!("RFCPS_STOCKTYT_DIR not set: skipped");
        return;
    };
    let code = |n: Note| match n {
        Note::Shortened => "shortened",
        Note::TooManyChannels => "too_many_channels",
        Note::BadFrequency => "bad_frequency",
        Note::ScanLists => "scan_lists",
        Note::TooManyRxLists => "too_many_rxLists",
        Note::TooManyContacts => "too_many_contacts",
        Note::ListCut => "list_cut",
        Note::ZoneCut => "zone_cut",
        Note::TooManyZones => "too_many_zones",
        Note::TotOff => "tot_off",
        Note::SettingsArea => "settings_area",
        other => panic!("a note the web editor has no code for: {other:?}"),
    };
    let index: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/index.json")).unwrap()).unwrap();
    let mut checked = 0;
    for f in index.as_array().unwrap() {
        let name = f["name"].as_str().unwrap();
        let stock = std::fs::read(format!("{dir}/{name}.bin")).unwrap();
        let family = match f["family"].as_str() {
            Some("tyt-uv380") => Some(Family::Uv380),
            Some("tyt-md380") => Some(Family::Md380),
            None => None,
            Some(other) => panic!("{name}: family {other}"),
        };
        assert_eq!(stock_tyt::detect(&stock), family, "{name}: the family");
        let Some(family) = family else { continue };
        let base = Image::blank();
        let mut cp = Codeplug::decode(&base);
        let report = stock_tyt::import_stock(&mut cp, &stock, family);
        let got = cp.encode(&base);
        let want = std::fs::read(format!("{dir}/{name}.expected.bin")).unwrap();
        let diff: Vec<usize> = (0..want.len()).filter(|&i| got.bytes()[i] != want[i]).collect();
        assert!(diff.is_empty(), "{name}: {} bytes differ, first at {:#x}", diff.len(), diff[0]);
        let mut mine: Vec<(String, u64)> = report.notes.iter().map(|(n, c)| (code(*n).to_string(), *c as u64)).collect();
        let theirs: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{name}.notes.json")).unwrap()).unwrap();
        let mut theirs: Vec<(String, u64)> = theirs
            .as_array()
            .unwrap()
            .iter()
            .map(|n| (n["code"].as_str().unwrap().to_string(), n["n"].as_u64().unwrap()))
            .collect();
        mine.sort();
        theirs.sort();
        assert_eq!(mine, theirs, "{name}: the notes");
        checked += 1;
    }
    assert!(checked >= 4, "only {checked} fixtures were checked");
}

/// FM satellites are read, refused and sent as by RadioFoundry's page Satellite TLE Update (`RFCPS_SAT_DIR`,
/// `satellite_js.mjs`): the table of satellites, thousands of made-up bulletins with random damage, and for each what goes to
/// the radio, byte for byte, or why nothing does.
#[test]
fn satellites_are_read_and_refused_as_on_the_web_page() {
    use rfcps_core::satellites::{self as sat, Bad, Refused, Unreadable};
    let Ok(dir) = std::env::var("RFCPS_SAT_DIR") else {
        eprintln!("RFCPS_SAT_DIR not set: skipped");
        return;
    };
    let read = |name: &str| std::fs::read_to_string(format!("{dir}/{name}")).unwrap();
    let t: serde_json::Value = serde_json::from_str(&read("table.json")).unwrap();
    let table: Vec<_> = sat::SATELLITES
        .iter()
        .map(|s| serde_json::json!({"id": s.id, "name": s.name, "rxHz": s.rx_hz, "txHz": s.tx_hz, "toneHz": s.tone}))
        .collect();
    assert_eq!(t, serde_json::json!({"satellites": table, "first": sat::DEFAULT_CHOSEN, "most": sat::MAX_CHOSEN, "bulletin": sat::BULLETIN}));
    // the page has one word for orbit data that is too old and for data from ahead of the clock
    let bad = |b: Bad| match b {
        Bad::Old | Bad::Future => "Age".to_string(),
        b => format!("{b:?}"),
    };
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let (mut bulletins, mut checked, mut sent) = (0, 0, 0);
    for line in read("cases.jsonl").lines() {
        let c: serde_json::Value = serde_json::from_str(line).unwrap();
        let (text, now) = (c["text"].as_str().unwrap(), c["now"].as_i64().unwrap());
        bulletins += 1;
        let data = match sat::parse(text) {
            Ok(d) => d,
            Err(e) => {
                let got = match e {
                    Unreadable::Twice(id) => format!("Twice {id}"),
                    Unreadable::NoName(id) => format!("NoName {id}"),
                    e => format!("{e:?}"),
                };
                assert_eq!(got, c["parse"].as_str().unwrap(), "{text}");
                continue;
            }
        };
        assert_eq!("ok", c["parse"].as_str().unwrap(), "{text}");
        let of_table: Vec<_> = data.iter().filter(|d| sat::SATELLITES.iter().any(|s| s.id == d.id)).collect();
        let got: Vec<_> = of_table.iter().map(|d| serde_json::json!([d.id, d.name, d.check(now).map_or_else(bad, |()| "ok".into())])).collect();
        assert_eq!(serde_json::Value::from(got), c["records"], "{text}");
        checked += of_table.len();
        let ids = c["ids"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as u32);
        let got = match sat::choose(&data, ids, now) {
            Ok(set) => {
                sent += 1;
                let freqs: Vec<u8> = set.iter().flat_map(|e| sat::freq_bytes(&e.satellite)).collect();
                serde_json::json!({"orbits": hex(&sat::orbit_bytes(&set)), "freqs": hex(&freqs)})
            }
            Err(Refused::Bad(_, b)) => bad(b).into(),
            Err(Refused::Missing(ids)) => format!("Missing {}", ids.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")).into(),
            Err(e) => format!("{e:?}").into(),
        };
        assert_eq!(got, c["send"], "{text}");
    }
    assert!(bulletins > 1000 && checked > 10_000 && sent > 500, "{bulletins} {checked} {sent}");
    eprintln!("{bulletins} bulletins with {checked} satellites and {sent} sets for a radio as on the web page");
}
