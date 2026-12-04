import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";

const distribution = JSON.parse(readFileSync(new URL("../packaging/sparkle.json", import.meta.url), "utf8"));

export function extractSparkle(directory) {
  mkdirSync(directory);
  const archiveName = `Sparkle-${distribution.version}.tar.xz`;
  const releaseURL = `https://github.com/sparkle-project/Sparkle/releases/download/${distribution.version}/${archiveName}`;
  const cachedArchive = process.env.DEARPING_SPARKLE_ARCHIVE;
  if (cachedArchive && !isAbsolute(cachedArchive)) {
    throw new Error("DEARPING_SPARKLE_ARCHIVE must be an absolute path.");
  }
  const archive = join(directory, archiveName);
  if (!cachedArchive) {
    execute("/usr/bin/curl", [
      "--proto", "=https", "--proto-redir", "=https", "--tlsv1.2", "--fail",
      "--silent", "--show-error", "--location", "--retry", "2", "--max-time", "120",
      "--output", archive, releaseURL,
    ]);
  }
  const bytes = readFileSync(cachedArchive || archive);
  if (createHash("sha256").update(bytes).digest("hex") !== distribution.sha256) {
    throw new Error(`${archiveName} differs from the pinned upstream SHA-256.`);
  }
  if (cachedArchive) writeFileSync(archive, bytes, { flag: "wx", mode: 0o600 });
  execute("/usr/bin/tar", ["-xJf", archive, "-C", directory]);
  const framework = join(directory, "Sparkle.framework");
  execute("/usr/bin/codesign", ["--verify", "--deep", "--strict", framework]);
  return {
    version: distribution.version,
    framework,
    license: join(directory, "LICENSE"),
    binaryDelta: join(directory, "bin", "BinaryDelta"),
    signUpdate: join(directory, "bin", "sign_update"),
  };
}

function execute(command, args) {
  const result = spawnSync(command, args, { stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command} exited ${result.status}`);
}
