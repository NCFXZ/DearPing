#import <AppKit/AppKit.h>
#import <Security/Security.h>
#import <objc/runtime.h>

static void OnMain(void (^work)(void)) {
    if (NSThread.isMainThread) work();
    else dispatch_sync(dispatch_get_main_queue(), work);
}

// Use only the Sparkle framework embedded in the signed application. A bare
// development executable can still use the shared release-page flow.
@protocol DearPingSparkleUpdater <NSObject>
@property (nonatomic) BOOL automaticallyDownloadsUpdates;
@property (nonatomic, readonly) BOOL sessionInProgress;
- (instancetype)initWithHostBundle:(NSBundle *)hostBundle applicationBundle:(NSBundle *)applicationBundle
                        userDriver:(id)userDriver delegate:(id)delegate;
- (BOOL)startUpdater:(NSError **)error;
- (void)checkForUpdates;
- (void)checkForUpdatesInBackground;
@end

@protocol DearPingAppcastItem <NSObject>
@property (nonatomic, copy, readonly) NSString *displayVersionString;
- (BOOL)isInformationOnlyUpdate;
@end

@protocol DearPingUpdateState <NSObject>
@property (nonatomic, readonly) NSInteger stage;
@property (nonatomic, readonly) BOOL userInitiated;
@end

// SPUUserUpdateChoice and SPUUserUpdateStage values from Sparkle 2.
static const NSInteger SparkleChoiceInstall = 1;
static const NSInteger SparkleChoiceDismiss = 2;
static const NSInteger SparkleStageNotDownloaded = 0;

// Events and flags shared with the Rust host (platform.rs).
enum { DPUpdateChecking, DPUpdateUpToDate, DPUpdateFailed, DPUpdateFound, DPUpdateDownloading,
    DPUpdateExtracting, DPUpdateReady, DPUpdateInstalling, DPUpdateEnded };
enum { DPUpdateDownloaded = 1, DPUpdateUserInitiated = 2 };
typedef int (*DPNativeUpdateCallback)(int kind, const char *text, int flags, uint64_t received, uint64_t expected);
static DPNativeUpdateCallback UpdateCallback;

// False means the host put this offer away unseen (the user's reminder is pending).
static BOOL ReportUpdate(int kind, NSString *text, int flags, uint64_t received, uint64_t expected) {
    if (!UpdateCallback) return YES;
    return UpdateCallback(kind, text.UTF8String, flags, received, expected) != 0;
}

// The island answers every offer. Sparkle's own windows are never shown.
@interface DearPingUpdateDriver : NSObject
@property (nonatomic, weak) id<DearPingSparkleUpdater> updater;
@property (nonatomic, copy) void (^offerReply)(NSInteger);
@property (nonatomic) BOOL offerIsReady;
@property (nonatomic) BOOL offerDownloaded;
@property (nonatomic) BOOL offerUserInitiated;
@property (nonatomic) NSUInteger offerRevision;
@property (nonatomic, copy) NSString *version;
@property (nonatomic, copy) void (^installOnQuit)(void);
@property (nonatomic, copy) NSString *installOnQuitVersion;
/// Settings asked to continue while no offer was pending.
@property (nonatomic) BOOL acceptNextOffer;
/// The user chose to install; continue past the ready step without asking again.
@property (nonatomic) BOOL installRequested;
@property (nonatomic) BOOL userDownload;
@property (nonatomic) uint64_t expectedLength;
@property (nonatomic) uint64_t receivedLength;
@property (nonatomic) uint64_t reportedLength;
- (void)answer:(BOOL)accept;
- (void)answer:(BOOL)accept matchingVersion:(NSString *)version ready:(BOOL)ready;
- (BOOL)offerAgain:(BOOL)byUser;
- (void)reset;
@end

@implementation DearPingUpdateDriver
- (void)reset {
    self.offerReply = nil;
    self.installOnQuit = nil;
    self.installOnQuitVersion = nil;
    self.offerRevision++;
    self.acceptNextOffer = NO;
    self.installRequested = NO;
    self.userDownload = NO;
}

- (void)holdOffer:(void (^)(NSInteger))reply ready:(BOOL)ready downloaded:(BOOL)downloaded userInitiated:(BOOL)userInitiated {
    self.offerReply = reply;
    self.offerIsReady = ready;
    self.offerDownloaded = downloaded;
    self.offerUserInitiated = userInitiated;
    [self offerAgain:NO];
}

