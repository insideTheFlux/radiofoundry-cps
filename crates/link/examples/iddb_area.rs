// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! `iddb_area PORT snapshot FILE` saves every block of the ID database area (both parts, up to the image end);
//! `iddb_area PORT restore FILE` writes back each block that differs from the file, header's block last, and checks them.
//! For undoing a test that used the editor itself on a real radio. Nothing transmits.

use rfcps_core::iddb;
use rfcps_link::Block;

const BLOCK: usize = 4096;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [port, cmd, file] = &a[..] else {
        eprintln!("usage: iddb_area PORT snapshot|restore FILE");
        std::process::exit(2);
    };
    let mut radio = rfcps_link::open(port).unwrap_or_else(|e| die(&e));
    radio.ping().unwrap_or_else(|e| die(&e));
    let info = radio.checked_info().unwrap_or_else(|e| die(&e));
    let end = info.image_end as usize;
    let addrs: Vec<usize> = (iddb::AREA1..iddb::AREA1 + iddb::AREA1_SIZE).step_by(BLOCK).chain((iddb::AREA2..end).step_by(BLOCK)).collect();
    let read = |radio: &mut rfcps_link::Radio<_>, a: usize| match radio.codeplug_read_block(a as u32).unwrap_or_else(|e| die(&e)) {
        Block::Blank => vec![0xFF; BLOCK],
        Block::Data(d) => d,
    };
    if cmd == "snapshot" {
        let mut all = Vec::new();
        for &a in &addrs {
            all.extend_from_slice(&read(&mut radio, a));
        }
        std::fs::write(file, &all).unwrap_or_else(|e| die(&e));
        println!("{} blocks saved: {file} ({} bytes)", addrs.len(), all.len());
    } else {
        let saved = std::fs::read(file).unwrap_or_else(|e| die(&e));
        assert_eq!(saved.len(), addrs.len() * BLOCK, "the file is not this radio's area");
        let mut diff = Vec::new();
        for (i, &a) in addrs.iter().enumerate() {
            if read(&mut radio, a) != saved[i * BLOCK..(i + 1) * BLOCK] {
                diff.push(i);
            }
        }
        println!("{} of {} blocks differ", diff.len(), addrs.len());
        if !diff.is_empty() {
            let _ = radio.codeplug_abort();
            radio.codeplug_begin(false).unwrap_or_else(|e| die(&e));
            for &i in diff.iter().rev() {
                radio.codeplug_write_block(addrs[i] as u32, &saved[i * BLOCK..(i + 1) * BLOCK], usize::from(info.data_per_write)).unwrap_or_else(|e| die(&e));
            }
            radio.codeplug_commit(std::time::Duration::from_secs(20)).unwrap_or_else(|e| die(&e));
        }
        let mut bad = 0;
        for (i, &a) in addrs.iter().enumerate() {
            if read(&mut radio, a) != saved[i * BLOCK..(i + 1) * BLOCK] {
                bad += 1;
            }
        }
        println!("after restore: {bad} blocks differ");
        if bad > 0 {
            std::process::exit(1);
        }
    }
}

fn die(e: &dyn std::fmt::Display) -> ! {
    eprintln!("error: {e}");
    std::process::exit(1);
}
