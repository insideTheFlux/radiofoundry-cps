// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
// The web editor's import of made-up CHIRP images of a UV-5R (RFCPS_CHIRPIMG_DIR): per fixture the image (`NAME.img`),
// the codeplug image the web editor makes of it (`NAME.expected.bin`) and its notes (`NAME.notes.json`), or the error
// code it raises. The images follow RadioFoundry's docs/spec/hardware-uv5r-chirp-image.md; no radio, no personal data.
// Usage: node chirp_img_js.mjs OUT_DIR
import { writeFileSync, mkdirSync } from "node:fs";
const R = process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry";
const J = `${R}/site/static/js/codeplug`;
const { empty, encode } = await import(`${J}/model.js`);
const { importChirpImg, isChirpImg } = await import(`${J}/chirp_img.js`);
const out = process.argv[2];
mkdirSync(out, { recursive: true });
const index = [];

function image({ model = "UV-5R", rclass = "BaofengUV5RGeneric", at = 0x194A, put = () => {}, footerText } = {}) {
	const b = new Uint8Array(at + 12 + 200).fill(0xFF);
	put(b);
	b.set([0x63, 0x68, 0x69, 0x72, 0x70, 0xEE, 0x69, 0x6D, 0x67, 0x00, 0x01], at);
	const json = footerText ?? Buffer.from(JSON.stringify({ rclass, vendor: "Baofeng", model })).toString("base64");
	b.set(new TextEncoder().encode(json), at + 11);
	return b.subarray(0, at + 11 + json.length);
}
const chan = (n, rx, tx, rxTone, txTone, f2, f3, name) => (b) => {
	const o = 8 + 16 * n;
	const bcd = (hz, at) => {
		if (hz === null) return b.fill(0xFF, o + at, o + at + 4);
		const v = String(hz / 10).padStart(8, "0");
		for (let i = 0; i < 4; i++) b[o + at + i] = parseInt(v.slice(6 - 2 * i, 8 - 2 * i), 16);
	};
	bcd(rx, 0);
	bcd(tx, 4);
	b.set([rxTone & 255, rxTone >> 8, txTone & 255, txTone >> 8, 0, 0, f2, f3], o + 8);
	for (let i = 0; i < 16; i++) b[0x1008 + 16 * n + i] = i < name.length ? name.charCodeAt(i) : 0xFF;
};
const all = (...fs) => (b) => fs.forEach((f) => f(b));

function make(name, bytes) {
	const m = empty();
	let result = { name };
	try {
		const r = importChirpImg(m, bytes, "CHIRP");
		result.notes = r.notes;
		writeFileSync(`${out}/${name}.expected.bin`, Buffer.from(encode(m).bytes));
	} catch (e) {
		result.error = e.code;
	}
	writeFileSync(`${out}/${name}.img`, Buffer.from(bytes));
	index.push(result);
	console.log(name, isChirpImg(bytes), JSON.stringify(result));
}

make("plain", image({ put: all(
	chan(0, 146520000, 146520000, 0, 0, 0, 0x44, "SIMPLEX"),
	chan(1, 443600000, 448600000, 1035, 1035, 0, 0x44, "RPTR"),
	chan(5, 146940000, 146340000, 0, 885, 1, 0x00, "NARROW"),
	chan(9, 147060000, 147060000, 65, 65, 0, 0x40, "DCS"),
	chan(10, 462725000, 462725000, 53, 0, 1, 0x44, ""),		// an unnamed channel, DCS 311 on receive only
) }));
make("oddities", image({ put: all(
	chan(0, 146520000, null, 0, 0, 0, 0x44, "TXOFF"),		// no transmit: receive only
	chan(1, 146550000, 146550000, 5000, 600, 0, 0x44, "BADTONE"),	// a tone word the radio can't use
	chan(2, 146580000, 146580000, 0xFFFF, 3000, 0, 0x44, "ABCDEFGHIJKLMNOP"),	// a name of the full 16 characters
	(b) => b.set([0xAA, 0xBB, 0xCC, 0xDD], 8 + 16 * 3),	// a frequency that is no BCD
	chan(127, 446006250, 446006250, 104, 1, 0, 0x04, "LAST"),	// the last slot; DCS places 104 and 1
) }));
make("other_model", image({ model: "UV-82", rclass: "BaofengUV82Radio", put: chan(0, 146520000, 146520000, 0, 0, 0, 0x44, "X") }));
make("alias_class", image({ rclass: "DynamicRadioAlias", put: chan(0, 146520000, 146520000, 0, 0, 0, 0x44, "X") }));
make("cut_short", image({ at: 0x1000, put: chan(0, 146520000, 146520000, 0, 0, 0, 0x44, "X") }));
make("no_channels", image());
make("bad_footer", image({ footerText: "@@@@" }));
make("not_an_image", new Uint8Array(100));
writeFileSync(`${out}/index.json`, JSON.stringify(index));
