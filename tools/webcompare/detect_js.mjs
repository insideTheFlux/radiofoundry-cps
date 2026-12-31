// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
//
// What the web editor takes a file for when it is opened (codeplug/detect.js, codeplug/open.js): made-up codeplugs in every
// layout, and thousands of random edits and cuts of them; then copies of a radio's memory and radio backups with one or two
// of them at the places where the radios keep theirs. No radio and no personal data.
//   node detect_js.mjs OUT_DIR RADIOS_JSON
// RADIOS_JSON          the radios and their places (radios.py)
// OUT_DIR/names.txt    a name field in hex, a tab, "good", "bad" or "empty"
// OUT_DIR/NAME.bin     the files the cases start from
// OUT_DIR/cases.jsonl  one case a line: {base, len, edits: [[offset, hex]], layout, good, bad, kind, sum, named}. kind is
//                      what openFile returns, sum a checksum of the image it opens, named the layout once every record
//                      in use has a name the firmware takes
// OUT_DIR/chips.jsonl  one memory a line: {size, fill, parts: [[offset, NAME]], edits, kind, from, sum, cut} and, for a backup,
//                      board, spi and rfoundry. named: kind and sum if the codeplug isn't refused for its records' names
// OUT_DIR/backup.zip   a backup as the web installer makes it, and backup.sum its image's checksum
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
const R = process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry";
const J = `${R}/site/static/js`;
const { classify, latinName } = await import(`${J}/codeplug/detect.js`);
const { openFile } = await import(`${J}/editor/files.js`);
const { fromBytes } = await import(`${J}/codeplug/open.js`);
const { makeBundle } = await import(`${J}/flasher/backup.js`);
const { TFTP_SIZE, CODEPLUG_SPAN } = await import(`${J}/codeplug/image.js`);
const M = await import(`${J}/codeplug/model.js`);
const Q = await import(`${J}/codeplug/records.js`);
const { RDT_MD380, RDT_UV380, RDT_HEADER } = await import(`${J}/codeplug/stock_tyt.js`);
const iddb = await import(`${J}/codeplug/iddb.js`);
const { Stock, uv380 } = await import(`${R}/site/tests/stockfix.mjs`);
const out = process.argv[2];
const { radios } = JSON.parse(readFileSync(process.argv[3], "utf8"));
mkdirSync(out, { recursive: true });

let seed = 20261225;
const rnd = (n) => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return Math.floor((seed >>> 8) / 0x1000000 * n); };
const pick = (a) => a[rnd(a.length)], chance = (p) => rnd(1000) < p * 1000;
const hex = (b) => Buffer.from(b).toString("hex");

// Name fields: bytes the rule tells apart, whole characters, and what follows the end
const EDGE = [0x00, 0xFF, 0x1F, 0x20, 0x41, 0x7E, 0x7F, 0x80, 0x85, 0x86, 0x9F, 0xA0, 0xBF, 0xC3, 0xE0, 0xE4, 0xED, 0xEF, 0xF0, 0xFE];
const TEXT = ["北", "中继", "é", "A", "Rpt", "…", "臺"].map((s) => [...Buffer.from(s)]);
function field(len = 16) {
	const f = new Uint8Array(len).fill(pick([0xFF, 0xFF, 0x00])), parts = [];
	const kind = rnd(4);
	for (let n = rnd(7); n > 0; n--) parts.push(...(kind === 0 ? [rnd(256)] : kind === 1 ? [pick(EDGE)] : pick(TEXT)));
	if (rnd(6) === 0) parts.splice(rnd(parts.length + 1), 0, pick(EDGE));
	f.set(parts.slice(0, len));
	if (rnd(8) === 0) f[rnd(len)] = pick(EDGE);
	return f;
}
const lines = [];
for (let i = 0; i < 20000; i++) {
	const f = field(pick([8, 16])), n = latinName(f, 0, f.length);
	lines.push(`${hex(f)}\t${n.ok ? (n.text ? "good" : "empty") : "bad"}`);
}
writeFileSync(`${out}/names.txt`, lines.join("\n") + "\n");

