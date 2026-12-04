// Real debug-host checks. Only isolated profiles and the app's own WK snapshots.
// Run after the root build: node macos/tools/verify-quit.mjs [api|native]
// Recheck recorded motion: node macos/tools/verify-quit.mjs --motion <flow-directory>
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const json = path => JSON.parse(readFileSync(path, "utf8"));
const clamp = x => Math.max(0, Math.min(1, x));
const finite = (value, label) => assert(Number.isFinite(value), `${label}: non-finite number`);
const near = (actual, expected, epsilon, label) => {
  finite(actual, label);
  assert(Math.abs(actual - expected) <= epsilon, `${label}: ${actual} != ${expected} ±${epsilon}`);
};

// Validate the entire GIF block stream rather than counting image-marker bytes
// inside compressed LZW payloads. No screen recording permission is involved.
function inspectGif(path) {
  const bytes = readFileSync(path);
  assert(["GIF87a", "GIF89a"].includes(bytes.subarray(0, 6).toString()), "Invalid GIF header");
  const width = bytes.readUInt16LE(6), height = bytes.readUInt16LE(8);
  let offset = 13 + (bytes[10] & 128 ? 3 * (1 << ((bytes[10] & 7) + 1)) : 0);
  let frames = 0, duration = 0, pendingDelay = 0, trailer = false;
  const need = count => assert(offset + count <= bytes.length, "Truncated GIF stream");
  const blocks = () => {
    for (;;) {
      need(1); const count = bytes[offset++];
      if (!count) return;
      need(count); offset += count;
    }
  };
  while (offset < bytes.length) {
    const marker = bytes[offset++];
    if (marker === 0x3b) { trailer = true; break; }
    if (marker === 0x21) {
      need(1); const kind = bytes[offset++];
      if (kind === 0xf9) {
        need(6); assert.equal(bytes[offset], 4, "Invalid graphic-control block");
        pendingDelay = bytes.readUInt16LE(offset + 2) / 100;
        assert(pendingDelay > 0, "GIF frame has no positive delay"); offset += 6;
      } else blocks();
    } else if (marker === 0x2c) {
      need(9); const packed = bytes[offset + 8]; offset += 9;
      if (packed & 128) { const count = 3 * (1 << ((packed & 7) + 1)); need(count); offset += count; }
      need(1); offset++; blocks();
      frames++; duration += pendingDelay; pendingDelay = 0;
    } else throw new Error(`Unknown GIF block 0x${marker.toString(16)}`);
  }
  assert(trailer && frames > 0 && width > 0 && height > 0, "Incomplete GIF");
  return { frames, width, height, duration_seconds: duration };
}

function filterAlpha(filter) {
  assert(filter.includes("drop-shadow("), `Missing continuous shadow filter: ${filter}`);
  const match = filter.match(/rgba?\(([^)]+)\)/);
  assert(match, `Cannot read computed shadow color: ${filter}`);
  const numbers = match[1].match(/[\d.]+/g).map(Number);
  assert(numbers.length === 3 || numbers.length === 4, "Unexpected computed shadow color");
  return numbers.length === 4 ? numbers[3] : 1;
}

