#import <AppKit/AppKit.h>
#import <Security/Security.h>

static void OnMain(void (^work)(void)) {
    if (NSThread.isMainThread) work();
    else dispatch_sync(dispatch_get_main_queue(), work);
}

// Use only the Sparkle framework embedded in the signed application. A bare
// development executable can still use the shared release-page flow.
@protocol DearPingSparkleUpdater <NSObject>
@property (nonatomic) BOOL automaticallyDownloadsUpdates;
- (BOOL)startUpdater:(NSError **)error;
@end

@protocol DearPingSparkleController <NSObject>
@property (nonatomic, readonly) id<DearPingSparkleUpdater> updater;
- (instancetype)initWithStartingUpdater:(BOOL)startUpdater updaterDelegate:(id)delegate userDriverDelegate:(id)userDriver;
- (void)checkForUpdates:(id)sender;
@end

typedef int (*DPAutomaticUpdatePreferenceSaver)(int);
static char AutomaticUpdatePreferenceContext;

@interface DearPingUpdateFeed : NSObject
@property (copy) NSString *url;
@property (nonatomic) DPAutomaticUpdatePreferenceSaver savePreference;
@property (nonatomic) BOOL applyingPreference;
@property (nonatomic) NSUInteger preferenceRevision;
- (void)applyAutomaticUpdates:(BOOL)enabled toUpdater:(id<DearPingSparkleUpdater>)updater;
@end

@implementation DearPingUpdateFeed
- (NSString *)feedURLStringForUpdater:(id)updater {
    (void)updater;
    return self.url;
}

- (void)applyAutomaticUpdates:(BOOL)enabled toUpdater:(id<DearPingSparkleUpdater>)updater {
    self.preferenceRevision++;
    if (updater.automaticallyDownloadsUpdates == enabled) return;
    self.applyingPreference = YES;
    updater.automaticallyDownloadsUpdates = enabled;
    self.applyingPreference = NO;
}

- (void)observeValueForKeyPath:(NSString *)keyPath ofObject:(id)object
                       change:(NSDictionary<NSKeyValueChangeKey, id> *)change context:(void *)context {
    if (context != &AutomaticUpdatePreferenceContext) {
        [super observeValueForKeyPath:keyPath ofObject:object change:change context:context];
        return;
    }
    BOOL enabled = [change[NSKeyValueChangeNewKey] boolValue];
    id<DearPingSparkleUpdater> updater = object;
    void (^persist)(void) = ^{
        if (self.applyingPreference || updater.automaticallyDownloadsUpdates != enabled) return;
        NSUInteger revision = ++self.preferenceRevision;
        BOOL savedPreference = self.savePreference(enabled) != 0;
        if (savedPreference != enabled) {
            // Finish delivering Sparkle's KVO change before restoring the saved value.
            dispatch_async(dispatch_get_main_queue(), ^{
                if (self.preferenceRevision == revision) {
                    [self applyAutomaticUpdates:savedPreference toUpdater:updater];
                }
            });
        }
    };
    if (NSThread.isMainThread) persist();
    else dispatch_async(dispatch_get_main_queue(), persist);
}
@end

static DearPingUpdateFeed *UpdateFeed;
static id<DearPingSparkleController> UpdateController;

#ifdef DEARPING_DEBUG_SMOKE
static BOOL IsUpdaterFixtureBundle(NSBundle *bundle) {
    return [bundle.bundleIdentifier hasPrefix:@"com.dearping.update-test."];
}
#endif

static NSString *PackagedUpdateFeed(NSBundle *bundle) {
    NSDictionary *info = bundle.infoDictionary;
    NSString *feed = info[@"SUFeedURL"];
    NSString *key = info[@"SUPublicEDKey"];
    NSNumber *signedFeed = info[@"SURequireSignedFeed"];
    NSNumber *verifyBeforeExtraction = info[@"SUVerifyUpdateBeforeExtraction"];
    if (![feed isKindOfClass:NSString.class] || ![key isKindOfClass:NSString.class]) return nil;
    if (![signedFeed isKindOfClass:NSNumber.class] || !signedFeed.boolValue
        || ![verifyBeforeExtraction isKindOfClass:NSNumber.class] || !verifyBeforeExtraction.boolValue) return nil;
    NSData *publicKey = [[NSData alloc] initWithBase64EncodedString:key options:0];
    if (publicKey.length != 32) return nil;

    NSURLComponents *url = [NSURLComponents componentsWithString:feed];
    if (!url.host.length || url.user || url.password || url.fragment) return nil;
    if ([url.scheme isEqualToString:@"https"]) return feed;
#ifdef DEARPING_DEBUG_SMOKE
    // Signed updater fixtures run against a private loopback server with a
    // unique bundle identifier and a separate temporary profile.
    if (IsUpdaterFixtureBundle(bundle) && [url.scheme isEqualToString:@"http"]
        && [url.host isEqualToString:@"localhost"] && url.port) return feed;
#endif
    return nil;
}

