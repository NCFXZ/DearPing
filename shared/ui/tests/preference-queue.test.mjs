import test from "node:test";
import assert from "node:assert/strict";
import { createCoalescingToggleQueue, createPreferenceQueue } from "../src/utils/preferenceQueue.ts";

const deferred=()=>{let resolve,reject;const promise=new Promise((ok,fail)=>{resolve=ok;reject=fail;});return {promise,resolve,reject};};
const flush=()=>new Promise(resolve=>setImmediate(resolve));
const initial=()=>({theme_mode:"system",language:"zh-CN",dnd_enabled:false,auto_expand_popup:true});

test("rapid changes send ordered patches without a stale full-preferences overwrite",async()=>{
  const calls=[],gates=[deferred(),deferred()];let server=initial();
  const queue=createPreferenceQueue(initial(),async patch=>{
    const gate=gates[calls.length];calls.push(patch);await gate.promise;
    server={...server,...patch};return {preferences:{...server}};
  });
  const first=queue.save({theme_mode:"dark"}),second=queue.save({language:"en"});
  await flush();assert.deepEqual(calls,[{theme_mode:"dark"}]);
  // DND changes on another device while the first request is in flight.
  server.dnd_enabled=true;queue.observe({...server});
  gates[0].resolve();const saved=await first;
  assert.equal(saved.preferences.dnd_enabled,true);
  await flush();assert.deepEqual(calls,[{theme_mode:"dark"},{language:"en"}]);
  gates[1].resolve();const last=await second;
  assert.deepEqual(last.preferences,{...initial(),theme_mode:"dark",language:"en",dnd_enabled:true});
  assert.deepEqual(server,last.preferences);
});

test("a late request response cannot replace newer observed DND",async()=>{
  const gate=deferred();const queue=createPreferenceQueue(initial(),()=>gate.promise);
  const pending=queue.save({theme_mode:"dark"});await flush();
  queue.observe({...initial(),dnd_enabled:true});
  gate.resolve({preferences:{...initial(),theme_mode:"dark"}});
  assert.deepEqual((await pending).preferences,{...initial(),theme_mode:"dark",dnd_enabled:true});
});

test("failed patches reject individually and later changes still use current server preferences",async()=>{
  let server=initial(),calls=0;
  const queue=createPreferenceQueue(initial(),async patch=>{
    calls++;if(calls===1)throw new Error("disk failure");
    server={...server,...patch};return {preferences:{...server}};
  });
  const failed=queue.save({theme_mode:"dark"}),continued=queue.save({language:"en"});
  await assert.rejects(failed,/disk failure/);
  assert.deepEqual((await continued).preferences,{...initial(),language:"en"});
  assert.equal(calls,2);
});

test("coalescing toggle queue serializes OS writes, skips stale intermediate flips, and recovers after error",async()=>{
  const calls=[],gates=[deferred(),deferred(),deferred()];
  const applied=[],errors=[];
  const queue=createCoalescingToggleQueue(async enabled=>{
    const gate=gates[calls.length];calls.push(enabled);await gate.promise;
    if(calls.length===2)throw new Error("os denied");
    return {autostart_enabled:enabled};
  },{
    onSuccess(snap,val,hasPending){applied.push({snap,val,hasPending});},
    onError(err,hasPending){errors.push({msg:err.message,hasPending});},
  });

  // Rapid 3-click burst while first write is in flight -> executes first (false), coalesces (true, false) into single final (false).
  queue.toggle(false);
  queue.toggle(true);
  queue.toggle(false);
  await flush();
  assert.deepEqual(calls,[false]);
  gates[0].resolve();
  await flush();
  assert.deepEqual(calls,[false,false]);
  assert.equal(applied.length,1);
  assert.equal(applied[0].hasPending,true);
  gates[1].resolve();
  await queue.whenIdle();
  assert.equal(errors.length,1);
  assert.equal(errors[0].hasPending,false);

  // Subsequent toggle still works cleanly after an error.
  queue.toggle(true);
  await flush();
  gates[2].resolve();
  await queue.whenIdle();
  assert.deepEqual(calls,[false,false,true]);
  assert.equal(applied.at(-1).val,true);
  assert.equal(applied.at(-1).hasPending,false);
});
