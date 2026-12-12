import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToString } from "react-dom/server";
import { I18nProvider, useI18n } from "../src/i18n/index.ts";

/** 取出指定语言下的 i18n 上下文（经真实 Provider，不额外导出内部函数） */
function i18n(language) {
  let value;
  const Probe = () => {
    value = useI18n();
    return null;
  };
  renderToString(React.createElement(I18nProvider, { language }, React.createElement(Probe)));
  return value;
}

test("all locales cover the same messages, including nested error maps", () => {
  function messageTypes(messages, prefix = "", result = {}) {
    for (const [key, value] of Object.entries(messages)) {
      const path = prefix + key;
      if (value && typeof value === "object") {
        messageTypes(value, path + ".", result);
        continue;
      }
      result[path] = typeof value;
      if (typeof value === "string") {
        assert.ok(value.trim() || path === "timeTwoDaysAgo", path);
        assert.ok(!value.includes("\uFFFD"), path);
      }
    }
    return result;
  }
  const expected = messageTypes(i18n("zh-CN").t);
  for (const language of ["zh-TW", "en"]) {
    assert.deepEqual(messageTypes(i18n(language).t), expected);
  }
});

test("two days ago falls back to a calendar date in English", () => {
  const then = new Date(2026, 11, 10, 9, 5).getTime();
  const now = new Date(2026, 11, 12, 10, 30).getTime();
  for (const language of ["zh-CN", "zh-TW", "en"]) {
    const { formatPopupRelativeTime } = i18n(language);
    assert.equal(formatPopupRelativeTime(then, now), language === "en" ? "12/10 09:05" : "前天 09:05");
  }
});

// 与 shared/core/src/service.rs 写入的记录说明一一对应
const BACKEND = [
  "发给 老公 · 下次 明天 11:00",
  "立即发送给 老公",
  "已点击「知道啦」",
  "稍后 15 分钟再提醒",
  "已暂存待补发 · 定时提醒",
  "已弹出提醒 · 来自 妈妈 · 稍后提醒",
  "收到来自 老公 的即时消息",
  "来自 老公",
  "对方已确认收到",
  "将于 21:30 再次提醒",
  "将于 10 分钟后 再次提醒",
];

test("简体中文保持后端原文", () => {
  const { localizeHistoryDetail } = i18n("zh-CN");
  for (const raw of BACKEND) assert.equal(localizeHistoryDetail(raw), raw);
});

test("English translates every backend history detail", () => {
  const { localizeHistoryDetail } = i18n("en");
  assert.deepEqual(BACKEND.map(localizeHistoryDetail), [
    "To 老公 · Next Tomorrow 11:00",
    "Instant message to 老公",
    'Tapped "Got It"',
    "Snoozed for 15 min",
    "Held for later · Reminder",
    "Shown · From 妈妈 · Snoozed",
    "Instant message from 老公",
    "From 老公",
    "They got it",
    "Reminds again at 21:30",
    "Reminds again in 10 min",
  ]);
  // 无汉字残留（联系人名除外）
  for (const out of BACKEND.map(localizeHistoryDetail)) {
    assert.doesNotMatch(out.replace(/老公|妈妈/g, ""), /[一-鿿]/);
  }
});

test("繁體中文 converts wording, keeps names", () => {
  const { localizeHistoryDetail } = i18n("zh-TW");
  assert.deepEqual(BACKEND.map(localizeHistoryDetail), [
    "傳給 老公 · 下次 明天 11:00",
    "立即傳送給 老公",
    "已點擊「知道啦」",
    "稍後 15 分鐘再提醒",
    "已暫存待補發 · 定時提醒",
    "已彈出提醒 · 來自 妈妈 · 稍後提醒",
    "收到來自 老公 的即時訊息",
    "來自 老公",
    "對方已確認收到",
    "將於 21:30 再次提醒",
    "將於 10 分鐘後 再次提醒",
  ]);
});

test("unknown text passes through unchanged", () => {
  for (const lang of ["en", "zh-TW"]) {
    assert.equal(i18n(lang).localizeHistoryDetail("自定义说明"), "自定义说明");
  }
});

