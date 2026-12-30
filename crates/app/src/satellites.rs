// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! The Satellites window: orbit data from AMSAT or a file, the satellites to track, and sending both to the radio (after
//! RadioFoundry's page Satellite TLE Update). The radio keeps them outside its codeplug, so none has to be open.

use crate::download::{self, Download};
use crate::worker::SatMsg;
use crate::writeflow::list;
use crate::{theme, widgets, worker};
use eframe::egui;
use rfcps_core::satellites::{self as sat, Bad, Entry, Tle, SATELLITES};
use rfcps_link::SatStep;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

enum Job {
    Idle,
    Getting(Download),
    /// What it is doing, and the satellites being sent.
    Sending(Receiver<SatMsg>, SatStep, Vec<&'static str>),
}

pub struct Satellites {
    pub open: bool,
    chosen: BTreeSet<u32>,
    /// The orbit data, and where it is from.
    data: Option<(Vec<Tle>, String)>,
    job: Job,
    chooser: Option<Receiver<Vec<PathBuf>>>,
    /// How the last download, file or send ended, and whether that is good news.
    said: Option<(bool, String)>,
    /// Where the choice is kept, and the choice that file holds (no file in tests).
    kept: Option<(PathBuf, BTreeSet<u32>)>,
    pub url: String,
    /// Seconds since 1970, for the age of the orbit data.
    pub clock: fn() -> i64,
}

impl Default for Satellites {
    fn default() -> Self {
        Self {
            open: false,
            chosen: sat::DEFAULT_CHOSEN.into(),
            data: None,
            job: Job::Idle,
            chooser: None,
            said: None,
            kept: None,
            url: sat::BULLETIN.into(),
            clock: || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
        }
    }
}

fn name(id: u32) -> &'static str {
    SATELLITES.iter().find(|s| s.id == id).map_or("", |s| s.name)
}

/// The choice in the file's text; numbers that are no satellite here are left out.
fn read_choice(text: &str) -> Option<BTreeSet<u32>> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let ids = v["chosen"].as_array()?.iter().filter_map(|n| u32::try_from(n.as_u64()?).ok());
    Some(ids.filter(|id| !name(*id).is_empty()).take(sat::MAX_CHOSEN).collect())
}

impl Satellites {
    /// The last result, for the problem report's log.
    pub fn told(&self) -> Option<String> {
        self.said.as_ref().map(|s| s.1.clone())
    }

    /// Takes the choice kept in `path` (if it is there), and keeps it there from now on.
    pub fn keep_choice_in(&mut self, path: PathBuf) {
        if let Some(c) = std::fs::read_to_string(&path).ok().and_then(|t| read_choice(&t)) {
            self.chosen = c;
        }
        self.kept = Some((path, self.chosen.clone()));
    }

    /// Writes the choice when it changed (a failure to write is not worth a message: it lasts for this run).
    fn save_choice(&mut self) {
        let Some((path, kept)) = &mut self.kept else { return };
        if *kept == self.chosen {
            return;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::json!({ "chosen": self.chosen }).to_string();
        if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
            *kept = self.chosen.clone();
        }
    }

