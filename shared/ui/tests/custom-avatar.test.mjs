import test from "node:test";
import assert from "node:assert/strict";
import { AvatarUploadError, customAvatarSource, validateAvatarFile } from "../src/avatar/customAvatar.ts";

test("avatar uploads accept the supported raster formats up to 10MB",()=>{
  for(const type of ["image/png","image/jpeg","image/webp"]) assert.doesNotThrow(()=>validateAvatarFile({type,size:10*1024*1024}));
});
test("invalid, empty and oversized avatar files are rejected with the correct feedback",()=>{
  for(const [file,reason] of [[{type:"image/svg+xml",size:50},"unsupported"],[{type:"image/png",size:0},"unreadable"],[{type:"image/jpeg",size:10*1024*1024+1},"tooLarge"]]) {
    assert.throws(()=>validateAvatarFile(file),err=>err instanceof AvatarUploadError && err.reason===reason);
  }
});
test("custom avatars only render embedded supported raster images",()=>{
  for(const type of ["png","jpeg","webp"]) { const data=`data:image/${type};base64,YWJj`;assert.equal(customAvatarSource(data),data); }
  for(const value of [null,"","https://example.com/avatar.jpg","data:image/svg+xml;base64,YWJj","data:image/png;base64,<script>"]) assert.equal(customAvatarSource(value),null);
});

test("remote avatars reject active URLs, SVG payloads and oversized data before image decoding",()=>{
  for(const value of ["javascript:alert(1)","file:///C:/private.png","data:text/html;base64,PHNjcmlwdD4=","data:image/svg+xml;base64,PHN2Zz4=","data:image/png;base64,"+"A".repeat(512*1024)]) assert.equal(customAvatarSource(value),null);
  const bounded="data:image/png;base64,"+"A".repeat(192*1024);
  assert.equal(customAvatarSource(bounded),bounded);
});
