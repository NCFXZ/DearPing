import test from "node:test";
import assert from "node:assert/strict";
import { contactRemark, contactSaveIntent, isContactPaired } from "../src/utils/contactState.ts";
import { isResendRecipientAvailable } from "../src/utils/historyActions.ts";

const code="DPF-ABCD-EFGH-JKLM";
const pending=()=>({id:"pending-1",name:"Alex",relation:"friend",is_self:false,pairing_secret:"DP-REQUEST-CHANNEL",pending_request:{friend_code:code,request_id:"request-1",sent_at_ms:1}});
const draft=(patch={})=>({name:"Alex",relation:"friend",friendCode:code,...patch});

test("a request secret never makes an unaccepted contact paired or eligible for history resend",()=>{
  assert.equal(isContactPaired(pending()),false);
  assert.equal(isResendRecipientAvailable(pending()),false);
  assert.equal(isContactPaired({...pending(),pending_request:null}),true);
  assert.equal(isContactPaired({...pending(),pairing_secret:"",pending_request:null}),false);
});

test("renaming a waiting contact saves locally, while code/relation changes and explicit resend send a request",()=>{
  assert.equal(contactSaveIntent(pending(),draft({name:"Alex renamed"})),"save");
  assert.equal(contactSaveIntent(pending(),draft()),"request");
  assert.equal(contactSaveIntent(pending(),draft({relation:"family"})),"request");
  assert.equal(contactSaveIntent(pending(),draft({friendCode:"DPF-AAAA-BBBB-CCCC"})),"request");
});

test("clearing a pending friend code cannot silently save the old request or change its relationship",()=>{
  for(const patch of [{friendCode:""},{friendCode:"  ",name:"New name"},{friendCode:"",relation:"partner"}]){
    assert.equal(contactSaveIntent(pending(),draft(patch)),"invalidCode");
  }
});

test("a fallback nickname does not count as a remark or suppress resending", () => {
  const contact = { ...pending(), name_is_remark: false };
  assert.equal(contactRemark(pending()), "Alex");
  assert.equal(contactRemark(contact), "");
  assert.equal(contactSaveIntent(contact, draft({ name: "" })), "request");
  assert.equal(contactSaveIntent(contact, draft({ name: "Local alias" })), "save");
  assert.equal(contactSaveIntent(pending(), draft({ name: "" })), "save");
});

test("new blank-code contacts still save locally and accepted contacts preserve normal editing",()=>{
  assert.equal(contactSaveIntent(null,draft({friendCode:""})),"save");
  assert.equal(contactSaveIntent(null,draft()),"request");
  assert.equal(contactSaveIntent({...pending(),pending_request:null},draft({name:"Updated",friendCode:""})),"save");
});
