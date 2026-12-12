// Local AppKit smoke test; no app bundle, profile data, login item or network.
// clang -fobjc-arc -fblocks -mmacosx-version-min=13.0 -framework AppKit -framework Carbon \
//   -framework QuartzCore -framework ServiceManagement -framework IOKit -framework WebKit macos/tools/native-smoke.m \
//   -o /tmp/dearping-native-smoke && /tmp/dearping-native-smoke
#import <WebKit/WebKit.h>
#import "../src-tauri/src/native.m"

@interface SmokeHandler : NSObject <WKScriptMessageHandler>
@property BOOL received;
@property BOOL clicked;
@end
@implementation SmokeHandler
- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)message {
    self.received = [message.body isEqual:@"moved-view-works"];
    self.clicked = [message.body isEqual:@"clicked"];
}
@end

// Mirrors the Tauri popup's acceptFirstMouse setting.
@interface SmokeWebView : WKWebView
@end
@implementation SmokeWebView
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
@end

// TaoWindow is keyable even without decorations. A plain NSWindow is not,
// and therefore fails to reproduce AppKit's menu-bar frame constraints.
@interface SmokePopoverWindow : NSWindow
@end
@implementation SmokePopoverWindow
- (BOOL)canBecomeKeyWindow { return YES; }
- (BOOL)canBecomeMainWindow { return YES; }
@end

@interface SmokeApplicationDelegate : NSObject <NSApplicationDelegate>
@property NSUInteger reopenCalls;
@property NSUInteger terminateCalls;
@property BOOL recordTermination;
@end
@implementation SmokeApplicationDelegate
- (BOOL)applicationShouldHandleReopen:(__unused NSApplication *)sender hasVisibleWindows:(__unused BOOL)visible {
    self.reopenCalls++;
    return YES;
}
- (NSApplicationTerminateReply)applicationShouldTerminate:(__unused NSApplication *)sender {
    self.terminateCalls++;
    return NSTerminateNow;
}
- (void)applicationWillTerminate:(__unused NSNotification *)notice {
    if (self.recordTermination) puts("systemQuit originalDelegateWillTerminate=1");
}
@end
static NSUInteger DisplayChangeCalls;
static void ObserveDisplayChange(void) { DisplayChangeCalls++; }

static NSUInteger SystemQuitRequests;
static BOOL SystemQuitWasOnMainThread = YES;
static void ObserveSystemQuit(void) {
    SystemQuitRequests++;
    SystemQuitWasOnMainThread &= NSThread.isMainThread;
}
static int CheckSystemQuitDelegate(void) {
    id<NSApplicationDelegate> saved = NSApp.delegate;
    SmokeApplicationDelegate *original = [SmokeApplicationDelegate new];
    NSApp.delegate = original;
    dp_set_system_quit_callback(ObserveSystemQuit);
    id<NSApplicationDelegate> proxy = NSApp.delegate;
    if (![proxy isKindOfClass:DearPingApplicationDelegateProxy.class]
        || ApplicationDelegateProxy.originalDelegate != original
        || ![proxy respondsToSelector:@selector(applicationShouldHandleReopen:hasVisibleWindows:)]
        || ![proxy applicationShouldHandleReopen:NSApp hasVisibleWindows:NO] || original.reopenCalls != 1
        || [proxy applicationShouldTerminate:NSApp] != NSTerminateLater
        || [proxy applicationShouldTerminate:NSApp] != NSTerminateLater || SystemQuitRequests != 0) return 61;
    CFRunLoopRunInMode(kCFRunLoopDefaultMode, .02, false);
    if (SystemQuitRequests != 1 || !SystemQuitWasOnMainThread || original.terminateCalls != 0) return 62;
    // This direct delegate test has no NSApplication termination in progress.
    SystemQuitPending = false;
    dp_set_system_quit_callback(ObserveSystemQuit);
    if (NSApp.delegate != proxy) return 63;
    dp_set_system_quit_callback(NULL);
    if (NSApp.delegate != original || ApplicationDelegateProxy != nil
        || [NSApp.delegate applicationShouldTerminate:NSApp] != NSTerminateNow || original.terminateCalls != 1) return 64;
    NSApp.delegate = saved;
    printf("systemQuitDelegate publicProxy=1 originalStronglyRetained=1 otherSelectorForwarded=1 requestsCoalesced=1 mainThread=1 originalRestored=1 idempotent=1\n");
    return 0;
}

static void FinishRealSystemQuit(void) {
    if (!NSThread.isMainThread || ![NSRunLoop.currentRunLoop.currentMode isEqualToString:NSModalPanelRunLoopMode]) exit(102);
    puts("systemQuit requestReachedHostInModalRunLoop=1");
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        if (!dp_complete_system_quit()) exit(103);
    });
}

static int CheckRealSystemQuit(void) {
    [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
    SmokeApplicationDelegate *delegate = [SmokeApplicationDelegate new];
    delegate.recordTermination = YES;
    NSApp.delegate = delegate;
    if (dp_complete_system_quit()) return 104;
    dp_set_system_quit_callback(FinishRealSystemQuit);
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC), dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        exit(105);
    });
    ScheduleSystemQuitWork(^{
        [NSApp terminate:nil];
        exit(106);
    });
    [NSApp run];
    return 107;
}

@interface SmokeLoginService : NSObject
@property SMAppServiceStatus status;
@property SMAppServiceStatus registrationStatus;
@property NSUInteger registerCalls;
@property NSUInteger unregisterCalls;
@end
@implementation SmokeLoginService
- (BOOL)registerAndReturnError:(__unused NSError **)error {
    self.registerCalls++;
    self.status = self.registrationStatus;
    return YES;
}
- (BOOL)unregisterAndReturnError:(__unused NSError **)error {
    self.unregisterCalls++;
    self.status = SMAppServiceStatusNotRegistered;
    return YES;
}
@end

static int CheckLoginServiceApproval(void) {
    SmokeLoginService *fixture = [SmokeLoginService new];
    fixture.status = SMAppServiceStatusNotRegistered;
    fixture.registrationStatus = SMAppServiceStatusRequiresApproval;
    SMAppService *service = (SMAppService *)(id)fixture;
    char error[128] = {0};
    if (SetLoginServiceEnabled(service, YES, error, sizeof(error)) || strcmp(error, "autostart_requires_approval")
        || fixture.status != SMAppServiceStatusRequiresApproval || fixture.registerCalls != 1 || fixture.unregisterCalls) return 108;
    if (SetLoginServiceEnabled(service, YES, error, sizeof(error)) || fixture.registerCalls != 1 || fixture.unregisterCalls) return 109;
    if (!SetLoginServiceEnabled(service, NO, error, sizeof(error)) || fixture.unregisterCalls != 1) return 110;
    fixture.registrationStatus = SMAppServiceStatusEnabled;
    if (!SetLoginServiceEnabled(service, YES, error, sizeof(error)) || fixture.status != SMAppServiceStatusEnabled) return 111;
    puts("loginServiceApproval pendingRetained=1 retryLeavesPending=1 explicitDisableUnregisters=1 enabledReported=1");
    return 0;
}

static int CheckPopupInputPathGeometry(void) {
    double notch[]={98.5,0,327,32,6,14,0};
    NSBezierPath *path=PopupFrameInputPath(notch);
    if(![path containsPoint:NSMakePoint(260,16)]||[path containsPoint:NSMakePoint(260,158)]
        ||[path containsPoint:NSMakePoint(1,16)]||fabs(NSMinX(path.bounds)-92.5)>.01
        ||fabs(path.bounds.size.width-339)>.01)return 67;
    double capsule[]={100,8,320,28,0,14,1};
    path=PopupFrameInputPath(capsule);
    if(![path containsPoint:NSMakePoint(260,22)]||[path containsPoint:NSMakePoint(100.1,8.1)]
        ||fabs(path.bounds.size.width-320)>.01||fabs(path.bounds.size.height-28)>.01)return 68;
    double small[]={100,8,1,20,0,10,0};
    if(PopupFrameInputPath(small))return 69;
    small[6]=1;
    if(!PopupFrameInputPath(small))return 74;
    puts("popupInputGeometry notchFourQuadratics=1 notchEarsIncluded=1 roundedG3=1 cameraCenterInside=1 transparentCanvasOutside=1 tinyFrameEmpty=1");
    return 0;
}

