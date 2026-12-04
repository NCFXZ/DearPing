import test from "node:test";
import assert from "node:assert/strict";
import { historyReplyAction, historyResendAction, isResendRecipientAvailable } from "../src/utils/historyActions.ts";

const record = (patch={}) => ({id:"history-1",ref_id:"ping-1",title:"Display title, not the body",peer_name:"Old name",direction:"outgoing",kind:"instant",status:"sent",timestamp_ms:1,detail:"Sent",...patch});
const ping = (patch={}) => ({id:"ping-1",content:"原始内容 👋 Do not replace this with the history title",target_contact_id:"peer-1",target_name:"Old name",direction:"outgoing",...patch});
const contact = (patch={}) => ({id:"peer-1",name:"Current name",pairing_secret:"DP-PAIRED",is_self:false,...patch});

test("send-again prepares the original outgoing body and stable recipient ID without mutating or sending",()=>{
  const entry=record(), original=ping(), recipient=contact();
  const before=structuredClone([entry,original,recipient]);
  assert.deepEqual(historyResendAction(entry,[original],[recipient]),{visible:true,draft:{content:original.content,targetContactId:recipient.id}});
  assert.deepEqual([entry,original,recipient],before);
});

test("incoming messages and scheduled records never expose send-again",()=>{
  for(const entry of [record({direction:"incoming"}),record({kind:"daily"}),record({kind:"once"})]){
    assert.deepEqual(historyResendAction(entry,[ping()],[contact()]),{visible:false});
  }
});

test("missing original messages cannot be reconstructed from a title or an incoming payload",()=>{
  for(const originals of [[],[ping({id:"other"})],[ping({direction:"incoming"})],[ping({content:"   "})]]){
    assert.deepEqual(historyResendAction(record(),originals,[contact()]),{visible:true,reason:"messageMissing"});
  }
});

test("unpaired/deleted recipients never fall back to another contact, even when names match",()=>{
  for(const contacts of [[],[contact({id:"new-id"})],[contact({pairing_secret:"  "})],[contact({id:"self",is_self:true,pairing_secret:""})]]){
    assert.deepEqual(historyResendAction(record(),[ping()],contacts),{visible:true,reason:"recipientUnavailable"});
  }
  assert.equal(isResendRecipientAvailable(undefined),false);
  assert.equal(isResendRecipientAvailable(contact({pairing_secret:""})),false);
});

test("messages sent to yourself remain eligible without a pairing secret",()=>{
  const self=contact({id:"self",is_self:true,pairing_secret:""});
  assert.equal(isResendRecipientAvailable(self),true);
  assert.deepEqual(historyResendAction(record({direction:"self_only"}),[ping({direction:"self_only",target_contact_id:"self"})],[self]),{
    visible:true,draft:{content:ping().content,targetContactId:"self"}
  });
});

test("history reply exposes draft for received instant pings, received reminders, and self-received notifications",()=>{
  const peer=contact();
  const self=contact({id:"self",is_self:true,pairing_secret:""});
  const incomingPing=ping({id:"in-1",direction:"incoming",content:"晚上一起吃饭吗？",target_contact_id:peer.id});
  const selfPing=ping({id:"self-1",direction:"self_only",content:"记得喝水",target_contact_id:"self"});
  const incomingReminder={id:"rem-1",title:"吃维生素",direction:"incoming",target_contact_id:peer.id};

  assert.deepEqual(
    historyReplyAction(record({direction:"incoming",ref_id:"in-1"}),[incomingPing],[],[peer]),
    {visible:true,draft:{targetContactId:peer.id,replyToId:"in-1",replyToMessage:"晚上一起吃饭吗？"}}
  );
  assert.deepEqual(
    historyReplyAction(record({direction:"incoming",ref_id:"self-1",status:"acknowledged"}),[selfPing],[],[self]),
    {visible:true,draft:{targetContactId:"self",replyToId:"self-1",replyToMessage:"记得喝水"}}
  );
  assert.deepEqual(
    historyReplyAction(record({direction:"incoming",kind:"daily",ref_id:"rem-1",title:"吃维生素"}),[],[incomingReminder],[peer]),
    {visible:true,draft:{targetContactId:peer.id,replyToId:"rem-1",replyToMessage:"吃维生素"}}
  );
});

test("replying to a reminder occurrence quotes the recorded title even after the reminder was edited", () => {
  const enteredTitle = "出门带伞";
  const entry = record({direction:"incoming", kind:"daily", ref_id:"rem-1", title:enteredTitle});
  const reminder = {id:"rem-1", title:"出门带文件", direction:"incoming", target_contact_id:"peer-1"};
  assert.deepEqual(historyReplyAction(entry, [], [reminder], [contact()]), {
    visible:true, draft:{targetContactId:"peer-1", replyToId:"rem-1", replyToMessage:enteredTitle}
  });
  assert.equal(historyReplyAction({...entry, title:""}, [], [reminder], [contact()]).draft.replyToMessage, reminder.title);
});

test("history reply stays hidden on outgoing/self_only rows and reports missing message or unavailable sender",()=>{
  const peer=contact();
  const incomingPing=ping({id:"in-2",direction:"incoming",content:"在吗",target_contact_id:peer.id});
  for(const direction of ["outgoing","self_only"]){
    assert.deepEqual(historyReplyAction(record({direction,ref_id:"in-2"}),[incomingPing],[],[peer]),{visible:false});
  }
  assert.deepEqual(historyReplyAction(record({direction:"incoming",ref_id:"missing"}),[incomingPing],[],[peer]),{visible:true,reason:"messageMissing"});
  assert.deepEqual(historyReplyAction(record({direction:"incoming",ref_id:"in-2"}),[incomingPing],[],[contact({pairing_secret:""})]),{visible:true,reason:"recipientUnavailable"});
  assert.deepEqual(historyReplyAction(record({direction:"incoming",ref_id:"in-2"}),[incomingPing],[],[]),{visible:true,reason:"recipientUnavailable"});
});
