import test from "node:test";
import assert from "node:assert/strict";
import { createPopupInputRegionSender, popupInputRegionFor } from "../src/utils/popupInputRegion.ts";

const tick = () => new Promise(resolve => setImmediate(resolve));
const frame = (width = 398) => ({ left: 61, top: 0, width, height: 136, topRadius: 19, bottomRadius: 24 });
const region = (width = 398) => popupInputRegionFor(frame(width), false, null, true);
const empty = { frame: null, menu: null };

test("popup input geometry keeps the camera outline and an outside menu union without DOM reads", () => {
  const menu = { left: 320, top: 100, width: 120, height: 150 };
  assert.deepEqual(popupInputRegionFor(frame(), false, menu, true), {
    frame: { left: 61, top: 0, width: 398, height: 136, top_radius: 19, bottom_radius: 24, rounded: false }, menu,
  });
  assert.equal(popupInputRegionFor(frame(), true, null, true).frame.rounded, true);
  assert.deepEqual(popupInputRegionFor(frame(), false, menu, false), empty);
  assert.deepEqual(popupInputRegionFor({ ...frame(), width: NaN }, false, menu, true), { frame: null, menu });
  assert.deepEqual(popupInputRegionFor(null, false, { ...menu, width: 0 }, true), empty);
});

test("animation frames coalesce to the latest region while one command is in flight", async () => {
  const calls = [], releases = [];
  const sender = createPopupInputRegionSender(value => { calls.push(value); return new Promise(resolve => releases.push(resolve)); });
  sender.publish(region(200));await tick();
  for (let width = 201; width <= 398; width++) sender.publish(region(width));
  await tick();assert.deepEqual(calls, [region(200)]);
  releases.shift()();await tick();assert.deepEqual(calls, [region(200), region(398)]);
  releases.shift()();await tick();sender.publish(region(398));await tick();assert.equal(calls.length, 2);
});

test("a late old completion must clear before a new payload can publish its latest frame", async () => {
  const calls = [], releases = [];
  const sender = createPopupInputRegionSender(value => { calls.push(value); return new Promise(resolve => releases.push(resolve)); });
  sender.publish(region(200));await tick();
  sender.publish(region(250));sender.clear();sender.publish(region(300));sender.publish(region(398));
  releases.shift()();await tick();assert.deepEqual(calls, [region(200), empty]);
  releases.shift()();await tick();assert.deepEqual(calls, [region(200), empty, region(398)]);
  releases.shift()();await tick();
});

test("hidden or unmounted notifications discard pending frames and menus after late completion", async () => {
  const calls = [];let release;
  const sender = createPopupInputRegionSender(value => { calls.push(value); return calls.length === 1 ? new Promise(resolve => { release = resolve; }) : Promise.resolve(); });
  const withMenu = popupInputRegionFor(frame(), false, { left: 320, top: 100, width: 120, height: 150 }, true);
  sender.publish(withMenu);await tick();sender.publish(region(390));sender.clear();sender.clear();
  release();await tick();assert.deepEqual(calls, [withMenu, empty]);await tick();assert.equal(calls.length, 2);
});

test("a remount or equal-sized new payload still crosses a clear barrier before reusing its geometry", async () => {
  const calls = [], sender = createPopupInputRegionSender(async value => { calls.push(value); });
  sender.publish(region());await tick();
  sender.clear();sender.publish(region());await tick();
  assert.deepEqual(calls, [region(), empty, region()]);
});

test("menu updates survive frame deduplication, and a failed command cannot poison later clears", async () => {
  const calls = [];
  const sender = createPopupInputRegionSender(async value => { calls.push(value); if (calls.length === 1) throw new Error("bridge failure"); });
  sender.publish(region());await tick();sender.publish(region());await tick();
  const menu = { left: 320, top: 100, width: 120, height: 150 };
  sender.publish(popupInputRegionFor(frame(), false, menu, true));await tick();sender.publish(region());await tick();sender.clear();await tick();
  assert.deepEqual(calls, [region(), region(), popupInputRegionFor(frame(), false, menu, true), region(), empty]);
});

test("queued geometry is immutable even if a caller mutates its original objects", async () => {
  const calls = [], value = region();
  const sender = createPopupInputRegionSender(async next => { calls.push(next); });
  sender.publish(value);value.frame.width = 1;await tick();assert.deepEqual(calls, [region()]);
});
