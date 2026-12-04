// Debug-only, passive tracing for a physical wallpaper-click reproduction.
// Never changes notification data and never polls/snapshots the WebView.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#include <signal.h>

@interface DPDesktopTrace : NSObject <WKScriptMessageHandler>
@property NSString *directory;
@property WKWebView *web;
@property NSWindow *panel;
@property NSMutableArray *rows;
@property NSMutableArray *observers;
@property id local;
@property id global;
@property NSTimer *timer;
@property dispatch_source_t signalSource;
@property BOOL stopped;
@end
static DPDesktopTrace *DesktopTrace;

static WKWebView *FindTraceWeb(NSView *view) {
    if ([view isKindOfClass:WKWebView.class]) return (WKWebView *)view;
    for (NSView *child in view.subviews) { WKWebView *web=FindTraceWeb(child);if(web)return web; }
    return nil;
}

@implementation DPDesktopTrace
- (void)record:(NSString *)event data:(id)data {
    if(self.stopped)return;
    if(self.rows.count>18000)[self.rows removeObjectsInRange:NSMakeRange(0,3000)];
    [self.rows addObject:@{@"event":event,@"native_uptime":@(NSProcessInfo.processInfo.systemUptime),
        @"wall_ms":@(NSDate.date.timeIntervalSince1970*1000),@"data":data?:NSNull.null}];
}
- (void)userContentController:(__unused WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)message {
    if([message.name isEqual:@"dearPingDesktopTrace"])[self record:@"web_batch" data:message.body];
}
- (void)finish {
    if(self.stopped)return;
    [self.web evaluateJavaScript:@"window.__dearPingStopDesktopTrace?.()" completionHandler:^(__unused id result,__unused NSError *error){
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW,(int64_t)(.1*NSEC_PER_SEC)),dispatch_get_main_queue(),^{
            [self record:@"trace_stopped" data:nil];
            self.stopped=YES;
            [self.timer invalidate];
            if(self.local)[NSEvent removeMonitor:self.local];
            if(self.global)[NSEvent removeMonitor:self.global];
            for(id observer in self.observers)[NSNotificationCenter.defaultCenter removeObserver:observer];
            [self.web.configuration.userContentController removeScriptMessageHandlerForName:@"dearPingDesktopTrace"];
            NSDictionary *result=@{@"rows":self.rows,@"note":@"Passive real-user input/occlusion/rAF trace; no snapshots, no JS polling or notification mutations during reproduction."};
            NSData *json=[NSJSONSerialization dataWithJSONObject:result options:NSJSONWritingPrettyPrinted error:nil];
            NSString *file=[self.directory stringByAppendingPathComponent:@"trace.json"];
            [json writeToFile:file atomically:YES];
            [NSFileManager.defaultManager setAttributes:@{NSFilePosixPermissions:@0600} ofItemAtPath:file error:nil];
            [@"finished\n" writeToFile:[self.directory stringByAppendingPathComponent:@"finished"] atomically:YES encoding:NSUTF8StringEncoding error:nil];
        });
    }];
}
- (void)attach {
    for(NSWindow *window in NSApp.windows) {
        if([NSStringFromClass(window.class) isEqual:@"DearPingNotificationPanel"]){
            WKWebView *web=FindTraceWeb(window.contentView);
            if(web){self.panel=window;self.web=web;break;}
        }
    }
    if(!self.web){dispatch_after(dispatch_time(DISPATCH_TIME_NOW,(int64_t)(.2*NSEC_PER_SEC)),dispatch_get_main_queue(),^{[self attach];});return;}
    [self.web.configuration.userContentController addScriptMessageHandler:self name:@"dearPingDesktopTrace"];
    BOOL noSVGFilter=[NSProcessInfo.processInfo.environment[@"DEARPING_DESKTOP_NO_SVG_FILTER"] isEqual:@"1"];
    if(noSVGFilter) {
        // Diagnostic single-variable A/B, scoped to this debug launch only.
        // Do not alter production animation geometry or content filters.
        [self.web evaluateJavaScript:@"(()=>{const s=document.createElement('style');s.id='dearping-desktop-paint-ab';s.textContent=':root[data-platform=macos] .dp-island-svg-shell{filter:none!important}';document.head.append(s);return true})()" completionHandler:nil];
    }
    NSString *script=@"(()=>{let running=true,frames=[],lastMode='',lastVis=document.visibilityState;const send=()=>{if(frames.length){window.webkit.messageHandlers.dearPingDesktopTrace.postMessage({frames,wall_ms:Date.now(),perf:performance.now()});frames=[]}};const tick=t=>{if(!running)return;const s=document.querySelector('.dp-island-stage'),mode=s?.dataset.mode||'',vis=document.visibilityState;frames.push({perf:t,wall_ms:Date.now(),mode,visibility:vis,frame:Number(s?.dataset.frameProgress||0),presence:Number(s?.dataset.presenceProgress||0)});if(frames.length>=30||mode!==lastMode||vis!==lastVis){send();lastMode=mode;lastVis=vis}requestAnimationFrame(tick)};window.__dearPingStopDesktopTrace=()=>{running=false;send();return true};requestAnimationFrame(tick);return true})()";
    [self.web evaluateJavaScript:script completionHandler:^(__unused id result,NSError *error){
        [self record:@"attached" data:@{@"error":error.localizedDescription?:@"",@"pid":@(getpid()),@"window":@(self.panel.windowNumber),@"svg_filter_disabled":@(noSVGFilter)}];
        [@"ready\n" writeToFile:[self.directory stringByAppendingPathComponent:@"ready"] atomically:YES encoding:NSUTF8StringEncoding error:nil];
    }];
    NSEventMask mask=NSEventMaskLeftMouseDown|NSEventMaskLeftMouseUp|NSEventMaskLeftMouseDragged;
    void (^mouse)(NSEvent *)=^(NSEvent *event){
        [self record:@"mouse" data:@{@"type":@(event.type),@"event_uptime":@(event.timestamp),
            @"window":@(event.windowNumber),@"visible":@(self.panel.visible),@"ignores":@(self.panel.ignoresMouseEvents)}];
    };
    self.local=[NSEvent addLocalMonitorForEventsMatchingMask:mask handler:^NSEvent *(NSEvent *event){mouse(event);return event;}];
    self.global=[NSEvent addGlobalMonitorForEventsMatchingMask:mask handler:mouse];
    id observer=[NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidChangeOcclusionStateNotification object:self.panel queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *note){
        [self record:@"occlusion" data:@{@"state":@(self.panel.occlusionState),@"visible":@(self.panel.visible),@"active_space":@(self.panel.onActiveSpace)}];
    }];
    [self.observers addObject:observer];
    self.timer=[NSTimer timerWithTimeInterval:.1 repeats:YES block:^(__unused NSTimer *timer){[self record:@"native_heartbeat" data:nil];}];
    [NSRunLoop.mainRunLoop addTimer:self.timer forMode:NSRunLoopCommonModes];
}
@end

void dp_start_desktop_trace(const char *directory) {
    DesktopTrace=[DPDesktopTrace new];
    DesktopTrace.directory=[NSString stringWithUTF8String:directory];
    DesktopTrace.rows=[NSMutableArray new];DesktopTrace.observers=[NSMutableArray new];
    [NSFileManager.defaultManager createDirectoryAtPath:DesktopTrace.directory withIntermediateDirectories:YES attributes:@{NSFilePosixPermissions:@0700} error:nil];
    signal(SIGUSR1,SIG_IGN);
    DesktopTrace.signalSource=dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL,SIGUSR1,0,dispatch_get_main_queue());
    dispatch_source_set_event_handler(DesktopTrace.signalSource,^{[DesktopTrace finish];});
    dispatch_resume(DesktopTrace.signalSource);
    dispatch_async(dispatch_get_main_queue(),^{[DesktopTrace attach];});
}
