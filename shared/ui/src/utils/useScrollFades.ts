import { useLayoutEffect, type RefObject } from "react";
import { scrollFadeFor, scrollFadeStrengthFor } from "./scrollFade";

// These are the actual scrolling boxes, rather than their fixed view wrappers.
const SCROLLERS = ".dp-create-body,.dp-settings-body,.dp-card-list,.dp-time-list,.dp-reminders-scroll,.dp-island-message-scroll";

export function useScrollFades<T extends HTMLElement>(rootRef: RefObject<T>, enabled = true): void {
  useLayoutEffect(() => {
    const root = rootRef.current;
    if (!root || !enabled) return;
    let frame = 0;
    const targets = new Set<HTMLElement>();
    const observed = new Set<Element>();
    const clear = (element: HTMLElement) => {
      delete element.dataset.scrollFade;
      element.style.removeProperty("--scroll-fade-top-alpha");
      element.style.removeProperty("--scroll-fade-bottom-alpha");
    };
    const update = () => {
      frame = 0;
      for (const element of targets) {
        const fade = scrollFadeFor(element);
        if (element.dataset.scrollFade !== fade) element.dataset.scrollFade = fade;
        const length = Number.parseFloat(getComputedStyle(element).getPropertyValue("--scroll-fade-size"));
        const strength = scrollFadeStrengthFor(element, length);
        for (const edge of ["top", "bottom"] as const) {
          const property = `--scroll-fade-${edge}-alpha`, alpha = String(1 - strength[edge]);
          // Do not trigger a style MutationObserver on every idle frame.
          if (element.style.getPropertyValue(property) !== alpha) element.style.setProperty(property, alpha);
        }
      }
    };
    const schedule = () => { if (!frame) frame = requestAnimationFrame(update); };
    const resize = new ResizeObserver(schedule);
    const synchronize = () => {
      const current = new Set<HTMLElement>(root.querySelectorAll<HTMLElement>(SCROLLERS));
      if (root.matches(SCROLLERS)) current.add(root);
      for (const old of targets) if (!current.has(old)) {
        clear(old);
        targets.delete(old);
      }
      const dimensions = new Set<Element>([root]);
      for (const element of current) {
        targets.add(element);
        dimensions.add(element);
        // A fixed scroll box does not resize when its contents grow. Observe its
        // intrinsic content rows too, including image/font-driven size changes.
        for (const child of element.children) dimensions.add(child);
      }
      for (const element of observed) if (!dimensions.has(element)) {
        resize.unobserve(element); observed.delete(element);
      }
      for (const element of dimensions) if (!observed.has(element)) {
        resize.observe(element); observed.add(element);
      }
      schedule();
    };
    const mutations = new MutationObserver(records => {
      let changed = false;
      for (const record of records) {
        if (record.type === "childList") { synchronize(); return; }
        const element = record.target instanceof Element ? record.target : record.target.parentElement;
        if (!element) continue;
        if (record.attributeName === "class" && (targets.has(element as HTMLElement) || element.matches(SCROLLERS))) {
          synchronize(); return;
        }
        // Popup motion writes styles on its SVG, home group and avatar every
        // frame. Only changes within a real scrolling box affect this mask.
        if ([...targets].some(scroller => scroller === element || scroller.contains(element))) changed = true;
      }
      if (changed) schedule();
    });
    mutations.observe(root, { childList: true, subtree: true, characterData: true,
      attributes: true, attributeFilter: ["class", "style", "hidden"] });
    root.addEventListener("scroll", schedule, { capture: true, passive: true });
    synchronize();
    // Fill initial state before paint; subsequent event bursts share one frame.
    if (frame) cancelAnimationFrame(frame);
    update();
    return () => {
      if (frame) cancelAnimationFrame(frame);
      mutations.disconnect(); resize.disconnect();
      root.removeEventListener("scroll", schedule, true);
      for (const element of targets) clear(element);
    };
  }, [rootRef, enabled]);
}