test("historical schedules without a next time omit the native placeholder and preserve the full contact name", () => {
  const name = "Alice · 下次 Bob";
  assert.equal(i18n("en").localizeHistoryDetail(`发给 ${name} · 下次 已设定`), `To ${name}`);
  assert.equal(i18n("zh-TW").localizeHistoryDetail("发给 Alice · 下次 已设定"), "傳給 Alice");
  assert.equal(i18n("en").localizeHistoryDetail(`发给 ${name} · 下次 明天 11:00`), `To ${name} · Next Tomorrow 11:00`);
});

test("only the built-in preview sample follows the chosen language, even when a real reminder uses identical text", () => {
  const message = "记得喝水！";
  const sample = { message, source_kind: "scheduled_reminder", is_preview: true, is_default_preview: true };
  for (const [lang, expected] of [["zh-CN", message], ["zh-TW", "記得喝水！"], ["en", "Remember to drink water!"]]) {
    const ctx = i18n(lang);
    assert.equal(ctx.localizePopupMessage(sample), expected);
    assert.equal(ctx.localizePopupMessage({ ...sample, is_default_preview: undefined }), message);
    assert.equal(ctx.localizePopupMessage({ ...sample, is_preview: false }), message);
    assert.equal(ctx.localizePopupMessage({ message, source_kind: "instant_ping" }), message);
  }
});

test("update stages keep their version and describe their own expand action in all languages", () => {
  const version = "1.2.1";
  for (const lang of ["zh-CN", "zh-TW", "en"]) {
    const { t, localizePopupMessage } = i18n(lang);
    for (const [source_kind, heading, formatMessage] of [
      ["update_available", t.popupUpdate.availableHeader, t.popupUpdate.availableMessage],
      ["update_ready", t.popupUpdate.readyHeader, t.popupUpdate.readyMessage],
    ]) {
      assert.ok(t.popupUpdate.expandAria(heading).includes(heading));
      assert.notEqual(t.popupUpdate.expandAria(heading), t.popupCompactAria(t.appName));
      assert.equal(localizePopupMessage({ message: version, source_kind }), formatMessage(version));
      assert.ok(formatMessage(version).includes(version));
    }
  }
});

test("all three dictionaries expose matching keys and nonempty strings including device errors and all twelve avatars",()=>{
  const leaves=(value,prefix="")=>Object.entries(value).flatMap(([key,item])=>item&&typeof item==="object"&&!Array.isArray(item)?leaves(item,`${prefix}${key}.`):[[`${prefix}${key}`,item]]);
  const dictionaries=["zh-CN","zh-TW","en"].map(lang=>leaves(i18n(lang).t));
  const shape=dictionaries[0].map(([key,value])=>[key,typeof value]);
  for(const entries of dictionaries){
    assert.deepEqual(entries.map(([key,value])=>[key,typeof value]),shape);
    for(const [key,value] of entries){
      // Empty English "two days ago" intentionally uses the absolute month/day fallback.
      if(typeof value==="string" && key!=="timeTwoDaysAgo") assert.ok(value.trim(),key);
      if(typeof value==="function") assert.equal(typeof value("Contact", "12:00"),"string",key);
    }
  }
  for(const lang of ["zh-CN","zh-TW","en"]) assert.equal(Object.keys(i18n(lang).t.avatarLabels).length,12);
});

test("English dictionary leaves and interpolated UI text contain no untranslated Chinese",()=>{
  const visit=(value,path="")=>{
    for(const [key,item] of Object.entries(value)){
      const name=`${path}${key}`;
      if(typeof item==="string") assert.doesNotMatch(item,/[一-鿿]/u,name);
      else if(typeof item==="function") assert.doesNotMatch(item("Alice","Bob","Carol"),/[一-鿿]/u,name);
      else if(item&&typeof item==="object") visit(item,`${name}.`);
    }
  };
  visit(i18n("en").t);
});

test("backend input failures are translated and arbitrary/prototype error text uses a safe fallback",()=>{
  for(const lang of ["zh-CN","zh-TW","en"]){
    const ctx=i18n(lang);
    for(const code of ["autostart_change_failed","autostart_save_failed","autostart_restore_failed"]){
      assert.ok(ctx.t.backendErrors[code],`${lang}: ${code}`);
    }
    for(const raw of Object.keys(ctx.t.backendErrors)) assert.equal(ctx.localizeError(raw,"fallback"),ctx.t.backendErrors[raw]);
    for(const raw of ["__proto__","constructor","toString","C:/private/file.json",new Error("details")]) assert.equal(ctx.localizeError(raw,"fallback"),"fallback");
    assert.equal(ctx.localizeError("invalid_device_code","fallback"),ctx.t.myDevices.errors.invalid_device_code);
  }
  const en=i18n("en");
  for(const translated of Object.values(en.t.backendErrors)) assert.doesNotMatch(translated,/[一-鿿]/);
});

