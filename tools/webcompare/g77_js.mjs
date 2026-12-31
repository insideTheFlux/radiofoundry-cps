// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
//
// Made-up codeplug files of the OpenGD77 CPS (.g77, docs/spec/codeplug-g77.md), some of them with wrong values, and what the
// web editor makes of each. No file of anybody's, no personal data.
//   node g77_js.mjs OUT_DIR
// OUT_DIR/cases.jsonl  one file a line: {writes: [[offset, hex]], error, sum, counts, notes}. A file is 131072 bytes of 0xFF
//                      with the writes made in order; error is where it is refused ("" if it opens), sum a checksum of the
//                      image it becomes
import { mkdirSync, writeFileSync } from "node:fs";
const R = process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry";
const J = `${R}/site/static/js/codeplug`;
const { importG77, BadG77, G77_SIZE } = await import(`${J}/g77.js`);
const { empty, encode } = await import(`${J}/model.js`);
const out = process.argv[2];
mkdirSync(out, { recursive: true });

let seed = 20261230;
const rnd = (n) => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return Math.floor((seed >>> 8) / 0x1000000 * n); };
const pick = (a) => a[rnd(a.length)], chance = (p) => rnd(1000) < p * 1000;
const some = (n, max) => [...new Set(Array.from({ length: n }, () => 1 + (chance(0.7) ? rnd(Math.min(max, 12)) : rnd(max))))];
const bcd = (v, digits) => { let w = 0; for (let i = 0; i < digits; i++) w += (Math.floor(v / 10 ** i) % 10) * 16 ** i; return w; };
const le = (w, n = 4) => Array.from({ length: n }, (_, i) => Math.floor(w / 256 ** i) & 0xFF), be = (w) => le(w).reverse();
const BANKS = [14224, 45504, 52688, 59872, 67056, 74240, 81424, 88608];
const sum = (b) => { let h = 0x811C9DC5; for (const x of b) h = Math.imul(h ^ x, 0x01000193) >>> 0; return h; };

