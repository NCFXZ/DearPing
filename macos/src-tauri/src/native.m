#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <ServiceManagement/ServiceManagement.h>
#import <WebKit/WebKit.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#import <IOKit/pwr_mgt/IOPMLib.h>
#include <pthread.h>
#include <stdatomic.h>
#include <libproc.h>

// Every AppKit access goes through this bridge. In setup the caller already runs
// on the main thread; dispatching synchronously there would deadlock.
static void OnMain(void (^work)(void)) {
    if ([NSThread isMainThread]) work();
    else dispatch_sync(dispatch_get_main_queue(), work);
}

static void (*SystemQuitCallback)(void);

// NSApp terminate: otherwise defaults to immediate termination in Tao, whose
// delegate only observes applicationWillTerminate:. Preserve that delegate and
// all its other selectors; the final Tauri app.exit uses its event-loop exit.
@interface DearPingApplicationDelegateProxy : NSObject <NSApplicationDelegate>
@property (strong) id<NSApplicationDelegate> originalDelegate;
@end
@implementation DearPingApplicationDelegateProxy
- (BOOL)respondsToSelector:(SEL)selector {
    return [super respondsToSelector:selector] || [self.originalDelegate respondsToSelector:selector];
}
- (BOOL)conformsToProtocol:(Protocol *)protocol {
    return [super conformsToProtocol:protocol] || [self.originalDelegate conformsToProtocol:protocol];
}
- (id)forwardingTargetForSelector:(SEL)selector {
    if ([self.originalDelegate respondsToSelector:selector]) return self.originalDelegate;
    return [super forwardingTargetForSelector:selector];
}
- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)sender {
    void (*callback)(void) = SystemQuitCallback;
    if (callback) {
        // AppKit invokes the application delegate on its main thread. The Rust
        // bridge copies its Arc before calling the handler, without a held lock.
        OnMain(^{ callback(); });
        return NSTerminateCancel;
    }
    if ([self.originalDelegate respondsToSelector:_cmd]) return [self.originalDelegate applicationShouldTerminate:sender];
    return NSTerminateNow;
}
@end
static DearPingApplicationDelegateProxy *ApplicationDelegateProxy;

void dp_set_system_quit_callback(void (*callback)(void)) {
    OnMain(^{
        SystemQuitCallback = callback;
        id<NSApplicationDelegate> current = NSApp.delegate;
        if (!callback) {
            if (current == ApplicationDelegateProxy) NSApp.delegate = ApplicationDelegateProxy.originalDelegate;
            ApplicationDelegateProxy = nil;
            return;
        }
        if (current == ApplicationDelegateProxy && ApplicationDelegateProxy) return;
        ApplicationDelegateProxy = [DearPingApplicationDelegateProxy new];
        ApplicationDelegateProxy.originalDelegate = current;
        NSApp.delegate = ApplicationDelegateProxy;
    });
}

static void CopyString(NSString *value, char *out, size_t capacity) {
    if (out == NULL || capacity == 0) return;
    const char *utf8 = value.UTF8String ?: "";
    strlcpy(out, utf8, capacity);
}

// A real NSPanel owns the popup's existing WebView tree. Do not change a Tauri
// NSWindow's Objective-C class or reinterpret its NSView handle as an NSWindow.
@interface DearPingNotificationPanel : NSPanel
@end
@implementation DearPingNotificationPanel
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
@end

static NSWindow *PopupSource;
static DearPingNotificationPanel *PopupPanel;
static NSScreen *PopupScreen;
static NSView *PopupRoot;
static NSBezierPath *PopupInputPath;
static NSRect PopupMenuInputRect;
static BOOL PopupHasMenuInput;
static BOOL PopupOwnsMouseDrag;
static BOOL PopupExternalMouseDrag;
static id ScreenObserver;
static _Atomic(bool) DisplayReconfiguring;
static _Atomic(unsigned) DisplayConfigurationGeneration;
static _Atomic(bool) MirrorTopologyUnconfirmed = true;
static id WakeObserver;
static id PopupOcclusionObserver;
static id PopupActiveSpaceObserver;
static int LastUiShape;
static double LastUiInset;
static NSStatusItem *MenuStatusItem;
static NSTimeInterval LastTrayLeftDownTime;
static NSImage *MenuBaseImage;
static NSImage *MenuBackImage;
static NSImage *MenuFrontImage;
static BOOL MenuDndEnabled;
static NSColor *MenuDndLightColor;
static NSColor *MenuDndDarkColor;
static id MenuMovedObserver;
static id MenuResizedObserver;
static void (*PopupCollapseCallback)(void);
static id LocalMouseObserver;
static id GlobalMouseObserver;
static NSWindow *MainPopoverWindow;
static uintptr_t MainPopoverRaw;
static BOOL MainPopoverPinned = NO;
static BOOL MainPopoverHiding = NO;
static NSUInteger MainPopoverAnimGen = 0;
static void (*PopoverVisibilityCallback)(int) = NULL;
static NSVisualEffectView *MainPopoverEffect;
static NSView *MainPopoverSolidFallback;
static id MainOcclusionObserver;
static id ActiveSpaceObserver;
static id MainWakeObserver;
static id AccessibilityDisplayObserver;
static void (*PopupPointerCallback)(double, double, int);
static void (*PopupClickCallback)(double, double, int);
static NSTimer *PopupPointerTimer;
static void (*PopupDisplayChangeCallback)(void);
#if defined(DEARPING_DEBUG_SMOKE)
static _Atomic(int) FixturePrivacy = -1;
#endif
typedef struct { double width, height, top; } DPCameraGeometry;

int dp_position_popover(uintptr_t raw);
void dp_set_popup_collapse_callback(void (*callback)(void));

static void PrepareWebViews(NSView *view) {
    if ([view isKindOfClass:WKWebView.class]) {
        WKWebView *web = (WKWebView *)view;
        // Public API: hidden/occluded accessory windows must not remain fully
        // suspended after Show Desktop, a Space change, or waking the display.
        if (@available(macOS 14.0, *)) {
            web.configuration.preferences.inactiveSchedulingPolicy = WKInactiveSchedulingPolicyNone;
        }
        web.needsDisplay = YES;
        [web layoutSubtreeIfNeeded];
    }
    for (NSView *child in view.subviews) PrepareWebViews(child);
}

