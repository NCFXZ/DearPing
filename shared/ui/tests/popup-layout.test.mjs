import test from "node:test";
import assert from "node:assert/strict";
import { buildCameraCompactPath, buildPopupShellPath, cameraWingLayout, cameraContentTop, capsuleCompactSize, capsuleIslandGeometry, compactFallbackTop, normalizePopupLayout, plainCompactSize, previewPopupLayout } from "../src/utils/popupLayout.ts";
import { buildReferenceNotchPath } from "../src/utils/notchShape.ts";
import { buildDynamicIslandPath, buildG3RoundedRectPath } from "../src/utils/g3Squircle.ts";
const base = (shape, top_inset = 0) => ({ shape, top_inset, camera_width: 0, camera_height: 0, camera_top: 0 });

test("native layout accepts only supported screen shapes and preserves the existing shell as fallback", () => {
  for (const shape of ["plain", "notch", "capsule"]) {
    assert.deepEqual(normalizePopupLayout({ shape }), base(shape));
  }
  for (const invalid of [undefined, null, {}, { shape: "rounded" }, { shape: 12 }, "plain"]) {
    assert.deepEqual(normalizePopupLayout(invalid), base("notch"));
  }
});

test("preview shape overrides are allowed only in a web development preview", () => {
  assert.deepEqual(previewPopupLayout("?popup-shape=capsule", true), base("capsule"));
  assert.deepEqual(previewPopupLayout("?popup-shape=plain", true), base("plain"));
  assert.deepEqual(previewPopupLayout("?popup-shape=capsule", false), base("notch"));
  assert.deepEqual(previewPopupLayout("?popup-shape=unknown", true), base("notch"));
});

test("plain and notch follow the reference top-attached contour while capsule retains floating corners", () => {
  const geometry = [260, 398, 158, 30, 14, 12];
  const notch = buildPopupShellPath("notch", ...geometry);
  const plain = buildPopupShellPath("plain", ...geometry);
  const capsule = buildPopupShellPath("capsule", ...geometry);
  assert.equal(notch, buildDynamicIslandPath(260, 398, 158, 30, 14));
  assert.equal(plain, notch);
  assert.equal(capsule, buildG3RoundedRectPath(398, 158, 30, 61, 12));
  assert.notEqual(capsule, plain);
  // The tallest supported card still leaves room inside the 224px native canvas.
  assert.ok(12 + 158 < 224);
  for (const shape of ["plain", "notch", "capsule"]) {
    assert.equal(buildPopupShellPath(shape, 260, 102, 0, 6, 2, 12), "");
  }
});


test("notch safe areas preserve content height and clamp malformed or oversized native values", () => {
  assert.deepEqual(normalizePopupLayout(base("notch", 32)), base("notch", 32));
  assert.deepEqual(normalizePopupLayout({ shape: "notch", top_inset: 100 }), base("notch", 48));
  for (const value of [-1, Infinity, NaN, "32", null]) {
    assert.equal(normalizePopupLayout({ shape: "notch", top_inset: value }).top_inset, 0);
  }
  for (const shape of ["plain", "capsule"]) {
    assert.equal(normalizePopupLayout({ shape, top_inset: 32 }).top_inset, shape === "plain" ? 0 : 32);
  }
  assert.equal(
    buildPopupShellPath("notch", 260, 398, 158, 30, 14, 12, 32),
    buildDynamicIslandPath(260, 398, 190, 30, 14),
  );
  assert.equal(buildPopupShellPath("notch", 260, 102, 0, 6, 2, 12, 32), "");
  assert.deepEqual(previewPopupLayout("?popup-shape=notch&popup-inset=32", true), base("notch", 32));
  assert.deepEqual(previewPopupLayout("?popup-shape=notch&popup-inset=32", false), base("notch"));
});


