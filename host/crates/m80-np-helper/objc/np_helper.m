// np_helper.m: the read half of m80d's macOS now-playing source (docs/contracts/media/README.md "The helper";
// adopted unchanged in behaviour from research/media/mediaremote/np_helper.m). This crate's build.rs builds it
// into a universal dylib (arm64, arm64e, x86_64) that m80d embeds and writes to <data dir>/media/.
//
// Runs inside /usr/bin/perl (an Apple platform binary whose identifier starts with "com.apple.", which
// mediaremoted lets read now-playing data since macOS 15.4; see docs/research/media-now-playing.md). The
// parent (m80d) starts:
//     /usr/bin/perl -e '<loader>' /path/to/np_helper.dylib
// and reads one JSON object per line from stdout. Nothing is polled: the helper registers for
// MediaRemote's notifications and emits a line only when the visible state changes (coalesced 50 ms).
// Commands are NOT sent from here: MRMediaRemoteSendCommand works from the unentitled parent itself, so
// transport keeps working even if this helper is broken.
//
// Lines (protocol version 1):
//   {"v":1,"type":"hello","pid":N}
//   {"v":1,"type":"none"}                                      no now-playing app
//   {"v":1,"type":"state","app":{"bundle_id":...,"parent_bundle_id":...,"pid":N},"playing":bool,
//    "title":...,"artist":...,"album":...,"duration_ms":N,"elapsed_ms":N,"rate":R,"at_unix_ms":N,
//    "artwork":{"id":...,"mime":...,"len":N},"artwork_b64":"..."}   (artwork_b64 only when the bytes change)
// Missing values are omitted. elapsed_ms is the position at at_unix_ms; the reader extrapolates with rate.
//
// The helper exits when its parent exits (kqueue NOTE_EXIT) or closes stdin, so it never outlives m80d.
// Build (build.rs): clang -fobjc-arc -O1 -dynamiclib -arch arm64 -arch arm64e -arch x86_64 -framework Foundation

#import <Foundation/Foundation.h>
#import <dlfcn.h>

typedef void (^DictBlock)(CFDictionaryRef);
typedef void (^BoolBlock)(Boolean);
typedef void (^IntBlock)(int);
typedef void (^IdBlock)(id);
static void (*GetInfo)(dispatch_queue_t, DictBlock);
static void (*IsPlaying)(dispatch_queue_t, BoolBlock);
static void (*GetPID)(dispatch_queue_t, IntBlock);
static void (*GetClient)(dispatch_queue_t, IdBlock);
static CFStringRef (*ClientBundleId)(id);
static CFStringRef (*ClientParentBundleId)(id);
static void (*Register)(dispatch_queue_t);

static dispatch_queue_t gQ;
static BOOL gPending;
static NSString *gLastLine;
static NSString *gLastArtKey;  // "<artwork id>/<byte length>" of the last bytes sent
static NSString *gLastArtId;   // artwork id whose bytes were last seen ...
static NSNumber *gLastArtLen;  // ... and their length (MediaRemote briefly drops the bytes on every change)

static void writeLine(NSDictionary *obj) {
    NSData *d = [NSJSONSerialization dataWithJSONObject:obj options:0 error:nil];
    if (!d) return;
    fwrite(d.bytes, 1, d.length, stdout);
    fputc('\n', stdout);
    fflush(stdout);
}

static id num(id v) { return [v isKindOfClass:[NSNumber class]] ? v : nil; }
static id str(id v) { return [v isKindOfClass:[NSString class]] && [v length] ? v : nil; }

static void emitState(NSDictionary *info, BOOL playing, int pid, NSString *bid, NSString *pbid) {
    if (!bid && info.count == 0) {
        gLastArtKey = nil;
        if ([gLastLine isEqual:@"none"]) return;
        gLastLine = @"none";
        writeLine(@{ @"v" : @1, @"type" : @"none" });
        return;
    }
    NSString *(^k)(NSString *) = ^(NSString *s) { return [@"kMRMediaRemoteNowPlayingInfo" stringByAppendingString:s]; };
    NSMutableDictionary *o = [@{ @"v" : @1, @"type" : @"state", @"playing" : @(playing) } mutableCopy];
    NSMutableDictionary *app = [NSMutableDictionary dictionary];
    if (bid) app[@"bundle_id"] = bid;
    if (pbid) app[@"parent_bundle_id"] = pbid;
    if (pid > 0) app[@"pid"] = @(pid);
    o[@"app"] = app;
    if (str(info[k(@"Title")])) o[@"title"] = info[k(@"Title")];
    if (str(info[k(@"Artist")])) o[@"artist"] = info[k(@"Artist")];
    if (str(info[k(@"Album")])) o[@"album"] = info[k(@"Album")];
    NSNumber *dur = num(info[k(@"Duration")]), *el = num(info[k(@"ElapsedTime")]), *rate = num(info[k(@"PlaybackRate")]);
    if (dur && dur.doubleValue > 0) o[@"duration_ms"] = @(llround(dur.doubleValue * 1000));
    if (el) o[@"elapsed_ms"] = @(llround(el.doubleValue * 1000));
    if (rate) o[@"rate"] = rate;
    NSDate *ts = info[k(@"Timestamp")];
    if ([ts isKindOfClass:[NSDate class]]) o[@"at_unix_ms"] = @(llround(ts.timeIntervalSince1970 * 1000));
    NSData *art = info[k(@"ArtworkData")];
    NSString *artId = str(info[k(@"ArtworkIdentifier")]);
    if (artId || art) {
        NSMutableDictionary *a = [NSMutableDictionary dictionary];
        if (artId) a[@"id"] = artId;
        if (str(info[k(@"ArtworkMIMEType")])) a[@"mime"] = info[k(@"ArtworkMIMEType")];
        if ([art isKindOfClass:[NSData class]]) {
            a[@"len"] = @(art.length);
            gLastArtId = artId;
            gLastArtLen = a[@"len"];
        } else if (artId && [artId isEqual:gLastArtId]) {
            a[@"len"] = gLastArtLen; // same artwork, bytes momentarily absent: not a change
        }
        o[@"artwork"] = a;
    }
    // Dedupe on everything but the artwork bytes (identifier + length stand in for them).
    NSString *line = [[NSString alloc] initWithData:[NSJSONSerialization dataWithJSONObject:o options:NSJSONWritingSortedKeys error:nil]
                                           encoding:NSUTF8StringEncoding];
    NSString *artKey = [art isKindOfClass:[NSData class]] ? [NSString stringWithFormat:@"%@/%lu", artId, (unsigned long)art.length] : nil;
    BOOL newArt = artKey && ![artKey isEqual:gLastArtKey];
    if ([line isEqual:gLastLine] && !newArt) return;
    gLastLine = line;
    if (newArt) {
        gLastArtKey = artKey;
        o[@"artwork_b64"] = [art base64EncodedStringWithOptions:0];
    }
    writeLine(o);
}

