// Debug-only native flow recorder. Uses real system cursor coordinates and native
// AppKit clicks; it never dispatches DOM PointerEvents to simulate hovering.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <ImageIO/ImageIO.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Carbon/Carbon.h>
#import <math.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreVideo/CoreVideo.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>

extern int dp_position_popover(uintptr_t raw);
extern int dp_popup_privacy_state(void);
extern void dp_test_popup_privacy(int flags);
extern void dp_set_popup_focusable(int focusable);
extern int dp_test_report_native_update(int kind, const char *version, int flags);
static WKWebView *FindWebView(NSView *view) {
    if ([view isKindOfClass:WKWebView.class]) return (WKWebView *)view;
    for (NSView *child in view.subviews) { WKWebView *web = FindWebView(child); if (web) return web; }
    return nil;
}
static NSVisualEffectView *FindMaterial(NSView *view) {
    if ([view isKindOfClass:NSVisualEffectView.class]) return (NSVisualEffectView *)view;
    for (NSView *child in view.subviews) { NSVisualEffectView *effect = FindMaterial(child); if (effect) return effect; }
    return nil;
}
static NSStatusBarButton *FindStatusButton(NSView *view) {
    if ([view isKindOfClass:NSStatusBarButton.class]) return (NSStatusBarButton *)view;
    for(NSView *child in view.subviews) { NSStatusBarButton *button=FindStatusButton(child); if(button)return button; }
    return nil;
}
static NSView *FindViewIdentifier(NSView *view, NSString *identifier) {
    if ([view.identifier isEqual:identifier]) return view;
    for (NSView *child in view.subviews) { NSView *found=FindViewIdentifier(child,identifier); if(found)return found; }
    return nil;
}
static NSString *JSONString(id value) {
    return [[NSString alloc] initWithData:[NSJSONSerialization dataWithJSONObject:value options:0 error:nil] encoding:NSUTF8StringEncoding];
}
// Synchronous, file-only encoding also works from atexit after the event loop
// has stopped. Every image was captured from this test WKWebView beforehand.
static BOOL WriteDiagnosticGIF(NSArray<NSBitmapImageRep *> *frames, NSArray<NSNumber *> *times,
    NSString *path, double *duration) {
    if (!frames.count || frames.count != times.count) return NO;
    NSURL *url=[NSURL fileURLWithPath:path];
    CGImageDestinationRef output=CGImageDestinationCreateWithURL((__bridge CFURLRef)url,CFSTR("com.compuserve.gif"),frames.count,NULL);
    if(!output)return NO;
    CGImageDestinationSetProperties(output,(__bridge CFDictionaryRef)@{(__bridge NSString *)kCGImagePropertyGIFDictionary:@{(__bridge NSString *)kCGImagePropertyGIFLoopCount:@0}});
    double elapsed=0;NSInteger encoded=0;
    for(NSUInteger i=0;i<frames.count;i++) {
        elapsed+=i+1<times.count?times[i+1].doubleValue-times[i].doubleValue:.2;
        NSInteger delayCs=MAX(2,(NSInteger)llround(elapsed*100)-encoded);encoded+=delayCs;
        NSDictionary *properties=@{(__bridge NSString *)kCGImagePropertyGIFDictionary:@{(__bridge NSString *)kCGImagePropertyGIFDelayTime:@(delayCs/100.0),(__bridge NSString *)kCGImagePropertyGIFUnclampedDelayTime:@(delayCs/100.0)}};
        CGImageDestinationAddImage(output,frames[i].CGImage,(__bridge CFDictionaryRef)properties);
    }
    BOOL success=CGImageDestinationFinalize(output);CFRelease(output);
    if(duration)*duration=encoded/100.0;
    return success;
}

@interface DPDiscardCapture : NSObject <SCStreamOutput>
@property(atomic) NSUInteger frames;
@end
@implementation DPDiscardCapture
- (void)stream:(__unused SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sampleBuffer ofType:(SCStreamOutputType)type {
    if (type == SCStreamOutputTypeScreen && CMSampleBufferGetImageBuffer(sampleBuffer)) self.frames++;
}
@end

@interface DPHostSmoke : NSObject <WKScriptMessageHandler>
@property NSString *directory;
@property NSMutableDictionary *report;
@property WKWebView *mainWeb;
@property WKWebView *popupWeb;
@property NSWindow *mainWindow;
@property NSWindow *panel;
@property NSInteger attempts;
@property NSPoint savedPointer;
@property BOOL pointerSaved;
@property NSInteger phase;
@property NSTimeInterval phaseAt;
@property NSTimeInterval startedAt;
@property BOOL actionBusy;
@property BOOL recordDone;
@property NSMutableArray<NSBitmapImageRep *> *frames;
@property NSMutableArray<NSNumber *> *times;
@property NSMutableArray<NSDictionary *> *frameStates;
@property NSDictionary *closedState;
@property NSString *messageID;
@property NSUInteger maxMagentaRun;
@property SCStream *privacyStream;
@property DPDiscardCapture *privacySink;
@property NSWindow *privacyWindow;
@property NSString *privacyMessageID;
@property NSString *quitMode;
@property NSTimeInterval quitRequestedAt;
@property NSTimeInterval quitCompletedAt;
@property NSDictionary *quitCompletion;
@property BOOL captureBusy;
@property BOOL quitReleased;
@property NSString *auxiliaryName;
@property NSInteger auxiliaryStep;
@property NSTimeInterval auxiliaryAt;
@property NSString *replacementFirstID;
@property NSString *replacementSecondID;
@property NSMutableArray<NSDictionary *> *motionCompletions;
@property NSWindow *inputProbeWindow;
@property NSMutableArray<NSDictionary *> *menuHoverSamples;
@property NSString *menuMessageID;
@property NSWindow *menuKeyWindow;
@property pid_t menuFrontmostPID;
@end

@implementation DPHostSmoke
- (void)writeQuitArtifacts {
    if(!self.quitMode)return;
    NSTimeInterval exitAt=NSProcessInfo.processInfo.systemUptime;
    double duration=0;
    BOOL gif=WriteDiagnosticGIF(self.frames,self.times,[self.directory stringByAppendingPathComponent:@"quit-flow.gif"],&duration);
    NSMutableDictionary *result=[self.report mutableCopy];
    result[@"mode"]=self.quitMode;
    result[@"completion"]=self.quitCompletion?:NSNull.null;
    result[@"message_id"]=self.messageID?:@"";
    result[@"request_at"]=@(self.quitRequestedAt);
    result[@"completion_at"]=@(self.quitCompletedAt);
    result[@"process_atexit_at"]=@(exitAt);
    result[@"animation_seconds"]=@(self.quitCompletedAt-self.quitRequestedAt);
    result[@"completion_forwarded"]=@(self.quitReleased);
    result[@"frames"]=@(self.frames.count);
    result[@"gif_written"]=@(gif);
    result[@"gif_duration_seconds"]=@(duration);
    result[@"passed"]=@(self.quitReleased&&self.quitCompletion!=nil&&gif&&result[@"failure"]==nil);
    [JSONString(self.frameStates?:@[]) writeToFile:[self.directory stringByAppendingPathComponent:@"quit-frames.json"] atomically:YES encoding:NSUTF8StringEncoding error:nil];
    [JSONString(result) writeToFile:[self.directory stringByAppendingPathComponent:@"quit-host.json"] atomically:YES encoding:NSUTF8StringEncoding error:nil];
    if(self.pointerSaved){CGFloat top=NSMaxY(NSScreen.screens.firstObject.frame);CGWarpMouseCursorPosition(CGPointMake(self.savedPointer.x,top-self.savedPointer.y));}
}
- (void)installQuitHookThen:(void (^)(void))next {
    self.motionCompletions=[NSMutableArray new];
    [self.popupWeb.configuration.userContentController addScriptMessageHandler:self name:@"dearPingAuditMotion"];
    // Tauri freezes its invoke property. Observe its standard fetch transport
    // instead; preserve the real request body, headers and invoke key unchanged.
    NSString *script=[NSString stringWithFormat:@"window.__dearPingAuditState=()=>{%@};const original=window.fetch;let sequence=0;const pending=new Map();window.__dearPingAuditQuitRelease=id=>{pending.get(id)?.();pending.delete(id)};const wrapper=function(input,options){const url=typeof input==='string'?input:input?.url;if(url==='ipc://localhost/popup_animation_finished'){const body=options?.body,args=JSON.parse(typeof body==='string'?body:new TextDecoder().decode(body));const id=++sequence,token=args?.quitToken??args?.quit_token??null,state=window.__dearPingAuditState();if(token!=null)return new Promise(resolve=>{pending.set(id,resolve);window.webkit.messageHandlers.dearPingAuditMotion.postMessage({id,token,state})}).then(()=>original.call(window,input,options));window.webkit.messageHandlers.dearPingAuditMotion.postMessage({id,token,state})}return original.call(window,input,options)};window.fetch=wrapper;if(window.fetch!==wrapper)throw Error('Native audit fetch observer could not be installed');const descriptor=Object.getOwnPropertyDescriptor(window.__TAURI_INTERNALS__,'invoke');return {transport:'fetch',invoke_writable:descriptor.writable,invoke_configurable:descriptor.configurable,observer_installed:true};",[self stateScript]];
    [self js:self.popupWeb body:script then:^(id result){self.report[@"motion_observer"]=result;next();}];
}
- (void)userContentController:(__unused WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)message {
    if(![message.name isEqual:@"dearPingAuditMotion"]||![message.body isKindOfClass:NSDictionary.class])return;
    NSMutableDictionary *sample=[message.body mutableCopy];sample[@"phase"]=@(self.phase);
    sample[@"recording"]=self.auxiliaryName?:@"flow";sample[@"native_at"]=@(NSProcessInfo.processInfo.systemUptime);
    [self.motionCompletions addObject:sample];
    [JSONString(self.motionCompletions)writeToFile:[self.directory stringByAppendingPathComponent:@"motion-completions.json"] atomically:YES encoding:NSUTF8StringEncoding error:nil];
    if(message.body[@"token"]==NSNull.null)return;
    if(self.quitCompletion){[self finish:@"Quit animation completion arrived more than once"];return;}
    self.quitCompletion=message.body;
    self.quitCompletedAt=NSProcessInfo.processInfo.systemUptime;
    if(!self.captureBusy)[self captureQuitFinal];
}
- (void)captureQuitFinal {
    if(self.captureBusy||self.quitReleased)return;
    self.captureBusy=YES;
    WKSnapshotConfiguration *configuration=[WKSnapshotConfiguration new];configuration.afterScreenUpdates=YES;
    [self.popupWeb takeSnapshotWithConfiguration:configuration completionHandler:^(NSImage *image,NSError *error){
        if(!image||error){[self finish:error.description?:@"Quit final WK snapshot failed"];return;}
        CGImageRef cg=[image CGImageForProposedRect:NULL context:nil hints:nil];
        if(!cg){[self finish:@"Quit final snapshot has no CGImage"];return;}
        NSBitmapImageRep *rep=[[NSBitmapImageRep alloc]initWithCGImage:cg];
        [self.frames addObject:rep];double elapsed=NSProcessInfo.processInfo.systemUptime-self.startedAt;
        [self.times addObject:@(elapsed)];
        NSMutableDictionary *state=[self.quitCompletion[@"state"] mutableCopy];
        state[@"t"]=@(elapsed);state[@"phase"]=@7;state[@"completion_frame"]=@YES;
        [self.frameStates addObject:state];
        [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}]writeToFile:[self.directory stringByAppendingPathComponent:@"quit-final.png"] atomically:YES];
        self.captureBusy=NO;self.quitReleased=YES;
        // Forward the exact production completion only after its real settled
        // frame is safely retained. The wrapper adds no synthetic close motion.
        [self.popupWeb evaluateJavaScript:[NSString stringWithFormat:@"window.__dearPingAuditQuitRelease(%@)",self.quitCompletion[@"id"]] completionHandler:^(__unused id value,NSError *releaseError){
            if(releaseError)[self finish:releaseError.description];
        }];
    }];
}
- (void)finish:(NSString *)failure {
    if (!failure && ![self.report[@"main_top_aligned"] boolValue]) failure=@"Visible main card is still separated from the menu bar after showing";
    if (self.pointerSaved) {
        CGFloat top = NSMaxY(NSScreen.screens.firstObject.frame);
        CGWarpMouseCursorPosition(CGPointMake(self.savedPointer.x, top - self.savedPointer.y));
    }
    if (failure) self.report[@"failure"] = failure;
    self.report[@"passed"] = @(!failure);
    [JSONString(self.report) writeToFile:[self.directory stringByAppendingPathComponent:@"native-host.json"] atomically:YES encoding:NSUTF8StringEncoding error:nil];
    fprintf(stderr, "DearPing native flow: %s\n", failure ? failure.UTF8String : "passed");
    exit(failure ? 1 : 0);
}
- (void)js:(WKWebView *)web body:(NSString *)body then:(void (^)(id))next {
    [web callAsyncJavaScript:body arguments:@{} inFrame:nil inContentWorld:WKContentWorld.pageWorld completionHandler:^(id result, NSError *error) {
        if (error) { [self finish:error.description]; return; }
        next(result);
    }];
}
- (void)after:(NSTimeInterval)seconds then:(void (^)(void))next {
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(seconds * NSEC_PER_SEC)), dispatch_get_main_queue(), next);
}
- (void)snapshot:(WKWebView *)web name:(NSString *)name then:(void (^)(void))next {
    WKSnapshotConfiguration *configuration = [WKSnapshotConfiguration new];
    configuration.afterScreenUpdates = YES;
    [web takeSnapshotWithConfiguration:configuration completionHandler:^(NSImage *image, NSError *error) {
        if (!image || error) { [self finish:error.description ?: @"Empty snapshot"]; return; }
        NSBitmapImageRep *rep = [NSBitmapImageRep imageRepWithData:image.TIFFRepresentation];
        [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:[self.directory stringByAppendingPathComponent:name] atomically:YES];
        next();
    }];
}
- (void)findPanel {
    for (NSWindow *window in NSApp.windows) if ([NSStringFromClass(window.class) isEqualToString:@"DearPingNotificationPanel"]) {
        self.panel = window;
        self.popupWeb = FindWebView(window.contentView) ?: self.popupWeb;
    }
    // A plain-screen simulation cannot receive a real cursor inside this host
    // Mac's physical camera. Move only the diagnostic panel below that camera;
    // the recorded canvas and production layout stay unchanged.
    if ([self.report[@"layout"][@"shape"] isEqual:@"plain"] && self.panel) {
        NSScreen *screen=self.panel.screen;
        CGFloat inset=screen.safeAreaInsets.top;
        if(inset>0) {
            NSRect frame=self.panel.frame; frame.origin.y=NSMaxY(screen.frame)-inset-frame.size.height;
            [self.panel setFrameOrigin:frame.origin];
            self.report[@"plain_capture_screen_offset"]=@(inset);
        }
    }
}
- (NSPoint)windowPoint:(NSPoint)point web:(WKWebView *)web {
    NSPoint local = NSMakePoint(point.x, web.flipped ? point.y : web.bounds.size.height - point.y);
    return [web convertPoint:local toView:nil];
}
- (void)warp:(NSPoint)point web:(WKWebView *)web {
    NSPoint screen = [web.window convertPointToScreen:[self windowPoint:point web:web]];
    CGFloat primaryTop = NSMaxY(NSScreen.screens.firstObject.frame);
    if (CGWarpMouseCursorPosition(CGPointMake(screen.x, primaryTop - screen.y)) != kCGErrorSuccess) [self finish:@"Cannot move system cursor for native hover verification"];
}
- (void)click:(NSPoint)point web:(WKWebView *)web {
    [self warp:point web:web];
    NSPoint location = [self windowPoint:point web:web];
    for (NSNumber *type in @[@(NSEventTypeLeftMouseDown), @(NSEventTypeLeftMouseUp)]) {
        NSEvent *event = [NSEvent mouseEventWithType:type.unsignedLongValue location:location modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:web.window.windowNumber context:nil eventNumber:1 clickCount:1 pressure:1];
        [NSApp sendEvent:event];
    }
}
- (void)clickMainOutsidePopupThen:(void (^)(void))next {
    [self.mainWindow orderFrontRegardless];
    [self.mainWindow displayIfNeeded];
    // The native event must target the shown window after its order transaction,
    // rather than the hidden window from the preceding pointer-leave phase.
    [self after:.08 then:^{
        NSWindow *window=self.mainWeb.window;
        if(!window||window!=self.mainWindow||!window.visible){[self finish:@"Outside fixture main window was not shown"];return;}
        NSPoint local=NSMakePoint(self.mainWeb.bounds.size.width-5,self.mainWeb.bounds.size.height-5);
        NSPoint screen=[window convertPointToScreen:[self windowPoint:local web:self.mainWeb]];
        BOOL inside=NSPointInRect(screen,self.panel.frame);
        self.report[@"outside_click_fixture"]=@{@"local_web_point":NSStringFromPoint(local),@"screen_point":NSStringFromPoint(screen),
            @"main_frame":NSStringFromRect(window.frame),@"popup_frame":NSStringFromRect(self.panel.frame),
            @"main_window_number":@(window.windowNumber),@"window_server_hit":@([NSWindow windowNumberAtPoint:screen belowWindowWithWindowNumber:0]),
            @"inside_popup_canvas":@(inside),@"popup_css_point":@{@"x":@(screen.x-NSMinX(self.panel.frame)),@"y":@(NSMaxY(self.panel.frame)-screen.y)},
            @"main_visible_before_click":@(window.visible),@"popup_visible_before_click":@(self.panel.visible),@"order_commit_wait_ms":@80};
        if(inside){[self finish:@"Outside fixture point intersects the popup canvas"];return;}
        [self click:local web:self.mainWeb];
        next();
    }];
}
- (void)phase:(NSInteger)phase label:(NSString *)label {
    self.phase = phase;
    self.phaseAt = NSProcessInfo.processInfo.systemUptime;
    [self js:self.popupWeb body:[NSString stringWithFormat:@"document.getElementById('dp-flow-label').textContent=(%@)[0];return true;", JSONString(@[label])] then:^(__unused id value) {}];
}
- (NSString *)stateScript {
    return @"const s=document.querySelector('.dp-island-stage'),p=document.querySelector('[data-popup-shell]'),b=p?.getBBox(),c=document.querySelector('.dp-island-camera-compact,.dp-island-compact'),h=document.querySelector('.dp-island-header-row'),svg=p?.closest('svg'),style=svg?getComputedStyle(svg):null;return {sampleNow:performance.now(),visibility:document.visibilityState,documentHidden:document.hidden,mode:s?.dataset.mode||'',hover:s?.dataset.hoverState||'',input:s?.dataset.hoverInput||'',id:s?.dataset.notificationId||'',presence:Number(s?.dataset.presenceProgress||0),frameProgress:Number(s?.dataset.frameProgress||0),expandedProgress:Number(s?.dataset.motionProgress||0),previewProgress:Number(s?.dataset.previewProgress||0),shadowWeight:Number(s?.dataset.shadowProgress||0),shellOpacity:style?Number(style.opacity):1,shellFilter:style?.filter||'',shellFilterDeclaration:svg?.style.filter||'',path:p?.getAttribute('d')||'',bbox:b?{x:b.x,y:b.y,width:b.width,height:b.height}:null,compactOpacity:c?Number(getComputedStyle(c).opacity):0,fullOpacity:document.querySelector('.dp-island-inner')?Number(getComputedStyle(document.querySelector('.dp-island-inner')).opacity):0,plainGroupGap:document.querySelector('.dp-island-compact-left')?document.querySelector('.dp-island-compact-right').getBoundingClientRect().left-document.querySelector('.dp-island-compact-name').getBoundingClientRect().right:null,focus:document.activeElement?.className||'',focusVisible:document.querySelectorAll(':focus-visible').length,headerFilter:h?getComputedStyle(h).filter:'',headerOutline:h?getComputedStyle(h).outline:'',headerWillChange:h?getComputedStyle(h).willChange:''};";
}
- (void)start {
    for (NSWindow *window in NSApp.windows) {
        WKWebView *web = FindWebView(window.contentView);
        if (!web.URL.host.length) continue;
        if ([web.URL.fragment isEqualToString:@"popup"]) self.popupWeb = web;
        else if (!web.URL.fragment.length) { self.mainWindow = window; self.mainWeb = web; }
    }
    [self findPanel];
    if (!self.mainWeb || !self.popupWeb) {
        if (++self.attempts > 20) {
            NSMutableArray *windows=[NSMutableArray new];
            for(NSWindow *w in NSApp.windows) [windows addObject:@{@"title":w.title?:@"",@"class":NSStringFromClass(w.class),@"content":w.contentView?NSStringFromClass(w.contentView.class):@"nil",@"web":@(FindWebView(w.contentView)!=nil)}];
            self.report[@"window_inventory"]=windows;
            [self finish:@"WebViews did not initialize"]; return;
        }
        [self after:.5 then:^{ [self start]; }]; return;
    }
    if(!self.pointerSaved) { self.savedPointer = NSEvent.mouseLocation; self.pointerSaved = YES; }
    if(!self.mainWindow.visible) {
        NSStatusBarButton *button=nil;
        for(NSWindow *window in NSApp.windows) { button=FindStatusButton(window.contentView);if(button)break; }
        if(!button){[self finish:@"Real DearPing menu-bar button was not found"];return;}
        NSPoint local=NSMakePoint(NSMidX(button.bounds),NSMidY(button.bounds));
        NSPoint location=[button convertPoint:local toView:nil];
        NSPoint screen=[button.window convertPointToScreen:location];
        CGWarpMouseCursorPosition(CGPointMake(screen.x,NSMaxY(NSScreen.screens.firstObject.frame)-screen.y));
        for(NSNumber *type in @[@(NSEventTypeLeftMouseDown),@(NSEventTypeLeftMouseUp)]) {
            NSEvent *event=[NSEvent mouseEventWithType:type.unsignedLongValue location:location modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:button.window.windowNumber context:nil eventNumber:1 clickCount:1 pressure:1];
            [NSApp postEvent:event atStart:NO];
        }
        self.report[@"main_shown_by_real_tray_click"]=@YES;
        [self after:.5 then:^{
            if(!self.mainWindow.visible){[self finish:@"Real menu-bar click did not show main window"];return;}
            [self start];
        }];return;
    }
    [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:false,dnd_enabled:false}});const s=await window.__TAURI_INTERNALS__.invoke('get_app_state');return {version:s.app_version,scripts:[...document.scripts].map(x=>x.src).filter(Boolean),stylesheets:[...document.querySelectorAll('link[rel=stylesheet]')].map(x=>x.href),appearance:await window.__TAURI_INTERNALS__.invoke('get_system_appearance')};" then:^(id state) {
        self.report[@"state"] = state;
        [self after:.3 then:^{
          [self js:self.mainWeb body:@"const r=document.querySelector('.dp-popover-card').getBoundingClientRect();return {x:r.x,y:r.y,width:r.width,height:r.height};" then:^(NSDictionary *card) {
            NSVisualEffectView *effect = FindMaterial(self.mainWindow.contentView);
            double top=NSMaxY(self.mainWindow.frame)-[card[@"y"] doubleValue];
            self.report[@"main_native"] = @{ @"window_frame":NSStringFromRect(self.mainWindow.frame), @"card_dom":card, @"surface_top":@(top), @"surface_left":@(NSMinX(self.mainWindow.frame)+[card[@"x"] doubleValue]), @"menu_bottom":@(NSMaxY(self.mainWindow.screen.visibleFrame)), @"level":@(self.mainWindow.level), @"material":@(effect != nil), @"material_frame":effect?NSStringFromRect(effect.frame):@"", @"material_mask":@(effect.maskImage != nil), @"behind_window":@(effect.blendingMode==NSVisualEffectBlendingModeBehindWindow) };
            self.report[@"main_top_aligned"]=@(fabs(top-NSMaxY(self.mainWindow.screen.visibleFrame))<=1);
            if (!effect || !effect.maskImage || !NSEqualSizes(effect.frame.size,NSMakeSize(366,482))) { [self finish:@"Native card material is missing or blurs the shadow margin"]; return; }
            [self snapshot:self.mainWeb name:@"native-main.png" then:^{
                [self.mainWindow orderOut:nil];
                [self warp:NSMakePoint(5,self.mainWeb.bounds.size.height-5) web:self.mainWeb];
                NSString *composer = NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_COMPOSER"];
                if (composer) { [self testComposer:composer]; return; }
                NSString *update = NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_UPDATE"];
                if (update) { [self testUpdateNotice:[update isEqualToString:@"compact"]]; return; }
                if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_DISPLAY_PRIVACY"]){[self testSharing];return;}
                if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_SYSTEM_NAMES"]){[self testSystemNames];return;}
                if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_PREVIEW_LOCALE"]){[self testPreviewLocale];return;}
                if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_FULL_ARRIVAL"]||NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_CONTENT_HANDOFF"]||NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_FULL_SWAP"]){[self testFullSwap];return;}
                if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_INPUT"]){[self testInputRouting];return;}
                if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_MENU"]){[self testSnoozeMenu];return;}
                [self testDndThen:^{[self testCspThen:^{[self installQuitHookThen:^{[self prepareFlow];}];}];}];
            }];
          }];
        }];
    }];
}

