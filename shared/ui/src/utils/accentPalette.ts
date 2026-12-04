export type AccentRgb = [number, number, number];
export type AccentTheme = "light" | "dark";
export interface AccentPalette {
  accent: AccentRgb;
  fill: AccentRgb;
  gradient: AccentRgb;
  hover: AccentRgb;
  text: "#FFFFFF" | "#1D1D1F";
}

const WHITE: AccentRgb = [255, 255, 255];
const BLACK: AccentRgb = [0, 0, 0];
const DARK_TEXT: AccentRgb = [29, 29, 31];
const MIN_TEXT_CONTRAST = 4.5;

/** WCAG 2.2 sRGB relative luminance, including its current 0.04045 threshold.
 * https://www.w3.org/WAI/WCAG22/Understanding/relative-luminance.html */
export function accentLuminance(rgb: AccentRgb): number {
  const linear = rgb.map(channel => {
    const s = channel / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
}

export function accentContrast(first: AccentRgb, second: AccentRgb): number {
  const a = accentLuminance(first), b = accentLuminance(second);
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

function parseAccent(hex: string | null | undefined): AccentRgb | null {
  if (typeof hex !== "string") return null;
  const match = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!match) return null;
  const value = Number.parseInt(match[1], 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

function mix(first: AccentRgb, second: AccentRgb, amount: number): AccentRgb {
  return first.map((channel, index) => Math.round(channel + (second[index] - channel) * amount)) as AccentRgb;
}

/** Raw system accents remain available for links. Filled controls use this
 * separate, opaque palette, with one foreground across resting/gradient/hover.
 * White is preferred on middle/dark accents; black is reserved for clearly light
 * accents instead of choosing it for a marginally higher contrast on blue.
 * The preference is a design choice; the 4.5:1 floor is checked independently.
 */
export function createAccentPalette(hex: string | null | undefined, theme: AccentTheme): AccentPalette | null {
  const accent = parseAccent(hex);
  if (!accent) return null;
  const darkText = accentLuminance(accent) >= 0.34;
  const foreground = darkText ? DARK_TEXT : WHITE;
  const colors = (fill: AccentRgb) => ({ fill, gradient: mix(fill, WHITE, 0.04),
    hover: theme === "dark" ? mix(fill, WHITE, 0.06) : mix(fill, BLACK, 0.08) });
  const readable = (palette: ReturnType<typeof colors>) => [palette.fill, palette.gradient, palette.hover]
    .every(background => accentContrast(foreground, background) >= MIN_TEXT_CONTRAST);

  let palette = colors(accent);
  if (!readable(palette)) {
    // All states vary monotonically toward this endpoint, so binary search finds
    // the least adjustment. Validate rounded 8-bit output, not an ideal float.
    const endpoint = darkText ? WHITE : BLACK;
    let low = 0, high = 1;
    for (let step = 0; step < 24; step++) {
      const amount = (low + high) / 2;
      if (readable(colors(mix(accent, endpoint, amount)))) high = amount;
      else low = amount;
    }
    palette = colors(mix(accent, endpoint, high));
  }
  return { accent, ...palette, text: darkText ? "#1D1D1F" : "#FFFFFF" };
}

export function accentRgbCss(rgb: AccentRgb): string {
  return `rgb(${rgb.join(" ")})`;
}