static void refresh(void) {
    gPending = NO;
    GetInfo(gQ, ^(CFDictionaryRef cf) {
        NSDictionary *info = (__bridge NSDictionary *)cf ?: @{};
        IsPlaying(gQ, ^(Boolean playing) {
            GetPID(gQ, ^(int pid) {
                GetClient(gQ, ^(id client) {
                    NSString *bid = client && ClientBundleId ? (__bridge NSString *)ClientBundleId(client) : nil;
                    NSString *pbid = client && ClientParentBundleId ? (__bridge NSString *)ClientParentBundleId(client) : nil;
                    emitState(info, playing, pid, bid, pbid);
                });
            });
        });
    });
}

static void schedule(void) {
    if (gPending) return;
    gPending = YES;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 50 * NSEC_PER_MSEC), gQ, ^{ refresh(); });
}

static int helper_main(void) {
    void *mr = dlopen("/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote", RTLD_NOW);
    if (!mr) { writeLine(@{ @"v" : @1, @"type" : @"error", @"error" : @"MediaRemote missing" }); return 1; }
    GetInfo = dlsym(mr, "MRMediaRemoteGetNowPlayingInfo");
    IsPlaying = dlsym(mr, "MRMediaRemoteGetNowPlayingApplicationIsPlaying");
    GetPID = dlsym(mr, "MRMediaRemoteGetNowPlayingApplicationPID");
    GetClient = dlsym(mr, "MRMediaRemoteGetNowPlayingClient");
    ClientBundleId = dlsym(mr, "MRNowPlayingClientGetBundleIdentifier");
    ClientParentBundleId = dlsym(mr, "MRNowPlayingClientGetParentAppBundleIdentifier");
    Register = dlsym(mr, "MRMediaRemoteRegisterForNowPlayingNotifications");
    if (!GetInfo || !IsPlaying || !GetPID || !GetClient || !Register) {
        writeLine(@{ @"v" : @1, @"type" : @"error", @"error" : @"MediaRemote symbols missing" });
        return 1;
    }
    gQ = dispatch_queue_create("m80np", DISPATCH_QUEUE_SERIAL);
    writeLine(@{ @"v" : @1, @"type" : @"hello", @"pid" : @(getpid()) });

    // Leave with the parent: its exit (kqueue NOTE_EXIT) or EOF on stdin.
    pid_t parent = getppid();
    dispatch_source_t ps = dispatch_source_create(DISPATCH_SOURCE_TYPE_PROC, (uintptr_t)parent, DISPATCH_PROC_EXIT, gQ);
    dispatch_source_set_event_handler(ps, ^{ exit(0); });
    dispatch_resume(ps);
    dispatch_source_t in = dispatch_source_create(DISPATCH_SOURCE_TYPE_READ, STDIN_FILENO, 0, gQ);
    dispatch_source_set_event_handler(in, ^{
        char buf[256];
        if (read(STDIN_FILENO, buf, sizeof buf) <= 0) exit(0);
    });
    dispatch_resume(in);
    if (getppid() != parent || parent == 1) exit(0);

    Register(gQ);
    for (NSString *sym in @[ @"kMRMediaRemoteNowPlayingInfoDidChangeNotification",
                             @"kMRMediaRemoteNowPlayingApplicationIsPlayingDidChangeNotification",
                             @"kMRMediaRemoteNowPlayingApplicationDidChangeNotification" ]) {
        CFStringRef *name = dlsym(mr, sym.UTF8String);
        [[NSNotificationCenter defaultCenter] addObserverForName:name ? (__bridge NSString *)*name : sym object:nil queue:nil
                                                      usingBlock:^(NSNotification *n) { dispatch_async(gQ, ^{ schedule(); }); }];
    }
    dispatch_async(gQ, ^{ refresh(); });
    dispatch_main(); // never returns
}

// DynaLoader XSUB entry point (void xs(pTHX_ CV*)); never returns to perl.
__attribute__((visibility("default"))) void m80np_xs(void *interp, void *cv) {
    (void)interp; (void)cv;
    @autoreleasepool { exit(helper_main()); }
}
