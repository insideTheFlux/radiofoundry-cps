// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! `patch_test PORT BACKUP_DIR rename|restore [BACKUP.bin]` is a WRITE test of patch blocks (cps-fast.md 3.7) on a
//! connected radio, in two steps the owner watches:
//!
//! - `rename`: saves the radio's codeplug, then renames one existing channel by one character, in one write. It says
//!   whether the radio lists patch blocks, which blocks go, how long each stream is as a patch and plain, and how many went
//!   as patches; it reads the radio back and checks that only that name changed.
//! - `restore BACKUP.bin`: writes the saved codeplug back (the same way) and checks the radio holds it again.
//!
//! `patch_test fake DIR rehearse` runs both on a software radio. Nothing here transmits. Run it on a radio only with the
//! owner's go-ahead and a backup that has been looked at.

use rfcps_core::records::{blank_channel, decode_channel};
use rfcps_core::fields::put_freq;
use rfcps_core::{Codeplug, Image};
use rfcps_link::{fake::FakeRadio, Radio};
use std::io::{Read, Write};
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (port, dir, step) = match &a[..] {
        [p, d, s, ..] if ["rename", "restore", "rehearse"].contains(&s.as_str()) => (p, Path::new(d), s.as_str()),
        _ => {
            eprintln!("usage: patch_test PORT BACKUP_DIR rename|restore [BACKUP.bin]\n       patch_test fake DIR rehearse");
            std::process::exit(2);
        }
    };
    if step == "rehearse" {
        // a made-up codeplug with a few channels, on a software radio that takes patches
        let mut cp = Codeplug::decode(&Image::blank());
        for n in 1..=6u16 {
            let mut b = blank_channel();
            put_freq(&mut b, 0x10, 146_000_000 + u64::from(n) * 10_000);
            put_freq(&mut b, 0x14, 146_000_000 + u64::from(n) * 10_000);
            let mut c = decode_channel(n, &b).unwrap();
            c.name = format!("Channel {n}");
            cp.channels.push(c);
        }
        let image = cp.encode(&Image::blank());
        let mut f = FakeRadio::new(image.bytes());
        f.patch_blocks = true;
        let mut radio = Radio::new(f);
        let backup = dir.join("rehearsal-before.bin");
        std::fs::write(&backup, image.bytes()).unwrap();
        for s in ["rename", "restore"] {
            println!("--- {s}");
            run(&mut radio, dir, s, Some(backup.display().to_string()));
        }
        return;
    }
    let mut radio = rfcps_link::open(port).unwrap_or_else(|e| die(&e));
    radio.ping().unwrap_or_else(|e| die(&e));
    run(&mut radio, dir, step, a.get(3).cloned());
}

fn run<P: Read + Write>(radio: &mut Radio<P>, dir: &Path, step: &str, backup_file: Option<String>) {
    let info = radio.checked_info().unwrap_or_else(|e| die(&e));
    println!("the radio lists patch blocks: {}", if info.patch_blocks { "yes" } else { "NO (blocks will go plain)" });
    let base = radio.read_image(&mut |_, _| {}).unwrap_or_else(|e| die(&e));
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut cp = Codeplug::decode(&base);

    let (edited, renamed): (Image, Option<(u16, String)>) = if step == "rename" {
        let backup = dir.join(format!("patch-test-before-{secs}.bin"));
        std::fs::write(&backup, base.bytes()).unwrap_or_else(|e| die(&e));
        println!("backup of the radio's codeplug: {}", backup.display());
        let Some(c) = cp.channels.iter_mut().find(|c| !c.name.is_empty()) else { die(&"the radio holds no named channel to rename") };
        let old = c.name.clone();
        // one character: a tilde at the end, or in place of the last character when the name is full
        if old.chars().count() < 16 {
            c.name.push('~');
        } else {
            c.name = old.chars().take(15).chain(std::iter::once('~')).collect();
        }
        println!("renaming channel {}: \"{}\" -> \"{}\"", c.number, old, c.name);
        let n = (c.number, c.name.clone());
        (cp.encode(&base), Some(n))
    } else {
        let Some(file) = backup_file else { die(&"restore needs the backup file") };
        println!("restoring {file}");
        (Image::from_bytes(&std::fs::read(&file).unwrap_or_else(|e| die(&e))), None)
    };

    // what each block would cost, patch against plain (the plan is read only)
    let to_send = radio.image_for_write(&base, &edited).unwrap_or_else(|e| die(&e));
    let jobs = radio.plan_write_jobs(&to_send, Some(&base)).unwrap_or_else(|e| die(&e));
    for j in &jobs {
        let plain = lz4_flex::block::compress(&j.data).len();
        let patch = j.base.as_deref().map(|b| lz4_flex::block::compress_with_dict(&j.data, b).len());
        println!("  block {:#x}: plain stream {plain} bytes, patch {}", j.addr, patch.map_or("not possible (base unknown)".to_string(), |p| format!("{p} bytes")));
    }
    if jobs.is_empty() {
        println!("nothing to write");
        return;
    }
    let report = radio.write_image(&base, &edited, &mut |d, t| println!("  block {d}/{t}")).unwrap_or_else(|e| die(&e));
    println!("wrote {} block(s), {} as patches, {} stream bytes; read back and verified", report.blocks, report.patched, report.stream_bytes);

    let now = radio.read_image(&mut |_, _| {}).unwrap_or_else(|e| die(&e));
    let after = Codeplug::decode(&now);
    if let Some((n, name)) = renamed {
        let ok = after.channels.iter().any(|c| c.number == n && c.name == name);
        let differ = (0x80..0xB000).filter(|i| !(0x7590..0x75C8).contains(i)).filter(|i| !(0xE000..0xF000).contains(i)).filter(|&i| now.bytes()[i] != base.bytes()[i]).count();
        println!("the new name is on the radio: {ok}; bytes of the EEPROM regions that differ from before: {differ}");
        if !ok {
            std::process::exit(1);
        }
    } else {
        let eeprom = (0x80..0xB000).filter(|i| !(0x7590..0x75C8).contains(i)).filter(|i| !(0xE000..0xF000).contains(i)).filter(|&i| now.bytes()[i] != edited.bytes()[i]).count();
        let flash = (0x20000..0xB0000).filter(|&i| now.bytes()[i] != edited.bytes()[i]).count();
        println!("bytes that differ from the backup: EEPROM regions {eeprom} (VFO A and the settings area aside), flash regions {flash}");
        if eeprom + flash != 0 {
            std::process::exit(1);
        }
    }
}

fn die(e: &dyn std::fmt::Display) -> ! {
    eprintln!("error: {e}");
    std::process::exit(1);
}