// The files the cases start from
function codeplug(names, own = { radioName: "N0CALL", dmrId: 9991234 }) {
	const m = M.empty();
	Object.assign(m.general, own);
	names.forEach((name, i) => {
		m.contacts.push(M.newContact({ number: i + 1, name, id: 9000 + i }));
		m.channels.push(M.newChannel({ number: i + 1, name, rxHz: 145000000 + i * 12500, txHz: 145000000 + i * 12500 }));
	});
	m.rxLists.push({ number: 1, name: names[0], contacts: m.contacts.slice(0, 8) });
	m.zones.push({ name: names[0], channels: m.channels.slice(0, 40), slot: null });
	return m;
}
const saved = (m) => M.encode(m).bytes.slice(0, CODEPLUG_SPAN);
const bases = {
	chinese: saved(codeplug(["北京中继", "上海中继", "臺灣轉發", "BJ中继 1"])),
	latin: saved(codeplug(["Köln …", "A → B", "Café", "Repeater", "Simplex", "Hilltop"])),
	many: saved(codeplug(Array.from({ length: 200 }, (_, i) => `Channel ${i + 1}`))),
	blank: saved(M.empty()),
	uv380: uv380().b,
};
const md = new Stock("tyt-md380");
md.general({ name: "MD380 TEST", id: 1234567, boot1: "Boot", boot2: "Two" });
for (let i = 1; i <= 12; i++) md.channel(i, { name: `Stock ${i}`, mode: i & 1 ? "fm" : "dmr", rx: 146520000 + i * 12500 });
md.contact(1, { name: "TG 9", id: 9, type: "group" });
md.zone(1, "Zone One", [1, 2]);
bases.md380 = md.b;
bases.rdt = new Uint8Array(RDT_MD380);
bases.rdt.set(md.b, RDT_HEADER);
bases.md380dump = new Uint8Array(0x100000).fill(0xFF);
bases.md380dump.set(md.b);
// RadioFoundry's codeplug on stock bytes, and a radio put back on its stock firmware
bases.both = uv380().b.slice();
bases.both.set(bases.chinese);
bases.back = bases.many.slice();
bases.back.fill(0xFF, 0, 0x2000);
bases.back.set(md.b.subarray(0x2000), 0x2000);
// A stock DM-32UV's data flash (dm32-stock-codeplug.md): block 0x12's channels
bases.dm32 = new Uint8Array(0xC9000).fill(0xFF);
{
	const a = 0x5000, n = 20;
	bases.dm32[a + 0xFFF] = 0x12;
	bases.dm32.set([n, 0], a);
	for (let i = 0; i < n; i++) {
		const r = a + 0x10 + i * 0x30, f = 14500000 + i * 1250, bcd = String(f).padStart(8, "0").match(/../g).reverse().map((x) => parseInt(x, 16));
		bases.dm32.fill(0, r, r + 0x30);
		bases.dm32.set(Buffer.from(`Stock ${i + 1}`), r);
		bases.dm32.set(bcd, r + 0x10);
		bases.dm32.set(bcd, r + 0x14);
	}
}
// Ones whose tables run over several blocks, with gaps, the blocks in any order: 200 channels, 250 contacts and 40 zones, and more
// than RadioFoundry holds (1024 channels, 1024 contacts, 68 zones)
const BIG = [];
for (const [name, nChannels, nContacts, nZones] of [["dm32big", 200, 250, 40], ["dm32full", 1500, 1500, 200]]) {
	const b = bases[name] = new Uint8Array(0xC9000).fill(0xFF), slots = Array.from({ length: 60 }, (_, i) => i).sort(() => rnd(3) - 1), at = {};
	const page = (id) => { const a = 0x1000 + slots.pop() * 0x1000; b[a + 0xFFF] = id; at[id] = a; BIG.push(a); return a; };
	const text = (a, s, n = 16) => { b.fill(0, a, a + n); b.set(Buffer.from(s).subarray(0, n), a); };
	const rec = (first, head, size, i) => { const n0 = Math.floor((0xFFF - head) / size), n = Math.floor(0xFFF / size); return i < n0 ? at[first] + head + i * size : at[first + 1 + Math.floor((i - n0) / n)] + ((i - n0) % n) * size; };
	const blocks = (first, n) => Array.from({ length: n }, (_, i) => first + i);
	for (const id of [0x04, 0x0F, 0x42, 0x67, ...blocks(0x12, Math.ceil((nChannels + 1) / 85)), ...blocks(0x44, Math.ceil(nContacts / 170)), ...blocks(0x5C, Math.ceil(nZones / 28))]) page(id);
	b.set([nChannels & 0xFF, nChannels >> 8], at[0x12]); b[at[0x5C]] = nZones; b[at[0x67]] = 1;
	text(at[0x04] + 1, "Hello", 14); text(at[0x04] + 0x0F, "World", 14);
	b.set([0x23, 0x01, 0x98], at[0x67] + 0x10); text(at[0x67] + 0x13, "N0CALL", 13);
	for (let i = 0; i < nChannels; i++) {
		if (i % 37 === 36) continue;
		const a = rec(0x12, 0x10, 0x30, i), f = 44000000 + i * 1250, bcd = (v) => String(v).padStart(8, "0").match(/../g).reverse().map((x) => parseInt(x, 16)), dmr = i % 3 !== 0;
		b.fill(0, a, a + 0x30);
		text(a, i % 41 === 40 ? "\u4e2d\u7ee7" : `Channel ${i + 1}`);
		b.set(bcd(f), a + 0x10); b.set(bcd(f + 500000), a + 0x14);
		b[a + 0x18] = (dmr ? 0x10 : 0) | (rnd(3) << 1); b[a + 0x19] = rnd(256); b[a + 0x1D] = rnd(32); b[a + 0x1F] = rnd(5);
		b.set(pick([[0xFF, 0xFF], [0x35, 0x10], [0x23, 0x80], [0x99, 0x80]]), a + 0x21); b.set(pick([[0xFF, 0xFF], [0x00, 0x10]]), a + 0x23);
		const c = pick([0, 1 + rnd(nContacts), 1 + rnd(4095)]);
		b.set([1 | ((c >> 8) << 4), c & 0xFF], at[0x42] + 2 * i);
	}
	for (let i = 0; i < nContacts; i++) {
		if (i % 29 === 28) continue;
		const a = rec(0x44, 0, 0x18, i), id = 3000 + rnd(400);
		text(a + 2, `TG ${id} ${i}`); b.set([id & 0xFF, id >> 8, 0, pick([3, 4, 4, 4, 9])], a + 0x13);
	}
	for (let i = 0; i < 4; i++) {
		const a = at[0x0F] + 0x10 + i * 0x6D;
		text(a + 1, `List ${i + 1}`, 11);
		for (let k = 0; k < 8; k++) { const id = 3000 + rnd(500); b.set([id & 0xFF, id >> 8, 0], a + 0x0C + 3 * k); }
	}
	for (let i = 0; i < nZones; i++) {
		const a = rec(0x5C, 0x10, 0x91, i), n = 1 + rnd(12);
		text(a, `Zone ${i + 1}`); b[a + 0x10] = n;
		for (let k = 0; k < n; k++) { const c = 1 + rnd(nChannels + 5); b.set([c & 0xFF, c >> 8], a + 0x11 + 2 * k); }
	}
}
// Files that hold no codeplug
bases.noise = Uint8Array.from({ length: CODEPLUG_SPAN }, () => rnd(256));
bases.firmware = bases.noise.slice(0, 900000);
bases.firmware.set(Buffer.from("OutSecurityBin"));
bases.uvrdt = new Uint8Array(RDT_UV380).fill(0xFF);
// A codeplug with an ID database past its end, in a dump that goes on
{
	const m = codeplug(["Repeater", "Simplex"]), img = M.encode(m);
	iddb.write(img, Array.from({ length: 30000 }, (_, i) => ({ id: 9990001 + i, text: `N0${i} Somebody Somewhere` })), { format: "N" });
	bases.iddb = new Uint8Array(0x200000).fill(0x5A);
	bases.iddb.set(img.bytes);
}
for (const [name, b] of Object.entries(bases)) writeFileSync(`${out}/${name}.bin`, b);

