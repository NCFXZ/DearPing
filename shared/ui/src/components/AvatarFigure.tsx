import { useEffect, useMemo, useRef, useState } from "react";
import { AVATAR_IMAGES, resolvePresetId, type AvatarPresetId } from "../avatar/config";
import { customAvatarSource } from "../avatar/customAvatar";
import { isSvgCompanionId, type SvgCompanionActivity } from "../avatar/svgCompanionAnimation";
import { SvgCompanionFigure } from "./SvgCompanionFigure";
import { portraitAnimationSheet } from "../avatar/animationAssets";
import { PORTRAIT_ATLAS, PORTRAIT_FPS, PortraitAnimator, inspectPortraitAt, portraitSeed, type PortraitFrame } from "../avatar/portraitAnimation";
import { createPortraitPainter } from "../avatar/portraitPainter";
import { readPortraitMotion } from "../avatar/portraitTokens";
import { portraitStability } from "../avatar/portraitStability";

interface AvatarFigureProps { avatarId?: string; presetId?: AvatarPresetId; customAvatarUrl?: string | null; inspection?: { seconds: number; blinkFrame?: number; freezeMotion?: boolean }; activity?: SvgCompanionActivity; active?: boolean; playbackKey?: string }

export function AvatarFigure(props: AvatarFigureProps) {
  const custom = customAvatarSource(props.customAvatarUrl);
  const id = resolvePresetId(props.avatarId ?? props.presetId);
  if (custom) return <div className="dp-avatar-host" data-avatar-id="custom"><img src={custom} className="dp-portrait-img" alt="" draggable={false} onError={e => { e.currentTarget.src = AVATAR_IMAGES[id]; }} /></div>;
  return isSvgCompanionId(id) ? <SvgCompanionFigure id={id} activity={props.activity ?? "idle"} active={props.active} playbackKey={props.playbackKey} /> : <GeneratedAvatarFigure {...props} />;
}

