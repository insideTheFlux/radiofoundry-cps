// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
//
// FM satellites in RadioFoundry's page Satellite TLE Update (site/static/js/satellite-tle.js and satellite-radio.js): what
// it reads in a bulletin, what it refuses, and every request it sends a radio. Made-up orbit data; no radio, no download.
// Needs a RadioFoundry of 79fb28e0a (2026-12-27) or later: before it the page refused numbers with a letter in front.
//   node satellite_js.mjs OUT_DIR
// OUT_DIR/table.json   its satellites with their frequencies, the first choice, the most, the bulletin's address
// OUT_DIR/cases.jsonl  one case a line: {text, ids, now, parse, records, send}. text is the bulletin, now the time in
//                      seconds, parse "ok" or why it is refused, records [number, name, "ok" or why] of each satellite of
//                      the table in it, send the bytes for the radio ({orbits, freqs}, hex) or why there are none
// OUT_DIR/radio.jsonl  one send a line: {ids, version, view, bands, result, requests}: the radio's protocol version, the
//                      view section and line with its bands, how it ends, and every request (command, then payload, hex)
import { mkdirSync, writeFileSync } from "node:fs";
const R = process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry";
const T = await import(`${R}/site/static/js/satellite-tle.js`);
const S = await import(`${R}/site/static/js/satellite-radio.js`);
const out = process.argv[2];
mkdirSync(out, { recursive: true });

let seed = 20261225;
const rnd = (n) => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return Math.floor((seed >>> 8) / 0x1000000 * n); };
const pick = (a) => a[rnd(a.length)];
const hex = (b) => Buffer.from(b).toString("hex");
const NOW = Date.UTC(2026, 11, 25, 18) / 1000, DAY = 86400;

writeFileSync(`${out}/table.json`, JSON.stringify({ satellites: T.SATELLITES, first: T.DEFAULT_SELECTED_IDS, most: T.MAX_SELECTED_PROFILES, bulletin: T.AMSAT_BULLETIN }));

// Made-up orbit data
const num = (n, len, fill = "0") => String(n).padStart(len, fill);
const summed = (l) => {
	const b = l.slice(0, 68);
	return b + [...b].reduce((s, c) => s + (c >= "0" && c <= "9" ? Number(c) : c === "-" ? 1 : 0), 0) % 10;
};
function epoch(ageSeconds) {
	const d = new Date((NOW - ageSeconds) * 1000), y = d.getUTCFullYear();
	const days = (d.getTime() - Date.UTC(y, 0, 1)) / 86400000;
	return num(y % 100, 2) + num(1 + Math.floor(days), 3) + "." + num(Math.floor((days % 1) * 1e8), 8);
}
const angle = (max) => num(rnd(max) + "." + num(rnd(10000), 4), 8, " ");
const small = () => pick([" ", "+", "-"]) + num(rnd(100000), 5) + pick(["+", "-"]) + rnd(10);
function lines(id, age) {
	const n = T.catalogField(id);
	const l1 = `1 ${n}${pick("UUUUCS")} ${pick(["98067A  ", "26001ABC", "        "])} ${epoch(age)} ${pick([" ", "-", "+"])}.${num(rnd(1e8), 8)} ${small()} ${small()} 0 ${num(rnd(10000), 4, " ")}`;
	const l2 = `2 ${n} ${angle(180)} ${angle(360)} ${num(rnd(1e7), 7)} ${angle(360)} ${angle(360)} ${num(1 + rnd(16), 2, " ")}.${num(rnd(1e8), 8)}${num(rnd(100000), 5, " ")}`;
	return [summed(l1 + "0"), summed(l2 + "0")];
}
const ages = () => pick([0, 0, 0, 1, 3, 13, 29, 29, 31, 160, -0.5, -0.9, -2]) * DAY + rnd(3000) + 5;
const OTHERS = [7530, 24278, 99999, 60209, 100000, 101101, 179999, 180000, 339999];