static NSBezierPath *G3RoundedPath(NSSize size, double radius) {
    // Same available-edge smoothing as shared/ui/src/utils/g3Squircle.ts.
    double reach = fmin(size.width, size.height) / 2;
    if (radius <= .25 || reach <= .5) return [NSBezierPath bezierPathWithRect:(NSRect){NSZeroPoint,size}];
    double r = fmin(radius,reach), p = fmin(r * 1.6,reach);
    double beta = M_PI / 4 * fmax(0,fmin(.6,p/r-1));
    double u,v,cp1,cp2;
    if(beta<1e-4) { u=r;v=0;cp1=r;cp2=r-.55228475*r; }
    else {
        double sinB=sin(beta),cosB=cos(beta);
        v=r*(1-cosB);u=r*(1-sinB);
        cp2=u+v/tan(beta);double length=v/sinB;
        cp1=fmin(p,cp2+1.5*length*length*length/(r*v));
    }
    double w = size.width, h = size.height, angle = beta * 180 / M_PI;
    NSBezierPath *path = [NSBezierPath bezierPath];
    [path moveToPoint:NSMakePoint(p, 0)];
    [path lineToPoint:NSMakePoint(w - p, 0)];
    [path curveToPoint:NSMakePoint(w - u, v) controlPoint1:NSMakePoint(w - cp1, 0) controlPoint2:NSMakePoint(w - cp2, 0)];
    [path appendBezierPathWithArcWithCenter:NSMakePoint(w - r, r) radius:r startAngle:-90 + angle endAngle:-angle clockwise:NO];
    [path curveToPoint:NSMakePoint(w, p) controlPoint1:NSMakePoint(w, cp2) controlPoint2:NSMakePoint(w, cp1)];
    [path lineToPoint:NSMakePoint(w, h - p)];
    [path curveToPoint:NSMakePoint(w - v, h - u) controlPoint1:NSMakePoint(w, h - cp1) controlPoint2:NSMakePoint(w, h - cp2)];
    [path appendBezierPathWithArcWithCenter:NSMakePoint(w - r, h - r) radius:r startAngle:angle endAngle:90 - angle clockwise:NO];
    [path curveToPoint:NSMakePoint(w - p, h) controlPoint1:NSMakePoint(w - cp2, h) controlPoint2:NSMakePoint(w - cp1, h)];
    [path lineToPoint:NSMakePoint(p, h)];
    [path curveToPoint:NSMakePoint(u, h - v) controlPoint1:NSMakePoint(cp1, h) controlPoint2:NSMakePoint(cp2, h)];
    [path appendBezierPathWithArcWithCenter:NSMakePoint(r, h - r) radius:r startAngle:90 + angle endAngle:180 - angle clockwise:NO];
    [path curveToPoint:NSMakePoint(0, h - p) controlPoint1:NSMakePoint(0, h - cp2) controlPoint2:NSMakePoint(0, h - cp1)];
    [path lineToPoint:NSMakePoint(0, p)];
    [path curveToPoint:NSMakePoint(v, u) controlPoint1:NSMakePoint(0, cp1) controlPoint2:NSMakePoint(0, cp2)];
    [path appendBezierPathWithArcWithCenter:NSMakePoint(r, r) radius:r startAngle:180 + angle endAngle:270 - angle clockwise:NO];
    [path curveToPoint:NSMakePoint(p, 0) controlPoint1:NSMakePoint(cp2, 0) controlPoint2:NSMakePoint(cp1, 0)];
    [path closePath];
    return path;
}

static NSBezierPath *PopoverMaskPath(NSSize size) { return G3RoundedPath(size,22); }

static void AppendInputQuadratic(NSBezierPath *path, NSPoint control, NSPoint end) {
    NSPoint start=path.currentPoint;
    [path curveToPoint:end controlPoint1:NSMakePoint(start.x+2*(control.x-start.x)/3,start.y+2*(control.y-start.y)/3)
        controlPoint2:NSMakePoint(end.x+2*(control.x-end.x)/3,end.y+2*(control.y-end.y)/3)];
}

static NSBezierPath *PopupFrameInputPath(const double *f) {
    double x=f[0],y=f[1],w=f[2],h=f[3];
    if(w<=0||h<=0)return nil;
    NSBezierPath *path;
    if(f[6]!=0) {
        path=G3RoundedPath(NSMakeSize(w,h),fmax(0,f[5]));
        NSAffineTransform *translation=[NSAffineTransform transform];[translation translateXBy:x yBy:y];
        [path transformUsingAffineTransform:translation];
        return path;
    }
    if(w<=2||h<=.5)return nil;
    double top=fmax(0,f[4]),bottom=fmax(0,f[5]),scale=fmin(1,h/fmax(1,top+bottom));
    top=fmin(w/2,top*scale);bottom=fmin(w/2,bottom*scale);
    double right=x+w;
    path=[NSBezierPath bezierPath];
    [path moveToPoint:NSMakePoint(x-top,y)];
    AppendInputQuadratic(path,NSMakePoint(x,y),NSMakePoint(x,y+top));
    [path lineToPoint:NSMakePoint(x,y+h-bottom)];
    AppendInputQuadratic(path,NSMakePoint(x,y+h),NSMakePoint(x+bottom,y+h));
    [path lineToPoint:NSMakePoint(right-bottom,y+h)];
    AppendInputQuadratic(path,NSMakePoint(right,y+h),NSMakePoint(right,y+h-bottom));
    [path lineToPoint:NSMakePoint(right,y+top)];
    AppendInputQuadratic(path,NSMakePoint(right,y),NSMakePoint(right+top,y));
    [path closePath];return path;
}

static NSPoint PopupCanvasPoint(NSPoint screenPoint) {
    NSPoint windowPoint=[PopupPanel convertPointFromScreen:screenPoint];
    NSPoint point=[PopupRoot convertPoint:windowPoint fromView:nil];
    return NSMakePoint(point.x-NSMinX(PopupRoot.bounds),PopupRoot.flipped?point.y-NSMinY(PopupRoot.bounds):NSMaxY(PopupRoot.bounds)-point.y);
}

static BOOL PopupInputContainsScreenPoint(NSPoint screenPoint) {
    if(!PopupRoot||!PopupPanel.visible)return NO;
    NSPoint point=PopupCanvasPoint(screenPoint);
    if(point.x<0||point.y<0||point.x>=PopupRoot.bounds.size.width||point.y>=PopupRoot.bounds.size.height)return NO;
    return [PopupInputPath containsPoint:point]||(PopupHasMenuInput&&NSPointInRect(point,PopupMenuInputRect));
}

static void UpdatePopupMouseRouting(NSPoint screenPoint) {
    if(!PopupPanel)return;
    BOOL externalDrag=PopupExternalMouseDrag||((NSEvent.pressedMouseButtons!=0)&&!PopupOwnsMouseDrag);
    BOOL capture=PopupPanel.visible&&(PopupOwnsMouseDrag||(!externalDrag&&PopupInputContainsScreenPoint(screenPoint)));
    if(PopupPanel.ignoresMouseEvents==capture)PopupPanel.ignoresMouseEvents=!capture;
}

static void ClearPopupInputRegion(void) {
    PopupInputPath=nil;PopupHasMenuInput=NO;PopupOwnsMouseDrag=NO;PopupExternalMouseDrag=NO;
    PopupPanel.ignoresMouseEvents=YES;
}

// Private FFI with fixed-size arrays; OnMain is synchronous, so borrowed Rust
// stack buffers are copied before returning. No UI/backend model is inspected.
void dp_set_popup_input_region(const double *frame,size_t frameCount,const double *menu,size_t menuCount) {
    OnMain(^{
        PopupInputPath=nil;PopupHasMenuInput=NO;
        if(!PopupPanel.visible){ClearPopupInputRegion();return;}
        BOOL frameOK=frame&&frameCount==7;
        for(size_t i=0;frameOK&&i<7;i++)frameOK=isfinite(frame[i]);
        if(frameOK&&frame[2]>0&&frame[3]>0)PopupInputPath=PopupFrameInputPath(frame);
        BOOL menuOK=menu&&menuCount==4;
        for(size_t i=0;menuOK&&i<4;i++)menuOK=isfinite(menu[i]);
        if(menuOK&&menu[2]>0&&menu[3]>0){PopupHasMenuInput=YES;PopupMenuInputRect=NSMakeRect(menu[0],menu[1],menu[2],menu[3]);}
        if(!PopupInputPath&&!PopupHasMenuInput){ClearPopupInputRegion();return;}
        UpdatePopupMouseRouting(NSEvent.mouseLocation);
    });
}

@interface DearPingOpaquePopoverSurface : NSView
@end
@implementation DearPingOpaquePopoverSurface
- (void)drawRect:(__unused NSRect)dirtyRect {
    [NSColor.windowBackgroundColor setFill];
    [PopoverMaskPath(self.bounds.size) fill];
}
@end

static void RefreshPopoverBackdrop(void) {
    BOOL reduce = NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency;
    MainPopoverEffect.hidden = reduce;
    MainPopoverSolidFallback.hidden = !reduce;
    MainPopoverSolidFallback.needsDisplay = YES;
    MainPopoverEffect.needsDisplay = YES;
}

