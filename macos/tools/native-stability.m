// Reuse the real native smoke fixture, then stress the same retained AppKit /
// WebKit windows. No core service, MQTT messages, user profile or login item.
// Build with the same AppKit/ServiceManagement/WebKit flags as native-smoke.m.
#define main DearPingNativeSmokeMain
#import "native-smoke.m"
#undef main
#import <mach/mach.h>

static uint64_t ResidentBytes(void) {
    mach_task_basic_info_data_t info;
    mach_msg_type_number_t count = MACH_TASK_BASIC_INFO_COUNT;
    return task_info(mach_task_self(), MACH_TASK_BASIC_INFO, (task_info_t)&info, &count) == KERN_SUCCESS
        ? info.resident_size : 0;
}

static void StabilityPointer(__unused double x, __unused double y, __unused int inside) {}

int main(int argc, const char *argv[]) { @autoreleasepool {
    int baseline = DearPingNativeSmokeMain(1, argv);
    if (baseline) return baseline;
    NSUInteger cycles = argc > 1 ? strtoul(argv[1], NULL, 10) : 1200;
    if (cycles == 0) { puts("BASELINE: same native/WebKit fixture, zero stress cycles"); return 0; }
    if (cycles < 200 || cycles > 10000) return 64;
    NSStatusItem *item = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
    item.button.image = MenuBaseImage ?: [[NSImage alloc] initWithContentsOfFile:@"macos/src-tauri/icons/menu-template.png"];
    item.button.image.size = NSMakeSize(18, 18);
    item.button.image.template = YES;
    dp_configure_tray_icon((uintptr_t)(__bridge void *)item);
    dp_set_popup_pointer_callback(StabilityPointer);
    uintptr_t raw = (uintptr_t)(__bridge void *)PopupSource.contentView;
    NSUInteger expectedWindows = NSApp.windows.count;
    NSUInteger rootSubviewCount = MainPopoverWindow.contentView.subviews.count;
    uint64_t warmRss = 0, middleRss = 0, endRss = 0;
    NSTimeInterval start = NSProcessInfo.processInfo.systemUptime;
    for (NSUInteger cycle = 0; cycle < cycles; cycle++) { @autoreleasepool {
        if (!dp_configure_popup(raw) || !dp_configure_popover(MainPopoverRaw)
            || !dp_position_popup(raw, (int)(cycle % 3)) || !dp_show_popup(raw)) return 65;
        if (!PopupPointerTimer.valid || PopupPanel.keyWindow || !PopupPanel.visible) return 66;
        // Exercise replacement/release of the live input path and menu union,
        // as production does during every animation frame.
        double region[]={98.5,0,327,32,6,14,cycle%3==2};
        double menu[]={284,48,180,100};
        for (int frame=0; frame<4; frame++) {
            region[2]=327+frame*.25;
            dp_set_popup_input_region(region,7,menu,4);
            if (!PopupInputPath || !PopupHasMenuInput) return 73;
        }
        dp_set_tray_dnd((int)(cycle % 2));
        for (int repeat = 0; repeat < 4; repeat++) dp_set_tray_dnd((int)(cycle % 2));
        if (cycle % 40 == 0) {
            [MainPopoverWindow orderFrontRegardless];
            dp_position_popover(MainPopoverRaw);
            [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidChangeOcclusionStateNotification object:MainPopoverWindow];
            [NSWorkspace.sharedWorkspace.notificationCenter postNotificationName:NSWorkspaceDidWakeNotification object:nil];
            [NSWorkspace.sharedWorkspace.notificationCenter postNotificationName:NSWorkspaceActiveSpaceDidChangeNotification object:nil];
        }
        if (cycle % 50 == 0) {
            [PopupPanel orderOut:nil];
            PumpNativeEvents(.06);
            if (PopupPointerTimer != nil) return 67;
            if (!dp_hide_popup(raw)) return 68;
        } else if (!dp_hide_popup(raw)) return 68;
        if (PopupPointerTimer != nil || PopupPanel.visible || PopupInputPath || PopupHasMenuInput
            || !PopupPanel.ignoresMouseEvents) return 69;
        [MainPopoverWindow orderOut:nil];
        if (cycle % 8 == 0) PumpNativeEvents(.002);
        if (cycle == 99) {
            PumpNativeEvents(.1);
            expectedWindows = NSApp.windows.count;
            warmRss = ResidentBytes();
            printf("stability warmed windows=%lu mainSubviews=%lu rss=%llu\n", (unsigned long)expectedWindows,
                (unsigned long)rootSubviewCount, warmRss);
        }
        if (MainPopoverWindow.contentView.subviews.count != rootSubviewCount || (cycle > 99 && NSApp.windows.count > expectedWindows)) {
            printf("stability count mismatch cycle=%lu views=%lu expectedViews=%lu windows=%lu expectedWindows=%lu classes=%s\n",
                (unsigned long)cycle, (unsigned long)MainPopoverWindow.contentView.subviews.count,
                (unsigned long)rootSubviewCount, (unsigned long)NSApp.windows.count, (unsigned long)expectedWindows,
                [[NSApp.windows valueForKey:@"className"] description].UTF8String);
            return 70;
        }
        if (cycle == cycles / 2) middleRss = ResidentBytes();
    } }
    PumpNativeEvents(.2);
    endRss = ResidentBytes();
    NSString *draft = EvaluateNativeScript((WKWebView *)[MainPopoverWindow.contentView.subviews filteredArrayUsingPredicate:
        [NSPredicate predicateWithBlock:^BOOL(NSView *view, __unused NSDictionary *bindings) { return [view isKindOfClass:WKWebView.class]; }]].firstObject,
        @"document.querySelector('#draft')?.value");
    if (![draft isEqualToString:@"草稿保留"]) return 71;
    printf("stability cycles=%lu seconds=%.3f windows=%lu mainSubviews=%lu popupTimerAfterHide=%d rssWarm=%llu rssMiddle=%llu rssEnd=%llu rssSecondHalfGrowth=%lld bytes (host process only)\n",
        (unsigned long)cycles, NSProcessInfo.processInfo.systemUptime - start, (unsigned long)NSApp.windows.count,
        (unsigned long)rootSubviewCount, PopupPointerTimer != nil, warmRss, middleRss, endRss,
        (int64_t)endRss - (int64_t)middleRss);
    dp_set_popup_pointer_callback(NULL);
    dp_configure_tray_icon(0);
    [NSStatusBar.systemStatusBar removeStatusItem:item];
    if (!middleRss) return 72;
#if !__has_feature(address_sanitizer)
    if (endRss > middleRss + 32 * 1024 * 1024) return 72;
#else
    puts("INFO: ASan RSS includes allocator quarantine/shadow memory; the RSS growth limit is verified by the separate uninstrumented run");
#endif
    puts("PASS: repeated show/hide, same-state DND, four live input-path/menu updates per cycle, three shapes, recovery notifications, direct orderOut timer stop, stable window/view counts and retained WebKit draft");
    return 0;
} }
