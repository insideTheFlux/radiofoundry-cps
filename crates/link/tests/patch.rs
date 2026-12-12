// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Patch blocks (RadioFoundry `docs/spec/cps-fast.md` 3.7): a changed block goes as an LZ4 stream coded against the bytes
//! the radio holds, when the radio's INFO says it takes them, the host knows those bytes by their CRC-32, and the patch is
//! shorter. A radio that refuses the base gets the block plain.

use rfcps_core::fields::put_freq;
use rfcps_core::iddb::{self, Record};
use rfcps_core::image::BLOCK;
use rfcps_core::records::{blank_channel, channel_addr, decode_channel};
use rfcps_core::{Codeplug, Image};
use rfcps_link::fake::FakeRadio;
use rfcps_link::Radio;
use std::collections::HashMap;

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
    cp.encode(&Image::blank())
}

fn setup(patch: bool) -> (Radio<FakeRadio>, Image, Codeplug) {
    let mut f = FakeRadio::new(image().bytes());
    f.patch_blocks = patch;
    let mut radio = Radio::new(f);
    let read = radio.read_image(&mut |_, _| {}).unwrap();
    let cp = Codeplug::decode(&read);
    (radio, read, cp)
}

#[test]
fn a_renamed_channel_goes_as_a_much_shorter_patch() {
    let (mut radio, base, mut cp) = setup(true);
    cp.channels[1].name = "Renamed".into();
    let edited = cp.encode(&base);
    let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!((report.blocks, report.patched), (1, 1));
    assert_eq!(radio.port_mut().patched_blocks, vec![channel_addr(2) / BLOCK * BLOCK]);
    assert!(radio.verify(&edited).unwrap().is_empty());
    // the same edit to a radio that takes no patches sends the whole stream
    let (mut plain_radio, base2, mut cp2) = setup(false);
    cp2.channels[1].name = "Renamed".into();
    let plain = plain_radio.write_image(&base2, &cp2.encode(&base2), &mut |_, _| {}).unwrap();
    assert_eq!(plain.patched, 0);
    assert!(
        report.stream_bytes < plain.stream_bytes,
        "patch {} bytes, plain {}",
        report.stream_bytes,
        plain.stream_bytes
    );
    assert_eq!(radio.port_mut().image(), plain_radio.port_mut().image(), "both leave the radio the same");
}

#[test]
fn a_radio_that_does_not_list_patches_is_sent_plain_blocks() {
    let (mut radio, base, mut cp) = setup(false);
    cp.channels[0].name = "Other".into();
    let report = radio.write_image(&base, &cp.encode(&base), &mut |_, _| {}).unwrap();
    assert_eq!((report.blocks, report.patched), (1, 0));
    assert!(radio.port_mut().patched_blocks.is_empty());
}

#[test]
fn a_block_that_changes_while_the_patch_decodes_is_sent_again_plain() {
    let (mut radio, base, mut cp) = setup(true);
    cp.channels[1].name = "Renamed".into();
    let edited = cp.encode(&base);
    let a = channel_addr(2) / BLOCK * BLOCK;
    // the radio's block changes once BLOCK is accepted (the VFO moving): END refuses the patch as BASE
    radio.port_mut().change_before_end = Some(a);
    let report = radio.write_image(&base, &edited, &mut |_, _| {}).unwrap();
    assert_eq!((report.blocks, report.patched), (1, 0), "the refused patch is not counted");
    assert!(radio.port_mut().patched_blocks.is_empty());
    assert!(radio.verify(&edited).unwrap().is_empty(), "the block ended up as the edit says");
}

fn records(n: u32) -> Vec<Record> {
    (0..n).map(|i| Record { id: 3_100_000 + i, text: format!("Call{i} Name {i}") }).collect()
}

fn db(recs: &[Record]) -> Image {
    let mut img = Image::blank();
    iddb::write(&mut img, recs, iddb::Options { format: b'C', ..Default::default() }).unwrap();
    img
}

fn db_radio(patch: bool) -> Radio<FakeRadio> {
    let mut f = FakeRadio::new(Image::blank().bytes());
    f.serve_iddb = true;
    f.patch_blocks = patch;
    Radio::new(f)
}

/// The blocks of the database in `img` by address: what a host that wrote it earlier keeps.
fn kept(img: &Image) -> HashMap<usize, Vec<u8>> {
    let mut m = HashMap::new();
    for &(s, e) in &iddb::ranges(img.bytes()) {
        let mut a = s / BLOCK * BLOCK;
        while a < e {
            m.insert(a, img.view(a, BLOCK).to_vec());
            a += BLOCK;
        }
    }
    m
}