// AppKit can round an undecorated window's origin to whole logical points.
static BOOL Near(CGFloat left, CGFloat right) { return fabs(left - right) <= 0.5; }
static NSString *DesignToken(NSString *css, NSString *scope, NSString *token) {
    NSRange start = [css rangeOfString:scope];
    if (start.location == NSNotFound) return nil;
    NSString *rules = [css substringFromIndex:NSMaxRange(start)];
    NSRange end = [rules rangeOfString:@"}"];
    if (end.location == NSNotFound) return nil;
    rules = [rules substringToIndex:end.location];
    NSRange name = [rules rangeOfString:token];
    if (name.location == NSNotFound) return nil;
    NSString *value = [rules substringFromIndex:NSMaxRange(name)];
    NSRange semi = [value rangeOfString:@";"];
    if (semi.location == NSNotFound) return nil;
    return [[value substringToIndex:semi.location] stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
}
static NSUInteger PurpleHeartPixels(NSView *view, NSString *path) {
    NSBitmapImageRep *bitmap = [view bitmapImageRepForCachingDisplayInRect:view.bounds];
    [view cacheDisplayInRect:view.bounds toBitmapImageRep:bitmap];
    if (path) [[bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:path atomically:YES];
    NSUInteger purple = 0;
    for (NSInteger y = 0; y < bitmap.pixelsHigh; y++) for (NSInteger x = 0; x < bitmap.pixelsWide; x++) {
        NSColor *color = [[bitmap colorAtX:x y:y] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
        if (color.alphaComponent > .3 && color.blueComponent > color.redComponent * 1.2
            && color.blueComponent > color.greenComponent * 1.2) purple++;
    }
    return purple;
}
static NSUInteger CollapseRequests;
static BOOL CollapseWasOnMainThread = YES;
static NSUInteger PointerSamples;
static double SampledPointerX, SampledPointerY;
static BOOL SampledPointerInside;
static BOOL PointerWasOnMainThread = YES;
static NSUInteger ClickSamples;
static double ClickX, ClickY;
static BOOL ClickInside;
static BOOL ClickWasOnMainThread = YES;
static NSUInteger PopoverVisibilitySamples;
static BOOL LastPopoverVisibility;
static BOOL PopoverVisibilityWasOnMainThread = YES;
static void ObservePopoverVisibility(int visible) {
    PopoverVisibilitySamples++;
    LastPopoverVisibility = visible != 0;
    PopoverVisibilityWasOnMainThread &= NSThread.isMainThread;
}
static void ObserveClick(double x, double y, int inside) {
    ClickSamples++;
    ClickX = x;
    ClickY = y;
    ClickInside = inside != 0;
    ClickWasOnMainThread &= NSThread.isMainThread;
}
static void ObservePointer(double x, double y, int inside) {
    PointerSamples++;
    SampledPointerX = x;
    SampledPointerY = y;
    SampledPointerInside = inside != 0;
    PointerWasOnMainThread &= NSThread.isMainThread;
}
static void ObserveCollapseRequest(void) {
    CollapseRequests++;
    CollapseWasOnMainThread &= NSThread.isMainThread;
}

@interface SmokeTrackingPanel : DearPingNotificationPanel
@property NSResponder *testFirstResponder;
@end
@implementation SmokeTrackingPanel
- (BOOL)isVisible { return YES; }
- (BOOL)isKeyWindow { return self.testFirstResponder != nil; }
- (NSResponder *)firstResponder { return self.testFirstResponder ?: [super firstResponder]; }
@end

@interface SmokeTrackingStatusItem : NSObject
@property NSMenu *menu;
- (NSStatusBarButton *)button;
@end
@implementation SmokeTrackingStatusItem
- (NSStatusBarButton *)button { return nil; }
@end

static int CheckTrayMenuTracking(void) {
    // No surface is ordered onscreen and no mouse events are sent to the system.
    PopupPanel = [[SmokeTrackingPanel alloc] initWithContentRect:NSMakeRect(0, 0, 320, 240)
        styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:YES];
    PopupRoot = PopupPanel.contentView;
    SmokeTrackingStatusItem *item = [SmokeTrackingStatusItem new];
    item.menu = [NSMenu new];
    dp_configure_tray_icon((uintptr_t)(__bridge void *)item);
    dp_set_popup_click_callback(ObserveClick);
    dp_set_popup_pointer_callback(ObservePointer);
    if (!PopupPointerTimer || PointerSamples != 1) return 112;
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center postNotificationName:NSMenuDidBeginTrackingNotification object:[NSMenu new]];
    if (TrackingTrayMenu || !PopupPointerTimer) return 113;
    [center postNotificationName:NSMenuDidBeginTrackingNotification object:item.menu];
    if (TrackingTrayMenu != item.menu || PopupPointerTimer) return 114;
    NSEvent *click = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSMakePoint(64, 72)
        modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:PopupPanel.windowNumber
        context:nil eventNumber:1 clickCount:1 pressure:1];
    HandlePopupMonitoredMouseEvent(click);
    StartPopupPointerPolling();
    if (ClickSamples != 0 || PointerSamples != 1 || PopupPointerTimer) return 115;
    [center postNotificationName:NSMenuDidEndTrackingNotification object:item.menu];
    if (TrackingTrayMenu || !PopupPointerTimer || PointerSamples != 2) return 116;
    HandlePopupMonitoredMouseEvent(click);
    if (ClickSamples != 1) return 117;
    dp_set_popup_pointer_callback(NULL);
    dp_set_popup_click_callback(NULL);
    dp_configure_tray_icon(0);
    puts("trayMenuTracking ignoresUnrelatedMenu=1 trackingPausesPopupInput=1 immediatePointerResample=1 nativeClickRoutingResumed=1");
    return 0;
}

@interface SmokeMarkedWebView : SmokeWebView
@property BOOL composing;
@end
@implementation SmokeMarkedWebView
- (BOOL)hasMarkedText { return self.composing; }
@end

static int CheckMarkedTextClickRouting(void) {
    SmokeTrackingPanel *panel = [[SmokeTrackingPanel alloc] initWithContentRect:NSMakeRect(0, 0, 320, 240)
        styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:YES];
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    SmokeMarkedWebView *web = [[SmokeMarkedWebView alloc] initWithFrame:panel.contentView.bounds configuration:config];
    [panel.contentView addSubview:web];
    panel.testFirstResponder = web;
    PopupPanel = panel;
    PopupRoot = panel.contentView;
    PopupAcceptsKeyboard = YES;
    dp_set_popup_click_callback(ObserveClick);
    const double region[] = {0, 0, 320, 240, 0, 0, 0};
    dp_set_popup_input_region(region, 7, NULL, 0);
    NSPoint inside = [panel convertPointToScreen:NSMakePoint(160, 120)];
    NSPoint outside = [panel convertPointToScreen:NSMakePoint(160, -10)];
    web.composing = YES;
    HandlePopupOutsideMouseDownEvent(outside, YES);
    if (ClickSamples != 0) return 118;
    HandlePopupOutsideMouseDownEvent(inside, YES);
    if (ClickSamples != 1 || !ClickInside) return 119;
    web.composing = NO;
    HandlePopupOutsideMouseDownEvent(outside, YES);
    if (ClickSamples != 2 || ClickInside) return 120;
    dp_set_popup_click_callback(NULL);
    puts("markedTextClickRouting compositionOutsideIgnored=1 compositionInsideReported=1 outsideAfterCompositionReported=1");
    return 0;
}

static void SendOutsideClick(NSWindow *window) {
    for (NSNumber *type in @[@(NSEventTypeLeftMouseDown), @(NSEventTypeLeftMouseUp)]) {
        NSEvent *event = [NSEvent mouseEventWithType:type.unsignedLongValue
            location:NSMakePoint(80, 40) modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
            windowNumber:window.windowNumber context:nil eventNumber:2 clickCount:1 pressure:1];
        [NSApp sendEvent:event];
    }
}

static void PumpNativeEvents(NSTimeInterval duration) {
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:duration];
    while (deadline.timeIntervalSinceNow > 0) {
        NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:deadline
            inMode:NSDefaultRunLoopMode dequeue:YES];
        if (event) [NSApp sendEvent:event];
    }
}

static id EvaluateNativeScript(WKWebView *web, NSString *script) {
    __block BOOL done = NO;
    __block id value;
    [web evaluateJavaScript:script completionHandler:^(id result, NSError *error) {
        if (!error) value = result;
        done = YES;
    }];
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:3];
    while (!done && deadline.timeIntervalSinceNow > 0) PumpNativeEvents(.01);
    return done ? value : nil;
}

static void SendFocusTestCharacter(NSWindow *expectedKey) {
    if (NSApp.keyWindow != expectedKey) return;
    for (NSNumber *type in @[@(NSEventTypeKeyDown), @(NSEventTypeKeyUp)]) {
        NSEvent *event = [NSEvent keyEventWithType:type.unsignedIntegerValue location:NSZeroPoint
            modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:expectedKey.windowNumber
            context:nil characters:@"x" charactersIgnoringModifiers:@"x" isARepeat:NO keyCode:7];
        [NSApp sendEvent:event];
    }
    PumpNativeEvents(.12);
}

static int CheckDisplayFocus(void) {
    NSRunningApplication *previous = NSWorkspace.sharedWorkspace.frontmostApplication;
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    [NSApp finishLaunching];
    if (!NSScreen.mainScreen) return 77;
    NSWindow *prior = [[SmokePopoverWindow alloc] initWithContentRect:NSMakeRect(42,42,220,85)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(6,6,170,24)];
    [prior.contentView addSubview:field];
    NSWindow *source = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,520,224)
        styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    NSView *root = source.contentView;
    SmokeWebView *web = [[SmokeWebView alloc] initWithFrame:root.bounds];
    [root addSubview:web];
    [web loadHTMLString:@"<input id='draft'><script>function focusDraft(){if(document.hasFocus())draft.focus()}"
        "window.addEventListener('focus',()=>queueMicrotask(focusDraft));</script>" baseURL:nil];
    uintptr_t raw = (uintptr_t)(__bridge void *)root;
    CGDirectDisplayID display = CGMainDisplayID();
#if defined(DEARPING_DEBUG_SMOKE)
    dp_test_popup_privacy(0);