static BOOL HasSealedBundle(NSBundle *bundle) {
    SecStaticCodeRef code = NULL;
    OSStatus status = SecStaticCodeCreateWithPath((__bridge CFURLRef)bundle.bundleURL, kSecCSDefaultFlags, &code);
    if (status == errSecSuccess) {
        SecCSFlags flags = kSecCSStrictValidate | kSecCSCheckNestedCode | kSecCSCheckAllArchitectures;
        status = SecStaticCodeCheckValidity(code, flags, NULL);
        CFRelease(code);
    }
    if (status != errSecSuccess) {
        NSLog(@"DearPing updater bundle verification failed (%d).", (int)status);
    }
    return status == errSecSuccess;
}

static NSBundle *SealedSparkleFramework(NSBundle *bundle) {
    NSURL *url = [bundle.privateFrameworksURL URLByAppendingPathComponent:@"Sparkle.framework"];
    NSString *bundlePath = bundle.bundleURL.URLByResolvingSymlinksInPath.path;
    NSString *expectedPath = [bundlePath stringByAppendingPathComponent:@"Contents/Frameworks/Sparkle.framework"];
    if (![url.URLByResolvingSymlinksInPath.path isEqualToString:expectedPath]) return nil;

    NSBundle *framework = [NSBundle bundleWithURL:url];
    NSString *executablePath = framework.executableURL.URLByResolvingSymlinksInPath.path;
    NSString *frameworkPrefix = [expectedPath stringByAppendingString:@"/"];
    if (![executablePath hasPrefix:frameworkPrefix]) return nil;

    // The app's signature seals the exact embedded framework and its helpers.
    // The ad-hoc build needs library validation disabled to load Sparkle, so
    // independently verify the host's resource seal and nested code first.
    return HasSealedBundle(bundle) ? framework : nil;
}

int dp_start_native_updater(int auto_download, DPAutomaticUpdatePreferenceSaver save_preference) {
    __block BOOL started = NO;
    OnMain(^{
        if (UpdateController) {
            started = YES;
            return;
        }
        NSBundle *bundle = NSBundle.mainBundle;
        NSString *feed = PackagedUpdateFeed(bundle);
        if (!feed) return;

        NSError *error = nil;
        NSBundle *sparkle = SealedSparkleFramework(bundle);
        if (!sparkle) return;
        if (![sparkle loadAndReturnError:&error]) {
            NSLog(@"DearPing could not load its updater: %@", error.localizedDescription);
            return;
        }
        Class controllerClass = [sparkle classNamed:@"SPUStandardUpdaterController"];
        if (!controllerClass) return;
        DearPingUpdateFeed *delegate = [DearPingUpdateFeed new];
        delegate.url = feed;
        id<DearPingSparkleController> controller = [(id<DearPingSparkleController>)[controllerClass alloc]
            initWithStartingUpdater:NO updaterDelegate:delegate userDriverDelegate:nil];
        id<DearPingSparkleUpdater> updater = controller.updater;
        if (![updater startUpdater:&error]) {
            NSLog(@"DearPing could not start its updater: %@", error.localizedDescription);
            return;
        }
        // Sparkle schedules its first check on the next main run-loop cycle,
        // after the persisted DearPing preference has been applied.
        [delegate applyAutomaticUpdates:auto_download != 0 toUpdater:updater];
        UpdateFeed = delegate;
        UpdateController = controller;
        if (save_preference) {
            delegate.savePreference = save_preference;
            [(NSObject *)updater addObserver:delegate forKeyPath:@"automaticallyDownloadsUpdates"
                options:NSKeyValueObservingOptionNew context:&AutomaticUpdatePreferenceContext];
        }
        started = YES;
    });
    return started;
}

void dp_check_native_updates(void) {
    OnMain(^{ [UpdateController checkForUpdates:nil]; });
}

void dp_set_native_automatic_updates(int enabled) {
    OnMain(^{ [UpdateFeed applyAutomaticUpdates:enabled != 0 toUpdater:UpdateController.updater]; });
}
