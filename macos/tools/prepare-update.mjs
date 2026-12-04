import { spawnSync } from "node:child_process";
import { createHash, createPrivateKey, createPublicKey, verify } from "node:crypto";
import {
  cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync,
  readlinkSync, renameSync, rmSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { extractSparkle } from "./sparkle.mjs";

const { values } = parseArgs({
  options: {
    dmg: { type: "string" },
    out: { type: "string" },
    "previous-dmg": { type: "string", multiple: true, default: [] },
  },
});
const keyPath = process.env.DEARPING_SPARKLE_KEY_FILE;
if (process.platform !== "darwin" || [values.dmg, values.out, ...values["previous-dmg"], keyPath].some(path => !path || !isAbsolute(path))) {
  throw new Error("Use absolute paths with DEARPING_SPARKLE_KEY_FILE and --dmg FILE --out NEW_DIRECTORY [--previous-dmg FILE] on macOS.");
}
if (existsSync(values.out)) throw new Error("The update output directory must be new.");

const base = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url)));
const releaseConfig = JSON.parse(readFileSync(new URL("../src-tauri/tauri.release.conf.json", import.meta.url)));
const pinnedInfo = readPlist(fileURLToPath(new URL("../src-tauri/Info.plist", import.meta.url)));
const key = loadSigningKey(keyPath, pinnedInfo.SUPublicEDKey);
const product = base.productName;
const fullName = `${product}_${base.version}_aarch64.dmg`;
if (basename(values.dmg) !== fullName) throw new Error(`The current package must be named ${fullName}.`);
const releaseURL = `https://github.com/NCFXZ/DearPing/releases/tag/v${base.version}`;
const downloadBase = `https://github.com/NCFXZ/DearPing/releases/download/v${base.version}`;
const temporary = mkdtempSync(join(tmpdir(), "dearping-prepare-update-"));
mkdirSync(dirname(values.out), { recursive: true });
const output = mkdtempSync(join(dirname(values.out), ".dearping-update-"));

try {
  const sparkle = extractSparkle(join(temporary, "sparkle"));
  run("/usr/bin/codesign", ["--verify", "--strict", values.dmg]);
  const current = readAppFromDMG(values.dmg, "current");
  const expected = {
    ...pinnedInfo,
    CFBundleShortVersionString: base.version,
    CFBundleVersion: releaseConfig.bundle.macOS.bundleVersion,
    LSMinimumSystemVersion: releaseConfig.bundle.macOS.minimumSystemVersion,
    CFBundleIdentifier: base.identifier,
  };
  for (const [name, value] of Object.entries(expected)) {
    if (current.info[name] !== value) throw new Error(`Current app has unexpected ${name}.`);
  }
  const embeddedSparkle = readPlist(join(current.app, "Contents/Frameworks/Sparkle.framework/Resources/Info.plist"));
  if (embeddedSparkle.CFBundleShortVersionString !== sparkle.version) throw new Error("Unexpected embedded Sparkle version.");
  const fullPath = join(output, fullName);
  cpSync(values.dmg, fullPath);
  const archive = signedAsset(fullPath);

  const updates = [];
  const seen = new Set();
  for (const [index, previousPath] of values["previous-dmg"].entries()) {
    const previous = readAppFromDMG(previousPath, `previous-${index}`);
    const previousVersion = previous.info.CFBundleVersion;
    if (previous.info.CFBundleIdentifier !== current.info.CFBundleIdentifier
      || !/^\d{1,8}(?:\.\d{1,8}){0,2}$/.test(previousVersion)
      || previousVersion.localeCompare(current.info.CFBundleVersion, "en", { numeric: true }) >= 0
      || seen.has(previousVersion)) {
      throw new Error("Delta bases must be distinct older DearPing builds.");
    }
    seen.add(previousVersion);
    const deltaPath = join(output, `${product}_${base.version}_from_${previousVersion}_aarch64.delta`);
    run(sparkle.binaryDelta, ["create", previous.app, current.app, deltaPath]);
    if (lstatSync(deltaPath).size >= archive.size) {
      console.log(`Build ${previousVersion} will use the smaller full package.`);
      rmSync(deltaPath);
      continue;
    }
    const reconstructed = join(temporary, `reconstructed-${index}.app`);
    run(sparkle.binaryDelta, ["apply", previous.app, reconstructed, deltaPath]);
    run("/usr/bin/codesign", ["--verify", "--deep", "--strict", reconstructed]);
    if (JSON.stringify(bundleContents(reconstructed)) !== JSON.stringify(bundleContents(current.app))) {
      throw new Error(`Delta from ${previousVersion} did not reproduce the current app.`);
    }
    const previousSparkle = join(previous.app, "Contents/Frameworks/Sparkle.framework/Sparkle");
    updates.push({ ...signedAsset(deltaPath), from: previousVersion, sourceHasSparkle: existsSync(previousSparkle) });
  }
  if (values["previous-dmg"].length > 0 && !updates.length) throw new Error("No delta was smaller than the full package.");

  const changelog = readFileSync(new URL(`../../docs/CHANGELOG_${base.version}.md`, import.meta.url), "utf8");
  const publicationDate = new Date(process.env.SOURCE_DATE_EPOCH ? Number(process.env.SOURCE_DATE_EPOCH) * 1000 : Date.now());
  if (!Number.isFinite(publicationDate.getTime())) throw new Error("Invalid SOURCE_DATE_EPOCH.");
  const feedPath = join(output, "appcast.xml");
  const deltaList = updates.map(update => `                ${enclosure(update, ` sparkle:deltaFrom="${update.from}"`)}`).join("\n");
  writeFileSync(feedPath, `<?xml version="1.0" encoding="UTF-8"?>
<rss xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle" version="2.0">
    <channel>
        <title>DearPing for macOS</title>
        <link>${pinnedInfo.SUFeedURL}</link>
        <description>DearPing for macOS updates</description>
        <sparkle:bundleIdentifier>${current.info.CFBundleIdentifier}</sparkle:bundleIdentifier>
        <item>
            <title>${base.version}</title>
            <pubDate>${publicationDate.toUTCString()}</pubDate>
            <link>${releaseURL}</link>
            <sparkle:version>${current.info.CFBundleVersion}</sparkle:version>
            <sparkle:shortVersionString>${base.version}</sparkle:shortVersionString>
            <sparkle:minimumSystemVersion>${current.info.LSMinimumSystemVersion}</sparkle:minimumSystemVersion>
            <sparkle:hardwareRequirements>arm64</sparkle:hardwareRequirements>
            <description sparkle:format="markdown">${xmlText(changelog)}</description>
            ${enclosure(archive)}
${deltaList ? `            <sparkle:deltas>\n${deltaList}\n            </sparkle:deltas>\n` : ""}        </item>
    </channel>
</rss>
`);
  run(sparkle.signUpdate, ["--ed-key-file", keyPath, feedPath]);
  run(sparkle.signUpdate, ["--verify", "--ed-key-file", keyPath, feedPath]);
  run("/usr/bin/xmllint", ["--nonet", "--noout", feedPath]);
  const feed = { name: basename(feedPath), url: pinnedInfo.SUFeedURL, sha256: sha256(feedPath) };
  const checksums = [archive, ...updates, feed].map(asset => `${asset.sha256}  ${asset.name}\n`).join("");
  writeFileSync(join(output, "SHA256SUMS.txt"), checksums);
  writeFileSync(join(output, "sparkle-update.json"), JSON.stringify({
    version: base.version,
    build: current.info.CFBundleVersion,
    sparkleVersion: sparkle.version,
    feed,
    archive,
    updates,
  }, null, 2) + "\n");
  renameSync(output, values.out);
  console.log(`Verified signed update, ${updates.length} delta(s) and complete reconstructed app signatures in ${values.out}.`);

  function signedAsset(path) {
    const name = basename(path);
    const bytes = readFileSync(path);
    const signature = run(sparkle.signUpdate, ["--ed-key-file", keyPath, "-p", path], true).trim();
    if (!verify(null, bytes, key, Buffer.from(signature, "base64"))) {
      throw new Error(`Signature could not be verified for ${name}.`);
    }
    return { name, url: `${downloadBase}/${name}`, size: bytes.length, sha256: sha256(path), signature };
  }
} finally {
  rmSync(temporary, { recursive: true, force: true });
  rmSync(output, { recursive: true, force: true });
}

