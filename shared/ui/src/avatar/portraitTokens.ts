/** CSS :root is the source of animation durations and amplitudes (UI spec §10.7). */
export interface PortraitMotion {
  inhale: number; exhale: number; headLag: number;
  breathLift: number; chestExpand: number; chestRise: number; rigidBreathScale: number; headSway: number;
  blinkMin: number; blinkMax: number;
  driftPeriod: number; swayPeriod: number; swaySecondary: number;
}
export function readPortraitMotion(style: { getPropertyValue(name: string): string }): PortraitMotion {
  const token = (name: string, unit: string, divisor = 1) => {
    const value = style.getPropertyValue(`--portrait-${name}`).trim();
    if (!value.endsWith(unit) || !Number.isFinite(parseFloat(value))) throw new Error(`Missing portrait token: ${name}`);
    return parseFloat(value) / divisor;
  };
  return {
    inhale: token("inhale", "ms", 1000), exhale: token("exhale", "ms", 1000), headLag: token("head-lag", "ms", 1000),
    breathLift: token("breath-lift", "%", 100), chestExpand: token("chest-expand", "%", 100), chestRise: token("chest-rise", "%", 100),
    rigidBreathScale: token("rigid-breath-scale", "%", 100),
    headSway: token("head-sway", "deg"), blinkMin: token("blink-min", "ms", 1000), blinkMax: token("blink-max", "ms", 1000),
    driftPeriod: token("drift-period", "ms", 1000), swayPeriod: token("sway-period", "ms", 1000), swaySecondary: token("sway-secondary", "ms", 1000),
  };
}
