// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! `iddb_patch_test PORT BACKUP_DIR [RECORDS]` is a WRITE test of an ID database refresh sent as patches (cps-fast.md 3.7)
//! on a connected radio, undone at the end:
//!
//! 1. saves the codeplug and every database block the test can touch (to BACKUP_DIR);
//! 2. writes a made-up database A (format C), plain: nothing is known of what the radio holds;
//! 3. writes a refreshed database B (some names changed, some records removed, some added) with A's blocks as the known
//!    bytes, which is what the editor's cache hands the write; says per block what the patch and the plain stream cost,
//!    how many went as patches and how long each write took, and checks the radio's own lookups;
//! 4. puts the saved blocks back and checks they are back.
//!
//! `iddb_patch_test fake DIR` does the same on a software radio. Nothing transmits. Run it on a radio only with the owner's
//! go-ahead; it replaces the radio's ID database until step 4.

use rfcps_core::iddb::{self, Options, Record};
use rfcps_core::image::BLOCK;
use rfcps_core::Image;
use rfcps_link::fake::FakeRadio;
use rfcps_link::{Block, Radio};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::time::Instant;

const FIRST: [&str; 40] = [
    "James", "Mary", "Robert", "Patricia", "John", "Jennifer", "Michael", "Linda", "David", "Elizabeth", "William", "Barbara",
    "Richard", "Susan", "Joseph", "Jessica", "Thomas", "Sarah", "Charles", "Karen", "Daniel", "Nancy", "Matthew", "Lisa", "Anthony",
    "Betty", "Mark", "Helen", "Donald", "Sandra", "Steven", "Donna", "Paul", "Carol", "Andrew", "Ruth", "Kenneth", "Sharon", "Joshua",
    "Laura",
];
const CITY: [&str; 24] = [
    "Portland", "Austin", "Denver", "Phoenix", "Seattle", "Boston", "Atlanta", "Dallas", "Tulsa", "Reno", "Boise", "Omaha", "Fresno",
    "Salem", "Provo", "Toledo", "Albany", "Mesa", "Tampa", "Orlando", "Eugene", "Spokane", "Billings", "Fargo",
];
const STATE: [&str; 12] = ["OR", "TX", "CO", "AZ", "WA", "MA", "GA", "OK", "NV", "ID", "NE", "CA"];

/// A call sign from a number: unique, like the real ones, so it is never worth a dictionary entry.
fn call(i: u32) -> String {
    let l = |k: u32| char::from(b'A' + (k % 26) as u8);
    format!("K{}{}{}{}", i % 10, l(i / 10), l(i / 260), l(i / 6760))
}

/// A person from a number, with names drawn from fixed pools as real ones mostly are (so a refresh keeps the database's
/// name dictionary).
fn person(i: u32, shift: u32) -> String {
    let h = i.wrapping_mul(2_654_435_761) >> 7;
    // skewed, as real names are: a few are very common, so a refresh does not reorder the dictionary's most used words
    let skew = |x: u32, n: u32| (x % n) * (x % n) / n;
    format!("{} {} {} {}", call(i), FIRST[skew(h.wrapping_add(shift), 40) as usize], CITY[skew(h >> 5, 24) as usize], STATE[skew(h >> 9, 12) as usize])
}

fn records(n: u32) -> Vec<Record> {
    (0..n).map(|i| Record { id: 3_100_000 + i * 3, text: person(i, 0) }).collect()
}

/// A refresh of `a`: about 1 in 60 names changed to another from the pool, 1 in 150 records removed, and a few new ones.
fn refreshed(a: &[Record], n: u32) -> Vec<Record> {
    let mut out = Vec::new();
    for (i, r) in a.iter().enumerate() {
        if i % 150 == 77 {
            continue;
        }
        let mut r = r.clone();
        if i % 60 == 11 {
            r.text = person(i as u32, 7);
        }
        out.push(r);
        if i % 200 == 5 {
            // between this ID and the next
            let k = n + i as u32;
            out.push(Record { id: 3_100_001 + (i as u32) * 3, text: person(k, 0) });
        }
    }
    out
}

fn db(recs: &[Record]) -> Image {
    let mut img = Image::blank();
    iddb::write(&mut img, recs, Options { format: b'C', ..Default::default() }).unwrap_or_else(|e| die(&e));
    img
}