const metrics = { maxWidth: 128, gap: 8, edge: 12, maxHeight: 32, capsuleHeight: 32, minHeight: 24,
  padding: 8, avatar: 24, leftGap: 8, dot: 6, rightGap: 6, minText: 12, radius: 14, groupGap: 10, plainGroupGap: 32, topRadius: 6, expandedTop: 19, expandedBottom: 24 };
const content = { left: 74, right: 64 };
test("synthetic camera sizes keep both wings outside the camera and inside the native canvas", () => {
  let cases = 0;
  for (const shape of ["notch", "capsule"]) {
    for (const width of [120, 185, 240, 352]) {
      for (const height of [24, 28, 32, 37, 40, 48]) {
        for (const top of shape === "capsule" ? [0, 8, 16] : [0]) {
          if (top + height > 48) continue;
          const layout = normalizePopupLayout({ shape, top_inset: top + height,
            camera_width: width, camera_height: height, camera_top: top });
          const wings = cameraWingLayout(layout, 520, metrics, content);
          assert.ok(wings);
          assert.ok(wings.left.x >= 12);
          assert.ok(wings.left.x + wings.left.width <= 260 - width / 2 - 8);
          assert.ok(wings.right.x >= 260 + width / 2 + 8);
          assert.ok(wings.right.x + wings.right.width <= 508);
          assert.ok(wings.left.y >= top);
          assert.ok(wings.left.y + wings.left.height <= top + height);
          assert.equal(wings.left.height, Math.min(height, 32));
          assert.equal(wings.left.width, Math.min(74, (520 - width) / 2 - 20));
          assert.equal(wings.right.width, Math.min(64, (520 - width) / 2 - 20));
          assert.equal(buildCameraCompactPath(layout, wings, 0, 10), "");
          for (const progress of [0.1, 0.5, 1]) {
            assert.equal((buildCameraCompactPath(layout, wings, progress, 10).match(/M /g) ?? []).length, 1);
          }
          cases++;
        }
      }
    }
  }
  assert.equal(cases, 80);
});

test("wide or short camera regions use a safe compact fallback, and old hosts retain the original capsule", () => {
  for (const layout of [
    normalizePopupLayout({ shape: "notch", top_inset: 32, camera_width: 400, camera_height: 32 }),
    normalizePopupLayout({ shape: "capsule", top_inset: 32, camera_width: 185, camera_height: 20 }),
  ]) {
    assert.equal(cameraWingLayout(layout, 520, metrics, content), null);
    assert.ok(compactFallbackTop(layout, 12) >= layout.camera_top + layout.camera_height + 12);
    assert.ok(compactFallbackTop(layout, 12) + 46 <= 224);
  }
  assert.equal(cameraWingLayout(base("notch"), 520, metrics, content), null);
  assert.equal(cameraWingLayout(normalizePopupLayout({ shape: "plain", camera_width: 185, camera_height: 32 }), 520, metrics, content), null);
});

test("capsule expanded cards clear the physical camera and preview geometry never overrides a native host", () => {
  assert.equal(buildPopupShellPath("capsule", 260, 398, 158, 30, 14, 12, 32),
    buildG3RoundedRectPath(398, 158, 30, 61, 44));
  const search = "?popup-shape=capsule&popup-inset=32&camera-width=185&camera-height=32&camera-top=0";
  assert.deepEqual(previewPopupLayout(search, true), { shape: "capsule", top_inset: 32, camera_width: 185, camera_height: 32, camera_top: 0 });
  assert.deepEqual(previewPopupLayout(search, false), base("notch"));
});


test("camera compact backgrounds form one continuous silhouette across the camera while content remains on its sides", () => {
  for (const shape of ["notch", "capsule"]) {
    const layout = normalizePopupLayout({ shape, top_inset: 32, camera_width: 185, camera_height: 32 });
    const wings = cameraWingLayout(layout, 520, metrics, content);
    const path = buildCameraCompactPath(layout, wings, 1, 6, undefined, 14);
    assert.equal((path.match(/M /g) ?? []).length, 1);
    assert.equal((path.match(/Z/g) ?? []).length, 1);
    const expected = shape === "notch" ? buildReferenceNotchPath(255, 339, 32, 6, 14)
      : buildG3RoundedRectPath(339, 32, 16, 85.5, 0);
    assert.equal(path, expected);
    assert.ok(wings.left.x + wings.left.width < 167.5);
    assert.ok(wings.right.x > 352.5);
  }
});