static void RefreshMainPopover(void) {
    if (MainPopoverWindow.visible) {
        dp_position_popover(MainPopoverRaw);
        PrepareWebViews(MainPopoverWindow.contentView);
        MainPopoverWindow.contentView.needsDisplay = YES;
    }
    RefreshPopoverBackdrop();
}

static void NotifyPopoverVisibility(BOOL visible) {
    void (*callback)(int) = PopoverVisibilityCallback;
    if (callback) callback(visible ? 1 : 0);
}

static void ActivateAppForPopover(void) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    [NSApp activateIgnoringOtherApps:YES];
#pragma clang diagnostic pop
}

static void ShowMainPopoverAnimated(NSWindow *window) {
    if (!window) return;
    NSUInteger gen = ++MainPopoverAnimGen;
    BOOL wasHiding = MainPopoverHiding;
    MainPopoverHiding = NO;
    NotifyPopoverVisibility(YES);
    BOOL reduceMotion = NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
    if (reduceMotion) {
        window.alphaValue = 1.0;
        [window makeKeyAndOrderFront:nil];
        ActivateAppForPopover();
        dp_position_popover(MainPopoverRaw);
        RefreshMainPopover();
        return;
    }
    if (!window.visible && !wasHiding) {
        window.alphaValue = 0.0;
    }
    [window makeKeyAndOrderFront:nil];
    ActivateAppForPopover();
    dp_position_popover(MainPopoverRaw);
    RefreshMainPopover();
    [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
        ctx.duration = 0.13;
        ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22f :1.0f :0.36f :1.0f];
        window.animator.alphaValue = 1.0;
    } completionHandler:^{
        if (MainPopoverAnimGen != gen) return;
        window.alphaValue = 1.0;
    }];
}

static void HideMainPopoverAnimated(NSWindow *window, BOOL immediate) {
    if (!window) return;
    if (!window.visible) {
        MainPopoverAnimGen++;
        MainPopoverHiding = NO;
        NotifyPopoverVisibility(NO);
        return;
    }
    if (MainPopoverHiding && !immediate) return;
    NSUInteger gen = ++MainPopoverAnimGen;
    MainPopoverHiding = YES;
    NotifyPopoverVisibility(NO);
    BOOL reduceMotion = immediate || NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
    if (reduceMotion) {
        [window orderOut:nil];
        window.alphaValue = 1.0;
        MainPopoverHiding = NO;
        return;
    }
    [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
        ctx.duration = 0.10;
        ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.4f :0.0f :1.0f :1.0f];
        window.animator.alphaValue = 0.0;
    } completionHandler:^{
        if (MainPopoverAnimGen != gen) return;
        [window orderOut:nil];
        window.alphaValue = 1.0;
        MainPopoverHiding = NO;
    }];
}

// The rear heart stays a native status-button template. Only the original
// foreground-heart mask is tinted, on the exact same image canvas. This avoids
// double alpha edges and leaves AppKit in charge of rear-heart contrast.
@interface DearPingMenuDndHeart : NSView
@property (readonly, strong) NSImageView *frontView;
@end
@implementation DearPingMenuDndHeart
- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (self) {
        _frontView = [[NSImageView alloc] initWithFrame:NSZeroRect];
        _frontView.imageScaling = NSImageScaleAxesIndependently;
        _frontView.imageFrameStyle = NSImageFrameNone;
        _frontView.editable = NO;
        _frontView.accessibilityElement = NO;
        _frontView.identifier = @"dearping-dnd-front-heart";
        [self addSubview:_frontView];
        self.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        self.accessibilityElement = NO;
        self.identifier = @"dearping-dnd-heart-overlay";
    }
    return self;
}
- (NSView *)hitTest:(__unused NSPoint)point { return nil; }
- (void)layout {
    [super layout];
    NSStatusBarButton *button = (NSStatusBarButton *)self.superview;
    if (![button isKindOfClass:NSStatusBarButton.class]) return;
    self.frontView.frame = [self convertRect:[button.cell imageRectForBounds:button.bounds] fromView:button];
    self.frontView.image = MenuFrontImage;
    NSString *match = [self.effectiveAppearance bestMatchFromAppearancesWithNames:@[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]];
    self.frontView.contentTintColor = [match isEqualToString:NSAppearanceNameDarkAqua] ? MenuDndDarkColor : MenuDndLightColor;
}
- (void)viewDidChangeEffectiveAppearance {
    [super viewDidChangeEffectiveAppearance];
    self.needsLayout = YES;
}
@end
static DearPingMenuDndHeart *MenuDndHeart;

static void ApplyTrayDndImage(void) {
    NSStatusBarButton *button = MenuStatusItem.button;
    if (!button || !MenuBaseImage || !MenuBackImage || !MenuFrontImage) return;
    // Image dimensions determine the menu-bar item width. Keep both masks equal
    // to the untouched original image, including its transparent padding.
    MenuBackImage.size = MenuBaseImage.size;
    MenuFrontImage.size = MenuBaseImage.size;
    button.image = MenuDndEnabled ? MenuBackImage : MenuBaseImage;
    if (!MenuDndHeart) MenuDndHeart = [[DearPingMenuDndHeart alloc] initWithFrame:button.bounds];
    if (MenuDndHeart.superview != button) {
        [MenuDndHeart removeFromSuperview];
        MenuDndHeart.frame = button.bounds;
        [button addSubview:MenuDndHeart];
    }
    MenuDndHeart.hidden = !MenuDndEnabled;
    MenuDndHeart.needsLayout = YES;
    [MenuDndHeart layoutSubtreeIfNeeded];
    [button setNeedsDisplay:YES];
}

static NSColor *DndColor(uint32_t rgb) {
    return [NSColor colorWithSRGBRed:((rgb >> 16) & 255) / 255.0
        green:((rgb >> 8) & 255) / 255.0 blue:(rgb & 255) / 255.0 alpha:1];
}

void dp_set_dnd_heart_images(const uint8_t *back, size_t backLength, const uint8_t *front, size_t frontLength, uint32_t lightRGB, uint32_t darkRGB) {
    OnMain(^{
        if (!back || !front || !backLength || !frontLength) return;
        NSImage *rear = [[NSImage alloc] initWithData:[NSData dataWithBytes:back length:backLength]];
        NSImage *fore = [[NSImage alloc] initWithData:[NSData dataWithBytes:front length:frontLength]];
        if (!rear || !fore) return;
        rear.template = YES;
        fore.template = YES;
        MenuBackImage = rear;
        MenuFrontImage = fore;
        MenuDndLightColor = DndColor(lightRGB);
        MenuDndDarkColor = DndColor(darkRGB);
        ApplyTrayDndImage();
    });
}

void dp_set_tray_dnd(int enabled) {
    OnMain(^{
        BOOL desired = enabled != 0;
        if (MenuDndEnabled == desired && MenuDndHeart && MenuDndHeart.hidden == !desired) return;
        MenuDndEnabled = desired;
        ApplyTrayDndImage();
    });
}

enum { DPMirrored = 1, DPRemoteShared = 2 };

static boolean_t DisplayIsMirrored(CGDirectDisplayID display) {
    return CGDisplayIsInMirrorSet(display) || CGDisplayIsInHWMirrorSet(display)
        || CGDisplayMirrorsDisplay(display) != kCGNullDirectDisplay;
}

static BOOL AnyMirroredDisplay(const CGDirectDisplayID *ids, uint32_t count,
    boolean_t (*isMirrored)(CGDirectDisplayID)) {
    for (uint32_t i = 0; i < count; i++) if (isMirrored(ids[i])) return YES;
    return NO;
}

