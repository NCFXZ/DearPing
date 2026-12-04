// Capture only this test process's own window, discard all pixels, and query the
// actual native adapter. No permission-request APIs are called. From repo root:
// clang -fobjc-arc -fblocks -mmacosx-version-min=13.0 -framework AppKit -framework Carbon \
//   -framework QuartzCore -framework ServiceManagement -framework IOKit -framework WebKit \
//   -framework ScreenCaptureKit -framework CoreMedia \
//   macos/tools/screen-share-smoke.m -o /tmp/dearping-screen-share-smoke
// /tmp/dearping-screen-share-smoke [cycles=1]
#import <AppKit/AppKit.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import "../src-tauri/src/native.m"

@interface OwnCaptureSink : NSObject <SCStreamOutput>
@property(atomic) NSUInteger frames;
@end
@implementation OwnCaptureSink
- (void)stream:(__unused SCStream *)stream didOutputSampleBuffer:(__unused CMSampleBufferRef)sampleBuffer ofType:(SCStreamOutputType)type {
    if (type == SCStreamOutputTypeScreen) self.frames++;
}
@end

// ScreenCaptureKit callbacks may arrive off-main. Publish completion through
// atomic properties instead of racing unsynchronized __block flags and objects.
@interface CaptureProbeResult : NSObject
@property(atomic, strong) SCShareableContent *content;
@property(atomic, strong) NSError *error;
@property(atomic) BOOL finished;
@end
@implementation CaptureProbeResult
@end

static void PumpCaptureEvents(NSTimeInterval seconds) {
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:seconds];
    while (deadline.timeIntervalSinceNow > 0)
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]];
}

static BOOL WaitForCaptureResult(CaptureProbeResult *result) {
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:5];
    while (!result.finished && deadline.timeIntervalSinceNow > 0) PumpCaptureEvents(.01);
    return result.finished && !result.error;
}

int main(int argc, const char *argv[]) { @autoreleasepool {
    NSUInteger cycles = argc > 1 ? strtoul(argv[1], NULL, 10) : 1;
    if (cycles < 1 || cycles > 20) return 64;
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    int before = dp_popup_privacy_state() | (RemoteSharingActive(YES) ? DPRemoteShared : 0);
    printf("capturePreflightBefore=%d postEventAccess=%d privacyBefore=%d\n",
        CGPreflightScreenCaptureAccess(), CGPreflightPostEventAccess(), before);
    fflush(stdout);
    if (before) { puts("SKIP: mirror or remote viewer already active; cannot isolate the local stream"); return 77; }
    if (@available(macOS 14.4, *)) {
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(120, 120, 320, 120)
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        window.backgroundColor = NSColor.systemBlueColor;
        window.level = NSFloatingWindowLevel;
        [window orderFrontRegardless];
        PumpCaptureEvents(.2);
        CGWindowID ownID = (CGWindowID)window.windowNumber;
        CaptureProbeResult *enumerated = [CaptureProbeResult new];
        [SCShareableContent getCurrentProcessShareableContentWithCompletionHandler:^(SCShareableContent *content, NSError *error) {
            enumerated.content = content;
            enumerated.error = error;
            enumerated.finished = YES;
        }];
        if (!WaitForCaptureResult(enumerated)) {
            fprintf(stderr, "Own-process enumeration failed or timed out: %s\n", enumerated.error.description.UTF8String ?: "timeout");
            return 3;
        }
        SCWindow *own;
        for (SCWindow *candidate in enumerated.content.windows) if (candidate.windowID == ownID) { own = candidate; break; }
        if (!own) { fputs("Own window absent from current-process content\n", stderr); return 4; }
        SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:own];
        for (NSUInteger cycle = 0; cycle < cycles; cycle++) { @autoreleasepool {
            SCStreamConfiguration *config = [SCStreamConfiguration new];
            config.width = 320;
            config.height = 120;
            config.minimumFrameInterval = CMTimeMake(1, 15);
            config.queueDepth = 3;
            config.showsCursor = NO;
            SCStream *stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:nil];
            OwnCaptureSink *sink = [OwnCaptureSink new];
            NSError *outputError;
            if (![stream addStreamOutput:sink type:SCStreamOutputTypeScreen
                sampleHandlerQueue:dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0) error:&outputError]) {
                fprintf(stderr, "Add output failed: %s\n", outputError.description.UTF8String); return 5;
            }
            CaptureProbeResult *started = [CaptureProbeResult new];
            [stream startCaptureWithCompletionHandler:^(NSError *error) { started.error = error; started.finished = YES; }];
            if (!WaitForCaptureResult(started)) {
                fprintf(stderr, "Start failed or timed out: %s\n", started.error.description.UTF8String ?: "timeout"); return 6;
            }
            BOOL seenRemote = NO;
            for (int tick = 0; tick < 4; tick++) { PumpCaptureEvents(.25); seenRemote |= RemoteSharingActive(YES); }
            CaptureProbeResult *stopped = [CaptureProbeResult new];
            [stream stopCaptureWithCompletionHandler:^(NSError *error) { stopped.error = error; stopped.finished = YES; }];
            BOOL stopSucceeded = WaitForCaptureResult(stopped);
            BOOL after = RemoteSharingActive(YES);
            printf("cycle=%lu remoteDuring=%d frames=%lu remoteAfter=%d stopSucceeded=%d scope=current-process-own-window-only pixelsSaved=0\n",
                (unsigned long)cycle, seenRemote, (unsigned long)sink.frames, after, stopSucceeded);
            fflush(stdout);
            if (seenRemote || after || !stopSucceeded || sink.frames == 0) return 7;
        } }
        [window orderOut:nil];
        printf("PASS: %lu real own-window capture cycles kept remote sharing inactive; capturePreflightAfter=%d; permissions unchanged\n",
            (unsigned long)cycles, CGPreflightScreenCaptureAccess());
        return 0;
    }
    puts("SKIP: current-process-only capture probe requires macOS 14.4 or later");
    return 77;
} }
