import test from "node:test";
import assert from "node:assert/strict";
import {
  macPopupFrames, macPopupFrameAt, macPopupLifecycleFrame, macPopupContentOffset,
  macPopupContentHeight, macPopupOpacity, macPopupCompactOpacity, macPopupPoseAt,
  sameMacPopupPose, macPopupShadow, advanceMacPopupSpring, referenceSmoothProgress,
  createMacPopupSpringPose, advanceMacPopupSpringPose, snapMacPopupSpringPose,
  applyMacPopupSpringImpulse, poseFromMacPopupSpring, macPopupSpringSettled,
  macPopupPinchFrame, macPopupCompactWingShift,
} from "../src/utils/macPopupMotion.ts";
import { cameraWingLayout, normalizePopupLayout } from "../src/utils/popupLayout.ts";
import { popupSpring } from "../src/utils/popupInteraction.ts";

test("Mac spring advances the same elapsed curve at 60Hz, 120Hz or after a stalled frame",()=>{
  for(const [response,damping]of [[380,.8],[420,.8],[450,1],[450,1.3]]){
    const spring=popupSpring(response,damping),initial={pos:.23,vel:-.4};
    const advance=(state,dt)=>advanceMacPopupSpring(state,1,spring.stiffness,spring.damping,dt);
    for(const elapsed of [.6,1.25,2]){
      const delayed={...initial};advance(delayed,elapsed);
      for(const count of [Math.round(elapsed*60),Math.round(elapsed*120),Math.round(elapsed*360)]){
        const regular={...initial};for(let i=0;i<count;i++)advance(regular,elapsed/count);
        assert.ok(Math.abs(regular.pos-delayed.pos)<1e-12);assert.ok(Math.abs(regular.vel-delayed.vel)<1e-11);
      }
      const split={...initial};advance(split,.04);advance(split,elapsed-.2);advance(split,.16);
      assert.ok(Math.abs(split.pos-delayed.pos)<1e-12);assert.ok(Math.abs(split.vel-delayed.vel)<1e-11);
      if(elapsed>=1.25){assert.ok(Math.abs(delayed.pos-1)<.0005);assert.ok(Math.abs(delayed.vel)<.005);}
    }
  }
});

test("a real delayed frame catches up instead of losing time at a 25ms cap",async()=>{
  const spring=popupSpring(450,1),state={pos:0,vel:0},started=performance.now();
  await new Promise(resolve=>setTimeout(resolve,240));
  const elapsed=(performance.now()-started)/1000;
  advanceMacPopupSpring(state,1,spring.stiffness,spring.damping,elapsed);
  assert.ok(state.pos>.8,`Only ${state.pos} of the spring advanced after ${elapsed}s`);
  assert.ok(state.pos<=1);assert.ok(state.vel>=0);
  const before={...state};advanceMacPopupSpring(state,1,spring.stiffness,spring.damping,0);
  assert.deepEqual(state,before);
});

