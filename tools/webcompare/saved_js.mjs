// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
//
// What the web editor's Save leaves out of a file (editor/app.js saveFile, codeplug/unused.js): made-up codeplugs with random
// bytes where nothing belongs, in records not in use and behind the ends of lists, with settings areas of every kind and ID
// databases of every format. No radio and no personal data.
//   node saved_js.mjs OUT_DIR
// OUT_DIR/NAME.bin     the images the cases start from
// OUT_DIR/cases.jsonl  one case a line: {base, edits: [[offset, hex]], files: [[keys, codeplug.bin, length, sum]]}. keys says
//                      whether the secret keys are included, sum is a checksum of the file
import { mkdirSync, writeFileSync } from "node:fs";
const R = process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry";
const J = `${R}/site/static/js`;
const M = await import(`${J}/codeplug/model.js`);
const Q = await import(`${J}/codeplug/records.js`);
const { CodeplugImage } = await import(`${J}/codeplug/image.js`);
const { newSystem, withoutSecrets } = await import(`${J}/codeplug/channelmodes.js`);
const { KV_ADDR, KV_SIZE } = await import(`${J}/codeplug/kv.js`);
const { clearUnused } = await import(`${J}/codeplug/unused.js`);
const iddb = await import(`${J}/codeplug/iddb.js`);
const { saveBytes, tftpBytes, dropUnreadable } = await import(`${J}/editor/files.js`);
const out = process.argv[2];
mkdirSync(out, { recursive: true });

let seed = 20261226;
const rnd = (n) => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return Math.floor((seed >>> 8) / 0x1000000 * n); };
const pick = (a) => a[rnd(a.length)];
const hex = (b) => Buffer.from(b).toString("hex");
const junk = (n) => Uint8Array.from({ length: n }, () => pick([0x00, 0x01, 0x03, 0x41, 0x7F, 0xFF, rnd(256), rnd(256)]));

const m = M.empty();
Object.assign(m.general, { radioName: "N0CALL", dmrId: 9991234, bootLine1: "Made up" });
for (let i = 1; i <= 12; i++) {
	m.contacts.push(M.newContact({ number: i, name: `TG ${i}`, id: 9000 + i }));
	m.channels.push(M.newChannel({ number: i * 40, name: `Channel ${i}`, rxHz: 145000000 + i * 12500, txHz: 145000000 + i * 12500 }));
}
m.rxLists.push({ number: 1, name: "List", contacts: m.contacts.slice(0, 5) }, { number: 3, name: "Three", contacts: m.contacts.slice(3, 9) });
m.zones.push({ name: "One", channels: m.channels.slice(0, 6), slot: null }, { name: "Two", channels: m.channels.slice(4), slot: null });
m.dtmfContacts.push({ number: 1, name: "Gate", code: "12A#" }, { number: 9, name: "Light", code: "7" });
m.vfo[0] = { ...m.channels[0] };
const s = newSystem(m, 5, "Club AES");
s.trafficKeys = [{ id: 1, key: "5E6F7A8B".repeat(8) }];
m.systems.push(s);
const start = M.encode(m), names = (n) => Array.from({ length: n }, (_, i) => ({ id: 9990001 + i, text: `N0${(i * 7919) % 99991} Somebody` }));
const bases = { plain: start, blank: M.encode(M.empty()) };
for (const [name, format, n] of [["dbN", "N", 25000], ["dbC", "C", 40000], ["dbn", "N", 100]]) {
	bases[name] = start.clone();
	iddb.write(bases[name], names(n), { format });
}
bases.dbn.bytes[0x50002] = 0x6E;	// its second area is where the voice prompts go
bases.zones16 = start.clone();	// the older zone table
bases.zones16.bytes.fill(0xFF, Q.ZONE_DATA, Q.ZONE_DATA + 68 * Q.ZONE_RECORD);
for (const [i, name] of ["First", "Second", "Third"].entries()) bases.zones16.bytes.set([...Buffer.from(name.padEnd(16, "\xFF"), "latin1"), 40, 0, 80, 0, 0, 0], Q.ZONE_DATA + i * 48);
for (const [name, img] of Object.entries(bases)) writeFileSync(`${out}/${name}.bin`, img.bytes);

