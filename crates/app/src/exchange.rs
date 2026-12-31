// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Bringing codeplug data in from files and writing it out: a codeplug file, a radio's backup, CHIRP and CSV, and a stock
//! DM-32UV backup. Each import returns the lines to show the person (what came in, and what could not).

use crate::backup::{self, Chip};
use crate::notice::{many, Told};
use rfcps_core::csv::{self, TableKind};
use rfcps_core::g77;
use rfcps_core::detect::{self, Layout, Refused};
use rfcps_core::kv::Secrets;
use rfcps_core::{chirp, chirp_img, qdmr, stock_dm32, stock_tyt, Codeplug, Image};
use std::io::{Cursor, Read, Write};
use std::path::Path;

/// A file opened as the codeplug: its image, the line for the status bar, and a window's title and content when there is
/// something the person should know.
pub struct Opened {
    pub image: Image,
    pub status: String,
    pub notice: Option<(String, Told)>,
}

/// The counts of an import, under the names of the tabs.
fn counts(channels: usize, contacts: usize, rx_lists: usize, zones: usize) -> Vec<(usize, &'static str)> {
    vec![(channels, "Channels"), (contacts, "Contacts"), (rx_lists, "RX Group Lists"), (zones, "Zones")]
}

/// A file's name, with what it is.
fn named(path: &Path, what: &str) -> String {
    format!("{} ({what})", path.file_name().unwrap_or(path.as_os_str()).to_string_lossy())
}

/// Opens the codeplug in a file: a saved one, a copy of a radio's memory, or a radio's backup. One in RadioFoundry's layout as
/// it is, a stock one converted. Any other file is an error with what it is, a line for each thing to know.
pub fn open_file(path: &Path) -> Result<Opened, String> {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    // said before the path, whose end the bottom bar may not have room for
    let (found, of) = if backup::is_zip(path) {
        let b = backup::read(path)?;
        let found = match &b.chip {
            Chip::Copy { bytes, spi } => detect::open_backup(bytes, &b.board, *spi, b.rfoundry),
            Chip::None => Err(Refused::NoCodeplug),
            Chip::Nand => return Err(format!("{name} is the backup of a radio that keeps its codeplug in NAND memory, and a copy of that can't be opened.\nUse Read from radio to edit the radio's codeplug.")),
        };
        (found, if b.radio.is_empty() { " a backup".into() } else { format!(" a backup ({})", b.radio) })
    } else {
        let bytes = read_limited(path, "codeplug")?;
        let found = detect::open(&bytes);
        // by its name, a file that says more than "not a codeplug" when it can't be read
        if found.is_err() && name.to_ascii_lowercase().ends_with(".g77") {
            let g77::Bad(at) = g77::import(&mut Codeplug::decode(&rfcps_core::Image::blank()), &bytes).err().unwrap_or_else(|| g77::Bad(String::new()));
            return Err(format!("{name} is not a .g77 codeplug this editor can read ({at}).\nThe file may be damaged, or saved by a program this editor doesn't know. If the CPS that saved it still opens it, please report it."));
        }
        (found, String::new())
    };
    match found {
        Ok(detect::Opened::Codeplug { image, ids_left_out }) => {
            let cp = Codeplug::decode(&image);
            let empty = cp.channels.is_empty() && cp.zones.is_empty() && cp.contacts.is_empty();
            let said = format!("{name} holds no channels, zones or contacts. If you expected some, it may not be a codeplug file. Writing it to a radio would empty the radio's codeplug.");
            Ok(Opened {
                image,
                status: match (of.as_str(), ids_left_out) {
                    ("", false) => format!("Opened {}.", path.display()),
                    (_, false) => format!("Opened{of}: {}.", path.display()),
                    (_, true) => format!("Opened{of} without the DMR ID database, of which it has only a part: {}.", path.display()),
                },
                notice: empty.then(|| ("This codeplug is empty".to_string(), said.into())),
            })
        }
        Ok(detect::Opened::Converted(image, layout, r)) => {
            let radio = match layout {
                Layout::Tyt(family) => format!("TYT {}", family.name()),
                _ => "DM-32UV".to_string(),
            };
            let told = Told {
                file: named(path, &radio),
                counts: counts(r.channels, r.contacts, r.rx_lists, r.zones),
                notes: r.notes.iter().map(|(n, c)| n.text(*c)).collect(),
                lines: vec!["Check the channels before you write them to a radio.".into()],
            };
            Ok(Opened {
                image,
                status: format!("Opened and converted{of}{} {}.", if of.is_empty() { "" } else { ":" }, path.display()),
                notice: Some(("Stock codeplug converted".to_string(), told)),
            })
        }
        Ok(detect::Opened::G77(image, r)) => {
            let told = Told {
                file: named(path, "OpenGD77 CPS"),
                counts: counts(r.channels, r.contacts, r.rx_lists, r.zones),
                notes: r.notes.iter().map(|(n, c)| n.text(*c)).collect(),
                lines: vec!["Check the channels before you write them to a radio.".into()],
            };
            Ok(Opened { image, status: format!("Opened and converted {}.", path.display()), notice: Some(("OpenGD77 codeplug converted".to_string(), told)) })
        }
        Err(Refused::Firmware) => Err(format!("{name} is a firmware file, not a codeplug.")),
        Err(Refused::TytRdt) => Err(format!("{name} is a file of TYT's own CPS (.rdt) for the MD-UV380 family, which this editor can't read. Convert it with qdmr (dmrconf decode --manufacturer --radio dm1701 FILE.rdt FILE.yaml), then import the YAML file.")),
        Err(Refused::Blank) => Err(format!("{name} holds no codeplug: nothing is stored in it.")),
        Err(Refused::NoCodeplug) => Err(format!("{name} is a radio's backup without a codeplug. It may hold only the firmware or the calibration, or the radio had no codeplug yet.\nUse Read from radio to edit what the radio has now.")),
        Err(Refused::Unknown) if !of.is_empty() => Err(format!("{name} is a radio's backup, but the codeplug in it can't be read. It is damaged, or other firmware's.")),
        Err(Refused::Unknown) => Err(format!("{name} is not a codeplug this editor can read.\nIt opens RadioFoundry codeplugs, the web installer's radio backups (.zip), and stock codeplugs of the DM-32UV and of the TYT MD-380 and MD-UV380 families, and codeplugs of the OpenGD77 CPS (.g77).\nCSV, CHIRP and qdmr files go through Import.")),
    }
}

