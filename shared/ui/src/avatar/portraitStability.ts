export interface PortraitEyeMask { x: number; y: number; rx: number; ry: number }
export interface PortraitStabilityProfile {
  eyes: readonly PortraitEyeMask[];
  /** Source sampling offsets, measured against frame zero using facial anchors. */
  sourceOffsets: readonly (readonly [number, number])[];
}

/** Pixel coordinates in the 320px source frame; these are asset registration data. */
const profiles: Readonly<Record<string, PortraitStabilityProfile>> = {
  girl_glasses: {
    eyes: [{ x: 141, y: 122, rx: 17, ry: 10 }, { x: 194, y: 122, rx: 17, ry: 10 }],
    sourceOffsets: [[0, 0], [-3, 0], [-4, 0], [0, -0.25], [-2.75, -0.25], [-3.75, -0.25], [0, 0.25], [-2.75, 0], [-3.5, 0.25]],
  },
  girl_long: {
    eyes: [{ x: 145.5, y: 119, rx: 18.5, ry: 12 }, { x: 194, y: 119, rx: 18.5, ry: 12 }],
    sourceOffsets: [[0, 0], [-1.5, 0.25], [-2.75, 0.25], [0.25, 0.5], [-1.75, 0.5], [-2.5, 0.75], [0.25, 0.75], [-1.75, 0.75], [-2.75, 0.75]],
  },
};
export function portraitStability(id: string): PortraitStabilityProfile | undefined { return profiles[id]; }
