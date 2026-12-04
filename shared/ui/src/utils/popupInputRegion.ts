import type { PopupInputRegion, PopupInputRect } from "../types.ts";
import type { MacPopupFrame } from "./macPopupMotion.ts";

const emptyRegion = (): PopupInputRegion => ({ frame: null, menu: null });
const keyOf = (region: PopupInputRegion) => JSON.stringify(region);
const emptyKey = keyOf(emptyRegion());
const validRect = (rect: PopupInputRect) => Object.values(rect).every(Number.isFinite) && rect.width > 0 && rect.height > 0;

/** Reuse the rendered frame; menus are a separate interactive union outside it. */
export function popupInputRegionFor(frame: MacPopupFrame | null, rounded: boolean,
  menu: PopupInputRect | null, enabled: boolean): PopupInputRegion {
  if (!enabled) return emptyRegion();
  return {
    frame: frame && validRect(frame) && Number.isFinite(frame.topRadius) && Number.isFinite(frame.bottomRadius)
      ? { left: frame.left, top: frame.top, width: frame.width, height: frame.height,
          top_radius: frame.topRadius, bottom_radius: frame.bottomRadius, rounded } : null,
    menu: menu && validRect(menu) ? { ...menu } : null,
  };
}

/** One in-flight command and one latest frame, with an undroppable clear barrier.
 * This queue is shared across mounts in a popup document, so an old completion
 * cannot overtake a new frame or restore an obsolete menu after a reset. */
export function createPopupInputRegionSender(send: (region: PopupInputRegion) => Promise<void>) {
  type Job = { region: PopupInputRegion; key: string };
  let pending: Job | null = null, clearPending = false, scheduled = false;
  let inFlight: string | null = null, sent: string | null = null, desired: string | null = null;
  const schedule = () => {
    if (inFlight !== null || scheduled) return;
    scheduled = true;
    queueMicrotask(pump);
  };
  const pump = () => {
    scheduled = false;
    if (inFlight !== null) return;
    const job = clearPending ? { region: emptyRegion(), key: emptyKey } : pending;
    if (clearPending) clearPending = false;
    else pending = null;
    if (!job) return;
    if (job.key === sent) { schedule(); return; }
    inFlight = job.key;
    void Promise.resolve().then(() => send(job.region)).then(
      () => { sent = job.key; },
      () => { sent = null; },
    ).finally(() => { inFlight = null; schedule(); });
  };
  const clear = () => {
    pending = null;
    desired = emptyKey;
    if (clearPending || inFlight === emptyKey || sent === emptyKey && inFlight === null) return;
    clearPending = true;
    schedule();
  };
  return {
    clear,
    publish(region: PopupInputRegion) {
      // Snapshot caller-owned geometry: later animation/menu mutations must not
      // alter a queued command without producing a new deduplication key.
      const snapshot = { frame: region.frame ? { ...region.frame } : null, menu: region.menu ? { ...region.menu } : null };
      const key = keyOf(snapshot);
      if (key === emptyKey) { clear(); return; }
      if (key === desired && (pending?.key === key || inFlight === key || sent === key)) return;
      desired = key;
      pending = { region: snapshot, key };
      schedule();
    },
  };
}
