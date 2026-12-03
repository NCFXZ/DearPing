/**
 * Exact Apple G3 Continuous Corner (iOS CALayerCornerCurve.continuous / Figma 60% smoothing)
 * path generators for SVG rendering and clip-path masking.
 *
 * Each corner transitions smoothly from zero curvature on the straight edge (G2/G3 continuous)
 * to exact circular curvature (1/r) at the arc junction, eliminating the visible "kink" of
 * standard CSS border-radius.
 */

const DEFAULT_SMOOTHING = 0.6;

interface CornerParams {
  r: number;
  p: number; // total reach along each edge from the corner vertex
  uArc: number; // arc junction distance along entry edge from vertex
  vArc: number; // arc junction distance perpendicular to entry edge
  uCp2: number; // tangent intersection on entry edge (exact C1 + G2)
  uCp1: number; // curvature-matching control point on entry edge
}

function computeG3Corner(
  radius: number,
  maxEdgeA: number,
  maxEdgeB: number,
  smoothing = DEFAULT_SMOOTHING
): CornerParams | null {
  const maxReach = Math.min(maxEdgeA, maxEdgeB);
  if (radius <= 0.25 || maxReach <= 0.5) return null;

  const r = Math.min(radius, maxReach);
  const desiredP = r * (1 + smoothing);
  const p = Math.min(desiredP, maxReach);
  const sEff = Math.max(0, Math.min(smoothing, p / r - 1));

  // Transition angle beta in radians (for s = 0.6, beta = 27 deg, circular arc = 36 deg)
  const beta = (Math.PI / 4) * sEff;

  if (beta < 1e-4) {
    // Degenerates smoothly to a pure quarter-circle when room is tight
    const k = 0.55228475 * r;
    return {
      r,
      p: r,
      uArc: r,
      vArc: 0,
      uCp2: r - k,
      uCp1: r,
    };
  }

  const sinB = Math.sin(beta);
  const cosB = Math.cos(beta);
  const tanB = Math.tan(beta);

  const uArc = r * (1 - sinB);
  const vArc = r * (1 - cosB);

  // Tangent line at circular arc junction hits v = 0 at uCp2
  const uCp2 = uArc + vArc / tanB;

  // Exact G2 curvature-matching distance from uCp2 to uCp1:
  // kappa(1) = (2/3) * (d1 * vArc) / L^3 = 1/r => d1 = 3 * L^3 / (2 * r * vArc)
  const segLen = vArc / sinB;
  const d1 = (1.5 * segLen * segLen * segLen) / (r * vArc);
  const uCp1 = Math.min(p, uCp2 + d1);

  return { r, p, uArc, vArc, uCp2, uCp1 };
}

function f(n: number): string {
  return n.toFixed(2);
}

/**
 * Generates a full 4-corner Apple G3 continuous rounded rectangle SVG path
 * occupying (x, y, width, height).
 */
export function buildG3RoundedRectPath(
  width: number,
  height: number,
  radius: number,
  x = 0,
  y = 0,
  smoothing = DEFAULT_SMOOTHING
): string {
  if (width <= 0 || height <= 0) return "";

  const c = computeG3Corner(radius, width / 2, height / 2, smoothing);
  if (!c) {
    return `M ${f(x)} ${f(y)} H ${f(x + width)} V ${f(y + height)} H ${f(x)} Z`;
  }

  const { r, p, uArc, vArc, uCp2, uCp1 } = c;
  const right = x + width;
  const bottom = y + height;

  // Start on top edge after top-left corner, trace clockwise
  const parts: string[] = [];
  parts.push(`M ${f(x + p)} ${f(y)}`);

  // Top edge -> Top-right G3 corner
  parts.push(`L ${f(right - p)} ${f(y)}`);
  parts.push(
    `C ${f(right - uCp1)} ${f(y)}, ${f(right - uCp2)} ${f(y)}, ${f(
      right - uArc
    )} ${f(y + vArc)}`
  );
  parts.push(`A ${f(r)} ${f(r)} 0 0 1 ${f(right - vArc)} ${f(y + uArc)}`);
  parts.push(
    `C ${f(right)} ${f(y + uCp2)}, ${f(right)} ${f(y + uCp1)}, ${f(
      right
    )} ${f(y + p)}`
  );

  // Right edge -> Bottom-right G3 corner
  parts.push(`L ${f(right)} ${f(bottom - p)}`);
  parts.push(
    `C ${f(right)} ${f(bottom - uCp1)}, ${f(right)} ${f(bottom - uCp2)}, ${f(
      right - vArc
    )} ${f(bottom - uArc)}`
  );
  parts.push(`A ${f(r)} ${f(r)} 0 0 1 ${f(right - uArc)} ${f(bottom - vArc)}`);
  parts.push(
    `C ${f(right - uCp2)} ${f(bottom)}, ${f(right - uCp1)} ${f(bottom)}, ${f(
      right - p
    )} ${f(bottom)}`
  );

  // Bottom edge -> Bottom-left G3 corner
  parts.push(`L ${f(x + p)} ${f(bottom)}`);
  parts.push(
    `C ${f(x + uCp1)} ${f(bottom)}, ${f(x + uCp2)} ${f(bottom)}, ${f(
      x + uArc
    )} ${f(bottom - vArc)}`
  );
  parts.push(`A ${f(r)} ${f(r)} 0 0 1 ${f(x + vArc)} ${f(bottom - uArc)}`);
  parts.push(
    `C ${f(x)} ${f(bottom - uCp2)}, ${f(x)} ${f(bottom - uCp1)}, ${f(x)} ${f(
      bottom - p
    )}`
  );

  // Left edge -> Top-left G3 corner
  parts.push(`L ${f(x)} ${f(y + p)}`);
  parts.push(
    `C ${f(x)} ${f(y + uCp1)}, ${f(x)} ${f(y + uCp2)}, ${f(x + vArc)} ${f(
      y + uArc
    )}`
  );
  parts.push(`A ${f(r)} ${f(r)} 0 0 1 ${f(x + uArc)} ${f(y + vArc)}`);
  parts.push(
    `C ${f(x + uCp2)} ${f(y)}, ${f(x + uCp1)} ${f(y)}, ${f(x + p)} ${f(y)}`
  );

  parts.push("Z");
  return parts.join(" ");
}

