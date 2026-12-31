// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! Another codeplug merged into the open one. It only adds: nothing that is there changes, but that a trunked system gets the
//! sites and control channels it lacks. Ported from RadioFoundry's `site/static/js/codeplug/merge.js` (pull request 2510 at
//! 3918b4088), without its updates of zones that are there.
//!
//! What makes the other codeplug its owner's stays out: the radio's name and IDs, every radio-wide setting, a channel's own DMR
//! ID, a system's radio ID, authentication key and its type's own records, and APRS configurations.

use crate::fields::name_bytes;
use crate::freqs::follow_listen;
use crate::model::Codeplug;
use crate::modes::{self, Fallback, KIND_AES, KIND_YSF};
use crate::problems::Table;
use crate::records::{
    valid_dtmf, CallType, Channel, Contact, Mode, RxList, Stored, Zone, MAX_CHANNELS, MAX_CONTACTS, MAX_DTMF, MAX_RX_LISTS, MAX_ZONES,
};
use crate::systems::{number_systems, EntryBody, SysEntry, System, SystemFields, MAX_ENTRIES, MAX_SYSTEMS, SYSTEM_AES, SYSTEM_NXDN};
use std::collections::{HashMap, HashSet};

const NAME: usize = 16;
const ZONE_CHANNELS: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    EntriesFull,
    SystemUnknown,
    SystemsFull,
    AuthKeys,
    ContactsFull,
    ListsFull,
    NoSystem,
    ChannelsFull,
    OwnIds,
    Aprs,
    NoContact,
    SystemMissing,
    NoTalkgroup,
    Fallback,
    DtmfFull,
    ZonesFull,
    ZoneEmpty,
    ZoneSame,
}

impl Note {
    pub const ALL: [Note; 18] = [
        Note::EntriesFull, Note::SystemUnknown, Note::SystemsFull, Note::AuthKeys, Note::ContactsFull, Note::ListsFull, Note::NoSystem,
        Note::ChannelsFull, Note::OwnIds, Note::Aprs, Note::NoContact, Note::SystemMissing, Note::NoTalkgroup, Note::Fallback, Note::DtmfFull,
        Note::ZonesFull, Note::ZoneEmpty, Note::ZoneSame,
    ];

    pub fn text(self, n: usize) -> String {
        crate::counted::counted(n, match self {
            Note::EntriesFull => "site(s) or control channel(s) did not fit and were left out.",
            Note::SystemUnknown => "system(s) of a type this editor doesn't know were left out.",
            Note::SystemsFull => "system(s) did not fit and were left out.",
            Note::AuthKeys => "authentication key(s) of the other codeplug's owner were left out.",
            Note::ContactsFull => "contact(s) did not fit and were left out.",
            Note::ListsFull => "RX group list(s) did not fit and were left out.",
            Note::NoSystem => "channel(s) had no system to take the frequencies from and were left out.",
            Note::ChannelsFull => "channel(s) did not fit and were left out.",
            Note::OwnIds => "channel(s) had a DMR ID of the owner. They use your radio's.",
            Note::Aprs => "channel(s) had an APRS configuration, which was left out.",
            Note::NoContact => "channel(s) lost the contact they had.\nCheck them before you transmit.",
            Note::SystemMissing => "channel(s) lost the system they had.",
            Note::NoTalkgroup => "DMR channel(s) have nobody to call.\nPTT there calls talkgroup 9. Pick a TX contact first.",
            Note::Fallback => "fallback channel(s) were left out.",
            Note::DtmfFull => "DTMF contact(s) did not fit and were left out.",
            Note::ZonesFull => "zone(s) did not fit and were left out.",
            Note::ZoneEmpty => "zone(s) had no channel left and were left out.",
            Note::ZoneSame => "zone(s) are here already and were left out.",
        })
    }
}

/// A channel of the other codeplug that is here already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Duplicate {
    /// Its number there.
    pub number: u16,
    pub name: String,
    /// The one here.
    pub here: String,
}

pub struct Options<'a> {
    /// The new zone's name when the other codeplug has none.
    pub zone_name: &'a str,
    /// The duplicates to add all the same, by their number there. The others are left out, and zones that hold them get mine.
    pub include: &'a HashSet<u16>,
    /// Also the contacts and RX group lists that no added channel uses.
    pub unused: bool,
}

/// What came of a merge.
#[derive(Clone, Debug, Default)]
pub struct Merged {
    /// How many records were added: channels, zones, contacts, RX group lists, DTMF contacts, systems.
    pub added: [usize; 6],
    /// The systems here that got entries, and how many.
    pub grown: Vec<(String, usize)>,
    /// How many of its contacts, RX group lists, DTMF contacts and systems are records of mine.
    pub mapped: [usize; 4],
    pub renamed: Vec<(Table, String, String)>,
    pub duplicates: Vec<Duplicate>,
    pub notes: Vec<(Note, usize)>,
}

impl Merged {
    /// Whether it changes anything.
    pub fn is_empty(&self) -> bool {
        self.added.iter().all(|n| *n == 0) && self.grown.is_empty()
    }

