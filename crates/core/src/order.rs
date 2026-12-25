// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! Move, Renumber and Delete, the web editor's table actions (`model.js` moveTo and remove, `app.js` move and renumber).
//! A record's number is its slot, so everything that names a record by number follows it: zone members, RX list members,
//! the contact, RX list and APRS configuration of a channel or a VFO, and the fallback channel of a trunked channel or a
//! system. A number that named no record before is left as it is, as in the web editor.
//!
//! A record is named by its number, a zone by its position in the list, as in `bulk`.

use crate::bulk::Table;
use crate::modes::Fallback;
use crate::Codeplug;
use std::collections::{HashMap, HashSet};

/// Where each record went: its number (a zone: its position) before, and after. A deleted one isn't in it.
pub type Moved = HashMap<u16, u16>;

/// The table's records in their own order, by number.
pub fn ids(cp: &Codeplug, table: Table) -> Vec<u16> {
    let mut v: Vec<u16> = match table {
        Table::Channels => cp.channels.iter().map(|c| c.number).collect(),
        Table::Contacts => cp.contacts.iter().map(|c| c.number).collect(),
        Table::RxLists => cp.rx_lists.iter().map(|l| u16::from(l.number)).collect(),
        Table::Dtmf => cp.dtmf_contacts.iter().map(|d| u16::from(d.number)).collect(),
        Table::Aprs => cp.aprs.iter().map(|a| u16::from(a.number)).collect(),
        Table::Zones => (0..cp.zones.len() as u16).collect(),
    };
    v.sort_unstable();
    v
}

/// The records `picked` with their neighbors above (`up`) or below them traded, one place. One at the end, or next to
/// another picked one that can't move, stays.
fn moved_by_one(cp: &Codeplug, table: Table, picked: &[u16], up: bool) -> Vec<u16> {
    let mut list = ids(cp, table);
    let moving: HashSet<u16> = picked.iter().copied().collect();
    let mut at: Vec<usize> = (0..list.len()).filter(|&i| moving.contains(&list[i])).collect();
    if !up {
        at.reverse();
    }
    for i in at {
        let j = if up { i.checked_sub(1) } else { Some(i + 1).filter(|j| *j < list.len()) };
        if let Some(j) = j.filter(|j| !moving.contains(&list[*j])) {
            list.swap(i, j);
        }
    }
    list
}

/// Whether Move up or Move down would change anything.
pub fn can_move(cp: &Codeplug, table: Table, picked: &[u16], up: bool) -> bool {
    moved_by_one(cp, table, picked, up) != ids(cp, table)
}

/// Moves the records one place up or down. The numbers in use stay the same: a record takes its neighbor's.
pub fn move_by_one(cp: &mut Codeplug, table: Table, picked: &[u16], up: bool) -> Moved {
    let order = moved_by_one(cp, table, picked, up);
    let numbers = ids(cp, table);
    place(cp, table, &order, &numbers)
}

/// Where a move to `at` puts the records of a table that uses `numbers`: them in their new order, and the numbers they
/// take. `block` are the records that move, in the order they go in.
fn moved_to(numbers: &[u16], table: Table, block: &[u16], at: u16) -> (Vec<u16>, Vec<u16>) {
    let moving: HashSet<u16> = block.iter().copied().collect();
    let mut order: Vec<u16> = numbers.iter().copied().filter(|n| !moving.contains(n)).collect();
    if table != Table::Zones && !numbers.contains(&at) {
        let held: HashSet<u16> = order.iter().copied().collect();
        let free: Vec<u16> = (at..=table.max() as u16).filter(|n| !held.contains(n)).take(block.len()).collect();
        if free.len() == block.len() {
            let to = free.into_iter().chain(order.iter().copied()).collect();
            order.splice(0..0, block.iter().copied());
            return (order, to);
        }
    }
    let at = if table == Table::Zones { at.saturating_sub(1) } else { at };
    let i = numbers.iter().position(|n| *n >= at).unwrap_or(order.len()).min(order.len());
    order.splice(i..i, block.iter().copied());
    (order, numbers.to_vec())
}

/// The records of `picked` that are there, each once, in the order given.
fn block(numbers: &[u16], picked: &[u16]) -> Vec<u16> {
    let mut seen = HashSet::new();
    picked.iter().copied().filter(|n| numbers.contains(n) && seen.insert(*n)).collect()
}

