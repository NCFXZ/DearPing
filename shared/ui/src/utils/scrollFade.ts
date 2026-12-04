export type ScrollFade = "none" | "top" | "bottom" | "both";
export interface ScrollGeometry { scrollTop: number; scrollHeight: number; clientHeight: number }
export interface ScrollFadeStrength { top: number; bottom: number }

/** Grow the edge fade over the first fade-length of hidden content. A single
 * fractional scroll pixel must not switch the complete mask on or off. */
export function scrollFadeStrengthFor(geometry: ScrollGeometry, length: number): ScrollFadeStrength {
  const { scrollTop, scrollHeight, clientHeight } = geometry;
  const clear = { top: 0, bottom: 0 };
  if (![scrollTop, scrollHeight, clientHeight, length].every(Number.isFinite)
    || clientHeight <= 0 || length <= 0) return clear;
  const maximum = Math.max(0, scrollHeight - clientHeight);
  if (maximum <= 1) return clear;
  const top = Math.max(0, Math.min(scrollTop, maximum));
  const extent = Math.min(length, clientHeight / 2);
  const strength = (distance: number) => Math.max(0, Math.min(1, (distance - 1) / Math.max(1, extent - 1)));
  return { top: strength(top), bottom: strength(maximum - top) };
}

/** Scroll metrics can differ by a fractional CSS pixel. Clamp Safari's elastic
 * overscroll so a boundary never acquires a fade on the wrong edge. */
export function scrollFadeFor({ scrollTop, scrollHeight, clientHeight }: ScrollGeometry): ScrollFade {
  if (![scrollTop, scrollHeight, clientHeight].every(Number.isFinite) || clientHeight <= 0) return "none";
  const maximum = Math.max(0, scrollHeight - clientHeight);
  if (maximum <= 1) return "none";
  const top = Math.max(0, Math.min(scrollTop, maximum));
  const above = top > 1, below = maximum - top > 1;
  return above ? below ? "both" : "top" : below ? "bottom" : "none";
}
