/** Isolated WK regression driver. Install before React, then run after A's
 * first arrival settles. Uses event/IPC mocks only, never the native pointer. */
export function installExpandedReplacementProbe(api) {
  const original = { trigger: api.onPopupTriggered, dismissed: api.onPopupDismissed,
    layout: api.onPopupLayoutChanged };
  window.expandedReplacement = { frames: [], mounts: [], ready: false };
  api.onPopupTriggered = receive => {
    window.emitReplacementPopup = receive;
    return original.trigger(receive);
  };
  api.onPopupDismissed = receive => {
    window.emitReplacementDismissed = receive;
    return original.dismissed(receive);
  };
  api.onPopupLayoutChanged = receive => {
    window.emitReplacementLayout = receive;
    return original.layout(receive);
  };
  const seen = new WeakSet();
  const mount = () => {
    const stage = document.querySelector('.dp-island-stage');
    const node = document.querySelector('.dp-island-camera-compact,.dp-island-compact');
    if (node?.isConnected && !seen.has(node)) {
      seen.add(node);
      window.expandedReplacement.mounts.push({ id: stage?.dataset.notificationId,
        mode: stage?.dataset.mode, inline: node.style.opacity,
        opacity: Number(getComputedStyle(node).opacity) });
    }
  };
  for (const method of ['appendChild', 'insertBefore']) {
    const originalMethod = Node.prototype[method];
    Node.prototype[method] = function (...args) {
      const result = originalMethod.apply(this, args);
      if (this.isConnected) mount();
      return result;
    };
  }
  const frame = () => {
    const stage = document.querySelector('.dp-island-stage');
    const node = document.querySelector('.dp-island-camera-compact,.dp-island-compact');
    if (stage && node) window.expandedReplacement.frames.push({ t: performance.now(),
      id: stage.dataset.notificationId, mode: stage.dataset.mode,
      opacity: Number(getComputedStyle(node).opacity),
      fullOpacity: Number(document.querySelector('.dp-island-inner')?.style.opacity || 0),
      progress: Number(stage.dataset.motionProgress), inline: node.style.opacity });
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}

export async function runExpandedReplacementProbe(api, kind, newFull = true) {
  const wait = duration => new Promise(resolve => setTimeout(resolve, duration));
  const stage = document.querySelector('.dp-island-stage');
  if (stage.dataset.mode === 'compact') {
    document.querySelector('[data-camera-wing],.dp-island-compact').click();
    await wait(650);
  }
  if (stage.dataset.mode !== 'expanded' || Number(stage.dataset.motionProgress) < .99)
    throw Error('A was not fully expanded before B');
  const a = await api.getActivePopup(), state = await api.getAppState();
  const history = window.expandedReplacement.frames;
  if (!a.auto_expand && !history.some(frame => frame.id === a.id && frame.mode === 'compact' && frame.opacity > .99))
    throw Error('The initial compact presentation was lost');
  if (history.some(frame => frame.opacity > 0 && (frame.fullOpacity > 0 || frame.mode !== 'compact')))
    throw Error('Compact labels overlapped expanded content');
  const b = { ...a, id: 'replacement-B', sender_name: kind === 'remount' ? 'B' : '我',
    message: 'New B changes the measured height. The full notification must never display compact labels while its content enters.',
    auto_expand: newFull, queued_remaining: 0 };
  window.expandedReplacement.before = { mode: stage.dataset.mode,
    opacity: Number(getComputedStyle(document.querySelector('.dp-island-camera-compact,.dp-island-compact')).opacity) };
  window.expandedReplacement.started = performance.now();
  if (kind === 'layout') {
    window.emitReplacementLayout({ ...await api.getPopupLayout() });
    await wait(0);
    window.emitReplacementPopup(b);
  } else if (kind === 'count') {
    window.emitReplacementPopup({ ...a, queued_remaining: 1 });
    await wait(80);
    window.emitReplacementPopup(b);
  } else if (kind === 'direct' || kind === 'remount') window.emitReplacementPopup(b);
  else {
    const op = kind.startsWith('snooze') ? 'snoozePopup' : 'acknowledgePopup';
    api[op] = async () => {
      if (kind.endsWith('sync')) {
        window.emitReplacementPopup(b);
        return { ...state, active_popup: b };
      }
      window.emitReplacementDismissed();
      setTimeout(() => window.emitReplacementPopup(b), kind.endsWith('delayed') ? 80 : 0);
      return { ...state, active_popup: null };
    };
    document.querySelector(op === 'snoozePopup' ? '.dp-island-btn.snooze' : '.dp-island-btn.ack').click();
  }
  await wait(1300);
  const samples = window.expandedReplacement.frames.filter(frame => frame.id === b.id);
  if (!samples.length || samples.some(frame => frame.opacity !== 0))
    throw Error('B revealed compact labels: ' + JSON.stringify(samples.filter(frame => frame.opacity !== 0)));
  if (samples.some(frame => frame.mode !== 'expanded'))
    throw Error('The full queue changed presentation mode');
  if (window.expandedReplacement.frames.some(frame => frame.mode === 'closing' && frame.opacity !== 0))
    throw Error('Old A labels revived during departure');
  if (window.expandedReplacement.mounts.some(mount => mount.opacity !== 0))
    throw Error('Compact DOM was exposed before its first animation frame');
  window.expandedReplacement.ready = true;
}