/// Moves the records as one block, in the order given (the order shown), so the first of them is number `at` (a zone: at
/// its place `at`, from 1). A number no record holds: the block takes it and the free numbers after it, and no other
/// record moves. Otherwise the table keeps the numbers it uses, gaps included, and the records between shift; past the end
/// is the end.
pub fn move_to(cp: &mut Codeplug, table: Table, picked: &[u16], at: u16) -> Moved {
    let numbers = ids(cp, table);
    let (order, to) = moved_to(&numbers, table, &block(&numbers, picked), at);
    place(cp, table, &order, &to)
}

/// What `move_to` would do, with nothing moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The number of the block's first record after it (a zone: its place, from 1).
    pub lands: u16,
    /// Whether any record changes.
    pub moves: bool,
    /// When the block can't start at the number asked for: the nearest one below it that it can start at.
    pub last: Option<u16>,
}

/// Where the records would go: asked before a move, so a block that doesn't fit at `at` is not put somewhere else.
pub fn move_plan(cp: &Codeplug, table: Table, picked: &[u16], at: u16) -> Plan {
    let numbers = ids(cp, table);
    let block = block(&numbers, picked);
    let trial = |at: u16| {
        let (order, to) = moved_to(&numbers, table, &block, at);
        let lands = order.iter().position(|n| Some(n) == block.first()).map_or(0, |i| to[i]);
        (if table == Table::Zones { lands + 1 } else { lands }, order != to)
    };
    let (lands, moves) = trial(at);
    // downward one place at a time: with gaps in the numbers, a block that fits at a place may not fit at one below it
    let last = if lands == at { None } else { (1..at).rev().find(|n| trial(*n).0 == *n) };
    Plan { lands, moves, last }
}

/// Numbers the records 1, 2, 3... in their own order. Zones have no numbers.
pub fn renumber(cp: &mut Codeplug, table: Table) -> Moved {
    let order = ids(cp, table);
    let numbers: Vec<u16> = if table == Table::Zones { order.clone() } else { (1..=order.len() as u16).collect() };
    place(cp, table, &order, &numbers)
}

/// Takes records out. What named one names none; a zone or list loses the member.
pub fn remove(cp: &mut Codeplug, table: Table, picked: &[u16]) -> Moved {
    let gone: HashSet<u16> = picked.iter().copied().collect();
    let left: Vec<u16> = ids(cp, table).into_iter().filter(|n| !gone.contains(n)).collect();
    if table == Table::Zones {
        let mut i = 0;
        cp.zones.retain(|_| {
            i += 1;
            !gone.contains(&(i - 1))
        });
        return left.iter().enumerate().map(|(to, from)| (*from, to as u16)).collect();
    }
    match table {
        Table::Channels => cp.channels.retain(|c| !gone.contains(&c.number)),
        Table::Contacts => cp.contacts.retain(|c| !gone.contains(&c.number)),
        Table::RxLists => cp.rx_lists.retain(|l| !gone.contains(&u16::from(l.number))),
        Table::Dtmf => cp.dtmf_contacts.retain(|d| !gone.contains(&u16::from(d.number))),
        Table::Aprs => cp.aprs.retain(|a| !gone.contains(&u16::from(a.number))),
        Table::Zones => {}
    }
    rename(cp, table, &|n| if gone.contains(&n) { None } else { Some(n) });
    left.into_iter().map(|n| (n, n)).collect()
}