function readAppFromDMG(image, label) {
  run("/usr/bin/hdiutil", ["verify", "-quiet", image]);
  const mount = join(temporary, `mount-${label}`);
  mkdirSync(mount);
  run("/usr/bin/hdiutil", ["attach", "-readonly", "-nobrowse", "-mountpoint", mount, "-quiet", image]);
  const app = join(temporary, `${label}.app`);
  try {
    const mountedApp = join(mount, `${product}.app`);
    if (!lstatSync(mountedApp).isDirectory()) throw new Error("The disk image does not contain the expected app bundle.");
    run("/usr/bin/ditto", ["--norsrc", "--noextattr", mountedApp, app]);
  } finally {
    run("/usr/bin/hdiutil", ["detach", mount, "-quiet"]);
  }
  run("/usr/bin/codesign", ["--verify", "--deep", "--strict", app]);
  return { app, info: readPlist(join(app, "Contents/Info.plist")) };
}

function bundleContents(root, relative = "") {
  const entries = [];
  for (const name of readdirSync(join(root, relative)).sort()) {
    const child = join(relative, name);
    const path = join(root, child);
    const info = lstatSync(path);
    if (info.isSymbolicLink()) entries.push([child, "link", readlinkSync(path)]);
    else if (info.isDirectory()) entries.push([child, info.mode & 0o777, ...bundleContents(root, child)]);
    else if (info.isFile()) entries.push([child, info.mode & 0o777, sha256(path)]);
    else throw new Error(`Unsupported file type in app: ${child}`);
  }
  return entries;
}

function loadSigningKey(path, pinnedKey) {
  const permissions = lstatSync(path);
  if (!permissions.isFile() || permissions.uid !== process.getuid() || (permissions.mode & 0o077) !== 0) {
    throw new Error("The signing key must be a private regular file owned by the builder.");
  }
  const encoded = readFileSync(path, "utf8").trim();
  if (!/^[A-Za-z0-9+/]{43}=$/.test(encoded)) throw new Error("Expected a base64 32-byte Sparkle seed.");
  const seed = Buffer.from(encoded, "base64");
  const key = createPrivateKey({
    key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]),
    type: "pkcs8",
    format: "der",
  });
  const publicKey = createPublicKey(key);
  if (Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url").toString("base64") !== pinnedKey) {
    throw new Error("The signing key does not match the public key in DearPing.");
  }
  return publicKey;
}

function readPlist(path) {
  return JSON.parse(run("/usr/bin/plutil", ["-convert", "json", "-o", "-", path], true));
}

function enclosure(asset, extra = "") {
  return `<enclosure url="${asset.url}" length="${asset.size}" type="application/octet-stream" sparkle:edSignature="${asset.signature}"${extra}/>`;
}

function xmlText(value) {
  return value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

function sha256(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

function run(command, args, capture = false) {
  const result = spawnSync(command, args, {
    encoding: "utf8",
    stdio: capture ? ["ignore", "pipe", "inherit"] : "inherit",
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command} exited ${result.status}`);
  return result.stdout;
}
