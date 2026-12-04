// WindowServer input-routing probe. Only this process's two native windows.
// No event posting, user profile, recording permission, or user-screen pixels.
#import "../src-tauri/src/native.m"

@interface DPInputPaint : NSView
@end
@implementation DPInputPaint
- (BOOL)isOpaque { return NO; }
- (void)drawRect:(__unused NSRect)dirty {
    [NSColor.clearColor setFill];
    NSRectFillUsingOperation(self.bounds,NSCompositingOperationCopy);
    [NSColor.blackColor setFill];
    NSRectFill(NSMakeRect(100,192,320,32));
}
@end

static void Pump(double seconds) {
    NSDate *deadline=[NSDate dateWithTimeIntervalSinceNow:seconds];
    while(deadline.timeIntervalSinceNow>0) {
        NSEvent *event=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:deadline inMode:NSDefaultRunLoopMode dequeue:YES];
        if(event)[NSApp sendEvent:event];
    }
}

int main(void) { @autoreleasepool {
    [NSApplication sharedApplication];
    if(!NSScreen.screens.count)return 77;
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    NSWindow *source=[[NSWindow alloc]initWithContentRect:NSMakeRect(0,0,520,224) styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    source.contentView=[[DPInputPaint alloc]initWithFrame:NSMakeRect(0,0,520,224)];
    uintptr_t raw=(uintptr_t)(__bridge void *)source.contentView;
    if(!dp_configure_popup(raw)||!dp_position_popup(raw,-1))return 1;
    DPPopupDisplayGeometry display;
    dp_popup_display_geometry(&display);
    dp_record_popup_layout(display.shape, display.inset);
    NSRect popup=PopupPanel.frame;
    NSWindow *under=[[NSWindow alloc]initWithContentRect:NSMakeRect(NSMidX(popup)-180,NSMinY(popup)-20,360,64)
        styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO];
    under.title=@"DearPing own input routing probe";
    under.level=NSFloatingWindowLevel;
    [under makeKeyAndOrderFront:nil];
    [under orderFrontRegardless];
    if(!dp_show_popup(raw))return 2;
    [PopupPanel.contentView display];
    [under display];
    Pump(.5);
    NSPoint titlebar=NSMakePoint(NSMidX(under.frame),NSMaxY(under.frame)-10);
    NSPoint logical=NSMakePoint(titlebar.x-NSMinX(popup),NSMaxY(popup)-titlebar.y);
    if(!NSPointInRect(titlebar,popup)||logical.y<=32)return 3;
    NSInteger safeDefault=[NSWindow windowNumberAtPoint:titlebar belowWindowWithWindowNumber:0];
    NSInteger below=[NSWindow windowNumberAtPoint:titlebar belowWindowWithWindowNumber:PopupPanel.windowNumber];
    PopupPanel.ignoresMouseEvents=NO;
    Pump(.1);
    NSInteger legacyForced=[NSWindow windowNumberAtPoint:titlebar belowWindowWithWindowNumber:0];
    double geometry[]={100,0,320,32,0,0,0};
    dp_set_popup_input_region(geometry,7,NULL,0);
    UpdatePopupMouseRouting(titlebar);
    Pump(.06);
    NSInteger cachedOutside=[NSWindow windowNumberAtPoint:titlebar belowWindowWithWindowNumber:0];
    // A physical camera cutout can contain a system window. Probe an actual
    // filled left wing, and let WindowServer commit ignoresMouseEvents first.
    NSPoint filled=NSMakePoint(NSMinX(popup)+130,NSMaxY(popup)-16);
    UpdatePopupMouseRouting(filled);
    Pump(.06);
    NSInteger cachedInside=[NSWindow windowNumberAtPoint:filled belowWindowWithWindowNumber:0];
    UpdatePopupMouseRouting(titlebar);
    Pump(.06);
    NSInteger cachedReturn=[NSWindow windowNumberAtPoint:titlebar belowWindowWithWindowNumber:0];
    dp_set_popup_input_region(NULL,0,NULL,0);
    BOOL cleared=PopupPanel.ignoresMouseEvents&&!PopupInputPath&&!PopupHasMenuInput;
    printf("point=%s popupLogical=%s actualPaintOnlyTop32pt=1 panel=%ld underlying=%ld belowPanelHit=%ld defaultNoGeometryHit=%ld legacyForcedCaptureHit=%ld cachedOutsideHit=%ld cachedFilledHit=%ld cachedReturnHit=%ld clearIgnores=%d\n",
        NSStringFromPoint(titlebar).UTF8String,NSStringFromPoint(logical).UTF8String,(long)PopupPanel.windowNumber,(long)under.windowNumber,(long)below,(long)safeDefault,(long)legacyForced,(long)cachedOutside,(long)cachedInside,(long)cachedReturn,cleared);
    BOOL observed=safeDefault==under.windowNumber&&cachedOutside==under.windowNumber&&cachedInside==PopupPanel.windowNumber&&cachedReturn==under.windowNumber&&cleared;
    printf("%s: cached native shape routes transparent titlebar / filled shell / transparent titlebar; legacy alpha hit is observational, no physical HID drag synthesized\n",observed?"PASS":"FAIL");
    dp_hide_popup(raw);[under orderOut:nil];
    return observed?0:4;
} }
