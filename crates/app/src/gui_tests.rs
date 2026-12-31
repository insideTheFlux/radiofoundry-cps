// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Automated GUI tests: the real `App` runs headless in egui_kittest (AccessKit), and the tests click its buttons,
//! tabs and menus by their labels. No window, no display, no radio: the app is built with no serial ports, and no test
//! opens a file dialog or presses the final write button.
//!
//! `RFCPS_IMAGE=<codeplug image> cargo test -p rfcps gui` also walks every tab of a real image (the file is only read).

use super::*;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

type H = Harness<'static, App>;

fn harness_with(app: App) -> H {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1240.0, 680.0))
        .build_eframe(move |cc| {
            theme::apply(&cc.egui_ctx);
            app
        });
    h.run();
    h
}

impl App {
    /// Shows a codeplug as a read from a radio does.
    fn open_image(&mut self, bytes: &[u8], source: String) {
        self.show_doc(Doc::from_image(Image::from_bytes(bytes), source));
    }
}

fn harness() -> H {
    harness_with(App::with_ports(Vec::new()))
}

/// A harness with an empty codeplug open (what "Start a new, empty codeplug" gives).
fn harness_with_doc() -> H {
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    harness_with(app)
}

fn click(h: &mut H, label: &str) {
    h.get_by_label(label).click();
    h.run();
}

fn click_prefix(h: &mut H, prefix: &str) {
    h.get_by_label_contains(prefix).click();
    h.run();
}

fn disabled(h: &H, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn welcome_screen_offers_the_first_steps() {
    let h = harness();
    h.get_by_label("Program your radio's channels, zones and contacts.");
    h.get_by_label("Unofficial editor, not made by the RadioFoundry project.");
    // The welcome screen's big button and the toolbar's.
    assert_eq!(h.get_all_by_label("Read from radio").count(), 2);
    assert_eq!(h.get_all_by_label("Open image…").count(), 2);
    h.get_by_label("Start a new, empty codeplug");
    h.get_by_label("Open an image file, or read from a radio.");
    assert!(h.state().doc.is_none());
}

/// A long path in the message used to run the Problems button under the theme buttons, where it couldn't be clicked.
#[test]
fn a_long_message_leaves_the_bottom_bars_buttons_in_reach() {
    let path = format!("Opened /home/somebody/{}codeplug.bin.", "a folder with a long name/".repeat(12));
    for (message, name) in [("Ready.", "short.bin"), (path.as_str(), "short.bin"), (path.as_str(), path.as_str())] {
        let mut h = harness_with_doc();
        h.state_mut().status = message.into();
        h.state_mut().doc.as_mut().unwrap().source = name.replace('/', "-");
        h.run();
        let bar = |l: &str| h.get_all_by_label_contains(l).map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        let (saved, problems, light, auto) = (bar("nsaved changes"), bar("1 warning"), bar("Light"), bar("Auto"));
        assert!(saved.right() < problems.left() && problems.right() < light.left(), "{message}: {problems:?} {light:?}");
        assert!(auto.right() <= 1240.0 && saved.left() > 0.0);
        let shown = h.state().show_problems;
        h.get_by_label_contains("1 warning").click();
        h.run();
        assert_ne!(h.state().show_problems, shown, "the Problems button takes its click");
    }
}

#[test]
fn with_no_port_nothing_can_be_written_or_saved() {
    let h = harness();
    assert!(disabled(&h, "Write to radio"));
    assert!(disabled(&h, "Save image…"));
    assert!(disabled(&h, "Undo"));
    assert!(disabled(&h, "Redo"));
}

#[test]
fn a_new_codeplug_opens_from_the_welcome_screen() {
    let mut h = harness();
    click(&mut h, "Start a new, empty codeplug");
    assert!(h.state().doc.is_some());
    assert_eq!(h.state().doc.as_ref().unwrap().source, "new codeplug");
    h.get_by_label_contains("Channels");
    h.get_by_label_contains("Zones");
    h.get_by_label_contains("Contacts");
    h.get_by_label_contains("RX Group Lists");
    h.get_by_label("General");
}

#[test]
fn every_tab_opens_and_draws() {
    let mut h = harness_with_doc();
    for (prefix, tab) in [
        ("Zones", Tab::Zones),
        ("Contacts", Tab::Contacts),
        ("RX Group Lists", Tab::Lists),
        ("Channels", Tab::Channels),
    ] {
        click_prefix(&mut h, prefix);
        assert!(h.state().tab == tab, "{prefix} did not open");
    }
    click(&mut h, "General");
    assert!(h.state().tab == Tab::General);
}

#[test]
fn the_satellites_window_opens_without_a_codeplug() {
    let mut h = harness();
    click(&mut h, "Satellites…");
    h.get_by_label("Download from AMSAT");
    assert!(disabled(&h, "Send to radio"));
    assert!(h.state().doc.is_none());
    click(&mut h, "Close");
    assert!(h.query_by_label("Download from AMSAT").is_none());
    // and beside one
    let mut h = harness_with_doc();
    click(&mut h, "Satellites…");
    click(&mut h, "Close");
    assert!(!h.state_mut().doc.as_mut().unwrap().unsaved(), "no part of the codeplug");
}

/// The program's part of the report, in its window.
fn report_text(h: &H) -> String {
    h.get_by_role_and_label(Role::MultilineTextInput, "What the program knows").value().unwrap()
}

/// Without this switch the window library keeps a clipboard of its own and says nothing: "Copy the report" gave no other
/// program anything, and nothing could be pasted from one, in every version up to 0.7.0. The tests here only see that the
/// program asks for the copy.
#[test]
fn the_window_library_is_built_with_the_systems_clipboard() {
    let manifest = include_str!("../Cargo.toml");
    let eframe = manifest.lines().find(|l| l.starts_with("eframe =")).unwrap();
    assert!(eframe.contains("\"clipboard\""), "{eframe}");
}

#[test]
fn a_problem_report_can_be_read_changed_and_copied() {
    let mut h = harness();
    click(&mut h, "Report a problem…");
    let t = report_text(&h);
    for part in ["RadioFoundry CPS", "Codeplug: none open", "Ports: none", "Open an image file, or read from a radio."] {
        assert!(t.contains(part), "{part}: {t}");
    }
    // the first box has the keyboard
    const SAID: &str = "What were you doing, and what happened?";
    let question = h.get_by_role_and_label(Role::MultilineTextInput, SAID);
    assert!(question.is_focused());
    question.type_text("It stopped at 40%.");
    h.run();
    h.get_by_label("Copy the report").click();
    h.step();
    let copied: Vec<String> = h.output().platform_output.commands.iter().filter_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }).collect();
    assert_eq!(copied.len(), 1);
    assert!(copied[0].starts_with("It stopped at 40%.\n\n```text\nRadioFoundry CPS ") && copied[0].ends_with("\n```\n"), "{copied:?}");
    h.run();
    h.get_by_label("Copied. Paste it on the GitHub page.");
    click(&mut h, "Close");
    assert!(h.query_by_label(SAID).is_none());
}

/// Whatever the program was told or told the person: no name, call sign, ID or file name gets into a report.
#[test]
fn a_problem_report_names_nobody() {
    let dir = std::env::temp_dir().join(format!("rfcps-Ann Example-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    let d = app.doc.as_mut().unwrap();
    (d.cp.general.radio_name, d.cp.general.dmr_id, d.cp.general.boot_line1) = ("Q0ANN".into(), 9_991_234, "Annies radio".into());
    let mut c = Channel::new(1, 146_520_000, 146_520_000);
    c.name = "Q0ANN home".into();
    d.cp.channels.push(c);
    d.generation += 1;
    let mut h = harness_with(app);
    let file = dir.join("Q0ANN Annies codeplug.bin");
    h.state_mut().save_to(&file, true);
    h.run();
    h.state_mut().open_path(&file);
    h.run();
    h.state_mut().open_path(&dir.join("Annies notes.txt"));
    h.run();
    h.state_mut().notice = None;
    // a write to a radio that failed, and one that went well and names what the radio kept
    h.state_mut().banner = Some(outcome::Bar { backup: Some(file.clone()), ..outcome::Bar::failed("Write failed: the radio refused (status 7, reason 6). Nothing was written.".into()) });
    h.run();
    h.get_by_label("Report…");
    h.state_mut().banner = Some(outcome::Bar { ok: true, text: "The radio now holds this codeplug.".into(), all: String::new(), backup: Some(file.clone()) });
    h.run();
    assert!(h.query_by_label("Report…").is_none(), "only under a failure");
    click(&mut h, "Report a problem…");
    let t = report_text(&h);
    for part in ["Saved [file].bin.", "Not opened: [file].txt.", "status 7, reason 6", "The radio now holds this codeplug.", "from a file, or new; 1 channels"] {
        assert!(t.contains(part), "{part}: {t}");
    }
    let mine = t.to_lowercase();
    let user = std::env::var("USER").unwrap_or_else(|_| "nobody-at-all".into()).to_lowercase();
    for name in ["annie", "ann example", "q0ann", "9991234", "home/", &user] {
        assert!(!mine.contains(name), "{name}: {t}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_import_and_export_menus_list_their_formats() {
    let mut h = harness_with_doc();
    click(&mut h, "Import");
    for item in [
        "CHIRP CSV or UV-5R image…",
        "qdmr codeplug (YAML)…",
        "CSV tables or a .zip of them…",
        "Stock DM-32UV backup…",
    ] {
        h.get_by_label(item);
    }
    click(&mut h, "Export");
    for item in [
        "Channels as CSV…",
        "CSV tables (.zip)…",
        "CSV tables (a folder)…",
        "qdmr codeplug (YAML)…",
        "CHIRP CSV…",
        "For USB network (codeplug.bin)…",
    ] {
        h.get_by_label(item);
    }
}

#[test]
fn a_signaling_tone_can_be_heard_before_it_is_written() {
    use rfcps_core::kv::SigRecord;
    let mut h = harness_on_general();
    let set = |h: &mut H, steps: &[(u16, u16)]| {
        let mut r = SigRecord::default();
        for (i, (hz, ms)) in steps.iter().enumerate() {
            (r.hz[i], r.ms[i]) = (*hz, *ms);
        }
        h.state_mut().doc.as_mut().unwrap().cp.general.keys.sig[0] = Some(r);
        h.run();
    };
    let play = |h: &H| h.query_all_by_label_contains("Play the").next().map(|n| (n.accesskit_node().label().unwrap(), n.accesskit_node().is_disabled()));
    assert!(play(&h).is_none(), "a tone that is not set has none");
    set(&mut h, &[]);
    let (label, off) = play(&h).unwrap();
    assert!(off);
    h.get_by_label("No steps: the standard sound");
    set(&mut h, &[(1000, 100), (0, 50), (1500, 100)]);
    h.get_by_label("Total 250 ms of 900 ms");
    let before = h.state().doc.as_ref().unwrap().cp.clone();
    click(&mut h, &label);
    for _ in 0..200 {
        if sound::state(&h.ctx) != sound::State::Playing {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(sound::state(&h.ctx), sound::State::Idle);
    assert_eq!(h.state().doc.as_ref().unwrap().cp, before, "hearing it changes nothing");
    set(&mut h, &[(1000, 600), (500, 600)]);
    h.get_by_label("Total 1200 ms: the radio cuts it at 900 ms");
    // every box is wide enough for four digits
    let boxes: Vec<f32> = h.query_all_by_role_and_label(Role::TextInput, "1").map(|n| n.rect().width()).collect();
    assert!(boxes.len() == 2 && boxes.iter().all(|w| *w >= 60.0), "{boxes:?}");
}

#[test]
fn the_general_tab_shows_the_radio_last_read() {
    let mut h = harness_on_general();
    assert!(h.query_by_label("Radio last read").is_none());
    let v = rfcps_link::Version { board: "DM-32UV".into(), git: "120f0e72".into(), ..Default::default() };
    h.state_mut().last_radio = Some(("/dev/ttyUSB0".into(), v));
    h.run();
    for l in ["Radio last read", "DM-32UV", "120f0e72", "/dev/ttyUSB0"] {
        h.get_by_label(l);
    }
}

const USERS: &str = "RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,CITY,STATE,COUNTRY\n\
    3100001,K6ABC,Ann,Smith,San Jose,California,United States\n\
    3100002,W1AW,Hiram,Maxim,Newington,Connecticut,United States\n\
    2620001,DL1XYZ,Hans,Mueller,Berlin,,Germany\n";

#[test]
fn the_id_database_is_built_from_a_user_file_and_undone() {
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    app.iddb.load_users(USERS, "user.csv".into());
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    assert!(h.state().tab == Tab::IdDb);
    h.get_by_label_contains("3 of 3 users selected. ID database size:");
    for field in ["Call sign prefixes", "DMR ID from", "DMR ID to"] {
        h.get_by_role_and_label(Role::TextInput, field);
    }
    h.get_by_label("The codeplug has no DMR ID database.");
    click(&mut h, "Write ID Database");
    {
        let d = h.state().doc.as_ref().unwrap();
        assert_eq!(d.cp.iddb.as_ref().map(|x| x.count), Some(3));
        assert!(d.iddb_pending());
    }
    h.get_by_label_contains("The ID database now holds 3 records");
    // writing again asks first
    click(&mut h, "Write ID Database");
    h.get_by_label_contains("This replaces the current ID database of 3 records");
    click(&mut h, "Cancel");
    // the toolbar's write is on, though no codeplug record changed
    assert!(!disabled_by_prefix(&h, "Undo"));
    click(&mut h, "Remove ID Database");
    click(&mut h, "Remove");
    assert!(h.state().doc.as_ref().unwrap().cp.iddb.is_none());
    click(&mut h, "Undo");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.iddb.as_ref().map(|x| x.count), Some(3));
}

/// A database of `n` short records in format N (16 characters each), in the open codeplug's image.
fn with_database(app: &mut App, n: u32) {
    let recs: Vec<rfcps_core::iddb::Record> = (1..=n).map(|i| rfcps_core::iddb::Record { id: i, text: "Ann".into() }).collect();
    let doc = app.doc.as_mut().unwrap();
    doc.change_iddb(|img| rfcps_core::iddb::write_n(img, &recs, 16, usize::MAX)).unwrap();
}

#[test]
fn a_database_too_big_for_the_radio_is_flagged_and_cut_to_fit() {
    use rfcps_core::iddb;
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    // area 1 holds `per1` records of this size; 60 more run on into area 2
    let per1 = ((iddb::AREA1_SIZE - iddb::HEADER) / 15) as u32;
    with_database(&mut app, per1 + 60);
    let end = iddb::AREA2 + 20 * 15;
    app.radio_facts = worker::RadioFacts { compact: Some(false), end: Some(end) };
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    h.get_by_label_contains("This database is too big for the radio");
    click(&mut h, "Cut to fit");
    h.get_by_label_contains(&format!("The ID database was cut to {} records", per1 + 20));
    let d = h.state().doc.as_ref().unwrap();
    assert!(iddb::overflow(d.base.bytes(), end).is_none());
    assert_eq!(d.cp.iddb.as_ref().map(|x| x.count), Some(per1 + 20));
    // the cut is one undo step
    click(&mut h, "Undo");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.iddb.as_ref().map(|x| x.count), Some(per1 + 60));
}

#[test]
fn a_database_that_fits_or_a_radio_that_did_not_say_gets_no_warning() {
    use rfcps_core::iddb;
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    let per1 = ((iddb::AREA1_SIZE - iddb::HEADER) / 15) as u32;
    with_database(&mut app, per1 + 60);
    // the radio's end is not known: nothing to compare with
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    assert!(h.query_by_label_contains("too big for the radio").is_none());
    h.state_mut().radio_facts = worker::RadioFacts { compact: Some(false), end: Some(iddb::AREA2 + 100 * 15) };
    h.run();
    assert!(h.query_by_label_contains("too big for the radio").is_none());
}

#[test]
fn a_database_header_the_editor_cannot_parse_is_shown_and_removable() {
    use rfcps_core::iddb;
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    // the tag and format letter, a record size below the minimum, a count: not a header read_header takes
    let doc = app.doc.as_mut().unwrap();
    doc.change_iddb(|img| img.bytes_mut()[iddb::AREA1..iddb::AREA1 + 12].copy_from_slice(&[0x49, 0x64, b'N', 0x30, 0x30, 0x30, 0x31, 0, 5, 0, 0, 0]));
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    h.get_by_label_contains("an ID database this editor can't read or rebuild");
    click(&mut h, "Remove ID Database");
    click(&mut h, "Remove");
    assert!(!iddb::unreadable(h.state().doc.as_ref().unwrap().base.bytes()));
    h.get_by_label("The codeplug has no DMR ID database.");
}

#[test]
fn users_become_private_contacts_once() {
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    app.iddb.load_users(USERS, "user.csv".into());
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    click(&mut h, "Add as Contacts");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.contacts.len(), 3);
    h.get_by_label_contains("3 contacts added.");
    click(&mut h, "Add as Contacts");
    h.get_by_label_contains("No contacts were added. 3 were already contacts.");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.contacts.len(), 3);
    click(&mut h, "Undo");
    assert!(h.state().doc.as_ref().unwrap().cp.contacts.is_empty());
}

/// A tall window, so the whole ID database tab is on screen (a click outside the visible area lands on nothing).
fn tall(app: App) -> H {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1240.0, 1800.0))
        .build_eframe(move |cc| {
            theme::apply(&cc.egui_ctx);
            app
        });
    h.run();
    h
}

#[test]
fn the_database_format_follows_what_the_radio_reads_and_an_old_one_can_be_converted() {
    use worker::RadioFacts;
    // a radio that reads only format N: the database is written as N
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    app.radio_facts = RadioFacts { compact: Some(false), end: None };
    app.iddb.load_users(USERS, "user.csv".into());
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    click(&mut h, "Write ID Database");
    let hd = h.state().doc.as_ref().unwrap().cp.iddb.clone().unwrap();
    assert_eq!((hd.format, hd.count), (b'N', 3));
    h.get_by_label_contains("holds a DMR ID database of 3 records");
    // the radio is then found to read format C: the offer to convert
    h.state_mut().radio_facts = RadioFacts { compact: Some(true), end: None };
    h.run();
    h.get_by_label_contains("This radio reads a compact database");
    click(&mut h, "Convert");
    let hd = h.state().doc.as_ref().unwrap().cp.iddb.clone().unwrap();
    assert_eq!((hd.format, hd.count), (b'C', 3));
    h.get_by_label_contains("holds a compact DMR ID database of 3 records");
    click(&mut h, "Undo");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.iddb.as_ref().unwrap().format, b'N');
    // with no radio known, a new database is compact
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    app.iddb.load_users(USERS, "user.csv".into());
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    click(&mut h, "Write ID Database");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.iddb.as_ref().unwrap().format, b'C');
}