    fn note(&mut self, n: Note, by: usize) {
        if by == 0 {
            return;
        }
        match self.notes.iter_mut().find(|(k, _)| *k == n) {
            Some((_, c)) => *c += by,
            None => self.notes.push((n, by)),
        }
    }
}

/// The first characters of a name that fit `max` bytes.
fn fit(name: &str, max: usize) -> String {
    let (mut out, mut n) = (String::new(), 0);
    for ch in name.chars() {
        n += name_bytes(ch.encode_utf8(&mut [0; 4]));
        if n > max {
            break;
        }
        out.push(ch);
    }
    out.trim_end().into()
}

/// A name no other record of the table has: as it is, else with the first free digit after it, cut to fit. `taken` gets it.
fn unique_name(name: &str, taken: &mut HashSet<String>) -> String {
    let mut out = fit(name, NAME);
    let mut n = 2;
    while taken.contains(&out) {
        out = format!("{} {n}", fit(name, NAME - n.to_string().len() - 1)).trim_start().into();
        n += 1;
    }
    taken.insert(out.clone());
    out
}

/// Whether a record's name is this one, or what `unique_name` made of it in an earlier merge.
fn named_as(have: &str, name: &str) -> bool {
    if have == fit(name, NAME) {
        return true;
    }
    let Some((_, n)) = have.rsplit_once(' ') else { return false };
    !n.is_empty() && n.len() < NAME && n.bytes().all(|c| c.is_ascii_digit()) && have == format!("{} {n}", fit(name, NAME - n.len() - 1))
}

/// A contact a radio can call. One without an ID would keep the codeplug from being saved.
fn callable(c: &Contact) -> bool {
    c.call_type == CallType::All || (1..=0xFF_FFFF).contains(&c.id)
}

type ContactKey = (CallTypeKey, u32);
type CallTypeKey = u8;

fn contact_key(c: &Contact) -> ContactKey {
    match c.call_type {
        CallType::Group => (0, c.id),
        CallType::Private => (1, c.id),
        CallType::All => (2, 0),
    }
}

fn contact_of(cp: &Codeplug, n: u16) -> Option<&Contact> {
    cp.contacts.iter().find(|c| c.number == n)
}

fn list_of(cp: &Codeplug, n: u8) -> Option<&RxList> {
    cp.rx_lists.iter().find(|l| l.number == n)
}

/// The contact a DMR call on the channel goes to: its own, else the first in its RX group list that isn't private.
fn target<'a>(cp: &'a Codeplug, c: &Channel) -> Option<&'a Contact> {
    contact_of(cp, c.contact)
        .or_else(|| list_of(cp, c.rx_list)?.contacts.iter().filter_map(|n| contact_of(cp, *n)).find(|k| k.call_type != CallType::Private))
}

/// The system a channel names, by its number, if it is there.
fn system_of(cp: &Codeplug, c: &Channel) -> Option<u16> {
    modes::channel_system(c, &cp.systems).map(|s| s.number)
}

/// What makes two channels the same: frequencies, color code, talkgroup and timeslot; on FM the tones and bandwidth in their
/// place, on another mode that mode's settings. `sys` is the system as text, equal for systems that are the same.
fn channel_key(cp: &Codeplug, c: &Channel, sys: String) -> String {
    let tg = target(cp, c);
    let to = tg.map(contact_key);
    let slot = tg.map(|t| t.timeslot).filter(|s| *s != 0).unwrap_or(c.timeslot);
    // the frequencies the editor would keep: a file can give a TX to a channel that only receives
    let mut f = Channel::new(1, c.rx_hz, c.tx_hz);
    follow_listen(&mut f);
    let hz = (f.rx_hz, f.tx_hz);
    let Some(t) = &c.tagged else {
        return if c.mode == Mode::Dmr {
            format!("dmr {hz:?} {to:?} {} {slot}", c.color_code)
        } else {
            format!("fm {hz:?} {:?} {:?} {}", c.rx_tone, c.tx_tone, c.bw)
        };
    };
    let known = modes::known_kind(t.kind);
    let params = if known { modes::encode_params(&t.params, None) } else { modes::tag_params(&t.raw) };
    format!(
        "{} {sys} {:?} {:?} {:?} {:?}",
        t.kind,
        (!known || modes::own_freqs(t.kind)).then_some(hz),
        (!known || t.kind != KIND_YSF).then_some(to),
        (!known || t.kind == KIND_AES).then_some((c.color_code, slot)),
        params.unwrap_or_default()
    )
}

fn plain(e: &SysEntry) -> SysEntry {
    SysEntry { raw: Vec::new(), ..e.clone() }
}

/// The keys a conventional system holds, without the places they are stored at, to compare. Never shown.
fn keys(s: &System) -> Vec<(u16, Vec<u8>, u8)> {
    let scrambler = s.traffic_keys.iter().map(|k| (k.id, k.seed.to_le_bytes().to_vec(), k.flags));
    scrambler.chain(s.aes_keys.iter().map(|k| (k.id.into(), k.key.to_vec(), k.flags))).collect()
}

