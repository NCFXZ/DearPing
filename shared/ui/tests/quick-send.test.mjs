import test from "node:test";
import assert from "node:assert/strict";
import { canQuickSendTo, pickLastSentRecipient, quickSendSelectableContacts } from "../src/utils/quickSend.ts";

const CONTACTS = [
  { id: "self", name: "我", relation: "self_user", avatar_id: "girl_warm", pairing_secret: "", is_self: true, remote_dnd_enabled: false, avatar_synced: true },
  { id: "partner", name: "老公", relation: "partner", avatar_id: "boy_beanie", pairing_secret: "sec-1", is_self: false, remote_dnd_enabled: false, avatar_synced: true },
  { id: "mom", name: "妈妈", relation: "family", avatar_id: "family_elder", pairing_secret: "sec-2", is_self: false, remote_dnd_enabled: false, avatar_synced: true },
  { id: "pending", name: "待同意", relation: "friend", avatar_id: "boy_sunny", pairing_secret: "", is_self: false, remote_dnd_enabled: false, avatar_synced: false, pending_request: { request_id: "r1", friend_code: "DPF2-1", sent_at_ms: 1 } },
];
const UNPAIRED = { ...CONTACTS[1], id: "unpaired", pairing_secret: "" };

test("quickSendSelectableContacts excludes pending outgoing friend requests", () => {
  assert.deepEqual(quickSendSelectableContacts(CONTACTS).map((c) => c.id), ["self", "partner", "mom"]);
});

test("pickLastSentRecipient picks the latest outgoing or self-sent recipient and ignores incoming messages", () => {
  const pings = [
    { id: "1", content: "hi", sender_device_id: "d1", sender_name: "我", sender_avatar_id: "girl_warm", target_contact_id: "partner", target_name: "老公", direction: "outgoing", created_at_ms: 100 },
    { id: "2", content: "mom", sender_device_id: "d1", sender_name: "我", sender_avatar_id: "girl_warm", target_contact_id: "mom", target_name: "妈妈", direction: "outgoing", created_at_ms: 300 },
    // Newer incoming ping must NOT override the last person WE sent a message to.
    { id: "3", content: "from partner", sender_device_id: "d2", sender_name: "老公", sender_avatar_id: "boy_beanie", target_contact_id: "partner", target_name: "我", direction: "incoming", created_at_ms: 900 },
  ];
  assert.equal(pickLastSentRecipient(CONTACTS, pings, "partner"), "mom");
});

test("pickLastSentRecipient falls back cleanly when last sent contact was deleted or no history exists", () => {
  const deletedPing = [
    { id: "1", content: "hi", sender_device_id: "d1", sender_name: "我", sender_avatar_id: "girl_warm", target_contact_id: "deleted-id", target_name: "旧好友", direction: "outgoing", created_at_ms: 500 },
  ];
  assert.equal(pickLastSentRecipient(CONTACTS, deletedPing, "mom"), "mom");
  assert.equal(pickLastSentRecipient(CONTACTS, [], null), "partner");
  assert.equal(pickLastSentRecipient([CONTACTS[0]], [], null), "self");
});

test("quick send only defaults to recipients who can receive a message", () => {
  const oldPing = { target_contact_id: UNPAIRED.id, created_at_ms: 1, direction: "outgoing" };
  assert.equal(pickLastSentRecipient([...CONTACTS, UNPAIRED], [oldPing], UNPAIRED.id), "partner");
  assert.equal(pickLastSentRecipient([CONTACTS[0], UNPAIRED], [oldPing], UNPAIRED.id), "self");
  assert.equal(pickLastSentRecipient([], [], null), "");
  assert.equal(canQuickSendTo(UNPAIRED), false);
  assert.equal(canQuickSendTo(undefined), false);
});

test("redacted state keeps paired contacts eligible without exposing their room secrets", () => {
  const paired = { ...CONTACTS[1], pairing_secret: "", is_paired: true };
  const unpaired = { ...CONTACTS[2], is_paired: false };
  const pending = { ...CONTACTS[3], is_paired: true };
  assert.deepEqual([CONTACTS[0], unpaired, paired, pending].filter(canQuickSendTo).map(c => c.id),
    ["self", "partner"]);
});
