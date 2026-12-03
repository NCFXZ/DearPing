import test from "node:test";
import assert from "node:assert/strict";
import { dismissRecentMessage, parseRecentDismissals, recentSentMessages } from "../src/utils/recentMessages.ts";
const ping = (content, time, direction = "outgoing", peer = "partner") => ({
  id: `${time}-${peer}`, content, created_at_ms: time, direction, target_contact_id: peer,
});
test("latest three sent texts are unique across recipients and ignore received messages", () => {
  const values = [ping("喝水",1),ping("吃饭",2,"self_only"),ping("喝水",3,"outgoing","friend"),ping("休息",4),ping("收到的内容",5,"incoming")];
  assert.deepEqual(recentSentMessages(values),["休息","喝水","吃饭"]);
});
test("resending a phrase promotes it; a fourth unique text evicts the oldest",()=>{
  const values=[ping("A",1),ping("B",2),ping("C",3),ping("D",4),ping("B",5)];
  assert.deepEqual(recentSentMessages(values),["B","D","C"]);
});
test("empty and repeated trimmed messages do not consume slots",()=>{
  assert.deepEqual(recentSentMessages([ping(" 你好 ",3),ping("你好",2),ping(" ",4),ping("再见",1)]),["你好","再见"]);
  assert.deepEqual(recentSentMessages([]),[]);
});
test("selecting recent messages does not mutate stored send records",()=>{
  const values=[ping("old",1),ping("new",3),ping("middle",2)];
  const before=structuredClone(values);assert.deepEqual(recentSentMessages(values),["new","middle","old"]);assert.deepEqual(values,before);
});
test("dismissing removes all old duplicates and reveals the next unique shortcut without deleting history",()=>{
  const values=[ping("A",1),ping("B",2),ping("C",3),ping("A",4),ping("D",5)];
  const before=structuredClone(values);
  const dismissed=dismissRecentMessage(values,"A",[]);
  assert.deepEqual(recentSentMessages(values,dismissed),["D","C","B"]);
  assert.deepEqual(values,before);
});
test("a later outgoing send restores a dismissed shortcut, but an incoming copy does not",()=>{
  const values=[ping("A",1),ping("B",2)];
  const dismissed=dismissRecentMessage(values,"A",[]);
  assert.deepEqual(recentSentMessages([...values,ping("A",3,"incoming")],dismissed),["B"]);
  assert.deepEqual(recentSentMessages([...values,ping("A",4)],dismissed),["A","B"]);
});
test("dismissals survive serialization and ignore malformed local preferences",()=>{
  const dismissed=dismissRecentMessage([ping("A",1)],"A",[]);
  assert.deepEqual(parseRecentDismissals(JSON.stringify(dismissed)),dismissed);
  for(const raw of [null,"oops",'{}','[null,{}, {"text":1,"sentAt":1}]']) assert.deepEqual(parseRecentDismissals(raw),[]);
});