// Random bytes in a name of a stock TYT codeplug can be half a UTF-16 character, which no text has: the web editor stores it as it
// is, this editor puts U+FFFD there. Such a conversion is no case
const halfCharacter = (b) => { for (let i = b.indexOf(0xED); i >= 0; i = b.indexOf(0xED, i + 1)) if (b[i + 1] >= 0xA0 && b[i + 1] <= 0xBF && (b[i + 2] & 0xC0) === 0x80) return true; return false; };

// A sum both sides can make fast: 32-bit little-endian words, h = h * 31 + word
function sum(b) {
	let h = 0;
	for (let i = 0; i + 3 < b.length; i += 4) h = (Math.imul(h, 31) + (b[i] | (b[i + 1] << 8) | (b[i + 2] << 16) | (b[i + 3] << 24))) | 0;
	return h >>> 0;
}

// Random edits where the check looks: names, frequencies, in-use bits, counts, the two general settings
const EE_BITMAPS = [Q.bankBitmap(0), Q.bankBitmap(1), Q.ZONE_BITMAP];
function edit() {
	const n = 1 + rnd(210), at = pick([
		() => [Q.channelAddr(n), field()], () => [Q.channelAddr(n), field()], () => [Q.channelAddr(1 + rnd(8)), field()],
		() => [Q.channelAddr(n) + 0x10, [rnd(256), rnd(256), rnd(256), rnd(256)]],
		() => [pick(EE_BITMAPS) + rnd(8), [rnd(256)]],
		() => [Q.ZONE_DATA + rnd(3) * 0xB0, field()],
		() => [Q.CONTACTS + rnd(8) * Q.CONTACT_SIZE, field()],
		() => [Q.LIST_COUNTS + rnd(4), [pick([0, 1, 9, 33, 34, 200, 0xFF])]], () => [Q.LISTS + rnd(4) * Q.LIST_SIZE, field()],
		() => [Q.GENERAL, field(8)], () => [Q.GENERAL + 8, pick([[0, 0, 0, 0], [0xFF, 0xFF, 0xFF, 0xFF], [0x09, 0x99, 0x12, 0x34]])],
		() => [0x2084, pick([[0, 0, 0], [0xFF, 0xFF, 0xFF], [0x39, 0x30, 0x00]])],	// a stock TYT DMR ID
		() => [0x1EE00 + rnd(12) * 64 + 0x20, pick([[0x41, 0x00, 0x00, 0x00], [0x07, 0x00], [0x17, 0x53, 0xAC, 0x4E, 0, 0]])],
		() => [0x1EE00 + rnd(12) * 64 + 0x10, [rnd(256), rnd(256), rnd(256), rnd(256)]],
		() => [0x110000 + rnd(4) * 64 + 0x10, [rnd(256), rnd(256), rnd(256), rnd(256)]],
		() => [0x5010 + rnd(20) * 0x30, field()],
		() => [pick(BIG) + rnd(0xF00), chance(0.3) ? field() : [rnd(256)]],
		() => [pick(BIG) + rnd(24), [rnd(256), rnd(256)]],
	])();
	return [at[0], Uint8Array.from(at[1])];
}

