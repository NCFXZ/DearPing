import test from "node:test";
import assert from "node:assert/strict";
import { scrollFadeFor, scrollFadeStrengthFor } from "../src/utils/scrollFade.ts";

test("both scroll edges acquire their fade continuously rather than switching at one pixel", () => {
  const sample = scrollTop => scrollFadeStrengthFor({ scrollTop, scrollHeight: 900, clientHeight: 400 }, 16);
  assert.deepEqual(sample(0), { top: 0, bottom: 1 });
  assert.deepEqual(sample(1), { top: 0, bottom: 1 });
  assert.ok(sample(1.001).top > 0 && sample(1.001).top < .001);
  assert.ok(sample(8).top > 0 && sample(8).top < 1);
  assert.deepEqual(sample(16), { top: 1, bottom: 1 });
  let previous = sample(0);
  for (let top = .25; top <= 500; top += .25) {
    const current = sample(top);
    assert.ok(current.top >= previous.top && current.bottom <= previous.bottom);
    assert.ok(Math.abs(current.top - previous.top) <= .25 / 15 + 1e-12);
    assert.ok(Math.abs(current.bottom - previous.bottom) <= .25 / 15 + 1e-12);
    previous = current;
  }
  assert.deepEqual(sample(500), { top: 1, bottom: 0 });
  assert.deepEqual(sample(-42), { top: 0, bottom: 1 });
  assert.deepEqual(sample(560), { top: 1, bottom: 0 });
});

test("fade strength leaves fitting, fractional, hidden and invalid scroll bounds clear", () => {
  const base = { scrollTop: 0, scrollHeight: 400, clientHeight: 400 };
  for (const scrollHeight of [0, 400, 400.8, 401]) {
    assert.deepEqual(scrollFadeStrengthFor({ ...base, scrollHeight }, 16), { top: 0, bottom: 0 });
  }
  for (const key of Object.keys(base)) for (const value of [NaN, Infinity, -Infinity]) {
    assert.deepEqual(scrollFadeStrengthFor({ ...base, [key]: value }, 16), { top: 0, bottom: 0 });
  }
  for (const length of [0, -1, NaN, Infinity]) {
    assert.deepEqual(scrollFadeStrengthFor({ ...base, scrollHeight: 900 }, length), { top: 0, bottom: 0 });
  }
  assert.deepEqual(scrollFadeStrengthFor({ ...base, scrollHeight: 900, clientHeight: 0 }, 16), { top: 0, bottom: 0 });
});

test("widened main-window masks use the complete twenty-four-pixel range on both ends", () => {
  const sample = scrollTop => scrollFadeStrengthFor({ scrollTop, scrollHeight: 900, clientHeight: 400 }, 24);
  assert.deepEqual(sample(0), { top: 0, bottom: 1 });
  assert.ok(sample(16).top > 0 && sample(16).top < 1);
  assert.deepEqual(sample(24), { top: 1, bottom: 1 });
  assert.ok(sample(484).bottom > 0 && sample(484).bottom < 1);
  assert.deepEqual(sample(500), { top: 1, bottom: 0 });
});

test("a very short viewport limits each fade to half its height without crossing stops", () => {
  const sample = scrollTop => scrollFadeStrengthFor({ scrollTop, scrollHeight: 900, clientHeight: 32 }, 24);
  assert.deepEqual(sample(0), { top: 0, bottom: 1 });
  assert.ok(sample(8).top > 0 && sample(8).top < 1);
  assert.deepEqual(sample(16), { top: 1, bottom: 1 });
  assert.deepEqual(sample(868), { top: 1, bottom: 0 });
});

test("a scroll box fades only the edges that hide actual content", () => {
  const sample = scrollTop => scrollFadeFor({ scrollTop, scrollHeight: 900, clientHeight: 400 });
  assert.equal(sample(0), "bottom");
  assert.equal(sample(200), "both");
  assert.equal(sample(500), "top");
});

test("fitting or hidden content never masks either endpoint", () => {
  for (const scrollHeight of [0, 250, 400, 400.8, 401]) {
    assert.equal(scrollFadeFor({ scrollTop: 0, scrollHeight, clientHeight: 400 }), "none");
  }
  assert.equal(scrollFadeFor({ scrollTop: 0, scrollHeight: 900, clientHeight: 0 }), "none");
});

test("fractional endpoints remain visible despite rounded browser metrics", () => {
  assert.equal(scrollFadeFor({ scrollTop: .6, scrollHeight: 901, clientHeight: 400 }), "bottom");
  assert.equal(scrollFadeFor({ scrollTop: 500.4, scrollHeight: 901, clientHeight: 400 }), "top");
});

test("Safari elastic overscroll cannot hide the edge the user has reached", () => {
  assert.equal(scrollFadeFor({ scrollTop: -42, scrollHeight: 900, clientHeight: 400 }), "bottom");
  assert.equal(scrollFadeFor({ scrollTop: 560, scrollHeight: 900, clientHeight: 400 }), "top");
});

test("content additions and viewport resizes produce fresh fade decisions", () => {
  const geometry = { scrollTop: 0, scrollHeight: 300, clientHeight: 400 };
  assert.equal(scrollFadeFor(geometry), "none");
  geometry.scrollHeight = 600;
  assert.equal(scrollFadeFor(geometry), "bottom");
  geometry.scrollTop = 200;
  assert.equal(scrollFadeFor(geometry), "top");
  geometry.clientHeight = 600;
  assert.equal(scrollFadeFor(geometry), "none");
});

test("invalid layout metrics fail open without hiding content", () => {
  for (const field of ["scrollTop", "scrollHeight", "clientHeight"]) for (const value of [NaN, Infinity, -Infinity]) {
    assert.equal(scrollFadeFor({ scrollTop: 10, scrollHeight: 900, clientHeight: 400, [field]: value }), "none");
  }
});
