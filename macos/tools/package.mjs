// Prepare the token-derived installer artwork, then build a local arm64 candidate.
// No installation, publishing, login-item changes, or Developer ID credentials.
import { createRequire } from "node:module";
import { readFileSync, writeFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, cpSync, renameSync } from "node:fs";
import { resolve, dirname, join, isAbsolute } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const platform = join(root, "macos");
const tauri = join(platform, "src-tauri");
const artwork = join(platform, "packaging");
const require = createRequire(join(root, "shared/ui/package.json"));
const cli = join(root, "shared/ui/node_modules/@tauri-apps/cli/tauri.js");
const { buildSync } = require("esbuild");
const args = new Set(process.argv.slice(2));
if ([...args].some(arg => !["--prepare", "--build", "--dmg-only"].includes(arg))) throw new Error("Usage: node macos/tools/package.mjs [--prepare | --build | --dmg-only]");
if (process.platform !== "darwin" || process.arch !== "arm64") throw new Error("This packaging profile requires an Apple Silicon Mac.");
function run(command, parameters, cwd = root) {
  const result = spawnSync(command, parameters, { cwd, stdio: "inherit", env: process.env });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command} exited ${result.status}`);
}
const css = readFileSync(join(root, "shared/ui/src/styles.css"), "utf8");
const tokens = css.match(/:root\s*\{[\s\S]*?\}/)?.[0];
if (!tokens) throw new Error("Missing root design tokens.");
function px(name) {
  const value = tokens.match(new RegExp(`--${name}:\\s*([0-9.]+)px;`))?.[1];
  if (!value || !Number.isFinite(Number(value))) throw new Error(`Missing numeric design token --${name}`);
  return Number(value);
}
const geometry = { width: px("installer-width"), height: px("installer-height"), appX: px("installer-icon-x"),
  targetX: px("installer-target-x"), iconY: px("installer-icon-y"), iconSize: px("installer-icon-size") };
const base = JSON.parse(readFileSync(join(tauri, "tauri.conf.json"), "utf8"));
const releaseConfig = join(tauri, "tauri.release.conf.json");
const temporary = mkdtempSync(join(tmpdir(), "dearping-packaging-"));
try {
  const compiled = buildSync({ entryPoints: [join(artwork, "installer-artwork.tsx")], bundle: true, platform: "node", format: "cjs",
    nodePaths: [join(root, "shared/ui/node_modules")], write: false, jsx: "automatic", logLevel: "warning" }).outputFiles[0].contents;
  const modulePath = join(temporary, "artwork.cjs");
  writeFileSync(modulePath, compiled);
  const { renderInstaller } = require(modulePath);
  const html = join(temporary, "installer-background.html");
  const png = join(temporary, "installer-background.png");
  writeFileSync(html, renderInstaller(tokens));
  const renderer = join(temporary, "render-installer");
  run("xcrun", ["swiftc", "-module-cache-path", join(tmpdir(), "dearping-installer-swift-cache"), join(platform, "tools/render-installer.swift"), "-o", renderer]);
  run(renderer, [html, png, String(geometry.width), String(geometry.height)]);
  const layout = JSON.parse(readFileSync(join(temporary, "installer-background.json"), "utf8"));
  if (layout.visibleTextLength !== 0 || layout.imageCount !== 0 || layout.arrowCount !== 1) throw new Error("Installer background must contain a single directional graphic and zero text.");
  if (layout.slots?.length !== 2 || layout.slots[0].x !== geometry.appX || layout.slots[1].x !== geometry.targetX || layout.slots.some(slot => slot.y !== geometry.iconY)) throw new Error("Finder icon centers differ from the artwork slots.");
  if (layout.arrow.x !== (geometry.appX + geometry.targetX) / 2 || layout.arrow.y !== geometry.iconY) throw new Error("Installer arrow is misaligned with the Finder icons.");
  cpSync(png, join(artwork, "installer-background.png"));
  if (!existsSync(join(tauri, "icons/icon.icns"))) {
    const generated = join(temporary, "icons");
    run(process.execPath, [cli, "icon", join(root, "shared/assets/icon/app-icon.svg"), "--output", generated]);
    cpSync(join(generated, "icon.icns"), join(tauri, "icons/icon.icns"));
  }
  const release = JSON.parse(readFileSync(releaseConfig, "utf8"));
  const dmg = release.bundle.macOS.dmg;
  dmg.windowSize = { width: geometry.width, height: geometry.height };
  dmg.appPosition = { x: geometry.appX, y: geometry.iconY };
  dmg.applicationFolderPosition = { x: geometry.targetX, y: geometry.iconY };
  writeFileSync(releaseConfig, JSON.stringify(release, null, 2) + "\n");
  writeFileSync(join(artwork, "installer-manifest.json"), JSON.stringify({ version: base.version, geometry, layout,
    originalAppIcon: "shared/assets/icon/app-icon.svg", arrow: "shared/ui/src/components/Icons.tsx:IconChevronRight",
    backgroundHasFinderIcons: false, sha256: createHash("sha256").update(readFileSync(join(artwork, "installer-background.png"))).digest("hex") }, null, 2) + "\n");
  console.log(`Prepared installer artwork and release overlay for ${base.version}.`);
  if (args.has("--build") || args.has("--dmg-only")) {
    if (process.env.CARGO_TARGET_DIR && !isAbsolute(process.env.CARGO_TARGET_DIR)) throw new Error("CARGO_TARGET_DIR must be absolute for repeatable package paths.");
    if (args.has("--build")) run(process.execPath, [cli, "build", "--config", releaseConfig, "--", "--locked"], platform);
    const target = process.env.CARGO_TARGET_DIR || join(tauri, "target");
    const bundle = join(target, "release/bundle");
    const appName = `${base.productName}.app`;
    const app = join(bundle, "macos", appName);
    const dmgDirectory = join(bundle, "dmg");
    const script = join(dmgDirectory, "bundle_dmg.sh");
    const image = join(dmgDirectory, `${base.productName}_${base.version}_aarch64.dmg`);
    if (!existsSync(script) || !existsSync(image)) throw new Error("Tauri did not produce its expected arm64 DMG and create-dmg helper.");
    // Tauri exposes no icon-size setting. Reuse its generated helper rather than
    // vendor a second DMG implementation; the real Finder icons must be 80pt.
    // File Provider can add Finder metadata after signing. Stage only the bundle
    // without those attributes, keeping the code and resource seals intact.
    const stagedBundle = join(temporary, "dmg-source");
    mkdirSync(stagedBundle);
    const stagedApp = join(stagedBundle, appName);
    run("ditto", ["--norsrc", "--noextattr", app, stagedApp]);
    run("codesign", ["--verify", "--deep", "--strict", stagedApp]);
    const styledImage = join(dmgDirectory, `.${base.productName}_${base.version}_styled.dmg`);
    if (existsSync(styledImage)) rmSync(styledImage);
    try {
      run("bash", [script, "--volname", base.productName, "--volicon", join(tauri, "icons/icon.icns"),
        "--background", join(artwork, "installer-background.png"), "--window-size", String(geometry.width), String(geometry.height),
        "--icon-size", String(geometry.iconSize), "--text-size", String(px("fs-body")),
        "--icon", appName, String(geometry.appX), String(geometry.iconY),
        "--app-drop-link", String(geometry.targetX), String(geometry.iconY), "--hide-extension", appName,
        styledImage, stagedBundle], dmgDirectory);
    } catch (error) {
      // Keep Tauri's original candidate intact if the styled rebuild fails.
      if (existsSync(styledImage)) rmSync(styledImage);
      throw error;
    }
    run("codesign", ["--force", "--sign", "-", styledImage]);
    run("hdiutil", ["verify", styledImage]);
    renameSync(styledImage, image);
    console.log(`Candidate app: ${app}\nCandidate DMG: ${image}\nAd-hoc signed; not notarized. No publication performed.`);
  }
} finally { rmSync(temporary, { recursive: true, force: true }); }