function bulletin() {
	const eol = pick(["\n", "\n", "\r\n"]), t = [];
	if (rnd(3) === 0) t.push("SB KEPS @ AMSAT  $ORB26359.1", "", "To all radio amateurs", "");
	const all = [...T.SATELLITES.map((s) => [s.id, s.name]), ...OTHERS.map((id) => [id, `Other ${id}`])].filter(() => rnd(8) > 0);
	for (const [id, name] of all) {
		t.push(pick(["", "", "0 "]) + pick([name, name, `${name} (x)`, ` ${name}\t`, "北京 " + name, name.repeat(9)]));
		if (rnd(20) === 0) t.push("");
		const [a, b] = lines(id, ages());
		t.push(a);
		if (rnd(20) === 0) t.push(pick(["", "  "]));
		t.push(b);
	}
	t.push(...pick([[], [""], ["/EX", ""]]));
	return (rnd(10) === 0 ? "\uFEFF" : "") + t.join(eol);
}
// One small change: what a cut, a slip of an editor or a bad transfer does
function damage(text) {
	const l = text.split("\n"), at = l.map((x, i) => i).filter((i) => /^[12] /.test(l[i]));
	const i = pick(at.length ? at : [0]), eol = l[i].endsWith("\r") ? "\r" : "", s = l[i].replace("\r", "");
	const p = rnd(s.length), c = pick([..." 0123456789+-.ABCIOUSZa"]);
	const change = pick([
		() => [summed(s.slice(0, p) + c + s.slice(p + 1))], () => [summed(s.slice(0, p) + c + s.slice(p + 1))],
		() => [summed(s.slice(0, p) + c + s.slice(p + 1))], () => [summed(s.slice(0, p) + c + s.slice(p + 1))],
		() => [s.slice(0, p) + c + s.slice(p + 1)], () => [s.slice(0, p)], () => [s + c], () => [], () => [s, s], () => ["", s],
		() => [summed(s.slice(0, 2) + pick(["00001", "25544", "27607", "99999", "A1101", "Z9999", "I1101", "O0001", "a1101", "AA101"]) + s.slice(7))],
	]);
	l.splice(i, 1, ...change().map((x) => x + eol));
	if (rnd(6) === 0) l.splice(Math.max(0, i - 1), 1);	// the name above
	return l.join("\n");
}

function why(e, table) {
	for (const [re, name] of table) { const m = re.exec(e.message); if (m) return m[1] ? `${name} ${m[1]}` : name; }
	throw e;
}
const PARSE = [[/unpaired TLE line 2/, "NoFirstLine"], [/incomplete TLE pair/, "NoSecondLine"], [/invalid NORAD catalog ID/, "Number"],
	[/duplicate ID (\d+)/, "Twice"], [/Catalog ID (\d+) has no satellite name/, "NoName"], [/No TLE records/, "Nothing"]];
const BUILD = [[/Select at least one/, "NoneChosen"], [/Select no more than/, "TooMany"], [/missing selected IDs: ([\d, ]+)/, "Missing"],
	[/Invalid satellite ID or name/, "Name"], [/length or checksum/, "Checksum"], [/IDs do not match/, "Numbers"], [/malformed TLE line 1/, "Line1"],
	[/malformed TLE line 2/, "Line2"], [/invalid TLE epoch/, "Epoch"], [/30-day age limit/, "Age"], [/outside its valid range/, "Orbit"]];
const freqs = (b) => {
	const d = new DataView(new ArrayBuffer(b.profiles.length * 14));
	b.profiles.forEach((p, i) => {
		d.setUint32(i * 14, p.catalog_id, true); d.setUint32(i * 14 + 4, p.rx_hz, true);
		d.setUint32(i * 14 + 8, p.tx_hz, true); d.setUint16(i * 14 + 12, p.tx_tone_tenths, true);
	});
	return new Uint8Array(d.buffer);
};

