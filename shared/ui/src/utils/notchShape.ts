// Adapted from DynamicNotchKit NotchShape.swift, copyright (c) 2025 Kai Azim (MIT).
// Upstream commit cd0b3e52d537db115ad3a9d89601f20e0bee8d27; see THIRD_PARTY_NOTICES.md.
// Width denotes the unchanged visible content width; concave ears extend outside it.
export function buildReferenceNotchPath(
  centerX: number, width: number, height: number, topRadius: number, bottomRadius: number, y = 0,
): string {
  if (width <= 2 || height <= 0.5) return "";
  const topWanted = Math.max(0, topRadius), bottomWanted = Math.max(0, bottomRadius);
  const scale = Math.min(1, height / Math.max(1, topWanted + bottomWanted));
  const top = Math.min(width / 2, topWanted * scale);
  const bottom = Math.min(width / 2, bottomWanted * scale);
  const left = centerX - width / 2, right = centerX + width / 2;
  const f = (value: number) => value.toFixed(2);
  const fy = y === 0 ? "0" : f(y);
  return `M ${f(left - top)} ${fy} Q ${f(left)} ${fy} ${f(left)} ${f(y + top)} `
    + `L ${f(left)} ${f(y + height - bottom)} Q ${f(left)} ${f(y + height)} ${f(left + bottom)} ${f(y + height)} `
    + `L ${f(right - bottom)} ${f(y + height)} Q ${f(right)} ${f(y + height)} ${f(right)} ${f(y + height - bottom)} `
    + `L ${f(right)} ${f(y + top)} Q ${f(right)} ${fy} ${f(right + top)} ${fy} Z`;
}