pub fn import_chirp_file(cp: &mut Codeplug, path: &Path) -> Result<Told, String> {
    // a CHIRP image (.img) is the radio's memory and a footer; the CSV is text
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let r = if chirp_img::is_chirp_img(&bytes) {
        chirp_img::import_chirp_img(cp, &bytes, "CHIRP")?
    } else {
        chirp::import_chirp(cp, &csv::decode_text(&bytes), "CHIRP")?
    };
    Ok(Told {
        file: named(path, "CHIRP, FM channels"),
        counts: vec![(r.channels, "Channels"), (r.zones, "Zones")],
        notes: r.notes.iter().map(|(n, c)| n.text(*c)).collect(),
        lines: vec!["The channels and zones that were here are replaced.".into(), "Contacts and settings are kept.".into()],
    })
}

pub fn import_qdmr_file(cp: &mut Codeplug, path: &Path) -> Result<Told, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let r = qdmr::import_qdmr(cp, &text)?;
    Ok(Told {
        file: named(path, "qdmr"),
        counts: counts(r.channels, r.contacts, r.rx_lists, r.zones),
        notes: r.notes.iter().map(|(n, c)| n.text(*c)).collect(),
        lines: vec!["The tables that were here are replaced.".into(), "The VFOs and the settings a qdmr file does not hold are kept.".into()],
    })
}

pub fn export_qdmr_file(cp: &Codeplug, path: &Path) -> Result<Told, String> {
    let (text, notes) = qdmr::export_qdmr(cp);
    crate::files::save(path, text.as_bytes()).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(Told {
        notes: notes.iter().map(|(n, c)| n.text(*c)).collect(),
        ..format!("Wrote the qdmr codeplug to {}.", path.display()).into()
    })
}

