import test from "node:test";
import assert from "node:assert/strict";
import { samePopupNotification, popupActionStillApplies, popupHoverState, popupPointerIsOver, popupClickAction, popupSpring, readPopupSpringMetrics, readPopupInteractionMetrics, transitionPopupInteraction as step } from "../src/utils/popupInteraction.ts";

test("popup handoffs distinguish recurring occurrences and normalize the optional one-shot key",()=>{
  assert.ok(samePopupNotification({id:"a"},{id:"a",occurrence_key:null}));
  assert.ok(samePopupNotification({id:"a",occurrence_key:"morning"},{id:"a",occurrence_key:"morning"}));
  assert.ok(!samePopupNotification({id:"a",occurrence_key:"morning"},{id:"a",occurrence_key:"evening"}));
  assert.ok(!samePopupNotification({id:"a"},{id:"b"}));
  assert.ok(!samePopupNotification(null,{id:"a"}));
});

test("a late action cannot close or report errors on a replacement while its predecessor fades", () => {
  const first = { id: "reminder", occurrence_key: "morning" };
  const second = { id: "reminder", occurrence_key: "evening" };
  assert.equal(popupActionStillApplies(first, first), true);
  assert.equal(popupActionStillApplies(first, first, second), false);
  assert.equal(popupActionStillApplies(first, second), false);
  assert.equal(popupActionStillApplies(first, null, second), false);
});

const idle = () => ({ expanded: false, source: null, hovered: false });

test("hover previews, opens, and returns to the existing compact presentation after leaving", () => {
  let state = step(idle(), { type: "show", autoExpand: false });
  state = step(state, { type: "enter" });
  assert.equal(popupHoverState(state), "preview");
  state = step(state, { type: "hover-open" });
  assert.deepEqual(state, { expanded: true, source: "hover", hovered: true });
  assert.equal(popupHoverState(state), "expanded");
  state = step(state, { type: "leave" });
  state = step(state, { type: "hover-close" });
  assert.deepEqual(state, idle());
});

test("a short hover cannot be expanded by a stale timer after the pointer has left", () => {
  const left = step(step(idle(), { type: "enter" }), { type: "leave" });
  assert.strictEqual(step(left, { type: "hover-open" }), left);
  const outside = step(step(idle(), { type: "enter" }), { type: "collapse" });
  assert.deepEqual(outside, idle());
  assert.strictEqual(step(outside, { type: "hover-open" }), outside);
});

test("automatic and explicit expansions persist on mouse leave; clicking a hover expansion pins it", () => {
  for (const initial of [step(idle(), { type: "show", autoExpand: true }), step(idle(), { type: "click" }),
    step(step(step(idle(), { type: "enter" }), { type: "hover-open" }), { type: "click" })]) {
    const left = step(initial, { type: "leave" });
    assert.equal(step(left, { type: "hover-close" }).expanded, true);
    assert.notEqual(left.source, "hover");
    assert.deepEqual(step(left, { type: "collapse" }), idle());
  }
});

test("menu and in-flight action guards suppress outside, escape and hover contraction", () => {
  const hovering = step(step(idle(), { type: "enter" }), { type: "hover-open" });
  const left = step(hovering, { type: "leave" });
  assert.strictEqual(step(left, { type: "collapse" }, true), left);
  assert.strictEqual(step(left, { type: "hover-close" }, true), left);
  assert.deepEqual(step(left, { type: "hover-close" }, false), idle());
});

test("a new arrival resets an old hover or pinned expansion without inheriting its timers", () => {
  const previous = step(idle(), { type: "click" });
  const next = step(previous, { type: "show", autoExpand: false });
  assert.deepEqual(next, idle());
  assert.strictEqual(step(next, { type: "hover-close" }), next);
  const oldHover = step(step(step(idle(), { type: "enter" }), { type: "hover-open" }), { type: "leave" });
  const continuedQueue = step(oldHover, { type: "show", autoExpand: true });
  assert.deepEqual(continuedQueue, { expanded: true, source: "auto", hovered: false });
  assert.strictEqual(step(continuedQueue, { type: "hover-close" }), continuedQueue);
});

test("hover timing tokens accept both authored milliseconds and production CSS seconds", () => {
  const metrics = (seconds) => readPopupInteractionMetrics({ getPropertyValue: key => ({
    "--island-hover-open-delay": seconds ? ".3s" : "300ms",
    "--island-hover-close-delay": seconds ? ".1s" : "100ms",
    "--island-hover-grow-x": "26px", "--island-hover-grow-y": "8px",
  })[key] ?? "" });
  assert.deepEqual(metrics(false), { openDelay: 300, closeDelay: 100, growWidth: 26, growHeight: 8 });
  assert.deepEqual(metrics(true), metrics(false));
});