const metrics = { maxWidth:128,gap:8,edge:12,maxHeight:32,capsuleHeight:32,minHeight:24,padding:8,avatar:24,leftGap:8,dot:6,rightGap:6,minText:12,radius:14,topRadius:6,expandedTop:19,expandedBottom:24,groupGap:10,plainGroupGap:32 };
test("fresh auto-full never reveals compact labels at any arrival progress",()=>{
  for(const content of [0,.01,.1,.5,.9,1])for(const presence of [0,.2,.7,1]){
    assert.equal(macPopupCompactOpacity("expanded",content,presence),0);
    assert.equal(macPopupCompactOpacity("closing",content,presence),0);
  }
});
test("Mac compact and full contents remain exclusive across opening, collapse and replacement",()=>{
  for(const content of [Number.MIN_VALUE,.000001,.01,.1,.5,.9,1]) {
    for(const presence of [0,.2,.8,1]) {
      assert.equal(macPopupCompactOpacity("expanded",content,presence),0);
      assert.equal(macPopupCompactOpacity("compact",content,presence),0);
      assert.equal(macPopupCompactOpacity("closing",content,presence),0);
    }
  }
  assert.equal(macPopupCompactOpacity("expanded",0,1),0);
  assert.equal(macPopupCompactOpacity("closing",0,1),0);
  assert.equal(macPopupCompactOpacity("compact",0,.8),.8);
  assert.equal(macPopupCompactOpacity("compact",0,1),1);
  assert.equal(macPopupCompactOpacity("compact",NaN,1),0);
});
test("every full-content smooth sample hands off to compact only at the zero endpoint",()=>{
  for(let elapsed=0;elapsed<=350;elapsed++) {
    const content=1-referenceSmoothProgress(elapsed,350);
    const compact=macPopupCompactOpacity("compact",content,1);
    assert.equal(compact*content,0);
    assert.equal(compact,elapsed===350?1:0);
  }
});
test("arrival and retargeted frames share one progress across all axes without multiplying two tracks",()=>{
  const layout=normalizePopupLayout({shape:"notch",top_inset:32,camera_width:185,camera_height:32});
  const frames=macPopupFrames(layout,{w:276,h:46,r:22},cameraWingLayout(layout,520,metrics,{left:74,right:65}),metrics,520,398,104,12,30);
  const start={frame:frames.origin,expanded:1,presence:0,preview:0},end={frame:frames.open,expanded:1,presence:1,preview:0};
  for(const p of [0,.01,.1,.25,.5,.9,1]){
    const pose=macPopupPoseAt(start,end,p);
    for(const key of Object.keys(frames.origin))assert.equal(pose.frame[key],frames.origin[key]+(frames.open[key]-frames.origin[key])*p);
    assert.equal(pose.presence,p);assert.equal(macPopupShadow(pose),p);
  }
  const current=macPopupPoseAt(start,end,.37),compact={frame:frames.closed,expanded:0,presence:1,preview:0};
  assert.deepEqual(macPopupPoseAt(current,compact,0),current);
  assert.deepEqual(macPopupPoseAt(current,compact,1),compact);
  assert.ok(sameMacPopupPose(current,{...current,frame:{...current.frame}}));
  assert.ok(!sameMacPopupPose(current,compact));
});

test("collapse and dismissal fade the single shadow continuously to zero without fading the black shell",()=>{
  const base={left:61,top:0,width:398,height:136,topRadius:19,bottomRadius:24};
  const full={frame:base,expanded:1,presence:1,preview:0};
  for(const goal of [{...full,expanded:0},{...full,presence:0}]){
    let previous=1;
    for(let i=0;i<=100;i++){
      const pose=macPopupPoseAt(full,goal,i/100),shadow=macPopupShadow(pose);
      assert.ok(shadow<=previous);assert.equal(shadow,1-i/100);previous=shadow;
      assert.equal(macPopupOpacity(true,pose.presence).shell,1);
    }
  }
  assert.equal(macPopupShadow({...full,expanded:0,preview:1}),1);
  assert.equal(macPopupShadow({...full,expanded:0,preview:.001}),.001);
});
test("one scalar drives the real notch closed frame, position and both radii without a seed phase", () => {
  const layout=normalizePopupLayout({shape:"notch",top_inset:32,camera_width:185,camera_height:32});
  const wings=cameraWingLayout(layout,520,metrics,{left:74,right:65});
  const frames=macPopupFrames(layout,{w:276,h:46,r:22},wings,metrics,520,398,124,12,30);
  assert.deepEqual(macPopupFrameAt(frames,0),{left:85.5,top:0,width:340,height:32,topRadius:6,bottomRadius:14});
  assert.deepEqual(macPopupFrameAt(frames,1),{left:61,top:0,width:398,height:156,topRadius:19,bottomRadius:24});
  for(const p of [.1,.25,.5,.8]){
    const frame=macPopupFrameAt(frames,p);
    for(const key of Object.keys(frame))assert.equal(frame[key],frames.closed[key]+(frames.open[key]-frames.closed[key])*p);
  }
});
test("plain and capsule frame interpolation preserve their existing safe content layouts", () => {
  const plain=macPopupFrames(normalizePopupLayout({shape:"plain"}),{w:133,h:32,r:14},null,metrics,520,398,124,12,30);
  assert.equal(plain.closed.width,133);assert.equal(plain.closed.height,32);assert.equal(plain.open.top,0);assert.equal(plain.open.height,124);
  const layout=normalizePopupLayout({shape:"capsule",top_inset:32,camera_width:185,camera_height:24,camera_top:8});
  const capsule=macPopupFrames(layout,{w:276,h:46,r:22},cameraWingLayout(layout,520,metrics,{left:74,right:65}),metrics,520,398,124,12,30);
  assert.equal(capsule.closed.top,4);assert.equal(capsule.closed.height,32);assert.equal(capsule.open.top,4);assert.equal(capsule.open.height,152);assert.equal(capsule.open.bottomRadius,30);
});
test("the independent smooth content transition reaches exact endpoints after the source 350ms", () => {
  assert.equal(referenceSmoothProgress(0,350),0);assert.equal(referenceSmoothProgress(350,350),1);
  let previous=0;for(let t=1;t<=350;t++){const p=referenceSmoothProgress(t,350);assert.ok(p>=previous&&p<=1);previous=p;}
  assert.ok(referenceSmoothProgress(175,350)>0&&referenceSmoothProgress(175,350)<1);
});


