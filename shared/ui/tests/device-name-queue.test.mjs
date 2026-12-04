import test from "node:test";
import assert from "node:assert/strict";
import { createDeviceNameQueue } from "../src/utils/deviceNameQueue.ts";
const tick = () => new Promise(resolve => setImmediate(resolve));

test("device autosave writes are serialized and adjacent Enter/blur saves share one command", async () => {
  const calls = [], pending = [];
  const queue = createDeviceNameQueue(name => { calls.push(name); return new Promise(resolve => pending.push(resolve)); });
  const first = queue.save("A"), duplicate = queue.save("A"), last = queue.save("B");
  assert.strictEqual(first, duplicate);assert.equal(queue.isPending(), true);
  await tick();assert.deepEqual(calls, ["A"]);
  pending.shift()({name:"A"});assert.deepEqual(await first, {name:"A"});
  await tick();assert.deepEqual(calls,["A","B"]);
  pending.shift()({name:"B"});assert.deepEqual(await last,{name:"B"});
  assert.equal(queue.isPending(),false);
});

test("returning to the old device name while an intermediate rename is pending keeps the final edit", async () => {
  const calls=[];let release;
  const queue=createDeviceNameQueue(name=>{calls.push(name);return calls.length===1?new Promise(resolve=>{release=resolve;}):Promise.resolve(name);});
  const first=queue.save("A"), middle=queue.save("B"), last=queue.save("A");
  await tick();release("A");
  assert.deepEqual(await Promise.all([first,middle,last]),["A","B","A"]);
  assert.deepEqual(calls,["A","B","A"]);assert.equal(queue.isPending(),false);
});

test("a failed device rename rejects its caller without dropping queued changes or blocking retry", async () => {
  const calls=[];
  const queue=createDeviceNameQueue(async name=>{calls.push(name);if(calls.length===1)throw new Error("write failed");return name;});
  const failed=queue.save("A"), next=queue.save("B");
  await assert.rejects(failed,/write failed/);assert.equal(await next,"B");
  assert.equal(await queue.save("A"),"A");assert.deepEqual(calls,["A","B","A"]);
  assert.equal(queue.isPending(),false);
});
