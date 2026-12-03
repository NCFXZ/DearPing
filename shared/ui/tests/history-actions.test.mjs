import test from "node:test";
import assert from "node:assert/strict";
import { historyResendAction, isResendRecipientAvailable } from "../src/utils/historyActions.ts";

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