test("Mac expanded notifications persist after pointer exit until an outside action", () => {
  for(const initial of [step(idle(),{type:"show",autoExpand:true},false,true),step(idle(),{type:"click"},false,true)]) {
    const left=step(step(initial,{type:"enter"},false,true),{type:"leave"},false,true);
    assert.equal(left.expanded,true);
    assert.strictEqual(step(left,{type:"hover-close"},false,true),left);
    assert.strictEqual(step(left,{type:"collapse"},true,true),left);
    assert.deepEqual(step(left,{type:"collapse"},false,true),idle());
  }
});


test("referenced unit-mass springs provide a gentle open bounce and a non-bouncing close", () => {
  const sample = spring => { let x=0, velocity=0, maximum=0; const dt=1/240;
    for(let i=0;i<480;i++){velocity+=(-spring.stiffness*(x-1)-spring.damping*velocity)*dt;x+=velocity*dt;maximum=Math.max(maximum,x);}
    return {x,maximum}; };
  const opening=sample(popupSpring(420,0.8)), closing=sample(popupSpring(450,1));
  assert.ok(opening.maximum>1.005&&opening.maximum<1.05);
  assert.ok(closing.maximum<=1.000001);
  assert.ok(Math.abs(opening.x-1)<0.00001&&Math.abs(closing.x-1)<0.00001);
  assert.equal(popupSpring(0,0.8),null);
  const parsed=readPopupSpringMetrics({getPropertyValue:key=>({
    "--island-spring-interaction-response":".36s","--island-spring-interaction-damping":"0.76",
    "--island-spring-open-response":"400ms","--island-spring-open-damping":"0.76",
    "--island-spring-close-response":".4s","--island-spring-close-damping":"1",
    "--island-spring-swap-response":".35s","--island-spring-swap-damping":"0.74",
  })[key]??""});
  assert.deepEqual(parsed,{
    interaction:popupSpring(360,0.76), open:popupSpring(400,0.76),
    close:popupSpring(400,1), swap:popupSpring(350,0.74),
  });
});


test("the restored preview growth is isolated from the legacy Windows hover metrics", () => {
  const style={getPropertyValue:key=>({"--island-hover-grow-x":"0px","--island-hover-grow-y":"0px", "--island-macos-hover-grow-x":"8px","--island-macos-hover-grow-y":"4px"})[key]??""};
  assert.equal(readPopupInteractionMetrics(style).growWidth,0);
  assert.equal(readPopupInteractionMetrics(style).growHeight,0);
  assert.equal(readPopupInteractionMetrics(style,true).growWidth,8);
  assert.equal(readPopupInteractionMetrics(style,true).growHeight,4);
});


test("compact pointer exits never retract a new Mac explicit expansion", () => {
  const compactLeft=step(step(idle(),{type:"enter"},false,true),{type:"leave"},false,true);
  const clicked=step(compactLeft,{type:"click"},false,true);
  assert.deepEqual(clicked,{expanded:true,source:"click",hovered:false});
  assert.strictEqual(step(clicked,{type:"hover-close"},false,true),clicked);
  const left=step(step(clicked,{type:"enter"},false,true),{type:"leave"},false,true);
  assert.strictEqual(step(left,{type:"click"},false,true),left);
  assert.strictEqual(step(left,{type:"hover-close"},false,true),left);
});


test("Mac hover stays a private peek even after a legacy automatic-open deadline", () => {
  const entered=step(idle(),{type:"enter"},false,true);
  assert.equal(popupHoverState(entered),"preview");
  assert.strictEqual(step(entered,{type:"hover-open"},false,true),entered);
  const clicked=step(entered,{type:"click"},false,true);
  assert.equal(clicked.expanded,true);assert.equal(clicked.source,"click");
  const left=step(clicked,{type:"leave"},false,true);
  assert.strictEqual(step(left,{type:"hover-close"},false,true),left);
});

test("native canvas hover rejects transparent margins, outside windows and malformed coordinates", () => {
  let called=0;const shell=(x,y)=>{called++;return x>=180&&x<=340&&y>=0&&y<=36;};
  assert.equal(popupPointerIsOver({x:200,y:20,inside_window:true},shell),true);
  assert.equal(popupPointerIsOver({x:10,y:20,inside_window:true},shell),false);
  assert.equal(called,2);
  for(const pointer of [{x:200,y:20,inside_window:false},{x:NaN,y:0,inside_window:true},{x:200,y:Infinity,inside_window:true}])assert.equal(popupPointerIsOver(pointer,shell),false);
  assert.equal(called,2);
});


test("whole-shell clicks open once and only expanded outside clicks request contraction", () => {
  assert.deepEqual(popupClickAction("compact",true),{type:"click"});
  assert.equal(popupClickAction("compact",false),null);
  assert.equal(popupClickAction("expanded",true),null);
  assert.deepEqual(popupClickAction("expanded",false),{type:"collapse"});
  assert.equal(popupClickAction("closing",true),null);
  const expanded=step(idle(),popupClickAction("compact",true),false,true);
  assert.equal(popupClickAction(expanded.expanded?"expanded":"compact",true),null);
});
