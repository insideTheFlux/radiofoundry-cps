// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! What differs between two codeplugs that need not come from each other, to read. Records are paired by name first, then by
//! number, and what a record names (a contact, a list, a system) is compared by its name, so another order or numbering is no
//! difference. A key is never shown, only that it differs.

use crate::bulk::POWERS;
use crate::model::Codeplug;
use crate::modes::{self, Fallback, Params};
use crate::problems::Table;
use crate::records::{CallType, Channel, Contact, Mode, RxList, Zone};
use crate::systems::System;
use std::collections::{HashMap, HashSet};

/// A value that differs: which one, and what it is here and there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diff {
    pub field: String,
    pub here: String,
    pub there: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    OnlyHere,
    OnlyThere,
    Differs(Vec<Diff>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub table: Table,
    /// The record's name here, or there if it is only there.
    pub name: String,
    pub what: What,
}

/// The records' values, in the order a form shows them. A value that says nothing for a record is left out.
type Values = Vec<(String, String)>;

fn yes(v: bool) -> String {
    if v { "Yes" } else { "No" }.into()
}

fn or<'a>(s: &'a str, none: &'a str) -> &'a str {
    if s.trim().is_empty() { none } else { s }
}

fn mhz(hz: u64) -> String {
    let s = format!("{}.{:05}", hz / 1_000_000, hz % 1_000_000 / 10);
    s[..s.trim_end_matches('0').len().max(s.len() - 2)].into()
}

fn named<'a>(it: Option<&'a str>, number: u16) -> String {
    match it {
        _ if number == 0 => "None".into(),
        Some(n) if !n.trim().is_empty() => n.trim().into(),
        _ => format!("Number {number}"),
    }
}

fn fallback(cp: &Codeplug, f: &Fallback) -> String {
    match f {
        Fallback::None => "None".into(),
        Fallback::Channel(n) => named(cp.channel(*n).map(|c| c.name.as_str()), *n),
        Fallback::Stale(_) => "One that is gone".into(),
    }
}