/// The entries `theirs` has and `s` lacks, when they are the same P25 trunked system: its sites are numbered on from those of
/// `s`. `None` when that can't be told (either takes any WACN or system ID, and they share no control channel) or their channel
/// plans differ.
fn p25_entries(s: &System, entries: &[SysEntry], theirs: &System) -> Option<Vec<SysEntry>> {
    let of = |e: &[SysEntry], cls: u8| -> Vec<SysEntry> { e.iter().filter(|e| e.cls == cls).cloned().collect() };
    let (sites, ctl, plan) = (of(entries, 1), of(entries, 0), of(entries, 2));
    let rx = |e: &SysEntry| if let EntryBody::P25Control { rx_hz, .. } = e.body { Some(rx_hz) } else { None };
    let known = |s: &System| matches!(&s.fields, SystemFields::P25Trunk(f) if f.wacn.is_some() && f.sysid.is_some());
    let (their_sites, their_ctl) = (of(&theirs.entries, 1), of(&theirs.entries, 0));
    if !(known(s) && known(theirs)) && !their_ctl.iter().any(|e| ctl.iter().any(|x| rx(x) == rx(e))) {
        return None;
    }
    let site = |e: &SysEntry| if let EntryBody::P25Site { rfss, site } = e.body { (rfss, site) } else { (None, None) };
    // a large system uses the same frequency at many sites, so a shared one makes two sites the same only when their numbers
    // don't say otherwise
    let apart = |a: Option<&SysEntry>, b: Option<&SysEntry>| match (a.map(site), b.map(site)) {
        (Some((ra, Some(a))), Some((rb, Some(b)))) => a != b || (ra.is_some() && rb.is_some() && ra != rb),
        _ => false,
    };
    let mut add: Vec<SysEntry> = Vec::new();
    let mut groups: HashMap<u8, u8> = HashMap::new();
    let mut used: HashSet<u8> = sites.iter().chain(&ctl).map(|e| e.group).collect();
    let mut seen = HashSet::new();
    for g in their_sites.iter().chain(&their_ctl).map(|e| e.group).filter(|g| seen.insert(*g)) {
        let at = their_sites.iter().find(|e| e.group == g);
        let mine: Vec<&SysEntry> = their_ctl.iter().filter(|e| e.group == g).collect();
        let same = sites
            .iter()
            .find(|x| at.is_some_and(|a| site(a).1.is_some() && site(x) == site(a)))
            .or_else(|| ctl.iter().find(|x| mine.iter().any(|e| rx(e) == rx(x)) && !apart(sites.iter().find(|y| y.group == x.group), at)));
        if same.is_some() || (at.is_none() && sites.is_empty()) {
            groups.insert(g, same.map_or(g, |x| x.group));
            continue;
        }
        let to = (0..=254u8).find(|n| !used.contains(n))?;
        used.insert(to);
        groups.insert(g, to);
        let blank = SysEntry { cls: 1, group: to, control: false, flags: 0, body: EntryBody::P25Site { rfss: None, site: None }, raw: Vec::new() };
        add.push(at.map_or(blank, |a| SysEntry { group: to, ..plain(a) }));
    }
    for e in &their_ctl {
        let group = groups[&e.group];
        if !ctl.iter().chain(&add).any(|x| x.cls == 0 && x.group == group && rx(x) == rx(e)) {
            add.push(SysEntry { group, ..plain(e) });
        }
    }
    for e in of(&theirs.entries, 2) {
        match plan.iter().find(|x| x.group == e.group) {
            None => add.push(plain(&e)),
            Some(have) if have.body != e.body => return None,
            Some(_) => {}
        }
    }
    Some(add)
}

/// The control channels `theirs` has and `s` lacks, when they are the same Tier III network. `None` when a channel number names
/// other frequencies there. One that `s` has only as a traffic channel comes as a control channel beside it, or the radio would
/// never hunt it.
fn t3_entries(s: &System, entries: &[SysEntry], theirs: &System) -> Option<Vec<SysEntry>> {
    let color = |s: &System| if let SystemFields::T3(f) = &s.fields { Some(f.color_code) } else { None };
    let chan = |e: &SysEntry| match e.body {
        EntryBody::T3Channel { lcn, rx_hz, tx_hz, .. } => (Some(lcn), rx_hz, if tx_hz != 0 { tx_hz } else { rx_hz }),
        _ => (None, 0, 0),
    };
    let mut add: Vec<SysEntry> = Vec::new();
    for e in &theirs.entries {
        let have: Vec<&SysEntry> = entries.iter().chain(&add).filter(|x| x.cls == e.cls && chan(x).0 == chan(e).0).collect();
        if have.iter().any(|x| chan(x) != chan(e)) {
            return None;
        }
        if have.is_empty() || (e.control && !have.iter().any(|x| x.control)) {
            let mut e = plain(e);
            if let EntryBody::T3Channel { cc, .. } = &mut e.body {
                *cc = cc.or(color(theirs)).filter(|c| Some(*c) != color(s));
            }
            add.push(e);
        }
    }
    Some(add)
}