#[test]
fn the_user_file_downloads_on_a_click_and_a_failure_is_said() {
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    app.iddb.url = download::tests::serve(
        "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
        USERS.as_bytes().to_vec(),
    );
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    h.get_by_label("Open a RadioID user file to begin.");
    click(&mut h, "Download from RadioID.net");
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.run();
        if h.query_by_label_contains("3 users from").is_some() {
            break;
        }
    }
    h.get_by_label_contains("3 users from RadioID.net.");
    h.get_by_label_contains("3 of 3 users selected.");
    // a server that is not there
    h.state_mut().iddb.url = "http://127.0.0.1:1/user.csv".into();
    h.run();
    click(&mut h, "Download from RadioID.net");
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.run();
        if h.query_by_label_contains("could not reach").is_some() {
            break;
        }
    }
    h.get_by_label_contains("could not reach");
}

#[test]
fn users_are_fetched_from_the_api_for_chosen_regions() {
    let (url, seen) = radioid_api::tests::serve(|p, _| {
        let page: u32 = p.split("page=").nth(1).and_then(|x| x.parse().ok()).unwrap_or(1);
        let row = |id: u32, c: &str| format!(r#"{{"id":{id},"callsign":"{c}","fname":"Ann","surname":"S","city":"X","state":"Ohio","country":"United States"}}"#);
        let body = if page == 1 { format!(r#"{{"count":3,"pages":2,"results":[{},{}]}}"#, row(10, "K1AA"), row(11, "K2BB")) } else { format!(r#"{{"count":3,"pages":2,"results":[{}]}}"#, row(12, "W3CC")) };
        (200, body)
    });
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    app.iddb.use_api(url, vec![("United States".into(), Some("Ohio".into()))]);
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    h.get_by_label("Add regions and fetch their users to begin.");
    h.get_by_label_contains("RadioID API key");
    click(&mut h, "Fetch Users");
    for _ in 0..400 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.run();
        if h.query_by_label_contains("3 users from RadioID.net").is_some() {
            break;
        }
    }
    h.get_by_label_contains("3 users from RadioID.net.");
    h.get_by_label_contains("3 of 3 users selected.");
    assert_eq!(seen.lock().unwrap().len(), 2, "page 1 counted once, then page 2");
    click(&mut h, "Add as Contacts");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.contacts.len(), 3);
}

#[test]
fn a_choice_on_the_tab_is_kept_for_the_next_run() {
    let path = std::env::temp_dir().join(format!("rfcps-gui-prefs-{}", std::process::id())).join("settings.json");
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    app.iddb.keep_choices_in(path.clone());
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    assert!(!path.exists());
    click(&mut h, "Fetch from RadioID.net");
    h.run();
    let text = std::fs::read_to_string(&path).expect("written after the change");
    assert!(text.contains("\"mode\": \"api\""), "{text}");
    // a new run starts in that mode
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    app.iddb.keep_choices_in(path.clone());
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    h.get_by_label("Add regions and fetch their users to begin.");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn add_from_radioid_on_the_contacts_tab_opens_the_id_database_tab() {
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    app.iddb.load_users(USERS, "user.csv".into());
    let mut h = tall(app);
    click_prefix(&mut h, "Contacts");
    assert!(h.state().tab == Tab::Contacts);
    click(&mut h, "Add from RadioID");
    assert!(h.state().tab == Tab::IdDb);
    h.get_by_label_contains("3 of 3 users selected.");
}

#[test]
fn a_big_user_list_is_counted_off_the_screen_thread_and_the_buttons_wait() {
    // more users than the tab works out at once
    let mut csv = String::from("RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,CITY,STATE,COUNTRY\n");
    for i in 0..25_000u32 {
        csv += &format!("{},K{}ABC,Ann,Smith,Town {},Ohio,United States\n", 3_000_000 + i, i % 10, i % 50);
    }
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    app.iddb.load_users(&csv, "big.csv".into());
    let mut h = tall(app);
    click_prefix(&mut h, "ID Database");
    // at first the answer is on its way and the buttons are off
    h.get_by_label_contains("Counting…");
    assert!(disabled(&h, "Write ID Database"));
    for _ in 0..1000 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.run();
        if h.query_by_label_contains("25,000 of 25,000 users selected.").is_some() {
            break;
        }
    }
    h.get_by_label_contains("25,000 of 25,000 users selected.");
    assert!(!disabled(&h, "Write ID Database"));
    // a change of the choices starts it again
    h.state_mut().iddb.set_prefixes("K1");
    for _ in 0..1000 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.run();
        if h.query_by_label_contains("2,500 of 25,000 users selected.").is_some() {
            break;
        }
    }
    h.get_by_label_contains("2,500 of 25,000 users selected.");
}

fn disabled_by_prefix(h: &H, prefix: &str) -> bool {
    h.get_by_label_contains(prefix).accesskit_node().is_disabled()
}

#[test]
fn new_asks_before_it_throws_away_edits() {
    let mut h = harness_with_doc();
    h.state_mut().confirm_replace = Some(Replace::New);
    h.run();
    h.get_by_label("Start a new codeplug?");
    click(&mut h, "Cancel");
    assert!(h.state().confirm_replace.is_none());
    assert!(h.state().doc.is_some());

    h.state_mut().confirm_replace = Some(Replace::New);
    h.run();
    click(&mut h, "Start new");
    assert!(h.state().confirm_replace.is_none());
    assert_eq!(h.state().doc.as_ref().unwrap().source, "new codeplug");
}

#[test]
fn open_and_read_ask_before_they_throw_away_edits() {
    let mut app = App::with_ports(vec![PortInfo { name: "/dev/none".into(), description: "x".into(), usb: true, likely: true }]);
    app.port = "/dev/none".into();
    app.new_codeplug();
    let mut h = harness_with(app);
    h.state_mut().tab = Tab::Channels;
    h.run();
    click(&mut h, "Add channel");
    for (button, title) in [("Open image…", "Open another codeplug?"), ("Read from radio", "Read from the radio?"), ("New", "Start a new codeplug?")] {
        click(&mut h, button);
        h.get_by_label(title);
        click(&mut h, "Cancel");
        assert_eq!(h.state().doc.as_ref().unwrap().cp.channels.len(), 1);
        assert!(h.state().reading.is_none() && h.state().chooser.is_none());
    }
}

#[test]
fn a_file_that_is_no_codeplug_leaves_the_open_one_alone() {
    let dir = std::env::temp_dir().join(format!("rfcps-gui-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness_with_doc();
    h.state_mut().tab = Tab::Channels;
    h.run();
    click(&mut h, "Add channel");
    // a firmware image as RadioFoundry builds it: no magic, only bytes that make no records
    let mut seed = 1u32;
    let firmware: Vec<u8> = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as u8
    })
    .take(800_000)
    .collect();
    for (name, bytes) in [("firmware.bin", firmware), ("notes.bin", b"146.520".to_vec())] {
        std::fs::write(dir.join(name), bytes).unwrap();
        h.state_mut().open_path(&dir.join(name));
        h.run();
        h.get_by_label("Nothing was opened");
        h.get_by_label(&format!("{name} is not a codeplug this editor can read."));
        h.get_by_label("CSV, CHIRP and qdmr files go through Import.");
        click(&mut h, "OK");
        assert!(h.query_by_label("Nothing was opened").is_none());
        let d = h.state_mut().doc.as_mut().unwrap();
        assert!(d.cp.channels.len() == 1 && d.unsaved() && d.source == "new codeplug");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_stock_codeplug_opens_converted_and_an_empty_one_says_so() {
    let dir = std::env::temp_dir().join(format!("rfcps-gui-stock-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness();
    let open = |h: &mut H, name: &str, bytes: &[u8]| {
        std::fs::write(dir.join(name), bytes).unwrap();
        h.state_mut().open_path(&dir.join(name));
        h.run();
    };
    open(&mut h, "radio.bin", &crate::exchange::tests::stock_md380());
    h.get_by_label("Stock codeplug converted");
    h.get_by_label("radio.bin (TYT MD-380 family)");
    h.get_by_label("1\nChannels");
    h.get_by_label("0\nContacts");
    h.get_by_label("Changed or left out");
    h.get_by_label("1 channel had no TX timeout. The radio's own is used now.");
    h.get_by_label_contains("Check the channels before you write them to a radio.");
    click(&mut h, "OK");
    let d = h.state_mut().doc.as_mut().unwrap();
    assert_eq!((d.cp.channels.len(), d.cp.channels[0].name.as_str()), (1, "Simplex"));
    // like any opened file: nothing to undo or to save, and a write would replace what the radio holds
    assert!(d.from_file && !d.unsaved() && !d.can_undo());
    let mine = d.encoded();
    open(&mut h, "blank.bin", Image::blank().bytes());
    h.get_by_label("This codeplug is empty");
    click(&mut h, "OK");
    assert!(h.state().doc.as_ref().unwrap().cp.channels.is_empty());
    open(&mut h, "mine.bin", mine.bytes());
    assert!(h.state().notice.is_none() && h.state().doc.as_ref().unwrap().cp.channels.len() == 1);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_opened_files_id_database_is_offered_to_the_radio_and_the_room_comes_from_the_write() {
    let dir = std::env::temp_dir().join(format!("rfcps-gui-fileiddb-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("club.bin");
    // 1000 names past the part every radio has room for (15 bytes a name)
    let first = rfcps_core::iddb::capacity(15, rfcps_core::iddb::AREA2) as u32;
    let recs: Vec<_> = (1..=first + 1000).map(|i| rfcps_core::iddb::Record { id: 9_900_000 + i, text: format!("N{i}ABC") }).collect();
    let mut img = Image::blank();
    rfcps_core::iddb::write_n(&mut img, &recs, 16, usize::MAX).unwrap();
    std::fs::write(&file, img.bytes()).unwrap();
    let mut h = harness();
    h.state_mut().open_path(&file);
    h.run();
    click(&mut h, "OK"); // it has no channels, which is said
    h.state_mut().tab = Tab::IdDb;
    h.run();
    h.get_by_label("Write to Radio offers to send it too.");
    // a radio without the room refuses it before the write, and the tab then has the button for it
    assert!(h.query_by_label("Cut to fit").is_none());
    let end = rfcps_core::iddb::AREA2 + 100 * 15;
    h.state_mut().flow.facts = Some(worker::RadioFacts { compact: Some(false), end: Some(end) });
    h.run();
    click(&mut h, "Cut to fit");
    let d = h.state().doc.as_ref().unwrap();
    let left = d.cp.iddb.as_ref().map_or(0, |i| i.count);
    assert_eq!((left, d.iddb_changed), (first + 100, true));
    h.get_by_label("The ID database changed here: Write to Radio sends it.");
    std::fs::remove_dir_all(&dir).ok();
}

/// An image that holds only an ID database of `n` names, and what the radio would say of it.
fn iddb_of(n: u32, secs: u64) -> (Image, rfcps_link::IddbSeen) {
    use rfcps_core::iddb::{self, Record};
    let recs: Vec<Record> = (1..=n).map(|i| Record { id: 3_100_000 + i, text: format!("K{i}ABC") }).collect();
    let mut img = Image::blank();
    iddb::write(&mut img, &recs, iddb::Options { format: b'C', ..Default::default() }).unwrap();
    let header = iddb::read_header(img.bytes()).unwrap();
    (img, rfcps_link::IddbSeen { header, bytes: 1_500_000, secs })
}

#[test]
fn a_long_id_database_read_is_asked_about_and_can_be_made_later() {
    let mut h = harness_with_channel(|_| {});
    h.state_mut().doc.as_mut().unwrap().from_file = false;
    let (db, seen) = iddb_of(700, 100);
    // the read of the codeplug ends, and says what else the radio holds
    let (tx, rx) = std::sync::mpsc::channel();
    h.state_mut().reading = Some(rx);
    tx.send(worker::Msg::Iddb(seen)).unwrap();
    drop(tx);
    h.run();
    assert!(!h.state().busy());
    h.get_by_label("Read the DMR ID database too?");
    h.get_by_label("The radio holds a DMR ID database of 700 names that was not read (1.4 MB to read, about 2 minutes).");
    click(&mut h, "Skip");
    assert!(h.query_by_label("Read the DMR ID database too?").is_none());
    h.state_mut().tab = Tab::IdDb;
    h.run();
    h.get_by_label("Read it from the radio");
    // removed from the radio without reading it; undone, it is offered again and nothing is sent
    click(&mut h, "Remove it from the radio");
    click(&mut h, "Remove");
    assert!(h.state().doc.as_ref().unwrap().iddb_pending() && h.query_by_label("Read it from the radio").is_none());
    click(&mut h, "Undo");
    assert!(!h.state().doc.as_ref().unwrap().iddb_pending());
    h.get_by_label("Read it from the radio");
    // read: it is part of the codeplug, and there is nothing to save or to write
    let serial = h.state().doc_serial;
    let (tx, rx) = std::sync::mpsc::channel();
    h.state_mut().reading_iddb = Some((rx, serial));
    h.run();
    assert!(disabled(&h, "Read from radio") && h.query_by_label("Read it from the radio").is_none());
    tx.send(worker::IddbMsg::Done(Ok(Some(db)))).unwrap();
    h.run();
    h.get_by_label("Read the codeplug and the DMR ID database (700 names).");
    h.get_by_label_contains("The codeplug holds a compact DMR ID database of 700 records");
    let d = h.state_mut().doc.as_mut().unwrap();
    assert!(!d.unsaved() && !d.dirty() && !d.iddb_pending());
    assert!(h.query_by_label("Read it from the radio").is_none());
}

#[test]
fn the_radios_id_database_never_replaces_one_made_here_or_lands_in_another_codeplug() {
    let mut h = harness_with_channel(|_| {});
    h.state_mut().doc.as_mut().unwrap().from_file = false;
    let deliver = |h: &mut H, serial: u64| {
        let (tx, rx) = std::sync::mpsc::channel();
        h.state_mut().reading_iddb = Some((rx, serial));
        tx.send(worker::IddbMsg::Done(Ok(Some(iddb_of(700, 1).0)))).unwrap();
        h.run();
    };
    let serial = h.state().doc_serial;
    deliver(&mut h, serial + 1);
    assert!(h.state().doc.as_ref().unwrap().cp.iddb.is_none(), "read for another codeplug");
    let mine = iddb_of(5, 1).0;
    h.state_mut().doc.as_mut().unwrap().change_iddb(|img| *img = mine);
    deliver(&mut h, serial);
    assert_eq!(h.state().doc.as_ref().unwrap().cp.iddb.as_ref().unwrap().count, 5);
}

#[test]
fn unsaved_work_is_offered_at_the_next_start() {
    let dir = std::env::temp_dir().join(format!("rfcps-gui-drafts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let start = || {
        let mut app = App::with_ports(Vec::new());
        app.use_drafts(dir.clone());
        app
    };
    let mut app = start();
    app.new_codeplug();
    let mut h = harness_with(app);
    h.state_mut().tab = Tab::Channels;
    h.run();
    click(&mut h, "Add channel");
    // the window is closed: the copy is written then, if it wasn't yet
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);

    // not now: it is still there next time
    let mut h = harness_with(start());
    h.get_by_label("Unsaved work was found");
    h.get_by_label("just now: 1 channel, 0 zones, 0 contacts");
    click(&mut h, "Not now");
    assert!(h.query_by_label("Unsaved work was found").is_none() && h.state().doc.is_none());
    drop(h);

    let mut h = harness_with(start());
    click(&mut h, "Restore");
    let d = h.state_mut().doc.as_mut().unwrap();
    assert!(d.cp.channels.len() == 1 && d.unsaved() && d.from_file);
    drop(h);

    // restored and closed again with no new edit: still not lost. Then deleted, which takes two clicks
    let mut h = harness_with(start());
    click(&mut h, "Delete");
    h.get_by_label("Unsaved work was found");
    click(&mut h, "Yes, delete it for good");
    assert!(h.query_by_label("Unsaved work was found").is_none());
    drop(h);
    assert!(start().found.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_notice_dialog_closes_with_ok() {
    let mut h = harness_with_doc();
    h.state_mut().notice = Some((
        "Import CHIRP CSV".into(),
        "3 channels imported".to_string().into(),
    ));
    h.run();
    h.get_by_label("Import CHIRP CSV");
    h.get_by_label("3 channels imported");
    click(&mut h, "OK");
    assert!(h.state().notice.is_none());
}

#[test]
fn the_theme_buttons_switch_the_theme() {
    let mut h = harness_with_doc();
    click(&mut h, "Light");
    assert_eq!(
        h.ctx.options(|o| o.theme_preference),
        egui::ThemePreference::Light
    );
    click(&mut h, "Dark");
    assert_eq!(
        h.ctx.options(|o| o.theme_preference),
        egui::ThemePreference::Dark
    );
    click(&mut h, "Auto");
    assert_eq!(
        h.ctx.options(|o| o.theme_preference),
        egui::ThemePreference::System
    );
}

#[test]
fn the_problems_button_hides_and_shows_the_list() {
    let mut h = harness_with_doc();
    let (e, w) = {
        let p = &h.state().problems;
        (
            problems::error_count(p),
            p.iter().filter(|p| p.level == Level::Warning).count(),
        )
    };
    let label = if e + w == 0 {
        "No problems".to_string()
    } else {
        format!("{}, {}", notice::many(e, "error"), notice::many(w, "warning"))
    };
    let before = h.state().show_problems;
    click(&mut h, &label);
    assert_ne!(h.state().show_problems, before);
    click(&mut h, &label);
    assert_eq!(h.state().show_problems, before);
}

#[test]
fn a_failed_write_banner_can_be_closed() {
    let mut h = harness_with_doc();
    h.state_mut().banner = Some(outcome::Bar::failed("Write failed: no port".into()));
    h.run();
    h.get_by_label("Write failed: no port");
    click(&mut h, "x");
    assert!(h.state().banner.is_none());
}

#[test]
fn a_long_result_stays_inside_the_window_with_its_close_button() {
    let mut h = harness_with_doc();
    let text = format!("Write failed: {}", rfcps_link::LinkError::Unprepared);
    h.state_mut().banner = Some(outcome::Bar::failed(text.clone()));
    h.run();
    for r in [h.get_by_label(&text).rect(), h.get_by_label("x").rect()] {
        assert!(r.left() >= 0.0 && r.right() <= 1240.0, "{r:?}");
    }
    click(&mut h, "x");
    assert!(h.state().banner.is_none());
}

/// Every tab of a real image, with its first row selected. Reads the file only.
#[test]
fn a_real_image_draws_on_every_tab() {
    let Some(path) = std::env::var_os("RFCPS_IMAGE") else {
        eprintln!("RFCPS_IMAGE not set: skipped");
        return;
    };
    let bytes = std::fs::read(path).expect("RFCPS_IMAGE");
    let mut app = App::with_ports(Vec::new());
    app.open_image(&bytes, "real.bin".into());
    app.doc.as_mut().unwrap().from_file = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1240.0, 680.0))
        .build_eframe(move |cc| {
            theme::apply(&cc.egui_ctx);
            app
        });
    h.run();
    for (prefix, tab) in [
        ("Channels", Tab::Channels),
        ("Zones", Tab::Zones),
        ("Contacts", Tab::Contacts),
        ("RX Group Lists", Tab::Lists),
        ("General", Tab::General),
    ] {
        click_prefix(&mut h, prefix);
        assert!(h.state().tab == tab);
        h.run();
    }
    // An image opened from a file is unedited: no unsaved changes, and undo has nothing to undo.
    assert!(disabled(&h, "Undo"));
    h.get_by_label("No unsaved changes");
}

// --- The General tab's settings-area fields ---

/// The General tab is taller than the usual window, and a click outside the visible area lands on nothing: a tall
/// window shows every field.
fn harness_on_general() -> H {
    let mut app = App::with_ports(Vec::new());
    app.new_codeplug();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1240.0, 1800.0))
        .build_eframe(move |cc| {
            theme::apply(&cc.egui_ctx);
            app
        });
    h.run();
    click(&mut h, "General");
    h
}

/// Types into a text field: it must have focus first (a click alone doesn't give it in one frame).
fn type_into(h: &mut H, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, label).type_text(text);
    h.run();
}

/// Opens a drop-down and picks an entry.
fn pick(h: &mut H, combo: &str, entry: &str) {
    h.get_by_role_and_label(Role::ComboBox, combo).click();
    h.step();
    h.run();
    click(h, entry);
}

#[test]
fn the_general_tab_offers_the_keyed_settings() {
    let h = harness_on_general();
    for l in ["ARS server ID", "IP gateway ID", "APRS destination (DMR)"] {
        h.get_by_role_and_label(Role::TextInput, l);
    }
    for l in ["Call end tone", "Transmit time-out warning", "Low battery tone", "Transmit denied tone"] {
        h.get_by_role_and_label(Role::ComboBox, l);
    }
    h.get_by_label("Start of transmission");
    h.get_by_label("End of transmission");
    h.get_by_label("End of reception");
    // A new codeplug carries no key: every one is absent.
    assert_eq!(h.state().doc.as_ref().unwrap().cp.general.keys, rfcps_core::kv::Keys::default());
}

#[test]
fn typing_an_id_sets_the_key_and_clearing_it_removes_it() {
    let mut h = harness_on_general();
    type_into(&mut h, "ARS server ID", "3100001");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.general.keys.ars_server, Some(3_100_001));
    // A value no DMR ID can be is not applied.
    type_into(&mut h, "IP gateway ID", "99999999");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.general.keys.ip_gateway, None);
    // 0 turns those off, but is no destination.
    let dst = |h: &Harness<App>| h.state().doc.as_ref().unwrap().cp.general.keys.aprs_dmr_dst;
    type_into(&mut h, "APRS destination (DMR)", "0");
    assert_eq!(dst(&h), None);
    type_into(&mut h, "APRS destination (DMR)", "5057");
    assert_eq!(dst(&h), Some(5057));
}

#[test]
fn a_tone_can_be_set_off_and_back_to_the_radios_own() {
    let mut h = harness_on_general();
    pick(&mut h, "Call end tone", "Off");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.general.keys.call_end_tone, Some(false));
    pick(&mut h, "Call end tone", "The radio's own setting");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.general.keys.call_end_tone, None);
}

