// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
// The web editor's whole images for fixed P25, NXDN and YSF channel edits (RFCPS_MODES_DIR).
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
const J = `${process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry"}/site/static/js/codeplug`;
const { CodeplugImage } = await import(`${J}/image.js`);
const { decode, encode } = await import(`${J}/model.js`);
const { setKind } = await import(`${J}/channelmodes.js`);
const out = process.argv[3];
mkdirSync(out, { recursive: true });
const load = (b) => decode(CodeplugImage.from(b));
const save = (name, m) => { const img = encode(m); writeFileSync(`${out}/${name}`, Buffer.from(img.bytes)); return img.bytes; };
const ch = (m, n) => m.channels.find((c) => c.number === n);

// 1: two channels made P25 and NXDN, and both unit IDs set
let m = load(new Uint8Array(readFileSync(process.argv[2])));
const c3 = ch(m, 3), c5 = ch(m, 5);
console.log("ch3", c3.name, c3.mode, c3.rxOnly, "ch5", c5.name);
setKind(m, c3, 2);
Object.assign(c3.params, { squelch: 1, rxNac: 0x123, txNac: 0x456 });
setKind(m, c5, 4);
Object.assign(c5.params, { rate9600: false, squelch: 1, rxRan: 5, txRan: 9 });
m.modeSettings[2] = { unitId: 3100001 };
m.modeSettings[4] = { unitId: 4242 };
const c7 = ch(m, 7);
setKind(m, c7, 103);
Object.assign(c7.params, { txDgid: 12, rxDgid: 0, txVw: true });
m.modeSettings[103] = { callsign: "N0CALL" };
const b1 = save("modes1.bin", m);

// 2: from that image: the tagged channel 3 renamed, tagged channel 5 deleted, P25 unit ID removed
m = load(Uint8Array.from(b1));
ch(m, 3).name = "Renamed_P25";
m.channels = m.channels.filter((c) => c.number !== 5);
m.modeSettings[2] = { unitId: 0 };
m.modeSettings[103] = { callsign: "" };
const b2 = save("modes2.bin", m);

// 3: from image 1: channel 3 made a plain FM channel again, channel 5's TX RAN edited
m = load(Uint8Array.from(b1));
setKind(m, ch(m, 3), 0, "fm");
ch(m, 5).params.txRan = 12;
ch(m, 7).params.rxDgid = 5;
ch(m, 7).params.txVw = false;
m.modeSettings[103] = { callsign: "W1AW-7" };
save("modes3.bin", m);

// 4: other unit IDs, name and boot text; then one codeplug into another radio, which keeps its identity (transport.js
// keepIdentity). keepAB.bin: image A written to a radio that holds image B; image 0 is the starting one
m = load(Uint8Array.from(b1));
m.modeSettings[2] = { unitId: 3100002 };
m.modeSettings[4] = { unitId: 0 };
Object.assign(m.general, { radioName: "OTHER", dmrId: 3100456, bootLine1: "Radio B" });
save("modes4.bin", m);
const { keepIdentity, keepFor } = await import(`${J}/transport.js`);
const image = (n) => CodeplugImage.from(new Uint8Array(readFileSync(n ? `${out}/modes${n}.bin` : process.argv[2])));
for (const [a, b] of [[1, 4], [4, 1], [2, 1], [1, 2], [1, 0], [0, 1]])
	writeFileSync(`${out}/keep${a}${b}.bin`, Buffer.from(keepIdentity(image(a), image(b)).bytes));
// keepFor with what was edited since an image was opened (its number first); the third has no room for the radio's unit IDs
const { decodeArea, putArea } = await import(`${J}/kv.js`);
const edits = [
	[1, (x) => { x.general.radioName = "MINE"; x.modeSettings[2] = { unitId: 4242 }; x.modeSettings[4] = { unitId: 4243 }; }],
	[1, (x) => Object.assign(x.general, { dmrId: 3100999, bootLine2: "Edited" })],
	[0, (x) => { x.general.bootLine1 = "Full"; }],
];
edits.forEach(([opened, f], i) => {
	m = decode(image(opened));
	f(m);
	const want = encode(m);
	if (i === 2) {
		const e = decodeArea(want.bytes).entries;
		let n = 0;
		for (let k = 4096; k; k >>= 1) {
			const t = want.clone();
			try { putArea(t.bytes, [...e, { key: 0x7003, value: new Uint8Array(n + k) }]); n += k; } catch { /* too big */ }
		}
		putArea(want.bytes, [...e, { key: 0x7003, value: new Uint8Array(n) }]);
	}
	const { kept, unitsFull } = keepFor(want, image(4), image(opened));
	if (unitsFull !== (i === 2)) throw new Error(`edited image ${i + 1}: room for the unit IDs?`);
	writeFileSync(`${out}/edited${i + 1}.bin`, Buffer.from(want.bytes));
	writeFileSync(`${out}/keepedited${i + 1}.bin`, Buffer.from(kept.bytes));
});
console.log("done");