function inspectFrames(frames, gif) {
  assert.equal(frames.length, gif.frames, "One state sample must accompany each WK GIF frame");
  let lastTime = -Infinity, lastPageTime = -Infinity;
  const alphaSamples = [];
  let maxShadowFormulaError = 0, maxFilterError = 0;
  for (const [index, sample] of frames.entries()) {
    finite(sample.t, `frame ${index} time`); assert(sample.t > lastTime, "Frame timestamps did not increase"); lastTime = sample.t;
    finite(sample.sampleNow, "WK sample timestamp"); assert(sample.sampleNow >= lastPageTime, "WK states went backwards"); lastPageTime = sample.sampleNow;
    for (const field of ["presence", "frameProgress", "expandedProgress", "previewProgress", "shadowWeight"]) finite(sample[field], `frame ${index} ${field}`);
    if (sample.id && sample.path) near(sample.shellOpacity, 1, 0.001, "Black fill must remain opaque");
    if (!sample.id || !sample.path) continue;
    assert.equal(sample.shellFilterDeclaration, "var(--island-hover-shadow)", "Shadow filter was switched at an endpoint");
    const expected = Math.max(clamp(sample.expandedProgress), clamp(sample.previewProgress)) * clamp(sample.presence);
    const formulaError = Math.abs(sample.shadowWeight - expected);
    maxShadowFormulaError = Math.max(maxShadowFormulaError, formulaError);
    assert(formulaError < 0.001, "Shadow detached from the same animated pose");
    const alpha = filterAlpha(sample.shellFilter);
    alphaSamples.push({ weight: sample.shadowWeight, alpha });
    if (sample.mode === "closing") assert(sample.compactOpacity <= 0.01, "Closing resurrected compact text");
  }
  const sumSquares = alphaSamples.reduce((sum, x) => sum + x.weight ** 2, 0);
  const alphaScale = sumSquares > 0 ? alphaSamples.reduce((sum, x) => sum + x.weight * x.alpha, 0) / sumSquares : 0;
  for (const sample of alphaSamples) {
    const error = Math.abs(sample.alpha - alphaScale * sample.weight);
    maxFilterError = Math.max(maxFilterError, error);
    assert(error < 0.006, "Rendered filter alpha cut off independently of its continuous weight");
  }
  return { samples: frames.length, max_shadow_formula_error: maxShadowFormulaError,
    max_computed_filter_error: maxFilterError, computed_shadow_alpha_scale: alphaScale };
}

function inspectSynchronizedAxes(frames, phase, label) {
  // Fit actual SVG getBBox coordinates against the one observed flight sample.
  // This catches an independent height/drop track even when endpoint tests pass.
  const candidates = frames.filter(x => x.phase === phase && x.path && x.bbox && x.frameProgress > 0.015 && x.frameProgress < 0.985);
  const runs = [];
  for (const sample of candidates) {
    let run = runs.at(-1);
    if (!run || (sample.frameProgress + 0.08 < run.at(-1).frameProgress)) { run = []; runs.push(run); }
    run.push(sample);
  }
  const results = [];
  for (const run of runs) {
    if (run.length < 3 || Math.max(...run.map(x => x.frameProgress)) - Math.min(...run.map(x => x.frameProgress)) < 0.15) continue;
    const pMean = run.reduce((v, x) => v + x.frameProgress, 0) / run.length;
    const variance = run.reduce((v, x) => v + (x.frameProgress - pMean) ** 2, 0);
    const axes = {};
    for (const axis of ["x", "y", "width", "height"]) {
      const mean = run.reduce((v, x) => v + x.bbox[axis], 0) / run.length;
      const slope = run.reduce((v, x) => v + (x.frameProgress - pMean) * (x.bbox[axis] - mean), 0) / variance;
      const intercept = mean - slope * pMean;
      const maxError = Math.max(...run.map(x => Math.abs(x.bbox[axis] - intercept - slope * x.frameProgress)));
      assert(maxError <= 0.8, `${label}: ${axis} lagged the common frame track (${maxError}px residual)`);
      axes[axis] = { change_per_progress: slope, max_residual_px: maxError };
    }
    const arcRadii = run.map(x => Array.from(x.path.matchAll(/\bA\s+(-?[\d.]+)\s+(-?[\d.]+)/g), m => [Number(m[1]), Number(m[2])]).flat());
    const rounded = arcRadii[0].length > 0;
    // G3 smoothing changes nonlinearly as available height approaches the
    // radius. Its arc radii share the frame track; its derived tangent handles
    // correctly do not have to be affine. The reference notch has affine Qs.
    const pathCoordinates = rounded ? arcRadii
      : run.map(x => (x.path.match(/-?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/g) ?? []).map(Number));
    const count = pathCoordinates[0].length;
    assert(count > 0 && pathCoordinates.every(x => x.length === count), `${label}: curve topology changed during one flight`);
    let pathResidual = 0;
    for (let coordinate = 0; coordinate < count; coordinate++) {
      const mean = pathCoordinates.reduce((sum, x) => sum + x[coordinate], 0) / run.length;
      const slope = run.reduce((sum, x, i) => sum + (x.frameProgress - pMean) * (pathCoordinates[i][coordinate] - mean), 0) / variance;
      const intercept = mean - slope * pMean;
      pathResidual = Math.max(pathResidual, ...run.map((x, i) => Math.abs(pathCoordinates[i][coordinate] - intercept - slope * x.frameProgress)));
    }
    assert(pathResidual <= 0.8, `${label}: a curve control/radius lagged the common frame track (${pathResidual}px residual)`);
    results.push({ samples: run.length, axes, path_checked_components: rounded ? "G3 arc radii" : "all reference-notch controls",
      path_coordinate_count: count, max_path_coordinate_residual_px: pathResidual });
  }
  assert(results.length, `${label}: fewer than three intermediate WK geometry samples; cannot verify synchrony`);
  return results;
}

