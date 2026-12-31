// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
//
// Pairs of made-up codeplugs with much in common, and what the web editor's Merge makes of them (codeplug/merge.js, without its
// updates of zones). Needs a RadioFoundry with that file (pull request 2510); without it, nothing is written.
//   node merge_js.mjs OUT_DIR [CASES]
// OUT_DIR/N-mine.bin, N-theirs.bin   the codeplugs, as the 4 KB blocks with something in them (pack)
// OUT_DIR/cases.jsonl                one merge a line: {pair, zoneName, include, unused, sum, added, mapped, renamed,
//                                    duplicates, notes, full}. full: the result doesn't fit the settings area
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
const R = process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry";
const J = `${R}/site/static/js/codeplug`;
const out = process.argv[2], cases = Number(process.argv[3] || 400);
if (!existsSync(`${J}/merge.js`)) {
	console.log("no merge.js: skipped");
	process.exit(0);
}
const { planMerge, applyMerge } = await import(`${J}/merge.js`);
const M = await import(`${J}/model.js`);
const C = await import(`${J}/channelmodes.js`);
const { kindRow } = await import(`${J}/modes.js`);
const { LIMITS } = await import(`${J}/records.js`);
mkdirSync(out, { recursive: true });

let seed = 20270102;
const rnd = (n) => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return Math.floor((seed >>> 8) / 0x1000000 * n); };
const pick = (a) => a[rnd(a.length)], chance = (p) => rnd(1000) < p * 1000;
const sum = (b) => { let h = 0x811C9DC5; for (const x of b) h = Math.imul(h ^ x, 0x01000193) >>> 0; return h; };
const NAMES = ["Hilltop", "Hilltop 2", "Hilltop 3", "County", "Net", "Net 2", "Sixteen letters!", "Sixteen lette 2", "Club", "", "中继台", "中继台 2", "A", "Lake 10"];
const HZ = [146940000, 146340000, 440000000, 445000000, 446500000, 121500000, 98300000];
const number = (list, max) => { let n; do n = 1 + (chance(0.9) ? rnd(24) : rnd(max)); while (list.some((x) => x.number === n)); return n; };

function codeplug(small) {
	const m = M.empty(), many = (n) => Array.from({ length: rnd(n + 1) });
	Object.assign(m.general, { radioName: pick(["N0CALL", "N1CALL"]), dmrId: 1 + rnd(1000) });
	for (const _ of many(9)) m.contacts.push(M.newContact({ number: number(m.contacts, 1024), name: pick(NAMES) || "TG", id: pick([2, 9, 91, 3100, 3101, 3102]), type: pick(["group", "group", "private", "all"]), timeslot: pick([0, 0, 0, 1, 2]) }));
	for (const _ of many(4)) m.rxLists.push({ number: number(m.rxLists, 76), name: pick(NAMES) || "List", contacts: many(4).map(() => (m.contacts.length ? pick(m.contacts) : null)).filter(Boolean) });
	for (const _ of many(4)) m.dtmfContacts.push({ number: number(m.dtmfContacts, 63), name: pick(NAMES) || "D", code: pick(["1", "12", "123", "A#", "*9"]) });
	for (const _ of many(4)) {
		const type = pick([1, 3, 3, 4, 5]), s = C.newSystem(m, type, pick(NAMES) || "Sys");
		Object.assign(s, { ownId: pick([0, 0, 77]), tx: chance(0.5), sharing: rnd(3) });
		if (type === 1 && chance(0.3)) Object.assign(s, { needsKey: true, secret: { key: Array.from({ length: 16 }, () => rnd(256).toString(16).padStart(2, "0")).join("").toUpperCase(), psn: rnd(1000) } });
		const hz = () => pick([451000000, 452000000, 453000000, 454000000]);
		if (type === 1) {
			Object.assign(s.fields, { net: rnd(2), colorCode: pick([1, 1, 2]) });
			s.entries = many(4).map(() => ({ cls: 0, group: 0xFF, flags: 0, control: chance(0.6), chan: 1 + rnd(4), rxHz: hz(), txHz: pick([0, 456000000]), cc: pick([null, null, 1, 2]), raw: null }));
			if (chance(0.7)) s.entries.forEach((e) => { e.rxHz = 451000000 + e.chan * 12500; e.txHz = 0; });
		} else if (type === 3) {
			Object.assign(s.fields, { wacn: pick([null, 0xBEE00, 0xBEE00]), sysid: pick([null, 0x123, 0x123, 0x124]) });
			const groups = many(3).map((_, i) => i);
			s.entries = [...groups.map((g) => ({ cls: 1, group: g, flags: 0, control: false, rfss: pick([null, 1, 2]), site: pick([null, 1, 2, 3]), raw: null })),
				...many(4).map(() => ({ cls: 0, group: groups.length && chance(0.8) ? pick(groups) : rnd(4), flags: 0, control: true, iden: rnd(3), chanNo: rnd(9), rxHz: hz(), txHz: 0, raw: null })),
				...many(2).map((_, i) => ({ cls: 2, group: i, flags: 0, control: false, baseHz: pick([451000000, 451000000, 851000000]), spacingHz: 12500, txOffsetHz: 5000000, bwHz: 12500, tdma: false, slots: 1, raw: null }))];
		} else if (type === 4) s.trafficKeys = many(3).map((_, i) => ({ slot: null, id: i + 1, seed: pick([5, 6]), flags: 0 }));
		m.systems.push(s);
	}
	M.numberAll(m);
	for (const _ of many(small ? 6 : 14)) {
		const c = M.newChannel({ number: number(m.channels, 1024), name: pick(NAMES), mode: pick(["fm", "dmr", "dmr"]), rxHz: pick(HZ), txHz: pick(HZ), power: rnd(4), rxTone: pick(["", "100.0"]), txTone: pick(["", "100.0", "D023N"]),
			bw: pick([12.5, 25]), rxOnly: chance(0.2), colorCode: rnd(2), timeslot: 1 + rnd(2), dmrId: pick([0, 0, 0, 1234]), zoneSkip: chance(0.2), noBeep: chance(0.2) });
		if (c.mode === "dmr") Object.assign(c, { contact: m.contacts.length && chance(0.7) ? pick(m.contacts) : null, rxList: m.rxLists.length && chance(0.5) ? pick(m.rxLists) : null });
		m.channels.push(c);
		if (chance(0.45)) {
			const kind = pick([1, 2, 3, 4, 5, 103]), mod = kindRow(kind).module;
			C.setKind(m, c, kind);
			if (mod.systemType && m.systems.some((s) => s.type === mod.systemType)) c.system = pick(m.systems.filter((s) => s.type === mod.systemType));
			if (kind === 2) Object.assign(c.params, { rxNac: pick([0x293, 0x123]), txNac: pick([0x293, 0x123]) });
			if (kind === 103) Object.assign(c.params, { txDgid: rnd(2), rxDgid: rnd(2) });
			if (kind === 4) Object.assign(c.params, { rxRan: rnd(2), rate9600: chance(0.5) });
			if (kind === 5) c.params.id = pick([null, 1, 2]);
			c.tagTx = chance(0.6);
			Object.assign(c, C.standIn(m, c));
		}
		M.followListen(c);
	}
	for (const c of m.channels) if (c.kind && chance(0.3)) c.fallback = pick(m.channels);
	for (const s of m.systems) if (m.channels.length && chance(0.3)) s.fallback = pick(m.channels);
	for (const _ of many(4)) m.zones.push({ name: pick(NAMES) || "Zone", slot: null, last: 0, channels: m.channels.length ? [...new Set(many(8).map(() => pick(m.channels)))] : [] });
	return m;
}

