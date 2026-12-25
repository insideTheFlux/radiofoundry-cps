// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
//
// How the web editor reads a CSV file's bytes (decodeText): made-up names in several encodings, cut names and random
// bytes. One line each: the bytes in hex, a tab, the text's UTF-8 in hex.
//   node decode_js.mjs OUT_FILE
import { writeFileSync } from "node:fs";
const dir = process.env.RFOUNDRY_DIR ?? `${process.env.HOME}/rfoundry`;
const { decodeText } = await import(`${dir}/site/static/js/codeplug/csv.js`);

let seed = 7;
const rnd = (n) => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return (seed >>> 8) % n; };
const pick = (a) => a[rnd(a.length)];
const latin1 = (s) => Buffer.from(s, "latin1");
const gbk = (h) => Buffer.from(h, "hex");
const western = ["Estação", "ESTAÇÃO", "Zürich", "ZÜRICH", "Málaga", "Ñuñoa", "São João", "Straße", "GRÖßE", "Übung", "Çeşme".replace("ş", "s"), "Årø", "ÀÉ", "éé"];
const chinese = ["b1b1bea9", "c9cfbaa3", "d6d0bccc", "b9e3d6dd", "a3bab2e2cad4", "e8f2"];	// GB2312 names
const plain = ["Simplex", "County 1", "146.52", "name,rx,tx", "\r\n", ",", " "];
const utf8 = ["北京", "上海中继", "Estação", "Zürich", "😀"];

const cases = [Buffer.alloc(0), Buffer.from("\uFEFFname,id\r\n"), ...western.map(latin1), ...chinese.map(gbk), ...utf8.map((s) => Buffer.from(s))];
const kinds = [() => latin1(pick(western)), () => gbk(pick(chinese)), () => Buffer.from(pick(utf8)),
	() => { const b = Buffer.from(pick(utf8)); return b.subarray(0, 1 + rnd(b.length)); },
	() => Buffer.from("\uFFFD"),	// a file can hold the replacement character itself
	() => Buffer.from(Array.from({ length: 1 + rnd(4) }, () => 0x80 + rnd(128)))];
for (let i = 0; i < 4000; i++) {
	const mixed = rnd(4) === 0, kind = pick(kinds), parts = [];
	for (let j = 1 + rnd(8); j > 0; j--) parts.push(rnd(2) ? Buffer.from(pick(plain)) : (mixed ? pick(kinds) : kind)());
	if (rnd(5) === 0) parts.unshift(Buffer.from("\uFEFF"));
	cases.push(Buffer.concat(parts));
}
writeFileSync(process.argv[2], cases.map((b) => `${b.toString("hex")}\t${Buffer.from(decodeText(b)).toString("hex")}\n`).join(""));