#[test]
fn a_database_refresh_goes_as_patches_of_the_copy_the_host_kept() {
    let old = db(&records(3000));
    let mut recs = records(3000);
    recs.remove(40);
    recs[10].text = "Changed Name".into();
    recs.insert(5, Record { id: 3_199_999, text: "New Entry".into() });
    let next = db(&recs);

    let mut with = db_radio(true);
    with.write_iddb(&old, &mut |_, _| {}).unwrap();
    let a = with.write_iddb_with(&next, &kept(&old), &mut |_, _| {}).unwrap();
    let mut without = db_radio(true);
    without.write_iddb(&old, &mut |_, _| {}).unwrap();
    let b = without.write_iddb(&next, &mut |_, _| {}).unwrap();

    assert!(a.patched > b.patched, "patches with the kept copy {}, without {}", a.patched, b.patched);
    assert!(a.stream_bytes < b.stream_bytes, "patched {} bytes, plain {}", a.stream_bytes, b.stream_bytes);
    assert_eq!(a.blocks, b.blocks);
    let got = Image::from_bytes(with.port_mut().image());
    assert_eq!(iddb::read(got.bytes()), iddb::read(next.bytes()));
    assert_eq!(with.port_mut().image(), without.port_mut().image());
}

#[test]
fn a_kept_copy_that_is_not_what_the_radio_holds_is_not_trusted() {
    let old = db(&records(3000));
    let mut recs = records(3000);
    recs[10].text = "Changed Name".into();
    let next = db(&recs);
    // a copy that is not what the radio holds: every block altered, so no CRC-32 is the radio's and nothing is trusted
    let mut stale = kept(&old);
    for b in stale.values_mut() {
        b[0] ^= 0xFF;
    }
    let mut r = db_radio(true);
    r.write_iddb(&old, &mut |_, _| {}).unwrap();
    let rep = r.write_iddb_with(&next, &stale, &mut |_, _| {}).unwrap();
    // only the header's second write may be a patch: of the first, which the host just sent
    assert!(rep.patched <= 1, "{}", rep.patched);
    let got = Image::from_bytes(r.port_mut().image());
    assert_eq!(iddb::read(got.bytes()), iddb::read(next.bytes()));
}

// --- the streams themselves, against the spec's rules and a decoder that shares nothing with the encoder ---

/// A plain LZ4 block decoder over `dict` then the output, as 3.7 says: matches may reach into the dictionary.
fn decode(stream: &[u8], dict: &[u8], size: usize) -> Result<Vec<u8>, String> {
    let mut out = dict.to_vec();
    let want = dict.len() + size;
    let (mut i, n) = (0, stream.len());
    let ext = |i: &mut usize, mut v: usize| -> Result<usize, String> {
        loop {
            let b = *stream.get(*i).ok_or("truncated")?;
            *i += 1;
            v += usize::from(b);
            if b != 255 {
                return Ok(v);
            }
        }
    };
    while i < n {
        let tok = stream[i];
        i += 1;
        let mut lit = usize::from(tok >> 4);
        if lit == 15 {
            lit = ext(&mut i, lit)?;
        }
        if i + lit > n || out.len() + lit > want {
            return Err("literal run past the end".into());
        }
        out.extend_from_slice(&stream[i..i + lit]);
        i += lit;
        if i >= n {
            break;
        }
        let off = usize::from(stream[i]) | (usize::from(*stream.get(i + 1).ok_or("truncated")?) << 8);
        i += 2;
        let mut ml = usize::from(tok & 15);
        if ml == 15 {
            ml = ext(&mut i, ml)?;
        }
        ml += 4;
        if off == 0 || off > out.len() || out.len() + ml > want {
            return Err(format!("bad match: offset {off}, length {ml}"));
        }
        for _ in 0..ml {
            out.push(out[out.len() - off]);
        }
    }
    if out.len() != want {
        return Err(format!("decodes to {} bytes, wanted {size}", out.len() - dict.len()));
    }
    Ok(out[dict.len()..].to_vec())
}

#[test]
fn patch_streams_decode_to_the_block_by_an_independent_decoder() {
    // blocks that look like records of 56 bytes with a few edits, an insertion, a removal and a rewritten block
    let base: Vec<u8> = (0..BLOCK).map(|i| ((i / 56) as u8).wrapping_mul(7) ^ (i % 56) as u8).collect();
    let mut cases: Vec<Vec<u8>> = Vec::new();
    let mut renamed = base.clone();
    renamed[100..108].copy_from_slice(b"RENAMED!");
    cases.push(renamed);
    let mut inserted = base[..300].to_vec();
    inserted.extend_from_slice(&[0xAB; 56]);
    inserted.extend_from_slice(&base[300..BLOCK - 56]);
    cases.push(inserted);
    let mut removed = base[56..].to_vec();
    removed.extend_from_slice(&[0xFF; 56]);
    cases.push(removed);
    cases.push((0..BLOCK).map(|i| (i * 31 % 251) as u8).collect());
    cases.push(base.clone());
    for (k, data) in cases.iter().enumerate() {
        let stream = lz4_flex::block::compress_with_dict(data, &base);
        let got = decode(&stream, &base, BLOCK).unwrap_or_else(|e| panic!("case {k}: {e}"));
        assert_eq!(&got, data, "case {k}");
        // the stream ends with a literals-only sequence of at least 5 bytes (the format's end rule)
        assert!(stream.len() >= 6, "case {k}");
    }
    // a renamed block is a small fraction of the plain stream
    let plain = lz4_flex::block::compress(&cases[0]).len();
    let patch = lz4_flex::block::compress_with_dict(&cases[0], &base).len();
    assert!(patch * 4 < plain, "patch {patch}, plain {plain}");
}
