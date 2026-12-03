import girlWarm from "../assets/avatars/girl_warm.jpg";
import boyBeanie from "../assets/avatars/boy_beanie.jpg";
import boySunny from "../assets/avatars/boy_sunny.jpg";
import girlGlasses from "../assets/avatars/girl_glasses.jpg";
import girlLong from "../assets/avatars/girl_long.jpg";
import girlCurly from "../assets/avatars/girl_curly.jpg";
import boyClean from "../assets/avatars/boy_clean.jpg";
import boyScholar from "../assets/avatars/boy_scholar.jpg";
import familyElder from "../assets/avatars/family_elder.jpg";
import elderGrandpa from "../assets/avatars/elder_grandpa.jpg";
import { svgCompanionAssets } from "./svgCompanionAssets";

/** Ten generated picture characters plus two supplied SVG companions. */
export type AvatarPresetId = "girl_warm" | "boy_beanie" | "boy_sunny" | "girl_glasses" | "girl_long" | "girl_curly" | "boy_clean" | "boy_scholar" | "family_elder" | "elder_grandpa" | "xiaobai" | "xiaojinmao";
export const AVATAR_PRESET_IDS: AvatarPresetId[] = ["girl_warm", "boy_beanie", "boy_sunny", "girl_glasses", "girl_long", "girl_curly", "boy_clean", "boy_scholar", "family_elder", "elder_grandpa", "xiaobai", "xiaojinmao"];
export const AVATAR_IMAGES: Record<AvatarPresetId, string> = {
  girl_warm: girlWarm, boy_beanie: boyBeanie, boy_sunny: boySunny, girl_glasses: girlGlasses,
  girl_long: girlLong, girl_curly: girlCurly, boy_clean: boyClean, boy_scholar: boyScholar,
  family_elder: familyElder, elder_grandpa: elderGrandpa,
  xiaobai: svgCompanionAssets("xiaobai", "idle").still,
  xiaojinmao: svgCompanionAssets("xiaojinmao", "idle").still,
};

const LEGACY_ALIASES: Record<string, AvatarPresetId> = {
  boy_cap: "boy_clean", bestie_star: "girl_curly", girl_braid: "girl_long", woman_chic: "girl_glasses", man_warm: "elder_grandpa",
  shiba_cute: "girl_curly", cat_peach: "girl_warm", boy_pajama: "boy_sunny", boy_specs: "boy_beanie",
  xiaojimao: "xiaojinmao",
};
export function isPresetId(id: string): id is AvatarPresetId { return Object.prototype.hasOwnProperty.call(AVATAR_IMAGES, id); }
function fromBase(base: string | undefined): AvatarPresetId | null {
  if (!base) return null;
  return isPresetId(base) ? base : Object.prototype.hasOwnProperty.call(LEGACY_ALIASES, base) ? LEGACY_ALIASES[base] : null;
}
export function matchPresetId(avatarId: string | null | undefined): AvatarPresetId | null {
  const id = (avatarId ?? "").trim(), direct = fromBase(id);
  if (direct) return direct;
  if (id.startsWith("studio3d:")) return fromBase(id.split(":")[2]);
  if (id.startsWith("memoji:v1:")) {
    if (id.includes(":beanie:")) return "boy_beanie";
    if (id.includes(":cap:")) return "boy_clean";
    if (id.includes(":clip:")) return "girl_curly";
    if (id.includes(":silver:")) return "family_elder";
    if (id.includes(":round:") || id.includes(":square:")) return "girl_glasses";
    return "girl_warm";
  }
  return null;
}
export function resolvePresetId(id: string | null | undefined): AvatarPresetId { return matchPresetId(id) ?? "girl_warm"; }