/// The blocks the database in `img` fills completely, by address (what the editor's cache keeps).
fn full_blocks(img: &Image) -> HashMap<usize, Vec<u8>> {
    let mut m = HashMap::new();
    for (s, e) in iddb::ranges(img.bytes()) {
        let mut a = s.div_ceil(BLOCK) * BLOCK;
        while a + BLOCK <= e {
            m.insert(a, img.view(a, BLOCK).to_vec());
            a += BLOCK;
        }
    }
    m
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (port, dir) = match &a[..] {
        [p, d, ..] => (p.as_str(), d.as_str()),
        _ => {
            eprintln!("usage: iddb_patch_test PORT BACKUP_DIR [RECORDS]\n       iddb_patch_test fake DIR");
            std::process::exit(2);
        }
    };
    let n: u32 = a.get(2).map_or(6000, |s| s.parse().expect("RECORDS"));
    if port == "fake" {
        let mut f = FakeRadio::new(Image::blank().bytes());
        f.serve_iddb = true;
        f.patch_blocks = true;
        f.features = "FM,DMR,CPS_FAST,IDDB_COMPACT".into();
        run(&mut Radio::new(f), dir, n);
    } else {
        let mut radio = rfcps_link::open(port).unwrap_or_else(|e| die(&e));
        radio.ping().unwrap_or_else(|e| die(&e));
        run(&mut radio, dir, n);
    }
}