const TAGS = [[Q.LUCZ, "4c55435a"], [0x20000, "4f70656e4744373701000000"], [0x50000, "49644e59"], [0x50000, "4964430020"], [KV_ADDR, "52464b56"]];
function edit(size) {
	const at = pick([
		() => rnd(size), () => rnd(size), () => rnd(0xB000), () => 0x9B000 + rnd(0x14000),
		() => pick([Q.bankBitmap(rnd(8)), Q.ZONE_BITMAP]) + rnd(16),
		() => Q.channelAddr(1 + rnd(500)) + rnd(Q.CH_SIZE), () => Q.ZONE_DATA + rnd(4 * Q.ZONE_RECORD), () => Q.CONTACTS + rnd(20 * Q.CONTACT_SIZE),
		() => Q.LIST_COUNTS + rnd(6), () => Q.LISTS + rnd(6 * Q.LIST_SIZE), () => Q.DTMF_CONTACTS + rnd(12 * 32), () => Q.APRS_BASE + rnd(8 * 64),
		() => Q.VFO[rnd(2)] + rnd(56), () => Q.GENERAL + rnd(0x28), () => 0x1400 + rnd(0x80), () => 0x7500 + rnd(0x60), () => Q.LUCZ + rnd(100),
		() => 0x20000 + rnd(80), () => 0x50000 + rnd(12), () => KV_ADDR + rnd(KV_SIZE), () => KV_ADDR + rnd(16),
	])();
	if (rnd(12) === 0) {
		const [a, h] = pick(TAGS);
		return [a, Uint8Array.from(Buffer.from(h, "hex"))];
	}
	return [at, junk(1 + rnd(pick([2, 20, 60])))];
}
function sum(b) {
	let h = 0;
	for (let i = 0; i + 3 < b.length; i += 4) h = (Math.imul(h, 31) + (b[i] | (b[i + 1] << 8) | (b[i + 2] << 16) | (b[i + 3] << 24))) | 0;
	return h >>> 0;
}
const cases = [];
let erased = 0;
for (let i = 0; i < 400; i++) {
	const base = pick([...Object.keys(bases), "plain", "plain"]), size = bases[base].bytes.length;
	const edits = i ? Array.from({ length: rnd(pick([6, 60, 200])) }, () => edit(size)).filter(([a, x]) => a + x.length <= size) : [];
	// left out: a plain text database under the letter C, which the web editor takes for its compact one and then loses count
	const all = bases[base].bytes.slice(0x50000, 0x50004);
	for (const [a, x] of edits) x.forEach((v, k) => { if (a + k >= 0x50000 && a + k < 0x50004) all[a + k - 0x50000] = v; });
	if (all[0] === 0x49 && all[1] === 0x64 && all[2] === 0x43 && all[3] >= 0x4A) continue;
	const files = [];
	for (const keys of [false, true]) {
		const img = new CodeplugImage(bases[base].bytes.slice());
		for (const [a, x] of edits) img.bytes.set(x, a);
		withoutSecrets(img.bytes, keys);
		if (!keys) dropUnreadable(img.bytes);
		const was = img.bytes.slice();
		clearUnused(img.bytes);
		for (let k = 0; k < was.length; k++) if (was[k] !== img.bytes[k]) erased++;
		for (const tftp of [false, true]) {
			const file = tftp ? tftpBytes(img) : saveBytes(img);
			files.push([keys, tftp, file.length, sum(file)]);
		}
	}
	cases.push(JSON.stringify({ base, edits: edits.map(([a, x]) => [a, hex(x)]), files }));
}
writeFileSync(`${out}/cases.jsonl`, cases.join("\n") + "\n");
console.log(cases.length, "codeplugs,", erased, "bytes left out of their files");