static BOOL DisplaysMirrored(void) {
#if defined(DEARPING_DEBUG_SMOKE)
    if (FixturePrivacy >= 0) return (FixturePrivacy & DPMirrored) != 0;
#endif
    // Hardware-mirrored secondaries can be online without being drawable
    // NSScreens. Include all mirror groups, including two secondary outputs.
    static BOOL lastKnown = YES;
    CGDirectDisplayID local[16];
    uint32_t count = 0;
    if (CGGetOnlineDisplayList(0, NULL, &count) != kCGErrorSuccess || !count) return lastKnown || MirrorTopologyUnconfirmed;
    CGDirectDisplayID *ids = count <= 16 ? local : calloc(count, sizeof(*ids));
    if (ids) {
        uint32_t found = 0;
        if (CGGetOnlineDisplayList(count, ids, &found) == kCGErrorSuccess && found) {
            lastKnown = AnyMirroredDisplay(ids, found, DisplayIsMirrored);
            if (!DisplayReconfiguring) MirrorTopologyUnconfirmed = false;
        }
        if (ids != local) free(ids);
    }
    return lastKnown || (MirrorTopologyUnconfirmed && !DisplayReconfiguring);
}

static BOOL IsAppleRemoteViewerAssertion(NSDictionary *assertion) {
    return [assertion[(__bridge NSString *)kIOPMAssertionTypeKey] isEqual:(__bridge NSString *)kIOPMAssertionTypePreventSystemSleep]
        && [assertion[(__bridge NSString *)kIOPMAssertionNameKey] isEqual:@"Remote user is connected"]
        && [assertion[(__bridge NSString *)kIOPMAssertionLevelKey] integerValue] != 0;
}

static _Atomic(bool) HideDuringRemote = true;
static _Atomic(bool) RemoteViewerConnected;
static pthread_mutex_t RemoteSampleLock = PTHREAD_MUTEX_INITIALIZER;

static BOOL ReadRemoteViewer(BOOL previous) {
    // The system-wide status is cheap. Enumerate individual assertions only
    // while a PreventSystemSleep assertion exists and keep the last known
    // state if powerd is temporarily unavailable.
    CFDictionaryRef raw = NULL;
    if (IOPMCopyAssertionsStatus(&raw) != kIOReturnSuccess || !raw) return previous;
    NSDictionary *status = CFBridgingRelease(raw);
    if (![status[(__bridge NSString *)kIOPMAssertionTypePreventSystemSleep] integerValue]) return NO;
    raw = NULL;
    if (IOPMCopyAssertionsByProcess(&raw) != kIOReturnSuccess || !raw) return previous;
    NSDictionary *byPID = CFBridgingRelease(raw);
    for (NSNumber *pid in byPID) {
        for (NSDictionary *assertion in byPID[pid]) {
            if (!IsAppleRemoteViewerAssertion(assertion)) continue;
            char executable[PROC_PIDPATHINFO_MAXSIZE] = {0};
            if (proc_pidpath(pid.intValue, executable, sizeof(executable)) > 0 &&
                strcmp(executable, "/System/Library/CoreServices/RemoteManagement/screensharingd.bundle/Contents/MacOS/screensharingd") == 0) return YES;
        }
    }
    return NO;
}

static BOOL RemoteSharingActive(BOOL refresh) {
#if defined(DEARPING_DEBUG_SMOKE)
    int fixture = FixturePrivacy;
    if (fixture >= 0) return (fixture & DPRemoteShared) != 0;
#endif
    if (!refresh) return RemoteViewerConnected;
    pthread_mutex_lock(&RemoteSampleLock);
    RemoteViewerConnected = ReadRemoteViewer(RemoteViewerConnected);
    BOOL result = RemoteViewerConnected;
    pthread_mutex_unlock(&RemoteSampleLock);
    return result;
}

int dp_popup_privacy_state(void) {
    __block int state = 0;
    OnMain(^{ state = (DisplaysMirrored() ? DPMirrored : 0) | (RemoteSharingActive(NO) ? DPRemoteShared : 0); });
    return state;
}

void dp_set_hide_during_remote(int enabled) {
    bool previous = atomic_exchange(&HideDuringRemote, enabled != 0);
    if (enabled && !previous) RemoteSharingActive(YES);
}

static void StopPopupPointerPolling(BOOL notifyOutside) {
    BOOL wasRunning = PopupPointerTimer != nil;
    [PopupPointerTimer invalidate];
    PopupPointerTimer = nil;
    if (notifyOutside && wasRunning && PopupPointerCallback) PopupPointerCallback(0, 0, 0);
}

static void PollPopupPointer(void) {
    if (!PopupPanel.visible || !PopupPointerCallback || !PopupRoot) {
        StopPopupPointerPolling(YES);
        return;
    }
    // Recover from a mouse-up lost while the machine slept or another app
    // entered a tracking loop. A real external drag still has buttons pressed.
    if(NSEvent.pressedMouseButtons==0){PopupOwnsMouseDrag=NO;PopupExternalMouseDrag=NO;}
    UpdatePopupMouseRouting(NSEvent.mouseLocation);
    NSPoint point = PopupCanvasPoint(NSEvent.mouseLocation);
    NSSize size = PopupRoot.bounds.size;
    BOOL inside = point.x >= 0 && point.y >= 0 && point.x < size.width && point.y < size.height;
    PopupPointerCallback(point.x, point.y, inside);
}

static void ReportPopupClick(NSPoint screenPoint) {
    if (!PopupClickCallback || !PopupRoot) return;
    NSPoint point = PopupCanvasPoint(screenPoint);
    NSSize size = PopupRoot.bounds.size;
    BOOL inside = point.x >= 0 && point.y >= 0 && point.x < size.width && point.y < size.height;
    PopupClickCallback(point.x, point.y, inside);
}

static void StartPopupPointerPolling(void) {
    if (PopupPointerTimer || !PopupPointerCallback || !PopupPanel.visible) return;
    PopupPointerTimer = [NSTimer timerWithTimeInterval:1.0 / 30 repeats:YES block:^(__unused NSTimer *timer) {
        PollPopupPointer();
    }];
    [NSRunLoop.mainRunLoop addTimer:PopupPointerTimer forMode:NSRunLoopCommonModes];
    PollPopupPointer();
}

void dp_set_popup_pointer_callback(void (*callback)(double, double, int)) {
    OnMain(^{
        PopupPointerCallback = callback;
        if (callback) StartPopupPointerPolling();
        else StopPopupPointerPolling(NO);
    });
}

void dp_set_popup_click_callback(void (*callback)(double, double, int)) {
    OnMain(^{
        PopupClickCallback = callback;
        if (callback) dp_set_popup_collapse_callback(PopupCollapseCallback);
    });
}

// NSScreen's auxiliary rectangles use global AppKit points. Derive each
// display's cutout rather than assigning dimensions to a Mac model name.
static BOOL CameraGeometryForFrames(NSRect frame, double safeTop, NSRect left,
    NSRect right, DPCameraGeometry *out, CGFloat *centerX) {
    if (out) *out = (DPCameraGeometry){0, 0, 0};
    if (centerX) *centerX = NSMidX(frame);
    if (safeTop <= 0 || NSIsEmptyRect(left) || NSIsEmptyRect(right)) return NO;
    double gapLeft = NSMaxX(left), gapRight = NSMinX(right);
    if (gapRight <= gapLeft || gapLeft < NSMinX(frame) || gapRight > NSMaxX(frame)) return NO;
    double rawTop = fmax(0, NSMaxY(frame) - fmax(NSMaxY(left), NSMaxY(right)));
    double canvasOffset = fmax(0, safeTop - 48.0);
    double top = fmax(0, rawTop - canvasOffset);
    double height = fmax(0, fmin(48.0 - top, safeTop - fmax(rawTop, canvasOffset)));
    if (height <= 0) return NO;
    if (out) *out = (DPCameraGeometry){gapRight - gapLeft, height, top};
    if (centerX) *centerX = (gapLeft + gapRight) / 2.0;
    return YES;
}

