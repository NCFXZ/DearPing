/** Exercises the Windows plain-screen notification handoff with both possible
 * orders of the native notification event and the send command response, and
 * when a notification arrives ahead of the response or during composer departure. */
export async function installQuickSendHandoffProbe(api, { order, autoExpand, longMessage }) {
  const initial = await api.getAppState();
  const self = initial.contacts.find(contact => contact.is_self);
  if (!self) throw new Error("The test profile needs a self contact");
  const peer = order === "peer-reply-during-departure" ? {
    id: "quick-send-peer-probe",
    name: "测试联系人",
    avatar_id: self.avatar_id,
    is_self: false,
    is_paired: true,
    pairing_secret: "test-peer",
    relation: "friend",
  } : null;
  const message = longMessage
    ? "快速发送给自己。".repeat(32)
    : "快速发送给自己的消息";
  const notice = {
    id: "quick-send-self-probe",
    occurrence_key: null,
    source_kind: "instant_ping",
    header_label: "来自 自己",
    message,
    avatar_id: self.avatar_id,
    sender_name: self.name,
    origin_contact_id: self.id,
    created_at_ms: Date.now(),
    auto_expand: autoExpand,
    is_snooze_followup: false,
  };
  const replacement = { ...notice, id: "quick-send-replacement-probe", message: "后续通知" };
  const peerReply = peer && {
    ...notice,
    id: "quick-send-peer-reply-probe",
    header_label: `来自 ${peer.name}`,
    sender_name: peer.name,
    origin_contact_id: peer.id,
    message: "联系人在快捷发送面板退场时回复",
  };
  const onFrame = () => new Promise(resolve => requestAnimationFrame(resolve));
  let active = null;
  let quickSend = { revision: 0, open: false };
  let onTrigger;
  let onDismiss;
  let onQuickSend;
  let sent = 0;
  let acknowledged = 0;
  const snapshot = () => ({ ...initial, contacts: peer ? [self, peer] : [self], active_popup: active });

  api.getAppState = async () => snapshot();
  api.getActivePopup = async () => active;
  api.getPopupLayout = async () => ({ shape: "plain", top_inset: 0, camera_width: 0, camera_height: 0, camera_top: 0 });
  api.getQuickSendOpen = async () => quickSend;
  api.onPopupTriggered = async handler => { onTrigger = handler; return () => {}; };
  api.onPopupDismissed = async handler => { onDismiss = handler; return () => {}; };
  api.onPopupQuickSend = async handler => { onQuickSend = handler; return () => {}; };
  api.closeQuickSend = async () => { quickSend = { revision: 2, open: false }; };
  api.sendQuickPing = async ({ content, target_contact_id }) => {
    if (content !== message || target_contact_id !== (peer ?? self).id) throw new Error("Unexpected quick send request");
    sent += 1;
    if (peer) return snapshot();
    active = notice;
    if (order !== "response-first") {
      onTrigger(notice);
      // Let React commit the notice while the composer is still mounted.
      await onFrame();
      await onFrame();
      await onFrame();
      const response = snapshot();
      if (order === "dismissed-before-response") {
        active = null;
        onDismiss();
      } else if (order === "replaced-before-response") {
        active = replacement;
        onTrigger(replacement);
      }
      return response;
    } else {
      void onFrame().then(onFrame).then(() => onTrigger(notice));
    }
    return snapshot();
  };
  api.acknowledgePopup = async ({ id }) => {
    if (id !== active?.id) throw new Error("Unexpected notification acknowledgement");
    acknowledged += 1;
    active = null;
    return snapshot();
  };

  return {
    id: notice.id,
    replacementId: replacement.id,
    peerName: peer?.name,
    peerReply,
    message,
    open() {
      if (!onQuickSend || !onTrigger || !onDismiss) return false;
      quickSend = { revision: 1, open: true };
      onQuickSend(quickSend);
      return true;
    },
    deliverPeerReplyDuringDeparture() {
      const stage = document.querySelector(".dp-island-stage");
      if (!peerReply || stage?.dataset.quickSendOpen !== "false" || stage.dataset.mode !== "closing" ||
          !stage.querySelector(".dp-island-qs-input")) return false;
      active = peerReply;
      onTrigger(peerReply);
      return true;
    },
    status() {
      const stage = document.querySelector(".dp-island-stage");
      const compact = stage?.querySelector(".dp-island-compact");
      const expanded = stage?.querySelector(".dp-island-mac-home");
      return {
        mode: stage?.dataset.mode,
        notificationId: stage?.dataset.notificationId,
        compactOpacity: Number(compact?.style.opacity || 0),
        expandedOpacity: Number(expanded?.style.opacity || 0),
        message: expanded?.querySelector(".dp-island-message")?.textContent,
        composerMounted: Boolean(stage?.querySelector(".dp-island-qs-input")),
        sent,
        acknowledged,
      };
    },
  };
}
