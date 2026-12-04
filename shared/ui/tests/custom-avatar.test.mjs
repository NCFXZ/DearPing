import test from "node:test";
import assert from "node:assert/strict";
import { AvatarUploadError, MAX_GIF_BYTES, avatarImageDimensions, customAvatarSource, prepareCustomAvatar, validateAvatarFile } from "../src/avatar/customAvatar.ts";

test("avatar uploads accept the supported raster formats up to 10MB",()=>{
  for(const type of ["image/png","image/jpeg","image/webp"]) assert.doesNotThrow(()=>validateAvatarFile({type,size:10*1024*1024}));
});
test("GIF avatars keep their animation, so they must fit the synced avatar bound",()=>{
  assert.doesNotThrow(()=>validateAvatarFile({type:"image/gif",size:MAX_GIF_BYTES}));
  assert.throws(()=>validateAvatarFile({type:"image/gif",size:MAX_GIF_BYTES+1}),err=>err instanceof AvatarUploadError&&err.reason==="gifTooLarge");
  const largest="data:image/gif;base64,"+Buffer.concat([gifHeader(512,512),Buffer.alloc(MAX_GIF_BYTES-10)]).toString("base64");
  assert.equal(customAvatarSource(largest),largest);
});
test("invalid, empty and oversized avatar files are rejected with the correct feedback",()=>{
  for(const [file,reason] of [[{type:"image/svg+xml",size:50},"unsupported"],[{type:"image/png",size:0},"unreadable"],[{type:"image/jpeg",size:10*1024*1024+1},"tooLarge"]]) {
    assert.throws(()=>validateAvatarFile(file),err=>err instanceof AvatarUploadError && err.reason===reason);
  }
});
test("custom avatars only render embedded supported raster images",()=>{
  for(const [type,bytes] of fixtures()) { const data=`data:image/${type};base64,${Buffer.from(bytes).toString("base64")}`;assert.equal(customAvatarSource(data),data); }
  for(const value of [null,"","https://example.com/avatar.jpg","data:image/svg+xml;base64,YWJj","data:image/png;base64,<script>"]) assert.equal(customAvatarSource(value),null);
});

test("remote avatars reject active URLs, SVG payloads and oversized data before image decoding",()=>{
  for(const value of ["javascript:alert(1)","file:///C:/private.png","data:text/html;base64,PHNjcmlwdD4=","data:image/svg+xml;base64,PHN2Zz4=","data:image/png;base64,"+"A".repeat(512*1024)]) assert.equal(customAvatarSource(value),null);
  const bounded="data:image/png;base64,"+Buffer.from(pngHeader(512,512)).toString("base64");
  assert.equal(customAvatarSource(bounded),bounded);
});


function pngHeader(width,height){
  const b=Buffer.alloc(24);b.set([137,80,78,71,13,10,26,10]);b.writeUInt32BE(13,8);b.write("IHDR",12);b.writeUInt32BE(width,16);b.writeUInt32BE(height,20);return b;
}
function gifHeader(width,height){
  const b=Buffer.alloc(10);b.write("GIF89a",0);b.writeUInt16LE(width,6);b.writeUInt16LE(height,8);return b;
}
function fixtures(){
  const jpeg=Buffer.from([0xff,0xd8,0xff,0xe1,0,4,0,0,0xff,0xc0,0,11,8,0,2,0,3,1,1,0x11,0]);
  const webp=Buffer.alloc(30);webp.write("RIFF",0);webp.write("WEBP",8);webp.write("VP8X",12);webp[24]=2;webp[27]=1;
  return [["png",pngHeader(3,2)],["jpeg",jpeg],["webp",webp],["gif",gifHeader(3,2)]];
}

test("raster dimensions are read before decoding and JPEG metadata segments remain bounded",()=>{
  for(const [type,bytes]of fixtures())assert.deepEqual(avatarImageDimensions(bytes,type),{width:3,height:2});
  for(const bytes of [[0xff,0xd8,0xff,0xe1,0,1],[0xff,0xd8,0xff,0xe1,0xff,0xff],[0xff,0xd8,0xff,0xff]])assert.equal(avatarImageDimensions(Uint8Array.from(bytes),"jpeg"),null);
  const lossless=Buffer.alloc(25);lossless.write("RIFF",0);lossless.write("WEBP",8);lossless.write("VP8L",12);lossless[20]=0x2f;
  assert.deepEqual(avatarImageDimensions(lossless,"webp"),{width:1,height:1});
});

test("fake rasters, zero size and oversized compressed-image dimensions never reach an image decoder",async()=>{
  const data=(type,bytes)=>`data:image/${type};base64,${Buffer.from(bytes).toString("base64")}`;
  for(const value of [data("png",Buffer.from("<svg onload=alert(1)></svg>")),data("jpeg",pngHeader(2,2)),data("png",pngHeader(0,1)),data("png",pngHeader(100000,100000)),"data:image/png;base64,YWJj",{length:3}])assert.equal(customAvatarSource(value),null);
  const file=new File([pngHeader(100000,100000)],"oversized.png",{type:"image/png"});
  await assert.rejects(prepareCustomAvatar(file),err=>err instanceof AvatarUploadError&&err.reason==="unreadable");
});