pub fn import_csv_files(
    cp: &mut Codeplug,
    paths: &[std::path::PathBuf],
) -> Result<Told, String> {
    let mut files = Vec::new();
    for p in paths {
        let bytes = std::fs::read(p).map_err(|e| format!("Could not read {}: {e}", p.display()))?;
        if bytes.starts_with(b"PK\x03\x04") {
            files.extend(csv_files_in_zip(&bytes).map_err(|e| format!("{}: {e}", p.display()))?);
            continue;
        }
        let name = p.file_name().map_or_else(
            || p.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        files.push((name, csv::decode_text(&bytes)));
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
    Ok(lines.into())
}

/// The biggest CSV file read out of a `.zip`: a full table is a few hundred KB.
const MAX_CSV: u64 = 16 * 1024 * 1024;

/// The CSV files in a `.zip` (all tables, as this editor or the web editor saves them), by name without their folder.
fn csv_files_in_zip(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a zip file: {e}"))?;
    let mut files = Vec::new();
    for i in 0..z.len() {
        let entry = z.by_index(i).map_err(|e| format!("could not be read: {e}"))?;
        let full = entry.name().map_err(|e| format!("could not be read: {e}"))?.into_owned();
        let name = full.rsplit(['/', '\\']).next().unwrap_or_default().to_string();
        // a Mac's zip has a "._" companion of each file, which is no table
        if !name.to_ascii_lowercase().ends_with(".csv") || name.starts_with("._") {
            continue;
        }
        let mut data = Vec::new();
        entry.take(MAX_CSV + 1).read_to_end(&mut data).map_err(|e| format!("could not read {name}: {e}"))?;
        if data.len() as u64 > MAX_CSV {
            return Err(format!("{name} is too big to be a codeplug table."));
        }
        files.push((name, csv::decode_text(&data)));
    }
    if files.is_empty() {
        return Err("there are no CSV files in it. A radio's backup from the web installer opens with Open image.".into());
    }
    Ok(files)
}

/// The memory of a DM-32UV: from the web installer's backup, or the copy itself.
fn stock_flash(path: &Path) -> Result<Vec<u8>, String> {
    if !backup::is_zip(path) {
        return read_limited(path, "backup");
    }
    match backup::read(path)?.chip {
        Chip::Copy { bytes, .. } => Ok(bytes),
        _ => Err("That backup has no copy of the memory a DM-32UV keeps its codeplug in.".into()),
    }
}

/// What an import of a stock codeplug says.
fn stock_told(path: &Path, radio: &str, r: &stock_dm32::Report) -> Told {
    Told {
        file: named(path, radio),
        counts: counts(r.channels, r.contacts, r.rx_lists, r.zones),
        notes: r.notes.iter().map(|(n, c)| n.text(*c)).collect(),
        lines: vec!["Everything that was here is replaced.".into(), "Check the channels before you write them to a radio.".into()],
    }
}

pub fn import_stock_file(cp: &mut Codeplug, path: &Path) -> Result<Told, String> {
    let data = stock_flash(path)?;
    if !stock_dm32::detect(&data) {
        return Err(
            "That is not a stock DM-32UV backup: no stock codeplug was found in it.".into(),
        );
    }
    let r = stock_dm32::import_stock(cp, &data)?;
    let mut told = stock_told(path, "DM-32UV", &r);
    if matches!(detect::open(&data), Ok(detect::Opened::Codeplug { .. })) {
        told.lines.insert(0, "This is the radio's old stock codeplug. The file has its RadioFoundry codeplug too: Open image opens that one.".into());
    }
    Ok(told)
}

/// The biggest codeplug file read: a dump of a radio's whole 16 MB flash fits with room to spare.
const MAX_FILE: u64 = 64 * 1024 * 1024;

fn read_limited(path: &Path, what: &str) -> Result<Vec<u8>, String> {
    let len = std::fs::metadata(path)
        .map_err(|e| format!("Could not open {}: {e}", path.display()))?
        .len();
    if len > MAX_FILE {
        return Err(format!("{} is too big to be a {what}.", path.display()));
    }
    std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))
}

/// Imports a stock TYT-family codeplug: the radio's SPI flash (or the codeplug part of it), or an MD-380 `.rdt` file.
pub fn import_stock_tyt_file(cp: &mut Codeplug, path: &Path) -> Result<Told, String> {
    let data = read_limited(path, "stock codeplug")?;
    let Some(family) = stock_tyt::detect(&data) else {
        return Err("That is not a stock TYT-family codeplug: no stock channels were found in it.".into());
    };
    let r = stock_tyt::import_stock(cp, &data, family);
    Ok(stock_told(path, &format!("TYT {}", family.name()), &r))
}

/// What a CSV file doesn't hold of these channels: those of another mode go into it as receive-only DMR channels. Back in this
/// codeplug they keep their mode; in another one that is all they are.
fn csv_lacks(cp: &Codeplug) -> Vec<String> {
    let of: Vec<u8> = cp.channels.iter().filter_map(|c| c.tagged.as_ref()).map(|t| t.kind).collect();
    if of.is_empty() {
        return Vec::new();
    }
    let mut kinds = of.clone();
    kinds.sort_unstable();
    kinds.dedup();
    let names: Vec<&str> = kinds.iter().map(|k| rfcps_core::modes::kind_name(*k)).collect();
    vec![format!(
        "{} of another mode ({}): a CSV file can't hold their settings.\nIn another codeplug they would be receive-only DMR channels. Save the codeplug too, to keep them.",
        many(of.len(), "channel"),
        names.join(", ")
    )]
}

/// Writes every table as a CSV file into a new folder `name` in `parent`. The files have the same names in every export,
/// and choosing a folder asks nothing about the files in it, so a folder that is there already is refused.
pub fn export_csv_folder(cp: &Codeplug, parent: &Path, name: &str) -> Result<Told, String> {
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
    Ok(Told { notes: csv_lacks(cp), ..out.into() })
}

