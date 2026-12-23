// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Bringing codeplug data in from files and writing it out: CHIRP and CSV, and a stock DM-32UV backup. Each import
//! returns the lines to show the person (what came in, and what could not).

use rfcps_core::csv::{self, TableKind};
use rfcps_core::{chirp, chirp_img, qdmr, stock_dm32, stock_tyt, Codeplug};
use std::io::Read;
use std::path::Path;

pub fn import_chirp_file(cp: &mut Codeplug, path: &Path) -> Result<Vec<String>, String> {
    // a CHIRP image (.img) is the radio's memory and a footer; the CSV is text
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let r = if chirp_img::is_chirp_img(&bytes) {
        chirp_img::import_chirp_img(cp, &bytes, "CHIRP")?
    } else {
        chirp::import_chirp(cp, &csv::decode_text(&bytes), "CHIRP")?
    };
    let mut lines = vec![format!("Imported {} FM channel(s) in {} zone(s). The channels and zones that were here are replaced; contacts and settings are kept.", r.channels, r.zones)];
    lines.extend(r.notes.iter().map(|(n, c)| n.text(*c)));
    Ok(lines)
}

pub fn import_qdmr_file(cp: &mut Codeplug, path: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let r = qdmr::import_qdmr(cp, &text)?;
    let mut lines = vec![format!(
        "Imported {} channel(s), {} contact(s), {} RX group list(s) and {} zone(s) from the qdmr file. The tables that were here are replaced; the VFOs and the settings qdmr does not hold are kept.",
        r.channels, r.contacts, r.rx_lists, r.zones
    )];
    lines.extend(r.notes.iter().map(|(n, c)| n.text(*c)));
    Ok(lines)
}

pub fn export_qdmr_file(cp: &Codeplug, path: &Path) -> Result<Vec<String>, String> {
    let (text, notes) = qdmr::export_qdmr(cp);
    std::fs::write(path, text).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    let mut out = vec![format!("Wrote the qdmr codeplug to {}.", path.display())];
    out.extend(notes.iter().map(|(n, c)| n.text(*c)));
    Ok(out)
}

pub fn import_csv_files(
    cp: &mut Codeplug,
    paths: &[std::path::PathBuf],
) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    for p in paths {
        let text = csv::decode_text(
            &std::fs::read(p).map_err(|e| format!("Could not read {}: {e}", p.display()))?,
        );
        let name = p.file_name().map_or_else(
            || p.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        files.push((name, text));
    }
    let (results, skipped) = csv::import_all(cp, &files);
    if results.is_empty() {
        return Err("None of those files is a codeplug table (no table's columns match).".into());
    }
    let mut lines = Vec::new();
    for (name, r) in &results {
        lines.push(format!(
            "{name}: {} added, {} updated, {} removed.",
            r.added, r.updated, r.removed
        ));
        for p in r.problems.iter().take(8) {
            let at = if p.row == 0 {
                String::new()
            } else {
                format!("row {}", p.row)
            };
            lines.push(format!(
                "  {at} {}: {}{}",
                p.column,
                p.message,
                if p.skipped { " (row skipped)" } else { "" }
            ));
        }
        if r.problems.len() > 8 {
            lines.push(format!("  and {} more.", r.problems.len() - 8));
        }
        if !r.unknown.is_empty() {
            lines.push(format!("  Columns not used: {}.", r.unknown.join(", ")));
        }
    }
    for s in skipped {
        lines.push(format!("{s}: not a codeplug table, skipped."));
    }
    Ok(lines)
}

/// The data flash of a stock DM-32UV from a backup: a `.zip` from the web installer (its `data-memory.bin`) or the raw
/// file.
fn stock_flash(path: &Path) -> Result<Vec<u8>, String> {
    let is_zip = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if !is_zip {
        return std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()));
    }
    let f =
        std::fs::File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let mut z = zip::ZipArchive::new(f)
        .map_err(|e| format!("{} is not a zip file: {e}", path.display()))?;
    let mut entry = z.by_name("data-memory.bin").map_err(|_| {
        "That zip has no data-memory.bin: it is not a radio backup from the web installer."
            .to_string()
    })?;
    let mut data = Vec::new();
    entry
        .read_to_end(&mut data)
        .map_err(|e| format!("Could not read data-memory.bin: {e}"))?;
    Ok(data)
}

