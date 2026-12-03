import React from "react";
import { AVATAR_IMAGES, resolvePresetId } from "../avatar/config";
import { customAvatarSource } from "../avatar/customAvatar";
import { isSvgCompanionId } from "../avatar/svgCompanionAnimation";
import type { Messages } from "../i18n";
import { AvatarFigure } from "./AvatarFigure";

export function avatarDisplayName(id: string, t: Messages, customAvatarUrl?: string | null): string { return customAvatarSource(customAvatarUrl) ? t.avatarEditor.customAvatar : t.avatarLabels[resolvePresetId(id)] ?? t.avatarLabels.girl_warm; }
interface CharacterAvatarProps { avatarId: string; customAvatarUrl?: string | null; size?: number; animated?: boolean; seamless?: boolean }
export const CharacterAvatar: React.FC<CharacterAvatarProps> = ({ avatarId, customAvatarUrl, size = 76, animated = false, seamless = false }) => {
  const presetId = resolvePresetId(avatarId);
  const custom = customAvatarSource(customAvatarUrl);
  return <div className={`dp-avatar-wrap ${seamless ? "dp-avatar-seamless-frame" : "dp-avatar-frame"}`} style={{ width: size, height: size }}>
    {animated ? <AvatarFigure presetId={presetId} customAvatarUrl={custom} /> : <img src={custom ?? AVATAR_IMAGES[presetId]} alt="" className={`dp-portrait-img${!custom && isSvgCompanionId(presetId) ? " dp-companion-img" : ""}`} draggable={false} onError={e => { e.currentTarget.src = AVATAR_IMAGES[presetId]; }} />}
  </div>;
};
