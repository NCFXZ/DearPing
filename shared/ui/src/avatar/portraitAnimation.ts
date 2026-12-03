import type { PortraitMotion } from "./portraitTokens";

export const PORTRAIT_FPS = 60;
export const PORTRAIT_ATLAS = { frameSize: 320, columns: 6, rows: 3, frameCount: 17 } as const;
export const PORTRAIT_CLIPS = { blink: { start: 0, count: 17 } } as const;
export interface PortraitFrame {
  frame: number; action: "idle" | "blink";
  breath: number; headX: number; headY: number; headRoll: number; bodyScaleX: number; bodyScaleY: number;
}
const ease = (p: number) => p * p * (3 - 2 * p);

/** Idle only: independently phased breathing, small posture adjustments and natural blinks. */
export class PortraitAnimator {
  private now = 0;
  private blinkAt: number;
  private reduced: boolean;
  private random: () => number;
  private phase: number;
  private pace: number;
  private motion: PortraitMotion;

  constructor(options: { motion: PortraitMotion; seed?: number; reducedMotion?: boolean; random?: () => number }) {
    this.motion = options.motion; this.reduced = !!options.reducedMotion; this.random = options.random ?? Math.random;
    const seed = options.seed ?? this.random();
    this.phase = seed * (this.motion.inhale + this.motion.exhale);
    this.pace = 0.94 + seed * 0.12;
    this.blinkAt = this.motion.blinkMin * (0.6 + this.random() * 0.8);
  }
  setReducedMotion(value: boolean): void { this.reduced = value; }
  private breathAt(seconds: number): number {
    const inhale = this.motion.inhale * this.pace, exhale = this.motion.exhale * this.pace, period = inhale + exhale;
    const t = ((seconds + this.phase) % period + period) % period;
    return (t < inhale ? ease(t / inhale) : 1 - ease((t - inhale) / exhale)) - 0.5;
  }
  sampleAt(seconds: number): PortraitFrame {
    this.now = Math.max(this.now, Number.isFinite(seconds) ? seconds : this.now);
    if (this.reduced) return { frame: 0, action: "idle", breath: 0, headX: 0, headY: 0, headRoll: 0, bodyScaleX: 1, bodyScaleY: 1 };
    const m = this.motion, breath = this.breathAt(this.now), headBreath = this.breathAt(this.now - m.headLag);
    const state: PortraitFrame = {
      frame: 0, action: "idle", breath,
      headX: Math.sin(this.now * Math.PI * 2 / m.driftPeriod + this.phase) * m.breathLift * 0.16,
      headY: -headBreath * m.breathLift,
      headRoll: (Math.sin(this.now * Math.PI * 2 / m.swayPeriod + this.phase) * 0.7 + Math.sin(this.now * Math.PI * 2 / m.swaySecondary + this.phase * 2) * 0.3) * m.headSway,
      bodyScaleX: 1 + breath * m.chestExpand, bodyScaleY: 1 + breath * m.chestRise,
    };
    if (this.now >= this.blinkAt) {
      const sequence = [0, 3, 6, 8, 8, 9, 10, 11, 12, 13, 14, 15, 16, 16, 16, 0];
      const tick = Math.floor((this.now - this.blinkAt) * PORTRAIT_FPS + 1e-6);
      if (tick < sequence.length) { state.frame = sequence[tick]; state.action = "blink"; }
      else this.blinkAt = this.now + m.blinkMin + this.random() * (m.blinkMax - m.blinkMin);
    }
    return state;
  }
}

export function portraitSeed(id: string): number {
  let hash = 2166136261;
  for (const c of id) hash = Math.imul(hash ^ c.charCodeAt(0), 16777619);
  return (hash >>> 0) / 4294967296;
}
/** Deterministic sampling lets the development timeline scrub in either direction. */
export function inspectPortraitAt(seconds: number, motion: PortraitMotion, seed: number): PortraitFrame {
  let value = Math.floor(seed * 4294967295);
  const random = () => { value = Math.imul(1664525, value) + 1013904223 | 0; return (value >>> 0) / 4294967296; };
  const animator = new PortraitAnimator({ motion, seed, random });
  let frame = animator.sampleAt(0);
  for (let i = 1; i <= Math.round(Math.max(0, seconds) * PORTRAIT_FPS); i++) frame = animator.sampleAt(i / PORTRAIT_FPS);
  return frame;
}