#endif
    @try {
        if (!dp_configure_popup(raw) || PopupPanel.visible) return 140;
        ActivateAppForPopover();
        [prior makeKeyAndOrderFront:nil];
        [prior makeFirstResponder:field];
        NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:4];
        while (deadline.timeIntervalSinceNow > 0 &&
               (NSApp.keyWindow != prior || ![EvaluateNativeScript(web, @"typeof focusDraft === 'function'") boolValue]))
            PumpNativeEvents(.02);
        if (NSApp.keyWindow != prior || ![EvaluateNativeScript(web, @"typeof focusDraft === 'function'") boolValue]) return 141;

        DisplayConfigurationChanged(display, kCGDisplayBeginConfigurationFlag, NULL);
        if (!dp_show_popup(raw) || PopupPanel.visible) return 142;
        dp_set_popup_focusable(1);
        EvaluateNativeScript(web, @"focusDraft()");
        // A second reconfiguration starts before AppKit processes the first completion.
        DisplayConfigurationChanged(display, kCGDisplaySetMainFlag, NULL);
        DisplayConfigurationChanged(display, kCGDisplayBeginConfigurationFlag, NULL);
        PumpNativeEvents(.04);
        if (!DisplayReconfiguring || PopupPanel.visible || NSApp.keyWindow != prior) return 143;
        DisplayConfigurationChanged(display, kCGDisplaySetMainFlag, NULL);
        PumpNativeEvents(.04);
        if (!dp_show_popup(raw)) return 144;
        PumpNativeEvents(.20);
        SendFocusTestCharacter(PopupPanel);
        if (!PopupPanel.keyWindow || ![EvaluateNativeScript(web, @"draft.value") isEqual:@"x"] || field.stringValue.length) return 145;

        // Cancel the editor, hide the panel entirely, or suppress it until privacy clears.
        enum { passiveNotice, closedEditor, hiddenPanel, mirrored, remoteViewer };
        int lastCase = hiddenPanel;
#if defined(DEARPING_DEBUG_SMOKE)
        lastCase = remoteViewer;
#endif
        for (int action = passiveNotice; action <= lastCase; action++) {
            dp_hide_popup(raw);
            [prior makeKeyAndOrderFront:nil];
            [prior makeFirstResponder:field];
            DisplayConfigurationChanged(display, kCGDisplayBeginConfigurationFlag, NULL);
            if (!dp_show_popup(raw) || PopupPanel.visible) return 146;
            if (action != passiveNotice) dp_set_popup_focusable(1);
            if (action == closedEditor) dp_set_popup_focusable(0);
            if (action == hiddenPanel) {
                dp_hide_popup(raw);
                dp_set_popup_focusable(1); // late IPC from the closed editor
            }
#if defined(DEARPING_DEBUG_SMOKE)
            if (action == mirrored || action == remoteViewer)
                dp_test_popup_privacy(action == mirrored ? DPMirrored : DPRemoteShared);
#endif
            DisplayConfigurationChanged(display, kCGDisplaySetMainFlag, NULL);
            PumpNativeEvents(.04);
#if defined(DEARPING_DEBUG_SMOKE)
            if (action == mirrored || action == remoteViewer) {
                if (!dp_show_popup(raw) || PopupPanel.visible) return 147;
                dp_test_popup_privacy(0);
            }
#endif
            // A restored or subsequent ordinary notification must leave the prior input usable.
            if (!dp_show_popup(raw) || !PopupPanel.visible || PopupPanel.canBecomeKeyWindow || NSApp.keyWindow != prior) return 148;
        }
        SendFocusTestCharacter(prior);
        if (![field.stringValue isEqual:@"x"] || ![EvaluateNativeScript(web, @"draft.value") isEqual:@"x"]) return 149;
        printf("displayFocus: deferred composer received x, passive notice left x in previous window; %d passive/cancel cases passed\n", lastCase + 1);
        return 0;
    } @finally {
        dp_hide_popup(raw);
        [prior orderOut:nil];
        if (NSApp.active && previous && !previous.terminated) [previous activateWithOptions:0];
    }
}

static int CheckPopupTextInputWindowLevel(WKWebView *web) {
    // WebKit uses NSView's input context for editable content. Exercise that
    // AppKit path here without activating a window or invoking an input method.
    SEL selector = @selector(inputContext);
    Method method = class_getInstanceMethod(NSView.class, selector);
    NSTextInputContext *(*appKitInputContext)(NSView *, SEL) =
        (NSTextInputContext *(*)(NSView *, SEL))method_getImplementation(method);
    id<NSTextInputClient> client = appKitInputContext(web, selector).client;
    if ((id)client != web || ![client respondsToSelector:@selector(windowLevel)]) return 91;
    if ([client windowLevel] != NSStatusWindowLevel + 1 || [client windowLevel] != PopupPanel.level) return 92;
    printf("popupTextInput clientClass=%s clientLevel=%ld panelLevel=%ld menuLevel=%ld\n",
        object_getClassName(client), [client windowLevel], PopupPanel.level, NSMainMenuWindowLevel);
    return 0;
}

static int CheckHiddenPopupTextInput(void) {
    NSWindow *source = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 320, 240)
        styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    WKWebView *web = [[SmokeWebView alloc] initWithFrame:source.contentView.bounds configuration:config];
    [source.contentView addSubview:web];
    if (!dp_configure_popup((uintptr_t)(__bridge void *)source.contentView) || PopupPanel.visible || PopupPanel.keyWindow) return 93;
    return CheckPopupTextInputWindowLevel(web);
}

@interface SmokeCompositionRecorder : SmokeWebView
@property id markedText;
@property NSRange markedSelection;
@property NSRange markedReplacement;
- (void)setMarkedText:(id)text selectedRange:(NSRange)selected replacementRange:(NSRange)replacement;
@end
@implementation SmokeCompositionRecorder
- (void)setMarkedText:(id)text selectedRange:(NSRange)selected replacementRange:(NSRange)replacement {
    self.markedText = text;
    self.markedSelection = selected;
    self.markedReplacement = replacement;
}
@end

@interface SmokeCompositionWebView : SmokeCompositionRecorder
@end
@implementation SmokeCompositionWebView
@end

static int CheckPopupCompositionLevel(void) {
    NSRect frame = NSMakeRect(80, 80, 320, 240);
    SmokeTrackingPanel *panel = [[SmokeTrackingPanel alloc] initWithContentRect:frame
        styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    SmokeCompositionWebView *web = [[SmokeCompositionWebView alloc] initWithFrame:panel.contentView.bounds configuration:config];
    [panel.contentView addSubview:web];
    panel.testFirstResponder = web;
    PopupPanel = panel;
    PopupRoot = panel.contentView;
    PopupAcceptsKeyboard = YES;
    NSWindowLevel resting = NSStatusWindowLevel + 1;
    panel.level = resting;
    PreparePopupTextInput(web);

    NSRange selected = NSMakeRange(2, 0), replacement = NSMakeRange(NSNotFound, 0);
    SmokeCompositionWebView *other = [[SmokeCompositionWebView alloc] initWithFrame:NSZeroRect configuration:config];
    [other setMarkedText:@"ni" selectedRange:selected replacementRange:replacement];
    [web setMarkedText:@"" selectedRange:NSMakeRange(0, 0) replacementRange:replacement];
    if (panel.level != resting || ![other.markedText isEqual:@"ni"]) return 129;

    NSAttributedString *text = [[NSAttributedString alloc] initWithString:@"ni"];
    [web setMarkedText:text selectedRange:selected replacementRange:replacement];
    if (panel.level != NSFloatingWindowLevel || [(id<NSTextInputClient>)web windowLevel] != NSFloatingWindowLevel
        || !NSEqualRects(panel.frame, frame) || web.markedText != text
        || !NSEqualRanges(web.markedSelection, selected) || !NSEqualRanges(web.markedReplacement, replacement)) return 130;
    [web setMarkedText:@"" selectedRange:NSMakeRange(0, 0) replacementRange:replacement];
    [web setMarkedText:@"hao" selectedRange:replacement replacementRange:replacement];
    if (panel.level != NSFloatingWindowLevel || PopupLevelBeforeComposition != resting) return 131;

    panel.testFirstResponder = nil;
    ReleasePopupFocus();
    if (panel.level != resting || PopupLevelBeforeComposition != 0 || PopupAcceptsKeyboard) return 132;
    PopupAcceptsKeyboard = YES;
    panel.testFirstResponder = web;
    panel.level = resting + 1;
    [web setMarkedText:@"ni" selectedRange:selected replacementRange:replacement];
    if (panel.level != NSFloatingWindowLevel) return 133;
    panel.testFirstResponder = nil;
    HidePopupPanel();
    if (panel.level != resting + 1 || PopupLevelBeforeComposition != 0 || PopupAcceptsKeyboard) return 134;
    puts("popupCompositionLevel firstNonemptyMarkLowers=1 noJitterBetweenWords=1 previousLevelRestored=1 sameFrameAndMarkedText=1");
    return 0;
}

static NSUInteger QuickSendActivations;
static void CountQuickSendActivation(void) { QuickSendActivations++; }

static OSStatus DeliverQuickSendFixture(UInt32 registrationID) {
    EventRef event = NULL;
    OSStatus result = CreateEvent(NULL, kEventClassKeyboard, kEventHotKeyPressed, GetCurrentEventTime(), 0, &event);
    if (result != noErr) return result;
    EventHotKeyID id = { DPQuickSendHotKeySignature, registrationID };
    result = SetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, sizeof(id), &id);
    if (result == noErr) result = HandleQuickSendHotKey(NULL, event, NULL);
    ReleaseEvent(event);
    return result;
}