function file() {
	const b = new Uint8Array(G77_SIZE).fill(0xFF), writes = [], used = [];
	const put = (at, bytes) => { b.set(bytes, at); writes.push([at, Buffer.from(bytes).toString("hex")]); };
	const text = (len, odd = 0.06) => {
		const n = 1 + rnd(len), f = Array(len).fill(chance(0.8) ? 0xFF : 0x00);
		for (let i = 0; i < n; i++) f[i] = chance(odd) ? pick([0x07, 0x16, 0x7F, 0x80, 0x9F, 0xA0, 0xAC, 0xE9, 0xFC, 0xFE]) : 0x20 + rnd(0x5F);
		return f;
	};
	const rec = (at, bytes) => { put(at, bytes); used.push([at, bytes.length]); };
	const marks = BANKS.map(() => new Uint8Array(16)), zoneMarks = new Uint8Array(32), listMarks = new Uint8Array(76);
	const contacts = some(rnd(9), 1024), lists = some(rnd(5), 76), aprs = some(rnd(4), 8), channels = some(chance(0.97) ? 1 + rnd(12) : 0, 1024);
	const ref = (have, max) => (chance(0.15) ? 0 : chance(0.85) && have.length ? pick(have) : rnd(max + 1));
	const coord = () => { const v = ((chance(0.5) ? 0x800000 : 0) + (rnd(chance(0.9) ? 90 : 256) << 15) + rnd(10000)) >>> 0; return [v & 0xFF, (v >> 8) & 0xFF, v >> 16]; };
	for (const n of contacts) rec(95776 + (n - 1) * 24, [...text(16), ...be(bcd(chance(0.95) ? 1 + rnd(16777215) : pick([0, 16777216, 99999999]), 8)), (rnd(64) << 2) | pick([0, 0, 1, 2]), rnd(256), rnd(256), (rnd(64) << 2) | rnd(3)]);
	for (const n of lists) {
		const m = Array.from({ length: rnd(6) }, () => ref(contacts, 1024)).filter(Boolean), all = [...m, ...Array(32 - m.length).fill(0)];
		rec(120480 + (n - 1) * 80, [...text(16), ...all.flatMap((x) => le(x, 2))]);
		listMarks[n - 1] = m.length + 1 + (chance(0.01) ? 1 : 0);
	}
	for (const n of aprs) {
		const via = () => (chance(0.3) ? Array(6).fill(pick([0, 0xFF])) : chance(0.85) ? [..."WIDE1\0"].map((c) => c.charCodeAt(0)) : text(6, 0.02)), r = new Array(64).fill(0);
		const fill = (at, x) => x.forEach((v, i) => { r[at + i] = v; });
		fill(0, text(8)); r[8] = rnd(16); fill(9, coord()); fill(12, coord()); fill(15, via()); r[21] = rnd(16); fill(22, via()); r[28] = rnd(16);
		r[29] = rnd(256); r[30] = rnd(94); fill(31, text(24)); fill(55, le(rnd(100000000))); r[61] = chance(0.8) ? rnd(16) : rnd(256);
		rec(5512 + (n - 1) * 64, r);
	}
	for (const n of channels) {
		marks[(n - 1) >> 7][((n - 1) & 127) >> 3] |= 1 << ((n - 1) & 7);
		const r = Array.from({ length: 56 }, () => rnd(256)), hz = () => pick([14650000, 44600000, 12150000, 9830000, 1 + rnd(99999999)]);
		const tone = () => le(pick([0xFFFF, 0xFFFF, bcd(1000 + rnd(1500), 4), 0x8023, 0xC754, 0x8089, 0, rnd(65536)]), 2);
		const fill = (at, x) => x.forEach((v, i) => { r[at + i] = v; });
		fill(0, text(16)); fill(16, le(bcd(hz(), 8))); fill(20, le(chance(0.95) ? bcd(hz(), 8) : pick([0, 0xFFFFFFFF])));
		r[24] = (rnd(64) << 2) | pick([0, 0, 1, 1, 2, 3]); r[25] = (rnd(16) << 4) | rnd(11); r[27] = rnd(34); fill(32, tone()); fill(34, tone());
		r[43] = ref(lists, 76); r[44] = rnd(16); r[45] = ref(aprs, 8); fill(46, le(ref(contacts, 1024), 2)); r[55] = (rnd(8) << 5) | rnd(22);
		if (chance(0.05)) fill(39, [0, 0, 0]);
		rec(BANKS[(n - 1) >> 7] + ((n - 1) & 127) * 56, r);
	}
	for (const n of some(rnd(5), 68)) {
		zoneMarks[(n - 1) >> 3] |= 1 << ((n - 1) & 7);
		rec(32816 + (n - 1) * 176, [...text(16), ...Array.from({ length: 80 }, () => (chance(0.85) ? 0 : ref(channels, 1024))).flatMap((x) => le(x, 2))]);
	}
	for (const n of some(rnd(4), 63)) { const d = Array.from({ length: rnd(17) }, () => rnd(16)); rec(12168 + (n - 1) * 32, [...text(16), ...d, ...Array(16 - d.length).fill(0xFF)]); }
	rec(224, text(8)); rec(232, be(bcd(chance(0.9) ? 1 + rnd(16777215) : 0, 8))); rec(30016, text(16)); rec(30032, text(16));
	marks.forEach((m, i) => put(BANKS[i] - 16, m)); put(32784, zoneMarks); put(120352, listMarks);
	// a wrong byte or two, mostly where something is
	if (chance(0.45)) for (let k = 1 + rnd(2); k > 0; k--) { const [at, len] = pick(used); put(at + rnd(len), [rnd(256)]); }
	return { b, writes };
}

const lines = [];
let opened = 0;
for (let i = 0; i < 3000; i++) {
	const { b, writes } = file(), m = empty();
	const c = { writes, error: "", sum: 0, counts: null, notes: [] };
	try {
		const r = importG77(m, b);
		Object.assign(c, { sum: sum(encode(m).bytes), counts: r.counts, notes: r.notes });
		opened++;
	} catch (e) {
		if (!(e instanceof BadG77)) throw e;
		c.error = e.message;
	}
	lines.push(JSON.stringify(c));
}
writeFileSync(`${out}/cases.jsonl`, lines.join("\n") + "\n");
console.log(`${lines.length} files, ${opened} open`);