/** Plays generated pictures; head and chest breathe in small, separate 2D buffers. */
function GeneratedAvatarFigure({ avatarId, presetId, inspection, active = true }: AvatarFigureProps) {
  const id = resolvePresetId(avatarId ?? presetId), sheet = portraitAnimationSheet(id);
  const hostRef = useRef<HTMLDivElement>(null), canvasRef = useRef<HTMLCanvasElement>(null);
  const sourceRef = useRef<HTMLImageElement | null>(null);
  const painterRef = useRef<((pose: PortraitFrame) => void) | null>(null);
  const [loaded, setLoaded] = useState<string | null>(null);
  const motion = useMemo(() => readPortraitMotion(getComputedStyle(document.documentElement)), []);
  const animator = useMemo(() => new PortraitAnimator({ motion, seed: portraitSeed(id), reducedMotion: window.matchMedia("(prefers-reduced-motion: reduce)").matches }), [id, motion]);
  const elapsedRef = useRef(0);
  const inspectionPixelsRef = useRef<Uint8ClampedArray | null>(null);
  useEffect(() => { elapsedRef.current = 0; }, [animator]);
  useEffect(() => {
    if (!sheet) return;
    let active = true;
    const image = new Image(); image.decoding = "async";
    image.onload = () => { if (active) { sourceRef.current = image; setLoaded(sheet); } };
    image.src = sheet;
    return () => { active = false; image.onload = null; };
  }, [sheet]);
  const ready = !!sheet && loaded === sheet;
  useEffect(() => {
    if (!ready || !canvasRef.current || !sourceRef.current) return;
    painterRef.current = createPortraitPainter(canvasRef.current, sourceRef.current, portraitStability(id), motion.rigidBreathScale);
    return () => { painterRef.current = null; };
  }, [ready, sheet, id, motion, active]);
  const draw = (pose: PortraitFrame) => {
    painterRef.current?.(pose);
    if (hostRef.current) {
      hostRef.current.dataset.frame = String(pose.frame); hostRef.current.dataset.action = pose.action;
      hostRef.current.dataset.headTransform = `${pose.headX},${pose.headY},${pose.headRoll}`;
      hostRef.current.dataset.chestTransform = `${pose.bodyScaleX},${pose.bodyScaleY}`;
      if (import.meta.env.DEV && inspection?.freezeMotion && canvasRef.current) {
        const pixels = canvasRef.current.getContext("2d")!.getImageData(0, 0, PORTRAIT_ATLAS.frameSize, PORTRAIT_ATLAS.frameSize).data;
        if (pose.frame === 0 || !inspectionPixelsRef.current) inspectionPixelsRef.current = pixels.slice();
        const reference = inspectionPixelsRef.current;
        let changed = 0, maximum = 0, eyeHash = 2166136261;
        for (let y = 0; y < PORTRAIT_ATLAS.frameSize; y++) for (let x = 0; x < PORTRAIT_ATLAS.frameSize; x++) {
          const eyeRegion = x >= 119 && x <= 216 && y >= 105 && y <= 136;
          const pixel = (y * PORTRAIT_ATLAS.frameSize + x) * 4;
          let different = false;
          for (let channel = 0; channel < 4; channel++) {
            if (eyeRegion) eyeHash = Math.imul(eyeHash ^ pixels[pixel + channel], 16777619);
            else { const delta = Math.abs(pixels[pixel + channel] - reference[pixel + channel]); maximum = Math.max(maximum, delta); if (delta) different = true; }
          }
          if (different) changed++;
        }
        hostRef.current.dataset.fixedRegionChangedPixels = String(changed);
        hostRef.current.dataset.fixedRegionMaxDelta = String(maximum);
        hostRef.current.dataset.eyelidHash = String(eyeHash >>> 0);
      }
    }
  };
  useEffect(() => {
    if (!ready || inspection || !active) return;
    let disposed = false, visible = true, raf = 0, last = 0, previousTick = -1, rendered = 0;
    const host = hostRef.current!;
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    const tick = (now: number) => {
      raf = 0;
      if (disposed || !visible || document.hidden) return;
      elapsedRef.current += Math.max(0, (now - last) / 1000); last = now;
      const elapsed = elapsedRef.current, frameTick = Math.floor(elapsed * PORTRAIT_FPS);
      if (frameTick !== previousTick) {
        previousTick = frameTick; draw(animator.sampleAt(elapsed));
        host.dataset.renderedFrames = String(++rendered); host.dataset.elapsedMs = String(Math.round(elapsed * 1000));
      }
      if (!media.matches) raf = requestAnimationFrame(tick);
    };
    const wake = () => {
      if (document.hidden || !visible) { if (raf) cancelAnimationFrame(raf); raf = 0; return; }
      if (disposed || raf) return;
      last = performance.now(); raf = requestAnimationFrame(tick);
    };
    const reduce = () => { animator.setReducedMotion(media.matches); previousTick = -1; wake(); };

    const observer = new IntersectionObserver(entries => { visible = entries.some(e => e.isIntersecting); wake(); }); observer.observe(host);
    document.addEventListener("visibilitychange", wake); media.addEventListener("change", reduce); wake();
    return () => { disposed = true; if (raf) cancelAnimationFrame(raf); observer.disconnect(); document.removeEventListener("visibilitychange", wake); media.removeEventListener("change", reduce); };
  }, [ready, animator, !!inspection, active]);
  useEffect(() => {
    if (ready && inspection) {
      const pose = inspectPortraitAt(inspection.seconds, motion, portraitSeed(id));
      if (inspection.freezeMotion) Object.assign(pose, { breath: 0, headX: 0, headY: 0, headRoll: 0, bodyScaleX: 1, bodyScaleY: 1 });
      if (inspection.blinkFrame !== undefined) { pose.frame = Math.max(0, Math.min(PORTRAIT_ATLAS.frameCount - 1, inspection.blinkFrame)); pose.action = pose.frame === 0 ? "idle" : "blink"; }
      draw(pose);
    }
  }, [ready, inspection, id, motion]);
  return <div ref={hostRef} className="dp-avatar-host" data-avatar-id={id} data-animation-ready={ready} data-animation-playing={ready && active} data-animation-fps={PORTRAIT_FPS}>
    {ready && active ? <canvas ref={canvasRef} className="dp-portrait-sequence" aria-hidden="true" /> : <img src={AVATAR_IMAGES[id]} className="dp-portrait-img" alt="" draggable={false} />}
  </div>;
}