- (BOOL)offerAgain:(BOOL)byUser {
    NSUInteger revision = ++self.offerRevision;
    if (!self.offerReply) {
        return self.installOnQuit && ReportUpdate(DPUpdateReady, self.installOnQuitVersion,
            DPUpdateDownloaded | (byUser ? DPUpdateUserInitiated : 0), 0, 0);
    }
    int flags = (self.offerDownloaded ? DPUpdateDownloaded : 0) |
        ((byUser || self.offerUserInitiated) ? DPUpdateUserInitiated : 0);
    BOOL shown = ReportUpdate(self.offerIsReady ? DPUpdateReady : DPUpdateFound, self.version, flags, 0, 0);
    // Reply after Sparkle's own call, unless the offer was replaced or explicitly shown in the meantime.
    if (!shown) dispatch_async(dispatch_get_main_queue(), ^{
        if (self.offerRevision == revision && self.offerReply) [self answer:NO];
    });
    return shown;
}

- (void)answer:(BOOL)accept {
    [self answer:accept byUser:YES];
}

- (void)answer:(BOOL)accept matchingVersion:(NSString *)version ready:(BOOL)ready {
    if (self.offerReply) {
        if (![self.version isEqualToString:version] || ready != (self.offerIsReady || self.offerDownloaded)) return;
    } else if (!self.installOnQuit || !ready || ![self.installOnQuitVersion isEqualToString:version]) {
        return;
    }
    [self answer:accept];
}

- (void)answer:(BOOL)accept byUser:(BOOL)byUser {
    void (^reply)(NSInteger) = self.offerReply;
    if (reply) {
        self.offerReply = nil;
        if (accept) {
            self.userDownload = byUser;
            if (!self.offerIsReady && self.offerDownloaded) self.installRequested = YES;
        }
        reply(accept ? SparkleChoiceInstall : SparkleChoiceDismiss);
    } else if (self.installOnQuit) {
        // An automatic download waits for quit unless the user installs now.
        if (accept) self.installOnQuit();
    } else if (accept && self.updater && !self.updater.sessionInProgress) {
        self.acceptNextOffer = YES;
        [self.updater checkForUpdates];
    }
}

- (void)showUpdatePermissionRequest:(id)request reply:(void (^)(id))reply {
    (void)request;
    // Info.plist enables scheduled checks; keep that answer and send no system profile.
    Class response = NSClassFromString(@"SUUpdatePermissionResponse");
    id answer = [response alloc];
    SEL init = NSSelectorFromString(@"initWithAutomaticUpdateChecks:sendSystemProfile:");
    if (![answer respondsToSelector:init]) return;
    answer = ((id (*)(id, SEL, BOOL, BOOL))[answer methodForSelector:init])(answer, init, YES, NO);
    reply(answer);
}

- (void)showUserInitiatedUpdateCheckWithCancellation:(void (^)(void))cancellation {
    (void)cancellation;
    ReportUpdate(DPUpdateChecking, nil, 0, 0, 0);
}

- (void)showUpdateFoundWithAppcastItem:(id<DearPingAppcastItem>)item state:(id<DearPingUpdateState>)state
                                 reply:(void (^)(NSInteger))reply {
    BOOL userAccepted = self.acceptNextOffer;
    self.acceptNextOffer = NO;
    // Information-only entries cannot be installed and DearPing's feed never lists them.
    if ([item isInformationOnlyUpdate]) { reply(SparkleChoiceDismiss); return; }
    self.version = item.displayVersionString;
    BOOL downloaded = state.stage != SparkleStageNotDownloaded;
    // Settings asked to continue, or automatic downloads are on: download now
    // and offer installation in the island once it is ready.
    BOOL automatic = !downloaded && self.updater.automaticallyDownloadsUpdates;
    if (userAccepted || automatic) {
        BOOL byUser = userAccepted || state.userInitiated;
        self.offerReply = reply;
        self.offerIsReady = NO;
        self.offerDownloaded = downloaded;
        [self answer:YES byUser:byUser];
        return;
    }
    [self holdOffer:reply ready:NO downloaded:downloaded userInitiated:state.userInitiated];
}