fn channel(cp: &Codeplug, c: &Channel) -> Values {
    let mut v: Values = Vec::new();
    let mut put = |k: &str, x: String| v.push((k.into(), x));
    let contact = |n: u16| named(cp.contacts.iter().find(|k| k.number == n).map(|k| k.name.as_str()), n);
    let list = |n: u8| named(cp.rx_lists.iter().find(|l| l.number == n).map(|l| l.name.as_str()), n.into());
    let dmr = c.tagged.is_none() && c.mode == Mode::Dmr;
    let fm = c.tagged.is_none() && !dmr;
    put("Name", c.name.trim().into());
    put("Mode", c.tagged.as_ref().map_or(if dmr { "DMR" } else { "FM" }, |t| modes::kind_name(t.kind)).into());
    put("RX", mhz(c.rx_hz));
    put("TX", mhz(c.tx_hz));
    put("Power", POWERS.iter().find(|(p, _)| *p == c.power).map_or_else(|| c.power.to_string(), |(_, n)| (*n).into()));
    put("TX timeout", if c.tot == 0 { "Radio default".into() } else { format!("{} s", c.tot) });
    put("RX only", yes(c.tagged.as_ref().map_or(c.rx_only, |t| !t.tx)));
    if fm {
        put("RX tone", or(&c.rx_tone, "None").into());
        put("TX tone", or(&c.tx_tone, "None").into());
        put("Bandwidth", format!("{} kHz", c.bw));
        put("Squelch", if c.squelch == 0 { "Radio default".into() } else { c.squelch.to_string() });
        put("Tone burst", yes(c.tone_burst));
    }
    if dmr || c.kind() == modes::KIND_AES {
        put("Color code", c.color_code.to_string());
        put("Timeslot", c.timeslot.to_string());
        put("Invalid CRC accepted", yes(c.accept_bad_crc));
        let alias = |n: u8| ["Off", "APRS", "Text", "Both"].get(usize::from(n)).copied().unwrap_or("?");
        put("Talker alias", format!("{}, {}", alias(c.alias_ts1), alias(c.alias_ts2)));
        put("Direct mode", yes(c.dmo));
        put("Single frequency repeater", if c.sfr { format!("On ({:02X} {:02X})", c.sfr_a, c.sfr_b & 0x8F) } else { "Off".into() });
    }
    if !fm && c.kind() != modes::KIND_YSF {
        put("TX contact", contact(c.contact));
        put("RX group list", list(c.rx_list));
        put("Own ID", if c.dmr_id == 0 { "The radio's".into() } else { c.dmr_id.to_string() });
    }
    if let Some(t) = &c.tagged {
        put("System", modes::channel_system(c, &cp.systems).map_or_else(|| "None".into(), |s| s.name.trim().into()));
        match &t.params {
            Params::P25(p) => {
                put("RX NAC", format!("{:03X}", p.rx_nac));
                put("TX NAC", format!("{:03X}", p.tx_nac));
                put("Squelch", if p.squelch == 0 { "Normal" } else { "Selective" }.into());
            }
            Params::Nxdn(p) => {
                put("RX RAN", p.rx_ran.to_string());
                put("TX RAN", p.tx_ran.to_string());
                put("Rate", if p.rate9600 { "9600" } else { "4800" }.into());
                put("Squelch", if p.squelch == 0 { "RAN" } else { "Selective" }.into());
                put("Transmit key", p.tx_key_id.map_or_else(|| "Clear".into(), |k| format!("Key {k}")));
            }
            Params::Ysf(p) => {
                put("TX DG-ID", p.tx_dgid.to_string());
                put("RX DG-ID", p.rx_dgid.to_string());
                put("TX voice", if p.tx_vw { "VW" } else { "DN" }.into());
            }
            Params::Aes(p) => put("PI key ID", p.key_id.map_or_else(|| "None".into(), |k| k.to_string())),
            Params::P25Trunk(p) => put("Every group followed", yes(p.follow_all)),
            Params::T3 | Params::Unknown => {}
        }
        put("Fallback channel", if t.no_fallback { "None on this channel".into() } else { fallback(cp, &t.fallback) });
    }
    put("Zone scan skip", yes(c.zone_skip));
    put("All-channel scan skip", yes(c.all_skip));
    put("VOX", yes(c.vox));
    put("No power saving", yes(c.no_eco));
    put("No beeps", yes(c.no_beep));
    put("Roaming site", yes(c.roam));
    put("APRS configuration", named(cp.aprs.iter().find(|a| a.number == c.aprs).map(|a| a.name.as_str()), c.aprs.into()));
    put("Location", if c.use_location { format!("{:.4}, {:.4}", c.lat, c.lon) } else { "Not used".into() });
    v
}

fn contact(c: &Contact) -> Values {
    let call = match c.call_type {
        CallType::Group => "Group",
        CallType::Private => "Private",
        CallType::All => "All call",
    };
    let slot = if c.timeslot == 0 { "The channel's".into() } else { c.timeslot.to_string() };
    vec![("Name".into(), c.name.trim().into()), ("ID".into(), c.id.to_string()), ("Call type".into(), call.into()), ("Timeslot".into(), slot)]
}

fn names<'a>(it: impl Iterator<Item = (u16, Option<&'a str>)>) -> Vec<String> {
    it.map(|(n, name)| named(name, n)).collect()
}

fn members_of_zone(cp: &Codeplug, z: &Zone) -> Vec<String> {
    names(z.channels.iter().map(|n| (*n, cp.channel(*n).map(|c| c.name.as_str()))))
}

fn members_of_list(cp: &Codeplug, l: &RxList) -> Vec<String> {
    names(l.contacts.iter().map(|n| (*n, cp.contacts.iter().find(|c| c.number == *n).map(|c| c.name.as_str()))))
}