#[test]
fn a_signaling_tone_is_switched_on_with_its_checkbox() {
    let mut h = harness_on_general();
    click(&mut h, "Start of transmission");
    let k = &h.state().doc.as_ref().unwrap().cp.general.keys;
    assert!(k.sig[0].is_some() && k.sig[1].is_none() && k.sig[2].is_none());
    // Switched off again, it is an absent key.
    click(&mut h, "Start of transmission");
    assert!(h.state().doc.as_ref().unwrap().cp.general.keys.sig[0].is_none());
}

#[test]
fn a_newer_settings_area_is_flagged() {
    let mut app = App::with_ports(Vec::new());
    let mut img = Image::blank();
    let at = rfcps_core::kv::KV_ADDR;
    img.bytes_mut()[at..at + 4].copy_from_slice(b"RFKV");
    img.bytes_mut()[at + 4] = 2; // a later version
    app.open_image(img.bytes(), "newer.bin".into());
    let mut h = harness_with(app);
    click(&mut h, "General");
    h.get_by_label_contains("settings area is from a newer version");
}



// --- Channel modes: P25 and NXDN on the Channels tab, and the unit IDs ---

use rfcps_core::modes::{self, Fallback, NxdnConv, P25Conv, Params, Tagged};
use rfcps_core::records::Channel;
use rfcps_core::{Codeplug, Image};

/// An app with a plain FM channel 1 open and selected. The channel table's own cells have no accessible names yet
/// (see the real-image test), so the accessibility check is off for these.
fn harness_with_channel(tweak: impl FnOnce(&mut Codeplug)) -> H {
    harness_with_channel_sized(tweak, 1400.0)
}

fn harness_with_channel_sized(tweak: impl FnOnce(&mut Codeplug), height: f32) -> H {
    let base = Image::blank();
    let mut cp = Codeplug::decode(&base);
    let mut c = Channel::new(1, 146_520_000, 146_520_000);
    c.name = "Simplex".into();
    cp.channels.push(c);
    tweak(&mut cp);
    let img = cp.encode(&base);
    let mut app = App::with_ports(Vec::new());
    app.open_image(img.bytes(), "modes.bin".into());
    app.channel = Some(1);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1240.0, height))
        .build_eframe(move |cc| {
            theme::apply(&cc.egui_ctx);
            app
        });
    h.run();
    h
}

fn channel(h: &H) -> &Channel {
    &h.state().doc.as_ref().unwrap().cp.channels[0]
}

/// Replaces a text field's text: select all, then type.
fn retype(h: &mut H, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    h.get_by_role_and_label(Role::TextInput, label).type_text(text);
    h.run();
}

/// As a person types: a key, then the window's next frame. What was in the field is replaced.
fn type_keys(h: &mut H, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    for c in text.chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.run();
    }
}

/// On the way to 902.5 stands 90, broadcast FM, which the radio only receives; on the way to 1296, which no channel holds, 129,
/// the air band. Neither leaves anything behind, in the form and in the table.
#[test]
fn a_frequency_typed_key_by_key_counts_when_it_is_whole() {
    for field in ["RX MHz", "RX MHz, channel 1"] {
        for (typed, start, want) in [
            ("902.5", (446_000_000, 441_000_000), (902_500_000, 441_000_000, false)),
            ("927.0125", (146_520_000, 146_520_000), (927_012_500, 927_012_500, false)),
            ("446.1", (145_000_000, 144_400_000), (446_100_000, 144_400_000, false)),
            ("27.185", (446_000_000, 446_000_000), (27_185_000, 27_185_000, false)),
            ("118.3", (446_000_000, 441_000_000), (118_300_000, 118_300_000, true)),
            // no channel holds these: what was there stays
            ("1296.0", (446_000_000, 441_000_000), (446_000_000, 441_000_000, false)),
            ("1000", (446_000_000, 441_000_000), (446_000_000, 441_000_000, false)),
            ("999.999999", (446_000_000, 446_000_000), (446_000_000, 446_000_000, false)),
            ("446.000x", (145_000_000, 144_400_000), (145_000_000, 144_400_000, false)),
        ] {
            let mut h = harness_with_channel(|cp| (cp.channels[0].rx_hz, cp.channels[0].tx_hz) = start);
            type_keys(&mut h, field, typed);
            h.key_press(egui::Key::Tab);
            h.run();
            let c = channel(&h);
            assert_eq!((c.rx_hz, c.tx_hz, c.rx_only), want, "{typed} in {field}");
            assert!(h.state_mut().doc.as_mut().unwrap().left_out().is_empty(), "{typed} in {field}");
        }
    }
    // a second visit starts from what is there then
    let mut h = harness_with_channel(|_| {});
    type_keys(&mut h, "RX MHz", "118.3");
    h.key_press(egui::Key::Tab);
    h.run();
    type_keys(&mut h, "RX MHz", "1296");
    let c = channel(&h);
    assert_eq!((c.rx_hz, c.tx_hz, c.rx_only), (118_300_000, 118_300_000, true));
}

/// A codeplug with a record of every kind, so that every field of the window is somewhere.
fn a_record_of_every_kind() -> Codeplug {
    use rfcps_core::records::{Aprs, CallType, Contact, DtmfContact, Mode, RxList, Zone};
    let mut cp = Codeplug::decode(&Image::blank());
    (cp.general.radio_name, cp.general.dmr_id, cp.general.group_hang) = ("Q1ABC".into(), 9_991_234, 6);
    (cp.general.keys.ars_server, cp.general.keys.ip_gateway) = (Some(200), Some(12));
    (cp.mode_settings.p25_unit_id, cp.mode_settings.nxdn_unit_id) = (1234, 1234);
    let entry = |cls, group, control, body| SysEntry { cls, group, control, flags: 0, body, raw: Vec::new() };
    for (number, kind) in [(1, sys::SYSTEM_T3), (2, sys::SYSTEM_P25_TRUNK), (3, sys::SYSTEM_NXDN), (4, sys::SYSTEM_AES)] {
        let mut s = System::new(kind, &format!("System {number}"));
        (s.number, s.own_id) = (number, 100);
        if kind == sys::SYSTEM_T3 {
            s.entries.push(entry(0, 0xFF, true, EntryBody::T3Channel { lcn: 1, rx_hz: 438_100_000, tx_hz: 443_100_000, cc: Some(1) }));
        }
        if kind == sys::SYSTEM_P25_TRUNK {
            s.entries.push(entry(0, 1, true, EntryBody::P25Control { iden: 1, chan_no: 5, rx_hz: 851_012_500, tx_hz: 806_012_500 }));
            s.entries.push(entry(1, 1, false, EntryBody::P25Site { rfss: Some(1), site: Some(2) }));
            s.entries.push(entry(2, 1, false, EntryBody::P25Plan { base_hz: 851_006_250, spacing_hz: 12_500, tx_offset_hz: -45_000_000, bw_hz: 12_500, tdma: true, slots: 2 }));
        }
        cp.systems.push(s);
    }
    let kinds = [(0, Mode::Fm), (0, Mode::Dmr), (modes::KIND_P25, Mode::Dmr), (modes::KIND_NXDN, Mode::Dmr), (modes::KIND_YSF, Mode::Dmr), (modes::KIND_AES, Mode::Dmr), (modes::KIND_T3, Mode::Dmr), (modes::KIND_P25_TRUNK, Mode::Dmr)];
    for (n, (kind, mode)) in (1..).zip(kinds) {
        let mut c = Channel::new(n, 446_000_000, 441_000_000);
        (c.name, c.mode, c.tx_tone) = (format!("Channel {n}"), mode, "100.0".into());
        (c.dmr_id, c.use_location, c.lat, c.lon) = (9_991_235, true, 45.5, -100.25);
        modes::set_kind(&mut c, kind, mode, &cp.systems);
        cp.channels.push(c);
    }
    cp.contacts.push(Contact { number: 1, name: "Local".into(), id: 3_100_123, call_type: CallType::Private, timeslot: 0 });
    cp.rx_lists.push(RxList { number: 1, name: "List".into(), contacts: vec![1] });
    cp.zones.push(Zone { slot: 0, name: "Zone".into(), channels: vec![1, 2], last: 0 });
    cp.dtmf_contacts.push(DtmfContact { number: 1, name: "Gate".into(), code: "123".into() });
    let mut a = Aprs::new(1, "Car");
    (a.tx_hz, a.path1, a.use_fixed, a.lat, a.lon) = (144_390_000, "WIDE1-1".into(), true, 45.5, -100.25);
    cp.aprs.push(a);
    // as the window has it
    Codeplug::decode(&cp.encode(&Image::blank()))
}

/// Every field of the window takes a text typed key by key, as a person does, as it takes the same text put in at once: nothing
/// that stands there on the way stays behind, whether the field takes the whole text or refuses it.
#[test]
fn every_field_takes_typed_text_as_pasted_text() {
    const TEXTS: [&str; 4] = ["902.5", "1296", "99999999", "310012x"];
    let start = a_record_of_every_kind();
    let open = |(tab, n): (Tab, u16)| -> H {
        let mut app = App::with_ports(Vec::new());
        app.show_doc(Doc::from_image(start.encode(&Image::blank()), "fields.bin".into()));
        (app.tab, app.dtmf, app.aprs) = (tab, Some(1), Some(1));
        match tab {
            Tab::Channels => app.channel = Some(n),
            Tab::Systems => app.system = Some(n),
            _ => app.contact = Some(n),
        }
        // tall enough for every field to be there
        let mut h = Harness::builder().with_size(egui::vec2(1900.0, 2600.0)).build_eframe(move |cc| {
            theme::apply(&cc.egui_ctx);
            app
        });
        h.run();
        h
    };
    fn boxes(h: &H) -> Vec<egui_kittest::Node<'_>> {
        h.query_all_by(|n| n.role() == Role::TextInput && !n.is_disabled()).collect()
    }
    let enter = |h: &mut H, i: usize, text: &str, keys: bool| -> Codeplug {
        let d = h.state_mut().doc.as_mut().unwrap();
        d.cp = start.clone();
        d.generation += 1;
        h.ctx.memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
        h.step();
        boxes(h)[i].focus();
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.step();
        let parts: Vec<String> = if keys { text.chars().map(String::from).collect() } else { vec![text.into()] };
        for p in parts {
            h.event(egui::Event::Text(p));
            h.step();
        }
        h.key_press(egui::Key::Tab);
        h.step();
        h.state().doc.as_ref().unwrap().cp.clone()
    };
    let mut places: Vec<(Tab, u16)> = start.channels.iter().map(|c| (Tab::Channels, c.number)).collect();
    places.extend(start.systems.iter().map(|s| (Tab::Systems, s.number)));
    places.extend([Tab::Contacts, Tab::Zones, Tab::Lists, Tab::Dtmf, Tab::Aprs, Tab::General].map(|t| (t, 1)));
    let (next, seen) = (std::sync::atomic::AtomicUsize::new(0), std::sync::Mutex::new(std::collections::HashSet::new()));
    let work = || -> Vec<String> {
        let mut wrong = Vec::new();
        while let Some(&place) = places.get(next.fetch_add(1, Ordering::Relaxed)) {
            let mut h = open(place);
            let labels: Vec<String> = boxes(&h).iter().map(|b| b.accesskit_node().label().unwrap_or_default()).collect();
            for (i, label) in labels.iter().enumerate() {
                // each kind of field once: the same one is in every channel's form and in every row of a table. A filter changes
                // only what is shown.
                let kind = label.split(", ").next().unwrap();
                if kind != "Filter" && seen.lock().unwrap().insert((format!("{:?}", place.0), kind.to_string(), label.contains(", "))) {
                    wrong.extend(TEXTS.iter().filter(|t| enter(&mut h, i, t, true) != enter(&mut h, i, t, false)).map(|t| format!("{t} in \"{label}\", {place:?}")));
                }
            }
        }
        wrong
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(places.len());
    let wrong: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    let fields = seen.into_inner().unwrap().len();
    assert!(fields > 60, "only {fields} kinds of fields");
    assert!(wrong.is_empty(), "typed key by key it ends otherwise than put in at once: {wrong:#?}");
}

/// A text a field ends up refusing leaves the value that was there, not the last one it took on the way.
#[test]
fn a_refused_text_leaves_the_value_that_was_there() {
    let mut h = harness_with_channel(|cp| {
        cp.contacts.push(rfcps_core::records::Contact { number: 1, name: "Local".into(), id: 3_100_123, call_type: rfcps_core::records::CallType::Private, timeslot: 0 });
    });
    h.state_mut().tab = Tab::Contacts;
    h.run();
    let id = |h: &H| h.state().doc.as_ref().unwrap().cp.contacts[0].id;
    for (typed, want) in [("99999999", 3_100_123), ("310012x", 3_100_123), ("3100999", 3_100_999), ("0", 3_100_999), ("", 3_100_999)] {
        type_keys(&mut h, "DMR ID, contact 1", typed);
        assert_eq!(id(&h), want, "{typed}");
        h.key_press(egui::Key::Tab);
        h.run();
        assert_eq!(id(&h), want, "{typed}");
    }
}

/// A contact without a name is no empty line in a channel's list.
#[test]
fn a_contact_without_a_name_is_offered_by_its_number() {
    use rfcps_core::records::{CallType, Contact};
    let mut h = harness_with_channel(|cp| cp.channels[0].mode = rfcps_core::records::Mode::Dmr);
    for (number, name) in [(1, "Local"), (7, "")] {
        h.state_mut().doc.as_mut().unwrap().cp.contacts.push(Contact { number, name: name.into(), id: 9, call_type: CallType::Group, timeslot: 0 });
    }
    h.run();
    pick(&mut h, "TX Contact", "#7");
    assert_eq!(channel(&h).contact, 7);
    let shown = |h: &H, l: &str| h.get_by_role_and_label(Role::ComboBox, l).accesskit_node().value();
    assert_eq!((shown(&h, "TX Contact").as_deref(), shown(&h, "TX contact, channel 1").as_deref()), (Some("#7"), Some("#7")));
}

