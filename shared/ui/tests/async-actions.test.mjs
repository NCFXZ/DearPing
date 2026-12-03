import test from "node:test";
import assert from "node:assert/strict";
import { createAsyncActionRunner } from "../src/utils/asyncAction.ts";

test("a rejected reminder/delete command shows the failure, settles normally and allows retry", async () => {
  const run=createAsyncActionRunner(), busy=[], errors=[];
  const handlers={onBusy:value=>busy.push(value),onError:error=>errors.push(error.message)};
  assert.equal(await run(async()=>{throw new Error("write failed");},handlers),false);
  let retries=0;
  assert.equal(await run(async()=>{retries++;},handlers),true);
  assert.equal(retries,1);
  assert.deepEqual(errors,["write failed"]);
  assert.deepEqual(busy,[true,false,true,false]);
});

test("repeated actions while the native command is pending do not run another command or clear its busy state", async()=>{
  const run=createAsyncActionRunner(), busy=[];let resolve, calls=0;
  const handlers={onBusy:value=>busy.push(value),onError:()=>assert.fail()};
  const first=run(()=>{calls++;return new Promise(done=>{resolve=done;});},handlers);
  assert.equal(await run(async()=>{calls++;},handlers),false);
  assert.equal(calls,1);assert.deepEqual(busy,[true]);
  resolve();assert.equal(await first,true);assert.deepEqual(busy,[true,false]);
});