static BOOL CameraGeometryForScreen(NSScreen *screen, DPCameraGeometry *out, CGFloat *centerX) {
    return CameraGeometryForFrames(screen.frame, screen.safeAreaInsets.top,
        screen.auxiliaryTopLeftArea, screen.auxiliaryTopRightArea, out, centerX);
}

// 0=plain, 1=notch (top-attached cutout), 2=capsule (floating pill cutout with top gap).
static int PopupShapeForFrames(NSRect frame, double safeTop, NSRect left, NSRect right) {
    DPCameraGeometry camera = {0, 0, 0};
    if (!CameraGeometryForFrames(frame, safeTop, left, right, &camera, NULL)) return 0;
    double rawTop = fmax(0, NSMaxY(frame) - fmax(NSMaxY(left), NSMaxY(right)));
    return rawTop > 0.5 ? 2 : 1;
}

static NSRect TrayItemScreenFrame(void) {
    NSStatusBarButton *button = MenuStatusItem.button;
    NSWindow *statusWindow = button.window;
    if (!statusWindow) return NSZeroRect;
    NSRect buttonRect = [statusWindow convertRectToScreen:[button convertRect:button.bounds toView:nil]];
    return NSUnionRect(statusWindow.frame, buttonRect);
}

static void HandlePopupOutsideMouseDownEvent(NSPoint screenPoint, BOOL isLeftDown) {
    // Report input to the shared UI without hiding the notification, acknowledging
    // a message, or changing unread/snooze service state.
    if (PopupPanel.visible) {
        if (PopupClickCallback) {
            // Report every real local/global mouse-down, including coordinates
            // in the camera gap or transparent canvas. Shared UI owns exact hit
            // testing against its current shell. Do not also emit legacy collapse.
            ReportPopupClick(screenPoint);
        } else if (!NSPointInRect(screenPoint, PopupPanel.frame)) {
            void (*callback)(void) = PopupCollapseCallback;
            if (callback) callback();
        }
    }
    if (MainPopoverWindow.visible && !MainPopoverHiding) {
        NSPoint inWindow = [MainPopoverWindow convertPointFromScreen:screenPoint];
        NSPoint inSurface;
        NSSize surfaceSize;
        if (MainPopoverEffect) {
            inSurface = [MainPopoverEffect convertPoint:inWindow fromView:nil];
            surfaceSize = MainPopoverEffect.bounds.size;
        } else {
            NSPoint inRoot = [MainPopoverWindow.contentView convertPoint:inWindow fromView:nil];
            inSurface = NSMakePoint(inRoot.x - 26, inRoot.y - (MainPopoverWindow.contentView.bounds.size.height - 482));
            surfaceSize = NSMakeSize(366, 482);
        }
        BOOL insideSurface = [PopoverMaskPath(surfaceSize) containsPoint:inSurface];
        NSRect trayFrame = TrayItemScreenFrame();
        BOOL hitTray = NSPointInRect(screenPoint, trayFrame);
        if (isLeftDown && hitTray) {
            // Let the tray's own toggle handle its complete mouse-down/up gesture.
            // Hiding on mouse-down (here or via Focused(false)) would make mouse-up reopen the window.
            LastTrayLeftDownTime = NSProcessInfo.processInfo.systemUptime;
            return;
        }
        if (!MainPopoverPinned && !insideSurface && !hitTray) {
            HideMainPopoverAnimated(MainPopoverWindow, NO);
        }
    }
}

__attribute__((unused)) static void HandlePopupOutsideMouseDown(NSPoint screenPoint) {
    HandlePopupOutsideMouseDownEvent(screenPoint, YES);
}

void dp_set_popover_pinned(int pinned) {
    OnMain(^{
        MainPopoverPinned = pinned ? YES : NO;
    });
}

int dp_is_tray_click_active(void) {
    __block int active = 0;
    OnMain(^{
        NSRect trayFrame = TrayItemScreenFrame();
        if (NSIsEmptyRect(trayFrame)) return;
        BOOL overTray = NSPointInRect(NSEvent.mouseLocation, trayFrame);
        BOOL leftDown = (NSEvent.pressedMouseButtons & 1) != 0;
        BOOL recentLeftDown = LastTrayLeftDownTime > 0
            && (NSProcessInfo.processInfo.systemUptime - LastTrayLeftDownTime) < 0.35;
        if (overTray && (leftDown || recentLeftDown)) active = 1;
    });
    return active;
}

static NSPoint ScreenPointForMouseEvent(NSEvent *event) {
    if (event.window) return [event.window convertPointToScreen:event.locationInWindow];
    // Use the position captured by mouse-down, not the pointer's later location
    // when the global callback runs. Quartz uses the primary screen's top-left;
    // AppKit uses its bottom-left. Both coordinates are logical points.
    CGEventRef cgEvent = event.CGEvent;
    if (cgEvent && NSScreen.screens.count) {
        CGPoint point = CGEventGetLocation(cgEvent);
        if (isfinite(point.x) && isfinite(point.y)) {
            return NSMakePoint(point.x, NSMaxY(NSScreen.screens.firstObject.frame) - point.y);
        }
    }
    return NSEvent.mouseLocation;
}

static void HandlePopupMonitoredMouseEvent(NSEvent *event) {
    NSPoint point=ScreenPointForMouseEvent(event);
    BOOL down=event.type==NSEventTypeLeftMouseDown||event.type==NSEventTypeRightMouseDown||event.type==NSEventTypeOtherMouseDown;
    BOOL up=event.type==NSEventTypeLeftMouseUp||event.type==NSEventTypeRightMouseUp||event.type==NSEventTypeOtherMouseUp;
    if(down) {
        PopupOwnsMouseDrag=event.window==PopupPanel&&!PopupPanel.ignoresMouseEvents&&PopupInputContainsScreenPoint(point);
        PopupExternalMouseDrag=!PopupOwnsMouseDrag;
    } else if(up) { PopupOwnsMouseDrag=NO;PopupExternalMouseDrag=NO; }
    UpdatePopupMouseRouting(point);
    if(down)HandlePopupOutsideMouseDownEvent(point, event.type == NSEventTypeLeftMouseDown);
}

void dp_set_popup_collapse_callback(void (*callback)(void)) {
    OnMain(^{
        PopupCollapseCallback = callback;
        NSEventMask mask = NSEventMaskLeftMouseDown|NSEventMaskRightMouseDown|NSEventMaskOtherMouseDown
            |NSEventMaskLeftMouseUp|NSEventMaskRightMouseUp|NSEventMaskOtherMouseUp
            |NSEventMaskMouseMoved|NSEventMaskLeftMouseDragged|NSEventMaskRightMouseDragged|NSEventMaskOtherMouseDragged;
        if (!LocalMouseObserver) {
            LocalMouseObserver = [NSEvent addLocalMonitorForEventsMatchingMask:mask handler:^NSEvent *(NSEvent *event) {
                OnMain(^{
                    HandlePopupMonitoredMouseEvent(event);
                });
                return event;
            }];
        }
        if (!GlobalMouseObserver) {
            // Public mouse-only monitoring needs neither keyboard interception
            // nor screen-recording permission. The original click is untouched.
            GlobalMouseObserver = [NSEvent addGlobalMonitorForEventsMatchingMask:mask handler:^(NSEvent *event) {
                OnMain(^{ HandlePopupMonitoredMouseEvent(event); });
            }];
        }
    });
}

static NSWindow *WindowForView(uintptr_t raw) {
    if (!raw) return nil;
    NSView *view = (__bridge NSView *)(void *)raw;
    return view.window;
}

static NSScreen *PointerScreen(void) {
    NSPoint point = NSEvent.mouseLocation;
    for (NSScreen *screen in NSScreen.screens) {
        if (NSPointInRect(point, screen.frame)) return screen;
    }
    return NSScreen.mainScreen ?: NSScreen.screens.firstObject;
}