- (void)showUpdateReleaseNotesWithDownloadData:(id)downloadData { (void)downloadData; }
- (void)showUpdateReleaseNotesFailedToDownloadWithError:(NSError *)error { (void)error; }

- (void)showUpdateNotFoundWithError:(NSError *)error acknowledgement:(void (^)(void))acknowledgement {
    (void)error;
    self.acceptNextOffer = NO;
    acknowledgement();
}

- (void)showUpdaterError:(NSError *)error acknowledgement:(void (^)(void))acknowledgement {
    [self reset];
    ReportUpdate(DPUpdateFailed, error.localizedDescription ?: @"", 0, 0, 0);
    acknowledgement();
}

- (void)showDownloadInitiatedWithCancellation:(void (^)(void))cancellation {
    (void)cancellation;
    self.expectedLength = 0;
    self.receivedLength = 0;
    self.reportedLength = 0;
    ReportUpdate(DPUpdateDownloading, nil, 0, 0, 0);
}

- (void)showDownloadDidReceiveExpectedContentLength:(uint64_t)expectedContentLength {
    self.expectedLength = expectedContentLength;
    ReportUpdate(DPUpdateDownloading, nil, 0, self.receivedLength, expectedContentLength);
}

- (void)showDownloadDidReceiveDataOfLength:(uint64_t)length {
    self.receivedLength += length;
    // Report each whole percent (or each 512 KiB without a known size).
    uint64_t step = self.expectedLength > 0 ? MAX(self.expectedLength / 100, 1) : 512 * 1024;
    if (self.receivedLength - self.reportedLength < step && self.receivedLength != self.expectedLength) return;
    self.reportedLength = self.receivedLength;
    ReportUpdate(DPUpdateDownloading, nil, 0, self.receivedLength, self.expectedLength);
}

- (void)showDownloadDidStartExtractingUpdate { ReportUpdate(DPUpdateExtracting, nil, 0, 0, 0); }
- (void)showExtractionReceivedProgress:(double)progress { (void)progress; }

- (void)showReadyToInstallAndRelaunch:(void (^)(NSInteger))reply {
    if (self.installRequested) {
        self.installRequested = NO;
        reply(SparkleChoiceInstall);
        return;
    }
    [self holdOffer:reply ready:YES downloaded:YES userInitiated:self.userDownload];
}

- (void)showInstallingUpdateWithApplicationTerminated:(BOOL)applicationTerminated
                          retryTerminatingApplication:(void (^)(void))retryTerminatingApplication {
    (void)applicationTerminated;
    (void)retryTerminatingApplication;
    ReportUpdate(DPUpdateInstalling, nil, 0, 0, 0);
}

- (void)showUpdateInstalledAndRelaunched:(BOOL)relaunched acknowledgement:(void (^)(void))acknowledgement {
    (void)relaunched;
    acknowledgement();
}

- (void)showUpdateInFocus {
    // A user check during an open session brings its offer back to the island.
    self.acceptNextOffer = NO;
    [self offerAgain:YES];
}

- (void)dismissUpdateInstallation {
    [self reset];
    ReportUpdate(DPUpdateEnded, nil, 0, 0, 0);
}
@end

static DearPingUpdateDriver *UpdateDriver;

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
- (void)updaterDidNotFindUpdate:(id)updater error:(NSError *)error {
    (void)updater;
    (void)error;
    // Background checks do not show the user driver's "up to date" UI.
    ReportUpdate(DPUpdateUpToDate, nil, 0, 0, 0);
}

- (NSString *)feedURLStringForUpdater:(id)updater {
    (void)updater;
    return self.url;
}

- (BOOL)updater:(id)updater willInstallUpdateOnQuit:(id<DearPingAppcastItem>)item
    immediateInstallationBlock:(void (^)(void))immediateInstallHandler {
    (void)updater;
    // An automatic download still installs on quit. The island offers to install now.
    UpdateDriver.installOnQuit = immediateInstallHandler;
    UpdateDriver.installOnQuitVersion = item.displayVersionString;
    [UpdateDriver offerAgain:NO];
    return YES;
}

