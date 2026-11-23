import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const input = path.resolve(scriptDir, "../../../docs/logo/cemp-kare-icon.ico");
const outDir = path.resolve(scriptDir, "../src-tauri/icons");
const ico = fs.readFileSync(input);
const pngSignature = Buffer.from("89504e470d0a1a0a", "hex");

if (ico.readUInt32LE(0) !== 0x00010000) {
  throw new Error("Expected a Windows ICO file");
}

const frames = new Map();
for (let index = 0; index < ico.readUInt16LE(4); index++) {
  const entry = 6 + index * 16;
  const size = ico[entry] || 256;
  const height = ico[entry + 1] || 256;
  const length = ico.readUInt32LE(entry + 8);
  const offset = ico.readUInt32LE(entry + 12);
  const frame = ico.subarray(offset, offset + length);
  if (size === height && frame.subarray(0, 8).equals(pngSignature)) {
    frames.set(size, frame);
  }
}

function requireFrame(size) {
  const frame = frames.get(size);
  if (!frame) throw new Error(`The square icon is missing its ${size}px PNG frame`);
  return frame;
}

const pngs = [
  ["32x32.png", requireFrame(32)],
  ["128x128.png", requireFrame(128)],
  ["128x128@2x.png", requireFrame(256)],
];

function icnsChunk(type, image) {
  const header = Buffer.alloc(8);
  header.write(type, "ascii");
  header.writeUInt32BE(header.length + image.length, 4);
  return Buffer.concat([header, image]);
}

const icns = icnsChunk("icns", Buffer.concat([
  icnsChunk("icp4", requireFrame(16)),
  icnsChunk("icp5", requireFrame(32)),
  icnsChunk("icp6", requireFrame(64)),
  icnsChunk("ic07", requireFrame(128)),
  icnsChunk("ic08", requireFrame(256)),
]));

fs.mkdirSync(outDir, { recursive: true });
for (const [name, png] of pngs) {
  fs.writeFileSync(path.join(outDir, name), png);
}
fs.writeFileSync(path.join(outDir, "icon.ico"), ico);
fs.writeFileSync(path.join(outDir, "icon.icns"), icns);