/// Writes `codeplug.bin` for a radio in USB network mode, and says how to send it.
pub fn export_tftp_file(img: &rfcps_core::Image, keys: bool, end: usize, path: &Path) -> Result<Told, String> {
    let mut img = img.clone();
    let secrets = rfcps_core::kv::secrets(img.bytes());
    rfcps_core::kv::for_file(img.bytes_mut(), keys);
    let (file, dropped) = rfcps_core::iddb::tftp_file(&img, end);
    crate::files::save(path, &file).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    let mut out = vec![format!("Wrote {}.", path.display())];
    match secrets {
        Secrets::Keys(1) if !keys => out.push("Its secret key is left out.".into()),
        Secrets::Keys(n) if !keys => out.push(format!("Its {n} secret keys are left out.")),
        Secrets::Unread if !keys => out.push("Its settings area, which this editor can't read, is left out.".into()),
        _ => {}
    }
    if rfcps_core::iddb::read_header(img.bytes()).is_some() {
        out.push("The DMR ID database is in it.".into());
    }
    if dropped > 0 {
        out.push(format!("{} of the DMR ID database did not fit the radio and {} left out.", many(dropped, "name"), if dropped == 1 { "is" } else { "are" }));
    }
    out.push("Put the radio in USB network mode and send the file with curl, which tells the radio the file's size (it needs that to take the DMR ID database):".into());
    out.push("  curl -T codeplug.bin tftp://<radio address>/codeplug.bin".into());
    out.push("This editor makes no backup of the radio when you send a file this way. Read the radio first if you want one.".into());
    Ok(out.into())
}

/// Writes one table as a CSV file.
pub fn export_csv_table(cp: &Codeplug, table: TableKind, path: &Path) -> Result<Told, String> {
    crate::files::save(path, csv::export_table(cp, table).as_bytes()).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    let notes = if table == TableKind::Channels { csv_lacks(cp) } else { Vec::new() };
    Ok(Told { notes, ..format!("Wrote the table {} to {}.", table.name(), path.display()).into() })
}

/// Writes every table as a CSV file into one `.zip`, as the web editor's "All Tables as CSV".
pub fn export_csv_zip(cp: &Codeplug, path: &Path) -> Result<Told, String> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut names = Vec::new();
    let made = (|| {
        for (name, text) in csv::export_all(cp) {
            z.start_file(name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated))?;
            z.write_all(text.as_bytes())?;
            names.push(name);
        }
        Ok::<_, zip::result::ZipError>(z.finish()?.into_inner())
    })();
    let bytes = made.map_err(|e| format!("Could not make the zip file: {e}"))?;
    crate::files::save(path, &bytes).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(Told { notes: csv_lacks(cp), ..vec![format!("Wrote {} CSV files to {}:", names.len(), path.display()), format!("  {}", names.join(", "))].into() })
}

/// The codeplug in a file to merge: one that opens, a qdmr codeplug, or a CHIRP list. A qdmr file can hold only a part of one.
pub fn codeplug_in(path: &Path) -> Result<Codeplug, String> {
    let ext = path.extension().map_or_else(String::new, |e| e.to_string_lossy().to_ascii_lowercase());
    let mut cp = Codeplug::decode(&rfcps_core::Image::blank());
    match ext.as_str() {
        "yaml" | "yml" => import_qdmr_file(&mut cp, path).map(|_| cp),
        "csv" | "img" => import_chirp_file(&mut cp, path).map(|_| cp),
        _ => open_file(path).map(|f| Codeplug::decode(&f.image)),
    }
}

/// Writes the sheet to print: an HTML page for the browser.
pub fn export_sheet(cp: &Codeplug, date: &str, path: &Path) -> Result<Told, String> {
    crate::files::save(path, rfcps_core::sheet::html(cp, date).as_bytes()).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(vec![
        format!("Wrote the sheet to {}.", path.display()),
        "It opens in your browser. Print it there, or save it as a PDF.".into(),
        "It has no encryption keys and no DMR ID.".into(),
    ]
    .into())
}

