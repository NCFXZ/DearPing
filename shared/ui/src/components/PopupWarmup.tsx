import { useLayoutEffect, useState, type CSSProperties } from "react";
import { referenceSmoothProgress, type MacPopupFrames } from "../utils/macPopupMotion";
import { buildReferenceNotchPath } from "../utils/notchShape";
import { AvatarFigure } from "./AvatarFigure";
import { IconCheck, IconClock } from "./Icons";

interface Props {
  width: number;
  height: number;
  frames: MacPopupFrames;
  metrics: { scale: number; homeBlur: number; headerBlur: number };
  finish: () => void;
}

// Exercise the same clip, shadow and filtered content passes as a live popup.
// Mask the final composite: opacity:0 would let the compositor skip the work.
// No notification, input region, playback state or user content is involved.
const steps = 19;

export function PopupWarmup({ width, height, frames, metrics, finish }: Props) {
  const [index, setIndex] = useState(0);
  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => {
      if (index === steps * 2) finish();
      else setIndex(index + 1);
    });
    return () => cancelAnimationFrame(frame);
  }, [index, finish]);

  const t = index <= steps ? referenceSmoothProgress(index + 1, steps)
    : 1 - referenceSmoothProgress(index - steps, steps);
  const f = frames.open;
  const path = buildReferenceNotchPath(width / 2, f.width * t, f.height * t, f.topRadius * t, f.bottomRadius * t, f.top);
  return <div data-popup-warmup="" aria-hidden="true"
    style={{ position: "absolute", inset: 0, pointerEvents: "none", maskImage: "linear-gradient(transparent, transparent)" }}>
    <svg className="dp-island-svg-shell" width={width} height={height}
      style={{ opacity: 1, filter: "var(--island-hover-shadow)", "--island-shadow-progress": t } as CSSProperties}>
      <defs><clipPath id="dpWarmClip"><path d={path} /></clipPath></defs>
      <path d={path} fill="var(--island-camera-fill)" />
    </svg>
    <div className="dp-island-content-mask" style={{ width, height, clipPath: "url(#dpWarmClip)" }}>
      <div className="dp-island-inner" style={{ width: frames.open.width, left: frames.open.left,
        opacity: t, transformOrigin: "center top", transform: t === 1 ? "none" : `scale(${metrics.scale + (1 - metrics.scale) * t})` }}>
        <div className="dp-island-mac-home" style={{ opacity: t,
          transform: index < steps && t < 1 ? `translateY(${-100 * (1 - t)}%)` : "none",
          "--mac-home-blur": `${(metrics.homeBlur * (1 - t)).toFixed(2)}px`,
          "--mac-header-blur": `${(metrics.headerBlur * (1 - t)).toFixed(2)}px` } as CSSProperties}>
          <div className="dp-island-main-row">
            <div className="dp-island-avatar"><div className="dp-island-figure">
              <AvatarFigure presetId="girl_warm" />
            </div></div>
            <div className="dp-island-body">
              <div className="dp-island-text-group">
                <div className="dp-island-header-row"><span className="dp-island-header-sender">Aa</span></div>
                <div className="dp-island-message-scroll"><div className="dp-island-message">心念</div></div>
              </div>
              <div className="dp-island-actions">
                <div className="dp-island-split"><span className="dp-island-btn snooze"><IconClock size={14} />10</span></div>
                <span className="dp-island-btn ack"><IconCheck size={14} />Aa</span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>;
}