- (void)postComposerKeys:(NSArray<NSNumber *> *)keys then:(void (^)(void))next {
    if (!self.panel.keyWindow || !NSApp.active) {
        [self finish:@"Composer lost keyboard focus before input"];
        return;
    }
    if (!keys.count) { next(); return; }
    for (NSNumber *down in @[@YES, @NO]) {
        CGEventRef event = CGEventCreateKeyboardEvent(NULL, keys.firstObject.unsignedShortValue, down.boolValue);
        if (!event) { [self finish:@"Could not create a local keyboard event"]; return; }
        [NSApp postEvent:[NSEvent eventWithCGEvent:event] atStart:NO];
        CFRelease(event);
    }
    [self after:.08 then:^{
        NSArray *remaining = [keys subarrayWithRange:NSMakeRange(1, keys.count - 1)];
        [self postComposerKeys:remaining then:next];
    }];
}

- (NSArray<NSDictionary *> *)composerWindows {
    NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
    NSMutableArray *ours = [NSMutableArray new];
    for (NSDictionary *window in windows) {
        if ([window[(__bridge NSString *)kCGWindowOwnerPID] intValue] != NSRunningApplication.currentApplication.processIdentifier) continue;
        [ours addObject:@{
            @"id": window[(__bridge NSString *)kCGWindowNumber],
            @"bounds": window[(__bridge NSString *)kCGWindowBounds],
            @"level": window[(__bridge NSString *)kCGWindowLayer],
            @"alpha": window[(__bridge NSString *)kCGWindowAlpha],
        }];
    }
    return ours;
}

- (void)checkPinyinForComposer:(NSString *)composer {
    [self findPanel];
    NSString *selector = [composer isEqualToString:@"quick"] ? @".dp-island-qs-input" : @".dp-island-reply-drawer input";
    NSString *observe = [NSString stringWithFormat:
        @"const field=document.querySelector((%@)[0]);"
        "if(!field||!document.hasFocus()||document.activeElement!==field)"
        " throw Error('Composer did not focus its editor');"
        "field.addEventListener('compositionupdate',({data})=>window.__composerPinyin=data);"
        "const r=field.getBoundingClientRect();return {top:r.top,bottom:r.bottom};", JSONString(@[selector])];
    [self js:self.popupWeb body:observe then:^(NSDictionary *inputBounds) {
        NSArray *originalIDs = [[self composerWindows] valueForKey:@"id"];
        NSInteger initialLevel = self.panel.level;
        NSRect initialFrame = self.panel.frame;
        [self postComposerKeys:@[@(kVK_ANSI_N), @(kVK_ANSI_I), @(kVK_ANSI_H), @(kVK_ANSI_A), @(kVK_ANSI_O)] then:^{
            [self after:.2 then:^{
                NSArray *windows = [self composerWindows];
                NSDictionary *panel = nil;
                NSDictionary *candidate = nil;
                for (NSDictionary *window in windows) {
                    NSDictionary *bounds = window[@"bounds"];
                    if ([window[@"id"] integerValue] == self.panel.windowNumber) panel = window;
                    if (![originalIDs containsObject:window[@"id"]] && [bounds[@"Width"] doubleValue] > 120
                        && [bounds[@"Height"] doubleValue] > 15 && [bounds[@"Height"] doubleValue] < 65
                        && [window[@"alpha"] doubleValue] > .9) candidate = window;
                }
                self.report[@"composer_windows"] = windows;
                self.report[@"composer_input"] = inputBounds;
                self.report[@"composer_candidate"] = candidate ?: NSNull.null;
                if (!panel || !candidate || [windows indexOfObject:candidate] >= [windows indexOfObject:panel]) {
                    [self finish:@"Pinyin candidate window is missing or behind the island"];
                    return;
                }
                double inputBottom = [panel[@"bounds"][@"Y"] doubleValue] + [inputBounds[@"bottom"] doubleValue];
                double gap = [candidate[@"bounds"][@"Y"] doubleValue] - inputBottom;
                self.report[@"composer_candidate_gap_from_input"] = @(gap);
                if (gap < -8 || gap > 12) {
                    [self finish:@"Pinyin candidate window is not next to the input"];
                    return;
                }
                [self postComposerKeys:@[@(kVK_ANSI_1)] then:^{
                    NSString *check = [NSString stringWithFormat:
                        @"const input=document.querySelector((%@)[0]);return {marked:window.__composerPinyin,"
                        " value:input.value,caret:input.selectionStart,focused:document.activeElement===input};", JSONString(@[selector])];
                    [self js:self.popupWeb body:check then:^(NSDictionary *result) {
                        self.report[@"composer_result"] = result;
                        BOOL passed = [result[@"value"] isEqual:@"你好"] && [result[@"focused"] boolValue]
                            && [result[@"caret"] intValue] == 2 && [result[@"marked"] isEqual:@"ni hao"];
                        if (passed && NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_COMPOSER_SEND"]) {
                            // Send the composed text to this computer and check the arriving island.
                            for (NSNumber *down in @[@YES, @NO]) {
                                CGEventRef event = CGEventCreateKeyboardEvent(NULL, kVK_Return, down.boolValue);
                                if (!event) { [self finish:@"Could not create a local keyboard event"]; return; }
                                [NSApp postEvent:[NSEvent eventWithCGEvent:event] atStart:NO];
                                CFRelease(event);
                            }
                            [self checkArrivalAtFrame:initialFrame level:initialLevel remaining:30];
                            return;
                        }
                        dp_set_popup_focusable(0);
                        BOOL levelRestored = self.panel.level == initialLevel;
                        self.report[@"composer_level_restored"] = @(levelRestored);
                        [self finish:!levelRestored ? @"Island did not restore its usual level"
                            : passed ? nil : @"Composition did not commit 你好 at the caret"];
                    }];
                }];
            }];
        }];
    }];
}

- (void)checkArrivalAtFrame:(NSRect)expected level:(NSInteger)level remaining:(NSInteger)remaining {
    NSString *probe = @"const stage=document.querySelector('.dp-island-stage');"
        "const message=document.querySelector('.dp-island-message');"
        "return {mode:stage?.dataset.mode,id:stage?.dataset.notificationId,message:message?.textContent??null};";
    [self js:self.popupWeb body:probe then:^(NSDictionary *state) {
        BOOL arrived = [state[@"mode"] isEqual:@"expanded"] && [state[@"message"] isEqual:@"你好"]
            && ![state[@"id"] isEqual:@"__quick_send__"];
        if (!arrived) {
            if (remaining <= 0) { self.report[@"composer_arrival"] = state; [self finish:@"The sent message did not arrive"]; return; }
            [self after:.2 then:^{ [self checkArrivalAtFrame:expected level:level remaining:remaining - 1]; }];
            return;
        }
        // Let any queued native layout, focus release and display refresh settle.
        [self after:.8 then:^{
            NSRect frame = self.panel.frame;
            self.report[@"composer_arrival"] = state;
            self.report[@"composer_frame_before"] = NSStringFromRect(expected);
            self.report[@"composer_frame_after"] = NSStringFromRect(frame);
            self.report[@"composer_level_restored"] = @(self.panel.level == level);
            BOOL aligned = fabs(NSMinX(frame) - NSMinX(expected)) < .5 && fabs(NSMaxY(frame) - NSMaxY(expected)) < .5;
            [self finish:self.panel.level != level ? @"Island did not restore its usual level"
                : aligned ? nil : @"The arriving island moved away from the top edge"];
        }];
    }];
}

// Updater events use updater.m's numbering: found 3, ready 6, ended 8; flags downloaded 1, user 2.
- (void)reportUpdate:(int)kind flags:(int)flags expect:(BOOL)expected name:(NSString *)name then:(void (^)(void))next {
    BOOL shown = dp_test_report_native_update(kind, "1.3.0", flags) != 0;
    self.report[[name stringByAppendingString:@"_shown"]] = @(shown);
    if (shown != expected) { [self finish:[NSString stringWithFormat:@"Update event %@ returned %d", name, shown]]; return; }
    [self after:2.0 then:next];
}

- (void)updateState:(NSString *)name expect:(NSDictionary *)expected then:(void (^)(NSDictionary *))next {
    [self findPanel];
    NSString *probe = @"const q=s=>document.querySelector(s),text=e=>e?e.textContent.trim():null;"
        "const stage=q('.dp-island-stage');const visible=e=>e&&getComputedStyle(e).opacity!=='0';"
        "return {mode:stage?.dataset.mode??null,id:stage?.dataset.notificationId??null,"
        "header:text(q('.dp-island-header-sender')),message:text(q('.dp-island-message')),"
        "buttons:[...document.querySelectorAll('.dp-island-actions button')].map(b=>b.textContent.trim()||b.getAttribute('aria-label')),"
        "compact:[...document.querySelectorAll('.dp-island-compact-name,.dp-island-compact-right>span:last-child')].map(text),"
        "menu:[...document.querySelectorAll('.dp-island-menu [role=menuitem]')].map(text),"
        "compactVisible:visible(q('.dp-island-compact')),expandedVisible:visible(q('.dp-island-inner')),"
        "avatar:!!q('.dp-island-figure,.dp-island-camera-avatar>:not(.dp-island-app-logo),.dp-island-compact-avatar>:not(.dp-island-app-logo)'),"
        "logo:(()=>{const l=[...document.querySelectorAll('img.dp-island-app-logo')];return l.length>0&&l.every(i=>i.complete&&i.naturalWidth>0);})(),"
        "active:(await window.__TAURI_INTERNALS__.invoke('get_active_popup'))?.id??null};";
    [self js:self.popupWeb body:probe then:^(NSDictionary *state) {
        self.report[name] = state;
        for (NSString *key in expected) {
            if (![state[key] isEqual:expected[key]]) {
                [self finish:[NSString stringWithFormat:@"%@: %@ is %@, expected %@", name, key, state[key], expected[key]]];
                return;
            }
        }
        next(state);
    }];
}

- (void)capture:(NSString *)name then:(void (^)(void))next {
    // WindowServer pixels of this app's own island panel at its real place on the
    // display, over a plain backdrop. Own-process capture needs no recording grant.
    if (@available(macOS 14.4, *)) {
        NSRect frame = self.panel.frame;
        NSScreen *screen = self.panel.screen ?: NSScreen.screens.firstObject;
        CGWindowID windowID = (CGWindowID)self.panel.windowNumber;
        CGDirectDisplayID displayID = [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
        CGFloat scale = screen.backingScaleFactor;
        NSColor *backdrop = [NSColor colorWithSRGBRed:.86 green:.87 blue:.9 alpha:1];
        NSString *path = [self.directory stringByAppendingPathComponent:[NSString stringWithFormat:@"%@.png", name]];
        [SCShareableContent getCurrentProcessShareableContentWithCompletionHandler:^(SCShareableContent *content, NSError *error) {
            dispatch_async(dispatch_get_main_queue(), ^{
                if (error) { [self finish:error.description]; return; }
                SCWindow *own = nil; SCDisplay *display = nil;
                for (SCWindow *window in content.windows) if (window.windowID == windowID) own = window;
                for (SCDisplay *item in content.displays) if (item.displayID == displayID) display = item;
                if (!own) { [self finish:[@"Island panel missing from own capture: " stringByAppendingString:name]]; return; }
                SCStreamConfiguration *config = [SCStreamConfiguration new];
                SCContentFilter *filter;
                if (display) {
                    filter = [[SCContentFilter alloc] initWithDisplay:display includingWindows:@[own]];
                    config.sourceRect = CGRectMake(NSMinX(frame) - NSMinX(screen.frame), NSMaxY(screen.frame) - NSMaxY(frame),
                        frame.size.width, frame.size.height);
                } else {
                    filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:own];
                }
                config.width = (size_t)llround(frame.size.width * scale);
                config.height = (size_t)llround(frame.size.height * scale);
                config.showsCursor = NO;
                config.backgroundColor = backdrop.CGColor;
                [SCScreenshotManager captureImageWithFilter:filter configuration:config completionHandler:^(CGImageRef image, NSError *captureError) {
                    NSBitmapImageRep *rep = image ? [[NSBitmapImageRep alloc] initWithCGImage:image] : nil;
                    dispatch_async(dispatch_get_main_queue(), ^{
                        if (!rep || captureError) { [self finish:captureError.description ?: @"Empty island capture"]; return; }
                        [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:path atomically:YES];
                        [self after:.1 then:next];
                    });
                }];
            });
        }];
    } else {
        [self finish:@"Island capture requires macOS 14.4"];
    }
}

