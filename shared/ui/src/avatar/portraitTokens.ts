/** CSS :root is the source of animation durations and amplitudes (UI spec §10.7). */
export interface PortraitMotion {
  inhale: number; exhale: number; headLag: number;
  breathLift: number; chestExpand: number; chestRise: number; rigidBreathScale: number; headSway: number;
  blinkMin: number; blinkMax: number;
  driftPeriod: number; swayPeriod: number; swaySecondary: number;
}
export function readPortraitMotion(style: { getPropertyValue(name: string): string }): PortraitMotion {
  // Production CSS optimization may serialize 1800ms as 1.8s. Both are CSS <time> values.
  const duration = (name: string) => {
    const value = style.getPropertyValue(`--portrait-${name}`).trim();
    const match = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(ms|s)$/i.exec(value);
    if (!match || !Number.isFinite(Number(match[1]))) throw new Error(`Missing portrait token: ${name}`);
    return Number(match[1]) / (match[2].toLowerCase() === "ms" ? 1000 : 1);
  };
  const token = (name: string, unit: string, divisor = 1) => {
    const value = style.getPropertyValue(`--portrait-${name}`).trim();
    if (!value.endsWith(unit) || !Number.isFinite(parseFloat(value))) throw new Error(`Missing portrait token: ${name}`);
    return parseFloat(value) / divisor;
  };
  return {
    inhale: duration("inhale"), exhale: duration("exhale"), headLag: duration("head-lag"),
    breathLift: token("breath-lift", "%", 100), chestExpand: token("chest-expand", "%", 100), chestRise: token("chest-rise", "%", 100),
    rigidBreathScale: token("rigid-breath-scale", "%", 100),
    headSway: token("head-sway", "deg"), blinkMin: duration("blink-min"), blinkMax: duration("blink-max"),
    driftPeriod: duration("drift-period"), swayPeriod: duration("sway-period"), swaySecondary: duration("sway-secondary"),
  };
}