// The same file with a plain name in every record that has none, or one in other letters: anything without a control character up
// to its end
function named(b) {
	const c = b.slice(), is = (a, len, v) => c.subarray(a, a + len).every((x) => v.includes(x));
	const text = (a, len) => {
		for (const x of c.subarray(a, a + len)) {
			if (x === 0x00 || x === 0xFF) break;
			if (x < 0x20 || x === 0x7F) return false;
		}
		return true;
	};
	const fill = (a, used, len = 16) => { if (used && a + len <= c.length && text(a, len)) c.set([0x58, ...Array(len - 1).fill(0)], a); };
	const written = (a, len) => !is(a, len, [0xFF]);
	const bit = (a, k) => c[a + (k >> 3)] & (1 << (k & 7));
	fill(Q.GENERAL, true, 8);
	for (let n = 0; n < 1024; n++) {
		const a = Q.channelAddr(n + 1);
		fill(a, bit(Q.bankBitmap(n >> 7), n & 127) && written(a, Q.CH_SIZE) && Q.decodeChannel(c.subarray(a, a + Q.CH_SIZE)));
	}
	const size = 16 + 2 * Q.zoneLayout(c);
	for (let n = 0; n < 68; n++) fill(Q.ZONE_DATA + n * size, bit(Q.ZONE_BITMAP, n) && written(Q.ZONE_DATA + n * size, size));
	for (let n = 0; n < 1024; n++) {
		const a = Q.CONTACTS + n * Q.CONTACT_SIZE;
		fill(a, Q.decodeContact(c.subarray(a, a + Q.CONTACT_SIZE)));
	}
	for (let n = 0; n < 76; n++) fill(Q.LISTS + n * Q.LIST_SIZE, c[Q.LIST_COUNTS + n] > 0 && c[Q.LIST_COUNTS + n] <= 33);
	return c;
}

