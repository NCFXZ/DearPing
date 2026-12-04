#!/usr/bin/env node
// Rasterises the DearPing app icon SVGs with headless Chrome/Edge and writes
// the PNG files plus a multi-size icon.ico (BMP entries < 256 px, PNG at 256 px).
//
// Usage:  node export-icons.js <outDir> [allSizesDir]
//   outDir       receives 32x32.png, 128x128.png and icon.ico
//   allSizesDir  optional: also dump every rendered size as <size>.png
//         node export-icons.js --png <size> <outputFile>
// Env:    CHROME=<path to chrome/msedge> overrides browser detection.
//
// Sizes <= SMALL_MAX use app-icon-small.svg (no blur/gloss, outlined front heart),
// larger sizes use app-icon.svg. No npm dependencies.
const fs = require("fs");
const os = require("os");
const path = require("path");
const { execFileSync } = require("child_process");
const { pathToFileURL } = require("url");

const ICON_DIR = path.resolve(__dirname, "..");
const MAIN_SVG = path.join(ICON_DIR, "app-icon.svg");
const SMALL_SVG = path.join(ICON_DIR, "app-icon-small.svg");
const SMALL_MAX = 32;
const ICO_SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
const PNG_FILES = { "32x32.png": 32, "128x128.png": 128 };

function findBrowser() {
  if (process.env.CHROME) return process.env.CHROME;
  const candidates = [
    "C:/Program Files/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
    "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  ];
  const found = candidates.find((p) => fs.existsSync(p));
  if (!found) throw new Error("No Chrome/Edge found; set CHROME=<path>");
  return found;
}

function render(sizes) {
  const b64 = (p) => fs.readFileSync(p).toString("base64");
  const html = `<!doctype html><meta charset="utf-8"><body>
<img id="main" src="data:image/svg+xml;base64,${b64(MAIN_SVG)}">
<img id="small" src="data:image/svg+xml;base64,${b64(SMALL_SVG)}">
<pre id="out"></pre>
<script>
window.addEventListener("load", () => {
  const res = {};
  for (const size of ${JSON.stringify(sizes)}) {
    const img = document.getElementById(size <= ${SMALL_MAX} ? "small" : "main");
    const c = document.createElement("canvas");
    c.width = c.height = size;
    const ctx = c.getContext("2d");
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(img, 0, 0, size, size);
    const px = ctx.getImageData(0, 0, size, size).data;
    let bin = "";
    for (let i = 0; i < px.length; i++) bin += String.fromCharCode(px[i]);
    res[size] = { png: c.toDataURL("image/png").split(",")[1], rgba: btoa(bin) };
  }
  document.getElementById("out").textContent = JSON.stringify(res);
});
</script>`;
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "dearping-icon-"));
  const page = path.join(tmp, "render.html");
  fs.writeFileSync(page, html);
  try {
    const dom = execFileSync(
      findBrowser(),
      ["--headless=new", "--disable-gpu", "--dump-dom", "--virtual-time-budget=10000",
       `--user-data-dir=${path.join(tmp, "profile")}`, pathToFileURL(page).href],
      { encoding: "utf8", maxBuffer: 256 * 1024 * 1024, stdio: ["ignore", "pipe", "ignore"] }
    );
    const m = dom.match(/<pre id="out">([^<]+)<\/pre>/);
    if (!m) throw new Error("Render page produced no output");
    const res = JSON.parse(m[1]);
    for (const s of sizes) {
      res[s].png = Buffer.from(res[s].png, "base64");
      res[s].rgba = Buffer.from(res[s].rgba, "base64");
    }
    return res;
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

// 32-bit BGRA DIB, bottom-up, followed by the 1-bit AND mask.
function bmpEntry(size, rgba) {
  const maskRow = Math.ceil(size / 32) * 4;
  const header = Buffer.alloc(40);
  header.writeUInt32LE(40, 0);
  header.writeInt32LE(size, 4);
  header.writeInt32LE(size * 2, 8);
  header.writeUInt16LE(1, 12);
  header.writeUInt16LE(32, 14);
  header.writeUInt32LE(size * size * 4 + maskRow * size, 20);
  const pixels = Buffer.alloc(size * size * 4);
  const mask = Buffer.alloc(maskRow * size);
  for (let y = 0; y < size; y++) {
    const srcRow = (size - 1 - y) * size * 4;
    for (let x = 0; x < size; x++) {
      const i = srcRow + x * 4, o = (y * size + x) * 4;
      pixels[o] = rgba[i + 2];
      pixels[o + 1] = rgba[i + 1];
      pixels[o + 2] = rgba[i];
      pixels[o + 3] = rgba[i + 3];
      if (rgba[i + 3] === 0) mask[y * maskRow + (x >> 3)] |= 0x80 >> (x & 7);
    }
  }
  return Buffer.concat([header, pixels, mask]);
}

function buildIco(entries) {
  const head = Buffer.alloc(6);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(entries.length, 4);
  let offset = 6 + 16 * entries.length;
  const dir = entries.map(({ size, data }) => {
    const d = Buffer.alloc(16);
    d.writeUInt8(size >= 256 ? 0 : size, 0);
    d.writeUInt8(size >= 256 ? 0 : size, 1);
    d.writeUInt16LE(1, 4);
    d.writeUInt16LE(32, 6);
    d.writeUInt32LE(data.length, 8);
    d.writeUInt32LE(offset, 12);
    offset += data.length;
    return d;
  });
  return Buffer.concat([head, ...dir, ...entries.map((e) => e.data)]);
}

function main() {
  const [outDir, allDir, pngFile] = process.argv.slice(2);
  if (outDir === "--png") {
    const size = Number(allDir);
    if (!pngFile || !Number.isInteger(size) || size < 1 || size > 1024) {
      throw new Error("usage: node export-icons.js --png <size 1–1024> <outputFile>");
    }
    fs.writeFileSync(pngFile, render([size])[size].png);
    return;
  }
  if (!outDir) {
    console.error("usage: node export-icons.js <outDir> [allSizesDir]");
    process.exit(1);
  }
  const sizes = [...new Set([...ICO_SIZES, ...Object.values(PNG_FILES)])].sort((a, b) => a - b);
  const r = render(sizes);

  fs.mkdirSync(outDir, { recursive: true });
  for (const [name, size] of Object.entries(PNG_FILES)) fs.writeFileSync(path.join(outDir, name), r[size].png);
  const ico = buildIco(ICO_SIZES.map((s) => ({ size: s, data: s >= 256 ? r[s].png : bmpEntry(s, r[s].rgba) })));
  fs.writeFileSync(path.join(outDir, "icon.ico"), ico);
  console.log(`wrote ${Object.keys(PNG_FILES).join(", ")}, icon.ico (${ICO_SIZES.join("/")} px) -> ${outDir}`);

  if (allDir) {
    fs.mkdirSync(allDir, { recursive: true });
    for (const s of sizes) fs.writeFileSync(path.join(allDir, `${s}.png`), r[s].png);
    console.log(`wrote ${sizes.length} preview PNGs -> ${allDir}`);
  }
}

main();