static int CheckShortcutRegistration(void) {
    const uint32_t allModifiers = 15;
    const UInt32 carbonModifiers = controlKey | optionKey | shiftKey | cmdKey;
    EventHotKeyID holderID = { 'DPHT', 1 };
    EventHotKeyRef occupied = NULL;
    if (!dp_set_quick_send_shortcut(1, allModifiers, "F11")) return 95;
    EventHotKeyRef original = QuickSendHotKeyRef;
    if (!dp_set_quick_send_shortcut(1, allModifiers, "F11") || QuickSendHotKeyRef != original) return 96;
    dp_suspend_quick_send_shortcut();
    if (QuickSendHotKeyRef) return 97;
    if (RegisterEventHotKey(kVK_F11, carbonModifiers, holderID, GetApplicationEventTarget(),
            kEventHotKeyExclusive, &occupied) != noErr) return 98;
    BOOL reportedConflict = !dp_set_quick_send_shortcut(1, allModifiers, "F11");
    UnregisterEventHotKey(occupied);
    if (!reportedConflict || !dp_set_quick_send_shortcut(1, allModifiers, "F11")) return 99;
    original = QuickSendHotKeyRef;
    if (!original) return 100;
    if (RegisterEventHotKey(kVK_F12, carbonModifiers, holderID, GetApplicationEventTarget(),
            kEventHotKeyExclusive, &occupied) != noErr) return 121;
    BOOL preservedPrevious = !dp_set_quick_send_shortcut(1, allModifiers, "F12") && QuickSendHotKeyRef == original;
    UnregisterEventHotKey(occupied);
    if (!preservedPrevious) return 122;

    dp_set_quick_send_shortcut_callback(CountQuickSendActivation);
    UInt32 retiredRegistration = QuickSendHotKeyID;
    if (DeliverQuickSendFixture(retiredRegistration) != noErr) return 123;
    dp_set_quick_send_shortcut(0, 0, NULL);
    if (QuickSendHotKeyRef) return 101;
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.05]];
    if (QuickSendActivations) return 124;
    if (!dp_set_quick_send_shortcut(1, allModifiers, "F11")) return 125;
    retiredRegistration = QuickSendHotKeyID;
    if (DeliverQuickSendFixture(retiredRegistration) != noErr || !dp_set_quick_send_shortcut(1, allModifiers, "F12")) return 126;
    if (DeliverQuickSendFixture(retiredRegistration) != eventNotHandledErr || DeliverQuickSendFixture(QuickSendHotKeyID) != noErr) return 127;
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.05]];
    if (QuickSendActivations != 1) return 128;
    dp_set_quick_send_shortcut(0, 0, NULL);
    dp_set_quick_send_shortcut_callback(NULL);
    puts("shortcutRegistration duplicateIsIdempotent=1 suspensionReleasesKey=1 conflictReported=1 retryRestoresKey=1 replacementConflictPreservesPrevious=1 clearedCallbackIgnored=1 retiredCallbackIgnored=1 currentCallbackDelivered=1");
    return 0;
}

// These test objects carry only the readonly NSScreen properties used by the
// selection and geometry routines. They never register a display with macOS.
@interface SmokeDisplay : NSObject
@property(copy) NSDictionary *deviceDescription;
@property NSRect frame, auxiliaryTopLeftArea, auxiliaryTopRightArea;
@property NSEdgeInsets safeAreaInsets;
@end
@implementation SmokeDisplay
@end

static boolean_t FixtureMirrorMember(CGDirectDisplayID display) { return display == 30 || display == 40; }

static int CheckDisplaySelection(void) {
    SmokeDisplay *primary = [SmokeDisplay new], *external = [SmokeDisplay new];
    primary.deviceDescription = @{@"NSScreenNumber": @10};
    external.deviceDescription = @{@"NSScreenNumber": @20};
    primary.frame = NSMakeRect(0, 0, 1512, 982);
    external.frame = NSMakeRect(-1920, 240, 1920, 1080);
    primary.safeAreaInsets = NSEdgeInsetsMake(37, 0, 0, 0);
    primary.auxiliaryTopLeftArea = NSMakeRect(0, 945, 680, 37);
    primary.auxiliaryTopRightArea = NSMakeRect(865, 945, 647, 37);
    NSArray *screens = @[external, primary];
    NSScreen *selected = ScreenForMainDisplay(screens, 10);
    if ((id)selected != primary) return 80;
    DPPopupDisplayGeometry layout = PopupDisplayGeometryForScreen(selected);
    NSSize canvas = NSMakeSize(520, 224);
    NSPoint origin = PopupOriginForScreen(selected, canvas, -1);
    if (layout.shape != 1 || layout.inset != 37 || layout.camera.width != 185 ||
        !Near(origin.x + canvas.width / 2, 772.5) || !Near(origin.y + canvas.height, 982)) return 81;
    origin = PopupOriginForScreen((id)external, canvas, -1);
    if (!Near(origin.x + canvas.width / 2, -960) || !Near(origin.y + canvas.height, 1320)) return 83;
    external.frame = NSMakeRect(0, 0, 1920, 1080); // Promotion rebases global coordinates.
    selected = ScreenForMainDisplay(screens, 20);
    if ((id)selected != external) return 82;
    layout = PopupDisplayGeometryForScreen(selected);
    origin = PopupOriginForScreen(selected, canvas, -1);
    if (layout.shape || layout.inset || layout.camera.width ||
        !Near(origin.x + canvas.width / 2, 960) || !Near(origin.y + canvas.height, 1080)) return 83;
    if ((id)ScreenForMainDisplay(@[(id)primary], 10) != primary || ScreenForMainDisplay(@[], 0)) return 84;
    const CGDirectDisplayID extended[] = {20, 10}, mixed[] = {10, 20, 30, 40};
    if (AnyMirroredDisplay(extended, 2, FixtureMirrorMember) ||
        !AnyMirroredDisplay(mixed, 4, FixtureMirrorMember) ||
        AnyMirroredDisplay(NULL, 0, FixtureMirrorMember)) return 85;
    NSDictionary *connected = @{(__bridge NSString *)kIOPMAssertionTypeKey: (__bridge NSString *)kIOPMAssertionTypePreventSystemSleep,
        (__bridge NSString *)kIOPMAssertionNameKey: @"Remote user is connected", (__bridge NSString *)kIOPMAssertionLevelKey: @255};
    NSMutableDictionary *other = [connected mutableCopy];
    other[(__bridge NSString *)kIOPMAssertionNameKey] = @"com.apple.screensharing.filecopy";
    if (!IsAppleRemoteViewerAssertion(connected) || IsAppleRemoteViewerAssertion(other)) return 86;
    other = [connected mutableCopy]; other[(__bridge NSString *)kIOPMAssertionLevelKey] = @0;
    if (IsAppleRemoteViewerAssertion(other)) return 87;
    puts("displayFixtures primaryBySystemID=1 promotedSecondary=1 removedDisplay=1 mixedMirrorGroup=1 negativeOrigin=1 primaryShapeAndCamera=1 remoteAssertionIdentity=1");
    return 0;
}

static int CheckSyntheticCameraGeometry(void) {
    const NSPoint origins[] = {{-2560, -1200}, {0, 0}, {1800, 240}};
    const double safeInsets[] = {32, 37, 40, 48};
    const double widths[] = {120, 185, 240};
    size_t count = 0;
    for (size_t origin = 0; origin < 3; origin++) {
        for (size_t inset = 0; inset < 4; inset++) {
            for (size_t width = 0; width < 3; width++) {
                NSRect frame = {origins[origin], {1512, 982}};
                double safe = safeInsets[inset], cameraWidth = widths[width];
                // Deliberately off-center to catch a screen-midpoint shortcut.
                double expectedCenter = NSMidX(frame) + 37;
                double gapLeft = expectedCenter - cameraWidth / 2;
                double gapRight = expectedCenter + cameraWidth / 2;
                NSRect left = NSMakeRect(NSMinX(frame), NSMaxY(frame) - safe,
                    gapLeft - NSMinX(frame), safe);
                NSRect right = NSMakeRect(gapRight, NSMaxY(frame) - safe,
                    NSMaxX(frame) - gapRight, safe);
                DPCameraGeometry camera;
                CGFloat center;
                if (!CameraGeometryForFrames(frame, safe, left, right, &camera, &center)
                    || !Near(center, expectedCenter) || !Near(camera.width, cameraWidth)
                    || !Near(camera.height, safe) || camera.top != 0) return 30;
                count++;
            }
        }
    }
    NSRect frame = NSMakeRect(-1512, 240, 1512, 982);
    NSRect left = NSMakeRect(-1512, NSMaxY(frame) - 64, 650, 64);
    NSRect right = NSMakeRect(-622, NSMaxY(frame) - 64, 622, 64);
    DPCameraGeometry camera;
    CGFloat center;
    if (!CameraGeometryForFrames(frame, 64, left, right, &camera, &center)
        || camera.height != 48 || camera.top != 0 || camera.width != 240) return 31;
    if (CameraGeometryForFrames(frame, 0, NSZeroRect, NSZeroRect, &camera, &center)
        || camera.width != 0 || camera.height != 0 || camera.top != 0
        || center != NSMidX(frame)) return 32;
    if (PopupShapeForFrames(frame, 0, NSZeroRect, NSZeroRect) != 0) return 33;
    NSRect notchLeft = NSMakeRect(NSMinX(frame), NSMaxY(frame) - 37, 660, 37);
    NSRect notchRight = NSMakeRect(NSMinX(frame) + 845, NSMaxY(frame) - 37, 667, 37);
    if (PopupShapeForFrames(frame, 37, notchLeft, notchRight) != 1) return 34;
    NSRect capLeft = NSMakeRect(NSMinX(frame), NSMaxY(frame) - 40, 690, 32);
    NSRect capRight = NSMakeRect(NSMinX(frame) + 822, NSMaxY(frame) - 40, 690, 32);
    if (PopupShapeForFrames(frame, 48, capLeft, capRight) != 2) return 35;
    NSRect tallCapLeft = NSMakeRect(NSMinX(frame), NSMaxY(frame) - 54, 690, 48);
    NSRect tallCapRight = NSMakeRect(NSMinX(frame) + 822, NSMaxY(frame) - 54, 690, 48);
    if (PopupShapeForFrames(frame, 60, tallCapLeft, tallCapRight) != 2) return 36;
    printf("PASS: %zu synthetic camera geometries (global negative/offset origins, safe 32/37/40/48, width 120/185/240, off-center gaps), oversized/empty fallbacks, plain/notch/capsule shape inference; these are not Mac model measurements\n", count);
    return 0;
}