function inspectSettledCamera(state, layout, label) {
  near(state.presence, 0, 0.0001, `${label} presence`);
  near(state.shadowWeight, 0, 0.0001, `${label} shadow`);
  near(filterAlpha(state.shellFilter), 0, 0.001, `${label} computed shadow alpha`);
  assert(state.compactOpacity <= 0.01, `${label}: compact content remained visible`);
  if (layout.camera_width > 0) {
    near(state.bbox.x, (520 - layout.camera_width) / 2, 0.15, `${label} camera x`);
    near(state.bbox.y, layout.camera_top, 0.15, `${label} camera y`);
    near(state.bbox.width, layout.camera_width, 0.15, `${label} camera width`);
    near(state.bbox.height, layout.camera_height, 0.15, `${label} camera height`);
  } else assert(!state.path || state.bbox.height <= 0.5, `${label}: residual shell remained on a plain screen`);
}
const settledEvidence = state => ({ presence: state.presence, shadow_weight: state.shadowWeight,
  computed_filter: state.shellFilter, computed_filter_alpha: filterAlpha(state.shellFilter),
  shell_opacity: state.shellOpacity, bbox: state.bbox });

function verifyQuit(directory, profile, result) {
  assert.equal(result.status, 0, `Host exited ${result.status}: ${result.stderr}`);
  const report = json(resolve(directory, "quit-host.json"));
  assert(report.passed && report.gif_written && report.completion_forwarded, `Host did not complete its close: ${report.failure ?? "missing real completion"}`);
  assert(Number.isSafeInteger(report.completion?.token) && report.completion.token > 0, "Missing matching production quit token");
  assert(report.request_at < report.completion_at && report.completion_at < report.process_atexit_at, "Process exited before the real animation completion");
  assert(report.animation_seconds > 0.1 && report.animation_seconds < 1.9, "Quit used an immediate exit or the two-second fallback");
  assert(report.process_atexit_at - report.request_at < 1.9, "Process waited for the two-second fallback after the UI completion");
  const frames = json(resolve(directory, "quit-frames.json"));
  const gif = inspectGif(resolve(directory, "quit-flow.gif"));
  assert(gif.frames >= 100, "Quit flow did not capture the real expanded state");
  const frameReport = inspectFrames(frames, gif);
  assert(frames.some(x => x.phase === 6 && x.mode === "expanded"), "No expanded notification before quitting");
  assert(frames.filter(x => x.phase === 7 && x.mode === "closing" && x.presence > 0.01 && x.presence < 0.99).length >= 3, "Quit shrink did not contain three intermediate WK frames");
  const final = frames.at(-1);
  assert(final.completion_frame, "Last retained image is not the real completion frame");
  inspectSettledCamera(final, report.layout, "Quit final frame");
  const state = json(resolve(profile, "state.json"));
  const message = state.instant_pings.find(x => x.id === report.message_id);
  assert(message && !message.acknowledged_at_ms && !message.snoozed_until_ms, "Quitting acknowledged or snoozed the unread message");
  const summary = { passed: true, mode: report.mode, animation_seconds: report.animation_seconds,
    process_exit_after_request_seconds: report.process_atexit_at - report.request_at,
    rendered_bundle: { scripts: report.state?.scripts, stylesheets: report.state?.stylesheets },
    completion_token: report.completion.token, unread_message: { id: message.id, content: message.content,
      acknowledged_at_ms: message.acknowledged_at_ms, snoozed_until_ms: message.snoozed_until_ms },
    settled: settledEvidence(final),
    gif, frames: frameReport, closing_axes: inspectSynchronizedAxes(frames, 7, "quit closing"),
    evidence: "Real production WK SVG state and takeSnapshot frames; AppKit/API quit; no synthetic motion" };
  writeFileSync(resolve(directory, "quit-verification.json"), JSON.stringify(summary, null, 2));
  return summary;
}