test("hover feedback gently expands four points per side and four points in height", () => {
  const layout=normalizePopupLayout({shape:"notch",top_inset:32,camera_width:185,camera_height:32});
  const frames=macPopupFrames(layout,{w:276,h:46,r:22},cameraWingLayout(layout,520,metrics,{left:74,right:65}),metrics,520,398,124,12,30);
  const preview=macPopupFrameAt(frames,0,{progress:1,width:8,height:4,stageWidth:520});
  assert.equal(preview.width,frames.closed.width+8);assert.equal(preview.height,frames.closed.height+4);
  assert.equal(preview.left,frames.closed.left-4);assert.equal(preview.top,0);
  assert.deepEqual(macPopupFrameAt(frames,1,{progress:1,width:8,height:4,stageWidth:520}),frames.open);
  const wide={...frames,closed:{...frames.closed,left:12,width:496}};
  const safe=macPopupFrameAt(wide,0,{progress:1,width:8,height:4,stageWidth:520});
  assert.ok(safe.left>=safe.topRadius);assert.ok(safe.left+safe.width+safe.topRadius<=520);
});

test("capsule open remains the same physical island and its content safety band fits the canvas", () => {
  for(const height of [24,28,32,37,40,48])for(const top of [0,8,16]){
    if(top+height>48)continue;
    const layout=normalizePopupLayout({shape:"capsule",top_inset:top+height,camera_width:112,camera_height:height,camera_top:top});
    const wings=cameraWingLayout(layout,520,metrics,{left:999,right:999});
    const frames=macPopupFrames(layout,{w:56,h:32,r:16},wings,metrics,520,398,158,12,30);
    assert.equal(frames.open.top,frames.closed.top);
    assert.ok(frames.open.top+layout.top_inset>=top+height);
    assert.ok(frames.open.top+frames.open.height<=224);
    assert.ok(frames.closed.top<=top&&frames.closed.top+frames.closed.height>=top+height);
  }
});


test("all Mac compact widths use the same small four-point side expansion", () => {
  for(const width of [133,267,340]) {
    const frames={rounded:false,closed:{left:(520-width)/2,top:0,width,height:32,topRadius:6,bottomRadius:14},open:{left:61,top:0,width:398,height:124,topRadius:19,bottomRadius:24}};
    const peek=macPopupFrameAt(frames,0,{progress:1,width:8,height:4,stageWidth:520,maxWidthRatio:1});
    assert.equal(peek.width,width+8);assert.equal(peek.left,frames.closed.left-4);assert.equal(peek.height,36);
  }
});


test("capsule hover expands symmetrically and its radius remains half its height", () => {
  const layout=normalizePopupLayout({shape:"capsule",top_inset:32,camera_width:112,camera_height:24,camera_top:8});
  const frames=macPopupFrames(layout,{w:132,h:32,r:16},cameraWingLayout(layout,520,metrics,{left:74,right:65}),metrics,520,398,124,12,30);
  const peek=macPopupFrameAt(frames,0,{progress:1,width:8,height:4,stageWidth:520,maxWidthRatio:1});
  assert.equal(peek.top,2);assert.equal(peek.height,36);assert.equal(peek.bottomRadius,18);assert.equal(frames.open.top,4);
});