test("legacy camera path remains stable when hover growth is zero", () => {
  const layout = normalizePopupLayout({ shape: "notch", top_inset: 32, camera_width: 185, camera_height: 32 });
  const wings = cameraWingLayout(layout, 520, metrics, content);
  assert.equal(buildCameraCompactPath(layout, wings, 1, 6, { width: 0, height: 0, stageWidth: 520 }, 14),
    buildReferenceNotchPath(255, 339, 32, 6, 14));
});

test("compact content widths are intrinsic, asymmetric and camera-anchored rather than fixed empty wings", () => {
  const layout = normalizePopupLayout({ shape: "notch", top_inset: 32, camera_width: 185, camera_height: 32 });
  const short = cameraWingLayout(layout, 520, metrics, content);
  assert.equal(short.left.width, 74);
  assert.equal(short.right.width, 64);
  assert.equal(short.left.x + short.left.width, 159.5);
  assert.equal(short.right.x, 360.5);
  assert.ok(short.right.x + short.right.width - short.left.x < 398);
  const long = cameraWingLayout(layout, 520, metrics, { left: 500, right: 500 });
  assert.equal(long.left.width, 128); assert.equal(long.right.width, 128);
  assert.deepEqual(plainCompactSize(metrics, content), { w: 154, h: 32, r: 14 });
  assert.equal(plainCompactSize(metrics, { left: 500, right: 500 }).w, 272);
});


test("Mac full contours use the MIT quadratic silhouette while legacy Windows geometry stays unchanged", () => {
  const reference = { top: 19, bottom: 24 };
  for (const shape of ["plain", "notch"]) {
    const path = buildPopupShellPath(shape, 260, 398, 124, 30, 14, 0, 0, reference);
    assert.equal(path, buildReferenceNotchPath(260, 398, 124, 19, 24));
    assert.equal((path.match(/Q /g) ?? []).length, 4);
  }
  assert.equal(buildPopupShellPath("notch", 260, 398, 124, 30, 14, 12), buildDynamicIslandPath(260, 398, 124, 30, 14));
});


test("capsule compact retains the same labels with intrinsic widths and a minimum 32px floating silhouette", () => {
  const layout = normalizePopupLayout({ shape: "capsule", top_inset: 32, camera_width: 112, camera_height: 24, camera_top: 8 });
  const wings = cameraWingLayout(layout, 520, metrics, content);
  assert.deepEqual(capsuleIslandGeometry(layout, metrics), { top: 4, height: 32 });
  assert.equal(wings.left.width, 74); assert.equal(wings.right.width, 64);
  assert.equal(wings.right.x + wings.right.width - wings.left.x, 266);
  assert.ok(wings.left.x + wings.left.width <= 196);
  assert.ok(wings.right.x >= 324);
  assert.deepEqual(capsuleCompactSize(metrics, content), { w: 132, h: 32, r: 16 });
});


test("camera-aware content begins at the safe lower edge without adding the floating shell top twice", () => {
  for(const shape of ["notch","capsule"])for(const height of [24,28,32,37,40,48])for(const top of [0,8,16]) {
    if(top+height>48)continue;
    const layout=normalizePopupLayout({shape,top_inset:top+height,camera_width:112,camera_height:height,camera_top:top});
    assert.equal(cameraContentTop(layout),top+height);
  }
  assert.equal(cameraContentTop(normalizePopupLayout({shape:"capsule",top_inset:32,camera_width:112,camera_height:24,camera_top:8})),32);
  assert.equal(cameraContentTop(normalizePopupLayout({shape:"notch",top_inset:40,camera_width:185,camera_height:32})),40);
});
