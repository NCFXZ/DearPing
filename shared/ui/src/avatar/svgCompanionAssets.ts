import type { SvgCompanionActivity, SvgCompanionId } from "./svgCompanionAnimation";
import manifest from "../assets/avatars/svg-companions/manifest.json";

const assets = import.meta.glob<string>("../assets/avatars/svg-companions/*.svg", { eager: true, query: "?url", import: "default" });
export function svgCompanionAssets(id: SvgCompanionId, activity: SvgCompanionActivity) {
  const base = `../assets/avatars/svg-companions/${id}-${activity}`;
  const revision = manifest.clips.find(clip => clip.id === id && clip.state === activity)?.sha256.slice(0, 12) ?? String(manifest.version);
  const versioned = (url: string) => `${url}${url.includes("?") ? "&" : "?"}v=${revision}`;
  return { animated: versioned(assets[`${base}.svg`]), still: versioned(assets[`${base}-still.svg`]) };
}
