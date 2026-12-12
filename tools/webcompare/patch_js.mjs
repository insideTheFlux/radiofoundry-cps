// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
// Patch blocks (RadioFoundry's docs/spec/cps-fast.md 3.7) between the web editor's LZ4 code and this editor's:
//   node patch_js.mjs gen DIR    writes base_N.bin, new_N.bin and web_N.stream (the web editor's patch of base to new)
//   (the Rust test patch_streams_interoperate_with_the_web_editor then decodes web_N.stream and writes rust_N.stream)
//   node patch_js.mjs check DIR  decodes rust_N.stream with the web editor's decoder against base_N.bin
// The blocks are made up (records of 56 bytes, edits of the kinds a codeplug and an ID database see); no radio data.
import { readFileSync, writeFileSync, mkdirSync, existsSync } from "node:fs";
const R = process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry";
const { encodeBlock, decodeBlock } = await import(`${R}/site/static/js/flasher/lz4.js`);
const [mode, dir] = process.argv.slice(2);
const BLOCK = 4096;

function rng(seed) {
	let s = seed >>> 0 || 1;
	return () => ((s = (Math.imul(s, 1103515245) + 12345) >>> 0) >>> 8) & 0xFF;
}
function records(seed) {
	const r = rng(seed), b = new Uint8Array(BLOCK).fill(0xFF);
	for (let k = 0; k < BLOCK / 56; k++) {
		const name = `Chan ${k + seed}`;
		for (let i = 0; i < name.length; i++) b[k * 56 + i] = name.charCodeAt(i);
		b[k * 56 + 20] = r();
		b[k * 56 + 21] = r() & 0x0F;
	}
	return b;
}
const cases = [];
for (const seed of [1, 7, 40]) {
	const base = records(seed);
	const renamed = base.slice();
	renamed.set(new TextEncoder().encode("RENAMED!"), 112);
	const inserted = new Uint8Array(BLOCK);
	inserted.set(base.subarray(0, 300));
	inserted.fill(0xAB, 300, 356);
	inserted.set(base.subarray(300, BLOCK - 56), 356);
	const removed = new Uint8Array(BLOCK).fill(0xFF);
	removed.set(base.subarray(56));
	cases.push([base, renamed], [base, inserted], [base, removed]);
}
const r = rng(99);
cases.push([records(3), Uint8Array.from({ length: BLOCK }, r)], [new Uint8Array(BLOCK).fill(0xFF), records(5)]);

if (mode === "gen") {
	mkdirSync(dir, { recursive: true });
	cases.forEach(([base, next], i) => {
		writeFileSync(`${dir}/base_${i}.bin`, base);
		writeFileSync(`${dir}/new_${i}.bin`, next);
		writeFileSync(`${dir}/web_${i}.stream`, encodeBlock(next, base));
	});
	console.log(`${cases.length} cases`);
} else if (mode === "check") {
	let n = 0;
	for (; existsSync(`${dir}/rust_${n}.stream`); n++) {
		const got = decodeBlock(new Uint8Array(readFileSync(`${dir}/rust_${n}.stream`)), BLOCK, new Uint8Array(readFileSync(`${dir}/base_${n}.bin`)));
		const want = new Uint8Array(readFileSync(`${dir}/new_${n}.bin`));
		if (got.length !== want.length || got.some((x, i) => x !== want[i])) {
			console.error(`case ${n}: the Rust patch does not decode to the block`);
			process.exit(1);
		}
	}
	if (n < 8) {
		console.error(`only ${n} Rust streams to check`);
		process.exit(1);
	}
	console.log(`${n} Rust patches decode with the web editor's decoder`);
} else {
	console.error("usage: node patch_js.mjs gen|check DIR");
	process.exit(2);
}
