// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
// The web editor's images after Delete, Move and Renumber (RFCPS_ORDER_DIR). remove and moveTo are model.js's; renumber and
// the move by one place are the few lines of app.js (move, renumber), which a script can't import.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
const J = `${process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry"}/site/static/js/codeplug`;
const { CodeplugImage } = await import(`${J}/image.js`);
const { decode, encode, remove, moveTo } = await import(`${J}/model.js`);
const out = process.argv[3];
mkdirSync(out, { recursive: true });
const load = (b) => decode(CodeplugImage.from(b));
const save = (name, m) => { const b = Uint8Array.from(encode(m).bytes); writeFileSync(`${out}/${name}.bin`, Buffer.from(b)); return b; };
// in the order given, as a table sorted by a column shows them
const pick = (m, t, ns) => ns.map((n) => (t === "zones" ? m.zones[n] : m[t].find((x) => x.number === n)));
const renumber = (m, t) => { const l = [...m[t]].sort((a, b) => a.number - b.number); l.forEach((r, i) => (r.number = i + 1)); m[t] = l; };
const move = (m, t, items, d) => {
	const list = t === "zones" ? m.zones : [...m[t]].sort((a, b) => a.number - b.number);
	const idx = items.map((x) => list.indexOf(x)).sort((a, b) => (d < 0 ? a - b : b - a));
	for (const i of idx) {
		const j = i + d;
		if (j < 0 || j >= list.length || items.includes(list[j])) continue;
		if (t !== "zones") [list[i].number, list[j].number] = [list[j].number, list[i].number];
		[list[i], list[j]] = [list[j], list[i]];
	}
	if (t !== "zones") m[t].sort((a, b) => a.number - b.number);
};

// 0: records deleted, so every table has gaps, and both VFOs name a contact, a list and an APRS configuration
const { VFO, CH_SIZE, LUCZ, channelAddr } = await import(`${J}/records.js`);
const { decodeArea, setValue, putArea } = await import(`${J}/kv.js`);
const { MODE_KEY, encodeTag } = await import(`${J}/channelmodes.js`);
const { nameCheck } = await import(`${J}/modebytes.js`);
const base = new Uint8Array(readFileSync(process.argv[2]));
for (const a of VFO) base.copyWithin(a, channelAddr(1), channelAddr(1) + CH_SIZE);	// the made-up image has none
let m = load(base);
if (m.vfo.filter(Boolean).length !== 2) throw new Error("no VFOs to check");
for (const v of m.vfo) if (v) Object.assign(v, { contact: m.contacts[3], rxList: m.rxLists[1], aprs: m.aprs[1] ?? null });
for (const c of m.channels.slice(10, 14)) c.aprs = m.aprs[1] ?? null;
// what the editor doesn't show has to go with the records too: a spare byte in each channel, a mode it doesn't know on
// three of them, and each zone's last used channel
const strange = m.channels.filter((c) => [4, 13, 30].includes(c.number));
for (const c of strange) Object.assign(c, { mode: "dmr", rxOnly: true, kind: 0 });
const start = save("start", m);
for (const c of m.channels) start[channelAddr(c.number) + 0x32] = 0x40 + c.number;
start.set([..."LUCZ"].map((x) => x.charCodeAt(0)), LUCZ);
start.set([1, 2, 0, 1, 1], LUCZ + 4);
start.fill(0, LUCZ + 72, LUCZ + 74);
let entries = decodeArea(start).entries;
for (const c of strange)
	entries = setValue(entries, MODE_KEY.tag + c.number - 1, encodeTag({ kind: 0x80, system: 0xFF, check: nameCheck(c.name), flags: 0, params: Uint8Array.of(c.number, 7) }));
putArea(start, entries);
writeFileSync(`${out}/start.bin`, Buffer.from(start));
if (load(Uint8Array.from(start)).channels.filter((c) => c.kind === 0x80).length !== 3) throw new Error("no unknown mode to check");
m = load(Uint8Array.from(start));
remove(m, "channels", pick(m, "channels", [2, 7, 8, 20]));
remove(m, "contacts", pick(m, "contacts", [1, 5]));
remove(m, "rxLists", pick(m, "rxLists", [1]));
remove(m, "aprs", pick(m, "aprs", [1]));
remove(m, "zones", pick(m, "zones", [1]));
const gaps = save("removed", m);
const T = ["channels", "contacts", "rxLists", "dtmfContacts", "aprs"];
m = load(Uint8Array.from(gaps));
for (const t of T) renumber(m, t);
save("renumbered", m);
m = load(Uint8Array.from(gaps));
moveTo(m, "channels", pick(m, "channels", [30, 12, 13]), 4);
moveTo(m, "contacts", pick(m, "contacts", [2]), 9);
moveTo(m, "zones", pick(m, "zones", [0, 2]), 4);
save("movedto", m);
// numbers nobody holds: taken as they are, with the free ones after them; and a write in between
m = load(Uint8Array.from(gaps));
moveTo(m, "channels", pick(m, "channels", [30, 12, 13]), 7);
moveTo(m, "contacts", pick(m, "contacts", [4, 2]), 5);
moveTo(m, "dtmfContacts", [...m.dtmfContacts].reverse(), 1);
moveTo(m, "zones", pick(m, "zones", [2, 0]), 2);
const free = save("movedfree", m);
m = load(Uint8Array.from(free));
moveTo(m, "channels", pick(m, "channels", [12, 7]), 30);
moveTo(m, "channels", pick(m, "channels", [1]), 12);
moveTo(m, "zones", pick(m, "zones", [1]), 1);
save("movedagain", m);
m = load(Uint8Array.from(gaps));
move(m, "channels", pick(m, "channels", [9, 10, 39]), -1);
move(m, "channels", pick(m, "channels", [1, 3]), 1);
move(m, "contacts", pick(m, "contacts", [4, 6]), 1);
move(m, "zones", pick(m, "zones", [0, 1]), -1);
move(m, "zones", pick(m, "zones", [1]), 1);
save("moved", m);
console.log(T.map((t) => `${t} ${m[t].length}`).join(", "), "vfo", m.vfo.filter(Boolean).length);