pub fn export_chirp_file(cp: &Codeplug, path: &Path) -> Result<Told, String> {
    let (text, dmr) = chirp::export_chirp(cp);
    crate::files::save(path, text.as_bytes()).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(Told {
        notes: if dmr > 0 { vec![chirp::Note::Dmr.text(dmr)] } else { Vec::new() },
        ..format!("Wrote the FM channels to {}.", path.display()).into()
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An MD-380's stock codeplug with one FM channel, built by hand from the spec: unused records as stock software
    /// leaves them.
    pub(crate) fn stock_md380() -> Vec<u8> {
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
        b
    }

    #[test]
    fn a_file_is_opened_for_what_it_is() {
        let dir = std::env::temp_dir().join(format!("rfcps-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let open = |name: &str, bytes: &[u8]| {
            std::fs::write(dir.join(name), bytes).unwrap();
            open_file(&dir.join(name))
        };
        let mut cp = Codeplug::decode(&Image::blank());
        cp.channels.push(rfcps_core::records::Channel::new(1, 146_520_000, 146_520_000));
        let img = cp.encode(&Image::blank());
        let f = open("mine.bin", img.bytes()).unwrap();
        assert!(f.notice.is_none() && f.status.starts_with("Opened ") && f.image.bytes() == img.bytes());

        let (title, told) = open("blank.bin", Image::blank().bytes()).unwrap().notice.unwrap();
        assert_eq!(title, "This codeplug is empty");
        assert!(told.lines[0].starts_with("blank.bin holds no channels, zones or contacts."), "{told:?}");

        let f = open("radio.bin", &stock_md380()).unwrap();
        assert_eq!(Codeplug::decode(&f.image).channels[0].name, "Simplex");
        let (title, told) = f.notice.unwrap();
        assert_eq!((title.as_str(), told.file.as_str()), ("Stock codeplug converted", "radio.bin (TYT MD-380 family)"));
        assert_eq!(told.counts, [(1, "Channels"), (0, "Contacts"), (0, "RX Group Lists"), (0, "Zones")]);
        assert_eq!(told.short(), "radio.bin (TYT MD-380 family): 1 channels, 0 contacts, 0 rx group lists, 0 zones");

        let refused = |name: &str, bytes: &[u8]| open(name, bytes).err().unwrap();
        let mut firmware = vec![0x5A; 900_000];
        firmware[..14].copy_from_slice(b"OutSecurityBin");
        assert_eq!(refused("update.bin", &firmware), "update.bin is a firmware file, not a codeplug.");
        assert!(refused("cps.rdt", &vec![0; 852_533]).contains("qdmr"));
        assert!(refused("notes.bin", b"146.520 is the calling frequency").starts_with("notes.bin is not a codeplug"));
        assert!(refused("cut.bin", &img.bytes()[..700_000]).starts_with("cut.bin is not a codeplug"));
        let big = dir.join("big.bin");
        std::fs::File::create(&big).unwrap().set_len(MAX_FILE + 1).unwrap();
        assert!(open_file(&big).err().unwrap().contains("too big"));
        assert!(open_file(Path::new("/nonexistent/x.bin")).err().unwrap().contains("Could not open"));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A stock DM-32UV's memory with channels "Stock 1" to "Stock 4", built by hand from the spec.
    fn stock_dm32_memory(size: usize) -> Vec<u8> {
        let mut b = vec![0xFF; size];
        b[0x5FFF] = 0x12;
        b[0x5000..0x5002].copy_from_slice(&[4, 0]);
        for i in 0..4 {
            let r = &mut b[0x5010 + i * 0x30..][..0x30];
            r.fill(0);
            r[..7].copy_from_slice(format!("Stock {}", i + 1).as_bytes());
            for f in [0x10, 0x14] {
                r[f..f + 4].copy_from_slice(&[0x00, 0x50 + i as u8, 0x52, 0x14]);
            }
        }
        b
    }

    fn codeplug(names: &[&str]) -> Image {
        let mut cp = Codeplug::decode(&Image::blank());
        for (i, name) in names.iter().enumerate() {
            let mut c = rfcps_core::records::Channel::new(i as u16 + 1, 146_520_000, 146_520_000);
            c.name = (*name).into();
            cp.channels.push(c);
        }
        cp.encode(&Image::blank())
    }

    /// A DM-32UV that runs RadioFoundry still has the codeplug of its stock firmware: a copy of its memory and a backup open as
    /// the one the radio uses, and Import says that it brings the other.
    #[test]
    fn a_radios_backup_opens_as_the_codeplug_it_uses() {
        use crate::backup::tests::backup_of;
        let dir = std::env::temp_dir().join(format!("rfcps-openbackup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, bytes: &[u8]| {
            std::fs::write(dir.join(name), bytes).unwrap();
            dir.join(name)
        };
        let names = |o: &Opened| Codeplug::decode(&o.image).channels.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        let mut memory = stock_dm32_memory(0x90_0000);
        let stock = memory.clone();
        memory[0x70_0000..0x70_0000 + 0x12_0000].copy_from_slice(codeplug(&["Now 1", "Now 2"]).bytes());

        let dump = file("memory.bin", &memory);
        let o = open_file(&dump).unwrap();
        assert_eq!((names(&o), o.status, o.notice.is_none()), (vec!["Now 1".to_string(), "Now 2".into()], format!("Opened {}.", dump.display()), true));
        let zip = file("radio.zip", &backup_of("", "dm32", "rfoundry", "spi-flash", &memory));
        let o = open_file(&zip).unwrap();
        assert_eq!((names(&o).len(), o.status, o.notice.is_none()), (2, format!("Opened a backup (Made-up dm32): {}.", zip.display()), true));
        for p in [&dump, &zip] {
            let mut cp = Codeplug::decode(&Image::blank());
            let told = import_stock_file(&mut cp, p).unwrap();
            assert_eq!((cp.channels.len(), told.lines[0].contains("Open image opens that one")), (4, true), "{told:?}");
        }
        // a backup made while the radio ran its stock firmware, and one of a radio with no codeplug of RadioFoundry's yet
        for (kind, what) in [("stock", "c7000-data"), ("rfoundry", "spi-flash")] {
            let zip = file("before.zip", &backup_of("b/", "dm32", kind, what, &stock));
            let o = open_file(&zip).unwrap();
            let (title, told) = o.notice.unwrap();
            assert_eq!((title.as_str(), told.file.as_str(), told.counts[0]), ("Stock codeplug converted", "before.zip (DM-32UV)", (4, "Channels")));
            assert_eq!(o.status, format!("Opened and converted a backup (Made-up dm32): {}.", zip.display()));
            let told = import_stock_file(&mut Codeplug::decode(&Image::blank()), &zip).unwrap();
            assert!(!told.lines[0].contains("Open image"), "{told:?}");
        }
        let refused = |bytes: &[u8]| open_file(&file("b.zip", bytes)).err().unwrap();
        assert!(refused(&backup_of("", "d578uv", "rfoundry", "nand", &memory)).contains("NAND"));
        assert!(refused(&backup_of("", "dm32", "rfoundry", "internal-flash", &memory)).contains("without a codeplug"));
        assert!(refused(&backup_of("", "dm32", "rfoundry", "spi-flash", &vec![0xFF; 0x90_0000])).contains("without a codeplug"));
        // the radio's own codeplug can't be read: said, and the old stock one isn't given for it
        for n in 1..=2 {
            let a = 0x70_0000 + rfcps_core::records::channel_addr(n);
            memory[a..a + 0x18].fill(0xBB);
        }
        assert!(refused(&backup_of("", "dm32", "rfoundry", "spi-flash", &memory)).contains("the codeplug in it can't be read"));
        assert!(refused(b"PK\x03\x04").contains("b.zip is damaged"));
        assert!(open_file(&file("erased.bin", &vec![0xFF; 0x20_0000])).err().unwrap().contains("nothing is stored in it"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A backup packed by the web installer's own code opens as the web editor opens it (`tools/webcompare/detect_js.mjs`).
    #[test]
    fn the_web_installers_backup_opens() {
        let Ok(dir) = std::env::var("RFCPS_DETECT_DIR") else {
            eprintln!("RFCPS_DETECT_DIR not set: skipped");
            return;
        };
        let dir = Path::new(&dir);
        let o = open_file(&dir.join("backup.zip")).unwrap();
        assert!(o.notice.is_none() && o.status.starts_with("Opened a backup (A made-up radio): "), "{}", o.status);
        let sum = o.image.bytes().as_chunks().0.iter().fold(0u32, |h, w| h.wrapping_mul(31).wrapping_add(u32::from_le_bytes(*w)));
        assert_eq!(sum.to_string(), std::fs::read_to_string(dir.join("backup.sum")).unwrap());
    }

    /// A made-up .g77 file with one channel, "Club".
    fn g77_file() -> Vec<u8> {
        let mut b = vec![0xFFu8; g77::SIZE];
        for at in [14_208, 45_488, 52_672, 59_856, 67_040, 74_224, 81_408, 88_592] {
            b[at..at + 16].fill(0);
        }
        b[14_208] = 1;
        b[32_784..32_816].fill(0);
        b[120_352..120_428].fill(0);
        b[14_224..14_280].fill(0);
        b[14_224..14_240].fill(0xFF);
        b[14_224..14_228].copy_from_slice(b"Club");
        b[14_240..14_248].copy_from_slice(&[0x00, 0x00, 0x65, 0x14, 0x00, 0x00, 0x65, 0x14]);
        b[14_256..14_260].fill(0xFF);
        b[232..236].copy_from_slice(&[0x09, 0x99, 0x01, 0x23]);
        b
    }

    #[test]
    fn a_g77_file_opens_by_what_is_in_it_and_a_damaged_one_says_where() {
        let dir = std::env::temp_dir().join(format!("rfcps-g77-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            open_file(&p)
        };
        for name in ["club.g77", "CLUB.G77", "renamed.bin"] {
            let o = file(name, &g77_file()).unwrap();
            let cp = Codeplug::decode(&o.image);
            assert_eq!((cp.channels[0].name.as_str(), cp.channels[0].rx_hz, cp.general.dmr_id), ("Club", 146_500_000, 9_990_123), "{name}");
            let (title, told) = o.notice.unwrap();
            assert_eq!((title.as_str(), told.counts[0], told.notes.len()), ("OpenGD77 codeplug converted", (1, "Channels"), 1), "{told:?}");
        }
        let mut bad = g77_file();
        bad[14_224 + 25] = 12; // no such power
        assert!(file("bad.g77", &bad).err().unwrap().contains("(channel 1: power)"));
        assert!(file("bad.bin", &bad).err().unwrap().contains("is not a codeplug this editor can read"));
        assert!(file("short.g77", &bad[..5000]).err().unwrap().contains("(file: size)"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// RadioFoundry's issue 1140: P25 channels went into a CSV file as DMR ones, without a word.
    #[test]
    fn a_csv_file_says_which_channels_it_cant_hold_whole() {
        use rfcps_core::{modes, records::{Channel, Mode}};
        let dir = std::env::temp_dir().join(format!("rfcps-csvkinds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cp = Codeplug::decode(&rfcps_core::Image::blank());
        for n in 1..=4 {
            cp.channels.push(Channel::new(n, 146_500_000, 146_500_000));
        }
        assert!(csv_lacks(&cp).is_empty(), "FM and DMR channels go into it whole");
        modes::set_kind(&mut cp.channels[1], modes::KIND_P25, Mode::Dmr, &[]);
        assert!(csv_lacks(&cp)[0].starts_with("1 channel of another mode (P25)"), "{:?}", csv_lacks(&cp));
        modes::set_kind(&mut cp.channels[2], modes::KIND_YSF, Mode::Dmr, &[]);
        modes::set_kind(&mut cp.channels[3], modes::KIND_YSF, Mode::Dmr, &[]);
        let said = |t: Told| t.notes.iter().any(|n| n.starts_with("3 channels of another mode (P25, YSF)"));
        assert!(said(export_csv_zip(&cp, &dir.join("a.zip")).unwrap()));
        assert!(said(export_csv_folder(&cp, &dir, "folder").unwrap()));
        assert!(said(export_csv_table(&cp, TableKind::Channels, &dir.join("c.csv")).unwrap()));
        assert!(!said(export_csv_table(&cp, TableKind::Zones, &dir.join("z.csv")).unwrap()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_with_a_part_of_its_id_database_opens_without_it_and_says_so() {
        use rfcps_core::iddb::{self, Options, Record};
        let recs: Vec<Record> = (1..=60_000).map(|i| Record { id: 9_990_000 + i, text: format!("N0{i:06}") }).collect();
        let mut img = codeplug(&["A"]);
        iddb::write(&mut img, &recs, Options { format: b'N', ..Default::default() }).unwrap();
        let p = std::env::temp_dir().join(format!("rfcps-cutdb-{}.bin", std::process::id()));
        std::fs::write(&p, &img.bytes()[..0x12_0000]).unwrap();
        let o = open_file(&p).unwrap();
        assert_eq!(o.status, format!("Opened without the DMR ID database, of which it has only a part: {}.", p.display()));
        assert!(iddb::read_header(o.image.bytes()).is_none());
        std::fs::write(&p, img.bytes()).unwrap();
        let o = open_file(&p).unwrap();
        assert_eq!((o.status, iddb::read(o.image.bytes()).len()), (format!("Opened {}.", p.display()), 60_000));
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn a_codeplug_bin_leaves_the_keys_out_unless_asked() {
        use rfcps_core::kv::{self, Entry};
        let mut img = Image::blank();
        let area = kv::encode_area(&[Entry { key: 0x0300, value: vec![1; 19] }], None).unwrap();
        img.bytes_mut()[kv::KV_ADDR..kv::KV_ADDR + kv::KV_SIZE].copy_from_slice(&area);
        let p = std::env::temp_dir().join(format!("rfcps-tftp-{}.bin", std::process::id()));
        for (keys, left) in [(false, 0), (true, 1)] {
            let lines = export_tftp_file(&img, keys, usize::MAX, &p).unwrap();
            let file = std::fs::read(&p).unwrap();
            assert_eq!((file.len(), kv::count_secrets(&file)), (716_384, left));
            assert_eq!(lines.lines.iter().any(|l| l.contains("left out")), !keys);
        }
        // a damaged area is not counted, and left out whole
        img.bytes_mut()[kv::KV_ADDR + 20] ^= 1;
        let lines = export_tftp_file(&img, false, usize::MAX, &p).unwrap();
        assert!(lines.lines.contains(&"Its settings area, which this editor can't read, is left out.".to_string()));
        assert!(std::fs::read(&p).unwrap()[kv::KV_ADDR..kv::KV_ADDR + kv::KV_SIZE].iter().all(|b| *b == 0xFF));
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn the_tables_go_through_a_zip_and_one_table_through_its_file() {
        let dir = std::env::temp_dir().join(format!("rfcps-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cp = Codeplug::decode(&Image::blank());
        let mut c = rfcps_core::records::Channel::new(1, 146_520_000, 146_520_000);
        c.name = "\u{4e2d}\u{7ee7}".into();
        cp.channels.push(c);
        cp.zones.push(rfcps_core::records::Zone { slot: 0, name: "Home".into(), channels: vec![1], last: 0 });
        let all = dir.join("all.zip");
        let lines = export_csv_zip(&cp, &all).unwrap();
        assert!(lines.lines[0].starts_with("Wrote 6 CSV files") && lines.lines[1].contains("channels.csv"));
        let mut back = Codeplug::decode(&Image::blank());
        import_csv_files(&mut back, std::slice::from_ref(&all)).unwrap();
        assert_eq!((&back.channels, &back.zones), (&cp.channels, &cp.zones));
        // one table alone: the others are left as they are
        let one = dir.join("t.csv");
        cp.channels[0].name = "Renamed".into();
        export_csv_table(&cp, TableKind::Channels, &one).unwrap();
        import_csv_files(&mut back, &[one]).unwrap();
        assert_eq!((back.channels[0].name.as_str(), back.zones.len()), ("Renamed", 1));
        // folders, a Mac's companion files and other files in the zip; a zip with no table; a broken one
        let zip_of = |files: &[(&str, &str)]| {
            let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for (n, t) in files {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(t.as_bytes()).unwrap();
            }
            z.finish().unwrap().into_inner()
        };
        let table = csv::export_table(&cp, TableKind::Channels);
        let got = csv_files_in_zip(&zip_of(&[("a/b/channels.csv", &table), ("__MACOSX/a/b/._channels.csv", "x"), ("readme.txt", "x")])).unwrap();
        assert_eq!(got.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["channels.csv"]);
        assert!(csv_files_in_zip(&zip_of(&[("data-memory.bin", "x")])).unwrap_err().contains("no CSV files"));
        std::fs::write(&all, b"PK\x03\x04broken").unwrap();
        let before = back.clone();
        assert!(import_csv_files(&mut back, &[all]).unwrap_err().contains("all.zip"));
        assert_eq!(back, before);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Our `.zip` for the web editor to open, and the web editor's for us (`tools/webcompare/csvzip_js.mjs`).
    #[test]
    fn the_zip_of_tables_works_in_both_editors() {
        let (Ok(img), Ok(dir)) = (std::env::var("RFCPS_IMAGE"), std::env::var("RFCPS_CSVZIP_DIR")) else {
            eprintln!("RFCPS_IMAGE / RFCPS_CSVZIP_DIR not set: skipped");
            return;
        };
        let cp = Codeplug::decode(&Image::from_bytes(&std::fs::read(img).unwrap()));
        let dir = Path::new(&dir);
        export_csv_zip(&cp, &dir.join("ours.zip")).unwrap();
        let theirs = csv_files_in_zip(&std::fs::read(dir.join("theirs.zip")).unwrap()).unwrap();
        let ours = csv_files_in_zip(&std::fs::read(dir.join("ours.zip")).unwrap()).unwrap();
        assert_eq!(theirs.len(), 6);
        assert_eq!(ours, theirs);
    }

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
        let told = import_chirp_file(&mut back, &p).unwrap();
        assert_eq!(back.channels.len(), 1);
        assert_eq!((told.file.as_str(), told.counts), ("c.csv (CHIRP, FM channels)", vec![(1, "Channels"), (1, "Zones")]));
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
        let told = import_chirp_file(&mut cp, &good).unwrap();
        assert_eq!(told.counts[0], (1, "Channels"), "{told:?}");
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
        let good = dir.join("md380.bin");
        std::fs::write(&good, stock_md380()).unwrap();
        let mut cp = Codeplug::decode(&Image::blank());
        let told = import_stock_tyt_file(&mut cp, &good).unwrap();
        assert_eq!((told.file.as_str(), told.counts[0]), ("md380.bin (TYT MD-380 family)", (1, "Channels")), "{told:?}");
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
        assert!(out.lines[0].contains("c.yaml"));
        let mut again = Codeplug::decode(&Image::blank());
        let told = import_qdmr_file(&mut again, &f).unwrap();
        assert_eq!((told.file.as_str(), told.counts[0]), ("c.yaml (qdmr)", (1, "Channels")), "{told:?}");
        assert_eq!(again.channels[0].rx_hz, 146_520_000);
        std::fs::write(dir.join("bad.yaml"), "a: [1\n").unwrap();
        assert!(import_qdmr_file(&mut again, &dir.join("bad.yaml")).is_err());
        assert!(import_qdmr_file(&mut again, &dir.join("missing.yaml")).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
