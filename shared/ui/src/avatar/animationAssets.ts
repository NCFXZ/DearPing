import type { AvatarPresetId } from "./config";
import { portraitStability } from "./portraitStability";

const sheets = import.meta.glob<string>("../assets/avatars/animations/*-60fps.jpg", { eager: true, query: "?url", import: "default" });
export function portraitAnimationSheet(id: AvatarPresetId): string | undefined {
  const url = sheets[`../assets/avatars/animations/${id}-60fps.jpg`];
  return url ? `${url}?v=${portraitStability(id) ? "pinned-eye-patches" : "direct-eyelids"}` : undefined;
}