int main(int argc, const char *argv[]) { @autoreleasepool {
    int selectionResult = CheckDisplaySelection();
    if (selectionResult) return selectionResult;
    int geometryResult = CheckSyntheticCameraGeometry();
    if (geometryResult) return geometryResult;
    int inputGeometryResult=CheckPopupInputPathGeometry();
    if(inputGeometryResult)return inputGeometryResult;
    if (argc > 1 && strcmp(argv[1], "--geometry-only") == 0) return 0;
    [NSApplication sharedApplication];
    if (argc > 1 && strcmp(argv[1], "--display-focus-only") == 0) return CheckDisplayFocus();
    if (argc > 1 && strcmp(argv[1], "--system-quit-only") == 0) {
        int delegateResult = CheckSystemQuitDelegate();
        return delegateResult ? delegateResult : CheckRealSystemQuit();
    }
    if (argc > 1 && strcmp(argv[1], "--tray-menu-only") == 0) return CheckTrayMenuTracking();
    if (argc > 1 && strcmp(argv[1], "--marked-text-only") == 0) return CheckMarkedTextClickRouting();
    if (argc > 1 && strcmp(argv[1], "--login-approval-only") == 0) return CheckLoginServiceApproval();
    if (argc > 1 && strcmp(argv[1], "--text-input-only") == 0) {
        int contextResult = CheckHiddenPopupTextInput();
        return contextResult ? contextResult : CheckPopupCompositionLevel();
    }
    if (argc > 1 && strcmp(argv[1], "--shortcut-only") == 0) return CheckShortcutRegistration();
    int quitResult = CheckSystemQuitDelegate();
    if (quitResult) return quitResult;
    int loginResult = CheckLoginServiceApproval();
    if (loginResult) return loginResult;
    char autostartError[256] = {0};
    if (dp_autostart_supported() || dp_autostart_enabled()) return 55;
    if (dp_set_autostart(1, autostartError, sizeof(autostartError)) != 0 || strcmp(autostartError, "autostart_unavailable") != 0) return 56;
    if (dp_set_autostart(0, autostartError, sizeof(autostartError)) != 0 || strcmp(autostartError, "autostart_unavailable") != 0) return 57;
    printf("autostart bareExecutableSupported=0 enableError=autostart_unavailable disableError=autostart_unavailable systemRegistrationAttempted=0\n");
    if (NSScreen.screens.count == 0) { fprintf(stderr, "SKIP: no GUI screens available\n"); return 77; }
    for (NSScreen *screen in NSScreen.screens) {
        printf("screen=%s frame=%s visible=%s scale=%.1f safeTop=%.1f left=%s right=%s\n",
            screen.localizedName.UTF8String, NSStringFromRect(screen.frame).UTF8String,
            NSStringFromRect(screen.visibleFrame).UTF8String, screen.backingScaleFactor,
            screen.safeAreaInsets.top, NSStringFromRect(screen.auxiliaryTopLeftArea).UTF8String,
            NSStringFromRect(screen.auxiliaryTopRightArea).UTF8String);
    }
    NSWindow *popover = [[SmokePopoverWindow alloc] initWithContentRect:NSMakeRect(0,0,418,534)
        styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    WKWebView *mainWeb = [[WKWebView alloc] initWithFrame:popover.contentView.bounds];
    [popover.contentView addSubview:mainWeb];
    uintptr_t popoverRaw = (uintptr_t)(__bridge void *)popover.contentView;
    if (!dp_configure_popover(popoverRaw)) return 18;
    [mainWeb loadHTMLString:@"<input id='draft' value='草稿保留'><script>window.resumeTick=0;setInterval(()=>window.resumeTick++,20)</script>" baseURL:nil];
    NSStatusItem *statusItem = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
    statusItem.button.title = @"DP smoke";
    NSImage *baseMenuImage = [[NSImage alloc] initWithContentsOfFile:@"macos/src-tauri/icons/menu-template.png"];
    baseMenuImage.size = NSMakeSize(18, 18);
    baseMenuImage.template = YES;
    statusItem.button.image = baseMenuImage;
    NSData *backData = [NSData dataWithContentsOfFile:@"macos/src-tauri/icons/menu-back-template.png"];
    NSData *frontData = [NSData dataWithContentsOfFile:@"macos/src-tauri/icons/menu-front-template.png"];
    if (!baseMenuImage || !backData || !frontData) return 52;
    NSString *designCSS = [NSString stringWithContentsOfFile:@"shared/ui/src/styles.css" encoding:NSUTF8StringEncoding error:nil];
    unsigned int lightRGB = 0, darkRGB = 0;
    NSString *lightHex = DesignToken(designCSS, @":root {", @"--dnd:");
    NSString *darkHex = DesignToken(designCSS, @":root[data-theme=\"dark\"] {", @"--dnd:");
    if (![lightHex hasPrefix:@"#"] || ![darkHex hasPrefix:@"#"]) return 58;
    if (![[NSScanner scannerWithString:[lightHex substringFromIndex:1]] scanHexInt:&lightRGB]
        || ![[NSScanner scannerWithString:[darkHex substringFromIndex:1]] scanHexInt:&darkRGB]) return 59;
    dp_set_dnd_heart_images(backData.bytes, backData.length, frontData.bytes, frontData.length, lightRGB, darkRGB);
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.1]];
    dp_configure_tray_icon((uintptr_t)(__bridge void *)statusItem);
    if (!statusItem.button.window || !dp_position_popover(popoverRaw)) return 25;
    if (NSApp.activationPolicy != NSApplicationActivationPolicyAccessory || popover.hasShadow) return 19;
    printf("windowLevels main=%ld menu=%ld notification=%ld\n", (long)popover.level,
        (long)statusItem.button.window.level, (long)(NSStatusWindowLevel + 1));
    if (popover.level != NSFloatingWindowLevel || popover.level >= statusItem.button.window.level) return 38;
    if (!MainPopoverEffect || !NSEqualRects(MainPopoverEffect.frame, NSMakeRect(26, 52, 366, 482))
        || !MainPopoverEffect.maskImage || MainPopoverEffect.blendingMode != NSVisualEffectBlendingModeBehindWindow
        || MainPopoverEffect.material != NSVisualEffectMaterialPopover || popover.hasShadow) return 39;
    NSBezierPath *surfaceMask = PopoverMaskPath(NSMakeSize(366, 482));
    if ([surfaceMask containsPoint:NSMakePoint(0, 0)] || ![surfaceMask containsPoint:NSMakePoint(183, 241)]) return 40;
    NSScreen *popoverScreen = statusItem.button.window.screen;
    NSRect anchor = [statusItem.button.window convertRectToScreen:[statusItem.button convertRect:statusItem.button.bounds toView:nil]];
    CGFloat expectedLeft = fmax(NSMinX(popoverScreen.visibleFrame) + 8,
        fmin(NSMinX(anchor), NSMaxX(popoverScreen.visibleFrame) - 366 - 8));
    CGFloat expectedTop = fmin(NSMinY(statusItem.button.window.frame), NSMaxY(popoverScreen.visibleFrame));
    NSRect card = [popover convertRectToScreen:[popover.contentView convertRect:MainPopoverEffect.frame toView:nil]];
    printf("menuAnchor=%s pointer=%s popover=%s surface=%s expectedLeft=%.1f expectedTop=%.1f\n",
        NSStringFromRect(anchor).UTF8String, NSStringFromPoint(NSEvent.mouseLocation).UTF8String,
        NSStringFromRect(popover.frame).UTF8String, NSStringFromRect(card).UTF8String,
        expectedLeft, expectedTop);
    if (!Near(NSMinX(card), expectedLeft) || !Near(NSMaxY(card), expectedTop)) return 26;
    if (NSMinX(card) < NSMinX(popoverScreen.visibleFrame)
        || NSMaxX(card) > NSMaxX(popoverScreen.visibleFrame)
        || NSMaxY(card) > NSMaxY(popoverScreen.visibleFrame)) return 20;
    [popover makeKeyAndOrderFront:nil];
    dp_position_popover(popoverRaw);
    PumpNativeEvents(.1);
    NSRect surfaceAfterShow = [popover convertRectToScreen:[popover.contentView convertRect:MainPopoverEffect.frame toView:nil]];
    printf("keyableAfterShow class=%s outerTop=%.1f surfaceTop=%.1f menuBottom=%.1f\n",
        NSStringFromClass(popover.class).UTF8String, NSMaxY(popover.frame), NSMaxY(surfaceAfterShow), expectedTop);
    if (!Near(NSMaxY(surfaceAfterShow), expectedTop)) return 47;
    CGFloat beforeDndWidth = statusItem.button.window.frame.size.width;
    dp_set_tray_dnd(1);
    PumpNativeEvents(.15);
    NSRect dndAnchor = [statusItem.button.window convertRectToScreen:[statusItem.button convertRect:statusItem.button.bounds toView:nil]];
    NSRect dndSurface = [popover convertRectToScreen:[popover.contentView convertRect:MainPopoverEffect.frame toView:nil]];
    CGFloat dndExpectedLeft = fmax(NSMinX(popoverScreen.visibleFrame) + 8,
        fmin(NSMinX(dndAnchor), NSMaxX(popoverScreen.visibleFrame) - 366 - 8));
    NSRect glyphRect = [MenuDndHeart convertRect:[statusItem.button.cell imageRectForBounds:statusItem.button.bounds] fromView:statusItem.button];
    NSRect frontRect = MenuDndHeart.frontView.frame;
    NSPoint heartCenterInButton = [statusItem.button convertPoint:NSMakePoint(NSMidX(frontRect), NSMidY(frontRect)) fromView:MenuDndHeart];
    if (!MenuDndEnabled || MenuDndHeart.hidden || statusItem.button.image != MenuBackImage || !MenuBackImage.template
        || !NSEqualSizes(MenuBackImage.size, baseMenuImage.size) || !NSEqualSizes(MenuFrontImage.size, baseMenuImage.size)
        || !NSEqualRects(frontRect, glyphRect) || MenuDndHeart.frontView.image != MenuFrontImage
        || [MenuDndHeart hitTest:NSMakePoint(NSMidX(frontRect), NSMidY(frontRect))] != nil
        || [statusItem.button hitTest:heartCenterInButton] != statusItem.button
        || !Near(statusItem.button.window.frame.size.width, beforeDndWidth)
        || !Near(NSMinX(dndSurface), dndExpectedLeft)) return 53;
    NSString *heartOutput = [NSProcessInfo.processInfo.environment objectForKey:@"DEARPING_BADGE_SMOKE_DIR"];
    if (heartOutput) [NSFileManager.defaultManager createDirectoryAtPath:heartOutput withIntermediateDirectories:YES attributes:nil error:nil];
    NSUInteger purpleCounts[3] = {0};
    NSArray<NSString *> *appearances = @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSAppearanceNameDarkAqua];
    NSArray<NSString *> *names = @[@"light", @"dark", @"highlighted"];
    for (NSUInteger appearance = 0; appearance < appearances.count; appearance++) {
        statusItem.button.appearance = [NSAppearance appearanceNamed:appearances[appearance]];
        [statusItem.button highlight:appearance == 2];
        PumpNativeEvents(.05);
        [MenuDndHeart layoutSubtreeIfNeeded];
        NSColor *expected = appearance == 0 ? MenuDndLightColor : MenuDndDarkColor;
        if (![MenuDndHeart.frontView.contentTintColor isEqual:expected]) return 60;
        purpleCounts[appearance] = PurpleHeartPixels(MenuDndHeart.frontView,
            [heartOutput stringByAppendingPathComponent:[NSString stringWithFormat:@"front-%@.png", names[appearance]]]);
        if (heartOutput) PurpleHeartPixels(statusItem.button,
            [heartOutput stringByAppendingPathComponent:[NSString stringWithFormat:@"double-heart-%@.png", names[appearance]]]);
        if (!purpleCounts[appearance]) return 60;
        printf("dndAppearance=%s frontTint=%s rearTemplate=%d glyph=%s purplePixels=%lu\n",names[appearance].UTF8String,
            [MenuDndHeart.frontView.contentTintColor description].UTF8String,statusItem.button.image.template,
            NSStringFromRect(MenuDndHeart.frontView.frame).UTF8String,(unsigned long)purpleCounts[appearance]);
    }
    [statusItem.button highlight:NO];
    statusItem.button.appearance = nil;
    CGFloat duringDndWidth = statusItem.button.window.frame.size.width;
    dp_set_tray_dnd(0);
    PumpNativeEvents(.15);
    if (MenuDndEnabled || !MenuDndHeart.hidden || statusItem.button.image != baseMenuImage
        || !Near(statusItem.button.window.frame.size.width, beforeDndWidth)) return 54;
    if (heartOutput) PurpleHeartPixels(statusItem.button,[heartOutput stringByAppendingPathComponent:@"double-heart-off.png"]);
    for (NSUInteger cycle = 0; cycle < 100; cycle++) { dp_set_tray_dnd(1); dp_set_tray_dnd(0); }
    if (MenuDndHeart.superview != statusItem.button || statusItem.button.image != baseMenuImage || !MenuDndHeart.hidden) return 54;
    printf("trayDnd frontOriginalMask=1 rearTemplate=1 glyph=%s lightRGB=%06x darkRGB=%06x statusWidthBefore=%.1f during=%.1f restored=%.1f liveAnchorRetained=1 clickThrough=1 toggleCycles=100 overlayCount=1\n",
        NSStringFromRect(glyphRect).UTF8String, lightRGB, darkRGB, beforeDndWidth, duringDndWidth, statusItem.button.window.frame.size.width);
    if (NSProcessInfo.processInfo.environment[@"DEARPING_DND_SMOKE_ONLY"]) {
        dp_configure_tray_icon(0);
        [NSStatusBar.systemStatusBar removeStatusItem:statusItem];
        [popover orderOut:nil];
        return 0;
    }
    NSWindow *focus = [[NSWindow alloc] initWithContentRect:NSMakeRect(100,100,160,80)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    [focus makeKeyAndOrderFront:nil];
    dp_set_popup_collapse_callback(ObserveCollapseRequest);
    [popover orderFrontRegardless];
    dp_position_popover(popoverRaw);
    NSDate *draftDeadline = [NSDate dateWithTimeIntervalSinceNow:3];
    while (![[EvaluateNativeScript(mainWeb, @"document.querySelector('#draft')?.value") description] isEqualToString:@"草稿保留"]
        && draftDeadline.timeIntervalSinceNow > 0) PumpNativeEvents(.05);
    NSNumber *beforeTick = EvaluateNativeScript(mainWeb, @"window.resumeTick");
    [popover orderOut:nil];
    PumpNativeEvents(.3);
    [popover orderFrontRegardless];
    dp_position_popover(popoverRaw);
    [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidChangeOcclusionStateNotification object:popover];
    PumpNativeEvents(.1);
    NSNumber *afterTick = EvaluateNativeScript(mainWeb, @"window.resumeTick");
    NSString *draftAfterResume = EvaluateNativeScript(mainWeb, @"document.querySelector('#draft')?.value");
    if (![draftAfterResume isEqualToString:@"草稿保留"] || !beforeTick || !afterTick || afterTick.integerValue <= beforeTick.integerValue) return 46;
    printf("hideShowResume draftPreserved=1 ticksBefore=%ld ticksAfter=%ld (window hide/show plus occlusion callback, not a physical Show Desktop gesture)\n",
        (long)beforeTick.integerValue, (long)afterTick.integerValue);
    HandlePopupOutsideMouseDown(NSMakePoint(NSMidX(statusItem.button.window.frame), NSMidY(statusItem.button.window.frame)));
    if (!popover.visible) return 41;
    SendOutsideClick(focus);
    if (dp_is_popover_visible(0) != 0) return 42;
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.22]];
    if (popover.visible || !Near(popover.alphaValue, 1.0)) return 42;
    [popover orderFrontRegardless];
    dp_position_popover(popoverRaw);
    HandlePopupOutsideMouseDown(NSMakePoint(NSMinX(popover.frame) + 1, NSMinY(popover.frame) + 1));
    if (dp_is_popover_visible(0) != 0) return 43;
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.22]];
    if (popover.visible || !Near(popover.alphaValue, 1.0)) return 43;
    [popover orderFrontRegardless];
    dp_position_popover(popoverRaw);
    NSPoint centerInWindow = [MainPopoverEffect convertPoint:NSMakePoint(183, 241) toView:nil];
    HandlePopupOutsideMouseDown([popover convertPointToScreen:centerInWindow]);
    if (!popover.visible || dp_is_popover_visible(0) != 1) return 48;
    NSPoint cornerInWindow = [MainPopoverEffect convertPoint:NSMakePoint(.5, .5) toView:nil];
    HandlePopupOutsideMouseDown([popover convertPointToScreen:cornerInWindow]);
    if (dp_is_popover_visible(0) != 0) return 49;
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.22]];
    if (popover.visible || !Near(popover.alphaValue, 1.0)) return 49;
    [popover orderFrontRegardless];
    dp_position_popover(popoverRaw);
    NSRect trayButton = [statusItem.button.window convertRectToScreen:[statusItem.button convertRect:statusItem.button.bounds toView:nil]];
    HandlePopupOutsideMouseDown(NSMakePoint(NSMidX(trayButton), NSMidY(trayButton)));
    if (!popover.visible || dp_is_popover_visible(0) != 1) return 50;
    NSPoint statusPaddingPoint = NSMakePoint(NSMinX(statusItem.button.window.frame) + .25, NSMinY(statusItem.button.window.frame) + .25);
    HandlePopupOutsideMouseDown(statusPaddingPoint);
    if (!popover.visible || dp_is_popover_visible(0) != 1) return 50;
    NSPoint otherBarPoint = NSMakePoint(NSMaxX(statusItem.button.window.frame) + 2, NSMidY(trayButton));
    HandlePopupOutsideMouseDown(otherBarPoint);
    if (dp_is_popover_visible(0) != 0) return 51;
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.22]];
    if (popover.visible || !Near(popover.alphaValue, 1.0)) return 51;
    printf("mainPreciseHit g3CenterRetained=1 transparentCornerClosed=1 trayButtonExempt=1 otherMenuBarClosed=1\n");
    [popover orderFrontRegardless];
    dp_position_popover(popoverRaw);
    dp_set_popover_pinned(1);
    SendOutsideClick(focus);
    if (!popover.visible || dp_is_popover_visible(0) != 1) return 75;
    HandlePopupOutsideMouseDown(NSMakePoint(NSMinX(popover.frame) + 1, NSMinY(popover.frame) + 1));
    if (!popover.visible || dp_is_popover_visible(0) != 1) return 75;
    dp_set_popover_pinned(0);
    SendOutsideClick(focus);
    if (dp_is_popover_visible(0) != 0) return 76;
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.22]];
    if (popover.visible || !Near(popover.alphaValue, 1.0)) return 76;
    dp_set_popover_visibility_callback(ObservePopoverVisibility);
    if (popover.animationBehavior != NSWindowAnimationBehaviorNone) return 78;
    if (!dp_show_popover(popoverRaw) || dp_is_popover_visible(0) != 1 || !popover.visible || !LastPopoverVisibility) return 79;
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.22]];
    if (!popover.visible || !Near(popover.alphaValue, 1.0)) return 79;
    if (!dp_hide_popover(popoverRaw) || dp_is_popover_visible(0) != 0 || LastPopoverVisibility) return 80;
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.03]];
    if (!dp_show_popover(popoverRaw) || dp_is_popover_visible(0) != 1 || !LastPopoverVisibility) return 81;
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.25]];
    if (dp_is_popover_visible(0) != 1 || !popover.visible || !Near(popover.alphaValue, 1.0)) return 81;
    if (!dp_hide_popover(popoverRaw) || dp_is_popover_visible(0) != 0 || LastPopoverVisibility) return 82;
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.22]];
    if (popover.visible || !Near(popover.alphaValue, 1.0) || !PopoverVisibilityWasOnMainThread || PopoverVisibilitySamples < 4) return 82;
    dp_set_popover_visibility_callback(NULL);
    // The standalone test may start behind another app. Give the fixture a
    // real active window before checking that the notification preserves it.
    ActivateAppForPopover();
    [focus makeKeyAndOrderFront:nil];
    // AppKit can deliver a pending key-window notification after makeKey
    // returns. Establish a real focus owner before exercising the popup.
    NSDate *focusDeadline = [NSDate dateWithTimeIntervalSinceNow:2];
    while (NSApp.keyWindow != focus && focusDeadline.timeIntervalSinceNow > 0) PumpNativeEvents(.02);
    if (NSApp.keyWindow != focus) {
        fprintf(stderr, "Could not establish focus fixture: expected window %ld, observed %ld\n",
            (long)focus.windowNumber, (long)NSApp.keyWindow.windowNumber);
        return 45;
    }
    NSWindow *keyBefore = focus;
    printf("mainPopoverPinned outsideClickRetained=1 unpinnedOutsideClickClosed=1 fadeOutInterruptPreserved=1 visibilityEvents=%lu\n",
        (unsigned long)PopoverVisibilitySamples);
    NSWindow *source = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,520,224)
        styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    NSView *root = [[NSView alloc] initWithFrame:NSMakeRect(0,0,520,224)];
    source.contentView = root;
    SmokeHandler *handler = [SmokeHandler new];
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    [config.userContentController addScriptMessageHandler:handler name:@"smoke"];
    WKWebView *webview = [[SmokeWebView alloc] initWithFrame:root.bounds configuration:config];
    [root addSubview:webview];
    uintptr_t raw = (uintptr_t)(__bridge void *)root;
    if (!dp_hide_popup(raw) || PopupPanel || source.contentView != root) return 60;
    dp_set_popup_collapse_callback(ObserveCollapseRequest);
    dp_set_popup_pointer_callback(ObservePointer);
    if (!dp_configure_popup(raw) || !source.contentView || source.contentView == root) return 1;
    if (root.window != PopupPanel || ![PopupPanel isKindOfClass:NSPanel.class]) return 2;
    int textInputResult = CheckPopupTextInputWindowLevel(webview);
    if (textInputResult) return textInputResult;
    if (!(PopupPanel.styleMask & NSWindowStyleMaskNonactivatingPanel) || PopupPanel.canBecomeKeyWindow) return 3;
    NSWindowCollectionBehavior overlayBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces
        | NSWindowCollectionBehaviorCanJoinAllApplications | NSWindowCollectionBehaviorStationary
        | NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorIgnoresCycle;
    if(PopupPanel.animationBehavior!=NSWindowAnimationBehaviorNone || source.animationBehavior!=NSWindowAnimationBehaviorNone
        || !Near(PopupPanel.alphaValue,1) || (PopupPanel.collectionBehavior & overlayBehavior) != overlayBehavior
        || (PopupPanel.collectionBehavior & (NSWindowCollectionBehaviorManaged | NSWindowCollectionBehaviorMoveToActiveSpace))) return 65;
    // Mirror the host's popup_layout delivery before exercising resume
    // notifications; otherwise the fixture still claims a plain/inset-0 UI.
    DPPopupDisplayGeometry display;
    dp_popup_display_geometry(&display);
    dp_record_popup_layout(display.shape, display.inset);
    if (!dp_position_popup(raw, -1) || !dp_show_popup(raw) || !PopupPanel.visible || source.visible) return 4;
    if (NSApp.keyWindow != keyBefore || PopupPanel.keyWindow) return 9;
    if (@available(macOS 14.0, *)) {
        if (webview.configuration.preferences.inactiveSchedulingPolicy != WKInactiveSchedulingPolicyNone) return 44;
    }
    NSPoint originalPointer = NSEvent.mouseLocation;
    CGFloat primaryTop = NSMaxY(NSScreen.screens.firstObject.frame);
    NSPoint targetPointer = [PopupPanel convertPointToScreen:NSMakePoint(60, 169)];
    CGError warpError = CGWarpMouseCursorPosition(CGPointMake(targetPointer.x, primaryTop - targetPointer.y));
    PumpNativeEvents(.15);
    BOOL pointerEntered = warpError == kCGErrorSuccess && PointerSamples > 0 && SampledPointerInside
        && Near(SampledPointerX, 60) && Near(SampledPointerY, 55);
    NSPoint outsidePointer = [focus convertPointToScreen:NSMakePoint(80, 40)];
    CGWarpMouseCursorPosition(CGPointMake(outsidePointer.x, primaryTop - outsidePointer.y));
    PumpNativeEvents(.15);
    BOOL pointerLeft = !SampledPointerInside;
    CGWarpMouseCursorPosition(CGPointMake(originalPointer.x, primaryTop - originalPointer.y));
    PumpNativeEvents(.05);
    printf("realPointerPolling entered=%d left=%d samples=%lu mainThread=%d keyPreserved=%d expectedKey=%ld observedKey=%ld postEventAccess=%d\n",
        pointerEntered, pointerLeft, (unsigned long)PointerSamples, PointerWasOnMainThread,
        NSApp.keyWindow == keyBefore, (long)keyBefore.windowNumber, (long)NSApp.keyWindow.windowNumber, CGPreflightPostEventAccess());
    if (!pointerEntered || !pointerLeft || !PointerWasOnMainThread || NSApp.keyWindow != keyBefore || PopupPanel.keyWindow) return 45;
    [webview loadHTMLString:@"<button style='position:absolute;left:20px;top:40px;width:100px;height:30px' onclick=\"window.webkit.messageHandlers.smoke.postMessage('clicked')\">Acknowledge</button><script>window.resumeTick=0;setInterval(()=>window.resumeTick++,20);window.webkit.messageHandlers.smoke.postMessage('moved-view-works')</script>" baseURL:nil];
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:15];
    while (!handler.received && deadline.timeIntervalSinceNow > 0)
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.05]];
    if (!handler.received) return 5;
    double buttonInput[]={20,40,100,30,0,0,0};
    dp_set_popup_input_region(buttonInput,7,NULL,0);
    NSNumber *popupBefore=EvaluateNativeScript(webview,@"window.resumeTick");
    NSRect popupFrameBefore=PopupPanel.frame;
    [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidChangeOcclusionStateNotification object:PopupPanel];
    [NSWorkspace.sharedWorkspace.notificationCenter postNotificationName:NSWorkspaceActiveSpaceDidChangeNotification object:nil];
    [NSWorkspace.sharedWorkspace.notificationCenter postNotificationName:NSWorkspaceDidWakeNotification object:nil];
    PumpNativeEvents(.12);
    NSNumber *popupAfter=EvaluateNativeScript(webview,@"window.resumeTick");
    if(!popupBefore || !popupAfter || popupAfter.integerValue<=popupBefore.integerValue
        || !NSEqualSizes(PopupPanel.frame.size,popupFrameBefore.size) || !Near(PopupPanel.alphaValue,1)
        || PopupPanel.keyWindow || NSApp.keyWindow!=keyBefore || source.visible) return 66;
    printf("popupRecovery animationBehaviorNone=1 alpha=%.1f stationary=1 schedulingNone=1 observerTickBefore=%ld after=%ld sourceHidden=1 focusPreserved=1 (public notification paths, not a physical wallpaper Show Desktop gesture)\n",PopupPanel.alphaValue,(long)popupBefore.integerValue,(long)popupAfter.integerValue);
    if (!PopupPanel.acceptsMouseMovedEvents) return 36;
    if (NSApp.keyWindow != keyBefore || PopupPanel.keyWindow) return 37;
    UpdatePopupMouseRouting([PopupPanel convertPointToScreen:NSMakePoint(60,169)]);
    if(PopupPanel.ignoresMouseEvents)return 71;
    CGEventRef capturedClick = CGEventCreateMouseEvent(NULL, kCGEventLeftMouseDown, CGPointMake(123, 456), kCGMouseButtonLeft);
    NSPoint capturedPoint = ScreenPointForMouseEvent([NSEvent eventWithCGEvent:capturedClick]);
    CFRelease(capturedClick);
    if (!Near(capturedPoint.x, 123) || !Near(capturedPoint.y, NSMaxY(NSScreen.screens.firstObject.frame) - 456)) return 61;
    for (NSNumber *type in @[@(NSEventTypeLeftMouseDown), @(NSEventTypeLeftMouseUp)]) {
        NSEvent *event = [NSEvent mouseEventWithType:type.unsignedLongValue
            location:NSMakePoint(60, 169) modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
            windowNumber:PopupPanel.windowNumber context:nil eventNumber:1 clickCount:1 pressure:1];
        [NSApp sendEvent:event];
    }
    deadline = [NSDate dateWithTimeIntervalSinceNow:3];
    while (!handler.clicked && deadline.timeIntervalSinceNow > 0)
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]];
    if (!handler.clicked || NSApp.keyWindow != keyBefore || CollapseRequests != 0) return 21;
    SendOutsideClick(focus);
    if (CollapseRequests != 1 || !CollapseWasOnMainThread || !PopupPanel.visible || PopupPanel.keyWindow) return 34;
    uintptr_t nextRaw = (uintptr_t)(__bridge void *)source.contentView;
    [NSWorkspace.sharedWorkspace.notificationCenter postNotificationName:NSWorkspaceActiveSpaceDidChangeNotification object:nil];
    // Dismissing while the Space refresh is queued must leave the panel hidden.
    if (!dp_hide_popup(nextRaw) || PopupPanel.visible) return 6;
    PumpNativeEvents(.05);
    if (PopupPanel.visible || source.visible || NSApp.keyWindow != keyBefore) return 6;
    SendOutsideClick(focus);
    if (CollapseRequests != 1) return 35;
    if (!dp_show_popup(nextRaw) || !PopupPanel.visible || NSApp.keyWindow != keyBefore) return 7;
    double compactInput[]={98.5,0,327,32,6,14,0};
    dp_set_popup_input_region(compactInput,7,NULL,0);
    NSPoint routingCamera=[PopupPanel convertPointToScreen:NSMakePoint(260,208)];
    NSEvent *externalDown=[NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSMakePoint(80,40) modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:focus.windowNumber context:nil eventNumber:70 clickCount:1 pressure:1];
    HandlePopupMonitoredMouseEvent(externalDown);
    UpdatePopupMouseRouting(routingCamera);
    if(!PopupExternalMouseDrag||!PopupPanel.ignoresMouseEvents)return 72;
    NSEvent *externalUp=[NSEvent mouseEventWithType:NSEventTypeLeftMouseUp location:NSMakePoint(80,40) modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:focus.windowNumber context:nil eventNumber:71 clickCount:1 pressure:0];
    HandlePopupMonitoredMouseEvent(externalUp);
    UpdatePopupMouseRouting(routingCamera);
    if(PopupExternalMouseDrag||PopupPanel.ignoresMouseEvents)return 73;
    printf("popupInputExternalDrag keepsPassthroughOverFilledShell=1 mouseUpRestoresCapture=1 (native event state machine; no physical HID drag asserted)\n");
    dp_set_popup_click_callback(ObserveClick);
    NSUInteger legacyBeforeClicks = CollapseRequests;
    NSPoint cameraScreenPoint = [PopupPanel convertPointToScreen:NSMakePoint(260, 208)];
    NSPoint belowCameraScreenPoint = [PopupPanel convertPointToScreen:NSMakePoint(260, 160)];
    UpdatePopupMouseRouting(cameraScreenPoint);
    NSInteger cameraHitWindow = [NSWindow windowNumberAtPoint:cameraScreenPoint belowWindowWithWindowNumber:0];
    NSInteger belowCameraHitWindow = [NSWindow windowNumberAtPoint:belowCameraScreenPoint belowWindowWithWindowNumber:0];
    printf("windowServerMouseDownHit cameraPoint=%s hitWindow=%ld belowCameraHitWindow=%ld panelWindow=%ld cameraHitPanel=%d\n",
        NSStringFromPoint(cameraScreenPoint).UTF8String, (long)cameraHitWindow,
        (long)belowCameraHitWindow, (long)PopupPanel.windowNumber, cameraHitWindow == PopupPanel.windowNumber);
    for (NSValue *point in @[[NSValue valueWithPoint:NSMakePoint(260, 208)], [NSValue valueWithPoint:NSMakePoint(1, 223)]]) {
        for (NSNumber *type in @[@(NSEventTypeLeftMouseDown), @(NSEventTypeLeftMouseUp)]) {
            NSEvent *event = [NSEvent mouseEventWithType:type.unsignedLongValue location:point.pointValue
                modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:PopupPanel.windowNumber
                context:nil eventNumber:5 clickCount:1 pressure:1];
            [NSApp sendEvent:event];
        }
        double expectedX = point.pointValue.x, expectedY = 224 - point.pointValue.y;
        if (!ClickInside || !Near(ClickX, expectedX) || !Near(ClickY, expectedY)) return 58;
    }
    SendOutsideClick(focus);
    if (ClickSamples != 3 || ClickInside || !ClickWasOnMainThread || CollapseRequests != legacyBeforeClicks
        || !PopupPanel.visible || PopupPanel.keyWindow) return 59;
    printf("popupClickBridge cameraLogicalPoint=260,16 transparentCanvasPoint=1,1 outsidePointReported=1 samples=3 legacyCollapseDuplicates=0 mainThread=1 (AppKit events, physical camera HID click not asserted)\n");
    dp_set_popup_click_callback(NULL);
    if (!dp_hide_popup(nextRaw)) return 8;
    if(!PopupPanel.ignoresMouseEvents||PopupInputPath||PopupHasMenuInput)return 70;

    if (!dp_position_popup(nextRaw, 0)) return 10;
    if ([PopupScreen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] != CGMainDisplayID()) return 88;
    CGFloat safeTop = PopupScreen.safeAreaInsets.top;
    if (!Near(NSMaxY(PopupPanel.frame), NSMaxY(PopupScreen.frame) - safeTop)) return 11;
    if (!dp_position_popup(nextRaw, 1)) return 12;
    if (!Near(NSMaxY(PopupPanel.frame), NSMaxY(PopupScreen.frame) - fmax(0, safeTop - 48.0))) return 13;
    dp_popup_display_geometry(&display);
    if (!Near(display.inset, fmin(48.0, safeTop))) return 14;
    DPCameraGeometry camera = display.camera;
    NSRect cameraLeft = PopupScreen.auxiliaryTopLeftArea;
    NSRect cameraRight = PopupScreen.auxiliaryTopRightArea;
    if (safeTop > 0 && !NSIsEmptyRect(cameraLeft) && !NSIsEmptyRect(cameraRight)) {
        if (!Near(camera.width, NSMinX(cameraRight) - NSMaxX(cameraLeft))
            || !Near(camera.height + camera.top, fmin(48.0, safeTop))) return 27;
        if (!Near(NSMidX(PopupPanel.frame), (NSMaxX(cameraLeft) + NSMinX(cameraRight)) / 2.0)) return 33;
    } else if (camera.width != 0 || camera.height != 0 || camera.top != 0) return 28;
    printf("cameraGeometry width=%.1f height=%.1f top=%.1f\n", camera.width, camera.height, camera.top);
    if (!dp_position_popup(nextRaw, 2)) return 15;
    if (!Near(NSMaxY(PopupPanel.frame), NSMaxY(PopupScreen.frame) - fmax(0, safeTop - 48.0))) return 16;
    dp_record_popup_layout(0, 0);
    if (!dp_show_popup(nextRaw)) return 22;
    // Exercise the same observer paths without requiring a physical unplug or
    // sleep. This verifies relocation math, not a hardware sleep/wake cycle.
    [NSNotificationCenter.defaultCenter postNotificationName:NSApplicationDidChangeScreenParametersNotification object:nil];
    [NSWorkspace.sharedWorkspace.notificationCenter postNotificationName:NSWorkspaceDidWakeNotification object:nil];
    if (!Near(NSMaxY(PopupPanel.frame), NSMaxY(PopupScreen.frame) - safeTop)) return 23;
    dp_record_popup_layout(2, fmin(48.0, safeTop));
    [NSNotificationCenter.defaultCenter postNotificationName:NSApplicationDidChangeScreenParametersNotification object:nil];
    if (!Near(NSMaxY(PopupPanel.frame), NSMaxY(PopupScreen.frame) - fmax(0, safeTop - 48.0))) return 29;
    dp_set_popup_display_change_callback(ObserveDisplayChange);
    DisplayConfigurationChanged(CGMainDisplayID(), kCGDisplayBeginConfigurationFlag, NULL);
    PumpNativeEvents(.05);
    if (PopupPanel.visible || !dp_show_popup(nextRaw) || PopupPanel.visible) return 89;
    DisplayConfigurationChanged(CGMainDisplayID(), kCGDisplaySetMainFlag, NULL);
    PumpNativeEvents(.05);
    if (!DisplayChangeCalls || !dp_show_popup(nextRaw) || !PopupPanel.visible) return 90;
    dp_set_popup_display_change_callback(NULL);
    puts("reconfigurationCallbacks simulatedBeforeAndAfter=1 orderingHeldUntilReady=1 visiblePrimaryRestored=1");
    if (!dp_hide_popup(nextRaw)) return 24;

    __block BOOL backgroundDone = NO;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        char locale[256] = {0};
        dp_system_locale(locale, sizeof(locale));
        BOOL hasLocale = strlen(locale) > 0;
        dispatch_async(dispatch_get_main_queue(), ^{ backgroundDone = hasLocale; });
    });
    deadline = [NSDate dateWithTimeIntervalSinceNow:3];
    while (!backgroundDone && deadline.timeIntervalSinceNow > 0)
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]];
    if (!backgroundDone) return 17;
    [focus orderOut:nil];
    [NSStatusBar.systemStatusBar removeStatusItem:statusItem];
    dp_configure_tray_icon(0);
    dp_set_popup_collapse_callback(NULL);
    dp_set_popup_pointer_callback(NULL);
    dp_set_popup_click_callback(NULL);
    printf("PASS: masked native vibrancy, main outside-click/tray exemption, real system-pointer polling, accessory/menu-bar policy, live status-item anchor and popover geometry, NSPanel/nonactivation, source placeholder, captured-click coordinates, moved WebKit JS bridge and first click, outside-click collapse request without hiding, repeated show/hide, three shape positions, screen/wake observer callbacks, main/background-thread bridge; inferredShape=%d safeInset=%.1f\n", display.shape, display.inset);
    return 0;
} }