static NSScreen *ScreenForMainDisplay(NSArray<NSScreen *> *screens, CGDirectDisplayID mainID) {
    for (NSScreen *screen in screens) {
        if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == mainID) return screen;
    }
    // AppKit also identifies the first drawable screen as the primary screen.
    return screens.firstObject;
}

static NSScreen *PrimaryPopupScreen(void) {
    return ScreenForMainDisplay(NSScreen.screens, CGMainDisplayID());
}

static void RefreshPopupRendering(void) {
    if (!PopupPanel.visible || !PopupRoot) return;
    // Show Desktop can change compositor occlusion without changing Spaces or
    // the NSWindow model frame. Resume the existing WK tree without reordering,
    // activation, reloading, or fighting the system's desktop transition.
    PrepareWebViews(PopupRoot);
    PopupRoot.needsDisplay = YES;
    [PopupPanel displayIfNeeded];
    StartPopupPointerPolling();
}

static void RefreshVisiblePopup(void) {
    OnMain(^{
        if (!PopupPanel || !PopupPanel.visible) return;
        PopupScreen = PrimaryPopupScreen();
        if (!PopupScreen) { [PopupPanel orderOut:nil]; StopPopupPointerPolling(YES); return; }
        NSRect screen = PopupScreen.frame;
        NSSize size = PopupPanel.frame.size;
        // Keep an already displayed card safe until the next host layout event.
        // Its UI may still have the previous monitor's shell/inset; compensate
        // in native position instead of letting controls sit behind a new cutout.
        CGFloat inset = (LastUiShape == 1 || LastUiShape == 2) ? LastUiInset : 0;
        CGFloat offset = fmax(0, PopupScreen.safeAreaInsets.top - inset);
        CGFloat centerX;
        CameraGeometryForScreen(PopupScreen, NULL, &centerX);
        [PopupPanel setFrameOrigin:NSMakePoint(centerX - size.width / 2.0,
            NSMaxY(screen) - size.height - offset)];
    });
}

static void PopupDisplayDidChange(void) {
    if (PopupPanel.visible && (DisplaysMirrored() || (HideDuringRemote && RemoteSharingActive(NO)))) {
        ClearPopupInputRegion();
        [PopupPanel orderOut:nil];
        StopPopupPointerPolling(YES);
    }
    RefreshVisiblePopup();
    RefreshPopupRendering();
    if (PopupDisplayChangeCallback) PopupDisplayChangeCallback();
}

// CoreGraphics announces reconfiguration before AppKit publishes the final
// topology. Suspend only the native surface during this gap. Once the display
// list settles the host either repositions this same popup or queues it unread.
static void DisplayConfigurationChanged(__unused CGDirectDisplayID display,
    CGDisplayChangeSummaryFlags flags, __unused void *context) {
    if (flags & kCGDisplayBeginConfigurationFlag) {
        atomic_fetch_add(&DisplayConfigurationGeneration, 1);
        DisplayReconfiguring = true;
        MirrorTopologyUnconfirmed = true;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (DisplayReconfiguring && PopupPanel.visible) [PopupPanel orderOut:nil];
        });
    } else {
        unsigned generation = DisplayConfigurationGeneration;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (generation != DisplayConfigurationGeneration) return;
            DisplayReconfiguring = false;
            PopupDisplayDidChange();
        });
    }
}

void dp_set_popup_display_change_callback(void (*callback)(void)) {
    OnMain(^{
        PopupDisplayChangeCallback = callback;
        // The periodic work runs off the UI thread and never reads capture
        // contents. Starting or stopping a recorder does not identify a viewer.
        static dispatch_source_t remoteTimer;
        if (callback && !remoteTimer) {
            remoteTimer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0,
                dispatch_get_global_queue(QOS_CLASS_UTILITY, 0));
            dispatch_source_set_timer(remoteTimer, DISPATCH_TIME_NOW, NSEC_PER_SEC, NSEC_PER_SEC / 10);
            dispatch_source_set_event_handler(remoteTimer, ^{
                if (!HideDuringRemote) return;
#if defined(DEARPING_DEBUG_SMOKE)
                if (FixturePrivacy >= 0) return;
#endif
                BOOL previous = RemoteViewerConnected;
                if (RemoteSharingActive(YES) != previous)
                    dispatch_async(dispatch_get_main_queue(), ^{ PopupDisplayDidChange(); });
            });
            dispatch_resume(remoteTimer);
        }
        static BOOL observingCoreGraphics;
        if (callback && !observingCoreGraphics)
            observingCoreGraphics = CGDisplayRegisterReconfigurationCallback(DisplayConfigurationChanged, NULL) == kCGErrorSuccess;
        if (!ScreenObserver) ScreenObserver = [NSNotificationCenter.defaultCenter
            addObserverForName:NSApplicationDidChangeScreenParametersNotification object:nil
            queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *note) { PopupDisplayDidChange(); }];
    });
}

#if defined(DEARPING_DEBUG_SMOKE)
// Linked only in the isolated debug host. There is no webview command for this.
void dp_test_popup_privacy(int flags) {
    OnMain(^{ FixturePrivacy = flags; PopupDisplayDidChange(); });
}
#endif

static BOOL EnsurePopup(uintptr_t raw) {
    if (PopupPanel) return YES;
    NSWindow *source = WindowForView(raw);
    if (!source || !source.contentView) return NO;
    PopupSource = source;
    PopupRoot = source.contentView;
    NSRect frame = [source contentRectForFrameRect:source.frame];
    PopupPanel = [[DearPingNotificationPanel alloc]
        initWithContentRect:frame
        styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    PopupPanel.releasedWhenClosed = NO;
    PopupPanel.opaque = NO;
    PopupPanel.backgroundColor = NSColor.clearColor;
    PopupPanel.alphaValue = 1;
    PopupPanel.hasShadow = NO;
    // The shared SVG owns every visible transition. AppKit must not infer a
    // second utility-panel/order animation around its completed close.
    PopupPanel.animationBehavior = NSWindowAnimationBehaviorNone;
    PopupPanel.hidesOnDeactivate = NO;
    PopupPanel.becomesKeyOnlyIfNeeded = YES;
    PopupPanel.acceptsMouseMovedEvents = YES;
    PopupPanel.ignoresMouseEvents = YES;
    PopupPanel.floatingPanel = YES;
    PopupPanel.level = NSStatusWindowLevel + 1;
    PopupPanel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces
        | NSWindowCollectionBehaviorFullScreenAuxiliary
        | NSWindowCollectionBehaviorStationary
        | NSWindowCollectionBehaviorIgnoresCycle;
    // Keep the source alive for Tauri, but never show its now empty surface.
    source.animationBehavior = NSWindowAnimationBehaviorNone;
    [source orderOut:nil];
    // Tao derives subsequent raw handles from source.contentView, and assumes
    // it is non-nil. Keep a valid (empty) source view after moving the WebView.
    source.contentView = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, frame.size.width, frame.size.height)];
    PopupPanel.contentView = PopupRoot;
    PopupRoot.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    PopupRoot.frame = NSMakeRect(0, 0, frame.size.width, frame.size.height);
    PrepareWebViews(PopupRoot);
    dp_set_popup_display_change_callback(PopupDisplayChangeCallback);
    WakeObserver = [NSWorkspace.sharedWorkspace.notificationCenter
        addObserverForName:NSWorkspaceDidWakeNotification object:nil
        queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *notification) {
            PopupDisplayDidChange();
        }];
    PopupOcclusionObserver = [NSNotificationCenter.defaultCenter
        addObserverForName:NSWindowDidChangeOcclusionStateNotification object:PopupPanel
        queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *notification) {
            RefreshPopupRendering();
        }];
    PopupActiveSpaceObserver = [NSWorkspace.sharedWorkspace.notificationCenter
        addObserverForName:NSWorkspaceActiveSpaceDidChangeNotification object:nil
        queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *notification) {
            RefreshVisiblePopup();
            RefreshPopupRendering();
        }];
    return YES;
}