test("missing contacts, missing reminders and invalid schedules give a specific localized error", () => {
  const failures = [
    "未找到对应的提醒对象", "未找到该提醒",
    "请至少添加一个有效的提醒时间（HH:MM）", "请选择有效的日期（YYYY-MM-DD）",
    "请选择有效的时间（HH:MM）", "请选择有效的提醒时间",
    "invalid_update_reminder", "autostart_unavailable",
  ];
  for (const language of ["zh-CN", "zh-TW", "en"]) {
    const { localizeError } = i18n(language);
    for (const code of failures) {
      const message = localizeError(code, "fallback");
      assert.notEqual(message, "fallback", `${language} ${code}`);
      if (language === "en") assert.doesNotMatch(message, /[一-鿿]/u);
    }
    assert.doesNotMatch(localizeError("invalid_shortcut", "fallback"), /Option|Command/);
  }
});

test("date localization preserves leap days and invalid remote timestamps cannot crash rendering",()=>{
  assert.equal(i18n("en").localizeNextTrigger("2月29日 10:00"),"Feb 29 10:00");
  assert.equal(i18n("en").formatIsoDate("2028-02-29"),"Feb 29");
  for(const lang of ["zh-CN","zh-TW","en"]){
    const ctx=i18n(lang);
    for(const value of [NaN,Infinity,-Infinity,Number.MAX_SAFE_INTEGER]){
      assert.equal(ctx.formatEpochShort(value),"");
      assert.equal(ctx.formatEpochDateTime(value),"");
      assert.equal(ctx.formatPopupRelativeTime(value),"");
    }
    for(const value of ["2026-02-30","999999999-12-31","2026-13-01"]){
      assert.equal(ctx.formatIsoDate(value),value);
    }
  }
});

test("friend request and acceptance text preserves names and localizes every relationship",()=>{
  const name="小安 Alex 👋";
  const relationships={"zh-CN":["伴侣","家人","挚友"],"zh-TW":["伴侶","家人","摯友"],en:["their partner","family","a friend"]};
  for(const lang of ["zh-CN","zh-TW","en"]){
    const {friends}=i18n(lang).t;
    for(const [index,relation] of ["partner","family","friend"].entries()){
      const text=friends.popupRequest(name,relation);
      assert.ok(text.includes(name));assert.ok(text.includes(relationships[lang][index]));
      assert.doesNotMatch(text,/undefined|null/);
      assert.ok(friends.wantsToAdd(relation).includes(relationships[lang][index]));
    }
    assert.ok(friends.popupAccepted(name).includes(name));
  }
  const english=i18n("en").t.friends;
  assert.equal(english.badgeAria(1),"1 new friend request");
  assert.equal(english.badgeAria(2),"2 new friend requests");
});

test("all friend-request failure codes produce the selected language instead of exposing raw backend codes",()=>{
  for(const lang of ["zh-CN","zh-TW","en"]){
    const ctx=i18n(lang);
    assert.match(ctx.t.friends.errors.invalid_friend_code, /\bDPF2\b/);
    for(const code of ["invalid_friend_code","own_friend_code","friend_request_pending","friend_request_not_found","invalid_relation"]){
      assert.ok(ctx.t.friends.errors[code]);
      assert.equal(ctx.localizeError(code,"fallback"),ctx.t.friends.errors[code]);
    }
    assert.equal(ctx.localizeError("__proto__","fallback"),"fallback");
  }
});

const systemAck=(patch={})=>({id:"receipt-1",ref_id:"ping-1",title:"测试乙 已点击「知道啦」",peer_name:"测试乙",direction:"outgoing",kind:"instant",status:"acknowledged",timestamp_ms:1,detail:"对方已确认收到",...patch});

test("native peer acknowledgement titles are localized with the unchanged peer name",()=>{
  assert.equal(i18n("zh-CN").localizeHistoryTitle(systemAck()),"测试乙 已点击「知道啦」");
  assert.equal(i18n("zh-TW").localizeHistoryTitle(systemAck()),"测试乙 已點擊「知道啦」");
  assert.equal(i18n("en").localizeHistoryTitle(systemAck()),'测试乙 tapped "Got It"');
});