test("arrival starts at the physical camera and full dismissal returns directly to that same origin", () => {
  for(const shape of ["plain","notch","capsule"]) {
    const layout=normalizePopupLayout({shape,top_inset:32,camera_width:shape==="capsule"?112:185,camera_height:shape==="capsule"?24:32,camera_top:shape==="capsule"?8:0});
    const wings=cameraWingLayout(layout,520,metrics,{left:74,right:65});
    const frames=macPopupFrames(layout,{w:155,h:32,r:14},wings,metrics,520,398,124,12,30);
    assert.deepEqual(macPopupLifecycleFrame(frames.closed,frames.origin,0),frames.origin);
    assert.deepEqual(macPopupLifecycleFrame(frames.closed,frames.origin,1),frames.closed);
    assert.deepEqual(macPopupLifecycleFrame(frames.open,frames.origin,0),frames.origin);
    assert.deepEqual(macPopupLifecycleFrame(frames.open,frames.origin,1),frames.open);
    const mid=macPopupLifecycleFrame(frames.open,frames.origin,.5);
    assert.equal(mid.width,(frames.origin.width+398)/2);
    assert.equal(mid.height,(frames.origin.height+frames.open.height)/2);
    assert.notDeepEqual(mid,frames.closed);
    assert.equal(frames.origin.width,layout.camera_width);
    assert.equal(frames.origin.height,layout.camera_height);
  }
});


test("dismissal freezes the currently visible arrival, peek or opening frame without a jump", () => {
  const layout=normalizePopupLayout({shape:"capsule",top_inset:32,camera_width:112,camera_height:24,camera_top:8});
  const frames=macPopupFrames(layout,{w:132,h:32,r:16},cameraWingLayout(layout,520,metrics,{left:74,right:65}),metrics,520,398,124,12,30);
  for(const visible of [macPopupLifecycleFrame(frames.closed,frames.origin,.35),
    macPopupFrameAt(frames,0,{progress:.6,width:8,height:4,stageWidth:520}),macPopupFrameAt(frames,.45)]) {
    assert.deepEqual(macPopupLifecycleFrame(visible,frames.origin,1),visible);
    assert.deepEqual(macPopupLifecycleFrame(visible,frames.origin,0),frames.origin);
    const midpoint=macPopupLifecycleFrame(visible,frames.origin,.5);
    assert.equal(midpoint.width,(visible.width+frames.origin.width)/2);
    assert.equal(midpoint.height,(visible.height+frames.origin.height)/2);
  }
});


test("camera-aware content never moves above its safe origin during the full transition", () => {
  for(const shape of ["notch","capsule"])for(const p of [0,.01,.1,.25,.5,.9,1]) {
    const layout=normalizePopupLayout({shape,top_inset:32,camera_width:112,camera_height:24,camera_top:8});
    assert.equal(macPopupContentOffset(layout,108,true,p),0);
    assert.equal(macPopupContentOffset(layout,108,false,p),0);
  }
  const plain=normalizePopupLayout({shape:"plain"});
  assert.equal(macPopupContentOffset(plain,92,true,0),-92);
  assert.equal(macPopupContentOffset(plain,92,true,.5),-46);
  assert.equal(macPopupContentOffset(plain,92,true,1),0);
});


test("Mac full heights follow intrinsic avatar/body rows and compact vertical padding", () => {
  assert.equal(macPopupContentHeight(92,88,12,12),116);
  assert.equal(macPopupContentHeight(92,88,0,12),104);
  assert.equal(macPopupContentHeight(92,112,0,12),124);
  assert.equal(macPopupContentHeight(92,124,0,12),136);
  assert.equal(macPopupContentHeight(92,124,12,12),148);
  assert.equal(macPopupContentHeight(92,88.2,0,12),104);
});

test("the tighter full shell ends at the content bottom and counts capsule safety exactly once", () => {
  for(const shape of ["plain","notch","capsule"]) {
    const layout=normalizePopupLayout({shape,top_inset:32,camera_width:shape==="capsule"?112:185,camera_height:shape==="capsule"?24:32,camera_top:shape==="capsule"?8:0});
    const innerHeight=macPopupContentHeight(92,88,shape==="plain"?12:0,12);
    const frames=macPopupFrames(layout,{w:155,h:32,r:14},cameraWingLayout(layout,520,metrics,{left:74,right:65}),metrics,520,398,innerHeight,12,30);
    assert.equal(frames.open.width,398);
    assert.equal(frames.open.top+frames.open.height,(shape==="plain"?0:32)+innerHeight);
  }
});


test("the Mac shell stays opaque all the way back to its origin while contents may fade", () => {
  assert.deepEqual(macPopupOpacity(false,0),{shell:0,content:0});
  for(const presence of [1,.9,.5,.1,.001,0]) {
    const opacity=macPopupOpacity(true,presence);
    assert.equal(opacity.shell,1);assert.equal(opacity.content,presence);
    assert.equal(macPopupOpacity(true,presence,.4).shell,1);
    assert.equal(macPopupOpacity(true,presence,.4).content,presence*.4);
  }
});