    /// Takes a bulletin or a file's orbit data. One that can't be read leaves what was there.
    pub fn load(&mut self, text: &str, from: &str) {
        self.said = match sat::parse(text) {
            Ok(d) => {
                self.data = Some((d, from.into()));
                None
            }
            Err(e) => Some((false, format!("The orbit data from {from} can't be used: {e}."))),
        };
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.chooser {
            let paths = match rx.try_recv() {
                Ok(p) => Some(p),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Vec::new()),
            };
            if let Some(paths) = paths {
                self.chooser = None;
                if let Some(path) = paths.first() {
                    self.open_file(path);
                }
            }
        }
        match &mut self.job {
            Job::Idle => {}
            Job::Getting(d) => {
                let done = d.rx.try_iter().find_map(|m| if let download::Msg::Done(r) = m { Some(r) } else { None });
                match done {
                    Some(Ok(text)) => {
                        self.job = Job::Idle;
                        self.load(&text, "AMSAT");
                    }
                    Some(Err(e)) => {
                        self.job = Job::Idle;
                        self.said = Some((false, format!("No orbit data: {e}. Try again later, or open a file.")));
                    }
                    None => {}
                }
            }
            Job::Sending(rx, step, names) => loop {
                let end = match rx.try_recv() {
                    Ok(SatMsg::Step(s)) => {
                        *step = s;
                        continue;
                    }
                    Ok(SatMsg::Done(r)) => r,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => Err("The send stopped unexpectedly. Send them again.".into()),
                };
                self.said = Some(match end {
                    Ok(()) => {
                        let many = if names.len() == 1 { "satellite" } else { "satellites" };
                        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
                        (true, format!(
                            "The radio now has {} {many}: {}. Its codeplug was not changed. On the radio, open Tools, then Satellite: the passes show once it has the time from its GPS and a position.",
                            names.len(),
                            list(&names)
                        ))
                    }
                    Err(e) => (false, e),
                });
                self.job = Job::Idle;
                break;
            },
        }
    }

    fn open_file(&mut self, path: &std::path::Path) {
        use std::io::Read;
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut bytes = Vec::new();
        // no more than is needed to see that a file is too large
        let read = std::fs::File::open(path).and_then(|f| f.take(sat::MAX_FILE as u64 + 1).read_to_end(&mut bytes));
        match read {
            Ok(n) if n > sat::MAX_FILE => self.said = Some((false, format!("{name} is too large for a file of orbit data."))),
            Ok(_) => self.load(&String::from_utf8_lossy(&bytes), &name),
            Err(e) => self.said = Some((false, format!("Could not read {name}: {e}."))),
        }
    }

    /// What the window says of a satellite's orbit data, and whether it can go to the radio.
    fn state(&self, id: u32, now: i64) -> (bool, String) {
        let Some((data, _)) = &self.data else { return (true, String::new()) };
        let Some(t) = data.iter().find(|t| t.id == id) else { return (false, "not in this data".into()) };
        let age = match t.age_days(now) {
            Ok(0) => "less than a day old".into(),
            Ok(1) => "1 day old".into(),
            Ok(n) => format!("{n} days old"),
            Err(_) => String::new(),
        };
        match t.check(now) {
            Ok(()) => (true, age),
            Err(Bad::Old) => (false, format!("{age}: too old")),
            Err(Bad::Future) => (false, "newer than this computer's date".into()),
            Err(_) => (false, "damaged".into()),
        }
    }

    /// The chosen satellites as they go to the radio, or what has to be done first.
    fn ready(&self, port: &str, now: i64) -> Result<Vec<Entry>, String> {
        let Some((data, _)) = &self.data else { return Err("Download the orbit data or open a file first.".into()) };
        if self.chosen.is_empty() {
            return Err("Check at least one satellite.".into());
        }
        let bad: Vec<String> = self.chosen.iter().filter(|id| !self.state(**id, now).0).map(|id| name(*id).to_string()).collect();
        if !bad.is_empty() {
            return Err(format!("Uncheck {}: there is no orbit data to send for {}.", list(&bad), if bad.len() == 1 { "it" } else { "them" }));
        }
        if port.is_empty() {
            return Err("No port is chosen: close this window and choose the radio's port at the top.".into());
        }
        sat::choose(data, self.chosen.iter().copied(), now).map_err(|e| format!("These can't be sent ({e:?})."))
    }

    /// Draws the window when it is open. `radio` describes the `port` the radio is on.
    pub fn show(&mut self, ctx: &egui::Context, port: &str, radio: &str) {
        if !self.open {
            return;
        }
        self.poll();
        let m = egui::Modal::new(egui::Id::unique("satellites")).show(ctx, |ui| self.body(ui, port, radio));
        if (m.inner || m.should_close()) && !matches!(self.job, Job::Sending(..)) {
            self.open = false;
            self.said = None;
            if let Job::Getting(d) = std::mem::replace(&mut self.job, Job::Idle) {
                d.stop();
            }
        }
        self.save_choice();
    }

    /// Returns whether Close was pressed.
    fn body(&mut self, ui: &mut egui::Ui, port: &str, radio: &str) -> bool {
        let (p, now) = (theme::palette(ui), (self.clock)());
        let muted = |t: String| egui::RichText::new(t).color(p.muted);
        let idle = matches!(self.job, Job::Idle) && self.chooser.is_none();
        ui.set_width(700.0);
        ui.heading("Satellites");
        ui.label("The radio can track FM satellites: it shows when each one passes over you, and corrects the frequencies while it moves. It needs their orbit data for that, which gets less exact every day: send new data every week or two.");

        ui.add_space(6.0);
        ui.strong("1  Orbit data");
        ui.horizontal(|ui| {
            let button = |ui: &egui::Ui, next: bool, text: &str| if next { theme::primary(ui, text, 15.0) } else { egui::Button::new(text) };
            let get = button(ui, self.data.is_none(), "Download from AMSAT");
            if ui.add_enabled(idle, get).clicked() {
                self.said = None;
                self.job = Job::Getting(download::start(self.url.clone(), sat::MAX_FILE as u64, ui.ctx().clone()));
            }
            if ui.add_enabled(idle, egui::Button::new("Open file…")).on_hover_text("A text file with the name and the two lines of orbit data (TLE) of each satellite").clicked() {
                self.said = None;
                self.chooser = Some(widgets::spawn_dialog(ui.ctx().clone(), |d| {
                    d.add_filter("Orbit data (TLE)", &["txt", "tle", "3le"]).pick_file().into_iter().collect()
                }));
            }
            if matches!(self.job, Job::Getting(_)) {
                ui.spinner();
                ui.label("Downloading…");
            } else if let Some((data, from)) = &self.data {
                ui.label(format!("{} satellites from {from}", data.len()));
            }
        });
        ui.label(muted("Download connects to amsat.org once and sends nothing but the request.".into()));

        ui.add_space(6.0);
        ui.strong("2  Satellites");
        ui.label(muted(format!("Up to {}. They replace the ones the radio has now.", sat::MAX_CHOSEN)));
        // the whole list, or what the program's window has room for: a height known before the first frame, so nothing moves
        let row = ui.spacing().interact_size.y + 4.0;
        let room = (ui.ctx().content_rect().height() - 440.0).clamp(140.0, row * (SATELLITES.len() + 1) as f32);
        let frame = egui::Frame::new().stroke(egui::Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(5.0);
        frame.show(ui, |ui| {
            // a bar that is always there, in the color of the text, shows that there are more
            ui.spacing_mut().scroll = egui::style::ScrollStyle { foreground_color: true, ..egui::style::ScrollStyle::solid() };
            egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room).auto_shrink(false).show(ui, |ui| {
                egui::Grid::new("satellites").num_columns(6).striped(true).spacing([18.0, 4.0]).show(ui, |ui| {
                    for h in ["Satellite", "NORAD", "RX MHz", "TX MHz", "Tone", "Orbit data"] {
                        ui.label(muted(h.into()));
                    }
                    ui.end_row();
                    for s in &SATELLITES {
                        let (good, data) = self.state(s.id, now);
                        let mut on = self.chosen.contains(&s.id);
                        let full = self.chosen.len() >= sat::MAX_CHOSEN;
                        // one that is chosen can always be unchecked
                        let r = ui.add_enabled(idle && (on || (good && !full)), egui::Checkbox::new(&mut on, s.name));
                        let r = if good && full { r.on_disabled_hover_text(format!("{} satellites are checked, the most a radio holds.", sat::MAX_CHOSEN)) } else { r };
                        if r.changed() {
                            self.said = None;
                            if on {
                                self.chosen.insert(s.id);
                            } else {
                                self.chosen.remove(&s.id);
                            }
                        }
                        let mhz = |hz: u32| format!("{:.3}", f64::from(hz) / 1e6);
                        ui.label(muted(s.id.to_string()));
                        ui.label(mhz(s.rx_hz));
                        ui.label(mhz(s.tx_hz));
                        ui.label(if s.tone == 0 { "none".into() } else { format!("{:.1}", f64::from(s.tone) / 10.0) });
                        ui.label(egui::RichText::new(data).color(if good { p.muted } else { p.warn }));
                        ui.end_row();
                    }
                });
            });
        });
        ui.label(muted("Not every satellite is switched on all the time: amsat.org lists the ones that work.".into()));

        ui.add_space(6.0);
        ui.strong("3  Radio");
        let ready = self.ready(port, now);
        let mut close = false;
        ui.horizontal(|ui| {
            let text = "Send to radio";
            let send = if ready.is_ok() { theme::primary(ui, text, 15.0) } else { egui::Button::new(text) };
            if ui.add_enabled(idle && ready.is_ok(), send).clicked() {
                if let Ok(set) = &ready {
                    self.said = None;
                    let names = set.iter().map(|e| e.satellite.name).collect();
                    let rx = worker::send_satellites(port.to_string(), set.clone(), ui.ctx().clone());
                    self.job = Job::Sending(rx, SatStep::Checking, names);
                }
            }
            if ui.add_enabled(!matches!(self.job, Job::Sending(..)), egui::Button::new("Close")).clicked() {
                close = true;
            }
            match &self.job {
                Job::Sending(_, step, _) => {
                    ui.spinner();
                    ui.label(match step {
                        SatStep::Checking => "Asking the radio what it can take…",
                        SatStep::Sending => "Sending…",
                        SatStep::ReadingBack => "Reading them back from the radio…",
                    });
                }
                _ => {
                    ui.label(match &ready {
                        Ok(_) => format!("Radio on {radio}"),
                        Err(first) => first.clone(),
                    });
                }
            }
        });
        if let Some((good, text)) = &self.said {
            ui.add_space(4.0);
            ui.colored_label(if *good { p.ok } else { p.bad }, text);
        }
        close
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::{NodeT, Queryable};
    use egui_kittest::Harness;
    use std::sync::mpsc::channel;

    /// 2026-11-14 00:00 UTC, the 318th day of the year.
    const NOW: i64 = 1_794_614_400;

    /// A made-up bulletin of the satellites `ids`, each with the age of its orbit data in days.
    fn bulletin(ids: &[(u32, u32)]) -> String {
        let sum = |l: String| {
            let s: u32 = l.bytes().map(|c| if c.is_ascii_digit() { u32::from(c - b'0') } else { u32::from(c == b'-') }).sum();
            format!("{l}{}\n", s % 10)
        };
        let one = |&(id, age): &(u32, u32)| {
            let l1 = sum(format!("1 {id:05}U 98067A   26{:03}.00000000  .00008559  00000+0  16132-3 0  999", 318 - age));
            let l2 = sum(format!("2 {id:05}  51.6325 282.6584 0007349  20.2588 339.8690 15.4934692059485"));
            format!("{} (x)\n{l1}{l2}", name(id))
        };
        ids.iter().map(one).collect()
    }

    const USUAL: [(u32, u32); 4] = [(25544, 0), (27607, 1), (40931, 160), (43017, 12)];

    struct State {
        st: Satellites,
        port: &'static str,
    }

    fn window(st: Satellites, port: &'static str) -> Harness<'static, State> {
        let mut st = st;
        (st.open, st.clock) = (true, || NOW);
        let mut h = Harness::builder().with_size(egui::vec2(1240.0, 900.0)).build_ui_state(
            |ui, s: &mut State| {
                let ctx = ui.ctx().clone();
                s.st.show(&ctx, s.port, "test port");
            },
            State { st, port },
        );
        h.run_ok();
        h
    }

    fn disabled(h: &Harness<State>, label: &str) -> bool {
        h.get_by_label(label).accesskit_node().is_disabled()
    }

    fn click(h: &mut Harness<State>, label: &str) {
        h.get_by_label(label).click();
        h.run_ok();
    }

    #[test]
    fn the_window_says_what_comes_next_until_all_is_ready() {
        let mut h = window(Satellites::default(), "");
        assert!(disabled(&h, "Send to radio"));
        h.get_by_label("Download the orbit data or open a file first.");
        h.state_mut().st.load(&bulletin(&USUAL), "AMSAT");
        h.run_ok();
        h.get_by_label("4 satellites from AMSAT");
        h.get_by_label("No port is chosen: close this window and choose the radio's port at the top.");
        h.state_mut().port = "ttyX";
        h.run_ok();
        h.get_by_label("Radio on test port");
        assert!(!disabled(&h, "Send to radio"));
        for s in ["ISS", "SO-50", "AO-91"] {
            click(&mut h, s);
        }
        h.get_by_label("Check at least one satellite.");
        assert!(disabled(&h, "Send to radio"));
    }

    #[test]
    fn a_new_satellite_with_a_letter_in_its_number_leaves_the_list_usable() {
        let mut st = Satellites::default();
        st.load(&format!("{}{}", bulletin(&[(25544, 0)]).replace("25544", "A1101"), bulletin(&USUAL)), "AMSAT");
        let h = window(st, "ttyX");
        h.get_by_label("5 satellites from AMSAT");
        assert!(!disabled(&h, "Send to radio"));
    }

    #[test]
    fn each_satellite_says_how_old_its_orbit_data_is_and_one_without_any_can_only_be_unchecked() {
        let mut st = Satellites { chosen: [25544, 40931, 67291].into(), ..Default::default() };
        st.load(&bulletin(&USUAL), "club.tle");
        let mut h = window(st, "ttyX");
        for t in ["less than a day old", "1 day old", "12 days old", "160 days old: too old"] {
            h.get_by_label(t);
        }
        assert_eq!(h.get_all_by_label("not in this data").count(), SATELLITES.len() - USUAL.len());
        h.get_by_label("Uncheck IO-86 and RS95S: there is no orbit data to send for them.");
        assert!(disabled(&h, "Send to radio") && disabled(&h, "PO-101") && !disabled(&h, "SO-50"));
        click(&mut h, "RS95S");
        h.get_by_label("Uncheck IO-86: there is no orbit data to send for it.");
        click(&mut h, "IO-86");
        assert!(disabled(&h, "IO-86") && !disabled(&h, "Send to radio"));
        assert_eq!(h.state().st.ready("ttyX", NOW).unwrap().len(), 1);
    }

    #[test]
    fn a_clock_that_is_behind_and_damaged_data_are_told_apart() {
        let mut st = Satellites::default();
        st.load(&bulletin(&USUAL).replace("2 27607  51", "2 27607  52"), "x");
        assert_eq!(st.state(27607, NOW), (false, "damaged".into()));
        assert_eq!(st.state(25544, NOW - 3 * 86_400), (false, "newer than this computer's date".into()));
    }

    #[test]
    fn no_more_than_a_radio_holds_can_be_checked() {
        let mut h = window(Satellites { chosen: SATELLITES.iter().take(9).map(|s| s.id).collect(), ..Default::default() }, "ttyX");
        assert!(!disabled(&h, "RS95S"));
        click(&mut h, "TEVEL2-7");
        assert!(disabled(&h, "RS95S") && !disabled(&h, "TEVEL2-7") && !disabled(&h, "ISS"));
        assert_eq!(h.state().st.chosen.len(), 10);
        click(&mut h, "ISS");
        assert!(!disabled(&h, "RS95S"));
    }

    #[test]
    fn data_that_cannot_be_used_leaves_what_was_there() {
        let mut st = Satellites::default();
        st.load(&bulletin(&USUAL), "AMSAT");
        st.load("<html>Sign in to the network</html>", "AMSAT");
        assert_eq!(st.said, Some((false, "The orbit data from AMSAT can't be used: it holds no orbit data (TLE).".into())));
        assert_eq!(st.data.as_ref().unwrap().0.len(), 4);
        let dir = std::env::temp_dir().join(format!("rfcps-sat-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, bytes: &[u8]| {
            std::fs::write(dir.join(name), bytes).unwrap();
            dir.join(name)
        };
        st.open_file(&file("big.txt", &vec![b'\n'; sat::MAX_FILE + 1]));
        assert_eq!(st.said, Some((false, "big.txt is too large for a file of orbit data.".into())));
        st.open_file(&dir.join("gone.tle"));
        assert!(st.said.as_ref().unwrap().1.starts_with("Could not read gone.tle: "));
        st.open_file(&file("two.tle", bulletin(&USUAL[..2]).as_bytes()));
        assert_eq!((st.data.as_ref().unwrap().0.len(), st.data.as_ref().unwrap().1.as_str(), &st.said), (2, "two.tle", &None));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_download_that_ends_is_taken_and_one_that_fails_is_said() {
        let ok = "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n";
        let get = |url: String| {
            let mut h = window(Satellites { url, ..Default::default() }, "ttyX");
            h.get_by_label("Download from AMSAT").click();
            h.step();
            for _ in 0..500 {
                h.step();
                if matches!(h.state().st.job, Job::Idle) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            h.run_ok();
            h
        };
        let mut h = get(download::tests::serve(ok, bulletin(&USUAL).into_bytes()));
        h.get_by_label("4 satellites from AMSAT");
        assert!(!disabled(&h, "Send to radio"));
        let failed = get("http://127.0.0.1:1/x".into());
        failed.get_by_label_contains("No orbit data: could not reach http://127.0.0.1:1/x");
        failed.get_by_label("Download the orbit data or open a file first.");
        // closed and opened again, the data is still there
        click(&mut h, "Close");
        assert!(!h.state().st.open);
        h.state_mut().st.open = true;
        h.run_ok();
        h.get_by_label("4 satellites from AMSAT");
    }

    #[test]
    fn a_send_shows_its_steps_and_its_end_and_keeps_the_window_open_until_then() {
        let mut st = Satellites::default();
        st.load(&bulletin(&USUAL), "AMSAT");
        let mut h = window(st, "ttyX");
        let start = |h: &mut Harness<State>, names: &[&'static str]| {
            let (tx, rx) = channel();
            h.state_mut().st.job = Job::Sending(rx, SatStep::Checking, names.to_vec());
            h.step();
            tx
        };
        let tx = start(&mut h, &["ISS", "SO-50", "AO-91"]);
        h.get_by_label("Asking the radio what it can take…");
        for (step, text) in [(SatStep::Sending, "Sending…"), (SatStep::ReadingBack, "Reading them back from the radio…")] {
            tx.send(SatMsg::Step(step)).unwrap();
            h.step();
            h.get_by_label(text);
        }
        assert!(disabled(&h, "Close") && disabled(&h, "ISS") && disabled(&h, "Send to radio") && disabled(&h, "Open file…"));
        h.key_press(egui::Key::Escape);
        h.step();
        h.step();
        assert!(h.state().st.open, "not closed in the middle of a send");
        tx.send(SatMsg::Done(Ok(()))).unwrap();
        h.run_ok();
        h.get_by_label_contains("The radio now has 3 satellites: ISS, SO-50 and AO-91. Its codeplug was not changed.");
        // the next radio
        assert!(!disabled(&h, "Send to radio"));
        let tx = start(&mut h, &["ISS"]);
        tx.send(SatMsg::Done(Err("This radio's firmware has no satellite tracking. Nothing was sent.".into()))).unwrap();
        h.run_ok();
        h.get_by_label("This radio's firmware has no satellite tracking. Nothing was sent.");
        drop(start(&mut h, &["ISS"]));
        h.run_ok();
        h.get_by_label("The send stopped unexpectedly. Send them again.");
        h.key_press(egui::Key::Escape);
        h.run_ok();
        assert!(!h.state().st.open);
    }

    #[test]
    fn the_choice_is_kept_for_the_next_run() {
        let dir = std::env::temp_dir().join(format!("rfcps-sat-choice-{}", std::process::id()));
        let path = dir.join("satellites.json");
        let _ = std::fs::remove_dir_all(&dir);
        let run = |change: &[&str]| {
            let mut st = Satellites::default();
            st.keep_choice_in(path.clone());
            let mut h = window(st, "");
            for c in change {
                click(&mut h, c);
            }
            h.state().st.chosen.iter().copied().collect::<Vec<_>>()
        };
        assert_eq!(run(&[]), [25544, 27607, 43017]);
        assert!(!path.exists(), "nothing was chosen here yet");
        assert_eq!(run(&["ISS", "PO-101"]), [27607, 43017, 43678]);
        assert_eq!(run(&[]), [27607, 43017, 43678]);
        assert_eq!(run(&["SO-50", "AO-91", "PO-101"]), [0; 0]);
        assert_eq!(run(&[]), [0; 0], "none is a choice too");
        // a file that isn't one of ours
        std::fs::write(&path, "{\"chosen\": 7}").unwrap();
        assert_eq!(run(&[]), [25544, 27607, 43017]);
        assert_eq!(read_choice("{\"chosen\": [1, 25544, -2, \"x\", 99999999999, 67291]}"), Some([25544, 67291].into()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Or the first click would land on another satellite.
    #[test]
    fn nothing_moves_after_the_window_opened() {
        for (height, theme) in [(680.0, true), (900.0, false), (1400.0, true)] {
            let mut h = Harness::builder().with_size(egui::vec2(1240.0, height)).with_max_steps(1).build_ui_state(
                |ui, s: &mut State| {
                    let ctx = ui.ctx().clone();
                    s.st.show(&ctx, s.port, "test port");
                },
                State { st: Satellites { clock: || NOW, ..Default::default() }, port: "" },
            );
            if theme {
                theme::apply(&h.ctx);
            }
            h.run_ok();
            h.state_mut().st.open = true;
            // the first frame only measures
            for _ in 0..2 {
                h.step();
            }
            let place = |h: &Harness<State>| ["Satellites", "ISS", "Send to radio"].map(|l| h.get_by_label(l).rect());
            let first = place(&h);
            // but for the rounding to whole pixels
            let same = |h: &Harness<State>| place(h).iter().zip(&first).all(|(a, b)| (a.min - b.min).length() < 2.0);
            assert!(first[0].top() >= 0.0 && first[2].bottom() <= height, "{height}: {first:?}");
            for _ in 0..5 {
                h.step();
                assert!(same(&h), "{height}: {:?}, first {first:?}", place(&h));
            }
            // nor when the orbit data comes, with the longest texts
            h.state_mut().st.load(&bulletin(&USUAL), "AMSAT");
            for clock in [|| NOW, || NOW - 9 * 86_400] {
                h.state_mut().st.clock = clock;
                h.step();
                h.step();
                assert!(same(&h), "{height}: {:?}, first {first:?}", place(&h));
            }
            // the longest result still fits
            let (tx, rx) = channel();
            h.state_mut().st.job = Job::Sending(rx, SatStep::Checking, SATELLITES[2..12].iter().map(|s| s.name).collect());
            tx.send(SatMsg::Done(Ok(()))).unwrap();
            for _ in 0..3 {
                h.step();
            }
            let (top, end) = (place(&h)[0].top(), h.get_by_label_contains("The radio now has 10 satellites").rect().bottom());
            assert!(top >= 0.0 && end <= height, "{height}: from {top} to {end}");
        }
    }

    /// Needs the network (15 KB from amsat.org): `cargo test -p rfcps amsat_net -- --ignored`.
    #[test]
    #[ignore]
    fn amsat_net_bulletin_comes_down_and_most_of_it_can_be_sent() {
        let d = download::start(sat::BULLETIN.into(), sat::MAX_FILE as u64, egui::Context::default());
        let text = d.rx.iter().find_map(|m| if let download::Msg::Done(r) = m { Some(r.unwrap()) } else { None }).unwrap();
        let mut st = Satellites::default();
        st.load(&text, "AMSAT");
        let now = (st.clock)();
        for s in &SATELLITES {
            eprintln!("{} {:?}", s.name, st.state(s.id, now));
        }
        assert!(SATELLITES.iter().filter(|s| st.state(s.id, now).0).count() > 10);
    }
}