// Only the 4 KB blocks with something in them: the block's number (2 bytes) and its bytes, one after the other
const pack = (img) => {
	const parts = [];
	for (let k = 0; k * 4096 < img.bytes.length; k++) {
		const b = img.bytes.subarray(k * 4096, (k + 1) * 4096);
		if (b.some((x) => x !== 0xFF)) parts.push(Uint8Array.of(k & 0xFF, k >> 8), b.slice());
	}
	return Buffer.concat(parts);
};
const lines = [];
for (let i = 0; i < cases; i++) {
	const pair = [codeplug(chance(0.3)), codeplug(chance(0.3))];
	// tables that are nearly full
	if (chance(0.06)) while (pair[0].zones.length < LIMITS.zones - 1) pair[0].zones.push({ name: `Z${pair[0].zones.length}`, slot: null, last: 0, channels: pair[0].channels.slice(0, 1) });
	if (chance(0.06)) for (let n = 1; pair[0].rxLists.length < LIMITS.rxLists - 1 && n <= 76; n++) if (!pair[0].rxLists.some((l) => l.number === n) && pair[0].contacts.length) pair[0].rxLists.push({ number: n, name: `L${n}`, contacts: Array(1 + n % 32).fill(pair[0].contacts[0]) });
	const [a, b] = pair.map((m) => M.encode(m));
	writeFileSync(`${out}/${i}-mine.bin`, pack(a));
	writeFileSync(`${out}/${i}-theirs.bin`, pack(b));
	for (const unused of [true, false]) {
		const mine = M.decode(a.clone()), theirs = M.decode(b.clone()), zoneName = pick(["Import", "Hilltop", "A longer name than a zone holds"]);
		const include = new Set(theirs.channels.filter(() => chance(unused ? 0.2 : 0)));
		const p = planMerge(mine, theirs, { zoneName, include, unused });
		const c = { pair: i, zoneName, include: [...include].map((x) => x.number), unused };
		Object.assign(c, { mapped: p.mapped, renamed: p.renamed, duplicates: [...p.duplicates].map(([x, y]) => [x.number, y.name]), notes: p.notes,
			added: Object.fromEntries(Object.entries(p.add).map(([k, v]) => [k, v.length])), grown: p.extend.reduce((n, [, e]) => n + e.length, 0) });
		applyMerge(mine, p);
		c.full = p.notes.some((n) => n.code === "area_full");
		c.sum = c.full ? 0 : sum(M.encode(mine).bytes);
		lines.push(JSON.stringify(c));
	}
}
writeFileSync(`${out}/cases.jsonl`, lines.join("\n") + "\n");
console.log(`${lines.length} merges of ${cases} pairs`);