- (void)click:(NSString *)selector index:(NSInteger)index then:(void (^)(void))next {
    NSString *body = [NSString stringWithFormat:@"const items=document.querySelectorAll((%@)[0]);"
        "const item=items[%ld];if(!item||item.disabled)throw Error('Missing '+(%@)[0]);item.click();return true;",
        JSONString(@[selector]), (long)index, JSONString(@[selector])];
    [self js:self.popupWeb body:body then:^(__unused id clicked) { [self after:1.6 then:next]; }];
}

- (void)checkReminderDays:(double)days name:(NSString *)name then:(void (^)(void))next {
    NSString *path = [NSProcessInfo.processInfo.environment[@"DEARPING_DATA_DIR"] stringByAppendingPathComponent:@"state.json"];
    NSDictionary *state = [NSJSONSerialization JSONObjectWithData:[NSData dataWithContentsOfFile:path] options:0 error:nil];
    NSDictionary *reminder = [state[@"update_reminder"] isKindOfClass:NSDictionary.class] ? state[@"update_reminder"] : nil;
    double remaining = ([reminder[@"remind_at_ms"] doubleValue] / 1000.0 - NSDate.date.timeIntervalSince1970) / 86400.0;
    self.report[name] = @{ @"version": reminder[@"version"] ?: NSNull.null, @"days": @(remaining) };
    if (![reminder[@"version"] isEqual:@"1.3.0"] || fabs(remaining - days) > 0.01) {
        [self finish:[NSString stringWithFormat:@"%@: saved reminder %@", name, reminder]];
        return;
    }
    // Answered notices never enter the unread queue or its restart record.
    id open = state[@"open_notification"];
    if ([state[@"pending_popups"] count] || (open && ![open isKindOfClass:NSNull.class])) {
        [self finish:[name stringByAppendingString:@": update notice was written to the queue"]];
        return;
    }
    next();
}

- (void)testUpdateNotice:(BOOL)compact {
    NSString *prepare = [NSString stringWithFormat:@"const invoke=window.__TAURI_INTERNALS__.invoke;"
        "const settings=await invoke('get_sync_settings');"
        "await invoke('update_sync_settings',{settings:{...settings,enabled:false}});"
        "await invoke('patch_preferences',{patch:{auto_expand_popup:%@,dnd_enabled:false,language:'zh-CN'}});return true;",
        compact ? @"false" : @"true"];
    NSArray *expandedButtons = @[@"1 天后提醒我", @"选择几天后再提醒", @"下载"];
    NSArray *readyButtons = @[@"1 天后提醒我", @"选择几天后再提醒", @"安装"];
    [self js:self.mainWeb body:prepare then:^(__unused id value) {
        if (compact) {
            // Half-expanded: a user check, then the download finishing in place.
            [self reportUpdate:3 flags:2 expect:YES name:@"compact_available" then:^{
                [self updateState:@"compact_available" expect:@{@"mode": @"compact", @"avatar": @NO, @"logo": @YES, @"compact": @[@"心念", @"新版本"]} then:^(__unused id a) {
                    [self capture:@"available-compact" then:^{
                        [self reportUpdate:6 flags:3 expect:YES name:@"compact_ready" then:^{
                            [self updateState:@"compact_ready" expect:@{@"mode": @"compact", @"avatar": @NO, @"logo": @YES, @"compact": @[@"心念", @"可安装"]} then:^(__unused id b) {
                                [self capture:@"ready-compact" then:^{
                                    [self reportUpdate:8 flags:0 expect:YES name:@"compact_ended" then:^{
                                        [self updateState:@"compact_ended" expect:@{@"mode": @"closing", @"active": NSNull.null} then:^(__unused id c) { [self finish:nil]; }];
                                    }];
                                }];
                            }];
                        }];
                    }];
                }];
            }];
            return;
        }
        [self reportUpdate:3 flags:0 expect:YES name:@"available" then:^{
            [self updateState:@"available" expect:@{@"mode": @"expanded", @"avatar": @NO, @"logo": @YES, @"header": @"发现新版本",
                @"message": @"心念 v1.3.0 可以下载了", @"buttons": expandedButtons} then:^(__unused id a) {
                [self capture:@"available-expanded" then:^{
                    [self click:@".dp-island-btn.snooze-more" index:0 then:^{
                        [self updateState:@"available_menu" expect:@{@"menu": @[@"1 天后提醒我", @"3 天后提醒我", @"5 天后提醒我", @"7 天后提醒我"]} then:^(__unused id b) {
                            [self capture:@"available-menu" then:^{
                                [self click:@".dp-island-menu [role=menuitem]" index:1 then:^{
                                    [self updateState:@"after_remind" expect:@{@"mode": @"closing", @"active": NSNull.null} then:^(__unused id c) {
                                        [self checkReminderDays:3 name:@"reminder_3_days" then:^{
                                            // The next scheduled offer of 1.3.0 stays hidden.
                                            [self reportUpdate:3 flags:1 expect:NO name:@"deferred" then:^{
                                                [self updateState:@"deferred" expect:@{@"mode": @"closing", @"active": NSNull.null} then:^(__unused id d) {
                                                    [self reportUpdate:6 flags:3 expect:YES name:@"ready" then:^{
                                                        [self updateState:@"ready" expect:@{@"mode": @"expanded", @"avatar": @NO, @"logo": @YES, @"header": @"新版本已下载",
                                                            @"message": @"心念 v1.3.0 已下载，可以安装了", @"buttons": readyButtons} then:^(__unused id e) {
                                                            [self capture:@"ready-expanded" then:^{
                                                                [self click:@".dp-island-btn.snooze" index:0 then:^{
                                                                    [self updateState:@"after_ready_remind" expect:@{@"mode": @"closing", @"active": NSNull.null} then:^(__unused id f) {
                                                                        [self checkReminderDays:1 name:@"reminder_1_day" then:^{ [self finish:nil]; }];
                                                                    }];
                                                                }];
                                                            }];
                                                        }];
                                                    }];
                                                }];
                                            }];
                                        }];
                                    }];
                                }];
                            }];
                        }];
                    }];
                }];
            }];
        }];
    }];
}

- (void)testComposer:(NSString *)composer {
    BOOL quick = [composer isEqualToString:@"quick"];
    if (!quick && ![composer isEqualToString:@"reply"]) {
        [self finish:@"Composer test must be quick or reply"];
        return;
    }
    TISInputSourceRef source = TISCopyCurrentKeyboardInputSource();
    NSString *identifier = source ? (__bridge NSString *)TISGetInputSourceProperty(source, kTISPropertyInputSourceID) : nil;
    BOOL pinyinSelected = [identifier isEqualToString:@"com.apple.inputmethod.SCIM.ITABC"];
    if (source) CFRelease(source);
    if (!pinyinSelected) { [self finish:@"The native composer test requires the built-in Simplified Pinyin input source"]; return; }
    NSString *prepare = @"const invoke=window.__TAURI_INTERNALS__.invoke;"
        "const settings=await invoke('get_sync_settings');"
        "await invoke('update_sync_settings',{settings:{...settings,enabled:false}});"
        "await invoke('patch_preferences',{patch:{auto_expand_popup:true,dnd_enabled:false}});";
    NSString *open = quick ? @"await invoke('trigger_quick_send');return true;"
        : @"await invoke('preview_popup',{reminderId:null});return true;";
    [self js:self.mainWeb body:[prepare stringByAppendingString:open] then:^(__unused id value) {
        [self after:.6 then:^{
            [self findPanel];
            if (quick) {
                [self checkPinyinForComposer:composer];
            } else {
                [self js:self.popupWeb body:@"const reply=document.querySelector('.dp-island-btn.reply');"
                    "if(!reply)throw Error('Reply action missing');reply.click();return true;" then:^(__unused id clicked) {
                    [self after:.6 then:^{ [self checkPinyinForComposer:composer]; }];
                }];
            }
        }];
    }];
}