test("shared-parameter multi-axis spring matches scalar flight from rest and preserves velocity on retarget", () => {
  const layout = normalizePopupLayout({ shape: "notch", top_inset: 32, camera_width: 185, camera_height: 32 });
  const frames = macPopupFrames(layout, { w: 276, h: 46, r: 22 }, cameraWingLayout(layout, 520, metrics, { left: 74, right: 65 }), metrics, 520, 398, 104, 12, 30);
  const start = { frame: frames.origin, expanded: 1, presence: 0, preview: 0 };
  const goal = { frame: frames.open, expanded: 1, presence: 1, preview: 0 };
  const open = popupSpring(400, 0.76);
  const multi = createMacPopupSpringPose(start);
  const scalar = { pos: 0, vel: 0 };
  for (let i = 0; i < 20; i++) {
    advanceMacPopupSpringPose(multi, goal, open.stiffness, open.damping, 1 / 120);
    advanceMacPopupSpring(scalar, 1, open.stiffness, open.damping, 1 / 120);
    const actual = poseFromMacPopupSpring(multi, frames.rounded);
    const expected = macPopupPoseAt(start, goal, scalar.pos);
    for (const key of Object.keys(expected.frame)) {
      assert.ok(Math.abs(actual.frame[key] - expected.frame[key]) < 1e-9);
    }
    assert.ok(Math.abs(actual.presence - expected.presence) < 1e-9);
  }
  // Interrupt mid-flight toward compact: velocity carries over instead of zeroing out.
  const velBefore = multi.width.vel;
  assert.ok(velBefore > 100);
  const compactGoal = { frame: frames.closed, expanded: 0, presence: 1, preview: 0 };
  const close = popupSpring(400, 1);
  advanceMacPopupSpringPose(multi, compactGoal, close.stiffness, close.damping, 1 / 120);
  assert.ok(multi.width.vel > 0, "mid-flight retarget should carry forward momentum before smoothly curving back");
});

test("physical settle ends closing without a long sub-pixel tail and handles knock pulses safely", () => {
  const layout = normalizePopupLayout({ shape: "capsule", top_inset: 32, camera_width: 112, camera_height: 24, camera_top: 8 });
  const frames = macPopupFrames(layout, { w: 132, h: 32, r: 16 }, cameraWingLayout(layout, 520, metrics, { left: 74, right: 65 }), metrics, 520, 398, 124, 12, 30);
  const openGoal = { frame: frames.open, expanded: 1, presence: 1, preview: 0 };
  const closeGoal = { frame: frames.origin, expanded: 1, presence: 0, preview: 0 };
  const close = popupSpring(400, 1);
  const closing = createMacPopupSpringPose(openGoal);
  let closeMs = 0;
  for (let i = 1; i <= 200; i++) {
    advanceMacPopupSpringPose(closing, closeGoal, close.stiffness, close.damping, 0.005);
    if (macPopupSpringSettled(closing, closeGoal, true)) { closeMs = i * 5; break; }
  }
  assert.ok(closeMs > 350 && closeMs < 620, `expected brisk physical close settle, got ${closeMs}ms`);
  // Zero-distance close settles immediately.
  const alreadyOrigin = createMacPopupSpringPose(closeGoal);
  assert.ok(macPopupSpringSettled(alreadyOrigin, closeGoal, true));

  // Expanded knock pulse keeps top anchored on capsule & rebounds smoothly back to openGoal.
  const swap = popupSpring(350, 0.74);
  const expanded = createMacPopupSpringPose(openGoal);
  applyMacPopupSpringImpulse(expanded, { width: 92, left: -46, height: 68 });
  let maxExtraW = 0, settledMs = 0;
  for (let i = 1; i <= 150; i++) {
    advanceMacPopupSpringPose(expanded, openGoal, swap.stiffness, swap.damping, 0.005);
    const pose = poseFromMacPopupSpring(expanded, true);
    assert.equal(pose.frame.top, frames.open.top);
    maxExtraW = Math.max(maxExtraW, pose.frame.width - frames.open.width);
    if (macPopupSpringSettled(expanded, openGoal, false)) { settledMs = i * 5; break; }
  }
  assert.ok(maxExtraW > 1 && maxExtraW < 5, `expected subtle knock expansion, got ${maxExtraW}px`);
  assert.ok(settledMs > 100 && settledMs < 500, `expected quick knock settle, got ${settledMs}ms`);
  snapMacPopupSpringPose(expanded, openGoal);
  assert.ok(sameMacPopupPose(poseFromMacPopupSpring(expanded, true), openGoal));
});