const cases = [], seen = {};
async function check(base, edits, len) {
	const b = new Uint8Array(len);
	b.set(bases[base].subarray(0, len));
	for (const [a, x] of edits) if (a + x.length <= len) b.set(x, a);
	const { layout, good, bad } = classify(b);
	let kind, at = 0;
	try {
		const f = await openFile("file.bin", b, { radios });
		kind = f.kind;
		if (f.kind === "converted" && halfCharacter(f.image.bytes)) return;
		if (f.image) at = sum(f.image.bytes);
	} catch (e) {
		kind = e.code ?? String(e);
	}
	cases.push(JSON.stringify({ base, len, edits: edits.filter(([a, x]) => a + x.length <= len).map(([a, x]) => [a, hex(x)]), layout, good, bad, kind, sum: at,
		named: kind === "foreign" ? classify(named(b)).layout : undefined }));
	const k = `${layout} ${kind}`;
	seen[k] = (seen[k] ?? 0) + 1;
}
for (const [name, b] of Object.entries(bases)) {
	await check(name, [], b.length);
	for (const len of [0, 100, 0x3000, 0x40000, TFTP_SIZE - 1, TFTP_SIZE, b.length - 1]) if (len < b.length) await check(name, [], len);
}
const names = Object.keys(bases).filter((n) => !["noise", "firmware", "uvrdt", "iddb"].includes(n));
for (let i = 0; i < 700; i++) {
	const base = pick(names), edits = Array.from({ length: 1 + rnd(pick([4, 12, 40])) }, edit);
	await check(base, edits, rnd(10) ? bases[base].length : pick([TFTP_SIZE, TFTP_SIZE + rnd(1000), bases[base].length - rnd(5000)]));
}
writeFileSync(`${out}/cases.jsonl`, cases.join("\n") + "\n");
console.log(cases.length, "cases", JSON.stringify(seen));

// --- Copies of a radio's memory, and backups ---