test("outgoing acknowledged and snoozed reminders keep their localized receipt titles", () => {
  const en = i18n("en");
  for (const kind of ["daily", "once", "instant"]) {
    assert.equal(en.localizeHistoryTitle(systemAck({ kind })), '测试乙 tapped "Got It"');
    assert.equal(en.localizeHistoryTitle(systemAck({
      kind,
      status: "snoozed",
      title: "测试乙 选择了稍后 15 分钟",
      detail: "将于 12:30 再次提醒",
    })), "测试乙 snoozed for 15 min");
  }
});

test("user message titles that resemble system receipts remain verbatim",()=>{
  for(const lang of ["zh-CN","zh-TW","en"]){
    const ctx=i18n(lang);
    for(const patch of [{direction:"incoming"},{status:"sent",detail:"立即发送给 测试乙"},{kind:"daily",status:"scheduled",detail:"发给 测试乙 · 下次 今天 11:00"},{detail:"已点击「知道啦」"},{peer_name:"Another person"},{title:"我说：测试乙 已点击「知道啦」"}]){
      const record=systemAck(patch);
      assert.equal(ctx.localizeHistoryTitle(record),record.title);
    }
  }
});

test("native snooze titles use the same strict metadata match",()=>{
  const record=systemAck({title:"测试乙 选择了稍后 10 分钟",status:"snoozed",detail:"将于 12:30 再次提醒"});
  assert.equal(i18n("zh-TW").localizeHistoryTitle(record),"测试乙 選擇了稍後 10 分鐘");
  assert.equal(i18n("en").localizeHistoryTitle(record),"测试乙 snoozed for 10 min");
  assert.equal(i18n("en").localizeHistoryTitle({...record,detail:"User text"}),record.title);
});

test("native snooze receipts preserve every actual duration and translate the matching fallback detail",()=>{
  for(const minutes of [1,5,10,15,30,60,120]){
    const record=systemAck({title:`测试乙 选择了稍后 ${minutes} 分钟`,status:"snoozed",detail:"将于 23:59 再次提醒"});
    for(const lang of ["zh-CN","zh-TW","en"]){
      const ctx=i18n(lang);
      const expected=ctx.t.historyDetail.peerSnoozedTitle("测试乙",minutes);
      assert.equal(ctx.localizeHistoryTitle(record),expected);
      assert.equal(ctx.localizeHistoryTitle({...record,detail:`将于 ${minutes} 分钟后 再次提醒`}),expected);
    }
  }
});

test("snooze-like user text, malformed durations, invalid times and mismatched fallbacks remain unchanged",()=>{
  const record=systemAck({title:"测试乙 选择了稍后 15 分钟",status:"snoozed",detail:"将于 12:30 再次提醒"});
  const patches=[
    {kind:"daily",status:"scheduled",detail:"发给 测试乙 · 下次 今天 11:00"},{direction:"incoming"},{status:"sent"},{peer_name:"Another person"},
    {detail:"将于 10 分钟后 再次提醒"},{detail:"将于 24:00 再次提醒"},{detail:"将于 12:60 再次提醒"},
    ...["0","121","015","15.5","١٥"].map(minutes=>({title:`测试乙 选择了稍后 ${minutes} 分钟`})),
    {title:"我说：测试乙 选择了稍后 15 分钟"},
  ];
  for(const lang of ["zh-CN","zh-TW","en"]){
    for(const patch of patches){
      const item={...record,...patch};
      assert.equal(i18n(lang).localizeHistoryTitle(item),item.title);
    }
  }
});

test("peer names with punctuation, emoji or receipt words are preserved without global replacement",()=>{
  const name='小安「知道啦」👋 已点击';
  const record=systemAck({peer_name:name,title:`${name} 已点击「知道啦」`});
  assert.equal(i18n("zh-TW").localizeHistoryTitle(record),`${name} 已點擊「知道啦」`);
  assert.equal(i18n("en").localizeHistoryTitle(record),`${name} tapped "Got It"`);
});