const cases = [], seen = {};
for (let i = 0; i < 6000; i++) {
	let text = bulletin();
	for (let n = pick([0, 0, 1, 1, 2]); n > 0; n--) text = damage(text);
	const c = { text, ids: T.SATELLITES.filter(() => rnd(17) < pick([1, 4, 9])).map((s) => s.id), now: NOW, records: [] };
	let catalog;
	try {
		catalog = T.parseTleCatalog(text);
		c.parse = "ok";
	} catch (e) { c.parse = why(e, PARSE); }
	if (catalog) {
		const build = (ids) => T.buildTleBundle(catalog, ids, { now: new Date(NOW * 1000) });
		for (const r of T.filterFmSatellites(catalog)) {
			let ok = "ok";
			try { build([r.catalog_id]); } catch (e) { ok = why(e, BUILD); }
			c.records.push([r.catalog_id, r.name, ok]);
			seen[ok] = (seen[ok] || 0) + 1;
		}
		// mostly satellites that can go
		if (rnd(3)) c.ids = c.ids.filter((id) => c.records.some((r) => r[0] === id && r[2] === "ok"));
		try {
			const b = build(c.ids);
			c.send = { orbits: hex(S.encodeSatelliteRecords(b.records)), freqs: hex(freqs(b)) };
		} catch (e) { c.send = why(e, BUILD); }
		const k = "send " + (typeof c.send === "string" ? c.send.split(" ")[0] : "ok");
		seen[k] = (seen[k] || 0) + 1;
	}
	const k = "parse " + c.parse.split(" ")[0];
	seen[k] = (seen[k] || 0) + 1;
	cases.push(JSON.stringify(c));
}
writeFileSync(`${out}/cases.jsonl`, cases.join("\n") + "\n");

// A radio that takes everything and gives it back, with every request it gets
class Radio {
	constructor(version, view, bands) { Object.assign(this, { version, view, bands, requests: [], freqs: [], orbits: new Uint8Array(0) }); }
	async request(cmd, p) {
		this.requests.push(hex([cmd, ...p]));
		if (cmd === 0x09) return Uint8Array.from([0, 0, 0, 0, 1, ...Buffer.from(`section=${p[0]}\n${p[0] === this.view ? this.bands : "x=1"}\n`)]);
		const le32 = (v) => [v & 255, (v >>> 8) & 255, (v >>> 16) & 255, v >>> 24];
		switch (p[0]) {
		case 0: return Uint8Array.from([this.version, 10, 0, 0, 0]);
		case 9: return Uint8Array.from([42, 0]);
		case 3: this.orbits = Uint8Array.from([...this.orbits, ...p.slice(5)]); return Uint8Array.from([this.orbits.length & 255, this.orbits.length >> 8]);
		case 10: this.freqs.push(...p.slice(4)); return new Uint8Array(0);
		case 12: this.freqs.push(...p.slice(6)); return new Uint8Array(0);
		case 1: return Uint8Array.from([this.set.records.length, ...this.set.records.flatMap((r) => [...le32(r.catalog_id), ...le32(Math.floor(T.tleEpochMilliseconds(r.line1, r.catalog_id) / 1000))])]);
		case 11: return Uint8Array.from([this.set.profiles.length, ...this.freqs]);
		default: return new Uint8Array(0);
		}
	}
}
const good = T.SATELLITES.map((s, i) => { const [line1, line2] = lines(s.id, i * 3600); return { catalog_id: s.id, name: s.name, line1, line2 }; });
const sends = [];
const BOTH = "board.bands=136000000-174000000,400000000-480000000";
for (const version of [4, 5, 6, 7]) for (let n = 1; n <= 10; n++) for (const [view, bands] of [[28, BOTH], [0, BOTH.slice(6)], [28, "board.bands=400000000-480000000"], [28, "board.bands=136000000-174000000,200000000-260000000"]]) {
	const ids = T.SATELLITES.map((s) => s.id).sort(() => rnd(3) - 1).slice(0, n);
	const set = T.buildTleBundle(good, ids, { now: new Date(NOW * 1000) }), radio = new Radio(version, view, bands);
	radio.set = set;
	let result = "ok";
	try { await S.pushSatelliteBundle(radio, set); } catch (e) {
		result = /protocol version 5/.test(e.message) ? "Old" : /protocol version 6/.test(e.message) ? "TooMany" : /supported bands/.test(e.message) ? "Bands" : (() => { throw e; })();
	}
	sends.push(JSON.stringify({ ids, version, view, bands, result, requests: radio.requests, orbits: set.records }));
}
writeFileSync(`${out}/radio.jsonl`, sends.join("\n") + "\n");
console.log(`${cases.length} bulletins, ${sends.length} sends`, seen);
