// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
// The web editor's codeplug.bin for USB network mode (RFCPS_TFTP_DIR): N.img is an image, N.bin its tftpBytes. Without an ID
// database, with one in format N, with one in format C, and that one cut to a radio's room.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
const R = `${process.env.RFOUNDRY_DIR || process.env.HOME + "/rfoundry"}/site/static/js`;
const { CodeplugImage } = await import(`${R}/codeplug/image.js`);
const iddb = await import(`${R}/codeplug/iddb.js`);
const { tftpBytes } = await import(`${R}/editor/files.js`);
const [, , img, dir] = process.argv;
mkdirSync(dir, { recursive: true });
const base = () => CodeplugImage.from(new Uint8Array(readFileSync(img)));
const users = [...Array(40000).keys()].map((i) => ({ id: 1000 + 3 * i, text: `K${i % 10}ABC Name ${i}` }));
const put = (n, image, end) => {
	writeFileSync(`${dir}/${n}.img`, Buffer.from(image.bytes));
	writeFileSync(`${dir}/${n}.bin`, Buffer.from(tftpBytes(image, end)));
};
put(0, base());
for (const [n, format, end] of [[1, "N"], [2, "C"], [3, "C", 0x100000]]) {
	const image = base();
	iddb.write(image, users, { format });
	put(n, image, end);
}
