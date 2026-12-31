// Writes the playable piece's binary files, site/piece/assets/boat.png,
// chime.wav and knock.wav, from code alone:
//
//   node .mise/lib/piece-assets.mjs [--check]
//
// With --check it writes nothing and fails, naming each file, when a
// committed file differs from what it would write. The output depends on
// nothing but this file: the PNG uses stored (uncompressed) deflate blocks
// and the sounds use integer sample math after rounding, so every Node
// version writes the same bytes.
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const out = resolve(dirname(fileURLToPath(import.meta.url)), "../../site/piece/assets");

// ---- PNG ----

const CRC = new Uint32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(bytes) {
  let c = 0xffffffff;
  for (const b of bytes) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function adler32(bytes) {
  let a = 1;
  let b = 0;
  for (const x of bytes) {
    a = (a + x) % 65521;
    b = (b + a) % 65521;
  }
  return ((b << 16) | a) >>> 0;
}
function u32(n) {
  return [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
}
function chunk(type, data) {
  const body = [...Buffer.from(type, "ascii"), ...data];
  return [...u32(data.length), ...body, ...u32(crc32(body))];
}
/** A zlib stream of stored blocks: no compressor, so the bytes never vary. */
function stored(raw) {
  const z = [0x78, 0x01];
  for (let i = 0; i < raw.length || i === 0; i += 65535) {
    const part = raw.slice(i, i + 65535);
    const last = i + 65535 >= raw.length ? 1 : 0;
    z.push(last, part.length & 255, part.length >>> 8, ~part.length & 255, (~part.length >>> 8) & 255, ...part);
    if (last) break;
  }
  return [...z, ...u32(adler32(raw))];
}
function png(width, height, pixel) {
  const raw = [];
  for (let y = 0; y < height; y++) {
    raw.push(0); // filter: none
    for (let x = 0; x < width; x++) raw.push(...pixel(x, y));
  }
  const ihdr = [...u32(width), ...u32(height), 8, 6, 0, 0, 0]; // 8-bit RGBA
  return Buffer.from([
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
    ...chunk("IHDR", ihdr),
    ...chunk("IDAT", stored(raw)),
    ...chunk("IEND", []),
  ]);
}

// The boat: a 32 by 16 sprite, drawn one row of characters at a time.
const BOAT = [
  "................................",
  "..............y.................",
  ".............yy.................",
  "............yyy.................",
  "...........yyyy.................",
  "..........ww|wwww...............",
  ".........wwww|wwwww.............",
  "........wwwww|wwwwww............",
  "..............|.................",
  "..............|.........cc......",
  "rrrrrrrrrrrrrrrrrrrrrrrrrrrrrr..",
  ".rrrrrrrrrrrrrrrrrrrrrrrrrrrr...",
  "..dddddddddddddddddddddddddd....",
  "...dddddddddddddddddddddddd.....",
  "....dddddddddddddddddddddd......",
  "................................",
];
const COLORS = {
  ".": [0, 0, 0, 0],
  y: [255, 209, 102, 255], // pennant
  w: [214, 178, 120, 255], // sail
  "|": [92, 64, 51, 255], // mast
  c: [80, 80, 90, 255], // chimney
  r: [196, 69, 54, 255], // hull stripe
  d: [62, 44, 40, 255], // hull
};
function boat() {
  return png(32, 16, (x, y) => COLORS[BOAT[y][x]]);
}

// ---- WAV ----

const RATE = 11025;
function wav(seconds, sample) {
  const n = Math.round(seconds * RATE);
  const data = Buffer.alloc(n * 2);
  for (let i = 0; i < n; i++) {
    const v = Math.max(-1, Math.min(1, sample(i / RATE)));
    data.writeInt16LE(Math.round(v * 32000), i * 2);
  }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0, "ascii");
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVEfmt ", 8, "ascii");
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20); // PCM
  h.writeUInt16LE(1, 22); // mono
  h.writeUInt32LE(RATE, 24);
  h.writeUInt32LE(RATE * 2, 28);
  h.writeUInt16LE(2, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36, "ascii");
  h.writeUInt32LE(data.length, 40);
  return Buffer.concat([h, data]);
}
const TAU = 2 * Math.PI;
// Rounded to 1/4096 so a last-digit difference in Math.sin or Math.exp
// between Node versions cannot change a sample.
const q = (v) => Math.round(v * 4096) / 4096;
// A bell: two partials a fifth apart, a quick attack and a slow fade.
function chime() {
  return wav(0.6, (t) => q(Math.min(1, t * 200) * Math.exp(-t * 6) * (0.5 * Math.sin(TAU * 880 * t) + 0.3 * Math.sin(TAU * 1320 * t))));
}
// A dull knock on wood: a falling low tone, gone in a quarter second.
function knock() {
  return wav(0.25, (t) => q(Math.min(1, t * 400) * Math.exp(-t * 22) * 0.8 * Math.sin(TAU * (140 - 160 * t) * t)));
}

const FILES = { "boat.png": boat(), "chime.wav": chime(), "knock.wav": knock() };

const check = process.argv.includes("--check");
const stale = [];
for (const [name, bytes] of Object.entries(FILES)) {
  const path = join(out, name);
  if (check) {
    let old = null;
    try {
      old = readFileSync(path);
    } catch {
      // missing: reported below
    }
    if (!old || !old.equals(bytes)) stale.push(`site/piece/assets/${name}`);
  } else {
    writeFileSync(path, bytes);
    console.log(`wrote site/piece/assets/${name} (${bytes.length} bytes)`);
  }
}
if (stale.length) {
  console.error(`site:piece-assets: these files differ from what .mise/lib/piece-assets.mjs writes; run mise run site:piece-assets: ${stale.join(", ")}`);
  process.exit(1);
}
if (check) console.log("site:piece-assets: ok");
