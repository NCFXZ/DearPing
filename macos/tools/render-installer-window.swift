// Screenshot only the explicitly selected mounted installer Finder window.
// Existing screen-capture access is required; this tool never requests it.
import AppKit
import CoreGraphics

func fail(_ message:String)->Never {fputs("Installer window: \(message)\n",stderr);exit(1)}
guard CommandLine.arguments.count==4,let id=UInt32(CommandLine.arguments[1]) else {fail("Usage: render-installer-window window-id expected-title output.png")}
guard CGPreflightScreenCaptureAccess() else {fail("Existing screen-capture access is unavailable; no permission requested")}
let expected=CommandLine.arguments[2]
let windows=CGWindowListCopyWindowInfo(.optionOnScreenOnly,kCGNullWindowID) as? [[String:Any]] ?? []
guard let selected=windows.first(where:{($0[kCGWindowNumber as String] as? UInt32)==id}),
      let owner=selected[kCGWindowOwnerPID as String] as? Int,
      NSRunningApplication(processIdentifier:pid_t(owner))?.bundleIdentifier=="com.apple.finder",
      selected[kCGWindowName as String] as? String==expected else {fail("Selected window is not the mounted installer Finder window")}
let capture=Process();capture.executableURL=URL(fileURLWithPath:"/usr/sbin/screencapture")
capture.arguments=["-x","-o","-l",String(id),CommandLine.arguments[3]]
try capture.run();capture.waitUntilExit()
guard capture.terminationStatus==0 else {fail("Window-only capture failed")}
print("Captured only Finder installer window \(id): \(CommandLine.arguments[3])")
