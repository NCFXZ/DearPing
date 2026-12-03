export type SvgCompanionId = "xiaobai" | "xiaojinmao";
export type SvgCompanionActivity = "idle" | "received";
export const SVG_COMPANION_FPS = 60;
export const SVG_COMPANION_CLIPS = {
  xiaobai: { idle: { frames: 142, mirrored: false }, received: { frames: 182, mirrored: true } },
  xiaojinmao: { idle: { frames: 124, mirrored: true }, received: { frames: 168, mirrored: false } },
} as const;

export function isSvgCompanionId(id: string | null | undefined): id is SvgCompanionId {
  return id === "xiaobai" || id === "xiaojinmao";
}

export function svgCompanionFrameAt(id: SvgCompanionId, activity: SvgCompanionActivity, seconds: number): number {
  const elapsed = Number.isFinite(seconds) ? Math.max(0, seconds) : 0;
  return Math.floor(elapsed * SVG_COMPANION_FPS + 1e-7) % SVG_COMPANION_CLIPS[id][activity].frames;
}

/** Preserve vector paths, the tight avatar viewport, and the baked mirror. */
export function svgCompanionInspectionFrames(source: string): string[] {
  const mirrored = /<svg\b[^>]*\bdata-mirrored="true"/.test(source);
  const viewBox = source.match(/<svg\b[^>]*\bviewBox="([^"]+)"/)?.[1] ?? "0 0 640 580";
  const frames: string[] = [];
  for (const match of source.matchAll(/<g\b[^>]*\bdata-frame="(\d+)"[^>]*>([\s\S]*?)<\/g>/g)) {
    const paths = match[2].replace(/<animate\b[^>]*\/>/g, "");
    frames[Number(match[1])] = `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="640" viewBox="${viewBox}">${mirrored ? '<g transform="translate(640 0) scale(-1 1)">' : ""}${paths}${mirrored ? "</g>" : ""}</svg>`;
  }
  return frames;
}