// The .zip is only a wrapping here: stored, it is made much faster
const packed = globalThis.CompressionStream;
globalThis.CompressionStream = undefined;
bases.settings = (() => {
	const m = M.empty();
	m.general.radioName = "N0CALL";
	return saved(m);
})();
bases.stray = saved(codeplug(["Stray"], {}));
for (const n of ["settings", "stray"]) writeFileSync(`${out}/${n}.bin`, bases[n]);
const places = [...new Set(radios.map((r) => r.codeplug.base))].sort((a, b) => a - b);
const chips = [], met = {};
async function opened(b, radio) {
	try {
		const file = radio ? await makeBundle({ radio: { board: radio.board, name: radio.board }, firmware_now: { kind: radio.kind } },
			[{ file: "part.bin", what: radio.what, addr: 0, data: b, complete: true }]) : b;
		const f = await openFile(radio ? "b.zip" : "file.bin", file, { radios });
		if (f.kind === "converted" && halfCharacter(f.image.bytes)) return null;
		return { kind: f.kind, from: f.from, sum: f.image ? sum(f.image.bytes) : 0, cut: !!f.cut };
	} catch (e) {
		if (!e.code) throw e;
		return { kind: e.code, sum: 0, cut: false };
	}
}
// parts: [[offset, name]], the codeplug's last; radio: the backup's, with the name of its part and the firmware it ran
async function chip(size, fill, parts, edits, radio = null) {
	const b = new Uint8Array(size).fill(fill);
	for (const [at, name] of parts) b.set(bases[name].subarray(0, Math.max(0, size - at)), at);
	const fits = edits.filter(([a, x]) => a + x.length <= size);
	for (const [a, x] of fits) b.set(x, a);
	const r = await opened(b, radio), base = parts.at(-1)?.[0] ?? 0;
	if (!r) return;
	// the same with plain names: this editor opens the codeplug then, as it is
	const c = b.slice();
	c.set(named(b.subarray(base, base + CODEPLUG_SPAN)), base);
	const n = await opened(c, radio);
	if (n?.kind === "image" && r.kind !== "image") {
		const end = Math.min(...radios.filter((x) => x.codeplug.base === base && (!radio || x.id === radio.board)).map((x) => x.codeplug.end));
		r.named = { kind: "image", sum: sum(fromBytes(b, null, { layout: "openfw", base, end: base ? end : Infinity }).image.bytes) };
	}
	chips.push(JSON.stringify({ size, fill, parts, edits: fits.map(([a, x]) => [a, hex(x)]), ...r,
		...(radio && { board: radio.board, spi: radio.what === "spi-flash", rfoundry: radio.kind === "rfoundry" }) }));
	const k = `${radio ? "backup" : "dump"} ${r.kind}${r.from ? ` ${r.from}` : ""}${r.cut ? " cut" : ""}`;
	met[k] = (met[k] ?? 0) + 1;
}
const editsAt = (base) => Array.from({ length: rnd(30) }, edit).map(([a, x]) => [base + a, x]);
const ours = ["chinese", "latin", "many", "settings", "stray", "blank", "noise"], stock = ["dm32", "uv380", "md380", null];
const full = (base) => base + CODEPLUG_SPAN;
for (const base of places) {
	for (const o of ours) {
		for (const s of base ? stock : [null]) await chip(full(base), 0xFF, [...(s ? [[0, s]] : []), [base, o]], []);
	}
	await chip(full(base) + 0x100000, 0xFF, [[base, "iddb"]], []);
	await chip(full(base), 0xFF, [[base, "iddb"]], []);	// cut inside its ID database
	await chip(full(base), 0, [], []);
}
for (const [x, y] of [["many", "stray"], ["stray", "many"], ["latin", "latin"]]) await chip(full(places.at(-1)), 0xFF, [[0, x], [places.at(-1), y]], []);
for (let i = 0; i < 60; i++) {
	const base = pick(places), s = pick(stock);
	await chip(full(base) - (rnd(4) ? 0 : rnd(0x80000)), rnd(8) ? 0xFF : 0, [...(s && base ? [[0, s]] : []), [base, pick(ours)]], [...editsAt(base), ...editsAt(0)]);
}
for (const { id, codeplug: { base } } of radios) {
	for (const what of ["spi-flash", "c7000-data", "c7000-data-start"]) {
		for (const kind of ["rfoundry", "stock"]) {
			const s = pick(stock);
			await chip(full(base), 0xFF, [...(s && base ? [[0, s]] : []), [base, pick(ours)]], rnd(2) ? editsAt(base) : [], { board: id, what, kind });
			if (rnd(3) === 0) await chip(full(0), 0xFF, [[0, pick(stock.slice(0, 3))]], [], { board: id, what, kind });
		}
	}
}
// a radio that the list doesn't have, a copy that is too short, and one of a radio with nothing in it
await chip(full(places.at(-1)), 0xFF, [[places.at(-1), "latin"]], [], { board: "no-such-radio", what: "spi-flash", kind: "rfoundry" });
await chip(TFTP_SIZE - 1, 0xFF, [[0, "latin"]], [], { board: "mduv380", what: "spi-flash", kind: "rfoundry" });
await chip(full(0), 0xFF, [], [], { board: "mduv380", what: "spi-flash", kind: "rfoundry" });
writeFileSync(`${out}/chips.jsonl`, chips.join("\n") + "\n");
console.log(chips.length, "memories and backups", JSON.stringify(met));

// One backup whole, packed as the web installer does, for the app to open
globalThis.CompressionStream = packed;
{
	const { id, codeplug: { base } } = radios.find((r) => r.codeplug.base === places.at(-1)), data = new Uint8Array(full(base)).fill(0xFF);
	data.set(bases.dm32);
	data.set(bases.chinese, base);
	const zip = await makeBundle({ radio: { board: id, name: "A made-up radio" }, firmware_now: { kind: "rfoundry" } }, [{ file: "spi-flash.bin", what: "spi-flash", addr: 0, data, complete: true }]);
	const f = await openFile("backup.zip", zip, { radios });
	writeFileSync(`${out}/backup.zip`, zip);
	writeFileSync(`${out}/backup.sum`, String(sum(f.image.bytes)));
}
