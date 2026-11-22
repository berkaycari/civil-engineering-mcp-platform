import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const outDir = path.resolve(__dirname, "..", "src-tauri", "icons");
fs.mkdirSync(outDir, { recursive: true });

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(tag, data) {
  const t = Buffer.from(tag, "ascii");
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([t, data])), 0);
  return Buffer.concat([len, t, data, crcBuf]);
}

function makePng(size) {
  const rows = [];
  for (let y = 0; y < size; y++) {
    const row = Buffer.alloc(1 + size * 4);
    row[0] = 0;
    for (let x = 0; x < size; x++) {
      const nx = ((x + 0.5) / size) * 2 - 1;
      const ny = ((y + 0.5) / size) * 2 - 1;
      const rBox = Math.max(Math.abs(nx), Math.abs(ny));
      const idx = 1 + x * 4;
      if (rBox > 0.92) {
        row[idx] = 0;
        row[idx + 1] = 0;
        row[idx + 2] = 0;
        row[idx + 3] = 0;
      } else if (rBox > 0.82) {
        row[idx] = 14;
        row[idx + 1] = 165;
        row[idx + 2] = 233;
        row[idx + 3] = 255;
      } else {
        const inFrame =
          Math.abs(nx) < 0.52 &&
          Math.abs(ny) < 0.52 &&
          !(nx > 0.05 && Math.abs(ny) < 0.24) &&
          (Math.abs(nx) > 0.24 || Math.abs(ny) > 0.24);
        if (inFrame) {
          row[idx] = 248;
          row[idx + 1] = 250;
          row[idx + 2] = 252;
          row[idx + 3] = 255;
        } else {
          row[idx] = 15;
          row[idx + 1] = 23;
          row[idx + 2] = 42;
          row[idx + 3] = 255;
        }
      }
    }
    rows.push(row);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", ihdr),
    chunk("IDAT", zlib.deflateSync(Buffer.concat(rows), { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

const p32 = makePng(32);
const p128 = makePng(128);
const p256 = makePng(256);
fs.writeFileSync(path.join(outDir, "32x32.png"), p32);
fs.writeFileSync(path.join(outDir, "128x128.png"), p128);
fs.writeFileSync(path.join(outDir, "128x128@2x.png"), p256);

const imgs = [
  [32, p32],
  [128, p128],
  [256, p256],
];
const hdr = Buffer.alloc(6);
hdr.writeUInt16LE(0, 0);
hdr.writeUInt16LE(1, 2);
hdr.writeUInt16LE(imgs.length, 4);
let offset = 6 + 16 * imgs.length;
const entries = [];
for (const [sz, buf] of imgs) {
  const e = Buffer.alloc(16);
  e[0] = sz >= 256 ? 0 : sz;
  e[1] = sz >= 256 ? 0 : sz;
  e.writeUInt16LE(1, 4);
  e.writeUInt16LE(32, 6);
  e.writeUInt32LE(buf.length, 8);
  e.writeUInt32LE(offset, 12);
  entries.push(e);
  offset += buf.length;
}
fs.writeFileSync(
  path.join(outDir, "icon.ico"),
  Buffer.concat([hdr, ...entries, ...imgs.map((i) => i[1])])
);

function icnsChunk(t, d) {
  const b = Buffer.alloc(8);
  b.write(t, 0, 4, "ascii");
  b.writeUInt32BE(8 + d.length, 4);
  return Buffer.concat([b, d]);
}
const icBody = Buffer.concat([icnsChunk("ic07", p128), icnsChunk("ic08", p256)]);
const icHdr = Buffer.alloc(8);
icHdr.write("icns", 0, 4, "ascii");
icHdr.writeUInt32BE(8 + icBody.length, 4);
fs.writeFileSync(path.join(outDir, "icon.icns"), Buffer.concat([icHdr, icBody]));
console.log("Icons generated in", outDir);