pub fn import_stock_file(cp: &mut Codeplug, path: &Path) -> Result<Vec<String>, String> {
    let data = stock_flash(path)?;
    if !stock_dm32::detect(&data) {
        return Err(
            "That is not a stock DM-32UV backup: no stock codeplug was found in it.".into(),
        );
    }
    let r = stock_dm32::import_stock(cp, &data)?;
    let mut lines = vec![format!(
        "Imported {} channel(s), {} contact(s), {} RX group list(s) and {} zone(s) from the stock codeplug. Everything that was here is replaced.",
        r.channels, r.contacts, r.rx_lists, r.zones
    )];
    lines.extend(r.notes.iter().map(|(n, c)| n.text(*c)));
    Ok(lines)
}

/// The biggest stock TYT-family file read: a whole 16 MB SPI flash dump fits with room to spare.
const MAX_STOCK_FILE: u64 = 64 * 1024 * 1024;

/// Imports a stock TYT-family codeplug: the radio's SPI flash (or the codeplug part of it), or an MD-380 `.rdt` file.
pub fn import_stock_tyt_file(cp: &mut Codeplug, path: &Path) -> Result<Vec<String>, String> {
    let len = std::fs::metadata(path)
        .map_err(|e| format!("Could not open {}: {e}", path.display()))?
        .len();
    if len > MAX_STOCK_FILE {
        return Err(format!("{} is too big to be a stock codeplug.", path.display()));
    }
    let data = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let Some(family) = stock_tyt::detect(&data) else {
        return Err("That is not a stock TYT-family codeplug: no stock channels were found in it.".into());
    };
    let r = stock_tyt::import_stock(cp, &data, family);
    let mut lines = vec![format!(
        "Imported {} channel(s), {} contact(s), {} RX group list(s) and {} zone(s) from the stock {} codeplug. Everything that was here is replaced.",
        r.channels, r.contacts, r.rx_lists, r.zones, family.name()
    )];
    lines.extend(r.notes.iter().map(|(n, c)| n.text(*c)));
    Ok(lines)
}

/// Writes every table as a CSV file into a new folder `name` in `parent`. The files have the same names in every export,
/// and choosing a folder asks nothing about the files in it, so a folder that is there already is refused.
pub fn export_csv_folder(cp: &Codeplug, parent: &Path, name: &str) -> Result<Vec<String>, String> {
    let dir = &parent.join(name);
    std::fs::create_dir(dir).map_err(|e| format!("Could not make the folder {}: {e}", dir.display()))?;
    let mut lines = Vec::new();
    for (name, text) in csv::export_all(cp) {
        let p = dir.join(name);
        std::fs::write(&p, text).map_err(|e| format!("Could not write {}: {e}", p.display()))?;
        lines.push(p.display().to_string());
    }
    let mut out = vec![format!(
        "Wrote {} CSV files to {}:",
        lines.len(),
        dir.display()
    )];
    out.extend(lines.into_iter().map(|l| format!("  {l}")));
    out.push(format!(
        "({})",
        [
            TableKind::Contacts,
            TableKind::RxLists,
            TableKind::Channels,
            TableKind::Zones
        ]
        .map(TableKind::name)
        .join(", ")
    ));
    Ok(out)
}

