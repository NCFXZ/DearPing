// Inspect and capture only this mounted installer. Never launch/install the app.
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync, mkdtempSync, rmSync, readlinkSync } from "node:fs";
import { resolve, join, dirname, basename } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import { createHash } from "node:crypto";
const root=resolve(dirname(fileURLToPath(import.meta.url)),"../..");
const dmg=resolve(process.argv[2]||"");
if(!dmg.endsWith(".dmg"))throw Error("Usage: node macos/tools/render-installer-review.mjs candidate.dmg [output-directory]");
const output=resolve(process.argv[3]||join(root,"release-artifacts",basename(dmg,".dmg"),"finder"));
mkdirSync(output,{recursive:true});
function run(command,args,options={}){
 const result=spawnSync(command,args,{encoding:"utf8",...options});
 if(result.error||result.status!==0)throw result.error||Error(`${command}: ${result.stderr}`);
 return result.stdout;
}
const mounted=run("hdiutil",["attach","-readonly","-nobrowse","-noautoopen","-plist",dmg]);
writeFileSync(join(output,"mount.plist"),mounted);
const mountInfo=JSON.parse(run("plutil",["-convert","json","-o","-","-"],{input:mounted}));
const mount=mountInfo["system-entities"].find(item=>item["mount-point"])["mount-point"];
const temporary=mkdtempSync(join(tmpdir(),"dearping-installer-review-"));
try{
 const app=join(mount,"DearPing.app");
 const info=JSON.parse(run("plutil",["-convert","json","-o","-",join(app,"Contents/Info.plist")]));
 const values=run("osascript",[join(root,"macos/packaging/review-window.applescript"),basename(mount)]).trim().split(",").map(value=>Number(value.trim()));
 const {geometry, version, layout, sha256: expectedBackground}=JSON.parse(readFileSync(join(root,"macos/packaging/installer-manifest.json")));
 const backgroundDigest=createHash("sha256").update(readFileSync(join(mount,".background/installer-background.png"))).digest("hex");
 if(backgroundDigest!==expectedBackground || layout.visibleTextLength!==0 || layout.arrowCount!==1)throw Error("Mounted artwork must match the verified text-free installer background");
 const applicationsLink=readlinkSync(join(mount,"Applications"));
 if(info.CFBundleShortVersionString!==version || basename(dmg)!==`DearPing_${version}_aarch64.dmg` || applicationsLink!=="/Applications")throw Error("Installer filename, bundle version or Applications link does not match the release");
 const finder={window_id:values[0],icon_size:values[1],text_size:values[2],app_center:values.slice(3,5),applications_center:values.slice(5,7),window_bounds:values.slice(7,11)};
 if(finder.icon_size!==geometry.iconSize||finder.app_center[0]!==geometry.appX||finder.app_center[1]!==geometry.iconY||finder.applications_center[0]!==geometry.targetX||finder.applications_center[1]!==geometry.iconY||values[9]-values[7]!==geometry.width||values[10]-values[8]!==geometry.height)throw Error(`Finder layout differs from design tokens: ${JSON.stringify(finder)}`);
 const executable=join(app,"Contents/MacOS/DearPing");
 const binary=readFileSync(executable);
 run("codesign",["--verify","--deep","--strict","--verbose=2",app]);
 const architecture=run("file",[executable]);
 const notices=["THIRD_PARTY_NOTICES.md","THIRD_PARTY_LICENSES.txt"].map(name=>({name,bytes:readFileSync(join(app,"Contents/Resources",name)).length}));
 const debugMarkers=["DEARPING_NATIVE_SMOKE_DIR", "DEARPING_DESKTOP_TRACE_DIR", "dp_test_popup_privacy"];
 if(info.CFBundleIdentifier!=="com.dearping.app"||!info.LSUIElement||info.LSMinimumSystemVersion!=="13.0"||!architecture.includes("arm64")||debugMarkers.some(marker=>binary.includes(Buffer.from(marker))))throw Error("Bundle metadata, architecture, or release-only checks failed");
 const helper=join(temporary,"capture-window");
 run("xcrun",["swiftc","-module-cache-path",join(tmpdir(),"dearping-installer-swift-cache"),join(root,"macos/tools/render-installer-window.swift"),"-o",helper]);
 run(helper,[String(finder.window_id),basename(mount),join(output,"finder-installer.png")]);
 const result={passed:true,candidate_only:true,app_launched:false,app_installed:false,dmg,sha256:createHash("sha256").update(readFileSync(dmg)).digest("hex"),finder,info:{identifier:info.CFBundleIdentifier,version:info.CFBundleShortVersionString,menu_bar_only:info.LSUIElement,minimum_system:info.LSMinimumSystemVersion},architecture,notices,applications_link:applicationsLink,signature_verified:true,debug_smoke_disabled:true,desktop_trace_disabled:true};
 result.background_sha256=backgroundDigest;
 result.background_visible_text_length=layout.visibleTextLength;
 writeFileSync(join(output,"installer-review.json"),JSON.stringify(result,null,2)+"\n");
 console.log(`PASS: real Finder layout, bundle signature/resources/release checks · ${join(output,"finder-installer.png")}`);
}finally{
 run("hdiutil",["detach",mount]);
 rmSync(temporary,{recursive:true,force:true});
}
