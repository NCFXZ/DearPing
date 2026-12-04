import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { createHash } from "node:crypto";
import { SVG_COMPANION_CLIPS, SVG_COMPANION_FPS, svgCompanionFrameAt, svgCompanionInspectionFrames } from "../src/avatar/svgCompanionAnimation.ts";
const root=new URL("../src/assets/avatars/svg-companions/",import.meta.url);
const manifest=JSON.parse(readFileSync(new URL("manifest.json",root),"utf8"));
const read=name=>readFileSync(new URL(name,root),"utf8");

test("only the four requested SVG loops and their stills ship, with verifiable source hashes",()=>{
  assert.deepEqual(manifest.characters,["xiaobai","xiaojinmao"]);
  assert.deepEqual(manifest.activeStates,["idle","received"]);
  assert.equal(manifest.clips.length,4);
  assert.deepEqual(manifest.canvas,[640,640]);
  assert.equal(readdirSync(root).length,9);
  for(const clip of manifest.clips){
    const svg=read(clip.file);
    const viewport=clip.viewBox.join(' ');
    assert.equal(clip.viewBox[2],clip.viewBox[3]);
    for(const image of [svg,read(clip.still),...svgCompanionInspectionFrames(svg)]) assert.equal(image.match(/viewBox="([^"]+)"/)[1],viewport);
    assert.equal(createHash("sha256").update(svg).digest("hex"),clip.sha256);
    assert.equal(Buffer.byteLength(svg),clip.bytes);
    assert.equal(clip.sourceSha256.length,64);
    assert.equal(clip.frames,SVG_COMPANION_CLIPS[clip.id][clip.state].frames);
    assert.equal(clip.fps,SVG_COMPANION_FPS);
    assert.equal(clip.durationSeconds,clip.frames/60);
    assert(!/<(?:image|script|foreignObject)\b|\bhref\s*=|\bon\w+\s*=/.test(svg));
    assert(!/<animate\b/.test(read(clip.still)));
  }
});
test("all 572 frame intervals cover their 60fps loop without gaps or overlaps",()=>{
  let total=0;
  for(const clip of manifest.clips){
    const groups=[...read(clip.file).matchAll(/<g\b[^>]*data-frame="(\d+)"[^>]*>([\s\S]*?)<\/g>/g)];
    assert.equal(groups.length,clip.frames);total+=groups.length;
    const timings=groups.map(([_,index,body],position)=>{
      assert.equal(Number(index),position);
      const tag=body.match(/<animate\b[^>]*\/>/)[0];
      const attr=name=>tag.match(new RegExp(`${name}="([^"]+)"`))[1];
      assert.equal(attr("attributeName"),"visibility");assert.equal(attr("calcMode"),"discrete");assert.equal(attr("repeatCount"),"indefinite");
      assert(Math.abs(parseFloat(attr("dur"))-clip.frames/60)<1e-9);
      return {keys:attr("keyTimes").split(";").map(Number),values:attr("values").split(";")};
    });
    for(let frame=0;frame<clip.frames;frame++){
      const time=(frame+.5)/clip.frames;
      const visible=timings.map(t=>t.values[t.keys.findLastIndex(key=>key<=time)]==="visible");
      assert.equal(visible.filter(Boolean).length,1,`${clip.file} frame ${frame}`);assert(visible[frame]);
    }
  }
  assert.equal(total,572);
});
test("Goldie idle trims the lead-in and broken loop bridge to the continuous 80-frame original cycle",()=>{
  const svg=read("xiaojinmao-idle.svg"),still=read("xiaojinmao-idle-still.svg");
  assert.equal(svgCompanionInspectionFrames(svg).length,80);
  assert.equal(createHash("sha256").update(svg).digest("hex"),"400fcf22022da4da959e66a2091e08d1380fb5867eb79a762151803651ced2f1");
  assert.equal(createHash("sha256").update(still).digest("hex"),"46ff28ebdffab0523c16c9c8ec85349d0d03a10cac7d9d3aef856a504b8875bd");
});
test("exactly Xiaobai received and Xiaojinmao idle are mirrored, including thumbnails and inspection",()=>{
  for(const clip of manifest.clips){
    const expected=(clip.id==="xiaobai"&&clip.state==="received")||(clip.id==="xiaojinmao"&&clip.state==="idle");
    assert.equal(clip.mirrored,expected);
    const svg=read(clip.file),still=read(clip.still),frames=svgCompanionInspectionFrames(svg);
    assert.equal(frames.length,clip.frames);
    for(const text of [svg,still,...frames]){
      assert.equal((text.match(/translate\(640 0\) scale\(-1 1\)/g)??[]).length,expected?1:0);
    }
    for(const [index,frame] of frames.entries()) { assert(!/<animate\b|visibility=/.test(frame));assert(/<path\b/.test(frame),`${clip.file} ${index}`); }
    assert.deepEqual([...frames[0].matchAll(/<path\b[^>]*\/>/g)].map(m=>m[0]),[...still.matchAll(/<path\b[^>]*\/>/g)].map(m=>m[0]));
  }
});
test("SVG frame seeking is deterministic at boundaries and supports reverse scrubbing",()=>{
  for(const [id,states] of Object.entries(SVG_COMPANION_CLIPS)) for(const [state,clip] of Object.entries(states)){
    assert.equal(svgCompanionFrameAt(id,state,0),0);
    assert.equal(svgCompanionFrameAt(id,state,(clip.frames-1)/60),clip.frames-1);
    assert.equal(svgCompanionFrameAt(id,state,clip.frames/60),0);
    assert.equal(svgCompanionFrameAt(id,state,1/60),1);
    assert.equal(svgCompanionFrameAt(id,state,-1),0);
  }
});