/// Whether my system `s` (with `entries`) can stand for theirs: the entries it lacks, or `None`. A trunked system is the same by
/// its identity, and takes the other's sites. A conventional one only holds keys, and its identity is often left at its default:
/// it is the same when it has every key of theirs, or, when theirs came without keys, by its name too.
fn same_system(s: &System, entries: &[SysEntry], theirs: &System) -> Option<Vec<SysEntry>> {
    if s.type_id != theirs.type_id || !crate::systems::type_known(s.type_id) || s.identity() != theirs.identity() {
        return None;
    }
    if matches!(s.type_id, SYSTEM_NXDN | SYSTEM_AES) {
        let (have, want) = (keys(s), keys(theirs));
        let same = if want.is_empty() { s.name == theirs.name } else { want.iter().all(|k| have.contains(k)) };
        return same.then(Vec::new);
    }
    match &s.fields {
        SystemFields::P25Trunk(_) => p25_entries(s, entries, theirs),
        SystemFields::T3(_) => t3_entries(s, entries, theirs),
        _ => None,
    }
}

/// The numbers a table's new records take: after the last one, as a block when it fits; else the free ones.
fn numbers(have: impl Iterator<Item = u16> + Clone, n: usize, max: usize) -> Vec<u16> {
    let last = usize::from(have.clone().max().unwrap_or(0));
    if last + n <= max {
        return (last + 1..=last + n).map(|x| x as u16).collect();
    }
    let taken: HashSet<u16> = have.collect();
    (1..=max as u16).filter(|x| !taken.contains(x)).take(n).collect()
}

