import test from "node:test";
import assert from "node:assert/strict";
import { subscribeWithInitial } from "../src/utils/subscribeWithInitial.ts";

function deferred() {
  let resolve, reject;
  const promise = new Promise((ok, fail) => { resolve = ok; reject = fail; });
  return {promise, resolve, reject};
}
const flush = () => new Promise(resolve => setImmediate(resolve));

test("late initial popup state cannot restore a notification already dismissed by an event", async () => {
  const initial = deferred(), values = [];
  let emit;
  const stop = subscribeWithInitial([async receive => { emit = receive; return () => {}; }], () => initial.promise, value => values.push(value));
  await flush();
  emit(null);
  initial.resolve({id:"already-read"});
  await flush();
  assert.deepEqual(values, [null]);
  stop();
});

test("StrictMode teardown cleans up asynchronous listeners that register after unmount", async () => {
  let liveListeners = 0, called = 0;
  for(let i=0;i<500;i++) {
    const registration = deferred();
    let emit;
    const stop = subscribeWithInitial([receive => { emit = receive; return registration.promise; }], async()=>"initial", ()=>called++);
    stop();
    liveListeners++;
    registration.resolve(()=>liveListeners--);
    emit("late event");
    stop();
  }
  await flush();
  assert.equal(liveListeners, 0);
  assert.equal(called, 0);
});

test("all listeners are registered before reading state and active events still flow", async () => {
  const registrations = [deferred(), deferred()], emits = [], received = [];
  let loads=0, cleaned=0;
  const stop = subscribeWithInitial(registrations.map(reg => receive => { emits.push(receive); return reg.promise; }), async()=>{loads++;return "initial";}, value=>received.push(value));
  registrations[0].resolve(()=>cleaned++);
  await flush();
  assert.equal(loads,0);
  registrations[1].resolve(()=>cleaned++);
  await flush();
  emits[0]("next");
  assert.deepEqual(received,["initial","next"]);
  stop();stop();emits[1]("after cleanup");
  assert.equal(cleaned,2);
  assert.deepEqual(received,["initial","next"]);
});

test("registration and initial-load rejections are handled and successful listeners still clean up", async()=>{
  const errors=[];let cleaned=0;
  const stop = subscribeWithInitial([async()=>{throw new Error("registration");},async()=>()=>cleaned++],async()=>{throw new Error("load");},()=>assert.fail(),error=>errors.push(error.message));
  await flush();
  assert.deepEqual(errors,["registration","load"]);
  stop();assert.equal(cleaned,1);
});

test("initial state can retry once without waiting for an unrelated notification", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let reads = 0, value;
  const stop = subscribeWithInitial([], async () => {
    if (++reads === 1) throw new Error("temporarily unavailable");
    return "ready";
  }, next => { value = next; }, undefined, 500);
  await flush();
  assert.equal(reads, 1);
  t.mock.timers.tick(500);
  await flush();
  assert.equal(value, "ready");
  stop();
});

test("a state event cancels a scheduled initial-state retry", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let emit, reads = 0, value;
  const stop = subscribeWithInitial([async receive => {
    emit = receive;
    return () => {};
  }], async () => {
    reads++;
    throw new Error("temporarily unavailable");
  }, next => { value = next; }, undefined, 500);
  await flush();
  emit("current");
  t.mock.timers.tick(500);
  await flush();
  assert.equal(reads, 1);
  assert.equal(value, "current");
  stop();
});