/// Gives the records of `order` the numbers of `numbers`, one by one, and puts the table in that order.
fn place(cp: &mut Codeplug, table: Table, order: &[u16], numbers: &[u16]) -> Moved {
    let map: Moved = order.iter().copied().zip(numbers.iter().copied()).collect();
    let to = |n: u16| map.get(&n).copied().unwrap_or(n);
    let small = |n: u8| to(u16::from(n)) as u8;
    match table {
        Table::Channels => {
            cp.channels.iter_mut().for_each(|c| c.number = to(c.number));
            cp.channels.sort_by_key(|c| c.number);
        }
        Table::Contacts => {
            cp.contacts.iter_mut().for_each(|c| c.number = to(c.number));
            cp.contacts.sort_by_key(|c| c.number);
        }
        Table::RxLists => {
            cp.rx_lists.iter_mut().for_each(|l| l.number = small(l.number));
            cp.rx_lists.sort_by_key(|l| l.number);
        }
        Table::Dtmf => {
            cp.dtmf_contacts.iter_mut().for_each(|d| d.number = small(d.number));
            cp.dtmf_contacts.sort_by_key(|d| d.number);
        }
        Table::Aprs => {
            cp.aprs.iter_mut().for_each(|a| a.number = small(a.number));
            cp.aprs.sort_by_key(|a| a.number);
        }
        Table::Zones => {
            let zones = std::mem::take(&mut cp.zones);
            cp.zones = order.iter().map(|i| zones[usize::from(*i)].clone()).collect();
        }
    }
    rename(cp, table, &|n| Some(to(n)));
    map
}

