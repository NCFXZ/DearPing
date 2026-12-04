import test from "node:test";
import assert from "node:assert/strict";
import { accentContrast, accentLuminance, accentRgbCss, createAccentPalette } from "../src/utils/accentPalette.ts";

const foreground = palette => palette.text === "#FFFFFF" ? [255, 255, 255] : [29, 29, 31];
const interpolate = (start, end, t) => start.map((value, index) => value + (end[index] - value) * t);

test("contrast uses the WCAG 2.2 sRGB formula and exact threshold values", () => {
  assert.equal(accentLuminance([0, 0, 0]), 0);
  assert.equal(accentLuminance([255, 255, 255]), 1);
  assert.equal(accentContrast([0, 0, 0], [255, 255, 255]), 21);
  assert.equal(accentContrast([255, 255, 255], [0, 0, 0]), 21);
  assert.equal(accentContrast([48, 48, 48], [48, 48, 48]), 1);
  assert.ok(Math.abs(accentLuminance([10, 10, 10]) - 10 / 255 / 12.92) < 1e-12);
});

test("middle blues and purples keep white text while preserving the raw system accent", () => {
  for (const theme of ["light", "dark"]) for (const hex of ["#007AFF", "#0A84FF", "#409CFF", "#5856D6", "#BF5AF2"]) {
    const palette = createAccentPalette(hex, theme);
    assert.equal(palette.text, "#FFFFFF", `${theme} ${hex}`);
    assert.equal(accentRgbCss(palette.accent), `rgb(${[1, 3, 5].map(index => Number.parseInt(hex.slice(index, index + 2), 16)).join(" ")})`);
    assert.ok(palette.fill.every((channel, index) => channel <= palette.accent[index]));
  }
});

test("light yellows and greens use dark text without unnecessarily changing their fill", () => {
  for (const theme of ["light", "dark"]) for (const hex of ["#FFD60A", "#FFCC00", "#34C759", "#30D158", "#B5E61D", "#FFFFFF"]) {
    const palette = createAccentPalette(hex, theme);
    assert.equal(palette.text, "#1D1D1F", `${theme} ${hex}`);
    assert.deepEqual(palette.fill, palette.accent);
  }
});

test("every palette meets 4.5:1 on gradient endpoints, hover and all intermediate gradient colors", () => {
  // Include near the preference boundary, extremes and a broad RGB grid: output
  // channel quantization must not turn a nominal pass into a ratio below 4.5.
  const inputs = ["#007AFF", "#0A84FF", "#409CFF", "#999999", "#9A9A9A", "#A0A0A0", "#000000", "#FFFFFF"];
  for (const red of [0, 51, 102, 153, 204, 255]) for (const green of [0, 51, 102, 153, 204, 255]) for (const blue of [0, 51, 102, 153, 204, 255]) {
    inputs.push(`#${[red, green, blue].map(channel => channel.toString(16).padStart(2, "0")).join("")}`);
  }
  for (const theme of ["light", "dark"]) for (const hex of inputs) {
    const palette = createAccentPalette(hex, theme), text = foreground(palette);
    for (const background of [palette.fill, palette.gradient, palette.hover]) {
      assert.ok(accentContrast(text, background) >= 4.5, `${theme} ${hex} ${background}`);
      assert.ok(background.every(channel => Number.isInteger(channel) && channel >= 0 && channel <= 255));
    }
    for (let step = 0; step <= 20; step++) {
      assert.ok(accentContrast(text, interpolate(palette.fill, palette.gradient, step / 20)) >= 4.5, `${theme} ${hex} gradient ${step}`);
      assert.ok(accentContrast(text, interpolate(palette.fill, palette.hover, step / 20)) >= 4.5, `${theme} ${hex} hover ${step}`);
    }
  }
});

test("invalid accent values fall back cleanly while supported native hex formatting is accepted", () => {
  for (const value of [null, undefined, 42, {}, "", "#123", "#00000000", "#GGGGGG", "blue", "rgb(0 122 255)"]) {
    assert.equal(createAccentPalette(value, "light"), null);
  }
  assert.deepEqual(createAccentPalette("  00aAFF  ", "dark").accent, [0, 170, 255]);
});