- (void)inputHitAt:(NSPoint)screenPoint throughWindow:(NSWindow *)window then:(void (^)(NSInteger,BOOL))next {
    // A local AppKit move exercises the synchronous native cache path. It does
    // not synthesize a physical HID event or bypass WindowServer for the query.
    CGFloat primaryTop=NSMaxY(NSScreen.screens.firstObject.frame);
    if(CGWarpMouseCursorPosition(CGPointMake(screenPoint.x,primaryTop-screenPoint.y))!=kCGErrorSuccess){[self finish:@"Input probe could not move its real cursor"];return;}
    NSEvent *event=[NSEvent mouseEventWithType:NSEventTypeMouseMoved location:[window convertPointFromScreen:screenPoint]
        modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber context:nil eventNumber:77 clickCount:0 pressure:0];
    [NSApp sendEvent:event];
    [self after:.06 then:^{next([NSWindow windowNumberAtPoint:screenPoint belowWindowWithWindowNumber:0],self.panel.ignoresMouseEvents);}];
}
- (void)testInputRouting {
    [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:true,dnd_enabled:false,hide_popup_when_screen_sharing:false}});await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'native透明输入区域验证',target_contact_id:'self'}});return true;" then:^(__unused id value){
        [self after:1 then:^{
            [self findPanel];
            [self js:self.popupWeb body:[self stateScript] then:^(NSDictionary *state){
                if(![state[@"mode"] isEqual:@"expanded"]||[state[@"frameProgress"] doubleValue]<.99){[self finish:@"Input fixture did not settle to expanded"];return;}
                NSRect panel=self.panel.frame;
                self.inputProbeWindow=[[NSWindow alloc]initWithContentRect:NSMakeRect(NSMidX(panel)-180,NSMinY(panel)-20,360,64)
                    styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO];
                self.inputProbeWindow.title=@"DearPing own titlebar input test";
                self.inputProbeWindow.level=NSFloatingWindowLevel;
                [self.inputProbeWindow orderFrontRegardless];[self.inputProbeWindow display];
                [self after:.25 then:^{
                    NSPoint titlebar=NSMakePoint(NSMidX(self.inputProbeWindow.frame),NSMaxY(self.inputProbeWindow.frame)-10);
                    NSPoint filled=NSMakePoint(NSMinX(panel)+100,NSMaxY(panel)-20);
                    NSInteger under=self.inputProbeWindow.windowNumber,over=self.panel.windowNumber;
                    [self inputHitAt:titlebar throughWindow:self.inputProbeWindow then:^(NSInteger blank,BOOL blankIgnored){
                    [self inputHitAt:filled throughWindow:self.inputProbeWindow then:^(NSInteger solid,BOOL solidIgnored){
                    [self inputHitAt:titlebar throughWindow:self.inputProbeWindow then:^(NSInteger back,__unused BOOL backIgnored){
                    BOOL solidCaptured=!solidIgnored;
                    self.report[@"popup_input_routing"]=@{@"underlying_window":@(under),@"panel_window":@(over),@"transparent_titlebar_point":NSStringFromPoint(titlebar),@"transparent_titlebar_hit":@(blank),@"transparent_ignores":@(blankIgnored),@"filled_wing_point":NSStringFromPoint(filled),@"filled_shell_hit":@(solid),@"filled_shell_captures":@(solidCaptured),@"transparent_return_hit":@(back),@"input":@"Real production WK surface; real CGWarp cursor plus local mouseMoved updates native cache; query after 60ms WS commit; filled sample is outside physical camera; no physical HID drag asserted"};
                    if(blank!=under||back!=under||solid!=over||!blankIgnored||!solidCaptured){[self finish:@"Native input region failed WindowServer transparent-titlebar/shell hit routing"];return;}
                    NSString *check = @"const invoke=window.__TAURI_INTERNALS__.invoke;"
                        "const s=await invoke('get_app_state'),p=await invoke('get_active_popup');"
                        "const m=s.instant_pings.find(x=>x.id===p?.id);"
                        "if(!m||m.acknowledged_at_ms||m.snoozed_until_ms)throw Error('Input routing changed unread state');"
                        "const denied=await invoke('get_sync_settings').then(()=>false,()=>true);"
                        "if(!denied||s.sync_settings.username!=null||s.sync_settings.password!=null||"
                        "s.contacts.some(c=>c.pairing_secret)||!Array.isArray(s.paired_contact_ids))"
                        "throw Error('Popup IPC exposed synchronization credentials');"
                        "return {id:p.id,unread:true,credentials_redacted:true};";
                    [self js:self.popupWeb body:check then:^(id unread){
                        self.report[@"input_routing_unread"]=unread;
                        [self snapshot:self.popupWeb name:@"input-popup-alpha.png" then:^{[self finish:nil];}];
                    }];
                    }];}];}];
                }];
            }];
        }];
    }];
}
- (void)checkLocalizedPreview:(NSString *)reminderID text:(NSString *)expected then:(void (^)(NSDictionary *))next {
    NSString *preview = [NSString stringWithFormat:@"const [id]=%@,p=await window.__TAURI_INTERNALS__.invoke('preview_popup',{reminderId:id});"
        "if(!p.is_preview||Boolean(p.is_default_preview)!==(id===null))throw Error('Native preview provenance is incorrect');return p;",
        JSONString(@[reminderID ?: NSNull.null])];
    [self js:self.mainWeb body:preview then:^(NSDictionary *payload) {
        NSString *check = [NSString stringWithFormat:@"const [p,expected]=%@,deadline=performance.now()+4000;"
            "while(performance.now()<deadline){const s=document.querySelector('.dp-island-stage'),text=document.querySelector('.dp-island-message')?.textContent.trim();"
            "if(s?.dataset.notificationId===p.id&&text===expected){await window.__TAURI_INTERNALS__.invoke('acknowledge_popup',{expected:{id:p.id,occurrence_key:p.occurrence_key}});return {text,language:document.documentElement.lang};}"
            "await new Promise(resolve=>setTimeout(resolve,40));}"
            "throw Error('Preview text mismatch: '+document.querySelector('.dp-island-message')?.textContent);",
            JSONString(@[payload, expected])];
        [self js:self.popupWeb body:check then:next];
    }];
}
- (void)testPreviewLocale {
    NSString *setup = @"const invoke=window.__TAURI_INTERNALS__.invoke,title='记得喝水！';"
        "await invoke('patch_preferences',{patch:{language:'en',auto_expand_popup:true,hide_popup_when_screen_sharing:false}});"
        "const state=await invoke('create_reminder',{input:{title,target_contact_id:'self',schedule:{type:'once',date:'2099-12-31',time:'12:00'}}});"
        "return state.reminders.find(r=>r.title===title).id;";
    [self js:self.mainWeb body:setup then:^(NSString *reminderID) {
        [self checkLocalizedPreview:nil text:@"Remember to drink water!" then:^(NSDictionary *sample) {
            [self checkLocalizedPreview:reminderID text:@"记得喝水！" then:^(NSDictionary *user) {
                self.report[@"native_preview_locale"] = @{@"language":user[@"language"], @"sample":sample[@"text"], @"userText":user[@"text"]};
                [self finish:nil];
            }];
        }];
    }];
}
- (void)testCspThen:(void (^)(void))next {
    [self js:self.mainWeb body:@"let unnecessaryCoreDenied=false;try{await window.__TAURI_INTERNALS__.invoke('plugin:app|version')}catch(e){unnecessaryCoreDenied=String(e).includes('not allowed')||String(e).includes('not permitted')}if(!unnecessaryCoreDenied)throw Error('Unneeded core permission was not denied');await window.__TAURI_INTERNALS__.invoke('plugin:window|internal_toggle_maximize');if(innerWidth!==418||innerHeight!==534)throw Error('Fixed-size menu window changed size on double-click');window.__auditCspExecuted=0;const violations=[];const listen=e=>violations.push(e.effectiveDirective);window.addEventListener('securitypolicyviolation',listen);let evalBlocked=false,functionBlocked=false;try{window.eval('window.__auditCspExecuted=1')}catch{evalBlocked=true}try{new Function('window.__auditCspExecuted=2')()}catch{functionBlocked=true}const script=document.createElement('script');script.textContent='window.__auditCspExecuted=3';document.body.append(script);const frame=document.createElement('iframe');frame.style.display='none';frame.src='data:text/html,<script>parent.__auditCspExecuted=4</script>';document.body.append(frame);await fetch('http://127.0.0.1:9/dearping-csp-probe').catch(()=>null);await new Promise(r=>setTimeout(r,150));script.remove();frame.remove();window.removeEventListener('securitypolicyviolation',listen);if(!evalBlocked||!functionBlocked||window.__auditCspExecuted||!violations.some(x=>x.startsWith('script-src'))||!violations.includes('frame-src')||!violations.includes('connect-src'))throw Error('Production CSP allowed unsafe content: '+JSON.stringify({evalBlocked,functionBlocked,executed:window.__auditCspExecuted,violations}));return {unnecessaryCoreDenied,nonresizableDoubleClickSafe:true,evalBlocked,functionBlocked,executed:window.__auditCspExecuted,violations};" then:^(id result){
        self.report[@"production_csp"]=result;
        if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_SECURITY_ONLY"])[self finish:nil];else next();
    }];
}
- (NSStatusBarButton *)statusButton {
    for(NSWindow *window in NSApp.windows){NSStatusBarButton *b=FindStatusButton(window.contentView);if(b)return b;}return nil;
}
- (void)testSystemNames {
    NSString *system = NSLocale.preferredLanguages.firstObject ?: @"en";
    BOOL chinese = [system.lowercaseString hasPrefix:@"zh"];
    NSString *expectedName = chinese ? @"心念" : @"DearPing";
    NSString *expectedPopup = chinese ? @"心念通知" : @"DearPing Notification";
    NSString *uiLanguage = chinese ? @"en" : @"zh-CN";
    NSString *sourceTitle = self.popupWeb.window.title ?: @"";
    NSString *script = [NSString stringWithFormat:
        @"const language=(%@)[0],invoke=window.__TAURI_INTERNALS__.invoke;"
        "await invoke('patch_preferences',{patch:{language,hide_popup_when_screen_sharing:false}});"
        "const deadline=performance.now()+2500;"
        "while(document.documentElement.lang!==language&&performance.now()<deadline)await new Promise(r=>setTimeout(r,40));"
        "if(document.documentElement.lang!==language)throw Error('App language did not apply');"
        "await invoke('preview_popup');return language;", JSONString(@[uiLanguage])];
    [self js:self.mainWeb body:script then:^(id appliedLanguage) {
        [self after:.6 then:^{
            [self findPanel];
            NSString *main = self.mainWindow.title ?: @"";
            NSString *popup = self.panel.title ?: @"";
            NSString *tooltip = [self statusButton].toolTip ?: @"";
            self.report[@"system_names"] = @{@"locale":system, @"ui_language":appliedLanguage,
                @"main":main, @"popup_source":sourceTitle, @"popup_panel":popup, @"tooltip":tooltip};
            BOOL correct = [main isEqualToString:expectedName] && [tooltip isEqualToString:expectedName]
                && [sourceTitle isEqualToString:expectedPopup] && [popup isEqualToString:expectedPopup];
            [self finish:correct ? nil : @"Native window or tooltip title did not follow the system language"];
        }];
    }];
}
- (void)testFullSwap {
    self.report[@"full_swap_cases"]=[NSMutableArray array];
    [self js:self.popupWeb body:
        @"const audit=window.__dpFullSwap={frames:[],errors:[],expected:null,watching:false,seen:false};\n"
        @"window.addEventListener('error',event=>audit.errors.push(String(event.error?.stack||event.message)));\n"
        @"window.addEventListener('unhandledrejection',event=>audit.errors.push(String(event.reason?.stack||event.reason)));\n"
        @"audit.read=origin=>{const stage=document.querySelector('.dp-island-stage'),compact=document.querySelector('.dp-island-camera-compact,.dp-island-compact'),full=document.querySelector('.dp-island-inner'),box=document.querySelector('[data-popup-shell]')?.getBBox();return {bbox:box?{width:box.width,height:box.height}:null,at:performance.now(),origin,id:stage?.dataset.notificationId||'',mode:stage?.dataset.mode||'',policy:stage?.dataset.motionPolicy||'',compactExists:!!compact,compactOpacity:compact?Number(getComputedStyle(compact).opacity):null,fullExists:!!full,fullOpacity:full?Number(getComputedStyle(full).opacity):0,frameProgress:Number(stage?.dataset.frameProgress||0),motionProgress:Number(stage?.dataset.motionProgress||0),presence:Number(stage?.dataset.presenceProgress||0)};};\n"
        @"audit.take=origin=>{if(!audit.watching)return;const frame=audit.read(origin);if(frame.id===audit.expected&&!audit.seen){frame.origin='first-commit';audit.seen=true;}audit.frames.push(frame);};\n"
        @"audit.observer=new MutationObserver(()=>audit.take('mutation'));\n"
        @"audit.observer.observe(document.body,{subtree:true,childList:true,attributes:true,attributeFilter:['data-notification-id','data-mode','style']});\n"
        @"audit.tick=()=>{audit.take('raf');audit.raf=requestAnimationFrame(audit.tick);};audit.raf=requestAnimationFrame(audit.tick);\n"
        @"audit.wait=async(id,mode)=>{const start=performance.now();let stable=0;while(performance.now()-start<5000){await new Promise(requestAnimationFrame);const frame=audit.read('wait');const settled=frame.id===id&&frame.mode===mode&&frame.policy==='mac'&&frame.presence>=.999&&(mode==='compact'?frame.compactOpacity>.99:frame.fullExists&&frame.fullOpacity>.99&&frame.compactOpacity<=.00001&&Math.abs(frame.motionProgress-1)<.001&&Math.abs(frame.frameProgress-1)<.001);stable=settled?stable+1:0;if(stable>=3)return frame;}throw Error('Full-swap fixture did not settle '+JSON.stringify({expected_id:id,expected_mode:mode,last:audit.read('timeout')}));};\n"
        @"audit.arm=id=>{audit.expected=id;audit.frames=[];audit.completions=[];if(audit.inputs)audit.inputs=[];audit.seen=false;audit.watching=true;audit.initial=audit.read('armed');audit.frames.push(audit.initial);return audit.initial;};\n"
        @"audit.collect=async id=>{let failure=null;try{await audit.wait(id,'expanded');for(let i=0;i<12;i++)await new Promise(requestAnimationFrame);}catch(error){failure=String(error);}audit.watching=false;const frames=audit.frames.filter(frame=>frame.id===id),raf=frames.filter(frame=>frame.origin==='raf'),maximum=frames.length?Math.max(...frames.map(frame=>frame.compactOpacity??1)):null;if(!failure&&(!frames.length||!audit.seen||raf.length<8))failure='Missing first-commit or RAF samples';if(!failure&&frames.some(frame=>frame.mode!=='expanded'||frame.policy!=='mac'||!frame.compactExists||!frame.fullExists))failure='New identity lost full-only DOM or Mac mode';if(!failure&&maximum>.00001)failure='Compact labels appeared during full-to-full handoff';if(!failure&&audit.errors.length)failure='Runtime error: '+audit.errors.join('; ');return {passed:!failure,failure,expected:id,frames:audit.frames,new_identity_frames:frames.length,raf_frames:raf.length,max_compact_opacity:maximum,runtime_errors:audit.errors.slice(),final:audit.read('final')};};\n"
        @"audit.collectHandoff=async id=>{let failure=null;try{await audit.wait(id,'expanded');for(let i=0;i<12;i++)await new Promise(requestAnimationFrame);}catch(error){failure=String(error);}audit.watching=false;const frames=audit.frames.slice(),next=frames.filter(frame=>frame.id===id),raf=next.filter(frame=>frame.origin==='raf'),invalid=frames.filter(frame=>frame.id&&frame.compactOpacity>.00001&&(frame.mode!=='compact'||frame.fullOpacity>.00001));if(!failure&&(!frames.length||raf.length<8))failure='Missing full-trajectory samples';if(!failure&&invalid.length)failure='Compact/full content overlap';if(!failure&&audit.errors.length)failure='Runtime error: '+audit.errors.join('; ');return {passed:!failure,failure,expected:id,frames,invalid,new_identity_frames:next.length,raf_frames:raf.length,runtime_errors:audit.errors.slice(),final:audit.read('final')};};\n"
        @"audit.completions=[];const originalFetch=window.fetch;window.fetch=function(input,options){const url=typeof input==='string'?input:input?.url;if(url==='ipc://localhost/popup_animation_finished'&&audit.watching)audit.completions.push(audit.read('completion'));return originalFetch.call(window,input,options);};\n"
        @"audit.collectSerial=async(aid,bid)=>{let failure=null;try{if(bid){await audit.wait(bid,'expanded');for(let i=0;i<12;i++)await new Promise(requestAnimationFrame);}else{const start=performance.now();while(!audit.completions.some(f=>f.id===aid)&&performance.now()-start<5000)await new Promise(r=>setTimeout(r,16));if(!audit.completions.some(f=>f.id===aid))throw Error('ACK departure never completed');}}catch(error){failure=String(error);}audit.watching=false;const frames=audit.frames.slice(),done=audit.completions.find(f=>f.id===aid),old=frames.filter(f=>f.id===aid&&f.mode==='closing'),curve=old.filter(f=>f.origin==='raf'&&(f.frameProgress<.99||f.presence<.01)),next=bid?frames.filter(f=>f.id===bid):[],invalid=frames.filter(f=>f.id&&f.compactOpacity>.00001&&(f.mode!=='compact'||f.fullOpacity>.00001));const layout=await window.__TAURI_INTERNALS__.invoke('popup_layout'),origin={width:layout.camera_width,height:layout.camera_height},initial=audit.initial.bbox;const error=key=>Math.max(0,...curve.map(f=>Math.abs((f.bbox?.[key]??0)-(initial[key]+(origin[key]-initial[key])*f.frameProgress))));const widthError=error('width'),heightError=error('height');if(!failure&&(!done||done.mode!=='closing'||done.presence>.00001||Math.abs(done.frameProgress-1)>.00001||curve.length<8))failure='Old card did not finish the common closing flight';if(!failure&&(invalid.length||old.some(f=>f.compactOpacity>.00001)))failure='Content layers overlapped';if(!failure&&(widthError>1||heightError>1))failure='Closing dimensions did not share ACK scalar progress';if(!failure&&bid&&(!next.length||next[0].at<done.at||next[0].presence>.01||next.some(f=>f.mode!=='expanded')))failure='B entered before A departure completed';return {passed:!failure,failure,frames,inputs:audit.inputs,completions:audit.completions,closing_samples:old.length,curve_samples:curve.length,width_error:widthError,height_error:heightError,origin,initial,first_new_frame:next[0]??null,final:audit.read('final')};};\n"
        @"audit.inputs=[];audit.input=(type,payload)=>audit.inputs.push({at:performance.now(),type,payload,state:audit.read('input')});document.addEventListener('mousedown',event=>audit.input('dom-mousedown',{x:event.clientX,y:event.clientY,button:event.button,trusted:event.isTrusted}),true);window.addEventListener('keydown',event=>{if(event.key==='Escape')audit.input('dom-escape',{trusted:event.isTrusted});},true);for(const event of ['dearping://popup-click','dearping://popup-collapse']){await window.__TAURI_INTERNALS__.invoke('plugin:event|listen',{event,target:{kind:'Any'},handler:window.__TAURI_INTERNALS__.transformCallback(message=>audit.input(event,message.payload))});}\n"
        @"return {installed:true};\n"
        then:^(__unused id result){if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_FULL_ARRIVAL"]){[self testFullArrivalCase:0];}else if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_CONTENT_HANDOFF"]){self.report[@"content_handoff_cases"]=[NSMutableArray array];[self testContentHandoffCase:0];}else[self testFullSwapCase:0];}];
}
- (void)testFullArrivalCase:(NSUInteger)index {
    if(index>=2){self.report[@"full_arrival_passed"]=@YES;[self finish:nil];return;}
    if(index==0){
        self.report[@"full_arrival_stage"]=@{@"case":@"expanded-retain-and-inplace-swap",@"phase":@"send_full_a"};
        [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:true,dnd_enabled:false,hide_popup_when_screen_sharing:false}});await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'展开态保留阅读A',target_contact_id:'self'}});return await window.__TAURI_INTERNALS__.invoke('get_active_popup');" then:^(NSDictionary *a){
            NSString *wait=[NSString stringWithFormat:@"await window.__dpFullSwap.wait((%@)[0],'expanded');return window.__dpFullSwap.arm((%@)[0]);",JSONString(@[a[@"id"]]),JSONString(@[a[@"id"]])];
            [self js:self.popupWeb body:wait then:^(__unused id initial){
                [self js:self.mainWeb body:@"const s=await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'队列新通知B：这是一条稍长一点的两行提醒用来验证高度弹性自适应',target_contact_id:'self'}}),b=s.instant_pings.find(p=>p.content.startsWith('队列新通知B'));if(!b)throw Error('Fresh B missing');return b;" then:^(NSDictionary *b){
                    [self after:.45 then:^{
                        NSString *checkRetain=[NSString stringWithFormat:@"const [aid,bid]=%@;const badge=document.querySelector('.dp-island-queue-badge'),stage=document.querySelector('.dp-island-stage');if(stage?.dataset.notificationId!==aid||stage?.dataset.mode!=='expanded')throw Error('Expanded A was unexpectedly replaced by B');if(!badge||!badge.textContent.includes('1'))throw Error('Queue badge +1 did not appear on expanded A');window.__dpFullSwap.arm(bid);document.querySelector('.dp-island-btn.ack').click();return await window.__dpFullSwap.collect(bid);",JSONString(@[a[@"id"],b[@"id"]])];
                        [self js:self.popupWeb body:checkRetain then:^(NSDictionary *trace){
                            [JSONString(trace)writeToFile:[self.directory stringByAppendingPathComponent:@"full-arrival-expanded-inplace.json"]atomically:YES encoding:NSUTF8StringEncoding error:nil];
                            if(![trace[@"passed"]boolValue]){[self finish:[NSString stringWithFormat:@"Expanded in-place swap failed: %@",trace[@"failure"]]];return;}
                            NSArray *frames=trace[@"frames"];
                            double minPresence=1;
                            BOOL sawClosing=NO;
                            for(NSDictionary *f in frames){
                                double p=[f[@"presence"] doubleValue];
                                if(p<minPresence)minPresence=p;
                                if([f[@"mode"] isEqual:@"closing"])sawClosing=YES;
                            }
                            if(sawClosing||minPresence<0.98){[self finish:[NSString stringWithFormat:@"Expanded swap retracted instead of morphing in place (closing=%d, minPresence=%.3f)",sawClosing,minPresence]];return;}
                            self.report[@"full_arrival_expanded_inplace"]=@{@"passed":@YES,@"min_presence":@(minPresence),@"samples":@(frames.count),@"max_compact_opacity":trace[@"max_compact_opacity"]};
                            [self js:self.mainWeb body:@"const p=await window.__TAURI_INTERNALS__.invoke('get_active_popup');if(p)await window.__TAURI_INTERNALS__.invoke('acknowledge_popup',{expected:{id:p.id,occurrence_key:p.occurrence_key}});return true;" then:^(__unused id done){
                                [self after:.8 then:^{[self testFullArrivalCase:1];}];
                            }];
                        }];
                    }];
                }];
            }];
        }];
        return;
    }
    self.report[@"full_arrival_stage"]=@{@"case":@"compact-pinch-and-bloom",@"phase":@"send_compact_a"};
    [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:false,dnd_enabled:false,hide_popup_when_screen_sharing:false}});await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'半展开旧消息A',target_contact_id:'self'}});return await window.__TAURI_INTERNALS__.invoke('get_active_popup');" then:^(NSDictionary *a){
        NSString *waitA=[NSString stringWithFormat:@"await window.__dpFullSwap.wait((%@)[0],'compact');return window.__dpFullSwap.arm((%@)[0]);",JSONString(@[a[@"id"]]),JSONString(@[a[@"id"]])];
        [self js:self.popupWeb body:waitA then:^(__unused id initialA){
            [self js:self.mainWeb body:@"const s=await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'半展开弹换新消息B',target_contact_id:'self'}}),b=s.instant_pings.find(p=>p.content==='半展开弹换新消息B');if(!b)throw Error('Fresh compact B missing');return b;" then:^(NSDictionary *b){
                NSString *collectPinch=[NSString stringWithFormat:@"const bid=(%@)[0];window.__dpFullSwap.expected=bid;await window.__dpFullSwap.wait(bid,'compact');for(let i=0;i<6;i++)await new Promise(requestAnimationFrame);window.__dpFullSwap.watching=false;const frames=window.__dpFullSwap.frames.slice();const minPresence=Math.min(...frames.map(f=>f.presence));const sawClosing=frames.some(f=>f.mode==='closing');const minWidth=Math.min(...frames.filter(f=>f.bbox).map(f=>f.bbox.width));const startWidth=window.__dpFullSwap.initial.bbox?.width??0;return {passed:!sawClosing&&minPresence>=0.98&&minWidth<startWidth-0.5,sawClosing,minPresence,startWidth,minWidth,samples:frames.length};",JSONString(@[b[@"id"]])];
                [self js:self.popupWeb body:collectPinch then:^(NSDictionary *pinch){
                    if(![pinch[@"passed"]boolValue]){[self finish:[@"Compact pinch-morph failed: " stringByAppendingString:JSONString(pinch)]];return;}
                    self.report[@"full_arrival_compact_pinch"]=pinch;
                    [self js:self.popupWeb body:[NSString stringWithFormat:@"return window.__dpFullSwap.arm((%@)[0]);",JSONString(@[b[@"id"]])] then:^(__unused id armedB){
                        [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:true}});const s=await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'半展开直接绽放新消息C',target_contact_id:'self'}}),c=s.instant_pings.find(p=>p.content==='半展开直接绽放新消息C');if(!c)throw Error('Fresh bloom C missing');return c;" then:^(NSDictionary *c){
                            NSString *collectBloom=[NSString stringWithFormat:@"const cid=(%@)[0];window.__dpFullSwap.expected=cid;return await window.__dpFullSwap.collectHandoff(cid);",JSONString(@[c[@"id"]])];
                            [self js:self.popupWeb body:collectBloom then:^(NSDictionary *bloom){
                                [JSONString(bloom)writeToFile:[self.directory stringByAppendingPathComponent:@"full-arrival-compact-bloom.json"]atomically:YES encoding:NSUTF8StringEncoding error:nil];
                                if(![bloom[@"passed"]boolValue]){[self finish:[NSString stringWithFormat:@"Compact direct bloom failed: %@",bloom[@"failure"]]];return;}
                                NSArray *frames=bloom[@"frames"];
                                double minPresence=1;
                                BOOL sawClosing=NO;
                                for(NSDictionary *f in frames){
                                    double p=[f[@"presence"] doubleValue];
                                    if(p<minPresence)minPresence=p;
                                    if([f[@"mode"] isEqual:@"closing"])sawClosing=YES;
                                }
                                if(sawClosing||minPresence<0.98){[self finish:[NSString stringWithFormat:@"Compact direct bloom retracted instead of blooming (closing=%d, minPresence=%.3f)",sawClosing,minPresence]];return;}
                                self.report[@"full_arrival_compact_bloom"]=@{@"passed":@YES,@"min_presence":@(minPresence),@"samples":@(frames.count)};
                                [self js:self.mainWeb body:@"for(let i=0;i<5;i++){const p=await window.__TAURI_INTERNALS__.invoke('get_active_popup');if(!p)break;await window.__TAURI_INTERNALS__.invoke('acknowledge_popup',{expected:{id:p.id,occurrence_key:p.occurrence_key}});}return true;" then:^(__unused id done){
                                    [self after:.8 then:^{[self testFullArrivalCase:2];}];
                                }];
                            }];
                        }];
                    }];
                }];
            }];
        }];
    }];
}
- (void)testContentHandoffCase:(NSUInteger)index {
    NSArray<NSNumber *> *delays=@[@0,@50,@100,@250];
    if(index>=delays.count){
        self.report[@"content_handoff_stage"]=@{@"phase":@"complete",@"cases":@(delays.count)};
        [self js:self.popupWeb body:@"const a=window.__dpFullSwap;a.watching=false;a.observer.disconnect();cancelAnimationFrame(a.raf);return true;" then:^(__unused id value){[self finish:nil];}];return;
    }
    NSNumber *delay=delays[index];
    NSString *name=[NSString stringWithFormat:@"outside-%@ms",delay];
    NSString *messageA=[@"内容互斥A-" stringByAppendingString:name],*messageB=[@"内容互斥B-" stringByAppendingString:name];
    self.report[@"content_handoff_stage"]=@{@"case":name,@"phase":@"send_a"};
    NSString *setup=[NSString stringWithFormat:@"const [text]=%@;await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:true,dnd_enabled:false,hide_popup_when_screen_sharing:false}});await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:text,target_contact_id:'self'}});return await window.__TAURI_INTERNALS__.invoke('get_active_popup');",JSONString(@[messageA])];
    [self js:self.mainWeb body:setup then:^(NSDictionary *a){
        NSString *wait=[NSString stringWithFormat:@"return await window.__dpFullSwap.wait((%@)[0],'expanded');",JSONString(@[a[@"id"]])];
        [self js:self.popupWeb body:wait then:^(__unused id fullA){
            [self findPanel];
            if(!self.panel.visible||self.panel.keyWindow){[self finish:@"Content-handoff A did not remain visible/nonactivating"];return;}
            NSString *arm=[NSString stringWithFormat:@"return window.__dpFullSwap.arm((%@)[0]);",JSONString(@[a[@"id"]])];
            [self js:self.popupWeb body:arm then:^(__unused id armed){
                self.report[@"content_handoff_stage"]=@{@"case":name,@"phase":@"real_main_window_outside_click",@"a_id":a[@"id"]};
                [self.mainWindow orderFrontRegardless];
                [self click:NSMakePoint(5,self.mainWeb.bounds.size.height-5) web:self.mainWeb];
                NSTimeInterval clickedAt=NSProcessInfo.processInfo.systemUptime;
                [self after:delay.doubleValue/1000.0 then:^{
                    NSTimeInterval sentAt=NSProcessInfo.processInfo.systemUptime;
                    NSString *send=[NSString stringWithFormat:@"const [text]=%@;await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:text,target_contact_id:'self'}});const s=await window.__TAURI_INTERNALS__.invoke('get_app_state'),b=s.instant_pings.find(p=>p.content===text);if(!b)throw Error('Real IPC did not create B');return b;",JSONString(@[messageB])];
                    [self js:self.mainWeb body:send then:^(NSDictionary *b){
                        self.report[@"content_handoff_stage"]=@{@"case":name,@"phase":@"collect_complete_a_b_trajectory",@"a_id":a[@"id"],@"b_id":b[@"id"]};
                        NSString *collect=[NSString stringWithFormat:@"return await window.__dpFullSwap.collectHandoff((%@)[0]);",JSONString(@[b[@"id"]])];
                        [self js:self.popupWeb body:collect then:^(NSDictionary *trace){
                            [JSONString(trace)writeToFile:[self.directory stringByAppendingPathComponent:[NSString stringWithFormat:@"content-handoff-%@.json",name]]atomically:YES encoding:NSUTF8StringEncoding error:nil];
                            if(![trace[@"passed"]boolValue]){[self finish:[NSString stringWithFormat:@"Content handoff %@: %@",name,trace[@"failure"]]];return;}
                            NSString *verify=[NSString stringWithFormat:@"const [aid,bid]=%@,s=await window.__TAURI_INTERNALS__.invoke('get_app_state'),p=await window.__TAURI_INTERNALS__.invoke('get_active_popup'),a=s.instant_pings.find(x=>x.id===aid),b=s.instant_pings.find(x=>x.id===bid);if(p?.id!==bid||!a||!b||a.acknowledged_at_ms||a.snoozed_until_ms||b.acknowledged_at_ms||b.snoozed_until_ms)throw Error('Outside handoff changed identity or unread receipts');await window.__TAURI_INTERNALS__.invoke('acknowledge_popup',{expected:{id:bid,occurrence_key:p.occurrence_key}});const remaining=await window.__TAURI_INTERNALS__.invoke('get_active_popup');if(remaining?.id!==aid)throw Error('Old unread A was not retained behind B');await window.__TAURI_INTERNALS__.invoke('acknowledge_popup',{expected:{id:aid,occurrence_key:remaining.occurrence_key}});return {a_id:aid,b_id:bid,b_active_before_cleanup:true,both_unread_before_cleanup:true,a_preserved_behind_b:true};",JSONString(@[a[@"id"],b[@"id"]])];
                            [self js:self.mainWeb body:verify then:^(NSDictionary *receipts){
                                NSMutableDictionary *record=[receipts mutableCopy];record[@"case"]=name;record[@"requested_delay_ms"]=delay;record[@"actual_main_dispatch_delay_ms"]=@((sentAt-clickedAt)*1000);record[@"samples"]=@([trace[@"frames"]count]);record[@"new_identity_samples"]=trace[@"new_identity_frames"];record[@"invalid_frames"]=trace[@"invalid"];record[@"passed"]=@YES;
                                [(NSMutableArray *)self.report[@"content_handoff_cases"]addObject:record];
                                [self after:.8 then:^{[self testContentHandoffCase:index+1];}];
                            }];
                        }];
                    }];
                }];
            }];
        }];
    }];
}
- (void)testFullSwapCase:(NSUInteger)index {
    if(index>=4){
        self.report[@"full_swap_stage"]=@{@"phase":@"complete",@"cases":@4};
        [self js:self.popupWeb body:@"const a=window.__dpFullSwap;a.watching=false;a.observer.disconnect();cancelAnimationFrame(a.raf);return true;" then:^(__unused id value){[self finish:nil];}];return;
    }
    BOOL clickedFull=index>=2;
    NSString *action=index%2?@"snooze":@"ack";
    NSString *name=[NSString stringWithFormat:@"%@-%@",clickedFull?@"compact-click-full":@"auto-full",action];
    self.report[@"full_swap_stage"]=@{@"case":name,@"phase":@"send_a"};
    NSString *messageA=[@"全展开交接A-" stringByAppendingString:name];
    NSString *messageB=[@"全展开交接B-" stringByAppendingString:name];
    NSString *setup=[NSString stringWithFormat:@"const [text,compact]=%@;await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:!compact,dnd_enabled:false,hide_popup_when_screen_sharing:false}});await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:text,target_contact_id:'self'}});return await window.__TAURI_INTERNALS__.invoke('get_active_popup');",JSONString(@[messageA,@(clickedFull)])];
    [self js:self.mainWeb body:setup then:^(NSDictionary *a){
        self.report[@"full_swap_stage"]=@{@"case":name,@"phase":@"wait_a_initial",@"expected_id":a[@"id"],@"expected_mode":clickedFull?@"compact":@"expanded"};
        NSString *wait=[NSString stringWithFormat:@"const [id,mode]=%@;return await window.__dpFullSwap.wait(id,mode);",JSONString(@[a[@"id"],clickedFull?@"compact":@"expanded"])];
        [self js:self.popupWeb body:wait then:^(__unused id state){
            if(clickedFull){
                [self pointFor:@"[data-camera-wing],.dp-island-compact" then:^(NSPoint point){[self click:point web:self.popupWeb];[self fullSwapQueueB:messageB forA:a name:name action:action];}];
            }else [self fullSwapQueueB:messageB forA:a name:name action:action];
        }];
    }];
}
- (void)fullSwapQueueB:(NSString *)messageB forA:(NSDictionary *)a name:(NSString *)name action:(NSString *)action {
    NSString *block=[NSString stringWithFormat:@"await window.__dpFullSwap.wait((%@)[0],'expanded');document.querySelector('.snooze-more').click();await new Promise(requestAnimationFrame);await new Promise(requestAnimationFrame);if(!document.querySelector('.dp-island-menu'))throw Error('Menu did not block fresh replacement for the queued action fixture');return true;",JSONString(@[a[@"id"]])];
    [self js:self.popupWeb body:block then:^(__unused id value){[self fullSwapQueueBWithMenu:messageB forA:a name:name action:action];}];
}
- (void)fullSwapQueueBWithMenu:(NSString *)messageB forA:(NSDictionary *)a name:(NSString *)name action:(NSString *)action {
    self.report[@"full_swap_stage"]=@{@"case":name,@"phase":@"wait_a_fully_expanded",@"expected_id":a[@"id"],@"expected_mode":@"expanded"};
    NSString *wait=[NSString stringWithFormat:@"return await window.__dpFullSwap.wait((%@)[0],'expanded');",JSONString(@[a[@"id"]])];
    [self js:self.popupWeb body:wait then:^(NSDictionary *fullA){
        [self findPanel];
        if(!self.panel.visible||self.panel.keyWindow){[self finish:@"Full-swap fixture changed native popup focus/visibility"];return;}
        self.report[@"full_swap_stage"]=@{@"case":name,@"phase":@"queue_b_behind_a",@"expected_active_id":a[@"id"]};
        NSString *queue=[NSString stringWithFormat:@"const [text,aid]=%@;await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:true}});await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:text,target_contact_id:'self'}});const s=await window.__TAURI_INTERNALS__.invoke('get_app_state'),p=await window.__TAURI_INTERNALS__.invoke('get_active_popup'),b=s.instant_pings.find(item=>item.content===text),old=s.instant_pings.find(item=>item.id===aid);if(!b||!old||p?.id!==aid||!(p.queued_remaining>=1)||old.acknowledged_at_ms||old.snoozed_until_ms||b.acknowledged_at_ms||b.snoozed_until_ms)throw Error('B did not remain unread and queued behind fully expanded A');return {b_id:b.id,a_active:true,b_queued:true,b_unread:true};",JSONString(@[messageB,a[@"id"]])];
        [self js:self.mainWeb body:queue then:^(NSDictionary *queued){
            self.report[@"full_swap_stage"]=@{@"case":name,@"phase":@"arm_b_recording",@"expected_id":queued[@"b_id"],@"expected_mode":@"expanded"};
            NSString *arm=[NSString stringWithFormat:@"return window.__dpFullSwap.arm((%@)[0]);",JSONString(@[queued[@"b_id"]])];
            [self js:self.popupWeb body:arm then:^(NSDictionary *before){
                if(![before[@"id"]isEqual:a[@"id"]]||![before[@"mode"]isEqual:@"expanded"]||[before[@"compactOpacity"]doubleValue]>.00001){[self finish:@"A was not fully expanded immediately before the real IPC action"];return;}
                NSString *command=[action isEqual:@"snooze"]?@"snooze_popup":@"acknowledge_popup";
                self.report[@"full_swap_stage"]=@{@"case":name,@"phase":command,@"expected_a_id":a[@"id"],@"expected_b_id":queued[@"b_id"]};
                NSString *selector=[action isEqual:@"snooze"]?@".dp-island-btn.snooze:not(.snooze-more)":@".dp-island-btn.ack";
                NSString *deliver=[NSString stringWithFormat:@"const [selector,expected]=%@,stage=document.querySelector('.dp-island-stage'),button=document.querySelector(selector);if(stage?.dataset.notificationId!==expected||stage.dataset.mode!=='expanded'||!button||button.disabled)throw Error('Full-swap action button is not ready for the expected expanded A');button.click();return {clicked:selector,id:expected};",JSONString(@[selector,a[@"id"]])];
                [self js:self.popupWeb body:deliver then:^(__unused id value){
                    self.report[@"full_swap_stage"]=@{@"case":name,@"phase":@"collect_b_frames",@"expected_id":queued[@"b_id"],@"expected_mode":@"expanded"};
                    NSString *collect=[NSString stringWithFormat:@"return await window.__dpFullSwap.collect((%@)[0]);",JSONString(@[queued[@"b_id"]])];
                    [self js:self.popupWeb body:collect then:^(NSDictionary *trace){
                        [JSONString(trace)writeToFile:[self.directory stringByAppendingPathComponent:[NSString stringWithFormat:@"full-swap-%@.json",name]]atomically:YES encoding:NSUTF8StringEncoding error:nil];
                        if(![trace[@"passed"]boolValue]){[self finish:[NSString stringWithFormat:@"Full-swap %@: %@",name,trace[@"failure"]]];return;}
                        self.report[@"full_swap_stage"]=@{@"case":name,@"phase":@"verify_receipts",@"expected_a_id":a[@"id"],@"expected_b_id":queued[@"b_id"]};
                        NSString *verify=[NSString stringWithFormat:@"const [aid,bid,action]=%@,s=await window.__TAURI_INTERNALS__.invoke('get_app_state'),p=await window.__TAURI_INTERNALS__.invoke('get_active_popup'),a=s.instant_pings.find(item=>item.id===aid),b=s.instant_pings.find(item=>item.id===bid);if(p?.id!==bid||!a||!b||b.acknowledged_at_ms||b.snoozed_until_ms||!(action==='ack'?a.acknowledged_at_ms&&!a.snoozed_until_ms:a.snoozed_until_ms>Date.now()&&!a.acknowledged_at_ms))throw Error('Full-swap changed the wrong notification receipt');await window.__TAURI_INTERNALS__.invoke('acknowledge_popup',{expected:{id:bid,occurrence_key:p.occurrence_key}});return {a_id:aid,b_id:bid,action,b_unread_before_cleanup:true,receipt_correct:true};",JSONString(@[a[@"id"],queued[@"b_id"],action])];
                        [self js:self.mainWeb body:verify then:^(NSDictionary *receipts){
                            if(self.panel.keyWindow){[self finish:@"Full-swap activated the native notification panel"];return;}
                            NSMutableDictionary *result=[receipts mutableCopy];result[@"case"]=name;result[@"queued"]=queued;result[@"full_a"]=fullA;result[@"samples"]=trace[@"new_identity_frames"];result[@"raf_samples"]=trace[@"raf_frames"];result[@"max_compact_opacity"]=trace[@"max_compact_opacity"];result[@"runtime_errors"]=trace[@"runtime_errors"];result[@"passed"]=@YES;
                            [(NSMutableArray *)self.report[@"full_swap_cases"]addObject:result];
                            NSUInteger next=[name hasPrefix:@"compact-click-full"]?2:0;if([action isEqual:@"snooze"])next++;next++;
                            self.report[@"full_swap_stage"]=@{@"case":name,@"phase":@"cleanup_b_wait"};
                            [self after:1 then:^{[self testFullSwapCase:next];}];
                        }];
                    }];
                }];
            }];
        }];
    }];
}
- (void)testDndThen:(void (^)(void))next {
    NSStatusBarButton *button=[self statusButton];
    NSImage *originalImage=button.image;
    CGFloat original=originalImage.size.width, originalItemWidth=button.window.frame.size.width;
    NSRect originalGlyph=[button.cell imageRectForBounds:button.bounds];
    // tray-icon owns a TaoTrayTarget subview. Preserve the original receiver;
    // a click-through overlay must not replace it with itself or the button.
    NSView *originalHit=[button hitTest:NSMakePoint(NSMidX(originalGlyph),NSMidY(originalGlyph))];
    [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{dnd_enabled:true}});return true;" then:^(__unused id design){
        [self after:.25 then:^{
            NSStatusBarButton *button=[self statusButton];
            NSView *overlay=FindViewIdentifier(button,@"dearping-dnd-heart-overlay");
            NSImageView *front=(NSImageView *)FindViewIdentifier(button,@"dearping-dnd-front-heart");
            CGFloat dndWidth=button.image.size.width,dndItemWidth=button.window.frame.size.width;
            NSRect glyph=[overlay convertRect:[button.cell imageRectForBounds:button.bounds] fromView:button];
            NSPoint center=[button convertPoint:NSMakePoint(NSMidX(front.frame),NSMidY(front.frame)) fromView:overlay];
            NSView *currentHit=[button hitTest:center];
            NSDictionary *checks=@{
                @"overlay_visible":@(overlay&&!overlay.hidden),
                @"front_view_visible":@([front isKindOfClass:NSImageView.class]&&!front.hidden),
                @"front_matches_original_glyph":@(NSEqualRects(front.frame,glyph)),
                @"front_mask_template":@(front.image.template),
                @"rear_template":@(button.image.template),
                @"rear_replaces_original_base":@(button.image!=originalImage),
                @"front_canvas_size_unchanged":@(NSEqualSizes(front.image.size,originalImage.size)),
                @"image_width_unchanged":@(fabs(dndWidth-original)<=.1),
                @"item_width_unchanged":@(fabs(dndItemWidth-originalItemWidth)<=.1),
                @"overlay_hit_nil":@([overlay hitTest:NSMakePoint(NSMidX(front.frame),NSMidY(front.frame))]==nil),
                @"original_click_receiver_preserved":@(originalHit&&currentHit==originalHit),
                @"old_moon_absent":@(FindViewIdentifier(button,@"dearping-dnd-moon")==nil)
            };
            self.report[@"dnd_checks"]=@{@"checks":checks,@"normal_hit_class":originalHit?NSStringFromClass(originalHit.class):@"nil",
                @"dnd_hit_class":currentHit?NSStringFromClass(currentHit.class):@"nil",@"glyph":NSStringFromRect(glyph),
                @"front_frame":NSStringFromRect(front.frame),@"normal_image_size":NSStringFromSize(originalImage.size),
                @"dnd_image_size":NSStringFromSize(button.image.size),@"normal_item_width":@(originalItemWidth),@"dnd_item_width":@(dndItemWidth)};
            for(NSString *name in checks)if(![checks[name]boolValue]){
                [self finish:[NSString stringWithFormat:@"Saved DND front-heart check failed: %@",name]];return;
            }
            NSMutableArray *appearances=[NSMutableArray array];
            NSArray *names=@[NSAppearanceNameAqua,NSAppearanceNameDarkAqua,NSAppearanceNameDarkAqua];
            NSArray *files=@[@"light",@"dark",@"highlighted"];
            for(NSUInteger i=0;i<names.count;i++){
                button.appearance=[NSAppearance appearanceNamed:names[i]];
                [button highlight:i==2];
                overlay.needsLayout=YES;[overlay layoutSubtreeIfNeeded];
                NSColor *tint=[front.contentTintColor colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
                if(!tint||tint.alphaComponent<.99||tint.blueComponent<=tint.redComponent||tint.blueComponent<=tint.greenComponent){
                    [self finish:@"DND front heart lost its purple tint during menu appearance/highlight changes"];return;
                }
                NSBitmapImageRep *rep=[button bitmapImageRepForCachingDisplayInRect:button.bounds];
                [button cacheDisplayInRect:button.bounds toBitmapImageRep:rep];
                [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}]writeToFile:[self.directory stringByAppendingPathComponent:[NSString stringWithFormat:@"dnd-double-heart-%@.png",files[i]]]atomically:YES];
                [appearances addObject:@{@"appearance":files[i],@"front_rgb":@[@(tint.redComponent),@(tint.greenComponent),@(tint.blueComponent)],@"rear_template":@(button.image.template),@"front_frame":NSStringFromRect(front.frame)}];
            }
            [button highlight:NO];button.appearance=nil;
            [self js:self.mainWeb body:@"return await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{dnd_enabled:false}});" then:^(__unused id value){
                [self after:.25 then:^{
                    if(!overlay.hidden||[self statusButton].image!=originalImage
                        ||fabs([self statusButton].window.frame.size.width-originalItemWidth)>.1){[self finish:@"Disabling DND did not restore the original complete template logo"];return;}
                    NSBitmapImageRep *rep=[button bitmapImageRepForCachingDisplayInRect:button.bounds];[button cacheDisplayInRect:button.bounds toBitmapImageRep:rep];
                    [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}]writeToFile:[self.directory stringByAppendingPathComponent:@"dnd-double-heart-off.png"]atomically:YES];
                    self.report[@"dnd_menu_indicator"]=@{@"normal_width":@(original),@"dnd_width":@(dndWidth),@"normal_item_width":@(originalItemWidth),@"dnd_item_width":@(dndItemWidth),@"front_frame":NSStringFromRect(front.frame),@"overlay_identifier":overlay.identifier,@"front_identifier":front.identifier,@"rear_template_preserved":@YES,@"original_front_mask":@YES,@"click_through":@YES,@"appearances":appearances,@"overlay_visible_when_enabled":@YES,@"overlay_hidden_when_disabled":@YES,@"restored":@YES};
                    if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_DND"])[self finish:nil];else next();
                }];
            }];
        }];
    }];
}
- (void)prepareFlow {
    NSImage *cursor = NSCursor.arrowCursor.image;
    NSBitmapImageRep *rep = [NSBitmapImageRep imageRepWithData:cursor.TIFFRepresentation];
    NSString *cursorData = [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] base64EncodedStringWithOptions:0];
    NSString *script = [NSString stringWithFormat:@"const l=await window.__TAURI_INTERNALS__.invoke('popup_layout');const bg=document.createElement('div');bg.style.cssText='position:fixed;inset:0;z-index:-1;background:var(--bg-surface)';document.body.prepend(bg);const rgb=getComputedStyle(bg).backgroundColor.match(/[\\d.]+/g);if(rgb?.length>=3)bg.style.backgroundColor='rgb('+rgb.slice(0,3).join(',')+')';const a=document.createElement('div');a.style.cssText='position:fixed;inset:0;z-index:2147483647;pointer-events:none;transform:translateZ(0)';if(l.camera_width>0){const r=document.createElement('div');Object.assign(r.style,{position:'absolute',left:(260-l.camera_width/2)+'px',top:l.camera_top+'px',width:l.camera_width+'px',height:l.camera_height+'px',boxSizing:'border-box',border:'2px dashed var(--danger)'});a.append(r);}const heading=document.createElement('div');heading.style.cssText='position:absolute;left:var(--sp-12);top:182px;color:var(--danger);font-size:var(--fs-caption);line-height:var(--lh-caption)';heading.textContent=({plain:'普通屏（模拟）',notch:'刘海屏（本机安全区）',capsule:'胶囊屏（模拟）'}[l.shape])+' · 真实系统指针采样';a.append(heading);const label=document.createElement('div');label.id='dp-flow-label';label.style.cssText='position:absolute;left:var(--sp-12);top:199px;color:var(--danger);font-size:var(--fs-caption);line-height:var(--lh-caption)';label.textContent='等待收到消息';a.append(label);const cursor=document.createElement('img');cursor.id='dp-flow-cursor';cursor.src='data:image/png;base64,%@';Object.assign(cursor.style,{position:'fixed',width:'%gpx',height:'%gpx',display:'none'});a.append(cursor);document.body.append(a);return l;", cursorData, cursor.size.width, cursor.size.height];
    [self js:self.popupWeb body:script then:^(id layout) {
        self.report[@"layout"] = layout;
        self.frames = [NSMutableArray new]; self.times = [NSMutableArray new]; self.frameStates = [NSMutableArray new];
        self.phase = 0; self.startedAt = NSProcessInfo.processInfo.systemUptime; self.phaseAt = self.startedAt;
        [self captureTick];
    }];
}
- (void)pointFor:(NSString *)selector then:(void (^)(NSPoint))next {
    NSString *script = [NSString stringWithFormat:@"const e=document.querySelector((%@)[0]);if(!e)throw Error('Native click target missing');const r=e.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};",JSONString(@[selector])];
    [self js:self.popupWeb body:script then:^(NSDictionary *p) { next(NSMakePoint([p[@"x"] doubleValue],[p[@"y"] doubleValue])); }];
}
- (void)checkUnread:(NSString *)key then:(void (^)(void))next {
    [self js:self.popupWeb body:@"const p=await window.__TAURI_INTERNALS__.invoke('get_active_popup'),s=await window.__TAURI_INTERNALS__.invoke('get_app_state'),m=s.instant_pings.find(x=>x.id===p?.id);if(!m||m.acknowledged_at_ms||m.snoozed_until_ms)throw Error('Unread notification changed during visual collapse');return {id:p.id,unread:true};" then:^(id result) {
        if (![result[@"id"] isEqual:self.messageID]) { [self finish:@"Visual collapse replaced the active message"]; return; }
        self.report[key] = result; next();
    }];
}
- (void)verifyTextSafetyThen:(void (^)(void))next {
    NSString *script=[NSString stringWithFormat:@"const l=(%@)[0],cx=260-l.camera_width/2,cy=l.camera_top,cb=cy+l.camera_height,cr=cx+l.camera_width;const h=document.querySelector('.dp-island-header-row').getBoundingClientRect();const rects=[];for(const e of document.querySelectorAll('.dp-island-header-row,.dp-island-message')){const w=document.createTreeWalker(e,NodeFilter.SHOW_TEXT);while(w.nextNode()){const n=w.currentNode;if(!n.textContent.trim())continue;const r=document.createRange();r.selectNodeContents(n);for(const b of r.getClientRects()){rects.push({text:n.textContent,x:b.x,y:b.y,right:b.right,bottom:b.bottom});if(l.camera_width>0&&b.x<cr&&b.right>cx&&b.y<cb-.1&&b.bottom>cy)throw Error('Text overlaps camera safe area');}}}if(l.camera_width>0&&(h.top<cb-.1||h.top>cb+4))throw Error('Header still leaves extra space below camera: '+(h.top-cb));const inner=document.querySelector('.dp-island-inner').getBoundingClientRect(),avatar=document.querySelector('.dp-island-avatar').getBoundingClientRect(),body=document.querySelector('.dp-island-body').getBoundingClientRect(),shell=document.querySelector('[data-popup-shell]').getBBox();const padding={left:avatar.left-inner.left,right:inner.right-body.right,bottom:shell.y+shell.height-Math.max(avatar.bottom,body.bottom)};if(Object.values(padding).some(v=>v<11||v>13))throw Error('Expanded margins were not tightened to 12px: '+JSON.stringify(padding));return {camera_bottom:cb,header_top:h.top,gap:h.top-cb,text_rects:rects,padding};",JSONString(@[self.report[@"layout"]])];
    [self js:self.popupWeb body:script then:^(id result){self.report[@"expanded_text_safety"]=result;next();}];
}
- (void)advanceFlow {
    if (self.actionBusy || self.recordDone) return;
    if (self.quitMode && self.quitRequestedAt>0) return;
    NSTimeInterval elapsed = NSProcessInfo.processInfo.systemUptime - self.phaseAt;
    if (self.phase == 0 && elapsed >= .3) {
        self.actionBusy = YES;
        [self phase:1 label:@"收到消息：从中央向两侧展开"];
        [self js:self.mainWeb body:@"return await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'macOS 完整通知流程 💛',target_contact_id:'self'}});" then:^(__unused id result) { self.actionBusy = NO; }];
    } else if (self.phase == 1 && elapsed >= 1.0) {
        self.actionBusy = YES; [self findPanel];
        if (!self.panel.visible || self.panel.keyWindow) { [self finish:@"Notification did not appear without activation"]; return; }
        self.report[@"popup_native"]=@{@"model_alpha":@(self.panel.alphaValue),@"animation_behavior":@(self.panel.animationBehavior),@"stationary":@((self.panel.collectionBehavior&NSWindowCollectionBehaviorStationary)!=0),@"collection_behavior":@(self.panel.collectionBehavior),@"frame":NSStringFromRect(self.panel.frame),@"occlusion_state":@(self.panel.occlusionState),@"on_active_space":@(self.panel.onActiveSpace),@"source":@"NSWindow model values; these do not measure WindowServer's transient presentation alpha/transform"};
        [self js:self.popupWeb body:[self stateScript] then:^(NSDictionary *state) {
            if (![state[@"mode"] isEqual:@"compact"]) { [self finish:@"Arrival did not settle to compact"]; return; }
            if([self.report[@"layout"][@"shape"] isEqual:@"plain"]&&fabs([state[@"plainGroupGap"] doubleValue]-100)>2){[self finish:@"Plain name/message gap is not 100px"];return;}
            self.closedState = state; self.messageID = state[@"id"]; self.report[@"compact"] = state;
            [self snapshot:self.popupWeb name:@"compact-marked.png" then:^{
                [self pointFor:@"[data-camera-wing],.dp-island-compact" then:^(NSPoint p) {
                    [self warp:p web:self.popupWeb]; [self phase:2 label:@"真实鼠标悬停：微鼓保持至少 2 秒"];
                    self.actionBusy = NO;
                }];
            }];
        }];
    } else if (self.phase == 2 && elapsed >= 2.2) {
        self.actionBusy = YES;
        [self js:self.popupWeb body:[self stateScript] then:^(NSDictionary *state) {
            NSDictionary *base = self.closedState[@"bbox"], *b = state[@"bbox"];
            double dw=[b[@"width"] doubleValue]-[base[@"width"] doubleValue], dh=[b[@"height"] doubleValue]-[base[@"height"] doubleValue];
            if (![state[@"mode"] isEqual:@"compact"] || ![state[@"hover"] isEqual:@"preview"] || ![state[@"input"] isEqual:@"native"] || dw<1 || dw>10 || dh<1 || dh>5.5) {
                [self finish:[@"Real native hover did not stay mildly enlarged for two seconds: " stringByAppendingString:JSONString(state)]]; return;
            }
            self.report[@"real_hover_held_two_seconds"] = @{ @"seconds":@(elapsed), @"width_growth":@(dw), @"height_growth":@(dh), @"state":state };
            [self snapshot:self.popupWeb name:@"hover-preview-marked.png" then:^{
                [self pointFor:@"[data-camera-wing],.dp-island-compact" then:^(NSPoint p) {
                    [self click:p web:self.popupWeb]; [self phase:3 label:@"点击半展开：查看完整消息"];
                    self.actionBusy=NO;
                }];
            }];
        }];
    } else if (self.phase == 3 && elapsed >= 1.5) {
        self.actionBusy=YES;
        [self js:self.popupWeb body:[self stateScript] then:^(NSDictionary *state) {
            if (![state[@"mode"] isEqual:@"expanded"]) { [self finish:[@"Native click did not expand: " stringByAppendingString:JSONString(state)]]; return; }
            self.report[@"expanded"] = state;
          [self verifyTextSafetyThen:^{
            [self snapshot:self.popupWeb name:@"expanded-marked.png" then:^{
                [self warp:NSMakePoint(5,self.mainWeb.bounds.size.height-5) web:self.mainWeb];
                [self phase:9 label:@"鼠标移出：保持展开，等待外部点击"];
                self.actionBusy=NO;
            }];
          }];
        }];
    } else if (self.phase == 9 && elapsed >= 1.0) {
        self.actionBusy=YES;
        [self js:self.popupWeb body:[self stateScript] then:^(NSDictionary *state) {
            if(![state[@"mode"] isEqual:@"expanded"]){[self finish:@"Mouse leave collapsed the expanded notification"];return;}
            self.report[@"mouse_leave_keeps_expanded"]=@YES;
            [self clickMainOutsidePopupThen:^{
                [self phase:4 label:@"不回应：点击外部，收回并保留未读"];
                self.actionBusy=NO;
            }];
        }];
    } else if (self.phase == 4 && elapsed >= .9) {
        self.actionBusy=YES;
        [self js:self.popupWeb body:[self stateScript] then:^(NSDictionary *state) {
            if (![state[@"mode"] isEqual:@"compact"] || !self.panel.visible) {
                NSUInteger count=self.frameStates.count;
                self.report[@"outside_failure_state"]=state;
                self.report[@"outside_failure_recent_frames"]=self.frameStates?[self.frameStates subarrayWithRange:NSMakeRange(count>12?count-12:0,MIN(count,(NSUInteger)12))]:@[];
                self.report[@"outside_failure_native"]=@{@"main_visible":@(self.mainWindow.visible),@"popup_visible":@(self.panel.visible),
                    @"main_frame":NSStringFromRect(self.mainWindow.frame),@"popup_frame":NSStringFromRect(self.panel.frame),
                    @"current_pointer":NSStringFromPoint(NSEvent.mouseLocation),@"current_window_server_hit":@([NSWindow windowNumberAtPoint:NSEvent.mouseLocation belowWindowWithWindowNumber:0]),
                    @"phase_elapsed_seconds":@(NSProcessInfo.processInfo.systemUptime-self.phaseAt)};
                [self finish:@"Outside click did not retain the compact notification"]; return;
            }
            if(self.mainWindow.visible){[self finish:@"Outside click did not hide the unfocused main window"];return;}
            self.report[@"main_outside_click_hides"]=@YES;
            [self checkUnread:@"outside_click_retains_unread" then:^{
                [self pointFor:@"[data-camera-wing],.dp-island-compact" then:^(NSPoint p) {
                    [self warp:p web:self.popupWeb]; [self phase:5 label:@"再次悬停：未读仍在，微鼓保持 2 秒"];
                    self.actionBusy=NO;
                }];
            }];
        }];
    } else if (self.phase == 5 && elapsed >= 2.2) {
        self.actionBusy=YES;
        [self checkUnread:@"second_hover_retains_unread" then:^{
            [self pointFor:@"[data-camera-wing],.dp-island-compact" then:^(NSPoint p) {
                NSDictionary *l=self.report[@"layout"];
                if([l[@"camera_width"] doubleValue]>0){p=NSMakePoint(260,[l[@"camera_top"] doubleValue]+[l[@"camera_height"] doubleValue]/2);self.report[@"camera_centre_native_click"]=@YES;}
                [self click:p web:self.popupWeb]; [self phase:6 label:@"再次点击中央：完整展开同一条消息"];
                self.actionBusy=NO;
            }];
        }];
    } else if (self.phase == 6 && elapsed >= 1.2) {
        self.actionBusy=YES;
        [self js:self.popupWeb body:[self stateScript] then:^(NSDictionary *state) {
            if (![state[@"mode"] isEqual:@"expanded"]) { [self finish:@"Second native click did not expand"]; return; }
            if(self.quitMode){
                [self phase:7 label:@"退出应用：等待顶部通知完整收回"];
                self.quitRequestedAt=NSProcessInfo.processInfo.systemUptime;
                self.actionBusy=NO;
                if([self.quitMode isEqual:@"native"])[NSApp terminate:nil];
                else [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('quit_app');return true;" then:^(__unused id value){}];
                return;
            }
            [self pointFor:@".dp-island-btn.ack" then:^(NSPoint p) {
                [self phase:7 label:@"点击知道啦：直接收回中央并彻底消失"];
                [self click:p web:self.popupWeb]; self.actionBusy=NO;
            }];
        }];
    } else if (self.phase == 7 && elapsed >= 1.0) {
        self.actionBusy=YES;
        [self js:self.mainWeb body:@"const p=await window.__TAURI_INTERNALS__.invoke('get_active_popup'),s=await window.__TAURI_INTERNALS__.invoke('get_app_state'),m=s.instant_pings.find(x=>x.content==='macOS 完整通知流程 💛');if(p||!m?.acknowledged_at_ms)throw Error('Native acknowledge did not persist and dismiss');return true;" then:^(id result) {
            if (self.panel.visible) { [self finish:@"Acknowledged panel remained visible"]; return; }
            self.report[@"acknowledged"] = result;
            [self phase:8 label:@"已处理：完全收起，不再出现半展开"];
            self.actionBusy=NO;
        }];
    } else if (self.phase == 8 && elapsed >= .8) self.recordDone=YES;
}
- (void)captureTick {
    if(self.quitReleased||self.captureBusy)return;
    if(self.quitCompletion){[self captureQuitFinal];return;}
    [self advanceFlow];
    [self findPanel];
    NSPoint p=NSMakePoint(-100,-100);
    if (self.popupWeb.window) {
        NSPoint w=[self.popupWeb.window convertPointFromScreen:NSEvent.mouseLocation];
        p=[self.popupWeb convertPoint:w fromView:nil];
        if (!self.popupWeb.flipped) p.y=self.popupWeb.bounds.size.height-p.y;
    }
    NSString *script=[NSString stringWithFormat:@"const cursorOverlay=document.getElementById('dp-flow-cursor');Object.assign(cursorOverlay.style,{left:'%gpx',top:'%gpx',display:%@});%@",p.x-NSCursor.arrowCursor.hotSpot.x,p.y-NSCursor.arrowCursor.hotSpot.y,(p.x>=0&&p.y>=0&&p.x<self.popupWeb.bounds.size.width&&p.y<self.popupWeb.bounds.size.height)?@"'block'":@"'none'",[self stateScript]];
    self.captureBusy=YES;
    NSInteger capturedPhase=self.phase;
    [self js:self.popupWeb body:script then:^(NSDictionary *state) {
        if ([state[@"compactOpacity"] doubleValue]>.00001 && (![state[@"mode"] isEqual:@"compact"] || [state[@"fullOpacity"] doubleValue]>.00001)) { [self finish:@"Mac compact and full content overlapped"]; return; }
        if([state[@"id"] length] && [state[@"bbox"] isKindOfClass:NSDictionary.class] && [state[@"shellOpacity"] doubleValue]<.999){[self finish:@"Black shell faded during its geometric transition"];return;}
        WKSnapshotConfiguration *configuration=[WKSnapshotConfiguration new]; configuration.afterScreenUpdates=YES;
        [self.popupWeb takeSnapshotWithConfiguration:configuration completionHandler:^(NSImage *image,NSError *error) {
            if (!image||error) { [self finish:error.description?:@"Empty flow frame"]; return; }
            CGImageRef cg=[image CGImageForProposedRect:NULL context:nil hints:nil];
            if (!cg) { [self finish:@"Flow frame has no CGImage"]; return; }
            [self.frames addObject:[[NSBitmapImageRep alloc] initWithCGImage:cg]];
            double elapsed=NSProcessInfo.processInfo.systemUptime-self.startedAt;
            [self.times addObject:@(elapsed)];
            NSMutableDictionary *sample=[state mutableCopy]; sample[@"t"]=@(elapsed); sample[@"phase"]=@(capturedPhase);sample[@"panel_visible"]=@(self.panel.visible);sample[@"native_model_alpha"]=@(self.panel.alphaValue);sample[@"native_occlusion_state"]=@(self.panel.occlusionState);
            [self.frameStates addObject:sample];
            self.captureBusy=NO;
            if(self.quitCompletion){[self captureQuitFinal];return;}
            if (self.recordDone) { [self encodeFlow]; return; }
            if (elapsed>35) { [self finish:@"Flow recording exceeded 35 seconds"]; return; }
            double delay=MAX(0,self.frames.count/30.0-elapsed);
            [self after:delay then:^{[self captureTick];}];
        }];
    }];
}
- (NSUInteger)magentaRun:(CGImageRef)image {
    size_t width=CGImageGetWidth(image),height=CGImageGetHeight(image);
    unsigned char *bytes=calloc(width*height,4);
    CGColorSpaceRef color=CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef context=CGBitmapContextCreate(bytes,width,height,8,width*4,color,kCGImageAlphaPremultipliedLast|kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(color);
    if (!context) { free(bytes); return 0; }
    CGContextDrawImage(context,CGRectMake(0,0,width,height),image);
    NSUInteger longest=0;
    for(size_t y=0;y<height;y++) { NSUInteger run=0; for(size_t x=0;x<width;x++) {
        unsigned char *p=bytes+(y*width+x)*4;
        BOOL purple=p[0]>16&&p[2]>16&&p[1]<MIN(p[0],p[2])*.2&&p[0]<p[2]*2&&p[2]<p[0]*2;
        run=purple?run+1:0; longest=MAX(longest,run);
    }}
    CGContextRelease(context);free(bytes);return longest;
}
- (void)encodeFlow {
    NSURL *url=[NSURL fileURLWithPath:[self.directory stringByAppendingPathComponent:@"full-flow.gif"]];
    CGImageDestinationRef destination=CGImageDestinationCreateWithURL((__bridge CFURLRef)url,CFSTR("com.compuserve.gif"),self.frames.count,NULL);
    if(!destination){[self finish:@"Cannot create flow GIF"];return;}
    CGImageDestinationSetProperties(destination,(__bridge CFDictionaryRef)@{(__bridge NSString*)kCGImagePropertyGIFDictionary:@{(__bridge NSString*)kCGImagePropertyGIFLoopCount:@0}});
    double captured=0;NSInteger centiseconds=0;
    for(NSUInteger i=0;i<self.frames.count;i++) {
        CGImageRef frame=self.frames[i].CGImage;
        NSUInteger run=[self magentaRun:frame];self.maxMagentaRun=MAX(self.maxMagentaRun,run);
        if(run>CGImageGetWidth(frame)*180/520) {
            [[self.frames[i] representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:[self.directory stringByAppendingPathComponent:@"magenta-diagnostic.png"] atomically:YES];
            CFRelease(destination);[self finish:@"A long magenta line remains in a recorded frame"];return;
        }
        captured+=i+1<self.times.count?self.times[i+1].doubleValue-self.times[i].doubleValue:.25;
        NSInteger frameCs=MAX(2,(NSInteger)llround(captured*100)-centiseconds);centiseconds+=frameCs;
        double delay=(frameCs+.0001)/100.0;
        CGImageDestinationAddImage(destination,frame,(__bridge CFDictionaryRef)@{(__bridge NSString*)kCGImagePropertyGIFDictionary:@{(__bridge NSString*)kCGImagePropertyGIFDelayTime:@(delay),(__bridge NSString*)kCGImagePropertyGIFUnclampedDelayTime:@(delay)}});
    }
    BOOL written=CGImageDestinationFinalize(destination);CFRelease(destination);
    if(!written){[self finish:@"Cannot finalize flow GIF"];return;}
    CGImageSourceRef source=CGImageSourceCreateWithURL((__bridge CFURLRef)url,NULL);
    if(!source||CGImageSourceGetCount(source)!=self.frames.count){if(source)CFRelease(source);[self finish:@"Flow GIF frame count did not decode"];return;}
    double duration=0;
    for(NSUInteger i=0;i<self.frames.count;i++){
        NSDictionary *p=CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source,i,NULL));NSDictionary *g=p[(__bridge NSString*)kCGImagePropertyGIFDictionary];
        duration+=[g[(__bridge NSString*)kCGImagePropertyGIFUnclampedDelayTime]?:g[(__bridge NSString*)kCGImagePropertyGIFDelayTime] doubleValue];
    }
    CFRelease(source);
    double span=self.times.lastObject.doubleValue-self.times.firstObject.doubleValue;
    self.report[@"flow_motion"]=@{@"file":@"full-flow.gif",@"frames":@(self.frames.count),@"duration_seconds":@(duration),@"capture_fps":@((self.frames.count-1)/MAX(.001,span)),@"max_magenta_run_pixels":@(self.maxMagentaRun),@"input":@"Real CGWarp cursor position -> NSEvent.mouseLocation -> native pointer callback -> SVG hit test; clicks use AppKit responder events"};
    [JSONString(self.frameStates) writeToFile:[self.directory stringByAppendingPathComponent:@"flow-frames.json"] atomically:YES encoding:NSUTF8StringEncoding error:nil];
    [self encodeVideoThen:^{self.frames=nil;[self testSnooze];}];
}
// Keep a full-colour review next to the palette-limited GIF. Only this test WK canvas is encoded.
- (void)encodeVideoThen:(void (^)(void))next {
    NSArray<NSBitmapImageRep *> *frames=[self.frames copy];NSArray<NSNumber *> *times=[self.times copy];
    NSURL *url=[NSURL fileURLWithPath:[self.directory stringByAppendingPathComponent:@"full-flow.mp4"]];
    [NSFileManager.defaultManager removeItemAtURL:url error:nil];
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0),^{@autoreleasepool{
        NSError *error;AVAssetWriter *writer=[[AVAssetWriter alloc]initWithURL:url fileType:AVFileTypeMPEG4 error:&error];
        size_t width=CGImageGetWidth(frames[0].CGImage),height=CGImageGetHeight(frames[0].CGImage);
        NSDictionary *settings=@{AVVideoCodecKey:AVVideoCodecTypeH264,AVVideoWidthKey:@(width),AVVideoHeightKey:@(height),AVVideoCompressionPropertiesKey:@{AVVideoAverageBitRateKey:@12000000,AVVideoExpectedSourceFrameRateKey:@20}};
        AVAssetWriterInput *input=[AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:settings];
        AVAssetWriterInputPixelBufferAdaptor *adaptor=[AVAssetWriterInputPixelBufferAdaptor assetWriterInputPixelBufferAdaptorWithAssetWriterInput:input sourcePixelBufferAttributes:@{(id)kCVPixelBufferPixelFormatTypeKey:@(kCVPixelFormatType_32BGRA),(id)kCVPixelBufferWidthKey:@(width),(id)kCVPixelBufferHeightKey:@(height),(id)kCVPixelBufferCGImageCompatibilityKey:@YES,(id)kCVPixelBufferCGBitmapContextCompatibilityKey:@YES}];
        [writer addInput:input];[writer startWriting];[writer startSessionAtSourceTime:kCMTimeZero];
        BOOL good=writer.status==AVAssetWriterStatusWriting;
        for(NSUInteger i=0;good&&i<frames.count;i++){@autoreleasepool{
            NSDate *deadline=[NSDate dateWithTimeIntervalSinceNow:5];
            while(!input.readyForMoreMediaData&&writer.status==AVAssetWriterStatusWriting&&deadline.timeIntervalSinceNow>0)[NSThread sleepForTimeInterval:.002];
            if(!input.readyForMoreMediaData){good=NO;break;}
            CVPixelBufferRef buffer=NULL;CVReturn status=CVPixelBufferPoolCreatePixelBuffer(NULL,adaptor.pixelBufferPool,&buffer);
            if(status!=kCVReturnSuccess){good=NO;break;}
            CVPixelBufferLockBaseAddress(buffer,0);CGColorSpaceRef color=CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
            CGContextRef c=CGBitmapContextCreate(CVPixelBufferGetBaseAddress(buffer),width,height,8,CVPixelBufferGetBytesPerRow(buffer),color,kCGImageAlphaNoneSkipFirst|kCGBitmapByteOrder32Little);CGColorSpaceRelease(color);
            CGContextDrawImage(c,CGRectMake(0,0,width,height),frames[i].CGImage);CGContextRelease(c);CVPixelBufferUnlockBaseAddress(buffer,0);
            good=[adaptor appendPixelBuffer:buffer withPresentationTime:CMTimeMakeWithSeconds(times[i].doubleValue-times[0].doubleValue,60000)];CVPixelBufferRelease(buffer);
        }}
        [input markAsFinished];
        if(!good){[writer cancelWriting];dispatch_async(dispatch_get_main_queue(),^{[self finish:@"Full-colour recording encoding failed"];});return;}
        [writer finishWritingWithCompletionHandler:^{dispatch_async(dispatch_get_main_queue(),^{
            if(writer.status!=AVAssetWriterStatusCompleted){[self finish:writer.error.description?:@"Cannot finish full-colour recording"];return;}
            self.report[@"full_colour_recording"]=@{@"file":@"full-flow.mp4",@"frames":@(frames.count),@"opaque_background":@YES,@"bitrate":@12000000};next();
        });}];
    }});
}
- (void)testSnooze {
    [self beginAuxiliary:@"snooze" phase:10];
    [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:true}});return await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'直接延迟收起测试',target_contact_id:'self'}});" then:^(__unused id value){
        self.actionBusy=NO;self.auxiliaryAt=NSProcessInfo.processInfo.systemUptime;
    }];
}
- (void)beginAuxiliary:(NSString *)name phase:(NSInteger)phase {
    self.auxiliaryName=name;self.auxiliaryStep=0;self.phase=phase;
    self.startedAt=NSProcessInfo.processInfo.systemUptime;self.auxiliaryAt=self.startedAt;
    self.frames=[NSMutableArray new];self.times=[NSMutableArray new];self.frameStates=[NSMutableArray new];
    self.recordDone=NO;self.actionBusy=YES;
    [self captureAuxiliaryTick];
}
- (void)testReplacement {
    [self warp:NSMakePoint(5,self.mainWeb.bounds.size.height-5) web:self.mainWeb];
    [self beginAuxiliary:@"replacement" phase:20];
    [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:false}});return await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'顺序切换旧消息-A',target_contact_id:'self'}});" then:^(__unused id value){
        self.actionBusy=NO;self.auxiliaryAt=NSProcessInfo.processInfo.systemUptime;
    }];
}
- (void)advanceAuxiliary {
    if(self.actionBusy||self.recordDone)return;
    double age=NSProcessInfo.processInfo.systemUptime-self.auxiliaryAt;
    if([self.auxiliaryName isEqual:@"snooze"]&&self.auxiliaryStep==0&&age>=1){
        self.actionBusy=YES;
        [self js:self.popupWeb body:[self stateScript] then:^(NSDictionary *state){
            if(![state[@"mode"] isEqual:@"expanded"]){
                if(age<4){self.actionBusy=NO;return;}
                self.report[@"snooze_wait_last_state"]=state;
                [self finish:@"Snooze fixture never expanded"];
                return;
            }
            [self pointFor:@".dp-island-btn.snooze:not(.snooze-more)" then:^(NSPoint p){
                self.phase=11;self.auxiliaryStep=1;self.auxiliaryAt=NSProcessInfo.processInfo.systemUptime;
                [self click:p web:self.popupWeb];self.actionBusy=NO;
            }];
        }];
    }else if([self.auxiliaryName isEqual:@"snooze"]&&self.auxiliaryStep==1&&age>=1){
        self.actionBusy=YES;
        [self js:self.mainWeb body:@"const s=await window.__TAURI_INTERNALS__.invoke('get_app_state'),m=s.instant_pings.find(x=>x.content==='直接延迟收起测试');if(!m||m.snoozed_until_ms<=Date.now())throw Error('Native snooze did not persist');return true;" then:^(id result){
            if(self.panel.visible){[self finish:@"Snoozed panel remained visible"];return;}
            self.report[@"snoozed_directly_without_compact"]=result;self.recordDone=YES;
        }];
    }else if([self.auxiliaryName isEqual:@"replacement"]&&self.auxiliaryStep==0&&age>=1){
        self.actionBusy=YES;
        [self js:self.popupWeb body:[self stateScript] then:^(NSDictionary *state){
            if(![state[@"mode"] isEqual:@"compact"]){[self finish:@"Replacement fixture never settled to compact"];return;}
            self.replacementFirstID=state[@"id"];self.phase=21;self.auxiliaryStep=1;
            self.auxiliaryAt=NSProcessInfo.processInfo.systemUptime;
            [self js:self.mainWeb body:@"return await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'顺序切换新消息-B',target_contact_id:'self'}});" then:^(__unused id value){self.actionBusy=NO;}];
        }];
    }else if([self.auxiliaryName isEqual:@"replacement"]&&self.auxiliaryStep==1&&age>=1.8){
        self.actionBusy=YES;
        [self js:self.popupWeb body:@"const s=await window.__TAURI_INTERNALS__.invoke('get_app_state'),p=await window.__TAURI_INTERNALS__.invoke('get_active_popup'),a=s.instant_pings.find(x=>x.content==='顺序切换旧消息-A'),b=s.instant_pings.find(x=>x.content==='顺序切换新消息-B'),stage=document.querySelector('.dp-island-stage');if(!a||!b||a.acknowledged_at_ms||b.acknowledged_at_ms||a.snoozed_until_ms||b.snoozed_until_ms||p?.id!==b.id||stage.dataset.notificationId!==b.id||stage.dataset.mode!=='compact')throw Error('Compact replacement lost unread identity/order');return {old_id:a.id,new_id:b.id,both_unread:true};" then:^(NSDictionary *result){
            self.report[@"compact_replacement"]=result;self.replacementSecondID=result[@"new_id"];self.recordDone=YES;
        }];
    }
}
- (void)captureAuxiliaryTick {
    [self advanceAuxiliary];[self findPanel];
    NSInteger phase=self.phase;
    [self js:self.popupWeb body:[self stateScript] then:^(NSDictionary *state){
        if([state[@"mode"] isEqual:@"closing"]&&[state[@"compactOpacity"] doubleValue]>.01){[self finish:@"Auxiliary dismissal resurrected compact labels"];return;}
        WKSnapshotConfiguration *configuration=[WKSnapshotConfiguration new];configuration.afterScreenUpdates=YES;
        [self.popupWeb takeSnapshotWithConfiguration:configuration completionHandler:^(NSImage *image,NSError *error){
            if(!image||error){[self finish:error.description?:@"Auxiliary WK frame missing"];return;}
            CGImageRef cg=[image CGImageForProposedRect:NULL context:nil hints:nil];if(!cg){[self finish:@"Auxiliary CGImage missing"];return;}
            double elapsed=NSProcessInfo.processInfo.systemUptime-self.startedAt;
            [self.frames addObject:[[NSBitmapImageRep alloc]initWithCGImage:cg]];[self.times addObject:@(elapsed)];
            NSMutableDictionary *sample=[state mutableCopy];sample[@"t"]=@(elapsed);sample[@"phase"]=@(phase);sample[@"panel_visible"]=@(self.panel.visible);[self.frameStates addObject:sample];
            if(self.recordDone){[self finishAuxiliary];return;}
            if(elapsed>10){[self finish:@"Auxiliary motion recording exceeded ten seconds"];return;}
            [self after:MAX(0,self.frames.count/30.0-elapsed) then:^{[self captureAuxiliaryTick];}];
        }];
    }];
}
- (void)finishAuxiliary {
    NSString *name=self.auxiliaryName;
    double duration=0;
    if(!WriteDiagnosticGIF(self.frames,self.times,[self.directory stringByAppendingPathComponent:[name stringByAppendingString:@"-flow.gif"]],&duration)){
        [self finish:@"Cannot encode auxiliary motion GIF"];return;
    }
    [JSONString(self.frameStates)writeToFile:[self.directory stringByAppendingPathComponent:[name stringByAppendingString:@"-frames.json"]] atomically:YES encoding:NSUTF8StringEncoding error:nil];
    self.report[[name stringByAppendingString:@"_motion"]]=@{@"frames":@(self.frames.count),@"duration_seconds":@(duration)};
    self.frames=nil;self.auxiliaryName=nil;
    if([name isEqual:@"snooze"]){[self testReplacement];return;}
    [self js:self.mainWeb body:@"for(let i=0;i<3;i++){const p=await window.__TAURI_INTERNALS__.invoke('get_active_popup');if(!p)break;await window.__TAURI_INTERNALS__.invoke('acknowledge_popup',{expected:{id:p.id,occurrence_key:p.occurrence_key}})}return true;" then:^(__unused id value){
        [self after:.8 then:^{[self testSnoozeMenu];}];
    }];
}
- (void)testSnoozeMenu {
    self.menuHoverSamples=[NSMutableArray new];
    self.menuKeyWindow=NSApp.keyWindow;
    self.menuFrontmostPID=NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    self.report[@"native_snooze_menu_focus_baseline"]=@{
        @"key_window":@(self.menuKeyWindow.windowNumber),
        @"frontmost_pid":@(self.menuFrontmostPID),
        @"app_active":@(NSApp.active)
    };
    [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{auto_expand_popup:true,dnd_enabled:false}});await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'native稍后菜单悬停验证',target_contact_id:'self'}});return await window.__TAURI_INTERNALS__.invoke('popup_layout');" then:^(id layout){
        if(!self.report[@"layout"])self.report[@"layout"]=layout;
        [self after:1 then:^{
            [self findPanel];
            if(!self.panel.visible||self.panel.keyWindow){[self finish:@"Snooze menu fixture activated or hid the notification panel"];return;}
            [self js:self.popupWeb body:@"const p=await window.__TAURI_INTERNALS__.invoke('get_active_popup'),s=document.querySelector('.dp-island-stage');if(!p||s?.dataset.mode!=='expanded')throw Error('Snooze menu fixture did not expand');return p.id;" then:^(NSString *messageID){
                self.menuMessageID=messageID;
                [self pointFor:@".snooze-more" then:^(NSPoint point){
                    [self click:point web:self.popupWeb];
                    [self after:.35 then:^{[self checkSnoozeMenuHover:0];}];
                }];
            }];
        }];
    }];
}
- (void)checkSnoozeMenuHover:(NSInteger)index {
    if(index==5){
        // Leave the complete window, preserving the menu and unread message.
        [self warp:NSMakePoint(-20,self.popupWeb.bounds.size.height+20) web:self.popupWeb];
        [self after:.25 then:^{[self verifySnoozeMenuHover:-1 then:^{[self clickSnoozeMenuOption];}];}];
        return;
    }
    NSString *selector=[NSString stringWithFormat:@".dp-island-menu [role=menuitem]:nth-of-type(%ld)",(long)index+1];
    [self pointFor:selector then:^(NSPoint point){
        [self warp:point web:self.popupWeb];
        [self after:.25 then:^{[self verifySnoozeMenuHover:index then:^{[self checkSnoozeMenuHover:index+1];}];}];
    }];
}
- (void)verifySnoozeMenuHover:(NSInteger)expected then:(void (^)(void))next {
    NSString *script=[NSString stringWithFormat:@"const expected=%ld,stage=document.querySelector('.dp-island-stage'),menu=document.querySelector('.dp-island-menu'),rows=[...(menu?.querySelectorAll('[role=menuitem]')||[])];if(rows.length!==5||menu.classList.contains('is-closing')||menu.dataset.nativeHoverAuthority!=='true')throw Error('Snooze menu rows/native authority missing or closing');const alpha=color=>{if(color==='transparent')return 0;const n=color.match(/[\\d.]+/g)?.map(Number)||[];return color.startsWith('rgba')?n[3]:color.startsWith('rgb')?1:NaN};const states=rows.map((row,index)=>{const bg=getComputedStyle(row).backgroundColor;return {index,nativeHovered:row.dataset.nativeHovered==='true',background:bg,alpha:alpha(bg)}}),marked=states.filter(x=>x.nativeHovered),painted=states.filter(x=>x.alpha>0.001);if(states.some(x=>!Number.isFinite(x.alpha)))throw Error('Cannot parse row background');if(expected<0){if(marked.length||painted.length)throw Error('Native menu hover remained after leave: '+JSON.stringify(states))}else if(marked.length!==1||marked[0].index!==expected||painted.length!==1||painted[0].index!==expected)throw Error('Native pointer did not exclusively highlight row '+expected+': '+JSON.stringify(states));if(stage?.dataset.mode!=='expanded')throw Error('Menu hover collapsed the notification');return {id:stage.dataset.notificationId,expected,states,input:stage.dataset.hoverInput,nativeHoverAuthority:menu.dataset.nativeHoverAuthority};",(long)expected];
    [self js:self.popupWeb body:script then:^(NSDictionary *result){
        NSInteger nativeHit=[NSWindow windowNumberAtPoint:NSEvent.mouseLocation belowWindowWithWindowNumber:0];
        NSWindow *keyWindow=NSApp.keyWindow;
        pid_t frontmostPID=NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        NSMutableDictionary *sample=[result mutableCopy];
        sample[@"expected_message_id"]=self.menuMessageID;
        sample[@"key_window"]=@(keyWindow.windowNumber);
        sample[@"frontmost_pid"]=@(frontmostPID);
        sample[@"app_active"]=@(NSApp.active);
        sample[@"panel_is_key"]=@(self.panel.keyWindow);
        sample[@"window_server_hit"]=@(nativeHit);
        sample[@"panel_window"]=@(self.panel.windowNumber);
        sample[@"ignores_mouse_events"]=@(self.panel.ignoresMouseEvents);
        [self.menuHoverSamples addObject:sample];
        if((expected>=0&&(self.panel.ignoresMouseEvents||nativeHit!=self.panel.windowNumber))
            ||(expected<0&&!self.panel.ignoresMouseEvents)){
            self.report[@"native_snooze_menu_failure_samples"]=self.menuHoverSamples;
            [self finish:@"Menu native input union did not capture hovered row or release after leaving"];return;
        }
        NSString *failure=nil;
        if(![result[@"id"]isEqual:self.menuMessageID]||![result[@"input"]isEqual:@"native"]){
            failure=@"Menu native hover changed notification identity or input authority";
        }else if(self.panel.keyWindow||keyWindow!=self.menuKeyWindow||frontmostPID!=self.menuFrontmostPID){
            failure=@"Pointer-opened snooze menu changed keyboard or application focus";
        }
        if(failure){
            self.report[@"native_snooze_menu_failure_samples"]=self.menuHoverSamples;
            [self finish:failure];return;
        }
        next();
    }];
}
- (void)clickSnoozeMenuOption {
    // The last row extends below the black shell, proving the native menu union
    // accepts its click rather than accidentally relying on the shell region.
    [self pointFor:@".dp-island-menu [role=menuitem]:nth-of-type(5)" then:^(NSPoint point){
        [self warp:point web:self.popupWeb];
        [self after:.25 then:^{
        if(self.panel.ignoresMouseEvents||[NSWindow windowNumberAtPoint:NSEvent.mouseLocation belowWindowWithWindowNumber:0]!=self.panel.windowNumber){[self finish:@"Snooze option outside the shell did not receive native input"];return;}
        NSTimeInterval clickedAt=NSDate.date.timeIntervalSince1970*1000;
        [self click:point web:self.popupWeb];
        [self after:1 then:^{
            NSString *script=[NSString stringWithFormat:@"const id=(%@)[0],clickedAt=%0.3f,s=await window.__TAURI_INTERNALS__.invoke('get_app_state'),p=await window.__TAURI_INTERNALS__.invoke('get_active_popup'),m=s.instant_pings.find(x=>x.id===id);if(!m||m.acknowledged_at_ms||p||!m.snoozed_until_ms)throw Error('Menu click did not snooze the same unread message');const delay=m.snoozed_until_ms-clickedAt;if(delay<120*60000-1000||delay>120*60000+5000)throw Error('Menu click did not select 120 minutes: '+delay);return {id:m.id,minutes:120,delay_ms:delay,unacknowledged:true};",JSONString(@[self.menuMessageID]),clickedAt];
            [self js:self.mainWeb body:script then:^(NSDictionary *result){
                if(self.panel.visible||self.panel.keyWindow||NSApp.keyWindow!=self.menuKeyWindow
                    ||NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier!=self.menuFrontmostPID){[self finish:@"Menu snooze retained the panel or changed application focus"];return;}
                self.report[@"native_snooze_menu_hover"]=@{@"samples":self.menuHoverSamples,@"selection":result,@"focus_preserved":@YES,@"input":@"CGWarp real system pointer -> native pointer callback, no DOM hover events; AppKit click for selection"};
                if(NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_MENU"])[self finish:nil];
                else if([self.report[@"layout"][@"shape"]isEqual:@"notch"])[self testSharing];else[self finish:nil];
            }];
        }];
        }];
    }];
}
- (void)testSharing {
    if (dp_popup_privacy_state() != 0) { [self finish:@"The real desktop already has display privacy active; cannot isolate the local-capture case"]; return; }
    [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{hide_popup_when_screen_sharing:true,auto_expand_popup:true}});const s=await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:'共享期间保留未读验证',target_contact_id:'self'}});return true;" then:^(__unused id value){
        [self after:.8 then:^{[self findPanel];
            [self js:self.popupWeb body:@"const p=await window.__TAURI_INTERNALS__.invoke('get_active_popup');return p.id;" then:^(NSString *messageID){self.privacyMessageID=messageID;
                [self startOwnCapture];
            }];
        }];
    }];
}
- (void)startOwnCapture {
    if(@available(macOS 14.4,*)){
        self.privacyWindow=[[NSWindow alloc]initWithContentRect:NSMakeRect(100,100,128,64) styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        self.privacyWindow.backgroundColor=NSColor.systemBlueColor;[self.privacyWindow orderFrontRegardless];
        [SCShareableContent getCurrentProcessShareableContentWithCompletionHandler:^(SCShareableContent *content,NSError *error){dispatch_async(dispatch_get_main_queue(),^{
            if(error){[self finish:error.description];return;}
            SCWindow *own;for(SCWindow *w in content.windows)if(w.windowID==(CGWindowID)self.privacyWindow.windowNumber){own=w;break;}
            if(!own){[self finish:@"Own test capture window missing"];return;}
            SCStreamConfiguration *config=[SCStreamConfiguration new];config.width=128;config.height=64;config.minimumFrameInterval=CMTimeMake(1,10);config.showsCursor=NO;
            self.privacyStream=[[SCStream alloc]initWithFilter:[[SCContentFilter alloc]initWithDesktopIndependentWindow:own] configuration:config delegate:nil];self.privacySink=[DPDiscardCapture new];
            NSError *e;[self.privacyStream addStreamOutput:self.privacySink type:SCStreamOutputTypeScreen sampleHandlerQueue:dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0) error:&e];
            if(e){[self finish:e.description];return;}
            [self.privacyStream startCaptureWithCompletionHandler:^(NSError *e){dispatch_async(dispatch_get_main_queue(),^{if(e){[self finish:e.description];return;}[self after:1.3 then:^{[self checkSharing];}];});}];
        });}];
    } else {[self finish:@"Current-process capture validation requires macOS 14.4"];}
}
- (void)verifyPrivacyMessageVisible:(BOOL)visible then:(void (^)(void))next {
    NSString *body = [NSString stringWithFormat:
        @"const id=(%@)[0],invoke=window.__TAURI_INTERNALS__.invoke;"
        "const state=await invoke('get_app_state'),active=await invoke('get_active_popup');"
        "const message=state.instant_pings.find(m=>m.id===id);"
        "if(!message||message.acknowledged_at_ms||message.snoozed_until_ms)throw Error('Unread notification changed');"
        "return {active:active?.id??null};", JSONString(@[self.privacyMessageID])];
    [self js:self.mainWeb body:body then:^(NSDictionary *result) {
        if (self.panel.visible != visible || ![result[@"active"] isEqual:(visible ? self.privacyMessageID : NSNull.null)]) {
            [self finish:[NSString stringWithFormat:@"Unexpected privacy state, expected visible=%d, panel=%d, active=%@",
                visible, self.panel.visible, result[@"active"]]];
            return;
        }
        next();
    }];
}