/// `mine` with `theirs` merged into it, and what came of it. Neither is changed.
pub fn merge(mine: &Codeplug, theirs: &Codeplug, opt: &Options) -> (Codeplug, Merged) {
    let mut cp = mine.clone();
    let mut out = Merged::default();
    let taken = |it: &mut dyn Iterator<Item = &String>| -> HashSet<String> { it.cloned().collect() };
    let mut names: HashMap<u8, HashSet<String>> = HashMap::from([
        (0, taken(&mut mine.channels.iter().map(|x| &x.name))),
        (1, taken(&mut mine.zones.iter().map(|x| &x.name))),
        (2, taken(&mut mine.contacts.iter().map(|x| &x.name))),
        (3, taken(&mut mine.rx_lists.iter().map(|x| &x.name))),
        (4, taken(&mut mine.dtmf_contacts.iter().map(|x| &x.name))),
        (5, taken(&mut mine.systems.iter().map(|x| &x.name))),
    ]);
    const TABLES: [Table; 6] = [Table::Channels, Table::Zones, Table::Contacts, Table::RxLists, Table::Dtmf, Table::Systems];
    let mut named = |out: &mut Merged, table: u8, name: &str, fallback: String| {
        let from = Some(fit(name, NAME)).filter(|n| !n.is_empty()).unwrap_or(fallback);
        let to = unique_name(&from, names.get_mut(&table).expect("a table"));
        if to != from {
            out.renamed.push((TABLES[usize::from(table)], from, to.clone()));
        }
        to
    };

    // Systems: each of theirs with mine and what that lacks. Two of theirs can be one of mine: the second is compared with what
    // the first brought too.
    let mut hits: HashMap<u16, (u16, Vec<SysEntry>)> = HashMap::new();
    let mut grown: HashMap<u16, Vec<SysEntry>> = HashMap::new();
    for s in &theirs.systems {
        for x in &mine.systems {
            let had = grown.get(&x.number).cloned().unwrap_or_default();
            let all: Vec<SysEntry> = x.entries.iter().cloned().chain(had).collect();
            if let Some(add) = same_system(x, &all, s) {
                grown.entry(x.number).or_default().extend(add.iter().cloned());
                hits.insert(s.number, (x.number, add));
                break;
            }
        }
    }

    // The channels that are here already.
    let text = |n: Option<u16>, theirs: bool| match n {
        None => String::new(),
        Some(n) if theirs => hits.get(&n).map_or_else(|| format!("their {n}"), |h| format!("my {}", h.0)),
        Some(n) => format!("my {n}"),
    };
    let mut have: HashMap<String, u16> = HashMap::new();
    for c in &mine.channels {
        have.entry(channel_key(mine, c, text(system_of(mine, c), false))).or_insert(c.number);
    }
    let duplicates: HashMap<u16, u16> = theirs
        .channels
        .iter()
        .filter_map(|c| Some((c.number, *have.get(&channel_key(theirs, c, text(system_of(theirs, c), true)))?)))
        .collect();
    let name_here = |n: u16| mine.channel(n).map_or_else(String::new, |c| c.name.clone());
    out.duplicates = theirs
        .channels
        .iter()
        .filter_map(|c| Some(Duplicate { number: c.number, name: c.name.clone(), here: name_here(*duplicates.get(&c.number)?) }))
        .collect();

    // New systems wait at the end of the list with number 0, by their place there.
    let mut entries: usize = mine.systems.iter().map(|s| s.entries.len()).sum();
    let mut system_at: HashMap<u16, usize> = HashMap::new();
    for s in &theirs.systems {
        if let Some((to, more)) = hits.get(&s.number) {
            out.mapped[3] += 1;
            let at = cp.systems.iter().position(|x| x.number == *to).expect("mine");
            system_at.insert(s.number, at);
            if entries + more.len() > MAX_ENTRIES {
                out.note(Note::EntriesFull, more.len());
            } else if !more.is_empty() {
                cp.systems[at].entries.extend(more.iter().cloned());
                entries += more.len();
                match out.grown.iter_mut().find(|(n, _)| *n == cp.systems[at].name) {
                    Some((_, n)) => *n += more.len(),
                    None => out.grown.push((cp.systems[at].name.clone(), more.len())),
                }
            }
            continue;
        }
        // a type this editor doesn't know: its records name the system by its old number, in bytes it can't rewrite
        if !crate::systems::type_known(s.type_id) {
            out.note(Note::SystemUnknown, 1);
            continue;
        }
        if cp.systems.len() >= MAX_SYSTEMS || entries + s.entries.len() > MAX_ENTRIES {
            out.note(Note::SystemsFull, 1);
            continue;
        }
        entries += s.entries.len();
        if s.secret.is_some() {
            out.note(Note::AuthKeys, 1);
        }
        let mut x = s.clone();
        x.number = 0;
        x.name = named(&mut out, 5, &s.name, crate::systems::type_name(s.type_id).into());
        (x.own_id, x.secret, x.fallback, x.t3_records) = (0, None, Fallback::None, [None, None]);
        x.raw.clear();
        x.entries.iter_mut().for_each(|e| e.raw.clear());
        x.traffic_keys.iter_mut().for_each(|k| k.slot = None);
        x.aes_keys.iter_mut().for_each(|k| k.slot = None);
        system_at.insert(s.number, cp.systems.len());
        cp.systems.push(x);
        out.added[5] += 1;
    }

    // Contacts and lists, when something uses them first, so a full table leaves out those nothing needs. New ones wait at the
    // end of their tables; what they are is their place there.
    struct Tables<'a> {
        theirs: &'a Codeplug,
        contact_at: HashMap<u16, Option<usize>>,
        list_at: HashMap<u8, Option<usize>>,
        lists: Vec<(String, Vec<usize>)>,
    }
    let at_of = |n: u16| mine.contacts.iter().position(|c| c.number == n);
    let mut t = Tables {
        theirs,
        contact_at: HashMap::new(),
        list_at: HashMap::new(),
        // a contact that isn't there is a member no list of theirs has
        lists: mine.rx_lists.iter().map(|l| (l.name.clone(), l.contacts.iter().map(|n| at_of(*n).unwrap_or(usize::MAX)).collect())).collect(),
    };
    type Named<'a> = &'a mut dyn FnMut(&mut Merged, u8, &str, String) -> String;
    fn take_contact(t: &mut Tables, cp: &mut Codeplug, out: &mut Merged, named: Named, n: u16) -> Option<usize> {
        if let Some(at) = t.contact_at.get(&n) {
            return *at;
        }
        let c = contact_of(t.theirs, n).filter(|c| callable(c))?;
        // one of mine with a timeslot of its own would move the call to it: then theirs is added beside it
        let same = |f: &dyn Fn(&Contact) -> bool| cp.contacts.iter().position(|x| contact_key(x) == contact_key(c) && f(x));
        let mut to = same(&|x| x.timeslot == c.timeslot).or_else(|| same(&|x| x.timeslot == 0));
        if to.is_some() {
            out.mapped[0] += 1;
        } else if cp.contacts.len() >= MAX_CONTACTS {
            out.note(Note::ContactsFull, 1);
        } else {
            let name = named(out, 2, &c.name, format!("{} {}", if c.call_type == CallType::Private { "ID" } else { "TG" }, c.id));
            to = Some(cp.contacts.len());
            cp.contacts.push(Contact { number: 0, name, ..c.clone() });
            out.added[2] += 1;
        }
        t.contact_at.insert(n, to);
        to
    }
    fn take_list(t: &mut Tables, cp: &mut Codeplug, out: &mut Merged, named: Named, n: u8) -> Option<usize> {
        if let Some(at) = t.list_at.get(&n) {
            return *at;
        }
        let l = list_of(t.theirs, n)?.clone();
        let mut members: Vec<usize> = Vec::new();
        for c in l.contacts.iter().filter(|c| contact_of(t.theirs, **c).is_some()) {
            if let Some(at) = take_contact(t, cp, out, &mut *named, *c) {
                if !members.contains(&at) {
                    members.push(at);
                }
            }
        }
        // the order counts: the first talkgroup is where a channel without a contact calls
        let mut to = None;
        if !members.is_empty() {
            let same: Vec<usize> = (0..t.lists.len()).filter(|i| t.lists[*i].1 == members).collect();
            to = same.iter().copied().find(|i| t.lists[*i].0 == l.name).or(same.first().copied());
            if to.is_some() {
                out.mapped[1] += 1;
            } else if t.lists.len() >= MAX_RX_LISTS {
                out.note(Note::ListsFull, 1);
            } else {
                let name = named(out, 3, &l.name, "List".into());
                to = Some(t.lists.len());
                t.lists.push((name, members));
                out.added[3] += 1;
            }
        }
        t.list_at.insert(n, to);
        to
    }

    // Channels, by their place at the end of the list; what they name goes in when every table has its numbers.
    struct New {
        contact: Option<usize>,
        list: Option<usize>,
        system: Option<usize>,
        fallback: Option<Fallback>,
    }
    let first_new = mine.channels.len();
    let mut news: Vec<New> = Vec::new();
    let mut channel_at: HashMap<u16, usize> = duplicates
        .iter()
        .filter(|(c, _)| !opt.include.contains(c))
        .map(|(c, x)| (*c, mine.channels.iter().position(|m| m.number == *x).expect("mine")))
        .collect();
    for c in theirs.channels.iter().filter(|c| !duplicates.contains_key(&c.number) || opt.include.contains(&c.number)) {
        let kind = c.kind();
        let system = system_of(theirs, c).and_then(|n| system_at.get(&n).copied());
        let names_system = c.tagged.as_ref().is_some_and(|t| t.system != 0xFF);
        // a channel that takes its frequencies from a system is nothing without it
        if kind != 0 && system.is_none() && (if modes::known_kind(kind) { modes::needs_system(kind) } else { names_system }) {
            out.note(Note::NoSystem, 1);
            continue;
        }
        if cp.channels.len() >= MAX_CHANNELS {
            out.note(Note::ChannelsFull, 1);
            continue;
        }
        let mut x = c.clone();
        x.number = 0;
        x.name = named(&mut out, 0, &c.name, "Channel".into());
        let contact = contact_of(theirs, c.contact).and_then(|k| take_contact(&mut t, &mut cp, &mut out, &mut named, k.number));
        let list = list_of(theirs, c.rx_list).and_then(|l| take_list(&mut t, &mut cp, &mut out, &mut named, l.number));
        (x.contact, x.rx_list, x.aprs, x.dmr_id, x.stored) = (0, 0, 0, 0, Stored::default());
        // the timeslot a contact of theirs had, its own or its list's, which mine doesn't
        let calls = |i: usize| cp.contacts.get(i);
        let now = contact.and_then(calls).or_else(|| t.lists[list?].1.iter().filter_map(|i| calls(*i)).find(|k| k.call_type != CallType::Private));
        if let (Some(was), Some(now)) = (target(theirs, c), now) {
            if was.timeslot != 0 && now.timeslot == 0 {
                x.timeslot = was.timeslot;
            }
        }
        let nobody = now.is_none();
        out.note(Note::OwnIds, usize::from(c.dmr_id != 0));
        out.note(Note::Aprs, usize::from(c.aprs != 0));
        out.note(Note::NoContact, usize::from(c.contact != 0 && contact.is_none()));
        let mut fallback = None;
        if let Some(tag) = &mut x.tagged {
            out.note(Note::SystemMissing, usize::from(names_system && system.is_none()));
            let was = std::mem::replace(&mut tag.fallback, Fallback::None);
            fallback = (was != Fallback::None).then_some(was);
        }
        // a DMR channel with nobody to call calls talkgroup 9
        out.note(Note::NoTalkgroup, usize::from(c.mode == Mode::Dmr && kind == 0 && !c.rx_only && nobody));
        channel_at.insert(c.number, cp.channels.len());
        cp.channels.push(x);
        news.push(New { contact, list, system, fallback });
        out.added[0] += 1;
    }
    // Fallback channels, those of the new channels first. One that didn't come along is left out.
    let lead = |out: &mut Merged, was: &Fallback| {
        let to = if let Fallback::Channel(n) = was { channel_at.get(n).copied() } else { None };
        out.note(Note::Fallback, usize::from(to.is_none()));
        to
    };
    let channel_fallbacks: Vec<Option<usize>> = news.iter().map(|n| n.fallback.as_ref().and_then(|f| lead(&mut out, f))).collect();
    let mut system_fallbacks: Vec<(usize, usize)> = Vec::new();
    for s in theirs.systems.iter().filter(|s| !hits.contains_key(&s.number) && s.fallback != Fallback::None) {
        if let Some(at) = system_at.get(&s.number) {
            if let Some(to) = lead(&mut out, &s.fallback) {
                system_fallbacks.push((*at, to));
            }
        }
    }

    if opt.unused {
        for c in &theirs.contacts {
            take_contact(&mut t, &mut cp, &mut out, &mut named, c.number);
        }
        for l in &theirs.rx_lists {
            take_list(&mut t, &mut cp, &mut out, &mut named, l.number);
        }
        let mut codes: HashSet<String> = mine.dtmf_contacts.iter().map(|d| d.code.clone()).collect();
        let mut add = Vec::new();
        for d in theirs.dtmf_contacts.iter().filter(|d| valid_dtmf(&d.code)) {
            if codes.contains(&d.code) {
                out.mapped[2] += 1;
            } else if mine.dtmf_contacts.len() + add.len() >= MAX_DTMF {
                out.note(Note::DtmfFull, 1);
            } else {
                codes.insert(d.code.clone());
                let mut d = d.clone();
                d.name = named(&mut out, 4, &d.name, d.code.clone());
                add.push(d);
            }
        }
        let free = numbers(mine.dtmf_contacts.iter().map(|d| d.number.into()), add.len(), MAX_DTMF);
        out.added[4] = add.len();
        cp.dtmf_contacts.extend(add.into_iter().zip(free).map(|(d, n)| crate::records::DtmfContact { number: n as u8, ..d }));
        cp.dtmf_contacts.sort_by_key(|d| d.number);
    }

    // Zones. One whose channels are all in a zone of mine by that name, or by the one an earlier merge gave it, is there already.
    let mut zones: Vec<(String, Vec<usize>)> = Vec::new();
    let place = |n: &u16| channel_at.get(n).copied();
    let unique = |it: &mut dyn Iterator<Item = usize>| -> Vec<usize> {
        let mut seen = HashSet::new();
        it.filter(|x| seen.insert(*x)).collect()
    };
    let mut add_zone = |out: &mut Merged, name: &str, channels: &[usize]| {
        if mine.zones.len() + zones.len() >= MAX_ZONES {
            out.note(Note::ZonesFull, 1);
            return;
        }
        let name = named(out, 1, name, "Zone".into());
        zones.push((name, channels.to_vec()));
        out.added[1] += 1;
    };
    for z in &theirs.zones {
        let channels = unique(&mut z.channels.iter().filter_map(place));
        if channels.is_empty() {
            out.note(Note::ZoneEmpty, 1);
        } else if mine
            .zones
            .iter()
            .any(|x| named_as(&x.name, &z.name) && channels.iter().all(|c| *c < first_new && x.channels.contains(&mine.channels[*c].number)))
        {
            out.note(Note::ZoneSame, 1);
        } else {
            add_zone(&mut out, &z.name, &channels[..channels.len().min(ZONE_CHANNELS)]);
        }
    }
    if theirs.zones.is_empty() && out.added[0] > 0 {
        let channels = unique(&mut theirs.channels.iter().filter_map(|c| place(&c.number)));
        for part in channels.chunks(ZONE_CHANNELS) {
            add_zone(&mut out, opt.zone_name, part);
        }
    }

    // Numbers for all that is new, and what names it.
    number_systems_after(&mut cp.systems, mine.systems.len(), &mine.channels);
    let free = numbers(mine.contacts.iter().map(|c| c.number), out.added[2], MAX_CONTACTS);
    for (c, n) in cp.contacts[mine.contacts.len()..].iter_mut().zip(free) {
        c.number = n;
    }
    let contact_number: Vec<u16> = cp.contacts.iter().map(|c| c.number).collect();
    let free = numbers(mine.rx_lists.iter().map(|l| l.number.into()), out.added[3], MAX_RX_LISTS);
    for ((name, members), n) in t.lists[mine.rx_lists.len()..].iter().zip(free) {
        cp.rx_lists.push(RxList { number: n as u8, name: name.clone(), contacts: members.iter().map(|i| contact_number[*i]).collect() });
    }
    let list_number: Vec<u8> = cp.rx_lists.iter().map(|l| l.number).collect();
    let free = numbers(mine.channels.iter().map(|c| c.number), out.added[0], MAX_CHANNELS);
    for (c, n) in cp.channels[first_new..].iter_mut().zip(free) {
        c.number = n;
    }
    let channel_number: Vec<u16> = cp.channels.iter().map(|c| c.number).collect();
    for (i, (new, fallback)) in news.iter().zip(channel_fallbacks).enumerate() {
        let system = new.system.map(|s| cp.systems[s].number);
        let c = &mut cp.channels[first_new + i];
        c.contact = new.contact.map_or(0, |k| contact_number[k]);
        c.rx_list = new.list.map_or(0, |l| list_number[l]);
        if let Some(tag) = &mut c.tagged {
            tag.system = system.map_or(0xFF, |n| (n - 1) as u8);
            tag.fallback = fallback.map_or(Fallback::None, |f| Fallback::Channel(channel_number[f]));
        }
    }
    for (at, to) in system_fallbacks {
        cp.systems[at].fallback = Fallback::Channel(channel_number[to]);
    }
    for (name, channels) in zones {
        cp.zones.push(Zone { slot: cp.zones.len(), name, channels: channels.iter().map(|c| channel_number[*c]).collect(), last: 0 });
    }
    cp.channels.sort_by_key(|c| c.number);
    cp.contacts.sort_by_key(|c| c.number);
    cp.rx_lists.sort_by_key(|l| l.number);
    cp.systems.sort_by_key(|s| s.number);
    modes::sync(&mut cp);
    (cp, out)
}

