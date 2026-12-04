import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";
import { createHash } from "node:crypto";
import { PORTRAIT_FPS, PORTRAIT_ATLAS, PORTRAIT_CLIPS, PortraitAnimator, inspectPortraitAt, portraitSeed } from "../src/avatar/portraitAnimation.ts";
import { readPortraitMotion } from "../src/avatar/portraitTokens.ts";
const css = readFileSync(new URL("../src/styles.css", import.meta.url), "utf8");
const motion = readPortraitMotion({ getPropertyValue: key => css.match(new RegExp(`${key}:\\s*([^;]+);`))?.[1] ?? "" });
const make = (extra = {}) => new PortraitAnimator({motion, seed:0.3, random:()=>0, ...extra});

test("production CSS time-unit minification preserves every portrait animation duration", () => {
  const getPropertyValue = key => css.match(new RegExp(`${key}:\\s*([^;]+);`))?.[1] ?? "";
  const optimized = readPortraitMotion({ getPropertyValue: key => {
    const value = getPropertyValue(key).trim();
    return value.endsWith("ms") ? `${parseFloat(value) / 1000}s` : value;
  } });
  assert.deepEqual(optimized, motion);
  assert.equal(optimized.inhale, 1.8);
  assert.equal(optimized.headLag, 0.12);
  const mixed = readPortraitMotion({ getPropertyValue: key => key === "--portrait-inhale" ? "1.8s" : getPropertyValue(key) });
  assert.deepEqual(mixed, motion);
});

test("missing or invalid portrait time units still fail explicitly", () => {
  for (const value of ["", "1800", "1.8sec", "Infinitys", "NaNms", "1.8s trailing"]) {
    assert.throws(() => readPortraitMotion({ getPropertyValue: key => key === "--portrait-inhale" ? value
      : css.match(new RegExp(`${key}:\\s*([^;]+);`))?.[1] ?? "" }), /Missing portrait token: inhale/);
  }
});

test("idle breathing is continuous, visible, and head/chest do not scale together",()=>{
  assert.equal(PORTRAIT_FPS,60);
  const a=make();const frames=Array.from({length:721},(_,i)=>a.sampleAt(i/PORTRAIT_FPS));
  assert(Math.max(...frames.map(s=>s.headY))-Math.min(...frames.map(s=>s.headY))>0.014);
  assert(Math.max(...frames.map(s=>s.bodyScaleY))-Math.min(...frames.map(s=>s.bodyScaleY))>0.047);
  assert(frames.some(s=>s.action==="blink"));assert(frames.some(s=>Math.abs(s.headRoll)>0.1));
  assert(frames.every(s=>["idle","blink"].includes(s.action)&&s.frame>=0&&s.frame<=16));
  for(let i=1;i<frames.length;i++) {
    assert(Math.abs(frames[i].headY-frames[i-1].headY)<0.001);
    assert(Math.abs(frames[i].bodyScaleY-frames[i-1].bodyScaleY)<0.002);
  }
  assert.notEqual(make({seed:0.8}).sampleAt(1).headY,make().sampleAt(1).headY);
});
test("reduced motion freezes all movement",()=>{
  const a=make({reducedMotion:true});
  const neutral={frame:0,action:"idle",breath:0,headX:0,headY:0,headRoll:0,bodyScaleX:1,bodyScaleY:1};
  for(const t of [0,.4,2,30])assert.deepEqual(a.sampleAt(t),neutral);
});
test("idle inspector agrees when scrubbing backwards and forwards",()=>{
  const seed=portraitSeed("girl_warm"), pose=inspectPortraitAt(2.4,motion,seed);
  inspectPortraitAt(5,motion,seed);assert.deepEqual(inspectPortraitAt(2.4,motion,seed),pose);
});
test("ten actors ship only small idle atlases with seamless blink boundaries",()=>{
  const manifest=JSON.parse(readFileSync(new URL("../../assets/avatars/animation-generation-idle-2026-12-02.json",import.meta.url),"utf8").replace(/^\uFEFF/,""));
  const audit=JSON.parse(readFileSync(new URL("../../assets/avatars/animation-validation-2026-12-02.json",import.meta.url),"utf8").replace(/^\uFEFF/,""));
  assert.equal(manifest.characters.length,10);assert.deepEqual(manifest.activeStates,["idle"]);
  assert.equal(PORTRAIT_ATLAS.frameCount,17);assert.deepEqual(Object.keys(PORTRAIT_CLIPS),["blink"]);
  for(const actor of manifest.characters){
    const file=new URL(`../src/assets/avatars/animations/${actor.id}-60fps.jpg`,import.meta.url);
    assert(existsSync(file));const report=audit.actors.find(r=>r.id===actor.id);assert(report);
    assert.equal(createHash("sha256").update(readFileSync(file)).digest("hex").toUpperCase(),report.sha256,actor.id);
    assert.equal(report.fps,60);assert.equal(report.frames,17);assert.equal(report.previewFrames,244);
    assert(new Set(report.blinkPixelHashes).size>=9,actor.id);
    assert(report.neutralMeanAbsoluteError<=0.2,actor.id);
    assert.equal(report.width,1920);assert.equal(report.height,960);assert.deepEqual(report.activeStates,["idle"]);
  }
});
