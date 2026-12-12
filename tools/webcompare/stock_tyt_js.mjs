// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
// The web editor's import of made-up stock TYT-family codeplugs (RFCPS_STOCKTYT_DIR): for each fixture, the stock bytes
// (`NAME.bin`), the codeplug image the web editor makes from them (`NAME.expected.bin`) and its notes (`NAME.notes.json`).
// The fixtures are built from RadioFoundry's spec by the web editor's own test helper (site/tests/stockfix.mjs). No radio
// and no personal data. Usage: node stock_tyt_js.mjs OUT_DIR
import { writeFileSync, mkdirSync } from "node:fs";
const R = process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry";
const J = `${R}/site/static/js/codeplug`;
const { empty, encode } = await import(`${J}/model.js`);
const { detectStock, importStock, RDT_MD380, RDT_HEADER } = await import(`${J}/stock_tyt.js`);
const { Stock, uv380 } = await import(`${R}/site/tests/stockfix.mjs`);
const out = process.argv[2];
mkdirSync(out, { recursive: true });
const index = [];

function make(name, bytes) {
	const family = detectStock(bytes);
	const m = empty();
	let notes = [];
	if (family) notes = importStock(m, bytes, family).notes;
	writeFileSync(`${out}/${name}.bin`, Buffer.from(bytes));
	writeFileSync(`${out}/${name}.expected.bin`, Buffer.from(encode(m).bytes));
	writeFileSync(`${out}/${name}.notes.json`, JSON.stringify(notes));
	index.push({ name, family });
	console.log(name, family, JSON.stringify(notes));
}

// 1: the spec's UV380 fixture (DMR and FM channels, contacts, lists, zones with a B list, scan list, TX timeout off)
make("uv380", uv380().b);

// 2: an MD-380 image, then the same inside an .rdt file
const md = new Stock("tyt-md380");
md.general({ name: "MD380 TEST", id: 1234567, boot1: "Boot", boot2: "Two" });
md.contact(1, { name: "TG 9", id: 9, type: "group" });
md.contact(2, { name: "Private", id: 4242, type: "private" });
md.list(1, "L1", [1, 2]);
md.channel(1, { name: "Simplex", mode: "fm", rx: 146520000, wide: true, rxTone: "88.5", txTone: "88.5", tot: 45 });
md.channel(2, { name: "Digital", mode: "dmr", rx: 446000000, tx: 441000000, cc: 3, ts: 1, contact: 1, list: 1, high: true, tot: 90 });
md.zone(1, "Zone One", [1, 2]);
make("md380", md.b);
const rdt = new Uint8Array(RDT_MD380);
rdt.set(md.b, RDT_HEADER);
make("md380_rdt", rdt);

// 3: RadioFoundry has claimed the settings area: the stock zones and lists there are gone
const claimed = uv380().b;
claimed.set([0x4F, 0x53, 0x45, 0x54], 0x11000);	// "OSET"
make("uv380_claimed", claimed);

// 4: more than the radio's tables hold: a long name, a channel without a usable frequency, 70 zones
const big = new Stock("tyt-uv380");
big.general({ name: "ThisNameIsTooLong", id: 9990123, boot1: "Hello", boot2: "World" });
big.contact(1, { name: "A contact with a long name", id: 91, type: "group" });
for (let i = 1; i <= 60; i++) big.channel(i, { name: `Ch ${i}`, mode: i % 2 ? "fm" : "dmr", rx: 146000000 + i * 12500, contact: 1, list: 0, tot: i % 3 ? 15 * i : 0 });
big.channel(61, { name: "No frequency", mode: "fm", rx: 0 });
for (let z = 1; z <= 70; z++) big.zone(z, `Zone ${z}`, [1 + (z % 60), 2]);
make("uv380_big", big.b);

// 5: not a stock codeplug
make("blank", new Uint8Array(0x1A0000).fill(0xFF));

writeFileSync(`${out}/index.json`, JSON.stringify(index));