/// Numbers for the systems after the first `had`. One that a channel of mine names though its system is gone stays free while
/// another is: the channel would move to the new system's frequencies.
fn number_systems_after(systems: &mut [System], had: usize, channels: &[Channel]) {
    let named = channels.iter().filter_map(|c| c.tagged.as_ref()).filter(|t| t.system != 0xFF).map(|t| u16::from(t.system) + 1);
    let free = numbers(systems[..had].iter().map(|s| s.number).chain(named), systems.len() - had, MAX_SYSTEMS);
    for (s, n) in systems[had..].iter_mut().zip(free) {
        s.number = n;
    }
    number_systems(systems);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::Aprs;
    use crate::systems::SYSTEM_T3;
    use crate::Image;

    fn blank() -> Codeplug {
        Codeplug::decode(&Image::blank())
    }

    fn channel(n: u16, name: &str, hz: u64) -> Channel {
        let mut c = Channel::new(n, hz, hz + 5_000_000);
        (c.name, c.mode, c.rx_only) = (name.into(), Mode::Dmr, false);
        c
    }

    fn with(theirs: &Codeplug, mine: &Codeplug, include: &[u16]) -> (Codeplug, Merged) {
        merge(mine, theirs, &Options { zone_name: "Import", include: &include.iter().copied().collect(), unused: true })
    }

    /// A channel of mine whose system is gone keeps its frequencies: no new system takes the number it names.
    #[test]
    fn a_channel_without_its_system_gets_no_new_one() {
        let mut theirs = blank();
        theirs.systems.push(System::new(SYSTEM_T3, "Trunk"));
        number_systems(&mut theirs.systems);
        let mut mine = blank();
        let mut c = channel(1, "Mine", 441_000_000);
        c.tagged = Some(modes::Tagged {
            kind: modes::KIND_T3,
            system: 0,
            tx: true,
            base_own: false,
            fallback: Fallback::None,
            no_fallback: false,
            params: modes::Params::T3,
            raw: vec![],
        });
        mine.channels.push(c);
        let (cp, m) = with(&theirs, &mine, &[]);
        assert_eq!(m.added[5], 1);
        assert_eq!(cp.systems[0].number, 2);
        assert_eq!(modes::channel_system(&cp.channels[0], &cp.systems), None);
    }

    /// What is the other owner's never comes along, and nothing of mine changes.
    #[test]
    fn the_other_owners_things_stay_out() {
        let mut theirs = blank();
        (theirs.general.radio_name, theirs.general.dmr_id) = ("N1CALL".into(), 1234);
        theirs.mode_settings.p25_unit_id = 5;
        theirs.aprs.push(Aprs::new(1, "Theirs"));
        let mut s = System::new(SYSTEM_T3, "Trunk");
        (s.own_id, s.secret, s.t3_records) = (77, Some(vec![0xAA; 20]), [Some(vec![1]), Some(vec![2])]);
        theirs.systems.push(s);
        number_systems(&mut theirs.systems);
        let mut c = channel(4, "Club", 440_000_000);
        (c.dmr_id, c.aprs) = (99, 1);
        theirs.channels.push(c);
        let mut mine = blank();
        (mine.general.radio_name, mine.general.dmr_id) = ("N0CALL".into(), 42);
        mine.channels.push(channel(1, "Mine", 441_000_000));

        let (cp, m) = with(&theirs, &mine, &[]);
        assert_eq!((cp.general.clone(), cp.mode_settings.p25_unit_id, cp.aprs.len()), (mine.general.clone(), 0, 0));
        assert_eq!(cp.channels[0], mine.channels[0]);
        assert_eq!((cp.channels[1].name.as_str(), cp.channels[1].number, cp.channels[1].dmr_id, cp.channels[1].aprs), ("Club", 2, 0, 0));
        let s = &cp.systems[0];
        assert!(s.own_id == 0 && s.secret.is_none() && s.t3_records == [None, None] && s.raw.is_empty());
        assert!(m.notes.contains(&(Note::AuthKeys, 1)) && m.notes.contains(&(Note::OwnIds, 1)) && m.notes.contains(&(Note::Aprs, 1)));
        assert_eq!((cp.zones[0].name.as_str(), cp.zones[0].channels.clone()), ("Import", vec![2]));
    }

    #[test]
    fn a_duplicate_is_left_out_unless_it_is_asked_for_and_a_second_merge_adds_nothing() {
        let mut theirs = blank();
        theirs.channels = vec![channel(1, "Same", 440_000_000), channel(2, "New", 441_000_000)];
        theirs.zones.push(Zone { slot: 0, name: "Club".into(), channels: vec![1, 2], last: 0 });
        let mut mine = blank();
        mine.channels.push(channel(7, "Mine", 440_000_000));
        let (cp, m) = with(&theirs, &mine, &[]);
        assert_eq!(m.duplicates, vec![Duplicate { number: 1, name: "Same".into(), here: "Mine".into() }]);
        assert_eq!((cp.channels.len(), cp.zones[0].channels.clone()), (2, vec![7, 8]), "the zone gets mine in its place");
        let (again, m) = with(&theirs, &cp, &[]);
        assert!(m.is_empty() && m.notes == vec![(Note::ZoneSame, 1)] && again.channels == cp.channels, "{m:?}");
        assert_eq!(with(&theirs, &mine, &[1]).0.channels.len(), 3);
    }

    #[test]
    fn a_name_in_use_gets_a_digit() {
        let mut taken: HashSet<String> = ["Hilltop", "Hilltop 2", "Sixteen letters!"].map(String::from).into();
        assert_eq!(unique_name("Hilltop", &mut taken), "Hilltop 3");
        assert_eq!(unique_name("Sixteen letters!", &mut taken), "Sixteen letter 2");
        assert_eq!(unique_name("New", &mut taken), "New");
        assert!(named_as("Hilltop 12", "Hilltop") && named_as("Sixteen letter 2", "Sixteen letters!") && !named_as("Hilltop x", "Hilltop"));
    }
}