function inspectCompactSwap(frames, ids, layout) {
  assert(ids?.both_unread && ids.old_id !== ids.new_id, "Replacement unread proof is missing");
  const swap = frames.filter(sample => sample.phase === 21);
  const change = swap.findIndex(sample => sample.id === ids.new_id);
  assert(change > 0 && change < swap.length - 1, "Both visual identities must be sampled during the swap");
  const outgoing = swap.slice(0, change), incoming = swap.slice(change);
  assert(outgoing.every(sample => sample.id === ids.old_id) && incoming.every(sample => sample.id === ids.new_id), "Compact identities were reordered");
  assert(swap.every(sample => sample.panel_visible && sample.mode === "compact" && sample.presence >= .99 && sample.fullOpacity <= .01),
    "Compact replacement hid the native shell or exposed expanded content");
  const cameraLeft = (520 - layout.camera_width) / 2;
  for (const { bbox } of swap) {
    assert(bbox?.width > 0 && bbox.height > 0, "Compact shell disappeared during replacement");
    if (layout.camera_width > 0) assert(bbox.x <= cameraLeft + .2 && bbox.x + bbox.width >= cameraLeft + layout.camera_width - .2 &&
      bbox.y <= layout.camera_top + .2 && bbox.y + bbox.height >= layout.camera_top + layout.camera_height - .2, "Replacement shell cut into the camera");
  }
  const minimumWidth = Math.min(...swap.map(sample => sample.bbox.width));
  assert(minimumWidth < outgoing[0].bbox.width - 1, "Compact shell did not narrow before the new content appeared");
  const partiallyVisible = sample => sample.compactOpacity > .01 && sample.compactOpacity < .99;
  assert(outgoing.some(partiallyVisible) && outgoing.at(-1).compactOpacity < .5 && incoming.some(partiallyVisible) &&
    incoming[0].compactOpacity < .5 && incoming.at(-1).compactOpacity >= .99, "Compact content did not fade out and back in across the identity change");
  return { old_id: ids.old_id, new_id: ids.new_id, both_unread: true, minimum_shell_width: minimumWidth,
    outgoing_samples: outgoing.length, incoming_samples: incoming.length, new_first_page_ms: incoming[0].sampleNow };
}

function verifyMotion(directory) {
  const host = json(resolve(directory, "native-host.json"));
  assert(host.passed, host.failure ?? "Native host flow failed");
  const frames = json(resolve(directory, "flow-frames.json"));
  const gif = inspectGif(resolve(directory, "full-flow.gif"));
  const summary = { passed: true, primary: inspectFrames(frames, gif),
    rendered_bundle: { scripts: host.state?.scripts, stylesheets: host.state?.stylesheets },
    arrival_axes: inspectSynchronizedAxes(frames, 1, "arrival"),
    collapse_axes: inspectSynchronizedAxes(frames, 4, "full to compact"),
    ack_axes: inspectSynchronizedAxes(frames, 7, "ack closing") };
  const completions = json(resolve(directory, "motion-completions.json"));
  const ack = completions.find(x => x.recording === "flow" && x.phase === 7 && x.token === null);
  assert(ack, "No true acknowledgement animation completion");
  inspectSettledCamera(ack.state, host.layout, "Ack final frame");
  summary.ack_settled = settledEvidence(ack.state);
  const collapse = frames.filter(x => x.phase === 4 && x.expandedProgress > 0.01 && x.expandedProgress < 0.99);
  assert(collapse.length >= 3 && collapse.every(x => x.shadowWeight > 0), "Full-to-compact shadow disappeared before geometry settled");
  const snooze = json(resolve(directory, "snooze-frames.json"));
  summary.snooze = inspectFrames(snooze, inspectGif(resolve(directory, "snooze-flow.gif")));
  summary.snooze_axes = inspectSynchronizedAxes(snooze, 11, "snooze closing");
  const snoozeDone = completions.find(x => x.recording === "snooze" && x.token === null);
  assert(snoozeDone, "No true snooze animation completion");
  inspectSettledCamera(snoozeDone.state, host.layout, "Snooze final frame");
  summary.snooze_settled = settledEvidence(snoozeDone.state);
  const replacement = json(resolve(directory, "replacement-frames.json"));
  summary.replacement = inspectFrames(replacement, inspectGif(resolve(directory, "replacement-flow.gif")));
  summary.replacement_order = inspectCompactSwap(replacement, host.compact_replacement, host.layout);
  writeFileSync(resolve(directory, "motion-verification.json"), JSON.stringify(summary, null, 2));
  return summary;
}