int dp_configure_popup(uintptr_t raw) {
    __block BOOL ok = NO;
    OnMain(^{ ok = EnsurePopup(raw); });
    return ok;
}

static NSPoint PopupOriginForScreen(NSScreen *screen, NSSize size, int requestedShape) {
    CGFloat centerX;
    BOOL hasCamera = CameraGeometryForScreen(screen, NULL, &centerX);
    BOOL cameraShell = requestedShape == 1 || requestedShape == 2 || (requestedShape < 0 && hasCamera);
    CGFloat safe = screen.safeAreaInsets.top;
    CGFloat offset = cameraShell ? fmax(0, safe - 48.0) : safe;
    return NSMakePoint(centerX - size.width / 2.0, NSMaxY(screen.frame) - size.height - offset);
}

int dp_position_popup(uintptr_t raw, int requested_shape) {
    __block BOOL ok = NO;
    OnMain(^{
        if (!EnsurePopup(raw)) return;
        PopupScreen = PrimaryPopupScreen();
        if (!PopupScreen) return;
        [PopupPanel setFrameOrigin:PopupOriginForScreen(PopupScreen, PopupPanel.frame.size, requested_shape)];
        ok = YES;
    });
    return ok;
}

int dp_show_popup(uintptr_t raw) {
    __block BOOL ok = NO;
    OnMain(^{
        if (!EnsurePopup(raw)) return;
        [PopupSource orderOut:nil];
        if (DisplayReconfiguring) { [PopupPanel orderOut:nil]; ok = YES; return; }
        // Recheck at the actual order, including a remote viewer that arrived
        // since the background sample. An already visible surface is protected
        // by the display callback and the remote observer.
        if (DisplaysMirrored() || (HideDuringRemote && RemoteSharingActive(YES))) {
            [PopupPanel orderOut:nil];
            ClearPopupInputRegion();
            StopPopupPointerPolling(YES);
            if (PopupDisplayChangeCallback) PopupDisplayChangeCallback();
            ok = YES;
            return;
        }
        // orderFrontRegardless does not activate this process or make the panel
        // key. Buttons remain clickable while the user's typing focus stays put.
        [PopupPanel orderFrontRegardless];
        PrepareWebViews(PopupRoot);
        StartPopupPointerPolling();
        ok = YES;
    });
    return ok;
}

int dp_hide_popup(uintptr_t raw) {
    __block BOOL ok = NO;
    OnMain(^{
        ClearPopupInputRegion();
        // Hiding an unused popup must not detach its still-loading WebView.
        if (!PopupPanel) {
            NSWindow *source = WindowForView(raw);
            if (source) { [source orderOut:nil]; ok = YES; }
            StopPopupPointerPolling(YES);
            return;
        }
        [PopupPanel orderOut:nil];
        [PopupSource orderOut:nil];
        StopPopupPointerPolling(YES);
        ok = YES;
    });
    return ok;
}

typedef struct { int shape; double inset; DPCameraGeometry camera; } DPPopupDisplayGeometry;

static DPPopupDisplayGeometry PopupDisplayGeometryForScreen(NSScreen *screen) {
    DPPopupDisplayGeometry geometry = {0};
    if (screen) {
        double safe = screen.safeAreaInsets.top;
        geometry.shape = PopupShapeForFrames(screen.frame, safe, screen.auxiliaryTopLeftArea, screen.auxiliaryTopRightArea);
        geometry.inset = fmax(0, fmin(48.0, safe));
        CameraGeometryForScreen(screen, &geometry.camera, NULL);
    }
    return geometry;
}

void dp_popup_display_geometry(DPPopupDisplayGeometry *out) {
    // A hot-plug must not combine one screen's shape with another screen's camera.
    if (out) OnMain(^{ *out = PopupDisplayGeometryForScreen(PrimaryPopupScreen()); });
}

void dp_record_popup_layout(int shape, double inset) {
    OnMain(^{ LastUiShape = shape; LastUiInset = fmax(0, fmin(48.0, inset)); });
}

int dp_configure_popover(uintptr_t raw) {
    __block BOOL ok = NO;
    OnMain(^{
        NSWindow *window = WindowForView(raw);
        if (!window) return;
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        MainPopoverWindow = window;
        MainPopoverRaw = raw;
        window.opaque = NO;
        window.backgroundColor = NSColor.clearColor;
        // CSS remains responsible for the one visible surface shadow.
        window.hasShadow = NO;
        window.animationBehavior = NSWindowAnimationBehaviorNone;
        // Keep the popover below menu-bar status items. macOS constrains a
        // keyable TaoWindow's outer top to the menu-bar baseline, so the shared
        // macOS surface begins at canvas top 0 (left/right 26pt, bottom 52pt).
        window.level = NSFloatingWindowLevel;
        window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces
            | NSWindowCollectionBehaviorFullScreenAuxiliary
            | NSWindowCollectionBehaviorTransient
            | NSWindowCollectionBehaviorIgnoresCycle;
        if (!MainPopoverEffect) {
            NSSize cardSize = NSMakeSize(366, 482);
            NSRect rootBounds = window.contentView.bounds;
            CGFloat surfaceY = window.contentView.flipped ? 0 : NSHeight(rootBounds) - cardSize.height;
            MainPopoverEffect = [[NSVisualEffectView alloc] initWithFrame:NSMakeRect(
                (NSWidth(rootBounds) - cardSize.width) / 2, surfaceY, cardSize.width, cardSize.height)];
            MainPopoverEffect.material = NSVisualEffectMaterialPopover;
            MainPopoverEffect.blendingMode = NSVisualEffectBlendingModeBehindWindow;
            MainPopoverEffect.state = NSVisualEffectStateActive;
            MainPopoverEffect.maskImage = [NSImage imageWithSize:cardSize flipped:NO drawingHandler:^BOOL(__unused NSRect destination) {
                [NSColor.blackColor setFill];
                [PopoverMaskPath(cardSize) fill];
                return YES;
            }];
            [window.contentView addSubview:MainPopoverEffect positioned:NSWindowBelow relativeTo:nil];
            MainPopoverSolidFallback = [[DearPingOpaquePopoverSurface alloc] initWithFrame:MainPopoverEffect.frame];
            MainPopoverSolidFallback.hidden = YES;
            [window.contentView addSubview:MainPopoverSolidFallback positioned:NSWindowAbove relativeTo:MainPopoverEffect];
        }
        RefreshPopoverBackdrop();
        PrepareWebViews(window.contentView);
        if (!MainOcclusionObserver) {
            MainOcclusionObserver = [NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidChangeOcclusionStateNotification
                object:window queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *notification) {
                    if (MainPopoverWindow.occlusionState & NSWindowOcclusionStateVisible) RefreshMainPopover();
                }];
            ActiveSpaceObserver = [NSWorkspace.sharedWorkspace.notificationCenter addObserverForName:NSWorkspaceActiveSpaceDidChangeNotification
                object:nil queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *notification) { RefreshMainPopover(); }];
            MainWakeObserver = [NSWorkspace.sharedWorkspace.notificationCenter addObserverForName:NSWorkspaceDidWakeNotification
                object:nil queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *notification) { RefreshMainPopover(); }];
            AccessibilityDisplayObserver = [NSWorkspace.sharedWorkspace.notificationCenter addObserverForName:NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification
                object:nil queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *notification) { RefreshPopoverBackdrop(); }];
        }
        ok = YES;
    });
    return ok;
}

