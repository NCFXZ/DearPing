import test from "node:test";
import assert from "node:assert/strict";
import { buildReferenceNotchPath } from "../src/utils/notchShape.ts";

test("the upstream reference outline has four quadratic corners and preserves visible content width", () => {
  const path = buildReferenceNotchPath(260, 200, 32, 6, 14);
  assert.equal(path, "M 154.00 0 Q 160.00 0 160.00 6.00 L 160.00 18.00 Q 160.00 32.00 174.00 32.00 L 346.00 32.00 Q 360.00 32.00 360.00 18.00 L 360.00 6.00 Q 360.00 0 366.00 0 Z");
  assert.equal((path.match(/Q /g) ?? []).length, 4);
  assert.ok(buildReferenceNotchPath(260,398,124,19,24).startsWith("M 42.00 0"));
});

test("small animation seeds clamp both corner reaches without crossed vertical edges or invalid coordinates", () => {
  for (const height of [1, 4, 9, 20, 32, 124]) {
    const path = buildReferenceNotchPath(260,120,height,19,24);
    const points = /Q [\d.]+ 0 [\d.]+ ([\d.]+) L [\d.]+ ([\d.]+)/.exec(path);
    assert.ok(points && Number(points[1]) <= Number(points[2]) + 0.011);
    assert.doesNotMatch(path,/NaN|Infinity/);
  }
  assert.equal(buildReferenceNotchPath(260,200,0,6,14),"");
});
