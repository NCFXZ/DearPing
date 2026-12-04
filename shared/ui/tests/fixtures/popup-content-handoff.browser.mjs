import { installExpandedReplacementProbe } from './popup-expanded-replacement.browser.mjs';

/** Runs in an isolated webview. Native outside-event callbacks are exercised
 * without injecting real system input or touching the running user's host. */
export function installPopupContentHandoffProbe(api) {
  installExpandedReplacementProbe(api);
  const subscribe = api.onPopupCollapseRequested;
  api.onPopupCollapseRequested = receive => {
    window.emitHandoffOutside = receive;
    return subscribe(receive);
  };
}

export async function runPopupContentHandoffProbe(api, kind, delay = 0) {
  const wait = duration => new Promise(resolve => setTimeout(resolve, duration));
  const stage = document.querySelector('.dp-island-stage');
  const probe = window.expandedReplacement;
  const a = await api.getActivePopup(), state = await api.getAppState();
  const b = { ...a, id: 'handoff-B', sender_name: 'New sender',
    message: 'B arrives while A is returning. Compact and full content must never overlap.', auto_expand: true };
  probe.scenario = { kind, delay, oldId: a.id, newId: b.id };
  const compact = () => document.querySelector('.dp-island-camera-compact,.dp-island-compact');
  if (kind === 'click') {
    if (stage.dataset.mode !== 'compact' || Number(getComputedStyle(compact()).opacity) < .99)
      throw Error('The initial compact content was not visible');
    document.querySelector('[data-camera-wing],.dp-island-compact').click();
    if (compact().style.opacity !== '0') throw Error('Click did not synchronously hide compact content');
    await wait(650);
    if (stage.dataset.mode !== 'expanded') throw Error('Click did not expand A');
    window.emitHandoffOutside();
    await wait(650);
    if (stage.dataset.mode !== 'compact' || Number(getComputedStyle(compact()).opacity) < .99)
      throw Error('Outside collapse did not restore unread compact content');
    if (stage.dataset.notificationId !== a.id || (await api.getActivePopup()).id !== a.id)
      throw Error('Outside collapse changed notification identity');
  } else if (kind === 'outside') {
    if (stage.dataset.mode !== 'expanded') throw Error('A was not fully expanded before outside');
    window.emitHandoffOutside();
    await wait(delay);
    window.emitReplacementPopup(b);
    await wait(1400);
  } else if (kind === 'queued') {
    window.emitReplacementPopup({ ...a, queued_remaining: 1 });
    api.acknowledgePopup = async () => {
      await wait(0);
      window.emitReplacementPopup(b);
      return { ...state, active_popup: b };
    };
    document.querySelector('.dp-island-btn.ack').click();
    await wait(650);
  } else if (kind !== 'auto') throw Error('Unknown handoff scenario');
  const invalid = probe.frames.filter(frame => frame.opacity > 0
    && (frame.mode !== 'compact' || frame.fullOpacity > 0));
  if (invalid.length) throw Error('Content layers overlapped: ' + JSON.stringify(invalid));
  if (kind === 'outside' || kind === 'queued') {
    const next = probe.frames.filter(frame => frame.id === b.id);
    if (!next.length || stage.dataset.notificationId !== b.id || stage.dataset.mode !== 'expanded')
      throw Error('Queued B did not become the full active presentation');
  }
  probe.ready = true;
}