/// Follows a table's new numbers in all that names its records: `to` gives a record's new number, or none when it is gone.
fn rename(cp: &mut Codeplug, table: Table, to: &dyn Fn(u16) -> Option<u16>) {
    let one = |n: &mut u16| {
        if *n != 0 {
            *n = to(*n).unwrap_or(0);
        }
    };
    let small = |n: &mut u8| {
        if *n != 0 {
            *n = to(u16::from(*n)).unwrap_or(0) as u8;
        }
    };
    let many = |v: &mut Vec<u16>| *v = v.iter().filter_map(|n| to(*n)).collect();
    // a stale fallback (its name no longer matched when read) is kept as found
    let fallback = |f: &mut Fallback| {
        if let Fallback::Channel(n) = *f {
            *f = to(n).map_or(Fallback::None, Fallback::Channel);
        }
    };
    let users = cp.channels.iter_mut().chain(cp.vfo.iter_mut().flatten());
    match table {
        Table::Channels => {
            cp.zones.iter_mut().for_each(|z| many(&mut z.channels));
            users.filter_map(|c| c.tagged.as_mut()).for_each(|t| fallback(&mut t.fallback));
            cp.systems.iter_mut().for_each(|s| fallback(&mut s.fallback));
        }
        Table::Contacts => {
            users.for_each(|c| one(&mut c.contact));
            cp.rx_lists.iter_mut().for_each(|l| many(&mut l.contacts));
        }
        Table::RxLists => users.for_each(|c| small(&mut c.rx_list)),
        Table::Aprs => users.for_each(|c| small(&mut c.aprs)),
        Table::Dtmf | Table::Zones => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::{Aprs, CallType, Channel, Contact, DtmfContact, Mode, RxList, Zone};
    use crate::systems::{System, SYSTEM_P25_TRUNK};
    use crate::Image;

    /// Channels with these numbers, named by them.
    fn channels(numbers: &[u16]) -> Codeplug {
        let mut cp = Codeplug::decode(&Image::blank());
        for n in numbers {
            let mut c = Channel::new(*n, 146_520_000, 146_520_000);
            c.name = format!("ch{n}");
            cp.channels.push(c);
        }
        cp
    }

    fn names(cp: &Codeplug) -> String {
        cp.channels.iter().map(|c| format!("{}:{}", c.number, c.name)).collect::<Vec<_>>().join(" ")
    }

    // The web editor's own cases (site/tests/codeplug.test.mjs, "Move To").
    #[test]
    fn a_block_goes_to_a_number() {
        let t = Table::Channels;
        let six = [1, 2, 3, 4, 5, 6];
        let mut cp = channels(&six);
        move_to(&mut cp, t, &[5, 3], 2);
        assert_eq!(names(&cp), "1:ch1 2:ch5 3:ch3 4:ch2 5:ch4 6:ch6", "in the order given");
        let mut cp = channels(&six);
        move_to(&mut cp, t, &[1, 2], 4);
        assert_eq!(names(&cp), "1:ch3 2:ch4 3:ch5 4:ch1 5:ch2 6:ch6");
        let mut cp = channels(&[1, 2, 3, 4]);
        move_to(&mut cp, t, &[1, 2], 4);
        assert_eq!(names(&cp), "1:ch3 2:ch4 3:ch1 4:ch2", "no room for the block after it: the end");
        let mut cp = channels(&[1, 2, 3]);
        move_to(&mut cp, t, &[1, 2, 3], 2);
        assert_eq!(names(&cp), "1:ch1 2:ch2 3:ch3", "every row: nowhere to go");
        let mut cp = channels(&[1, 2, 10, 20]);
        move_to(&mut cp, t, &[1], 10);
        assert_eq!(names(&cp), "1:ch2 2:ch10 10:ch1 20:ch20", "a number in use: the gaps stay");
        // a table sorted by name moves its rows in that order
        let mut cp = channels(&[1, 2, 3]);
        move_to(&mut cp, t, &[3, 2, 1, 3], 1);
        assert_eq!(names(&cp), "1:ch3 2:ch2 3:ch1");
    }

    #[test]
    fn a_free_number_is_taken_as_it_is() {
        let t = Table::Channels;
        let mut cp = channels(&[1, 2, 10, 20]);
        move_to(&mut cp, t, &[1], 15);
        assert_eq!(names(&cp), "2:ch2 10:ch10 15:ch1 20:ch20");
        let mut cp = channels(&[1, 2, 3, 4, 5, 6, 101, 102, 103]);
        move_to(&mut cp, t, &[5], 50);
        assert_eq!(names(&cp), "1:ch1 2:ch2 3:ch3 4:ch4 6:ch6 50:ch5 101:ch101 102:ch102 103:ch103", "nothing else moves");
        move_to(&mut cp, t, &[1, 2, 3], 100);
        assert_eq!(names(&cp), "4:ch4 6:ch6 50:ch5 100:ch1 101:ch101 102:ch102 103:ch103 104:ch2 105:ch3", "the next free ones after it");
        // no room for all of them up to the end of the table: as for a number in use
        let mut cp = channels(&[1, 2, 1022]);
        assert_eq!(move_plan(&cp, t, &[1, 2], 1024), Plan { lands: 2, moves: true, last: Some(1023) });
        move_to(&mut cp, t, &[1, 2], 1023);
        assert_eq!(names(&cp), "1022:ch1022 1023:ch1 1024:ch2");
    }

    #[test]
    fn a_plan_says_where_the_block_lands_with_nothing_moved() {
        let plan = |lands, moves, last| Plan { lands, moves, last };
        let mut cp = channels(&[1, 2, 3, 4]);
        cp.zones = ["A", "B", "C"].map(|n| Zone { slot: 0, name: n.into(), channels: vec![], last: 0 }).into();
        let before = cp.clone();
        let t = Table::Channels;
        assert_eq!(move_plan(&cp, t, &[1, 2], 4), plan(3, true, Some(3)));
        assert_eq!(move_plan(&cp, t, &[1, 2], 2), plan(2, true, None));
        assert_eq!(move_plan(&cp, t, &[1, 2], 1), plan(1, false, None));
        assert_eq!(move_plan(&cp, Table::Zones, &[0, 1], 3), plan(2, true, Some(2)));
        assert_eq!(move_plan(&cp, Table::Zones, &[2], 3), plan(3, false, None));
        assert_eq!(cp, before);
    }

    #[test]
    fn move_by_one_takes_the_picked_rows_together_and_stops_at_the_ends() {
        let t = Table::Channels;
        let mut cp = channels(&[1, 2, 5, 6]);
        assert_eq!(move_by_one(&mut cp, t, &[5, 6], true)[&5], 2);
        assert_eq!(names(&cp), "1:ch1 2:ch5 5:ch6 6:ch2");
        assert!(!can_move(&cp, t, &[1, 2], true), "a block at the top");
        assert!(can_move(&cp, t, &[1, 5], true), "its second row can");
        assert!(!can_move(&cp, t, &[6], false) && !can_move(&cp, t, &[], true));
        move_by_one(&mut cp, t, &[1, 2], false);
        assert_eq!(names(&cp), "1:ch6 2:ch1 5:ch5 6:ch2");
    }

    /// A codeplug where everything that can name a record does, with gaps in every table's numbers.
    fn linked() -> Codeplug {
        let mut cp = channels(&[2, 5, 9]);
        cp.vfo = [Some(Channel::new(0, 146_520_000, 146_520_000)), None];
        for c in cp.channels.iter_mut().chain(cp.vfo.iter_mut().flatten()) {
            (c.mode, c.contact, c.rx_list, c.aprs) = (Mode::Dmr, 7, 4, 3);
        }
        for number in [3, 7] {
            cp.contacts.push(Contact { number, name: format!("tg{number}"), id: number.into(), call_type: CallType::Group, timeslot: 0 });
            cp.dtmf_contacts.push(DtmfContact { number: number as u8, name: "D".into(), code: "1".into() });
        }
        cp.rx_lists = [2u8, 4].map(|number| RxList { number, name: "L".into(), contacts: vec![7, 3] }).into();
        cp.aprs = [1u8, 3].map(|n| Aprs::new(n, "A")).into();
        cp.zones = ["A", "B"].map(|name| Zone { slot: 0, name: name.into(), channels: vec![9, 2], last: 0 }).into();
        let mut s = System::new(SYSTEM_P25_TRUNK, "Sys");
        s.fallback = Fallback::Channel(9);
        cp.systems.push(s);
        cp
    }

    #[test]
    fn renumber_closes_the_gaps_and_all_references_follow() {
        let mut cp = linked();
        assert_eq!(renumber(&mut cp, Table::Channels)[&9], 3);
        assert_eq!(names(&cp), "1:ch2 2:ch5 3:ch9");
        assert_eq!((cp.zones[0].channels.clone(), cp.systems[0].fallback.clone()), (vec![3, 1], Fallback::Channel(3)));
        renumber(&mut cp, Table::Contacts);
        renumber(&mut cp, Table::RxLists);
        renumber(&mut cp, Table::Aprs);
        renumber(&mut cp, Table::Dtmf);
        assert_eq!(cp.dtmf_contacts.iter().map(|d| d.number).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(cp.rx_lists[1].contacts, [2, 1]);
        for c in cp.channels.iter().chain(cp.vfo.iter().flatten()) {
            assert_eq!((c.contact, c.rx_list, c.aprs), (2, 2, 2));
        }
        // nothing left to do
        let done = cp.clone();
        for t in [Table::Channels, Table::Contacts, Table::RxLists, Table::Aprs, Table::Dtmf, Table::Zones] {
            renumber(&mut cp, t);
        }
        assert_eq!(cp, done);
    }

    #[test]
    fn a_deleted_record_is_named_by_nothing() {
        let mut cp = linked();
        remove(&mut cp, Table::Channels, &[9, 5]);
        assert_eq!((names(&cp).as_str(), cp.zones[1].channels.clone()), ("2:ch2", vec![2]));
        assert_eq!(cp.systems[0].fallback, Fallback::None);
        remove(&mut cp, Table::Contacts, &[7]);
        remove(&mut cp, Table::RxLists, &[4]);
        remove(&mut cp, Table::Aprs, &[3]);
        assert_eq!(cp.rx_lists[0].contacts, [3]);
        let vfo = cp.vfo[0].clone().unwrap();
        for c in [&cp.channels[0], &vfo] {
            assert_eq!((c.contact, c.rx_list, c.aprs), (0, 0, 0));
        }
        let map = remove(&mut cp, Table::Zones, &[0]);
        assert_eq!((cp.zones[0].name.as_str(), map.get(&1), map.get(&0)), ("B", Some(&0), None));
    }

    #[test]
    fn a_number_that_named_nothing_stays() {
        let mut cp = linked();
        cp.channels[0].contact = 2;
        renumber(&mut cp, Table::Contacts);
        assert_eq!(cp.channels[0].contact, 2);
    }

    #[test]
    fn zones_go_by_their_place() {
        let mut cp = channels(&[]);
        cp.zones = ["A", "B", "C", "D"].map(|n| Zone { slot: 0, name: n.into(), channels: vec![], last: 0 }).into();
        let order = |cp: &Codeplug| cp.zones.iter().map(|z| z.name.as_str()).collect::<String>();
        assert_eq!(move_to(&mut cp, Table::Zones, &[3], 1)[&3], 0);
        assert_eq!(order(&cp), "DABC");
        move_by_one(&mut cp, Table::Zones, &[0], false);
        assert_eq!(order(&cp), "ADBC");
        move_to(&mut cp, Table::Zones, &[0, 1], 4);
        assert_eq!(order(&cp), "BCAD");
    }
}