void dp_configure_tray_icon(uintptr_t raw) {
    OnMain(^{
        // The Tauri bridge passes an actual retained NSStatusItem, not a view or
        // its window. Keep our own strong reference for later menu selections.
        NSStatusItem *item = raw ? (__bridge NSStatusItem *)(void *)raw : nil;
        if (MenuStatusItem != item) {
            if (MenuStatusItem.button && MenuBaseImage) MenuStatusItem.button.image = MenuBaseImage;
            MenuBaseImage = item.button.image;
            [MenuDndHeart removeFromSuperview];
            if (MenuMovedObserver) [NSNotificationCenter.defaultCenter removeObserver:MenuMovedObserver];
            if (MenuResizedObserver) [NSNotificationCenter.defaultCenter removeObserver:MenuResizedObserver];
            MenuMovedObserver = nil;
            MenuResizedObserver = nil;
        }
        MenuStatusItem = item;
        if (item.button.window && !MenuMovedObserver) {
            MenuMovedObserver = [NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidMoveNotification
                object:item.button.window queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *notification) { RefreshMainPopover(); }];
            MenuResizedObserver = [NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidResizeNotification
                object:item.button.window queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *notification) { RefreshMainPopover(); }];
        }
        ApplyTrayDndImage();
    });
}

int dp_position_popover(uintptr_t raw) {
    __block BOOL ok = NO;
    OnMain(^{
        NSWindow *window = WindowForView(raw);
        NSStatusBarButton *button = MenuStatusItem.button;
        NSWindow *statusWindow = button.window;
        NSScreen *screen = statusWindow.screen ?: PointerScreen();
        if (!window || !screen) return;
        NSRect anchor = NSZeroRect;
        if (button && statusWindow) {
            NSRect inWindow = [button convertRect:button.bounds toView:nil];
            anchor = [statusWindow convertRectToScreen:inWindow];
        }
        NSRect visible = screen.visibleFrame;
        NSSize size = window.frame.size;
        // AppKit coordinates are points with an upward y axis. The shared
        // macOS places the 366x482 surface at the top of its 418x534 canvas.
        // Its 26pt horizontal margins remain transparent shadow space.
        // No Retina multiplier or monitor-origin translation is needed here.
        const CGFloat shadow = 26.0, edgeGap = 8.0;
        CGFloat minX = NSMinX(visible) - shadow + edgeGap;
        CGFloat maxX = NSMaxX(visible) - size.width + shadow - edgeGap;
        // Tray callbacks and context-menu Open use the same live NSStatusItem.
        // Align the visible surface's left edge with the button's left edge,
        // like the system Wi-Fi popover; clamp only at the screen's edges.
        CGFloat anchorLeft = NSIsEmptyRect(anchor) ? NSEvent.mouseLocation.x : NSMinX(anchor);
        CGFloat x = anchorLeft - shadow;
        x = fmax(minX, fmin(x, fmax(minX, maxX)));
        // The status button can have padding inside its menu-bar window. The
        // window's lower edge is the menu-bar baseline; the card meets it with
        // no top canvas margin. This respects keyable NSWindow constraints.
        CGFloat top = statusWindow ? fmin(NSMinY(statusWindow.frame), NSMaxY(visible)) : NSMaxY(visible);
        CGFloat y = top - size.height;
        y = fmax(NSMinY(visible) - (size.height - 482), y);
        [window setFrameOrigin:NSMakePoint(x, y)];
        LastTrayLeftDownTime = 0;
        ok = YES;
    });
    return ok;
}

int dp_show_popover(uintptr_t raw) {
    __block BOOL ok = NO;
    OnMain(^{
        NSWindow *window = WindowForView(raw) ?: MainPopoverWindow;
        if (!window) return;
        ShowMainPopoverAnimated(window);
        ok = YES;
    });
    return ok;
}

int dp_hide_popover(uintptr_t raw) {
    __block BOOL ok = NO;
    OnMain(^{
        NSWindow *window = WindowForView(raw) ?: MainPopoverWindow;
        if (!window) return;
        HideMainPopoverAnimated(window, NO);
        ok = YES;
    });
    return ok;
}

int dp_is_popover_visible(uintptr_t raw) {
    __block int visible = 0;
    OnMain(^{
        NSWindow *window = WindowForView(raw) ?: MainPopoverWindow;
        if (window && window.visible && !MainPopoverHiding) visible = 1;
    });
    return visible;
}

void dp_set_popover_visibility_callback(void (*callback)(int)) {
    OnMain(^{
        PopoverVisibilityCallback = callback;
    });
}

typedef struct { double red, green, blue; int reduce_transparency; } DPAppearance;
void dp_system_appearance(DPAppearance *out) {
    if (!out) return;
    OnMain(^{
        NSColor *accent = [NSColor.controlAccentColor colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
        out->red = accent ? accent.redComponent : -1;
        out->green = accent ? accent.greenComponent : -1;
        out->blue = accent ? accent.blueComponent : -1;
        out->reduce_transparency = NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency;
    });
}

void dp_system_locale(char *out, size_t capacity) {
    OnMain(^{
        NSString *locale = NSLocale.preferredLanguages.firstObject ?: @"en";
        CopyString([locale stringByReplacingOccurrencesOfString:@"_" withString:@"-"], out, capacity);
    });
}

void dp_application_support(char *out, size_t capacity) {
    OnMain(^{
        NSURL *url = [NSFileManager.defaultManager URLsForDirectory:NSApplicationSupportDirectory
            inDomains:NSUserDomainMask].firstObject;
        CopyString([url URLByAppendingPathComponent:@"DearPing" isDirectory:YES].path, out, capacity);
    });
}

static BOOL IsApplicationBundle(void) {
    NSBundle *bundle = NSBundle.mainBundle;
    return [bundle.bundlePath.pathExtension.lowercaseString isEqualToString:@"app"]
        && [bundle.bundleIdentifier isEqualToString:@"com.dearping.app"];
}

int dp_autostart_supported(void) {
    __block BOOL supported = NO;
    OnMain(^{
        if (@available(macOS 13.0, *)) {
            supported = IsApplicationBundle() && SMAppService.mainAppService != nil;
        }
    });
    return supported;
}

int dp_autostart_enabled(void) {
    __block BOOL enabled = NO;
    OnMain(^{
        if (@available(macOS 13.0, *)) {
            if (IsApplicationBundle()) enabled = SMAppService.mainAppService.status == SMAppServiceStatusEnabled;
        }
    });
    return enabled;
}

int dp_set_autostart(int enabled, char *error_out, size_t capacity) {
    __block BOOL ok = NO;
    OnMain(^{
        if (!dp_autostart_supported()) {
            CopyString(@"autostart_unavailable", error_out, capacity);
            return;
        }
        if (@available(macOS 13.0, *)) {
            SMAppService *service = SMAppService.mainAppService;
            BOOL wasEnabled = service.status == SMAppServiceStatusEnabled;
            if (wasEnabled == (enabled != 0) && service.status != SMAppServiceStatusRequiresApproval) { ok = YES; return; }
            NSError *error = nil;
            ok = enabled ? [service registerAndReturnError:&error] : [service unregisterAndReturnError:&error];
            if (!ok) { CopyString(error.localizedDescription ?: @"Could not change macOS login item.", error_out, capacity); return; }
            if ((service.status == SMAppServiceStatusEnabled) != (enabled != 0)) {
                // Do not report a pending system approval as enabled. Restore
                // the observed state so the host's preference transaction holds.
                NSError *restoreError = nil;
                BOOL restored = wasEnabled ? [service registerAndReturnError:&restoreError]
                    : [service unregisterAndReturnError:&restoreError];
                CopyString(restored ? @"macOS did not enable the login item; check Login Items in System Settings."
                    : (restoreError.localizedDescription ?: @"macOS login-item state could not be restored."), error_out, capacity);
                ok = NO;
            }
        } else {
            CopyString(@"autostart_unavailable", error_out, capacity);
        }
    });
    return ok;
}