test("three-language interpolated messages preserve the same user placeholders",()=>{
  const functions=value=>Object.entries(value).flatMap(([key,item])=>typeof item==="function"?[[key,item]]:item&&typeof item==="object"?functions(item).map(([path,fn])=>[`${key}.${path}`,fn]):[]);
  const maps=["zh-CN","zh-TW","en"].map(lang=>new Map(functions(i18n(lang).t)));
  for(const [key]of maps[0]){
    const markers=maps.map(map=>{const text=map.get(key)("__FIRST__","__SECOND__","__THIRD__");assert.doesNotMatch(text,/undefined|null/,key);return ["__FIRST__","__SECOND__","__THIRD__"].filter(m=>text.includes(m));});
    assert.deepEqual(markers[1],markers[0],key);assert.deepEqual(markers[2],markers[0],key);
  }
});

test("expanded queue remaining badge is localized across all three languages",()=>{
  assert.equal(i18n("zh-CN").t.popupQueueRemaining(5),"还有 5 条");
  assert.equal(i18n("zh-TW").t.popupQueueRemaining(5),"還有 5 則");
  assert.equal(i18n("en").t.popupQueueRemaining(5),"5 more");
});

test("popup reply header replaces From X with Reply to original message across all three languages",()=>{
  assert.equal(i18n("zh-CN").localizePopupHeader("回复 记得喝水！","老公",false,false,"记得喝水！"),"回复 记得喝水！");
  assert.equal(i18n("zh-TW").localizePopupHeader("回复 记得喝水！","老公",false,false,"记得喝水！"),"回覆 记得喝水！");
  assert.equal(i18n("en").localizePopupHeader("回复 记得喝水！","老公",false,false,"记得喝水！"),"Reply to 记得喝水！");
  assert.equal(i18n("zh-CN").localizePopupHeader("回复 记得喝水！ · 稍后提醒","老公",true,false,"记得喝水！"),"回复 记得喝水！ · 稍后提醒");
  assert.equal(i18n("zh-TW").localizePopupHeader("回复 记得喝水！ · 稍后提醒","老公",true,false,"记得喝水！"),"回覆 记得喝水！ · 稍後提醒");
  assert.equal(i18n("en").localizePopupHeader("回复 记得喝水！ · 稍后提醒","老公",true,false,"记得喝水！"),"Reply to 记得喝水！ · Snoozed");
  assert.equal(i18n("en").localizeHistoryDetail("已回复"),"Replied");
  assert.equal(i18n("zh-TW").localizeHistoryDetail("已回复"),"已回覆");
  assert.equal(i18n("en").localizeHistoryDetail("回复 老公"),"Replied to 老公");
  assert.equal(i18n("zh-TW").localizeHistoryDetail("回复 老公"),"回覆 老公");
  assert.equal(i18n("en").localizeHistoryDetail("来自 老公 · 回复 记得喝水！"),"From 老公 · Reply to 记得喝水！");
  assert.equal(i18n("zh-TW").localizeHistoryDetail("来自 老公 · 回复 记得喝水！"),"來自 老公 · 回覆 记得喝水！");
  assert.equal(i18n("en").localizeHistoryDetail("已暂存待补发 · 来自 老公 · 回复 记得喝水！"),"Held for later · From 老公 · Reply to 记得喝水！");
});

test("history localization keeps native-looking separators in the peer name and quoted user text", () => {
  const peer = "Alex · 回复 Lin";
  const quote = "今晚\n计划 · 回复 Sam · 稍后提醒";
  const raw = `来自 ${peer} · 回复 ${quote}`;
  for (const language of ["zh-CN", "zh-TW", "en"]) {
    const { t, localizeHistoryDetail } = i18n(language);
    assert.equal(localizeHistoryDetail(raw, peer), t.historyDetail.fromPeerReply(peer, quote));
    assert.equal(localizeHistoryDetail(`已暂存待补发 · ${raw}`, peer), t.historyDetail.queued(t.historyDetail.fromPeerReply(peer, quote)));
    assert.equal(localizeHistoryDetail(`来自 ${peer}`, peer), t.fromPeer(peer));
  }
});

test("legacy reply headers preserve a quoted snooze suffix unless the notice is snoozed", () => {
  const quote = "周末见 · 稍后提醒";
  for (const language of ["zh-CN", "zh-TW", "en"]) {
    const { t, localizePopupHeader } = i18n(language);
    assert.equal(localizePopupHeader(`回复 ${quote}`, "Alex", false, false), t.popupReplyHeader(quote));
    assert.equal(localizePopupHeader(`回复 ${quote} · 稍后提醒`, "Alex", true, false), t.popupReplySnoozeHeader(quote));
  }
});