/// Nothing sets a trunked channel's frequencies: a file has its system's.
#[test]
fn a_trunked_channels_frequencies_are_its_systems() {
    let mut h = harness_with_channel(|cp| {
        cp.channels[0].tx_hz = 147_120_000;
        cp.systems.push(t3_system_with_channel());
    });
    let off = |h: &H| -> Vec<bool> {
        let fields = ["RX MHz", "TX MHz", "RX MHz, channel 1", "TX MHz, channel 1"].map(|l| h.query_by_role_and_label(Role::TextInput, l).is_none_or(|n| n.accesskit_node().is_disabled()));
        let buttons = ["Copy RX to TX", "Swap RX and TX", "Copy TX to RX"].map(|l| h.get_by_role_and_label(Role::Button, l).accesskit_node().is_disabled());
        fields.into_iter().chain(buttons).collect()
    };
    assert_eq!(off(&h), [false; 7]);
    pick(&mut h, "Mode", "DMR Tier III Trunking");
    assert_eq!(off(&h), [true; 7]);
    assert_eq!((channel(&h).rx_hz, channel(&h).tx_hz), (438_100_000, 443_100_000));
    // the system's frequency is edited: the channel shows it, as the file has it
    let d = h.state_mut().doc.as_mut().unwrap();
    let before = d.cp.clone();
    if let EntryBody::T3Channel { rx_hz, .. } = &mut d.cp.systems[0].entries[0].body {
        *rx_hz = 439_000_000;
    }
    d.note(before, None);
    let stored = Codeplug::decode(&d.encoded());
    assert_eq!((d.cp.channels[0].rx_hz, stored.channels[0].rx_hz), (439_000_000, 439_000_000));
    // and an edit of the channel's own frequencies is none
    let before = d.cp.clone();
    let steps = d.generation;
    d.cp.channels[0].rx_hz = 446_000_000;
    d.note(before, None);
    assert_eq!((d.cp.channels[0].rx_hz, d.generation), (439_000_000, steps));
}