- (void)updater:(id)updater didFinishUpdateCycleForUpdateCheck:(NSInteger)check error:(NSError *)error {
    (void)updater;
    (void)check;
    BOOL hadAutomaticOffer = UpdateDriver.installOnQuit != nil;
    [UpdateDriver reset];
    // The automatic driver does not dismiss user UI when its installer stops.
    if (hadAutomaticOffer) {
        ReportUpdate(error ? DPUpdateFailed : DPUpdateEnded, error.localizedDescription, 0, 0, 0);
    }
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
static id<DearPingSparkleUpdater> Updater;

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

int dp_start_native_updater(int auto_download, DPAutomaticUpdatePreferenceSaver save_preference,
                            DPNativeUpdateCallback update_callback) {
    __block BOOL started = NO;
    OnMain(^{
        if (Updater) {
            started = YES;
            return;
        }
        UpdateCallback = update_callback;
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
        Class updaterClass = [sparkle classNamed:@"SPUUpdater"];
        if (!updaterClass) return;
        // Declare Sparkle's protocols on DearPing's driver and delegate classes.
        Protocol *driverProtocol = objc_getProtocol("SPUUserDriver");
        Protocol *delegateProtocol = objc_getProtocol("SPUUpdaterDelegate");
        if (driverProtocol) class_addProtocol(DearPingUpdateDriver.class, driverProtocol);
        if (delegateProtocol) class_addProtocol(DearPingUpdateFeed.class, delegateProtocol);

        DearPingUpdateFeed *delegate = [DearPingUpdateFeed new];
        delegate.url = feed;
        DearPingUpdateDriver *driver = [DearPingUpdateDriver new];
        UpdateDriver = driver;
        id<DearPingSparkleUpdater> updater = [(id<DearPingSparkleUpdater>)[updaterClass alloc]
            initWithHostBundle:bundle applicationBundle:bundle userDriver:driver delegate:delegate];
        driver.updater = updater;
        if (![updater startUpdater:&error]) {
            NSLog(@"DearPing could not start its updater: %@", error.localizedDescription);
            UpdateDriver = nil;
            return;
        }
        // Sparkle schedules its first check on the next main run-loop cycle,
        // after the persisted DearPing preference has been applied.
        [delegate applyAutomaticUpdates:auto_download != 0 toUpdater:updater];
        UpdateFeed = delegate;
        Updater = updater;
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
    OnMain(^{
        // Sparkle's automatic driver considers an install-on-quit session hidden.
        if (UpdateDriver.offerReply || UpdateDriver.installOnQuit) [UpdateDriver showUpdateInFocus];
        else [Updater checkForUpdates];
    });
}

void dp_set_native_automatic_updates(int enabled) {
    OnMain(^{ [UpdateFeed applyAutomaticUpdates:enabled != 0 toUpdater:Updater]; });
}

// Called from the host's command threads; never wait for the main thread.
void dp_answer_native_update(int accept) {
    dispatch_async(dispatch_get_main_queue(), ^{ [UpdateDriver answer:accept != 0]; });
}

void dp_answer_native_update_notice(int accept, const char *version, int ready) {
    NSString *expectedVersion = version ? @(version) : nil;
    if (!expectedVersion.length) return;
    void (^answer)(void) = ^{
        [UpdateDriver answer:accept != 0 matchingVersion:expectedVersion ready:ready != 0];
    };
    if (NSThread.isMainThread) answer();
    else dispatch_async(dispatch_get_main_queue(), answer);
}

int dp_remind_native_update(void) {
    __block BOOL accepted = NO;
    OnMain(^{
        if (!Updater) return;
        if (UpdateDriver.offerReply || UpdateDriver.installOnQuit) {
            accepted = [UpdateDriver offerAgain:NO];
        } else if (!Updater.sessionInProgress) {
            [Updater checkForUpdatesInBackground];
            accepted = Updater.sessionInProgress;
        }
    });
    return accepted;
}

#ifdef DEARPING_DEBUG_SMOKE
// Isolated debug host only: deliver an updater event through the same host
// callback Sparkle's driver uses, without a feed or a network request.
int dp_test_report_native_update(int kind, const char *version, int flags) {
    __block BOOL shown = YES;
    OnMain(^{ shown = ReportUpdate(kind, version ? @(version) : nil, flags, 0, 0); });
    return shown;
}
#endif
