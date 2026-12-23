// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
// The .zip of all CSV tables, both ways (RFCPS_CSVZIP_DIR). save: the web editor's zip of an image's tables, theirs.zip.
// open: this editor's ours.zip, opened by the web editor's code and imported over an empty codeplug.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
const R = `${process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry"}/site/static/js`;
const { CodeplugImage } = await import(`${R}/codeplug/image.js`);
const { decode, empty } = await import(`${R}/codeplug/model.js`);
const { exportAll, importAll, decodeText } = await import(`${R}/codeplug/csv.js`);
const { zip, unzip } = await import(`${R}/flasher/zip.js`);
const [, , what, img, dir] = process.argv;
const m = decode(CodeplugImage.from(new Uint8Array(readFileSync(img))));
if (what === "save") {
	mkdirSync(dir, { recursive: true });
	const te = new TextEncoder();
	const files = exportAll(m).map((f) => ({ name: f.name, data: typeof f.data === "string" ? te.encode(f.data) : f.data }));
	writeFileSync(`${dir}/theirs.zip`, Buffer.from(await zip(files)));
} else {
	const entries = [...await unzip(new Uint8Array(readFileSync(`${dir}/ours.zip`)))];
	const back = empty();
	const { results, skipped } = importAll(back, entries.map(([name, d]) => ({ name, text: decodeText(d) })));
	const problems = results.flatMap((r) => r.problems);
	const same = ["channels", "contacts", "zones", "rxLists"].every((t) => back[t].length === m[t].length && back[t].every((x, i) => x.name === m[t][i].name));
	if (results.length !== 6 || skipped.length || problems.length || !same) {
		console.error("ours.zip:", results.length, "tables", skipped, problems.slice(0, 5), "same", same);
		process.exit(1);
	}
	console.log(`ours.zip opened by the web editor: ${results.length} tables, ${back.channels.length} channels`);
}