/// Contacts without a DMR ID, as a qdmr file can bring them, and systems too many for the settings area.
#[test]
fn whatever_a_file_cannot_hold_is_said_when_it_is_saved() {
    use rfcps_core::records::{CallType, Contact};
    let dir = std::env::temp_dir().join(format!("rfcps-lacks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join("to.bin");
    let mut h = harness_with_channel(|_| {});
    let d = h.state_mut().doc.as_mut().unwrap();
    let before = d.cp.clone();
    d.cp.contacts.push(Contact { number: 1, name: "No ID".into(), id: 0, call_type: CallType::Group, timeslot: 0 });
    for n in 1..=3 {
        let mut s = t3_system_with_channel();
        s.number = n;
        s.entries = vec![s.entries[0].clone(); 120];
        d.cp.systems.push(s);
    }
    d.note(before, None);
    h.state_mut().save_to(&to, true);
    h.run();
    h.get_by_label("Saved without some of your changes");
    h.get_by_label("Not in the file: 1 contact. Correct what the Problems list says about it and save again.");
    h.get_by_label("Not in the file: your changes of systems, channel modes and other settings, because the settings area is full. Remove some and save again.");
    click(&mut h, "OK");
    h.get_by_label("Unsaved changes");
    let d = h.state_mut().doc.as_mut().unwrap();
    let before = d.cp.clone();
    d.cp.contacts[0].id = 9;
    d.cp.systems.truncate(1);
    d.cp.systems[0].entries.truncate(1);
    d.note(before, None);
    h.state_mut().save_to(&to, true);
    h.run();
    h.get_by_label("No unsaved changes");
    let file = Codeplug::decode(&Image::from_bytes(&std::fs::read(&to).unwrap()));
    assert_eq!((file.contacts.len(), file.systems.len()), (1, 1));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_channel_is_made_p25_and_its_fields_are_edited() {
    let mut h = harness_with_channel(|_| {});
    assert_eq!(channel(&h).kind(), 0);
    pick(&mut h, "Mode", "P25");
    let c = channel(&h);
    assert_eq!(c.kind(), modes::KIND_P25);
    // The record is the safe stand-in: DMR, receive only. Transmit allowed is the tag's.
    assert!(c.rx_only && c.mode == rfcps_core::records::Mode::Dmr);
    assert!(c.tagged.as_ref().unwrap().tx);
    h.get_by_role_and_label(Role::TextInput, "RX NAC");
    h.get_by_role_and_label(Role::TextInput, "TX NAC");

    retype(&mut h, "RX NAC", "123");
    retype(&mut h, "TX NAC", "456");
    pick(&mut h, "Squelch", "Selective (this radio's calls)");
    let t = channel(&h).tagged.as_ref().unwrap();
    assert_eq!(t.params, Params::P25(P25Conv { squelch: 1, rx_nac: 0x123, tx_nac: 0x456 }));
    // A value that isn't a NAC is not applied.
    retype(&mut h, "RX NAC", "ZZZ");
    assert_eq!(channel(&h).tagged.as_ref().unwrap().params, Params::P25(P25Conv { squelch: 1, rx_nac: 0x123, tx_nac: 0x456 }));
}

#[test]
fn a_channel_is_made_nxdn_and_its_fields_are_edited() {
    let mut h = harness_with_channel(|_| {});
    pick(&mut h, "Mode", "NXDN");
    assert_eq!(channel(&h).kind(), modes::KIND_NXDN);
    pick(&mut h, "Rate", "4800 bit/s");
    retype(&mut h, "RX RAN", "5");
    retype(&mut h, "TX RAN", "9");
    retype(&mut h, "RX RAN", "70"); // above 63: not applied
    let t = channel(&h).tagged.as_ref().unwrap();
    assert_eq!(t.params, Params::Nxdn(NxdnConv { rate9600: false, squelch: 0, rx_ran: 5, tx_ran: 9, tx_key_id: None }));
}

#[test]
fn rx_only_on_a_channel_of_a_kind_is_the_tags_transmit_flag() {
    let mut h = harness_with_channel(|cp| modes::set_kind(&mut cp.channels[0], modes::KIND_P25, rfcps_core::records::Mode::Dmr, &[]));
    assert!(channel(&h).tagged.as_ref().unwrap().tx);
    // "RX Only" is the first checkbox of the form that is labelled so.
    h.get_by_role_and_label(Role::CheckBox, "RX Only").click();
    h.run();
    let c = channel(&h);
    assert!(!c.tagged.as_ref().unwrap().tx);
    assert!(c.rx_only, "the record stays receive only");
}

#[test]
fn going_back_to_fm_removes_the_kind() {
    let mut h = harness_with_channel(|cp| modes::set_kind(&mut cp.channels[0], modes::KIND_NXDN, rfcps_core::records::Mode::Dmr, &[]));
    assert_eq!(channel(&h).kind(), modes::KIND_NXDN);
    pick(&mut h, "Mode", "FM");
    let c = channel(&h);
    assert_eq!((c.kind(), c.mode), (0, rfcps_core::records::Mode::Fm));
    assert!(!c.rx_only, "transmit allowed returns as the record's receive-only bit");
    h.get_by_label("FM");
}

#[test]
fn a_channel_of_a_mode_this_editor_does_not_edit_is_shown_and_kept() {
    let h = harness_with_channel(|cp| {
        cp.channels[0].tagged = Some(Tagged {
            kind: 9,
            system: 2,
            tx: false,
            base_own: false,
            fallback: Fallback::None,
            no_fallback: false,
            params: Params::Unknown,
            raw: Vec::new(),
        });
    });
    assert_eq!(channel(&h).kind(), 9);
    h.get_by_label_contains("this editor does not edit");
    // Nothing about it changed: encoding the open codeplug again leaves the image as it is.
    let doc = h.state().doc.as_ref().unwrap();
    let again = doc.cp.encode(&doc.base);
    assert_eq!(again.bytes(), doc.base.bytes());
}

#[test]
fn the_unit_ids_are_set_on_the_general_tab() {
    let mut h = harness_on_general();
    h.get_by_role_and_label(Role::TextInput, "P25 unit ID");
    type_into(&mut h, "P25 unit ID", "3100001");
    type_into(&mut h, "NXDN unit ID", "70000"); // above 65519: not applied
    let ms = &h.state().doc.as_ref().unwrap().cp.mode_settings;
    assert_eq!((ms.p25_unit_id, ms.nxdn_unit_id), (3_100_001, 0));
    retype(&mut h, "NXDN unit ID", "4242");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.mode_settings.nxdn_unit_id, 4242);
}

#[test]
fn a_channel_is_made_ysf_and_its_fields_are_edited() {
    let mut h = harness_with_channel(|_| {});
    pick(&mut h, "Mode", "YSF");
    assert_eq!(channel(&h).kind(), modes::KIND_YSF);
    retype(&mut h, "TX DG-ID", "12");
    retype(&mut h, "RX DG-ID", "100"); // above 99: not applied
    retype(&mut h, "RX DG-ID", "3");
    pick(&mut h, "TX voice", "VW");
    let t = channel(&h).tagged.as_ref().unwrap();
    assert_eq!(t.params, Params::Ysf(modes::YsfChan { tx_dgid: 12, rx_dgid: 3, tx_vw: true }));
    assert!(t.tx, "a YSF channel starts allowed to transmit");
}

#[test]
fn the_ysf_callsign_is_set_on_the_general_tab() {
    let mut h = harness_on_general();
    h.get_by_role_and_label(Role::TextInput, "YSF callsign");
    type_into(&mut h, "YSF callsign", "TOOLONGCALLSIGN"); // 15 characters: not applied
    assert_eq!(h.state().doc.as_ref().unwrap().cp.mode_settings.ysf_callsign, "");
    retype(&mut h, "YSF callsign", "n0call-1");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.mode_settings.ysf_callsign, "N0CALL-1");
}

// --- Systems: the Systems tab, and a channel on a system ---

use rfcps_core::systems::{self as sys, EntryBody, SysEntry, System, SystemFields};

fn harness_on_systems(tweak: impl FnOnce(&mut Codeplug)) -> H {
    let mut h = harness_with_channel_sized(tweak, 2600.0);
    click_prefix(&mut h, "Systems");
    h
}

fn doc_systems(h: &H) -> &Vec<System> {
    &h.state().doc.as_ref().unwrap().cp.systems
}

#[test]
fn a_system_is_added_edited_and_deleted() {
    let mut h = harness_on_systems(|_| {});
    h.get_by_label_contains("No systems");
    click(&mut h, "Add P25 trunked system");
    assert_eq!(doc_systems(&h).len(), 1);
    // A new system is listen only, with the first free number.
    let s = &doc_systems(&h)[0];
    assert_eq!((s.number, s.tx, s.name.as_str()), (1, false, "System 1"));

    type_into(&mut h, "WACN", "A1B2C");
    type_into(&mut h, "System ID", "3AB");
    retype(&mut h, "Hold on the voice channel (s)", "9");
    match &doc_systems(&h)[0].fields {
        SystemFields::P25Trunk(f) => assert_eq!((f.wacn, f.sysid, f.hold_s), (Some(0xA1B2C), Some(0x3AB), 9)),
        other => panic!("{other:?}"),
    }
    // The transmit side is a choice; "without registering" also sets the system's no-register option.
    pick(&mut h, "Transmit side", "Transmit without registering");
    let s = &doc_systems(&h)[0];
    assert!(s.tx);
    assert!(matches!(&s.fields, SystemFields::P25Trunk(f) if f.no_reg));
    pick(&mut h, "Transmit side", "Listen only");
    assert!(!doc_systems(&h)[0].tx);

    click(&mut h, "Add site");
    click(&mut h, "Add control channel");
    click(&mut h, "Add plan row");
    let e = &doc_systems(&h)[0].entries;
    assert_eq!(e.len(), 3);
    assert!(e.iter().any(|x| matches!(x.body, EntryBody::P25Site { .. })));
    assert!(e.iter().any(|x| matches!(x.body, EntryBody::P25Control { .. }) && x.control));
    assert!(e.iter().any(|x| matches!(x.body, EntryBody::P25Plan { .. })));

    click(&mut h, "Delete system…");
    h.get_by_label_contains("Delete this system?");
    click(&mut h, "Cancel");
    assert_eq!(doc_systems(&h).len(), 1);
    click(&mut h, "Delete system…");
    click(&mut h, "Yes, delete it");
    assert!(doc_systems(&h).is_empty());
}

fn system_with_control() -> System {
    let mut s = System::new(sys::SYSTEM_P25_TRUNK, "Test Net");
    s.number = 1;
    s.entries.push(SysEntry {
        cls: 0,
        group: 0,
        control: true,
        flags: 0,
        body: EntryBody::P25Control { iden: 1, chan_no: 5, rx_hz: 851_012_500, tx_hz: 806_012_500 },
        raw: Vec::new(),
    });
    s
}

#[test]
fn a_blocked_p25_system_is_listen_only_and_says_why() {
    let mut h = harness_on_systems(|_| {});
    click(&mut h, "Add P25 trunked system");
    type_into(&mut h, "System ID", "3AB");
    pick(&mut h, "Transmit side", "Transmit and register");
    assert!(doc_systems(&h)[0].tx && doc_systems(&h)[0].transmits());

    // A WACN in BEE00..BEEFF: the notice names it and what the user chose is kept
    type_into(&mut h, "WACN", "BEE12");
    h.get_by_label_contains("WACN BEE12 is widely used by public safety systems");
    let s = &doc_systems(&h)[0];
    assert!(s.tx && !s.transmits(), "the choice stays, the effect is listen only");

    // The WACN changed to another: it transmits again, with the notice gone
    retype(&mut h, "WACN", "A1B2C");
    assert!(doc_systems(&h)[0].transmits());

    // The system ID 00A is blocked on its own
    retype(&mut h, "System ID", "00A");
    h.get_by_label_contains("System ID 00A is widely used by public safety systems");
    assert!(!doc_systems(&h)[0].transmits());
}

#[test]
fn a_channel_is_put_on_a_system_and_follows_its_control_channel() {
    let mut h = harness_with_channel(|cp| cp.systems.push(system_with_control()));
    pick(&mut h, "Mode", "P25 Trunking");
    let c = channel(&h);
    assert_eq!(c.kind(), modes::KIND_P25_TRUNK);
    // On the first system, its record the control channel's frequencies and a receive-only stand-in.
    assert_eq!(c.tagged.as_ref().unwrap().system, 0);
    assert_eq!((c.rx_hz, c.tx_hz), (851_012_500, 806_012_500));
    assert!(c.rx_only);
    h.get_by_role_and_label(Role::ComboBox, "System");
    click(&mut h, "Follow every group");
    assert!(matches!(&channel(&h).tagged.as_ref().unwrap().params, Params::P25Trunk(p) if p.follow_all));
}

#[test]
fn deleting_a_system_makes_its_channels_plain_and_receive_only() {
    let mut h = harness_on_systems(|cp| {
        cp.systems.push(system_with_control());
        let systems = cp.systems.clone();
        modes::set_kind(&mut cp.channels[0], modes::KIND_P25_TRUNK, rfcps_core::records::Mode::Dmr, &systems);
    });
    assert_eq!(channel(&h).kind(), modes::KIND_P25_TRUNK);
    click(&mut h, "Delete system…");
    h.get_by_label_contains("1 channel on it becomes a plain");
    click(&mut h, "Yes, delete it");
    let c = channel(&h);
    assert_eq!(c.kind(), 0);
    assert!(c.rx_only, "its record held the system's frequencies, so it must not transmit");
}

#[test]
fn save_image_asks_before_it_carries_a_secret_key() {
    use rfcps_core::kv::{self, Entry};
    let mut img = Image::blank();
    let area = kv::encode_area(&[Entry { key: 0x0300, value: vec![1; 19] }], None).unwrap();
    img.bytes_mut()[kv::KV_ADDR..kv::KV_ADDR + kv::KV_SIZE].copy_from_slice(&area);
    let mut app = App::with_ports(Vec::new());
    app.open_image(img.bytes(), "keys.bin".into());
    let mut h = harness_with(app);
    click(&mut h, "Save image…");
    h.get_by_label("Save the secret keys too?");
    h.get_by_label_contains("holds 1 secret key.");
    h.get_by_label("Save without keys");
    h.get_by_label("Include the keys");
    click(&mut h, "Cancel");
    assert!(h.state().confirm_keys.is_none());
}

/// No file holds a key without the person having said so: not one behind the area's entries, not one in an area that can't
/// be read, and not one of the radio's own in a dump of its memory.
#[test]
fn no_key_gets_into_a_saved_file_unasked() {
    use rfcps_core::kv::{self, Entry, KV_ADDR, KV_SIZE};
    const KEY: [u8; 19] = *b"MADE-UP-KEY-1234567";
    let dir = std::env::temp_dir().join(format!("rfcps-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let plain = Entry { key: 1, value: vec![6, 0, 0, 0] };
    let secret = Entry { key: 0x0300, value: KEY.to_vec() };
    let mut cp = Codeplug::decode(&Image::blank());
    let mut c = Channel::new(1, 146_520_000, 146_520_000);
    c.name = "Simplex".into();
    cp.channels.push(c);
    let base = cp.encode(&Image::blank());
    let with = |entries: &[Entry]| {
        let mut b = base.bytes().to_vec();
        b[KV_ADDR..KV_ADDR + KV_SIZE].copy_from_slice(&kv::encode_area(entries, None).unwrap());
        b
    };
    // opens `bytes` as a file, edits it, saves it with `keys` and gives the file, the status and whether it counts as saved
    let save = |bytes: &[u8], keys: bool| {
        let (from, to) = (dir.join("from.bin"), dir.join("to.bin"));
        std::fs::write(&from, bytes).unwrap();
        let mut app = App::with_ports(Vec::new());
        app.open_path(&from);
        let d = app.doc.as_mut().unwrap();
        let before = d.cp.clone();
        d.cp.channels[0].name = "Edited".into();
        d.note(before, None);
        app.save_to(&to, keys);
        let file = std::fs::read(&to).unwrap();
        assert_eq!(Codeplug::decode(&Image::from_bytes(&file)).channels[0].name, "Edited");
        // the bar names the new file, unless that one lacks something
        let d = app.doc.as_mut().unwrap();
        let saved = !d.unsaved();
        assert_eq!(d.source, if saved { &to } else { &from }.display().to_string());
        (file.windows(KEY.len()).any(|w| w == KEY), app.status.clone(), saved)
    };
    // an earlier key behind the entries: nothing is asked, and it is gone
    let mut old = with(std::slice::from_ref(&plain));
    old[KV_ADDR + 900..KV_ADDR + 919].copy_from_slice(&KEY);
    let (held, status, saved) = save(&old, true);
    assert!(!held && saved && status.ends_with("to.bin."), "{status}");
    // a dump of the radio's memory with its own keys
    let mut dump = with(std::slice::from_ref(&plain));
    dump.resize(0x100_0000, 0xFF);
    dump[0x12345..0x12358].copy_from_slice(&KEY);
    assert!(!save(&dump, true).0);
    // a key in use: only when asked for, and a file without it is not the whole codeplug
    let used = with(&[plain.clone(), secret.clone()]);
    let (held, status, saved) = save(&used, false);
    assert!(!held && !saved && status.contains("without its secret key"), "{status}");
    assert!(matches!(save(&used, true), (true, _, true)));
    // an area that can't be read is asked about, and left out whole by default
    let mut damaged = with(&[plain, secret]);
    damaged[KV_ADDR + 9] ^= 1;
    let (held, status, saved) = save(&damaged, false);
    assert!(!held && saved && status.contains("without its settings area, which this editor can't read"), "{status}");
    assert!(save(&damaged, true).0);
    let mut app = App::with_ports(Vec::new());
    app.open_image(&damaged, "damaged.bin".into());
    let mut h = harness_with(app);
    click(&mut h, "Save image…");
    h.get_by_label("Save the settings area too?");
    h.get_by_label("Save without it");
    h.get_by_label("Include it");
    click(&mut h, "Cancel");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A settings area of a later version takes no edits: a system added beside it gets in no file, so the codeplug stays unsaved,
/// and the copy of unsaved work has it at the next start.
#[test]
fn an_edit_no_file_can_hold_stays_unsaved_and_is_kept() {
    use rfcps_core::kv::{self, Entry, KV_ADDR, KV_SIZE, KV_VERSION};
    let dir = std::env::temp_dir().join(format!("rfcps-newer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut cp = Codeplug::decode(&Image::blank());
    let mut c = Channel::new(1, 146_520_000, 146_520_000);
    c.name = "Simplex".into();
    cp.channels.push(c);
    let mut img = cp.encode(&Image::blank());
    let mut area = kv::encode_area(&[Entry { key: 0x7001, value: b"of a later version".to_vec() }], None).unwrap();
    area[4] = KV_VERSION + 1;
    img.bytes_mut()[KV_ADDR..KV_ADDR + KV_SIZE].copy_from_slice(&area);
    let (from, to) = (dir.join("from.bin"), dir.join("to.bin"));
    std::fs::write(&from, img.bytes()).unwrap();
    let start = || {
        let mut app = App::with_ports(Vec::new());
        app.use_drafts(dir.join("drafts"));
        app
    };
    let mut h = harness_with(start());
    h.state_mut().open_path(&from);
    h.state_mut().tab = Tab::Systems;
    h.run();
    h.get_by_label("No unsaved changes");
    click(&mut h, "Add P25 trunked system");
    h.get_by_label("Unsaved changes");
    // asked about before another codeplug takes its place
    click(&mut h, "New");
    h.get_by_label("Start a new codeplug?");
    click(&mut h, "Cancel");
    // a channel's name goes in the file, with the area or without; the system doesn't
    let before = h.state().doc.as_ref().unwrap().cp.clone();
    let d = h.state_mut().doc.as_mut().unwrap();
    d.cp.channels[0].name = "Edited".into();
    d.note(before, None);
    for (keys, held) in [(true, &area[..]), (false, &[0xFF; KV_SIZE][..])] {
        h.state_mut().save_to(&to, keys);
        h.run();
        h.get_by_label("Saved without some of your changes");
        h.get_by_label_contains("Not in the file: systems, channel modes and other settings you added. This codeplug has a settings area from a newer RadioFoundry");
        h.get_by_label("The codeplug still counts as unsaved.");
        click(&mut h, "OK");
        h.get_by_label("Unsaved changes");
        let file = Image::from_bytes(&std::fs::read(&to).unwrap());
        assert_eq!(Codeplug::decode(&file).channels[0].name, "Edited");
        assert!(file.bytes()[KV_ADDR..KV_ADDR + KV_SIZE] == *held);
    }
    // the file for a radio in USB network mode says it too
    h.state_mut().chosen(Choose::ExportTftp(false), vec![dir.join("codeplug.bin")]);
    h.run();
    h.get_by_label_contains("Not in the file: systems, channel modes and other settings you added.");
    click(&mut h, "OK");
    // closed and started again: the system is still there, and still unsaved
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    let mut h = harness_with(start());
    click(&mut h, "Restore");
    let d = h.state_mut().doc.as_mut().unwrap();
    assert!(d.unsaved());
    assert_eq!((d.cp.systems.len(), d.cp.channels[0].name.as_str()), (1, "Edited"));
    assert!(d.encoded().bytes()[KV_ADDR..KV_ADDR + KV_SIZE] == area[..], "and the area is the radio's again");
    h.state_mut().save_to(&to, true);
    h.run();
    click(&mut h, "OK");
    // without the system, the file has everything
    h.state_mut().doc.as_mut().unwrap().cp.systems.clear();
    h.state_mut().doc.as_mut().unwrap().generation += 1;
    h.run();
    h.get_by_label("No unsaved changes");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A file can't hold a zone or a contact without a name: that is said when it is saved, the codeplug stays unsaved, and the copy
/// of unsaved work has them under the name a new one gets.
#[test]
fn a_record_without_a_name_is_not_lost_without_a_word() {
    use rfcps_core::records::{Aprs, CallType, Contact, DtmfContact, Zone};
    let dir = std::env::temp_dir().join(format!("rfcps-nameless-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join("to.bin");
    let start = || {
        let mut app = App::with_ports(Vec::new());
        app.use_drafts(dir.join("drafts"));
        app
    };
    let mut app = start();
    app.new_codeplug();
    let mut h = harness_with(app);
    let edit = |h: &mut H, f: &dyn Fn(&mut Codeplug)| {
        let d = h.state_mut().doc.as_mut().unwrap();
        let before = d.cp.clone();
        f(&mut d.cp);
        d.note(before, None);
        h.run();
    };
    edit(&mut h, &|cp| {
        cp.channels.push(Channel::new(1, 146_520_000, 146_520_000));
        cp.zones.push(Zone { slot: 0, name: "Home".into(), channels: vec![1], last: 0 });
        cp.zones.push(Zone { slot: 1, name: String::new(), channels: vec![1], last: 0 });
    });
    h.state_mut().save_to(&to, true);
    h.run();
    h.get_by_label("Saved without some of your changes");
    h.get_by_label("Not in the file: 1 zone. Correct what the Problems list says about it and save again.");
    h.get_by_label("The codeplug still counts as unsaved.");
    click(&mut h, "OK");
    h.get_by_label("Unsaved changes");
    // the channel, which has no name either, is in the file
    let file = Codeplug::decode(&Image::from_bytes(&std::fs::read(&to).unwrap()));
    assert_eq!((file.channels.len(), file.zones.len()), (1, 1));
    edit(&mut h, &|cp| {
        cp.zones[0].name.clear();
        for n in [1, 2] {
            cp.contacts.push(Contact { number: n, name: String::new(), id: 9 + u32::from(n), call_type: CallType::Group, timeslot: 0 });
        }
        cp.dtmf_contacts.push(DtmfContact { number: 3, name: String::new(), code: "1".into() });
        cp.aprs.push(Aprs::new(1, ""));
    });
    h.state_mut().save_to(&to, true);
    h.run();
    h.get_by_label("Not in the file: 2 zones, 2 contacts, 1 DTMF contact, 1 APRS configuration. Correct what the Problems list says about them and save again.");
    click(&mut h, "OK");
    // closed and started again
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    let mut h = harness_with(start());
    click(&mut h, "Restore");
    let cp = &h.state().doc.as_ref().unwrap().cp;
    let names: Vec<&str> = cp.zones.iter().map(|z| &z.name).chain(cp.contacts.iter().map(|c| &c.name)).map(String::as_str).collect();
    assert_eq!(names, ["Zone 1", "Zone 2", "Contact 1", "Contact 2"]);
    assert_eq!((cp.zones[1].channels.as_slice(), cp.dtmf_contacts[0].name.as_str(), cp.aprs[0].name.as_str()), (&[1][..], "DTMF 3", "APRS 1"));
    // with the names, all of it is in the file
    h.state_mut().save_to(&to, true);
    h.run();
    h.get_by_label("No unsaved changes");
    assert!(h.state().notice.is_none());
    let file = Codeplug::decode(&Image::from_bytes(&std::fs::read(&to).unwrap()));
    assert_eq!((file.zones.len(), file.contacts.len(), file.dtmf_contacts.len(), file.aprs.len()), (2, 2, 1, 1));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What other firmware or a deleted record left in the codeplug is in no saved file, and saving it is no edit.
#[test]
fn a_saved_file_has_the_codeplug_and_nothing_else() {
    const LEFT: [u8; 16] = *b"LEFT-BY-ANOTHER!";
    let dir = std::env::temp_dir().join(format!("rfcps-leftovers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join("to.bin");
    let mut cp = Codeplug::decode(&Image::blank());
    let mut c = Channel::new(1, 146_520_000, 146_520_000);
    c.name = "Simplex".into();
    cp.channels.push(c);
    let clean = cp.encode(&Image::blank());
    let mut img = clean.clone();
    let recs: Vec<_> = (0..60_000).map(|i| rfcps_core::iddb::Record { id: 9_990_000 + i, text: format!("N0{i:06}") }).collect();
    rfcps_core::iddb::write(&mut img, &recs, Default::default()).unwrap();
    // a gap, a channel's slot that is not in use, a password's place
    for at in [0x5800, 0x4000, 0x1408] {
        img.bytes_mut()[at..at + 16].copy_from_slice(&LEFT);
    }
    let holds = |b: &[u8]| b.windows(16).any(|w| w == LEFT);
    let mut app = App::with_ports(Vec::new());
    app.open_image(img.bytes(), "radio".into());
    app.save_to(&to, true);
    let file = std::fs::read(&to).unwrap();
    assert!(!holds(&file) && app.status.ends_with("to.bin."), "{}", app.status);
    assert_eq!((Codeplug::decode(&Image::from_bytes(&file)).channels, rfcps_core::iddb::read(&file)), (cp.channels.clone(), recs));
    let d = app.doc.as_mut().unwrap();
    assert!(!d.unsaved() && !d.dirty() && holds(d.encoded().bytes()), "the open codeplug stays as the radio has it");
    app.chosen(Choose::ExportTftp(true), vec![to.clone()]);
    assert!(!holds(&std::fs::read(&to).unwrap()));
    // the names of a database that was removed don't stay either
    app.doc.as_mut().unwrap().change_iddb(rfcps_core::iddb::erase);
    app.save_to(&to, true);
    assert!(std::fs::read(&to).unwrap() == clean.bytes());
    std::fs::remove_dir_all(&dir).unwrap();
}

// --- DMR Tier III ---

fn t3_system_with_channel() -> System {
    let mut s = System::new(sys::SYSTEM_T3, "T3 Net");
    s.number = 1;
    s.entries.push(SysEntry {
        cls: 0,
        group: 0xFF,
        control: true,
        flags: 0,
        body: EntryBody::T3Channel { lcn: 1, rx_hz: 438_100_000, tx_hz: 443_100_000, cc: None },
        raw: Vec::new(),
    });
    s
}

/// Adds plain channels "Local" (2) and "Backup" (3) to the harness's channel 1.
fn with_two_more(cp: &mut Codeplug) {
    for (n, name) in [(2, "Local"), (3, "Backup")] {
        let mut c = Channel::new(n, 441_000_000, 441_000_000);
        c.name = name.into();
        cp.channels.push(c);
    }
}

#[test]
fn a_systems_fallback_channel_and_sharing_are_set() {
    let mut h = harness_on_systems(|cp| {
        with_two_more(cp);
        cp.systems.push(t3_system_with_channel());
    });
    click_prefix(&mut h, "1  T3 Net");
    assert_eq!((&doc_systems(&h)[0].fallback, doc_systems(&h)[0].sharing), (&Fallback::None, sys::SHARE_IDENTITY));
    pick(&mut h, "Fallback channel", "2  Local");
    retype(&mut h, "Search time before fallback (s)", "45");
    pick(&mut h, "What to send", "Whole system with key");
    let s = &doc_systems(&h)[0];
    assert_eq!((&s.fallback, s.sharing), (&Fallback::Channel(2), sys::SHARE_WHOLE));
    assert!(matches!(&s.fields, SystemFields::T3(f) if f.fallback_hold == 45));
    pick(&mut h, "What to send", "Off");
    pick(&mut h, "Fallback channel", "none");
    assert_eq!((&doc_systems(&h)[0].fallback, doc_systems(&h)[0].sharing), (&Fallback::None, sys::SHARE_OFF));

    // A P25 trunked system has both, and says that the radio doesn't use the fallback yet.
    click(&mut h, "Add P25 trunked system");
    h.get_by_label("Saved for later: the radio doesn't use a fallback channel on P25 yet.");
    pick(&mut h, "Fallback channel", "3  Backup");
    assert_eq!(doc_systems(&h)[1].fallback, Fallback::Channel(3));

    // The systems whose channels stay where they are have no fallback, and no key to send.
    for (add, keys) in [("Add NXDN conventional system", "The scrambler keys are never sent."), ("Add DMR AES-256 system", "The AES keys are never sent.")] {
        click(&mut h, add);
        assert!(h.query_by_role_and_label(Role::ComboBox, "Fallback channel").is_none());
        h.get_by_label_contains(keys);
        pick(&mut h, "What to send", "Whole system");
        assert_eq!(doc_systems(&h).last().unwrap().sharing, sys::SHARE_WHOLE);
    }
}

#[test]
fn a_sharing_level_this_editor_does_not_know_is_shown_and_kept() {
    let mut h = harness_on_systems(|cp| {
        let mut s = t3_system_with_channel();
        s.sharing = 7;
        s.fallback = Fallback::Stale(9);
        cp.systems.push(s);
    });
    click_prefix(&mut h, "1  T3 Net");
    let shown = |h: &H, l: &str| h.get_by_role_and_label(Role::ComboBox, l).accesskit_node().value();
    assert_eq!(shown(&h, "What to send").as_deref(), Some("Unknown (7)"));
    assert_eq!(shown(&h, "Fallback channel").as_deref(), Some("#9 (gone or renamed)"));
    assert_eq!((doc_systems(&h)[0].sharing, &doc_systems(&h)[0].fallback), (7, &Fallback::Stale(9)));
}

#[test]
fn a_trunked_channel_gets_a_fallback_of_its_own_or_none() {
    let mut h = harness_with_channel(|cp| {
        with_two_more(cp);
        cp.systems.push(t3_system_with_channel());
    });
    pick(&mut h, "Mode", "DMR Tier III Trunking");
    let tag = |h: &H| channel(h).tagged.clone().unwrap();
    pick(&mut h, "Fallback channel", "3  Backup");
    assert_eq!(tag(&h).fallback, Fallback::Channel(3));
    // No fallback on this channel hides the list and keeps the choice.
    click(&mut h, "No fallback on this channel");
    assert!(h.query_by_role_and_label(Role::ComboBox, "Fallback channel").is_none());
    assert!(tag(&h).no_fallback && tag(&h).fallback == Fallback::Channel(3));
    click(&mut h, "No fallback on this channel");
    pick(&mut h, "Fallback channel", "The system's");
    assert_eq!(tag(&h).fallback, Fallback::None);
}

#[test]
fn a_tier_iii_system_is_added_edited_and_given_a_key() {
    let mut h = harness_on_systems(|_| {});
    click(&mut h, "Add DMR Tier III system");
    let s = &doc_systems(&h)[0];
    // As in the web editor, a new Tier III system can transmit.
    assert_eq!((s.type_id, s.tx), (sys::SYSTEM_T3, true));
    h.get_by_label("DMR Tier III");

    retype(&mut h, "NET", "9");
    pick(&mut h, "Network model", "Large");
    match &doc_systems(&h)[0].fields {
        SystemFields::T3(f) => assert_eq!((f.model, f.net), (2, 9)),
        other => panic!("{other:?}"),
    }
    // A NET above the model's limit is not applied (Large goes to 15).
    retype(&mut h, "NET", "99");
    match &doc_systems(&h)[0].fields {
        SystemFields::T3(f) => assert_eq!(f.net, 9),
        other => panic!("{other:?}"),
    }
    click(&mut h, "Follow all-calls");
    click(&mut h, "Add channel");
    click(&mut h, "Add site value");
    let s = &doc_systems(&h)[0];
    assert_eq!(s.entries.len(), 1);
    assert!(matches!(s.entries[0].body, EntryBody::T3Channel { lcn: 1, .. }));
    assert!(matches!(&s.fields, SystemFields::T3(f) if f.all_calls && f.sites == vec![0]));

    // No key at first; one is set from 32 hex digits and shown only when asked.
    h.get_by_label("No key.");
    // The key field is masked, so a screen reader says so (a password input).
    h.get_by_role_and_label(Role::PasswordInput, "New key (32 hex digits)").focus();
    h.run();
    h.get_by_role_and_label(Role::PasswordInput, "New key (32 hex digits)").type_text("00112233445566778899AABBCCDDEEFF");
    h.run();
    type_into(&mut h, "PSN (empty for none)", "66051");
    click(&mut h, "Set the key");
    let k = sys::decode_t3_key(doc_systems(&h)[0].secret.as_deref().unwrap()).unwrap();
    assert_eq!((sys::key_hex(&k.key).as_str(), k.psn), ("00112233445566778899AABBCCDDEEFF", 66051));
    h.get_by_label_contains("A key is set");
    assert!(h.query_by_label_contains("00112233445566778899AABBCCDDEEFF").is_none(), "the key is not shown unasked");
    click(&mut h, "Show key");
    h.get_by_label_contains("00112233445566778899AABBCCDDEEFF");
    click(&mut h, "Hide key");
    assert!(h.query_by_label_contains("00112233445566778899AABBCCDDEEFF").is_none());
    click(&mut h, "Remove the key");
    assert!(doc_systems(&h)[0].secret.is_none());
}

#[test]
fn a_tier_iii_channel_is_put_on_a_system_and_may_transmit_as_in_the_web_editor() {
    let mut h = harness_with_channel(|cp| cp.systems.push(t3_system_with_channel()));
    pick(&mut h, "Mode", "DMR Tier III Trunking");
    let c = channel(&h);
    assert_eq!(c.kind(), modes::KIND_T3);
    let t = c.tagged.as_ref().unwrap();
    assert_eq!((t.system, t.tx), (0, true));
    // The record is the control channel's frequencies and a receive-only stand-in.
    assert_eq!((c.rx_hz, c.tx_hz), (438_100_000, 443_100_000));
    assert!(c.rx_only);
    h.get_by_role_and_label(Role::ComboBox, "System");
}

#[test]
fn an_nxdn_system_keeps_scrambler_keys_shown_only_when_asked() {
    let mut h = harness_on_systems(|_| {});
    click(&mut h, "Add NXDN conventional system");
    let s = &doc_systems(&h)[0];
    // Like a Tier III system, a new NXDN system can transmit.
    assert_eq!((s.type_id, s.tx), (sys::SYSTEM_NXDN, true));
    h.get_by_label("NXDN conventional");
    click(&mut h, "Add key");
    click(&mut h, "Add key");
    let ids = |h: &H| doc_systems(h)[0].traffic_keys.iter().map(|k| k.id).collect::<Vec<_>>();
    assert_eq!(ids(&h), vec![0, 1]);
    // A seed is a secret: not shown until asked.
    assert!(h.query_by_role_and_label(Role::TextInput, "Scrambler seed, key 1").is_none());
    click(&mut h, "Show scrambler seeds");
    retype(&mut h, "Scrambler seed, key 1", "4242");
    retype(&mut h, "Scrambler seed, key 2", "0"); // a seed is 1 to 32767: not applied
    assert_eq!(doc_systems(&h)[0].traffic_keys.iter().map(|k| k.seed).collect::<Vec<_>>(), vec![4242, 1]);
    retype(&mut h, "Key ID, key 2", "64"); // a key ID is 0 to 63: not applied
    assert_eq!(ids(&h), vec![0, 1]);
    retype(&mut h, "Key ID, key 2", "0");
    h.get_by_label_contains("Key ID 0 is already used");
    retype(&mut h, "Key ID, key 2", "7");
    assert_eq!(ids(&h), vec![0, 7]);
    // The radio's ID on an NXDN system is a unit ID: up to 65519.
    type_into(&mut h, "This radio's ID on the system", "70000");
    assert_eq!(doc_systems(&h)[0].own_id, 0);
    retype(&mut h, "This radio's ID on the system", "1234");
    assert_eq!(doc_systems(&h)[0].own_id, 1234);
}

#[test]
fn an_nxdn_channel_picks_its_system_and_transmit_key() {
    let mut h = harness_with_channel(|cp| {
        let mut s = System::new(sys::SYSTEM_NXDN, "Net");
        s.traffic_keys = vec![sys::TrafficKey { slot: None, id: 5, seed: 99, flags: 0 }];
        cp.systems.push(s);
    });
    pick(&mut h, "Mode", "NXDN");
    // The system is optional: a new NXDN channel is on none, and sends clear.
    let t = channel(&h).tagged.clone().unwrap();
    assert_eq!(t.system, 0xFF);
    pick(&mut h, "System", "1  Net");
    assert_eq!(channel(&h).tagged.as_ref().unwrap().system, 0);
    pick(&mut h, "Transmit key", "Key 5");
    match &channel(&h).tagged.as_ref().unwrap().params {
        modes::Params::Nxdn(p) => assert_eq!(p.tx_key_id, Some(5)),
        other => panic!("{other:?}"),
    }
    pick(&mut h, "Transmit key", "Clear");
    match &channel(&h).tagged.as_ref().unwrap().params {
        modes::Params::Nxdn(p) => assert_eq!(p.tx_key_id, None),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_aes_system_keeps_aes_keys_shown_only_when_asked() {
    let mut h = harness_on_systems(|_| {});
    click(&mut h, "Add DMR AES-256 system");
    let s = &doc_systems(&h)[0];
    assert_eq!((s.type_id, s.tx), (sys::SYSTEM_AES, true));
    assert_eq!(s.fields, SystemFields::Aes { network: 1 });
    h.get_by_label("DMR AES-256");
    click(&mut h, "Add AES-256 key");
    click(&mut h, "Add AES-256 key");
    let keys = |h: &H| doc_systems(h)[0].aes_keys.clone();
    let ids = |h: &H| keys(h).iter().map(|k| k.id).collect::<Vec<_>>();
    assert_eq!(ids(&h), vec![0, 1]);
    // A new key starts random, and no two are alike
    let (a, b) = (keys(&h)[0].key, keys(&h)[1].key);
    assert!(a != [0u8; 32] && b != [0u8; 32] && a != b);
    // A key is a secret: not shown until asked.
    assert!(h.query_by_role_and_label(Role::TextInput, "AES-256 key, key 1").is_none());
    click(&mut h, "Show AES keys");
    let hex64 = "00112233445566778899AABBCCDDEEFF00112233445566778899AABBCCDDEEFF";
    retype(&mut h, "AES-256 key, key 1", hex64);
    assert_eq!(rfcps_core::systems::key_hex_32(&keys(&h)[0].key), hex64);
    // Not 64 hex digits: not applied
    retype(&mut h, "AES-256 key, key 2", "1234");
    assert_eq!(keys(&h)[1].key, b);
    // Generate replaces a key
    h.get_all_by_label("Generate").next().unwrap().click();
    h.run();
    assert!(keys(&h)[0].key != rfcps_core::systems::parse_key_hex_32(hex64).unwrap());
    // A PI key ID is 0 to 255, and unique in the system
    retype(&mut h, "PI key ID, key 2", "256");
    assert_eq!(ids(&h), vec![0, 1]);
    retype(&mut h, "PI key ID, key 2", "0");
    h.get_by_label_contains("PI key ID 0 is already used");
    retype(&mut h, "PI key ID, key 2", "200");
    assert_eq!(ids(&h), vec![0, 200]);
    retype(&mut h, "Network ID", "9");
    assert_eq!(doc_systems(&h)[0].fields, SystemFields::Aes { network: 9 });
}

#[test]
fn an_aes_channel_picks_its_system_and_key_and_keeps_its_dmr_fields() {
    let mut h = harness_with_channel(|cp| {
        let mut s = System::new(sys::SYSTEM_AES, "Fire");
        s.aes_keys = vec![sys::AesKey { slot: None, id: 12, key: [7; 32], flags: 0 }];
        cp.systems.push(s);
        sys::number_systems(&mut cp.systems);
    });
    pick(&mut h, "Mode", "DMR AES-256");
    let t = channel(&h).tagged.clone().unwrap();
    // It starts on the first AES system, with no key, and transmits (as the web editor starts one)
    assert_eq!((t.kind, t.system, t.tx), (modes::KIND_AES, 0, true));
    assert_eq!(t.params, Params::Aes(modes::AesChan { key_id: None }));
    assert!(channel(&h).rx_only && channel(&h).mode == rfcps_core::records::Mode::Dmr);
    // The DMR fields stay; the FM ones do not
    h.get_by_role_and_label(Role::ComboBox, "Color Code");
    h.get_by_role_and_label(Role::ComboBox, "TX Contact");
    assert!(h.query_by_role_and_label(Role::ComboBox, "Squelch").is_none());
    pick(&mut h, "PI key ID", "Key 12");
    assert_eq!(channel(&h).tagged.as_ref().unwrap().params, Params::Aes(modes::AesChan { key_id: Some(12) }));
    pick(&mut h, "PI key ID", "None");
    assert_eq!(channel(&h).tagged.as_ref().unwrap().params, Params::Aes(modes::AesChan { key_id: None }));
}

#[test]
fn the_recommended_ham_systems_are_added_from_a_site_s_control_channel() {
    let mut h = harness_on_systems(|_| {});
    click(&mut h, "Recommended ham Tier III system…");
    type_into(&mut h, "Control channel RX (MHz)", "438.1");
    // The site number has no default: the site's operator gives it.
    click(&mut h, "Add system");
    assert!(doc_systems(&h).is_empty());
    type_into(&mut h, "Site number (0 to 1022)", "17");
    click(&mut h, "Add system");
    let s = &doc_systems(&h)[0];
    assert_eq!((s.type_id, s.name.as_str(), s.tx), (sys::SYSTEM_T3, "Ham Tier III", true));
    match &s.fields {
        SystemFields::T3(f) => assert_eq!((f.model, f.net, f.color_code, f.register_talkgroups), (3, 1, 1, true)),
        other => panic!("{other:?}"),
    }
    // The control channel's channel number is 4 x site + 1, and its TX is its RX when none is given.
    assert!(matches!(s.entries[0].body, EntryBody::T3Channel { lcn: 69, rx_hz: 438_100_000, tx_hz: 438_100_000, .. }));

    click(&mut h, "Recommended ham P25 system…");
    type_into(&mut h, "Control channel RX (MHz)", "851.0125");
    type_into(&mut h, "Control channel TX (MHz, blank: as RX)", "806.0125");
    type_into(&mut h, "Name for the new system", "Pacific");
    click(&mut h, "Add system");
    let s = &doc_systems(&h)[1];
    assert_eq!((s.type_id, s.name.as_str()), (sys::SYSTEM_P25_TRUNK, "Pacific"));
    assert!(matches!(&s.fields, SystemFields::P25Trunk(f) if f.wacn == Some(0x32350) && f.cc_nac == Some(0x293) && f.skip_enc));
    assert!(matches!(s.entries[0].body, EntryBody::P25Control { rx_hz: 851_012_500, tx_hz: 806_012_500, .. }));

    // Nothing is added without a control channel.
    click(&mut h, "Recommended ham P25 system…");
    assert!(disabled(&h, "Add system"));
    click(&mut h, "Cancel");
    assert_eq!(doc_systems(&h).len(), 2);
}

#[test]
fn a_tx_frequency_in_a_receive_only_band_is_refused_unless_the_rx_is_there() {
    let mut h = harness_with_channel(|_| {});
    let before = channel(&h).tx_hz;
    // The channel's RX is a repeater band: a TX typed in the air band (118 MHz) is not applied.
    type_into(&mut h, "TX MHz", "118.0");
    assert_eq!(channel(&h).tx_hz, before);
    // An RX typed in the air band makes the channel RX only with TX on RX.
    retype(&mut h, "RX MHz", "118.0");
    let c = channel(&h);
    assert_eq!((c.rx_hz, c.tx_hz, c.rx_only), (118_000_000, 118_000_000, true));
}

#[test]
fn an_rx_only_channel_grays_its_transmit_fields_and_keeps_their_values() {
    let mut h = harness_with_channel(|cp| {
        let c = &mut cp.channels[0];
        c.tx_hz = 146_940_000; // an offset repeater pair
        c.tot = 180;
        c.tx_tone = "88.5".into();
        c.vox = true;
        c.rx_only = false;
    });
    let off = |h: &H| {
        let text = |l: &str| h.get_by_role_and_label(Role::TextInput, l).accesskit_node().is_disabled();
        (
            text("TX MHz"),
            h.get_by_role_and_label(Role::ComboBox, "TX Timeout (s)").accesskit_node().is_disabled(),
            // the table has a cell of the same name: the form's is the last
            h.get_all_by_role_and_label(Role::TextInput, "TX tone, channel 1").last().unwrap().accesskit_node().is_disabled(),
            h.get_by_role_and_label(Role::ComboBox, "Power").accesskit_node().is_disabled(),
            h.get_by_label("VOX Allowed").accesskit_node().is_disabled(),
            h.get_by_label("1750 Hz Tone Burst").accesskit_node().is_disabled(),
        )
    };
    // transmitting: every one is open
    assert_eq!(off(&h), (false, false, false, false, false, false));
    click(&mut h, "RX Only");
    assert!(channel(&h).rx_only);
    assert_eq!(off(&h), (true, true, true, true, true, true));
    // The values are kept, and the table's cells are blank and locked
    let c = channel(&h);
    assert_eq!((c.tx_hz, c.tot, c.tx_tone.as_str(), c.vox), (146_940_000, 180, "88.5", true));
    assert!(h.get_by_role_and_label(Role::TextInput, "TX MHz, channel 1").accesskit_node().is_disabled());
    assert!(h.query_by_role_and_label(Role::ComboBox, "Power, channel 1").is_none());
    // RX Only off again: they come back as they were
    click(&mut h, "RX Only");
    assert_eq!(off(&h), (false, false, false, false, false, false));
    let c = channel(&h);
    assert_eq!((c.tx_hz, c.tot, c.tx_tone.as_str(), c.vox), (146_940_000, 180, "88.5", true));
}

#[test]
fn a_tx_frequency_in_a_receive_only_band_stays_open_to_be_corrected() {
    // an import left TX in the air band with RX on a repeater: RX Only, with the TX cell open
    let mut h = harness_with_channel(|cp| {
        let c = &mut cp.channels[0];
        c.tx_hz = 121_500_000;
        rfcps_core::freqs::follow_listen(c);
    });
    assert!(channel(&h).rx_only);
    assert!(!h.get_by_role_and_label(Role::TextInput, "TX MHz").accesskit_node().is_disabled());
    assert!(h.get_by_role_and_label(Role::ComboBox, "TX Timeout (s)").accesskit_node().is_disabled());
    // the RX in the air band: TX is locked
    retype(&mut h, "RX MHz", "118.0");
    assert!(h.get_by_role_and_label(Role::TextInput, "TX MHz").accesskit_node().is_disabled());
}

#[test]
fn a_tone_is_picked_from_the_standard_list_and_searched() {
    let mut h = harness_with_channel(|_| {});
    // only the form has the list button: the table has no room for it
    assert_eq!(h.get_all_by_label("Tones, tx tone, channel 1").count(), 1);
    h.get_by_label("Tones, tx tone, channel 1").click();
    h.step();
    h.run();
    // the list is searchable: D023I is the second entry of the codes
    type_into(&mut h, "Search tones", "D023");
    click(&mut h, "D023I");
    assert_eq!(channel(&h).tx_tone, "D023I");
    // and a tone typed by hand is still taken
    h.get_all_by_role_and_label(Role::TextInput, "TX tone, channel 1").last().unwrap().focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    h.get_all_by_role_and_label(Role::TextInput, "TX tone, channel 1").last().unwrap().type_text("100");
    h.run();
    assert_eq!(channel(&h).tx_tone, "100.0");
}

#[test]
fn the_tx_timeout_is_a_list_of_the_radio_default_and_15_second_steps() {
    let mut h = harness_with_channel(|_| {});
    assert_eq!(channel(&h).tot, 0);
    pick(&mut h, "TX Timeout (s)", "1:30 (90 s)");
    assert_eq!(channel(&h).tot, 90);
    pick(&mut h, "TX Timeout (s)", "45 s");
    assert_eq!(channel(&h).tot, 45);
    pick(&mut h, "TX Timeout (s)", "Radio default");
    assert_eq!(channel(&h).tot, 0);
}

#[test]
fn a_refused_tx_frequency_says_why() {
    let mut h = harness_with_channel(|_| {});
    let before = channel(&h).tx_hz;
    retype(&mut h, "TX MHz", "121.5");
    assert_eq!(channel(&h).tx_hz, before);
    h.get_by_label_contains("121.500 MHz is not a supported transmit frequency.");
    // a usable one does not
    retype(&mut h, "TX MHz", "146.94");
    assert_eq!(channel(&h).tx_hz, 146_940_000);
    assert!(h.query_by_label_contains("not a supported transmit frequency").is_none());
}

#[test]
fn accept_invalid_crc_is_a_dmr_channel_setting() {
    let mut h = harness_with_channel(|_| {});
    pick(&mut h, "Mode", "DMR");
    assert!(!channel(&h).accept_bad_crc);
    click(&mut h, "Accept Invalid CRC");
    assert!(channel(&h).accept_bad_crc);
}

#[test]
fn the_sfr_settings_are_edited_on_a_plain_dmr_channel() {
    const SFR: &str = "Enabled";
    let mut h = harness_with_channel_sized(|_| {}, 2000.0);
    let there = |h: &H, role, label: &str| h.query_by_role_and_label(role, label).is_some();
    assert!(!there(&h, Role::CheckBox, SFR), "an FM channel has none");
    pick(&mut h, "Mode", "DMR");
    assert!(there(&h, Role::CheckBox, SFR) && !there(&h, Role::ComboBox, "Role"), "the rest waits for the check box");
    h.get_by_role_and_label(Role::CheckBox, SFR).click();
    h.run();
    pick(&mut h, "Role", "Standard Repeater");
    pick(&mut h, "Outbound Framing", "BS Sync");
    pick(&mut h, "Inbound Timeslot", "TS2");
    pick(&mut h, "Hang Time", "4 s");
    pick(&mut h, "Outbound Color Code", "Set Separately");
    pick(&mut h, "Color Code Value", "5");
    let c = channel(&h);
    assert_eq!((c.sfr, c.sfr_a, c.sfr_b), (true, 3 | 3 << 3 | 1 << 5 | 2 << 6, 0x80 | 5));
    // one field at a time: the others keep their bits
    pick(&mut h, "Outbound Framing", "Automatic");
    assert_eq!(channel(&h).sfr_a, 3 | 1 << 5 | 2 << 6);
    // cleared, the settings are hidden but kept
    h.get_by_role_and_label(Role::CheckBox, SFR).click();
    h.run();
    assert!(!there(&h, Role::ComboBox, "Role"));
    let c = channel(&h);
    assert_eq!((c.sfr, c.sfr_a, c.sfr_b), (false, 3 | 1 << 5 | 2 << 6, 0x85));
}

#[test]
fn a_channel_has_its_power_saving_roaming_and_location_settings() {
    let mut h = harness_with_channel_sized(|_| {}, 2000.0);
    for l in ["No Power Saving", "Roaming Site", "Use Fixed Location"] {
        click(&mut h, l);
    }
    let c = channel(&h);
    assert!(c.no_eco && c.roam && c.use_location);
    retype(&mut h, "Latitude", "37.7749");
    retype(&mut h, "Longitude", "-122.4194");
    assert_eq!((channel(&h).lat, channel(&h).lon), (37.7749, -122.4194));
    // out of range or not a number: not taken
    retype(&mut h, "Latitude", "91");
    assert_eq!(channel(&h).lat, 37.7749);
    retype(&mut h, "Latitude", "north");
    assert_eq!(channel(&h).lat, 37.7749);
    retype(&mut h, "Latitude", "-33.5");
    // hidden when cleared, and kept
    click(&mut h, "Use Fixed Location");
    assert!(h.query_by_role_and_label(Role::TextInput, "Latitude").is_none());
    let c = channel(&h);
    assert_eq!((c.use_location, c.lat, c.lon), (false, -33.5, -122.4194));
    // the talker alias and the beeps are a DMR channel's
    assert!(h.query_by_label("Talker Alias TS1").is_none() && h.query_by_label("No Beeps").is_none());
}

#[test]
fn a_dmr_channel_has_its_talker_alias_and_beeps() {
    let mut h = harness_with_channel_sized(|_| {}, 2000.0);
    pick(&mut h, "Mode", "DMR");
    pick(&mut h, "Talker Alias TS1", "Text");
    pick(&mut h, "Talker Alias TS2", "APRS and Text");
    click(&mut h, "No Beeps");
    let c = channel(&h);
    assert_eq!((c.alias_ts1, c.alias_ts2, c.no_beep), (2, 3, true));
    // an AES channel keeps them; a P25 one has neither, and no roaming
    pick(&mut h, "Mode", "DMR AES-256");
    h.get_by_role_and_label(Role::ComboBox, "Talker Alias TS1");
    h.get_by_role_and_label(Role::CheckBox, "No Beeps");
    assert!(h.query_by_label("Roaming Site").is_none());
    pick(&mut h, "Mode", "P25");
    assert!(h.query_by_label("Talker Alias TS1").is_none() && h.query_by_label("Roaming Site").is_none());
    h.get_by_role_and_label(Role::CheckBox, "Use Fixed Location");
}

#[test]
fn an_sfr_role_without_a_name_is_shown_and_kept() {
    let tweak = |cp: &mut Codeplug| {
        let c = &mut cp.channels[0];
        c.mode = rfcps_core::records::Mode::Dmr;
        (c.sfr, c.sfr_a) = (true, 6);
    };
    let mut h = harness_with_channel_sized(tweak, 2000.0);
    h.run();
    assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Role").accesskit_node().value().as_deref(), Some("#6"));
    pick(&mut h, "Hang Time", "2 s");
    assert_eq!(channel(&h).sfr_a, 6 | 1 << 6);
}

// --- The filter box over a table ---

/// Channels 1 Alpha (FM, 146.52), 2 Bravo (DMR, calls Local) and 3 Charlie (FM, 446.0), in the zones Home (1) and Away (3).
fn harness_to_filter() -> H {
    harness_with_channel_sized(
        |cp| {
            use rfcps_core::records::{CallType, Contact, Mode, Zone};
            cp.channels[0].name = "Alpha".into();
            let mut b = Channel::new(2, 146_520_000, 146_520_000);
            (b.name, b.mode, b.contact) = ("Bravo".into(), Mode::Dmr, 1);
            let mut c = Channel::new(3, 446_000_000, 446_000_000);
            c.name = "Charlie".into();
            cp.channels.extend([b, c]);
            for (number, name) in [(1, "Local"), (2, "Wide")] {
                cp.contacts.push(Contact { number, name: name.into(), id: 9000 + u32::from(number), call_type: CallType::Group, timeslot: 0 });
            }
            cp.zones.push(Zone { slot: 0, name: "Home".into(), channels: vec![1], last: 0 });
            cp.zones.push(Zone { slot: 1, name: "Away".into(), channels: vec![3], last: 0 });
        },
        1400.0,
    )
}

/// The channels in the table, by number.
fn channel_rows(h: &H) -> Vec<u16> {
    (1..=9).filter(|n| h.query_by_role_and_label(Role::TextInput, &format!("Name, channel {n}")).is_some()).collect()
}

#[test]
fn the_filter_shows_the_channels_with_its_text_in_any_column() {
    let mut h = harness_to_filter();
    for (text, rows) in [("BRAVO", vec![2]), ("146.52", vec![1, 2]), ("dmr", vec![2]), ("local", vec![2]), (" char ", vec![3]), ("zzz", vec![])] {
        retype(&mut h, "Filter", text);
        assert_eq!(channel_rows(&h), rows, "{text:?}");
    }
    h.get_by_label("No rows match the filter.");
    click(&mut h, "Clear the filter");
    assert_eq!(channel_rows(&h), [1, 2, 3]);
    assert!(h.query_by_label("Clear the filter").is_none());
}

#[test]
fn a_row_stays_until_the_filter_changes_and_an_edit_goes_to_the_right_channel() {
    let mut h = harness_to_filter();
    retype(&mut h, "Filter", "charlie");
    retype(&mut h, "Name, channel 3", "Delta");
    let names = |h: &H| h.state().doc.as_ref().unwrap().cp.channels.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&h), ["Alpha", "Bravo", "Delta"]);
    assert_eq!(channel_rows(&h), [3], "still there, though it no longer matches");
    retype(&mut h, "Filter", "charli");
    assert!(channel_rows(&h).is_empty());
}

#[test]
fn a_channel_moved_under_a_filter_is_shown_once() {
    let mut h = harness_to_filter();
    retype(&mut h, "Filter", "bravo");
    h.get_by_role_and_label(Role::TextInput, "Name, channel 2").focus();
    h.run();
    click(&mut h, "Move up");
    assert_eq!(channel_rows(&h), [1]);
}

#[test]
fn pick_all_takes_the_rows_shown_and_a_new_channel_clears_the_filter() {
    let mut h = harness_to_filter();
    retype(&mut h, "Filter", "146.52");
    click(&mut h, "Pick all");
    h.get_by_label("Bulk Edit (2)");
    // the hidden rows keep their checks
    retype(&mut h, "Filter", "bravo");
    click(&mut h, "Pick all");
    h.get_by_label("Bulk Edit (1)");
    click(&mut h, "Add channel");
    assert_eq!(channel_rows(&h), [1, 2, 3, 4]);
}

/// The names of the channels, in the codeplug's order.
fn channel_names(h: &H) -> Vec<(u16, String)> {
    h.state().doc.as_ref().unwrap().cp.channels.iter().map(|c| (c.number, c.name.clone())).collect()
}

fn check(h: &mut H, what: &str) {
    h.get_by_role_and_label(Role::CheckBox, what).click();
    h.run();
}

#[test]
fn delete_takes_the_checked_rows_after_a_question_that_counts_the_hidden_ones() {
    let mut h = harness_to_filter();
    check(&mut h, "Pick channel 1");
    check(&mut h, "Pick channel 3");
    retype(&mut h, "Filter", "charlie");
    click(&mut h, "Delete 2 channels");
    h.get_by_label("Delete 2 channels?");
    h.get_by_label_contains("1 of them not shown");
    click(&mut h, "Cancel");
    assert_eq!(channel_names(&h).len(), 3);
    click(&mut h, "Delete 2 channels");
    click(&mut h, "Yes, delete");
    assert_eq!(channel_names(&h), [(2, "Bravo".to_string())]);
    let cp = &h.state().doc.as_ref().unwrap().cp;
    assert!(cp.zones.iter().all(|z| z.channels.is_empty()));
    click(&mut h, "Undo");
    assert_eq!(channel_names(&h).len(), 3, "one step back");
}

#[test]
fn renumber_closes_the_gap_and_the_selection_and_the_checks_follow() {
    let mut h = harness_to_filter();
    assert!(disabled(&h, "Renumber"), "no gaps");
    // channel 1 is selected; it is deleted without a question
    click(&mut h, "Delete channel");
    h.get_by_role_and_label(Role::TextInput, "Name, channel 3").focus();
    h.run();
    check(&mut h, "Pick channel 3");
    click(&mut h, "Sort by Name");
    click(&mut h, "Renumber");
    assert_eq!(channel_names(&h), [(1, "Bravo".to_string()), (2, "Charlie".to_string())]);
    assert_eq!(h.state().channel, Some(2));
    assert_eq!(h.state().doc.as_ref().unwrap().cp.zones[1].channels, [2]);
    h.get_by_label("Bulk Edit (1)");
    h.get_by_label("Sort by Name, ascending");
}

#[test]
fn move_to_takes_the_checked_rows_to_a_number() {
    let mut h = harness_to_filter();
    check(&mut h, "Pick channel 2");
    check(&mut h, "Pick channel 3");
    click(&mut h, "Move to…");
    h.get_by_label("Move 2 channels to");
    retype(&mut h, "New number", "9");
    click(&mut h, "Move");
    h.get_by_label("Enter a whole number from 1 to 3.");
    retype(&mut h, "New number", "1");
    click(&mut h, "Move");
    let names: Vec<_> = channel_names(&h).into_iter().map(|c| c.1).collect();
    assert_eq!(names, ["Bravo", "Charlie", "Alpha"]);
    assert!(h.query_by_label("New number").is_none());
    assert_eq!(h.state().channel, Some(3), "Alpha is still the one selected");
    // two rows don't fit from the last number: refused, with the nearest one they fit at
    click(&mut h, "Move to…");
    retype(&mut h, "New number", "3");
    click(&mut h, "Move");
    h.get_by_label("They don't fit at that number. The nearest lower one they fit at is 2.");
    let names: Vec<_> = channel_names(&h).into_iter().map(|c| c.1).collect();
    assert_eq!(names, ["Bravo", "Charlie", "Alpha"], "nothing moved");
}

#[test]
fn move_to_takes_the_rows_in_the_order_shown() {
    let mut h = harness_to_filter();
    click(&mut h, "Sort by Name");
    click(&mut h, "Sort by Name, ascending");
    for n in 1..=3 {
        check(&mut h, &format!("Pick channel {n}"));
    }
    click(&mut h, "Move to…");
    click(&mut h, "Move");
    assert_eq!(channel_names(&h), [(1, "Charlie".to_string()), (2, "Bravo".into()), (3, "Alpha".into())]);
    // a free number is taken as it is, and no other row moves
    h.state_mut().doc.as_mut().unwrap().cp.channels[2].number = 9;
    h.state_mut().channel = Some(1);
    h.run();
    for n in [1, 2] {
        check(&mut h, &format!("Pick channel {n}")); // no longer checked: the selected one moves
    }
    click(&mut h, "Move to…");
    retype(&mut h, "New number", "5");
    click(&mut h, "Move");
    assert_eq!(channel_names(&h), [(2, "Bravo".to_string()), (5, "Charlie".into()), (9, "Alpha".into())]);
}

#[test]
fn every_table_has_the_buttons_and_zones_no_renumber() {
    let mut h = harness_to_filter();
    for (tab, one) in [(Tab::Contacts, "contact"), (Tab::Zones, "zone"), (Tab::Lists, "list"), (Tab::Dtmf, "DTMF contact"), (Tab::Aprs, "configuration")] {
        let zones = tab == Tab::Zones;
        h.state_mut().tab = tab;
        h.run();
        for l in [&format!("Delete {one}"), "Move up", "Move down", "Move to…", "Duplicate"] {
            h.get_by_label(l);
        }
        assert_eq!(h.query_by_label("Renumber").is_none(), zones);
    }
    h.state_mut().tab = Tab::Zones;
    h.run();
    click(&mut h, "Move down");
    let zones = |h: &H| h.state().doc.as_ref().unwrap().cp.zones.iter().map(|z| z.name.clone()).collect::<Vec<_>>();
    assert_eq!((zones(&h), h.state().zone), (vec!["Away".to_string(), "Home".to_string()], 1));
    click(&mut h, "Delete zone");
    assert_eq!(zones(&h), ["Away"]);
}

/// The channels in the table from top to bottom.
fn channel_order(h: &H) -> Vec<u16> {
    let y = |n: &u16| h.get_by_role_and_label(Role::TextInput, &format!("Name, channel {n}")).rect().top();
    let mut rows = channel_rows(h);
    rows.sort_by(|a, b| y(a).total_cmp(&y(b)));
    rows
}

#[test]
fn a_heading_sorts_the_rows_then_the_other_way_round_then_not_at_all() {
    let mut h = harness_to_filter();
    let cp = &mut h.state_mut().doc.as_mut().unwrap().cp;
    (cp.channels[0].name, cp.channels[1].name, cp.channels[2].name) = ("bravo".into(), "Charlie".into(), "Alpha".into());
    (cp.channels[0].power, cp.channels[1].power, cp.channels[2].power) = (9, 3, 10);
    (cp.channels[0].rx_tone, cp.channels[1].rx_tone, cp.channels[2].rx_tone) = ("100.0".into(), "".into(), "88.5".into());
    h.run();
    click(&mut h, "Sort by Name");
    assert_eq!(channel_order(&h), [3, 1, 2], "in either case");
    click(&mut h, "Sort by Name, ascending");
    assert_eq!(channel_order(&h), [2, 1, 3]);
    click(&mut h, "Sort by Name, descending");
    assert_eq!(channel_order(&h), [1, 2, 3]);
    click(&mut h, "Sort by Power");
    assert_eq!(channel_order(&h), [2, 1, 3], "Low, High, Max");
    click(&mut h, "Sort by RX Tone");
    assert_eq!(channel_order(&h), [2, 3, 1], "blank first, then by number");
    // only the view: the codeplug keeps its order
    assert_eq!(h.state().doc.as_ref().unwrap().cp.channels.iter().map(|c| c.number).collect::<Vec<_>>(), [1, 2, 3]);
}

#[test]
fn a_sorted_row_stays_in_place_while_it_is_edited() {
    let mut h = harness_to_filter();
    click(&mut h, "Sort by Name");
    click(&mut h, "Sort by Name, ascending");
    assert_eq!(channel_order(&h), [3, 2, 1]);
    retype(&mut h, "Name, channel 3", "Aaa");
    assert_eq!(channel_order(&h), [3, 2, 1]);
    let names = |h: &H| h.state().doc.as_ref().unwrap().cp.channels.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&h), ["Alpha", "Bravo", "Aaa"]);
    // with a filter over it
    retype(&mut h, "Filter", "146.52");
    assert_eq!(channel_order(&h), [2, 1]);
    // moving a channel shows the channels' own order again
    click(&mut h, "Clear the filter");
    assert_eq!(channel_order(&h), [2, 1, 3], "sorted anew");
    click(&mut h, "Move up");
    assert_eq!(channel_order(&h), [1, 2, 3]);
    assert_eq!(names(&h), ["Alpha", "Aaa", "Bravo"]);
}

#[test]
fn contacts_and_dtmf_contacts_sort_by_their_headings() {
    let mut h = harness_to_filter();
    open_tab(&mut h, "Contacts");
    let above = |h: &H, a: &str, b: &str| {
        let y = |l: &str| h.get_by_role_and_label(Role::TextInput, l).rect().top();
        y(a) < y(b)
    };
    click(&mut h, "Sort by DMR ID");
    assert!(above(&h, "Name, contact 1", "Name, contact 2"));
    click(&mut h, "Sort by DMR ID, ascending");
    assert!(above(&h, "Name, contact 2", "Name, contact 1"));
    h.state_mut().tab = Tab::Dtmf;
    h.run();
    for l in ["Sort by #", "Sort by Name", "Sort by Code (0-9, A-D, *, #)"] {
        h.get_by_label(l);
    }
}

#[test]
fn a_contact_the_filter_hides_is_not_deleted() {
    let mut h = harness_to_filter();
    open_tab(&mut h, "Contacts");
    h.get_by_role_and_label(Role::TextInput, "Name, contact 1").focus();
    h.run();
    assert!(!disabled(&h, "Delete contact"));
    retype(&mut h, "Filter", "wide");
    h.run();
    assert!(disabled(&h, "Delete contact"));
    // each table has its own filter
    open_tab(&mut h, "Channels");
    assert_eq!(channel_rows(&h), [1, 2, 3]);
}

#[test]
fn zones_are_filtered_by_their_name_or_a_channel_in_them() {
    let mut h = harness_to_filter();
    h.state_mut().tab = Tab::Zones;
    h.run();
    let zones = |h: &H| ["Home  (1)", "Away  (1)"].map(|z| h.query_all_by_label(z).count() > 0);
    assert_eq!(zones(&h), [true, true]);
    retype(&mut h, "Filter", "home");
    assert_eq!(zones(&h), [true, false]);
    retype(&mut h, "Filter", "charlie");
    assert_eq!(zones(&h), [false, true]);
}

#[test]
fn the_side_lists_sort_by_name_and_by_how_many_are_in_them() {
    let mut h = harness_to_filter();
    {
        let cp = &mut h.state_mut().doc.as_mut().unwrap().cp;
        cp.zones[0].channels = vec![1, 2];
        cp.zones.push(rfcps_core::records::Zone { slot: 2, name: "beach".into(), channels: vec![1, 2, 3], last: 0 });
        for (number, name, contacts) in [(1, "Wide", vec![1, 2]), (2, "Local", vec![1])] {
            cp.rx_lists.push(rfcps_core::records::RxList { number, name: name.into(), contacts });
        }
        cp.aprs = [(1, "Walk"), (2, "Car")].map(|(n, name)| rfcps_core::records::Aprs::new(n, name)).into();
    }
    fn order(h: &H, rows: &[&str]) -> Vec<usize> {
        let mut v: Vec<usize> = (0..rows.len()).collect();
        v.sort_by(|a, b| h.get_by_label(rows[*a]).rect().top().total_cmp(&h.get_by_label(rows[*b]).rect().top()));
        v
    }
    h.state_mut().tab = Tab::Zones;
    h.run();
    let zones = ["Home  (2)", "Away  (1)", "beach  (3)"];
    assert_eq!(order(&h, &zones), [0, 1, 2]);
    click(&mut h, "Sort by Name");
    assert_eq!(order(&h, &zones), [1, 2, 0]);
    click(&mut h, "Sort by Channels");
    assert_eq!(order(&h, &zones), [1, 0, 2]);
    click(&mut h, "Sort by Channels, ascending");
    assert_eq!(order(&h, &zones), [2, 0, 1]);
    // the zone picked is the one clicked, whatever the order, and the codeplug keeps its own
    click(&mut h, "beach  (3)");
    assert_eq!(h.state().zone, 2);
    assert_eq!(h.state().doc.as_ref().unwrap().cp.zones[0].name, "Home");
    // Pick all is there too; moving shows the zones' own order again
    click(&mut h, "Pick all");
    h.get_by_label("Delete 3 zones");
    click(&mut h, "Pick all");
    click(&mut h, "Move up");
    assert_eq!(order(&h, &zones), [0, 2, 1]);

    h.state_mut().tab = Tab::Lists;
    h.run();
    let lists = ["Wide  (2)", "Local  (1)"];
    assert_eq!(order(&h, &lists), [0, 1]);
    click(&mut h, "Sort by Contacts");
    assert_eq!(order(&h, &lists), [1, 0]);
    h.state_mut().tab = Tab::Aprs;
    h.run();
    let aprs = ["1  Walk", "2  Car"];
    click(&mut h, "Sort by Name");
    assert_eq!(order(&h, &aprs), [1, 0]);
    click(&mut h, "Sort by #");
    assert_eq!(order(&h, &aprs), [0, 1]);
}

#[test]
fn another_codeplug_starts_with_no_filter_and_no_checks() {
    let mut h = harness_to_filter();
    click(&mut h, "Pick all");
    retype(&mut h, "Filter", "zzz");
    let img = h.state().doc.as_ref().unwrap().encoded();
    h.state_mut().open_image(img.bytes(), "other.bin".into());
    h.run();
    assert_eq!(channel_rows(&h), [1, 2, 3]);
    assert!(disabled(&h, "Bulk Edit"));
}

// --- The file chooser runs on its own thread ---

#[test]
fn a_file_chooser_does_not_hold_the_window_and_its_answer_is_taken_when_it_comes() {
    let mut h = harness();
    let path = std::env::temp_dir().join(format!("rfcps-chooser-test-{}.bin", std::process::id()));
    std::fs::write(&path, rfcps_core::Image::blank().bytes()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    h.state_mut().chooser = Some((Choose::Open, rx));
    // The chooser is open: the window keeps running, and a second click on Open does not start another chooser.
    h.run();
    h.get_all_by_label("Open image…").next().unwrap().click();
    h.run();
    assert!(h.state().doc.is_none());
    assert!(h.state().chooser.is_some());
    // The answer arrives: the file is opened.
    tx.send(vec![path.clone()]).unwrap();
    h.run();
    assert!(h.state().chooser.is_none());
    assert!(h.state().doc.as_ref().is_some_and(|d| d.from_file));
    // Cancelled (no path): nothing changes.
    let (tx, rx) = std::sync::mpsc::channel();
    h.state_mut().chooser = Some((Choose::Open, rx));
    tx.send(Vec::new()).unwrap();
    h.run();
    assert!(h.state().chooser.is_none());
    assert!(h.state().doc.is_some());
    let _ = std::fs::remove_file(path);
}

// --- DTMF contacts and APRS configurations ---

/// The harness on the tab with this exact label (its name and its count): "APRS" alone would also match the channel
/// form's own APRS row.
fn harness_on_tab(label: &str) -> H {
    let mut h = harness_with_channel_sized(|_| {}, 1800.0);
    click(&mut h, label);
    h
}

#[test]
fn a_dtmf_contact_is_added_edited_and_deleted() {
    let mut h = harness_on_tab("DTMF  0");
    click(&mut h, "Add DTMF contact");
    let doc = |h: &H| h.state().doc.as_ref().unwrap().cp.dtmf_contacts.clone();
    assert_eq!(doc(&h).len(), 1);
    assert_eq!((doc(&h)[0].number, doc(&h)[0].name.as_str(), doc(&h)[0].code.as_str()), (1, "DTMF 1", "1"));
    // The tab names its count, and the table is selected on the new row.
    h.get_by_label_contains("1 of 63 DTMF contacts");
    click(&mut h, "Delete DTMF contact");
    assert!(doc(&h).is_empty());
}

#[test]
fn an_aprs_configuration_is_added_edited_used_by_a_channel_and_deleted() {
    let mut h = harness_on_tab("APRS  0");
    h.get_by_label_contains("No APRS configurations");
    click(&mut h, "Add APRS configuration");
    let aprs = |h: &H| h.state().doc.as_ref().unwrap().cp.aprs.clone();
    assert_eq!((aprs(&h)[0].number, aprs(&h)[0].name.as_str()), (1, "APRS 1"));
    h.get_by_label_contains("No channel uses it");

    retype(&mut h, "SSID", "9");
    retype(&mut h, "Path 1", "wide1-1");
    retype(&mut h, "TX frequency MHz", "144.39");
    retype(&mut h, "Path 2", "TOOLONGCALL"); // not a path: not applied
    click(&mut h, "Beacon silently");
    let a = &aprs(&h)[0];
    assert_eq!((a.ssid, a.path1.as_str(), a.path2.as_str(), a.tx_hz, a.silent), (9, "WIDE1-1", "", 144_390_000, true));

    // A channel picks it from the channel form.
    click_prefix(&mut h, "Channels");
    pick(&mut h, "APRS Configuration", "APRS 1");
    assert_eq!(channel(&h).aprs, 1);
    // one field, on a channel of any mode, and a change of mode keeps the choice
    for mode in ["DMR", "P25", "NXDN", "YSF", "DMR AES-256", "FM"] {
        pick(&mut h, "Mode", mode);
        h.get_by_role_and_label(Role::ComboBox, "APRS Configuration");
        assert_eq!(channel(&h).aprs, 1, "{mode}");
    }
    click(&mut h, "APRS  1"); // the tab, with its count
    h.get_by_label_contains("1 channel uses it");

    // Deleting it clears the channel's choice.
    click(&mut h, "Delete configuration");
    h.get_by_label_contains("1 channel stops using it");
    click(&mut h, "Yes, delete");
    assert!(aprs(&h).is_empty());
    assert_eq!(channel(&h).aprs, 0);
}

#[test]
fn move_up_and_down_trade_numbers_and_the_selection_follows() {
    let mut h = harness_with_channel(|cp| {
        let mut c = Channel::new(2, 446_000_000, 446_000_000);
        c.name = "Second".into();
        cp.channels.push(c);
        cp.zones.push(rfcps_core::records::Zone { slot: 0, name: "Home".into(), channels: vec![2], last: 0 });
    });
    // Channel 1 is first: it can't go up.
    assert!(disabled(&h, "Move up"));
    click(&mut h, "Move down");
    let doc = h.state().doc.as_ref().unwrap();
    let names: Vec<_> = doc.cp.channels.iter().map(|c| (c.number, c.name.as_str())).collect();
    assert_eq!(names, [(1, "Second"), (2, "Simplex")]);
    assert_eq!(doc.cp.zones[0].channels, [1], "the zone keeps the same channel under its new number");
    assert_eq!(h.state().channel, Some(2), "the selection follows the moved channel");
    assert!(disabled(&h, "Move down"));
    click(&mut h, "Move up");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.channels[0].name, "Simplex");
}

#[test]
fn the_channel_form_puts_the_channel_in_a_zone_and_takes_it_out() {
    let mut h = harness_with_channel_sized(|cp| {
        cp.zones.push(rfcps_core::records::Zone { slot: 0, name: "Home".into(), channels: vec![], last: 0 });
    }, 2000.0);
    let zones = |h: &H| h.state().doc.as_ref().unwrap().cp.zones[0].channels.clone();
    click(&mut h, "In zone Home, channel 1");
    assert_eq!(zones(&h), [1]);
    click(&mut h, "In zone Home, channel 1");
    assert!(zones(&h).is_empty());
}

// --- A radio's features: only the modes it runs are offered ---

/// Like `harness_with_channel`, with the codeplug marked as read from a radio with these firmware features.
fn harness_from_radio(features: &str, tweak: impl FnOnce(&mut Codeplug)) -> H {
    let base = Image::blank();
    let mut cp = Codeplug::decode(&base);
    let mut c = Channel::new(1, 146_520_000, 146_520_000);
    c.name = "Simplex".into();
    cp.channels.push(c);
    tweak(&mut cp);
    let img = cp.encode(&base);
    let mut app = App::with_ports(Vec::new());
    app.open_image(img.bytes(), "radio.bin".into());
    app.doc.as_mut().unwrap().radio_features = Some(features.split(',').map(String::from).collect());
    app.channel = Some(1);
    let mut h = Harness::builder().with_size(egui::vec2(1240.0, 1400.0)).build_eframe(move |cc| {
        theme::apply(&cc.egui_ctx);
        app
    });
    h.run();
    h
}

#[test]
fn a_radio_without_the_trunked_modes_says_so_on_the_systems_tab_and_offers_only_what_it_runs() {
    // FM, DMR and conventional P25 only: no system can be added, and P25 is the only extra mode
    let mut h = harness_from_radio("FM,DMR,P25,CPS_FAST", |_| {});
    h.get_by_label_contains("Systems").click();
    h.run();
    h.get_by_label_contains("runs no mode that uses systems");
    assert!(h.query_by_label_contains("Add ").is_none() && h.query_by_label_contains("Recommended ham").is_none());
    h.get_by_label_contains("Channels").click();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Mode").click();
    h.step();
    h.run();
    h.get_by_label("P25");
    for gone in ["NXDN", "T3", "P25T", "AES"] {
        assert!(h.query_by_label(gone).is_none(), "{gone} is offered");
    }
}

#[test]
fn a_radio_that_runs_nxdn_offers_it_and_the_systems_tab_for_its_system() {
    let mut h = harness_from_radio("FM,DMR,NXDN,CPS_FAST", |_| {});
    h.get_by_label_contains("Systems").click();
    h.run();
    h.get_by_label("Add NXDN conventional system");
    for gone in ["Add P25 trunked system", "Add DMR Tier III system", "Add DMR AES-256 system"] {
        assert!(h.query_by_label(gone).is_none(), "{gone} is offered");
    }
}

#[test]
fn a_mode_the_codeplug_already_has_stays_offered_and_is_warned_about() {
    let mut h = harness_from_radio("FM,DMR,CPS_FAST", |cp| {
        modes::set_kind(&mut cp.channels[0], modes::KIND_P25, rfcps_core::records::Mode::Dmr, &[]);
    });
    h.get_by_role_and_label(Role::ComboBox, "Mode").click();
    h.step();
    h.run();
    // the picker shows its current value and lists it again as an entry
    assert_eq!(h.get_all_by_label("P25").count(), 2);
    assert!(h.query_by_label("NXDN").is_none());
    let p = &h.state().problems;
    assert!(p.iter().any(|x| x.message.contains("doesn't run P25")), "{:?}", p.iter().map(|x| &x.message).collect::<Vec<_>>());
}

#[test]
fn a_codeplug_with_no_radio_offers_every_mode() {
    let mut h = harness_with_channel(|_| {});
    h.get_by_label_contains("Systems");
    h.get_by_role_and_label(Role::ComboBox, "Mode").click();
    h.step();
    h.run();
    for m in ["P25", "NXDN", "DMR Tier III Trunking", "P25 Trunking", "DMR AES-256"] {
        h.get_by_label(m);
    }
    assert!(h.state().problems.iter().all(|x| !x.message.contains("doesn't run")));
}

fn open_tab(h: &mut H, prefix: &str) {
    click_prefix(h, prefix);
}

#[test]
fn channels_duplicate_and_bulk_edit_through_the_check_boxes() {
    let mut h = harness_with_doc();
    open_tab(&mut h, "Channels");
    click(&mut h, "Add channel");
    click(&mut h, "Add channel");
    assert_eq!(h.state().doc.as_ref().unwrap().cp.channels.len(), 2);
    // nothing checked: Bulk Edit waits, Duplicate acts on the selected channel
    assert!(disabled(&h, "Bulk Edit"));
    click(&mut h, "Duplicate");
    {
        let ch = &h.state().doc.as_ref().unwrap().cp.channels;
        assert_eq!(ch.len(), 3);
        assert!(ch[2].name.ends_with(" +"), "{}", ch[2].name);
    }
    // check two rows and bulk edit their power
    click(&mut h, "Pick channel 1");
    click(&mut h, "Pick channel 2");
    click(&mut h, "Bulk Edit (2)");
    click(&mut h, "Bulk edit field");
    h.get_all_by_label("RX Tone").last().unwrap().click();
    h.run();
    h.get_by_label("Bulk edit value").click();
    h.get_by_label("Bulk edit value").type_text("nonsense");
    h.run();
    click(&mut h, "Apply");
    // a refused value changes nothing and the form stays open with the reason
    assert!(h.state().doc.as_ref().unwrap().cp.channels.iter().all(|c| c.rx_tone.is_empty()));
    assert!(h.query_by_label_contains("is not a CTCSS tone").is_some());
    // cancel, open it again and give a tone: the two checked channels get it and the third does not
    click(&mut h, "Cancel");
    click(&mut h, "Bulk Edit (2)");
    click(&mut h, "Bulk edit field");
    h.get_all_by_label("RX Tone").last().unwrap().click();
    h.run();
    h.get_by_label("Bulk edit value").click();
    h.get_by_label("Bulk edit value").type_text("100");
    h.run();
    click(&mut h, "Apply");
    let tones: Vec<String> = h.state().doc.as_ref().unwrap().cp.channels.iter().map(|c| c.rx_tone.clone()).collect();
    assert_eq!(tones, vec!["100.0", "100.0", ""]);
    assert!(h.query_by_label("Apply").is_none(), "the form closes");
}

#[test]
fn zones_only_duplicate_and_contacts_bulk_edit() {
    let mut h = harness_with_doc();
    open_tab(&mut h, "Zones");
    click(&mut h, "Add zone");
    // a zone has no field to set on all of them
    assert!(h.query_by_label_contains("Bulk Edit").is_none());
    click(&mut h, "Duplicate");
    {
        let z = &h.state().doc.as_ref().unwrap().cp.zones;
        assert_eq!(z.len(), 2);
        assert!(z[1].name.ends_with(" +"), "{}", z[1].name);
    }
    open_tab(&mut h, "Contacts");
    click(&mut h, "Add contact");
    click(&mut h, "Add contact");
    click(&mut h, "Pick all");
    click(&mut h, "Bulk Edit (2)");
    click(&mut h, "Bulk edit field");
    h.get_all_by_label("Call Type").last().unwrap().click();
    h.run();
    click(&mut h, "Bulk edit value");
    h.get_all_by_label("Private").last().unwrap().click();
    h.run();
    click(&mut h, "Apply");
    let c = &h.state().doc.as_ref().unwrap().cp.contacts;
    assert!(c.iter().all(|c| c.call_type == rfcps_core::records::CallType::Private));
}

#[test]
fn an_import_with_nothing_open_makes_a_codeplug_any_radio_can_be_sent() {
    let mut app = App::with_ports(Vec::new());
    app.run_import("Import CSV tables", "CSV import", |cp| {
        cp.channels.push(rfcps_core::records::Channel::new(1, 146_520_000, 146_520_000));
        Ok(notice::Told::default())
    });
    // not measured against the blank image it started from, which no radio holds
    assert!(app.doc.as_ref().unwrap().from_file);
}

/// The menu offers the sheet to print once a codeplug is open.
#[test]
fn the_export_menu_offers_a_sheet_to_print() {
    let mut h = harness_on_general();
    click(&mut h, "Export");
    h.get_by_label("Sheet to print…");
}

/// Compare says what differs from a file, by name, and changes nothing.
#[test]
fn compare_shows_what_differs_and_changes_nothing() {
    let dir = std::env::temp_dir().join(format!("rfcps-compare-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness_on_general();
    let mut old = h.state().doc.as_ref().unwrap().cp.clone();
    let before = old.clone();
    old.general.radio_name = "OLDNAME".into();
    old.contacts.push(rfcps_core::records::Contact { number: 900, name: "Gone".into(), id: 77, call_type: rfcps_core::records::CallType::Group, timeslot: 0 });
    let p = dir.join("old.bin");
    std::fs::write(&p, old.encode(&rfcps_core::Image::blank()).bytes()).unwrap();
    h.state_mut().chosen(Choose::Compare, vec![p.clone()]);
    h.run();
    h.get_by_label("Compared with a file");
    h.get_by_label("in the file: OLDNAME");
    h.get_by_label("only in the file");
    click(&mut h, "Copy as text");
    h.get_by_label("Copied");
    click(&mut h, "OK");
    assert!(h.query_by_label("Compared with a file").is_none());
    assert_eq!(h.state().doc.as_ref().unwrap().cp.contacts.len(), before.contacts.len());
    assert!(!h.state().doc.as_ref().unwrap().can_undo());
    // the same codeplug, and a file that is none
    std::fs::write(&p, before.encode(&rfcps_core::Image::blank()).bytes()).unwrap();
    h.state_mut().chosen(Choose::Compare, vec![p.clone()]);
    h.run();
    h.get_by_label("The two codeplugs hold the same.");
    click(&mut h, "OK");
    std::fs::write(&p, "hello").unwrap();
    h.state_mut().chosen(Choose::Compare, vec![p]);
    h.run();
    h.get_by_label("Nothing to compare with");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Merge shows what would come, adds it on its button, and Undo takes all of it back.
#[test]
fn merge_shows_what_comes_adds_it_and_can_be_undone() {
    use rfcps_core::records::{Channel, Zone};
    let dir = std::env::temp_dir().join(format!("rfcps-merge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness_on_general();
    {
        let cp = &mut h.state_mut().doc.as_mut().unwrap().cp;
        cp.channels = vec![Channel::new(1, 146_520_000, 146_520_000)];
        cp.channels[0].name = "Calling".into();
        cp.general.radio_name = "N0CALL".into();
    }
    let before = h.state().doc.as_ref().unwrap().cp.clone();
    let mut theirs = rfcps_core::Codeplug::decode(&rfcps_core::Image::blank());
    theirs.channels = vec![Channel::new(1, 146_520_000, 146_520_000), Channel::new(2, 147_000_000, 147_600_000), Channel::new(3, 147_300_000, 147_900_000)];
    for (c, n) in theirs.channels.iter_mut().zip(["Same one", "Calling", "Club"]) {
        c.name = n.into();
    }
    theirs.zones.push(Zone { slot: 0, name: "Hamfest".into(), channels: vec![1, 2, 3], last: 0 });
    theirs.general.radio_name = "N1CALL".into();
    let p = dir.join("club.bin");
    std::fs::write(&p, theirs.encode(&rfcps_core::Image::blank()).bytes()).unwrap();
    let cp = |h: &H| h.state().doc.as_ref().unwrap().cp.clone();

    h.state_mut().chosen(Choose::Merge, vec![p.clone()]);
    h.run();
    h.get_by_label("Merge a codeplug into this one");
    h.get_by_label("2\nChannels");
    h.get_by_label("The channel Calling becomes Calling 2.");
    click(&mut h, "Cancel");
    assert_eq!(cp(&h).channels.len(), 1);

    h.state_mut().chosen(Choose::Merge, vec![p.clone()]);
    h.run();
    click(&mut h, "Merge");
    let after = cp(&h);
    assert_eq!((after.channels.len(), after.zones[0].channels.clone(), after.general.radio_name.as_str()), (3, vec![1, 2, 3], "N0CALL"));
    assert_eq!(h.state().status, "Merged club.bin: 2 channels, 1 zone added.");
    click(&mut h, "Undo");
    assert_eq!((cp(&h).channels, cp(&h).zones.len()), (before.channels.clone(), before.zones.len()));

    // the duplicate, when it is asked for
    h.state_mut().chosen(Choose::Merge, vec![p.clone()]);
    h.run();
    click(&mut h, "Same one  (yours: Calling)");
    h.get_by_label("3\nChannels");
    click(&mut h, "Merge");
    assert_eq!(cp(&h).channels.len(), 4);
    click(&mut h, "Undo");
    // one without a name
    let mut nameless = theirs.clone();
    nameless.channels[0].name.clear();
    std::fs::write(&p, nameless.encode(&rfcps_core::Image::blank()).bytes()).unwrap();
    h.state_mut().chosen(Choose::Merge, vec![p.clone()]);
    h.run();
    h.get_by_label("Channel 1  (yours: Calling)");
    click(&mut h, "Cancel");
    std::fs::write(&p, theirs.encode(&rfcps_core::Image::blank()).bytes()).unwrap();
    // merged without it, a second time there is nothing left to add
    h.state_mut().chosen(Choose::Merge, vec![p.clone()]);
    h.run();
    click(&mut h, "Merge");
    h.state_mut().chosen(Choose::Merge, vec![p.clone()]);
    h.run();
    h.get_by_label("Everything in it is here already, or can't be used.");
    click(&mut h, "Cancel");

    std::fs::write(&p, "hello").unwrap();
    h.state_mut().chosen(Choose::Merge, vec![p]);
    h.run();
    h.get_by_label("Nothing to merge");
    let _ = std::fs::remove_dir_all(&dir);
}
