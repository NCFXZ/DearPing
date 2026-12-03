import { PORTRAIT_ATLAS, type PortraitFrame } from "./portraitAnimation";
import type { PortraitStabilityProfile } from "./portraitStability";

/** Crop before compositing: all animated buffers are one 320px frame, never an atlas. */
export function createPortraitPainter(canvas: HTMLCanvasElement, source: HTMLImageElement, stability?: PortraitStabilityProfile, rigidBreathScale = 0) {
  const size = PORTRAIT_ATLAS.frameSize;
  canvas.width = size; canvas.height = size;
  const output = canvas.getContext("2d", { alpha: true, desynchronized: true });
  if (!output) return null;
  const layer = () => {
    const image = document.createElement("canvas"); image.width = size; image.height = size;
    const context = image.getContext("2d")!;
    context.imageSmoothingEnabled = true; context.imageSmoothingQuality = "high";
    return { image, context };
  };
  if (stability) {
    const portrait = layer(), eyelids = layer(), mask = layer();
    for (const eye of stability.eyes) {
      const ctx = mask.context;
      ctx.save(); ctx.translate(eye.x, eye.y); ctx.scale(eye.rx, eye.ry);
      const feather = ctx.createRadialGradient(0, 0, 0.82, 0, 0, 1);
      feather.addColorStop(0, "rgba(255,255,255,1)"); feather.addColorStop(1, "rgba(255,255,255,0)");
      ctx.fillStyle = feather; ctx.beginPath(); ctx.arc(0, 0, 1, 0, Math.PI * 2); ctx.fill(); ctx.restore();
    }
    let cachedEyeFrame = -1;
    return (pose: PortraitFrame) => {
      // Reuse the same nine samples in reverse, including the exact neutral frame.
      const eyeFrame = Math.min(pose.frame, 16 - pose.frame);
      if (eyeFrame !== cachedEyeFrame) {
        const base = portrait.context;
        base.clearRect(0, 0, size, size);
        base.drawImage(source, 0, 0, size, size, 0, 0, size, size);
        if (eyeFrame > 0) {
          const ctx = eyelids.context, [dx, dy] = stability.sourceOffsets[eyeFrame];
          ctx.globalCompositeOperation = "source-over"; ctx.clearRect(0, 0, size, size);
          ctx.drawImage(source, eyeFrame % PORTRAIT_ATLAS.columns * size, Math.floor(eyeFrame / PORTRAIT_ATLAS.columns) * size, size, size, -dx, -dy, size, size);
          ctx.globalCompositeOperation = "destination-in"; ctx.drawImage(mask.image, 0, 0);
          base.drawImage(eyelids.image, 0, 0);
        }
        cachedEyeFrame = eyeFrame;
      }
      output.clearRect(0, 0, size, size); output.globalCompositeOperation = "source-over";
      // Keep the face, hair, and shoulders in one coherent silhouette.
      const scale = 1 + pose.breath * rigidBreathScale;
      output.save(); output.translate(pose.headX * size + 160, pose.headY * size + 220);
      output.rotate(pose.headRoll * Math.PI / 180); output.scale(scale, scale); output.translate(-160, -220);
      output.drawImage(portrait.image, 0, 0); output.restore();
    };
  }
  const head = layer(), body = layer();
  let cachedFrame = -1;
  const prepare = (target: ReturnType<typeof layer>, frame: number, isHead: boolean) => {
    const ctx = target.context;
    ctx.globalCompositeOperation = "source-over";
    ctx.clearRect(0, 0, size, size);
    ctx.drawImage(source, frame % PORTRAIT_ATLAS.columns * size, Math.floor(frame / PORTRAIT_ATLAS.columns) * size, size, size, 0, 0, size, size);
    // The generated portrait's neck/collar zone is the only feathered join.
    const feather = ctx.createLinearGradient(0, 200, 0, 264);
    feather.addColorStop(0, isHead ? "rgba(255,255,255,1)" : "rgba(255,255,255,0)");
    feather.addColorStop(1, isHead ? "rgba(255,255,255,0)" : "rgba(255,255,255,1)");
    ctx.globalCompositeOperation = "destination-in"; ctx.fillStyle = feather; ctx.fillRect(0, 0, size, size);
  };
  return (pose: PortraitFrame) => {
    if (pose.frame !== cachedFrame) {
      prepare(head, pose.frame, true); prepare(body, pose.frame, false); cachedFrame = pose.frame;
    }
    output.clearRect(0, 0, size, size);
    output.globalCompositeOperation = "source-over";
    output.save(); output.translate(size / 2, size); output.scale(pose.bodyScaleX, pose.bodyScaleY);
    output.translate(-size / 2, -size); output.drawImage(body.image, 0, 0); output.restore();
    // Add complementary alpha masks so the feathered join does not get a dark seam.
    output.globalCompositeOperation = "lighter";
    output.save(); output.translate(pose.headX * size + 160, pose.headY * size + 220);
    output.rotate(pose.headRoll * Math.PI / 180); output.translate(-160, -220);
    output.drawImage(head.image, 0, 0); output.restore();
  };
}