test("compact pinch-morph frames preserve physical camera coverage across plain, notch and capsule", () => {
  for (const [shape, camW, camH, camTop] of [["plain", 0, 0, 0], ["notch", 185, 32, 0], ["capsule", 112, 24, 8]]) {
    const layout = normalizePopupLayout({ shape, top_inset: camTop + camH, camera_width: camW, camera_height: camH, camera_top: camTop });
    const wings = cameraWingLayout(layout, 520, metrics, { left: 82, right: 72 });
    const frames = macPopupFrames(layout, { w: 230, h: 32, r: shape === "capsule" ? 16 : 14 }, wings, metrics, 520, 398, 104, 12, 30);
    const pinch = macPopupPinchFrame(frames, layout);
    assert.ok(pinch.width < frames.closed.width, `${shape}: pinch must narrow slightly`);
    assert.ok(pinch.left > frames.closed.left, `${shape}: pinch must pull inward`);
    if (camW > 0) {
      assert.ok(pinch.left <= frames.origin.left, `${shape}: pinch must not uncover camera left`);
      assert.ok(pinch.left + pinch.width >= frames.origin.left + frames.origin.width, `${shape}: pinch must not uncover camera right`);
      assert.equal(pinch.top, frames.closed.top);
      assert.equal(pinch.height, frames.closed.height);
    } else {
      assert.equal(pinch.top, 0);
      assert.ok(pinch.height >= 24 && pinch.height <= frames.closed.height);
    }
    if (shape === "capsule") {
      assert.equal(pinch.bottomRadius, pinch.height / 2);
    }
  }
});

test("compact smooth reveal and wing shift preserve strict zero overlap and zero residual transform", () => {
  assert.equal(macPopupCompactOpacity("compact", 0, 1, 0), 0);
  assert.equal(macPopupCompactOpacity("compact", 0, 1, 0.5), 0.5);
  assert.equal(macPopupCompactOpacity("compact", 0.0001, 1, 1), 0);
  assert.equal(macPopupCompactOpacity("expanded", 0, 1, 1), 0);
  assert.equal(macPopupCompactOpacity("closing", 0, 1, 1), 0);
  assert.equal(macPopupCompactWingShift(0, 10), 10);
  assert.equal(macPopupCompactWingShift(0.5, 10), 5);
  assert.equal(macPopupCompactWingShift(1, 10), 0);
  assert.equal(macPopupCompactWingShift(1.1, 10), 0);
});

test("downward reply drawer extension fits cleanly inside the 520x308 canvas across plain, notch, and capsule", () => {
  const cases = [
    { shape: "plain", top_inset: 0, camera_width: 0, camera_height: 0, camera_top: 0 },
    { shape: "notch", top_inset: 48, camera_width: 185, camera_height: 38, camera_top: 0 },
    { shape: "capsule", top_inset: 48, camera_width: 112, camera_height: 36, camera_top: 10 },
  ];
  for (const cfg of cases) {
    const layout = normalizePopupLayout(cfg);
    const wings = cameraWingLayout(layout, 520, metrics, { left: 82, right: 72 });
    const baseContentH = 148;
    const replyDrawerH = 75;
    const base = macPopupFrames(layout, { w: 230, h: 32, r: cfg.shape === "capsule" ? 16 : 14 }, wings, metrics, 520, 448, baseContentH, 12, 30);
    const extended = macPopupFrames(layout, { w: 230, h: 32, r: cfg.shape === "capsule" ? 16 : 14 }, wings, metrics, 520, 448, baseContentH + replyDrawerH, 12, 30);
    // Top and horizontal bounds remain anchored; only height extends downward.
    assert.equal(extended.open.top, base.open.top, `${cfg.shape}: top must remain anchored`);
    assert.equal(extended.open.left, base.open.left, `${cfg.shape}: left must remain anchored`);
    assert.equal(extended.open.width, 448);
    assert.equal(extended.open.height, base.open.height + replyDrawerH);
    assert.ok(extended.open.left >= 19, `${cfg.shape}: left margin must clear top concave ear`);
    assert.ok(extended.open.left + extended.open.width <= 520 - 19, `${cfg.shape}: right margin must clear top concave ear`);
    assert.ok(extended.open.top + extended.open.height <= 308 - 20, `${cfg.shape}: bottom must leave shadow margin inside 308px canvas`);
  }
});