/**
 * Generates an Apple Notch / Dynamic Island silhouette anchored flush to y = 0:
 * - Subtle concave inverted-fillet ears at top-left & top-right that flow seamlessly from the top screen bezel
 * - Exact Apple G3 continuous corners at bottom-left & bottom-right
 */
export function buildDynamicIslandPath(
  centerX: number,
  width: number,
  height: number,
  bottomRadius: number,
  earRadius: number,
  smoothing = DEFAULT_SMOOTHING
): string {
  if (width <= 2 || height <= 0.5) return "";

  const left = centerX - width / 2;
  const right = centerX + width / 2;
  const ear = Math.max(0, Math.min(earRadius, height * 0.45, width * 0.14));

  // Available vertical room below top concave ear
  const availH = Math.max(0.5, height - ear);
  const c = computeG3Corner(bottomRadius, width / 2, availH, smoothing);

  const parts: string[] = [];

  // Start at top-left outer ear flush on y = 0
  parts.push(`M ${f(left - ear)} 0`);

  // Top-left smooth concave notch ear curving down into left vertical side
  if (ear > 0.25) {
    parts.push(
      `C ${f(left - ear * 0.36)} 0, ${f(left)} ${f(ear * 0.36)}, ${f(left)} ${f(
        ear
      )}`
    );
  }

  if (c) {
    const { r, p, uArc, vArc, uCp2, uCp1 } = c;

    // Left edge -> Bottom-left Apple G3 corner
    parts.push(`L ${f(left)} ${f(height - p)}`);
    parts.push(
      `C ${f(left)} ${f(height - uCp1)}, ${f(left)} ${f(height - uCp2)}, ${f(
        left + vArc
      )} ${f(height - uArc)}`
    );
    parts.push(`A ${f(r)} ${f(r)} 0 0 0 ${f(left + uArc)} ${f(height - vArc)}`);
    parts.push(
      `C ${f(left + uCp2)} ${f(height)}, ${f(left + uCp1)} ${f(height)}, ${f(
        left + p
      )} ${f(height)}`
    );

    // Bottom edge -> Bottom-right Apple G3 corner
    parts.push(`L ${f(right - p)} ${f(height)}`);
    parts.push(
      `C ${f(right - uCp1)} ${f(height)}, ${f(right - uCp2)} ${f(height)}, ${f(
        right - uArc
      )} ${f(height - vArc)}`
    );
    parts.push(
      `A ${f(r)} ${f(r)} 0 0 0 ${f(right - vArc)} ${f(height - uArc)}`
    );
    parts.push(
      `C ${f(right)} ${f(height - uCp2)}, ${f(right)} ${f(height - uCp1)}, ${f(
        right
      )} ${f(height - p)}`
    );
  } else {
    parts.push(`L ${f(left)} ${f(height)}`);
    parts.push(`L ${f(right)} ${f(height)}`);
  }

  // Right edge -> Top-right smooth concave notch ear curving up to y = 0
  parts.push(`L ${f(right)} ${f(ear)}`);
  if (ear > 0.25) {
    parts.push(
      `C ${f(right)} ${f(ear * 0.36)}, ${f(right + ear * 0.36)} 0, ${f(
        right + ear
      )} 0`
    );
  }

  parts.push("Z");
  return parts.join(" ");
}
