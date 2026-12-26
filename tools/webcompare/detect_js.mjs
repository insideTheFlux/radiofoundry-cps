// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
//
// What the web editor takes a file for when it is opened (codeplug/detect.js, editor/files.js): made-up codeplugs in every
// layout, and thousands of random edits and cuts of them. No radio and no personal data.
//   node detect_js.mjs OUT_DIR
// OUT_DIR/names.txt    a name field in hex, a tab, "good", "bad" or "empty"
// OUT_DIR/NAME.bin     the files the cases start from
// OUT_DIR/cases.jsonl  one case a line: {base, len, edits: [[offset, hex]], layout, good, bad, kind, sum, named}. kind is
//                      what openFile returns, sum a checksum of the image it opens, named the layout once every record
//                      in use has a name
import { mkdirSync, writeFileSync } from "node:fs";
const R = process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry";
const J = `${R}/site/static/js`;
const { classify, latinName } = await import(`${J}/codeplug/detect.js`);
const { openFile } = await import(`${J}/editor/files.js`);
const { TFTP_SIZE, CODEPLUG_SPAN } = await import(`${J}/codeplug/image.js`);
const M = await import(`${J}/codeplug/model.js`);
const Q = await import(`${J}/codeplug/records.js`);
const { RDT_MD380, RDT_UV380, RDT_HEADER } = await import(`${J}/codeplug/stock_tyt.js`);
const iddb = await import(`${J}/codeplug/iddb.js`);
const { Stock, uv380 } = await import(`${R}/site/tests/stockfix.mjs`);
const out = process.argv[2];
mkdirSync(out, { recursive: true });

let seed = 20261225;
const rnd = (n) => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return Math.floor((seed >>> 8) / 0x1000000 * n); };
const pick = (a) => a[rnd(a.length)];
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
	])();
	return [at[0], Uint8Array.from(at[1])];
}

// The same file with a name in every record that lacks only that
function named(b) {
	const c = b.slice(), is = (a, len, v) => c.subarray(a, a + len).every((x) => v.includes(x));
	const fill = (a, used) => { if (used && is(a, 16, [0x00, 0xFF])) c[a] = 0x58; };
	const written = (a, len) => !is(a, len, [0xFF]);
	const bit = (a, k) => c[a + (k >> 3)] & (1 << (k & 7));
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
		const f = await openFile("file.bin", b);
		kind = f.kind;
		// this editor leaves the radio's own settings behind when it opens a file (web #2285 proposes the same)
		if (f.image) at = sum(f.image.bytes.fill(0xFF, 0x11000, 0x1B000));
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