- (void)checkSharing {
    if (!self.privacySink.frames || dp_popup_privacy_state() != 0) {
        [self finish:@"Own-window recording produced no frames or was classified as a remote viewer"]; return;
    }
    [self verifyPrivacyMessageVisible:YES then:^{
        self.report[@"local_capture_keeps_same_popup"] = @{@"frames": @(self.privacySink.frames), @"unread": @YES};
        [self.privacyStream stopCaptureWithCompletionHandler:^(NSError *error) {
            dispatch_async(dispatch_get_main_queue(), ^{
                [self.privacyWindow orderOut:nil];
                if (error) { [self finish:error.description]; return; }
                self.report[@"injected_display_transitions"] = [NSMutableArray array];
                [self runPrivacyStep:0];
            });
        }];
    }];
}

- (void)runPrivacyStep:(NSUInteger)index {
    // Isolated host flags: bit 0 mirrored, bit 1 connected remote viewer.
    // The final step restores real system queries. No monitor mode is changed.
    static const struct { const char *name; int flags; BOOL remotePref, dnd, visible; } steps[] = {
        {"remote-preference-off", 2, NO, NO, YES},
        {"mirrored-during-open-preference-off", 3, NO, NO, NO},
        {"mirror-only-preference-off", 1, NO, NO, NO},
        {"mirror-ended-restores-same-unread", 0, NO, NO, YES},
        {"remote-preference-on", 2, YES, NO, NO},
        {"mirror-and-remote", 3, YES, NO, NO},
        {"mirror-ended-remote-still-active", 2, YES, NO, NO},
        {"mirror-and-dnd", 1, YES, YES, NO},
        {"mirror-ended-dnd-still-active", 0, YES, YES, NO},
        {"all-clear-restores-same-unread", -1, YES, NO, YES},
    };
    if (index == sizeof(steps) / sizeof(steps[0])) {
        [self js:self.mainWeb body:@"return await window.__TAURI_INTERNALS__.invoke('acknowledge_popup');"
            then:^(__unused id result) { [self after:.5 then:^{ [self testIpcBurstIfRequested]; }]; }];
        return;
    }
    NSString *patch = [NSString stringWithFormat:
        @"return await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{hide_popup_when_screen_sharing:%@,dnd_enabled:%@}});",
        steps[index].remotePref ? @"true" : @"false", steps[index].dnd ? @"true" : @"false"];
    [self js:self.mainWeb body:patch then:^(__unused id result) {
        BOOL visibleBefore = self.panel.visible;
        dp_test_popup_privacy(steps[index].flags);
        if (visibleBefore && (steps[index].flags & 1) && steps[index].flags >= 0 && self.panel.visible) {
            [self finish:@"A visible panel survived the native mirror change callback"]; return;
        }
        [self after:.7 then:^{
            [self verifyPrivacyMessageVisible:steps[index].visible then:^{
                [self.report[@"injected_display_transitions"] addObject:
                    @{@"case": @(steps[index].name), @"visible": @(steps[index].visible), @"unread": @YES}];
                [self runPrivacyStep:index + 1];
            }];
        }];
    }];
}
- (NSArray<NSDictionary *> *)burstWindowInventory {
    NSMutableArray *windows=[NSMutableArray new];
    for(NSWindow *window in NSApp.windows){
        [windows addObject:@{@"class":NSStringFromClass(window.class),@"number":@(window.windowNumber),
            @"visible":@(window.visible),@"key":@(window.keyWindow),@"ignores_mouse_events":@(window.ignoresMouseEvents)}];
    }
    return windows;
}