fn run<P: Read + Write>(radio: &mut Radio<P>, dir: &str, n: u32) {
    let info = radio.checked_info().unwrap_or_else(|e| die(&e));
    println!("the radio lists patch blocks: {}", if info.patch_blocks { "yes" } else { "NO: every block will go plain" });
    let features = radio.features().unwrap_or_else(|e| die(&e));
    assert!(features.iter().any(|f| f == "IDDB_COMPACT"), "this radio does not read format C: stopping");
    let before = radio.iddb_lookup(0).unwrap_or_else(|e| die(&e));
    println!("before: format {:?}, {} records", char::from(before.format), before.records);

    let (ra, rb) = (records(n), refreshed(&records(n), n));
    let (img_a, img_b) = (db(&ra), db(&rb));
    println!("database A: {} records; B: {} records", ra.len(), rb.len());

    // 1. the backups: the codeplug, and the database blocks either image can touch
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let cp = radio.read_image(&mut |_, _| {}).unwrap_or_else(|e| die(&e));
    let cp_file = format!("{dir}/iddb-patch-test-{stamp}-codeplug.bin");
    std::fs::write(&cp_file, cp.bytes()).unwrap_or_else(|e| die(&e));
    println!("codeplug saved: {cp_file}");
    let mut blocks: Vec<usize> = Vec::new();
    for img in [&img_a, &img_b] {
        for (s, e) in iddb::ranges(img.bytes()) {
            blocks.extend((s / BLOCK * BLOCK..e).step_by(BLOCK));
        }
    }
    blocks.sort_unstable();
    blocks.dedup();
    let mut saved: Vec<(usize, Vec<u8>)> = Vec::new();
    for &a in &blocks {
        let d = match radio.codeplug_read_block(a as u32).unwrap_or_else(|e| die(&e)) {
            Block::Blank => vec![0xFF; BLOCK],
            Block::Data(d) => d,
        };
        saved.push((a, d));
    }
    let mut all = Vec::new();
    for (a, d) in &saved {
        all.extend_from_slice(&(*a as u32).to_le_bytes());
        all.extend_from_slice(d);
    }
    let blk_file = format!("{dir}/iddb-patch-test-{stamp}-blocks.bin");
    std::fs::write(&blk_file, &all).unwrap_or_else(|e| die(&e));
    println!("{} database blocks saved: {blk_file} ({} bytes: address u32 then 4096 bytes, repeated)", saved.len(), all.len());

    // 2. A, plain; 3. B, as patches of A's blocks. Whatever happens, the saved blocks go back.
    let result = (|| -> Result<(), String> {
        let t = Instant::now();
        let first = radio.write_iddb(&img_a, &mut |_, _| {}).map_err(|e| format!("write A: {e}"))?;
        println!("A: {} blocks, {} stream bytes, {} as patches, {:.1} s", first.blocks, first.stream_bytes, first.patched, t.elapsed().as_secs_f32());
        let known = full_blocks(&img_a);
        let jobs = radio.plan_iddb_jobs(&img_b, &known).map_err(|e| e.to_string())?;
        let (mut plain, mut patch, mut with_base) = (0, 0, 0);
        for j in &jobs {
            let p = lz4_flex::block::compress(&j.data).len();
            plain += p;
            match j.base.as_deref() {
                Some(b) => {
                    with_base += 1;
                    patch += lz4_flex::block::compress_with_dict(&j.data, b).len().min(p);
                }
                None => patch += p,
            }
        }
        println!("B plan: {} blocks, {with_base} with a known base; plain streams would total {plain} bytes, with patches {patch}", jobs.len());
        let t = Instant::now();
        let rep = radio.write_iddb_with(&img_b, &known, &mut |_, _| {}).map_err(|e| format!("write B: {e}"))?;
        println!("B: {} blocks, {} stream bytes, {} as patches, {:.1} s", rep.blocks, rep.stream_bytes, rep.patched, t.elapsed().as_secs_f32());
        let l = radio.iddb_lookup(0).map_err(|e| e.to_string())?;
        println!("the radio says format {:?}, {} records", char::from(l.format), l.records);
        if l.records as usize != rb.len() {
            return Err(format!("the radio's count {} is not B's {}", l.records, rb.len()));
        }
        let (mut checked, mut changed, mut removed) = (0, 0, 0);
        for r in rb.iter().step_by((rb.len() / 40).max(1)) {
            let l = radio.iddb_lookup(r.id).map_err(|e| e.to_string())?;
            if !l.found || l.text.trim() != iddb::clean(&r.text).trim() {
                return Err(format!("ID {} gave found {} {:?}, expected {:?}", r.id, l.found, l.text, r.text));
            }
            checked += 1;
        }
        let old: HashMap<u32, &str> = ra.iter().map(|r| (r.id, r.text.as_str())).collect();
        for r in rb.iter().filter(|r| old.get(&r.id).is_some_and(|t| *t != r.text)).take(10) {
            let l = radio.iddb_lookup(r.id).map_err(|e| e.to_string())?;
            if !l.found || l.text.trim() != iddb::clean(&r.text).trim() {
                return Err(format!("changed ID {} reads {:?}, expected {:?}", r.id, l.text, r.text));
            }
            changed += 1;
        }
        for r in ra.iter().enumerate().filter(|(i, _)| i % 150 == 77).take(10).map(|(_, r)| r) {
            if radio.iddb_lookup(r.id).map_err(|e| e.to_string())?.found {
                return Err(format!("removed ID {} is still found", r.id));
            }
            removed += 1;
        }
        println!("{checked} names, {changed} changed names and {removed} removed IDs agree with the radio's own lookup");
        Ok(())
    })();
    match &result {
        Ok(()) => println!("the test passed"),
        Err(e) => println!("FAILED: {e}"),
    }

    // 4. the saved blocks go back, and are checked
    let _ = radio.codeplug_abort(); // a session a failed write left open
    println!("restoring {} blocks…", saved.len());
    restore(radio, &saved, usize::from(info.data_per_write)).unwrap_or_else(|e| die(&e));
    let mut bad = 0;
    for (a, d) in &saved {
        let now = match radio.codeplug_read_block(*a as u32).unwrap_or_else(|e| die(&e)) {
            Block::Blank => vec![0xFF; BLOCK],
            Block::Data(x) => x,
        };
        if &now != d {
            bad += 1;
        }
    }
    let after = radio.iddb_lookup(0).unwrap_or_else(|e| die(&e));
    println!("after restore: {bad} blocks differ; the radio says format {:?}, {} records (before: {:?}, {})", char::from(after.format), after.records, char::from(before.format), before.records);
    let cp2 = radio.read_image(&mut |_, _| {}).unwrap_or_else(|e| die(&e));
    println!("codeplug blocks the editor reads: {}", if cp2.bytes()[..iddb::AREA1] == cp.bytes()[..iddb::AREA1] { "identical to before" } else { "DIFFER" });
    if bad > 0 || result.is_err() || after.records != before.records {
        std::process::exit(1);
    }
}

fn restore<P: Read + Write>(radio: &mut Radio<P>, saved: &[(usize, Vec<u8>)], per: usize) -> Result<(), rfcps_link::LinkError> {
    radio.codeplug_begin(false)?;
    for (a, d) in saved.iter().rev() {
        radio.codeplug_write_block(*a as u32, d, per)?;
    }
    radio.codeplug_commit(std::time::Duration::from_secs(20))
}

fn die(e: &dyn std::fmt::Display) -> ! {
    eprintln!("error: {e}");
    std::process::exit(1);
}