/// What two lists of names don't share; when they share all, that their order differs.
fn members(field: &str, here: &[String], there: &[String]) -> Option<Diff> {
    if here == there {
        return None;
    }
    let less = |a: &[String], b: &[String]| {
        let mut left: HashMap<&str, usize> = HashMap::new();
        b.iter().for_each(|x| *left.entry(x).or_default() += 1);
        a.iter()
            .filter(|x| match left.get_mut(x.as_str()) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    let (a, b) = (less(here, there), less(there, here));
    if a.is_empty() && b.is_empty() {
        return Some(Diff { field: field.into(), here: "The same, in another order".into(), there: "The same, in another order".into() });
    }
    let text = |x: Vec<String>, all: usize| if x.is_empty() { format!("{all}, none of its own") } else { format!("{all}, also {}", x.join(", ")) };
    Some(Diff { field: field.into(), here: text(a, here.len()), there: text(b, there.len()) })
}

fn system(cp: &Codeplug, s: &System) -> Values {
    let mut v: Values = vec![
        ("Name".into(), s.name.trim().into()),
        ("Type".into(), crate::systems::type_name(s.type_id).into()),
        ("Transmit".into(), yes(s.tx)),
        ("Own ID".into(), if s.own_id == 0 { "The radio's".into() } else { s.own_id.to_string() }),
        ("Needs its key".into(), yes(s.needs_key)),
        ("Sharing".into(), ["Off", "Identity only", "Whole system"].get(usize::from(s.sharing)).copied().unwrap_or("?").into()),
        ("Fallback channel".into(), fallback(cp, &s.fallback)),
        ("Sites and control channels".into(), s.entries.len().to_string()),
    ];
    let keys = s.traffic_keys.len() + s.aes_keys.len();
    v.push(("Keys".into(), keys.to_string()));
    v
}

fn general(cp: &Codeplug) -> Values {
    let (g, m) = (&cp.general, &cp.mode_settings);
    let id = |v: Option<u32>| v.map_or_else(|| "The radio's own".into(), |v| if v == 0 { "Off".into() } else { v.to_string() });
    let tone = |v: Option<bool>| v.map_or("The radio's own", |v| if v { "On" } else { "Off" }).to_string();
    let unit = |v: u32| if v == 0 { "The DMR ID".into() } else { v.to_string() };
    vec![
        ("Radio name".into(), or(&g.radio_name, "None").into()),
        ("DMR ID".into(), if g.dmr_id == 0 { "None".into() } else { g.dmr_id.to_string() }),
        ("Boot text".into(), format!("{} / {}", g.boot_line1.trim(), g.boot_line2.trim())),
        ("Hang time, group and private".into(), format!("{}, {}", g.group_hang, g.private_hang)),
        ("ARS server".into(), id(g.keys.ars_server)),
        ("IP gateway".into(), id(g.keys.ip_gateway)),
        ("APRS destination".into(), id(g.keys.aprs_dmr_dst)),
        ("Call end tone".into(), tone(g.keys.call_end_tone)),
        ("Transmit time-out warning".into(), tone(g.keys.tot_warn_tone)),
        ("Low battery tone".into(), tone(g.keys.battery_tone)),
        ("Transmit denied tone".into(), tone(g.keys.tx_deny_tone)),
        ("P25 unit ID".into(), unit(m.p25_unit_id)),
        ("NXDN unit ID".into(), unit(m.nxdn_unit_id.into())),
        ("YSF callsign".into(), or(&m.ysf_callsign, "None").into()),
    ]
}

/// The fields two records have both with other values, and those only one has.
fn differing(here: Values, there: Values) -> Vec<Diff> {
    let mut there: Vec<Option<(String, String)>> = there.into_iter().map(Some).collect();
    let mut out = Vec::new();
    for (field, a) in here {
        let b = there.iter_mut().find(|x| x.as_ref().is_some_and(|x| x.0 == field)).and_then(Option::take).map(|x| x.1);
        // one that only a channel of this mode has says nothing the mode doesn't
        if let Some(b) = b.filter(|b| *b != a) {
            out.push(Diff { field, here: a, there: b });
        }
    }
    out
}

/// A record to pair: its name, its number and what it is.
type Key = (String, u16, String);
/// The pairs, and what is left of each side.
type Pairs = (Vec<(usize, usize)>, Vec<usize>, Vec<usize>);

fn channel_keys(cp: &Codeplug) -> Vec<Key> {
    cp.channels.iter().map(|c| (c.name.trim().into(), c.number, format!("{} {}", c.rx_hz, c.tx_hz))).collect()
}

fn contact_keys(cp: &Codeplug) -> Vec<Key> {
    cp.contacts.iter().map(|c| (c.name.trim().into(), c.number, format!("{} {:?}", c.id, c.call_type))).collect()
}

fn list_keys(cp: &Codeplug) -> Vec<Key> {
    cp.rx_lists.iter().map(|l| (l.name.trim().into(), l.number.into(), members_of_list(cp, l).join("\n"))).collect()
}

fn aprs_keys(cp: &Codeplug) -> Vec<Key> {
    cp.aprs.iter().map(|a| (a.name.trim().into(), a.number.into(), String::new())).collect()
}

fn system_keys(cp: &Codeplug) -> Vec<Key> {
    cp.systems.iter().map(|s| (s.name.trim().into(), s.number, s.type_id.to_string())).collect()
}

/// Pairs the records of two tables: by name and number, then by a name left on each side, then by a number that is the same
/// thing under another name.

fn pair(here: &[Key], there: &[Key]) -> Pairs {
    let (mut pairs, mut a_used, mut b_used) = (Vec::new(), HashSet::new(), HashSet::new());
    for step in 0..4 {
        for (i, a) in here.iter().enumerate() {
            if a_used.contains(&i) {
                continue;
            }
            let same = |b: &Key| match step {
                0 => a.0 == b.0 && a.1 == b.1,
                1 => a.0 == b.0 && a.2 == b.2,
                2 => a.0 == b.0,
                _ => a.1 == b.1 && a.2 == b.2,
            };
            if let Some(k) = (0..there.len()).find(|k| !b_used.contains(k) && same(&there[*k])) {
                a_used.insert(i);
                b_used.insert(k);
                pairs.push((i, k));
            }
        }
    }
    pairs.sort_unstable();
    let left = |n: usize, used: &HashSet<usize>| (0..n).filter(|i| !used.contains(i)).collect();
    (pairs, left(here.len(), &a_used), left(there.len(), &b_used))
}

/// Everything that differs between the codeplug `here` and `there`, table by table in the order of the tabs. In a table: what
/// differs, then what is only here, then what is only there.
pub fn compare(here: &Codeplug, there: &Codeplug) -> Vec<Row> {
    let mut out = Vec::new();
    let mut g = differing(general(here), general(there));
    if here.general.keys.sig != there.general.keys.sig {
        g.push(Diff { field: "Signaling tones".into(), here: "Differ".into(), there: "Differ".into() });
    }
    if !g.is_empty() {
        out.push(Row { table: Table::General, name: "Radio settings".into(), what: What::Differs(g) });
    }

    // What names a record that only got another name is no difference: a copy of `there` to look names up in, where each paired
    // record has its name here.
    let mut refs = there.clone();
    for (i, k) in pair(&channel_keys(here), &channel_keys(there)).0 {
        refs.channels[k].name.clone_from(&here.channels[i].name);
    }
    for (i, k) in pair(&contact_keys(here), &contact_keys(there)).0 {
        refs.contacts[k].name.clone_from(&here.contacts[i].name);
    }
    for (i, k) in pair(&aprs_keys(here), &aprs_keys(there)).0 {
        refs.aprs[k].name.clone_from(&here.aprs[i].name);
    }
    for (i, k) in pair(&system_keys(here), &system_keys(there)).0 {
        refs.systems[k].name.clone_from(&here.systems[i].name);
    }
    // the lists' keys name their contacts, so after those
    for (i, k) in pair(&list_keys(here), &list_keys(&refs)).0 {
        refs.rx_lists[k].name.clone_from(&here.rx_lists[i].name);
    }
    let refs = &refs;

    let mut table = |table: Table, a: Vec<Key>, b: Vec<Key>, diffs: &dyn Fn(usize, usize) -> Vec<Diff>| {
        let (pairs, only_here, only_there) = pair(&a, &b);
        let name = |k: &Key| if k.0.is_empty() { format!("Number {}", k.1) } else { k.0.clone() };
        for (i, k) in pairs {
            let d = diffs(i, k);
            if !d.is_empty() {
                out.push(Row { table, name: name(&a[i]), what: What::Differs(d) });
            }
        }
        out.extend(only_here.into_iter().map(|i| Row { table, name: name(&a[i]), what: What::OnlyHere }));
        out.extend(only_there.into_iter().map(|k| Row { table, name: name(&b[k]), what: What::OnlyThere }));
    };

    table(Table::Channels, channel_keys(here), channel_keys(there), &|i, k| differing(channel(here, &here.channels[i]), channel(refs, &there.channels[k])));

    let keys = |cp: &Codeplug| cp.zones.iter().enumerate().map(|(i, z)| (z.name.trim().into(), i as u16 + 1, members_of_zone(cp, z).join("\n"))).collect();
    table(Table::Zones, keys(here), keys(refs), &|i, k| {
        let (a, b) = (&here.zones[i], &there.zones[k]);
        let mut d = differing(vec![("Name".into(), a.name.trim().into())], vec![("Name".into(), b.name.trim().into())]);
        d.extend(members("Channels", &members_of_zone(here, a), &members_of_zone(refs, b)));
        d
    });

    table(Table::Contacts, contact_keys(here), contact_keys(there), &|i, k| differing(contact(&here.contacts[i]), contact(&there.contacts[k])));

    let theirs = list_keys(refs).into_iter().zip(&there.rx_lists).map(|(k, l)| (l.name.trim().into(), k.1, k.2)).collect();
    table(Table::RxLists, list_keys(here), theirs, &|i, k| {
        let (a, b) = (&here.rx_lists[i], &there.rx_lists[k]);
        let mut d = differing(vec![("Name".into(), a.name.trim().into())], vec![("Name".into(), b.name.trim().into())]);
        d.extend(members("Contacts", &members_of_list(here, a), &members_of_list(refs, b)));
        d
    });

    let keys = |cp: &Codeplug| cp.dtmf_contacts.iter().map(|c| (c.name.trim().into(), c.number.into(), c.code.clone())).collect();
    table(Table::Dtmf, keys(here), keys(there), &|i, k| {
        let v = |c: &crate::records::DtmfContact| vec![("Name".into(), c.name.trim().into()), ("Code".into(), c.code.clone())];
        differing(v(&here.dtmf_contacts[i]), v(&there.dtmf_contacts[k]))
    });

    table(Table::Aprs, aprs_keys(here), aprs_keys(there), &|i, k| {
        let v = |a: &crate::records::Aprs| -> Values {
            vec![
                ("Name".into(), a.name.trim().into()),
                ("SSID".into(), a.ssid.to_string()),
                ("Position".into(), format!("{:.4}, {:.4}", a.lat, a.lon)),
                ("Fixed position used".into(), yes(a.use_fixed)),
                ("Path".into(), format!("{} {}", a.path1, a.path2)),
                ("Symbol".into(), format!("{}{}", a.sym_table, a.sym_code)),
                ("Comment".into(), or(&a.comment, "None").into()),
                ("TX".into(), if a.tx_hz == 0 { "The radio's".into() } else { mhz(a.tx_hz) }),
                ("300 baud, QSY, silent".into(), format!("{}, {}, {}", yes(a.baud300), yes(a.qsy), yes(a.silent))),
                ("Ambiguity".into(), a.ambiguity.to_string()),
            ]
        };
        differing(v(&here.aprs[i]), v(&there.aprs[k]))
    });

    table(Table::Systems, system_keys(here), system_keys(there), &|i, k| {
        let (a, b) = (&here.systems[i], &there.systems[k]);
        let mut d = differing(system(here, a), system(refs, b));
        let mut other = |field: &str, differs: bool| {
            if differs && !d.iter().any(|x| x.field == field) {
                d.push(Diff { field: field.into(), here: "Differ".into(), there: "Differ".into() });
            }
        };
        other("Settings", a.type_id == b.type_id && a.fields != b.fields);
        let entries = |s: &System| s.entries.iter().map(|e| format!("{:?} {:?} {:?} {:?}", e.cls, e.group, e.control, e.body)).collect::<Vec<_>>();
        other("Sites and control channels", entries(a) != entries(b));
        other("Keys", a.secret != b.secret || a.traffic_keys != b.traffic_keys || a.aes_keys != b.aes_keys);
        d
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bulk::Table as Records;
    use crate::order;
    use crate::records::{Aprs, DtmfContact};
    use crate::Image;

    fn sample() -> Codeplug {
        let mut cp = Codeplug::decode(&Image::blank());
        for n in 1..=5u16 {
            let hz = 440_000_000 + u64::from(n) * 25_000;
            let mut c = Channel::new(n, hz, hz + 5_000_000);
            (c.name, c.mode) = (format!("Ch {n}"), if n > 3 { Mode::Dmr } else { Mode::Fm });
            c.contact = if n > 3 { n - 3 } else { 0 };
            c.rx_list = u8::from(n == 5);
            cp.channels.push(c);
        }
        for n in 1..=3u16 {
            cp.contacts.push(Contact { number: n, name: format!("TG {n}"), id: 3100 + u32::from(n), call_type: CallType::Group, timeslot: 0 });
        }
        cp.rx_lists.push(RxList { number: 1, name: "All".into(), contacts: vec![1, 2, 3] });
        cp.zones.push(Zone { slot: 0, name: "Home".into(), channels: vec![1, 2, 4], last: 0 });
        cp.zones.push(Zone { slot: 1, name: "Trip".into(), channels: vec![3, 5], last: 0 });
        cp.aprs.push(Aprs::new(1, "Car"));
        cp.dtmf_contacts.push(DtmfContact { number: 1, name: "Gate".into(), code: "12".into() });
        cp.systems.push(System::new(crate::systems::SYSTEM_NXDN, "Shop"));
        crate::systems::number_systems(&mut cp.systems);
        cp
    }

    /// The one difference between the sample and what `edit` makes of it.
    fn one(edit: impl Fn(&mut Codeplug)) -> Row {
        let (there, mut here) = (sample(), sample());
        edit(&mut here);
        let mut rows = compare(&here, &there);
        assert_eq!(rows.len(), 1, "{rows:?}");
        let mut back = compare(&there, &here);
        assert_eq!(back.len(), 1);
        match (&rows[0].what, back.remove(0).what) {
            (What::OnlyHere, What::OnlyThere) | (What::OnlyThere, What::OnlyHere) => {}
            (What::Differs(a), What::Differs(b)) => {
                assert!(a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a.here == b.there && a.there == b.here), "{a:?} {b:?}");
            }
            (a, b) => panic!("{a:?} {b:?}"),
        }
        rows.remove(0)
    }

    fn field(r: &Row) -> (String, String, String) {
        let What::Differs(d) = &r.what else { panic!("{r:?}") };
        assert_eq!(d.len(), 1, "{d:?}");
        (d[0].field.clone(), d[0].here.clone(), d[0].there.clone())
    }

    #[test]
    fn another_order_or_numbering_is_no_difference() {
        assert!(compare(&sample(), &sample()).is_empty());
        let mut cp = sample();
        order::move_to(&mut cp, Records::Channels, &[1], 100);
        order::move_to(&mut cp, Records::Contacts, &[1], 50);
        assert!(cp.channel(100).is_some() && cp.contacts.iter().any(|c| c.number == 50));
        cp.zones.swap(0, 1);
        assert_eq!(compare(&cp, &sample()), vec![]);
    }

    #[test]
    fn a_difference_is_told_in_words() {
        let r = one(|cp| cp.channels[3].power = 9);
        assert_eq!((r.table, r.name.as_str(), field(&r)), (Table::Channels, "Ch 4", ("Power".into(), "High".into(), "Default".into())));
        assert_eq!(field(&one(|cp| cp.channels[3].contact = 3)), ("TX contact".into(), "TG 3".into(), "TG 1".into()));
        assert_eq!(field(&one(|cp| cp.channels[3].contact = 0)).1, "None");
        assert_eq!(field(&one(|cp| cp.channels[0].tx_hz = 146_520_000)).1, "146.520");
        assert_eq!(field(&one(|cp| cp.contacts[1].id = 9)), ("ID".into(), "9".into(), "3102".into()));
        assert_eq!(field(&one(|cp| cp.general.dmr_id = 9_990_123)).0, "DMR ID");
        assert_eq!(field(&one(|cp| cp.dtmf_contacts[0].code = "13".into())).0, "Code");
        assert_eq!(field(&one(|cp| cp.aprs[0].tx_hz = 144_390_000)), ("TX".into(), "144.390".into(), "The radio's".into()));
    }

    #[test]
    fn a_renamed_record_is_the_same_one_and_a_new_one_is_not() {
        // its zone, the channels that call it and the lists it is in don't count as changed
        let name = |r: &Row| (r.table, field(r));
        assert_eq!(name(&one(|cp| cp.channels[1].name = "Club".into())), (Table::Channels, ("Name".into(), "Club".into(), "Ch 2".into())));
        assert_eq!(name(&one(|cp| cp.contacts[0].name = "Local".into())), (Table::Contacts, ("Name".into(), "Local".into(), "TG 1".into())));
        assert_eq!(name(&one(|cp| cp.rx_lists[0].name = "Every".into())).0, Table::RxLists);
        assert_eq!(name(&one(|cp| cp.zones[0].name = "House".into())).0, Table::Zones);
        // another name and another frequency at that number: one is new, the other is gone
        let (there, mut here) = (sample(), sample());
        (here.channels[2].name, here.channels[2].rx_hz) = ("New".into(), 145_000_000);
        let rows = compare(&here, &there);
        let what: Vec<(&str, &What)> = rows.iter().filter(|r| r.table == Table::Channels).map(|r| (r.name.as_str(), &r.what)).collect();
        assert_eq!(what, vec![("New", &What::OnlyHere), ("Ch 3", &What::OnlyThere)]);
        assert_eq!(one(|cp| cp.dtmf_contacts.clear()).what, What::OnlyThere);
    }

    #[test]
    fn zones_and_lists_say_who_is_in_only_one() {
        let (_, here, there) = field(&one(|cp| cp.zones[0].channels = vec![1, 2, 5]));
        assert_eq!((here.as_str(), there.as_str()), ("3, also Ch 5", "3, also Ch 4"));
        assert_eq!(field(&one(|cp| cp.zones[0].channels = vec![2, 1, 4])).1, "The same, in another order");
        assert_eq!(field(&one(|cp| cp.rx_lists[0].contacts = vec![1, 2])).1, "2, none of its own");
    }

    #[test]
    fn a_key_is_never_shown() {
        let r = one(|cp| cp.systems[0].secret = Some(vec![0xAB, 0xCD, 0xEF]));
        let text = format!("{r:?}").to_lowercase();
        assert!(text.contains("keys") && !text.contains("abcdef") && !text.contains("171"), "{text}");
    }

    /// Every field a channel has is looked at: changing any one shows.
    #[test]
    fn no_field_of_a_channel_is_forgotten() {
        type Edit = fn(&mut Channel);
        let dmr: [(&str, Edit); 19] = [
            ("rx", |c| c.rx_hz += 12_500), ("tx", |c| c.tx_hz += 12_500), ("tot", |c| c.tot = 60), ("rx only", |c| c.rx_only = !c.rx_only),
            ("color code", |c| c.color_code = 9), ("slot", |c| c.timeslot = 3 - c.timeslot), ("crc", |c| c.accept_bad_crc = true),
            ("alias 1", |c| c.alias_ts1 = 2), ("alias 2", |c| c.alias_ts2 = 1), ("dmo", |c| c.dmo = true), ("sfr", |c| c.sfr = true),
            ("own id", |c| c.dmr_id = 5), ("zone skip", |c| c.zone_skip = true), ("all skip", |c| c.all_skip = true), ("vox", |c| c.vox = true),
            ("eco", |c| c.no_eco = true), ("beep", |c| c.no_beep = true), ("roam", |c| c.roam = true), ("list", |c| c.rx_list = 1),
        ];
        for (what, e) in dmr {
            let r = one(|cp| e(&mut cp.channels[3]));
            assert_eq!(field(&r).0.is_empty(), false, "{what}");
        }
        let fm: [(&str, Edit); 7] = [
            ("rx tone", |c| c.rx_tone = "100.0".into()), ("tx tone", |c| c.tx_tone = "D023N".into()), ("bw", |c| c.bw = 37.5 - c.bw),
            ("squelch", |c| c.squelch = 5), ("burst", |c| c.tone_burst = true), ("aprs", |c| c.aprs = 1),
            ("location", |c| (c.use_location, c.lat) = (true, 51.0)),
        ];
        for (what, e) in fm {
            field(&one(|cp| e(&mut cp.channels[0])));
            let _ = what;
        }
    }
}