- (void)sampleIpcBurstAfterDrain:(NSTimeInterval)drainedAt then:(void (^)(NSDictionary *))next {
    [self findPanel];
    NSMutableDictionary *sample=[@{
        @"seconds_after_drain":@(NSProcessInfo.processInfo.systemUptime-drainedAt),
        @"panel_visible":@(self.panel.visible),@"panel_number":@(self.panel.windowNumber),
        @"panel_ignores_mouse_events":@(self.panel.ignoresMouseEvents),
        @"windows":[self burstWindowInventory],
        @"last_animation_completion":self.motionCompletions.lastObject?:NSNull.null,
    } mutableCopy];
    NSString *script=[NSString stringWithFormat:@"const dom=(()=>{%@})();"
        "const active=await window.__TAURI_INTERNALS__.invoke('get_active_popup');"
        "return {dom,active_id:active?.id??null,stage:!!document.querySelector('.dp-island-stage')};",
        [self stateScript]];
    [self js:self.popupWeb body:script then:^(NSDictionary *state){
        [sample addEntriesFromDictionary:state];
        next(sample);
    }];
}

- (void)testIpcBurstIfRequested {
    if(!NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_STRESS"]){[self finish:nil];return;}
    NSArray *windowsBefore=[self burstWindowInventory];
    NSTimeInterval start=NSProcessInfo.processInfo.systemUptime;
    [self js:self.mainWeb body:@"await window.__TAURI_INTERNALS__.invoke('patch_preferences',{patch:{dnd_enabled:false,auto_expand_popup:true,hide_popup_when_screen_sharing:false}});const prefix='IPC压力-'+Date.now()+'-',seen=new Set();for(let round=0;round<4;round++){for(let i=0;i<32;i++)await window.__TAURI_INTERNALS__.invoke('send_instant_ping',{input:{content:prefix+(round*32+i),target_contact_id:'self'}});for(let i=0;i<40;i++){const p=await window.__TAURI_INTERNALS__.invoke('get_active_popup');if(!p)break;if(seen.has(p.id))throw Error('Repeated active notification in burst drain');seen.add(p.id);await window.__TAURI_INTERNALS__.invoke('acknowledge_popup',{expected:{id:p.id,occurrence_key:p.occurrence_key}});}}const s=await window.__TAURI_INTERNALS__.invoke('get_app_state'),m=s.instant_pings.filter(p=>p.content.startsWith(prefix));if(m.length!==128||m.some(p=>!p.acknowledged_at_ms)||await window.__TAURI_INTERNALS__.invoke('get_active_popup'))throw Error('Burst lost, duplicated or failed to acknowledge a message');return {sent:m.length,acknowledged:seen.size};" then:^(NSDictionary *result){
        NSTimeInterval drainedAt=NSProcessInfo.processInfo.systemUptime;
        [self after:1 then:^{[self sampleIpcBurstAfterDrain:drainedAt then:^(NSDictionary *sample){
            NSUInteger windowsAfter=[sample[@"windows"] count];
            BOOL visible=[sample[@"panel_visible"] boolValue];
            NSMutableDictionary *evidence=[@{
                @"sent":result[@"sent"],@"acknowledged":result[@"acknowledged"],
                @"seconds":@(NSProcessInfo.processInfo.systemUptime-start),
                @"drain_seconds":@(drainedAt-start),
                @"windows_before":@(windowsBefore.count),@"windows_after":@(windowsAfter),
                @"native_panel_hidden":@(!visible),@"initial_windows":windowsBefore,@"sample_after_one_second":sample,
            } mutableCopy];
            self.report[@"ipc_burst"]=evidence;
            if(!visible&&windowsAfter<=windowsBefore.count+1){[self finish:nil];return;}
            NSString *failure=visible?@"Burst left a visible popup after one second":@"Burst accumulated native windows";
            double remaining=MAX(0,2.25-(NSProcessInfo.processInfo.systemUptime-drainedAt));
            [self after:remaining then:^{[self sampleIpcBurstAfterDrain:drainedAt then:^(NSDictionary *later){
                evidence[@"sample_after_host_fallback"]=later;
                [self finish:failure];
            }];}];
        }];}];
    }];
}

@end

void dp_start_development_smoke(const char *path) {
    static DPHostSmoke *runner;
    runner=[DPHostSmoke new];runner.directory=[NSString stringWithUTF8String:path];runner.report=[NSMutableDictionary new];
    runner.quitMode=NSProcessInfo.processInfo.environment[@"DEARPING_AUDIT_QUIT"];
    if(runner.quitMode)atexit_b(^{[runner writeQuitArtifacts];});
    [NSFileManager.defaultManager createDirectoryAtPath:runner.directory withIntermediateDirectories:YES attributes:nil error:nil];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW,2*NSEC_PER_SEC),dispatch_get_main_queue(),^{[runner start];});
}