const args = process.argv.slice(2);
if (args[0] === "--self-test") {
  // Exercise the exact diagnostic script against Tauri's readonly descriptor.
  // This would reject the former silent assignment to __TAURI_INTERNALS__.invoke.
  const nativeSource = readFileSync(resolve(root, "macos/src-tauri/src/smoke.m"), "utf8");
  const hookSource = nativeSource.match(/NSString \*script=\[NSString stringWithFormat:@"(window\.__dearPingAuditState=.*)",\[self stateScript\]\];/);
  assert(hookSource, "Cannot find native motion-observer script");
  const hookScript = JSON.parse(`"${hookSource[1]}"`).replace("%@", "return {presence:0,shadowWeight:0};");
  const observed = [], forwarded = [];
  const internals = {};
  Object.defineProperty(internals, "invoke", { value: () => {} });
  const window = { __TAURI_INTERNALS__: internals, fetch: (...args) => { forwarded.push(args); return Promise.resolve("forwarded"); },
    webkit: { messageHandlers: { dearPingAuditMotion: { postMessage: message => observed.push(message) } } } };
  const installed = runInNewContext(`(function(){${hookScript}})()`, { window, TextDecoder });
  assert(installed.observer_installed && !installed.invoke_writable && !installed.invoke_configurable);
  await window.fetch("ipc://localhost/popup_animation_finished", { body: '{"quitToken":null}' });
  assert.equal(observed.length, 1); assert.equal(forwarded.length, 1);
  const quitRequest = window.fetch("ipc://localhost/popup_animation_finished", { body: '{"quitToken":7}' });
  assert.equal(observed.length, 2); assert.equal(forwarded.length, 1, "Quit completion forwarded before the final image");
  window.__dearPingAuditQuitRelease(observed.at(-1).id);
  await quitRequest;
  assert.equal(forwarded.length, 2, "Original completion request was not resumed");
  const frames = Array.from({ length: 7 }, (_, i) => {
    const p = (i + 1) / 8;
    return { phase: 1, t: i + 1, sampleNow: i + 1, id: "own-fixture", mode: "expanded", path: "M 0 0 Z",
      presence: 1, frameProgress: p, expandedProgress: p, previewProgress: 0, shadowWeight: p,
      shellOpacity: 1, compactOpacity: 0, shellFilterDeclaration: "var(--island-hover-shadow)",
      shellFilter: `drop-shadow(rgba(0, 0, 0, ${p * 0.7}) 0px 0px 6px)`,
      bbox: { x: 200 - p * 50, y: 8 - p * 8, width: 120 + p * 100, height: 24 + p * 80 } };
  });
  inspectFrames(frames, { frames: frames.length });
  inspectSynchronizedAxes(frames, 1, "known synchronized fixture");
  const staggered = structuredClone(frames); staggered[2].bbox.height += 8;
  assert.throws(() => inspectSynchronizedAxes(staggered, 1, "known lagged height"), /lagged/);
  const rounded = structuredClone(frames);
  for (const frame of rounded) {
    const r = 10 + frame.frameProgress * 6;
    frame.path = `M 0 0 C ${frame.frameProgress ** 2 * 10} 0 10 10 20 20 A ${r} ${r} 0 0 1 30 30 Z`;
  }
  inspectSynchronizedAxes(rounded, 1, "valid frame/radius with derived nonlinear tangent");
  rounded[2].path = rounded[2].path.replace(/A [\d.]+ [\d.]+/, "A 25 25");
  assert.throws(() => inspectSynchronizedAxes(rounded, 1, "known lagged radius"), /radius lagged/);
  const cutShadow = structuredClone(frames); cutShadow[4].shellFilter = "none";
  assert.throws(() => inspectFrames(cutShadow, { frames: cutShadow.length }), /shadow/);
  const tail = { presence: 0, shadowWeight: 0, shellFilter: "drop-shadow(rgba(0,0,0,0) 0px 0px 6px)", compactOpacity: 0,
    bbox: { x: 200, y: 8, width: 120, height: 24 }, path: "M 0 0 Z" };
  inspectSettledCamera(tail, { camera_width: 120, camera_top: 8, camera_height: 24 }, "known camera fixture");
  tail.bbox.height += 8;
  assert.throws(() => inspectSettledCamera(tail, { camera_width: 120, camera_top: 8, camera_height: 24 }, "known residual ring"), /height/);
  const ids = { old_id: "old", new_id: "new", both_unread: true };
  const camera = { camera_width: 120, camera_height: 24, camera_top: 8 };
  const swap = [["old", 1, 200], ["old", .2, 190], ["new", 0, 188], ["new", .4, 195], ["new", 1, 205]].map(([id, opacity, width], i) =>
    ({ phase: 21, sampleNow: i, id, compactOpacity: opacity, fullOpacity: 0, panel_visible: true, mode: "compact", presence: 1,
      bbox: { x: (520-width)/2, y: 8, width, height: 24 } }));
  inspectCompactSwap(swap, ids, camera);
  const closing = structuredClone(swap); closing[1].mode = "closing";
  assert.throws(() => inspectCompactSwap(closing, ids, camera), /hid the native shell/);
  const clipped = structuredClone(swap); clipped[2].bbox.x = 250;
  assert.throws(() => inspectCompactSwap(clipped, ids, camera), /cut into the camera/);
  for (const path of args.slice(1)) console.log(JSON.stringify({ path, gif: inspectGif(resolve(path)) }));
  console.log("Verifier self-check passed: readonly-Tauri fetch observation/resume; synchronized track accepted; delayed height, cut shadow and residual ring rejected. Fixtures are not production evidence.");
} else if (args[0] === "--motion") {
  assert(args.length >= 2, "Provide at least one completed flow directory");
  for (const path of args.slice(1)) {
    const directory = resolve(path);
    const report = verifyMotion(directory);
    console.log(`${directory}: motion passed · ${report.primary.samples} primary samples · compact swap retained its shell`);
  }
} else {
  assert.equal(process.platform, "darwin", "Run real native quit verification on macOS");
  assert(args.every(x => ["api", "native"].includes(x)), "Usage: verify-quit.mjs [api|native] or --motion <flow-directory>");
  const executable = process.env.DEARPING_TEST_EXECUTABLE
    ?? resolve(root, "macos/src-tauri/target/debug/DearPing");
  assert(existsSync(executable), `Build the macOS debug host first: ${executable}`);
  for (const mode of args.length ? args : ["api", "native"]) {
    const directory = process.env.DEARPING_QUIT_OUTPUT_DIR
      ? resolve(process.env.DEARPING_QUIT_OUTPUT_DIR, mode) : resolve(root, "release-artifacts/macos-quit-review", mode);
    mkdirSync(directory, { recursive: true });
    for (const name of ["quit-host.json", "quit-frames.json", "quit-flow.gif", "quit-verification.json"]) rmSync(resolve(directory, name), { force: true });
    const data = mkdtempSync(resolve(directory, "data-"));
    const env = { ...process.env, DEARPING_DATA_DIR: data, DEARPING_NATIVE_SMOKE_DIR: directory,
      DEARPING_DISPLAY_SHAPE: "auto", DEARPING_AUDIT_QUIT: mode };
    for (const name of ["DEARPING_TEST_CAMERA", "DEARPING_AUDIT_STRESS", "DEARPING_AUDIT_SECURITY_ONLY"]) delete env[name];
    const result = spawnSync(executable, [], { cwd: root, env, encoding: "utf8", timeout: 60_000 });
    writeFileSync(resolve(directory, "process.log"), `${result.stdout ?? ""}${result.stderr ?? ""}`);
    if (result.error) throw result.error;
    const report = verifyQuit(directory, data, result);
    rmSync(data, { recursive: true, force: true });
    console.log(`${mode}: quit passed · ${report.animation_seconds.toFixed(3)}s real shrink · ${report.gif.frames} WK frames · unread preserved`);
  }
}