pub fn export_chirp_file(cp: &Codeplug, path: &Path) -> Result<Vec<String>, String> {
    let (text, dmr) = chirp::export_chirp(cp);
    std::fs::write(path, text).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    let mut out = vec![format!("Wrote the FM channels to {}.", path.display())];
    if dmr > 0 {
        out.push(chirp::Note::Dmr.text(dmr));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rfcps_core::Image;

    #[test]
    fn a_chirp_file_round_trips_through_the_files_api() {
        let dir = std::env::temp_dir().join(format!("rfcps-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cp = Codeplug::decode(&Image::blank());
        cp.channels.push(rfcps_core::records::Channel::new(
            1,
            146_520_000,
            146_520_000,
        ));
        let p = dir.join("c.csv");
        export_chirp_file(&cp, &p).unwrap();
        let mut back = Codeplug::decode(&Image::blank());
        let lines = import_chirp_file(&mut back, &p).unwrap();
        assert_eq!(back.channels.len(), 1);
        assert!(lines[0].starts_with("Imported 1 FM channel"));
        let out = dir.join("csv");
        std::fs::create_dir_all(&out).unwrap();
        // files of an earlier export in the chosen folder are left alone, and so is an export of the same name
        std::fs::write(out.join("channels.csv"), "mine").unwrap();
        export_csv_folder(&cp, &out, "a-csv").unwrap();
        assert_eq!(std::fs::read_to_string(out.join("channels.csv")).unwrap(), "mine");
        std::fs::write(out.join("a-csv/zones.csv"), "mine").unwrap();
        assert!(export_csv_folder(&cp, &out, "a-csv").unwrap_err().contains("a-csv"));
        assert_eq!(std::fs::read_to_string(out.join("a-csv/zones.csv")).unwrap(), "mine");
        let out = out.join("b-csv");
        export_csv_folder(&cp, out.parent().unwrap(), "b-csv").unwrap();
        let files: Vec<_> = [
            "channels.csv",
            "contacts.csv",
            "rx-group-lists.csv",
            "zones.csv",
        ]
        .iter()
        .map(|n| out.join(n))
        .collect();
        let mut again = Codeplug::decode(&Image::blank());
        import_csv_files(&mut again, &files).unwrap();
        assert_eq!(again.channels.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A spreadsheet saves a CSV in the system's code page: GBK on a Chinese system, Windows-1252 on a Western one.
    /// Such a file used to be refused as not UTF-8.
    #[test]
    fn a_chirp_file_saved_in_a_code_page_is_read() {
        let dir = std::env::temp_dir().join(format!("rfcps-cp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cp = Codeplug::decode(&Image::blank());
        let mut c = rfcps_core::records::Channel::new(1, 146_520_000, 146_520_000);
        c.name = "ZZ".into();
        cp.channels.push(c);
        let p = dir.join("c.csv");
        export_chirp_file(&cp, &p).unwrap();
        let utf8 = std::fs::read(&p).unwrap();
        let with = |name: &[u8]| {
            let at = utf8.windows(2).position(|w| w == b"ZZ").unwrap();
            [&utf8[..at], name, &utf8[at + 2..]].concat()
        };
        for (bytes, want) in [
            (with(&[0xD6, 0xD0, 0xBC, 0xCC]), "中继"), // GBK
            (with(&[b'C', b'a', b'f', 0xE9]), "Café"), // Windows-1252
        ] {
            std::fs::write(&p, bytes).unwrap();
            let mut back = Codeplug::decode(&Image::blank());
            import_chirp_file(&mut back, &p).unwrap();
            assert_eq!(back.channels[0].name, want);
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_chirp_image_is_imported_and_another_radios_is_refused() {
        let dir = std::env::temp_dir().join(format!("rfcps-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // a UV-5R image by the spec: memory (0xFF), one channel 146.520 MHz simplex named "SIMPLEX", then the footer
        let image = |model: &str| {
            let mut b = vec![0xFFu8; 0x194A];
            b[8..12].copy_from_slice(&[0x00, 0x20, 0x65, 0x14]);
            b[12..16].copy_from_slice(&[0x00, 0x20, 0x65, 0x14]);
            b[8 + 8..8 + 14].fill(0);
            b[8 + 15] = 0x44;
            b[0x1008..0x1008 + 7].copy_from_slice(b"SIMPLEX");
            b.extend_from_slice(&[0x63, 0x68, 0x69, 0x72, 0x70, 0xEE, 0x69, 0x6D, 0x67, 0x00, 0x01]);
            let json = format!(r#"{{"rclass":"BaofengUV5RGeneric","vendor":"Baofeng","model":"{model}"}}"#);
            // base64 of the JSON, written out here so the test needs no encoder
            const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            for c in json.as_bytes().chunks(3) {
                let n = c.iter().fold(0u32, |a, &x| (a << 8) | u32::from(x)) << (8 * (3 - c.len()));
                for i in 0..=c.len() {
                    b.push(T[((n >> (18 - 6 * i)) & 63) as usize]);
                }
            }
            b
        };
        let good = dir.join("radio.img");
        std::fs::write(&good, image("UV-5R")).unwrap();
        let mut cp = Codeplug::decode(&Image::blank());
        let lines = import_chirp_file(&mut cp, &good).unwrap();
        assert!(lines[0].starts_with("Imported 1 FM channel"), "{lines:?}");
        assert_eq!((cp.channels[0].name.as_str(), cp.channels[0].rx_hz), ("SIMPLEX", 146_520_000));
        let other = dir.join("other.img");
        std::fs::write(&other, image("UV-82")).unwrap();
        let err = import_chirp_file(&mut cp, &other).unwrap_err();
        assert!(err.contains("image for Baofeng UV-82"), "{err}");
        assert_eq!(cp.channels.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_stock_tyt_file_is_imported_and_another_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("rfcps-tyt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // an MD-380 image with one FM channel, built by hand from the spec: unused records as stock software leaves them
        let mut b = vec![0xFFu8; 0x40000];
        for i in 0..1000 {
            let a = 0x1EE00 + i * 64;
            b[a..a + 0x0F].fill(0);
            b[a] = 0x43;
            b[a + 0x20..a + 64].fill(0);
        }
        let a = 0x1EE00;
        b[a..a + 64].fill(0);
        b[a] = 1 | 0x60;
        b[a + 0x0F] = 0xFF;
        b[a + 0x10..a + 0x14].copy_from_slice(&[0x00, 0x00, 0x52, 0x14]); // 145.200 MHz
        b[a + 0x14..a + 0x18].copy_from_slice(&[0x00, 0x00, 0x52, 0x14]);
        for (i, c) in "Simplex".encode_utf16().enumerate() {
            b[a + 0x20 + 2 * i] = c as u8;
            b[a + 0x21 + 2 * i] = (c >> 8) as u8;
        }
        let good = dir.join("md380.bin");
        std::fs::write(&good, &b).unwrap();
        let mut cp = Codeplug::decode(&Image::blank());
        let lines = import_stock_tyt_file(&mut cp, &good).unwrap();
        assert!(lines[0].contains("1 channel(s)") && lines[0].contains("MD-380 family"), "{lines:?}");
        assert_eq!(cp.channels[0].name, "Simplex");
        assert_eq!(cp.channels[0].rx_hz, 145_200_000);
        // a file that is no stock codeplug is refused and changes nothing
        let blank = dir.join("blank.bin");
        std::fs::write(&blank, vec![0xFFu8; 0x1A0000]).unwrap();
        let before = cp.channels.len();
        let err = import_stock_tyt_file(&mut cp, &blank).unwrap_err();
        assert!(err.contains("not a stock TYT-family codeplug"), "{err}");
        assert_eq!(cp.channels.len(), before);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_missing_or_wrong_file_is_an_error_not_a_panic() {
        let mut cp = Codeplug::decode(&Image::blank());
        assert!(import_chirp_file(&mut cp, Path::new("/nonexistent/x.csv")).is_err());
        assert!(import_stock_file(&mut cp, Path::new("/nonexistent/x.zip")).is_err());
        assert!(import_stock_tyt_file(&mut cp, Path::new("/nonexistent/x.bin")).is_err());
    }

    #[test]
    fn a_qdmr_file_round_trips_through_the_files_api() {
        let dir = std::env::temp_dir().join(format!("rfcps-qdmr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cp = Codeplug::decode(&Image::blank());
        cp.channels.push(rfcps_core::records::Channel::new(1, 146_520_000, 146_520_000));
        let f = dir.join("c.yaml");
        let out = export_qdmr_file(&cp, &f).unwrap();
        assert!(out[0].contains("c.yaml"));
        let mut again = Codeplug::decode(&Image::blank());
        let lines = import_qdmr_file(&mut again, &f).unwrap();
        assert!(lines[0].contains("1 channel(s)"), "{lines:?}");
        assert_eq!(again.channels[0].rx_hz, 146_520_000);
        std::fs::write(dir.join("bad.yaml"), "a: [1\n").unwrap();
        assert!(import_qdmr_file(&mut again, &dir.join("bad.yaml")).is_err());
        assert!(import_qdmr_file(&mut again, &dir.join("missing.yaml")).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
