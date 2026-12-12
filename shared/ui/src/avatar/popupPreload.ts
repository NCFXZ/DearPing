import type { Contact } from "../types";
import { isContactPaired } from "../utils/contactState";
import { AVATAR_IMAGES, resolvePresetId, type AvatarPresetId } from "./config";
import { portraitAnimationSheet } from "./animationAssets";
import { isSvgCompanionId } from "./svgCompanionAnimation";
import { svgCompanionAssets } from "./svgCompanionAssets";

// An animated SVG decoded via Image starts its own SMIL clock even while
// detached. Prepare the original vector document without starting playback.
const decoded = new Map<string, HTMLImageElement>();
const companions = new Map<string, SVGSVGElement>();
const MAX_PRESETS = 3;

export function preparedPopupCompanion(url: string) {
  return companions.get(url);
}

export function preparePopupAvatars(contacts: Contact[], autoExpand: boolean, reduced: boolean, busy: () => boolean) {
  const presets = new Set<AvatarPresetId>();
  const urls = new Set<string>();
  const animated = new Set<string>();
  for (const contact of contacts) {
    if (contact.custom_avatar_url || (!contact.is_self && !isContactPaired(contact))) continue;
    const id = resolvePresetId(contact.avatar_id);
    if (presets.has(id)) continue;
    presets.add(id);
    urls.add(AVATAR_IMAGES[id]);
    if (isSvgCompanionId(id)) {
      const received = svgCompanionAssets(id, "received");
      urls.add(received.still);
      if (!reduced) animated.add(autoExpand ? received.animated : svgCompanionAssets(id, "idle").animated);
    } else {
      const sheet = portraitAnimationSheet(id);
      if (!reduced && sheet) urls.add(sheet);
    }
    if (presets.size === MAX_PRESETS) break;
  }
  for (const url of decoded.keys()) if (!urls.has(url)) decoded.delete(url);
  for (const url of companions.keys()) if (!animated.has(url)) companions.delete(url);
  const pending = [...urls, ...animated].filter(url => !decoded.has(url) && !companions.has(url));
  let cancelled = false;
  let idle: number | undefined;
  const schedule = () => {
    if (cancelled || !pending.length) return;
    idle = window.requestIdleCallback(async () => {
      if (cancelled || busy()) return;
      const url = pending.shift()!;
      try {
        if (animated.has(url)) {
          // Only bundled, build-tested companion resources. Never parse user avatars.
          const response = await fetch(url);
          if (!response.ok) throw new Error("Missing avatar");
          const source = await response.text();
          if (cancelled || busy()) return;
          const svg = new DOMParser().parseFromString(source, "image/svg+xml").documentElement;
          if (svg instanceof SVGSVGElement) {
            svg.setAttribute("class", "dp-portrait-img dp-companion-img");
            svg.setAttribute("aria-hidden", "true");
            // Blur belongs to the outer avatar. Don't propagate its two
            // per-frame custom properties through every vector path.
            svg.style.setProperty("--mac-home-blur", "initial");
            svg.style.setProperty("--mac-header-blur", "initial");
            companions.set(url, document.adoptNode(svg));
          }
        } else {
          const image = new Image();
          image.decoding = "async";
          image.src = url;
          await image.decode();
          if (!cancelled) decoded.set(url, image);
        }
      } catch { /* Normal image loading remains available on a cache miss. */ }
      schedule();
    }, { timeout: 500 });
  };
  schedule();
  return () => {
    cancelled = true;
    if (idle !== undefined) window.cancelIdleCallback(idle);
  };
}
