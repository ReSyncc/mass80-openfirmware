// mr_probe.m: what does the private MediaRemote framework give *this process* on this macOS?
//
// One source, three hosts (see run.sh):
//   * a plain CLI (`mr_probe <mode> ...`): an unbundled, ad-hoc-signed third-party process;
//   * a dylib loaded by /usr/bin/perl through DynaLoader (the "mediaremote-adapter" technique):
//     the same code running inside an Apple platform binary (com.apple.perl);
//   * any other host that can dlopen it and call `mrprobe_xs` (arguments in $MRPROBE_ARGS).
//
// Modes:
//   introspect           list the class methods of MRNowPlayingRequest and friends (no data read)
//   info                 one read through every read API (C functions and MRNowPlayingRequest)
//   watch <secs>         register for now-playing notifications, print each event + a re-read
//   cmd <name>           MRMediaRemoteSendCommand: play|pause|toggle|stop|next|previous
//
// Values (titles etc.) are redacted to their length unless MRPROBE_SHOW=1, so logs can be pasted
// into reports. MRPROBE_ART=<path> writes the artwork bytes there.
//
// Build: clang -fobjc-arc -framework Foundation [-dynamiclib] mr_probe.m -o ...

#import <Foundation/Foundation.h>
#import <dlfcn.h>
#import <objc/runtime.h>
#import <objc/message.h>
#import <mach/mach_time.h>

typedef void (^MRDictBlock)(CFDictionaryRef);
typedef void (^MRBoolBlock)(Boolean);
typedef void (^MRIntBlock)(int);
typedef void (^MRIdBlock)(id);

static void (*pGetInfo)(dispatch_queue_t, MRDictBlock);
static void (*pIsPlaying)(dispatch_queue_t, MRBoolBlock);
static void (*pGetPID)(dispatch_queue_t, MRIntBlock);
static void (*pGetClient)(dispatch_queue_t, MRIdBlock);
static CFStringRef (*pClientBundleId)(id);
static CFStringRef (*pClientParentBundleId)(id);
static void (*pRegister)(dispatch_queue_t);
static Boolean (*pSend)(int, CFDictionaryRef);
static void *gMR;

static BOOL gShow;
static double gT0;

static double now_s(void) {
    static mach_timebase_info_data_t tb;
    if (!tb.denom) mach_timebase_info(&tb);
    return (double)mach_absolute_time() * tb.numer / tb.denom / 1e9;
}

static NSString *redact(id v) {
    if (!v || v == [NSNull null]) return @"(null)";
    if ([v isKindOfClass:[NSString class]]) {
        NSString *s = v;
        return gShow ? [NSString stringWithFormat:@"\"%@\"", s]
                     : [NSString stringWithFormat:@"<string %lu chars>", (unsigned long)s.length];
    }
    if ([v isKindOfClass:[NSData class]]) {
        NSData *d = v;
        const uint8_t *b = d.bytes;
        NSString *kind = @"?";
        if (d.length > 3 && b[0] == 0xFF && b[1] == 0xD8) kind = @"jpeg";
        else if (d.length > 8 && b[0] == 0x89 && b[1] == 'P') kind = @"png";
        else if (d.length > 12 && memcmp(b + 4, "ftyp", 4) == 0) kind = @"heif/isobmff";
        else if (d.length > 4 && memcmp(b, "bplist", 6) == 0) kind = @"bplist";
        return [NSString stringWithFormat:@"<data %lu bytes, %@>", (unsigned long)d.length, kind];
    }
    if ([v isKindOfClass:[NSNumber class]] || [v isKindOfClass:[NSDate class]]) return [v description];
    return [NSString stringWithFormat:@"<%@>", NSStringFromClass([v class])];
}

static void emit(NSString *fmt, ...) NS_FORMAT_FUNCTION(1, 2);
static void emit(NSString *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    NSString *s = [[NSString alloc] initWithFormat:fmt arguments:ap];
    va_end(ap);
    printf("[%7.3f] %s\n", now_s() - gT0, s.UTF8String);
    fflush(stdout);
}

static BOOL load_mr(void) {
    gMR = dlopen("/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote", RTLD_NOW);
    if (!gMR) { emit(@"dlopen MediaRemote failed: %s", dlerror()); return NO; }
    pGetInfo = dlsym(gMR, "MRMediaRemoteGetNowPlayingInfo");
    pIsPlaying = dlsym(gMR, "MRMediaRemoteGetNowPlayingApplicationIsPlaying");
    pGetPID = dlsym(gMR, "MRMediaRemoteGetNowPlayingApplicationPID");
    pGetClient = dlsym(gMR, "MRMediaRemoteGetNowPlayingClient");
    pClientBundleId = dlsym(gMR, "MRNowPlayingClientGetBundleIdentifier");
    pClientParentBundleId = dlsym(gMR, "MRNowPlayingClientGetParentAppBundleIdentifier");
    pRegister = dlsym(gMR, "MRMediaRemoteRegisterForNowPlayingNotifications");
    pSend = dlsym(gMR, "MRMediaRemoteSendCommand");
    emit(@"symbols: GetNowPlayingInfo=%d IsPlaying=%d PID=%d Client=%d Register=%d SendCommand=%d",
         !!pGetInfo, !!pIsPlaying, !!pGetPID, !!pGetClient, !!pRegister, !!pSend);
    return YES;
}

static NSString *mr_const(const char *name) {
    CFStringRef *p = dlsym(gMR, name);
    return p ? (__bridge NSString *)*p : nil;
}

// Wait for an async MediaRemote callback, with a timeout so a withheld reply is visible.
#define WAIT(sem) (dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) == 0)

static void read_c_api(void) {
    dispatch_queue_t q = dispatch_queue_create("mrprobe", DISPATCH_QUEUE_SERIAL);
    __block dispatch_semaphore_t sem;

    if (pGetInfo) {
        sem = dispatch_semaphore_create(0);
        double t = now_s();
        pGetInfo(q, ^(CFDictionaryRef cf) {
            NSDictionary *d = (__bridge NSDictionary *)cf;
            emit(@"C GetNowPlayingInfo: %lu keys (%.1f ms)", (unsigned long)d.count, (now_s() - t) * 1e3);
            for (NSString *k in [d.allKeys sortedArrayUsingSelector:@selector(compare:)]) {
                NSString *shortk = [k stringByReplacingOccurrencesOfString:@"kMRMediaRemoteNowPlayingInfo" withString:@""];
                emit(@"    %@ = %@", shortk, redact(d[k]));
            }
            NSData *art = d[@"kMRMediaRemoteNowPlayingInfoArtworkData"];
            const char *artPath = getenv("MRPROBE_ART");
            if (art && artPath) [art writeToFile:@(artPath) atomically:NO];
            dispatch_semaphore_signal(sem);
        });
        if (!WAIT(sem)) emit(@"C GetNowPlayingInfo: no reply in 3 s");
    }
    if (pIsPlaying) {
        sem = dispatch_semaphore_create(0);
        pIsPlaying(q, ^(Boolean p) { emit(@"C GetNowPlayingApplicationIsPlaying: %d", p); dispatch_semaphore_signal(sem); });
        if (!WAIT(sem)) emit(@"C IsPlaying: no reply in 3 s");
    }
    if (pGetPID) {
        sem = dispatch_semaphore_create(0);
        pGetPID(q, ^(int pid) { emit(@"C GetNowPlayingApplicationPID: %d", pid); dispatch_semaphore_signal(sem); });
        if (!WAIT(sem)) emit(@"C PID: no reply in 3 s");
    }
    if (pGetClient) {
        sem = dispatch_semaphore_create(0);
        pGetClient(q, ^(id client) {
            NSString *bid = client && pClientBundleId ? (__bridge NSString *)pClientBundleId(client) : nil;
            NSString *pbid = client && pClientParentBundleId ? (__bridge NSString *)pClientParentBundleId(client) : nil;
            // Bundle ids are not private (they name the app, not the track): always shown.
            emit(@"C GetNowPlayingClient: %@ bundle=%@ parent=%@", client ? NSStringFromClass([client class]) : @"nil", bid, pbid);
            dispatch_semaphore_signal(sem);
        });
        if (!WAIT(sem)) emit(@"C Client: no reply in 3 s");
    }
}

static id msg0(id obj, const char *sel) {
    SEL s = sel_registerName(sel);
    if (!obj || ![obj respondsToSelector:s]) return nil;
    return ((id (*)(id, SEL))objc_msgSend)(obj, s);
}

static void read_objc_api(void) {
    Class R = objc_getClass("MRNowPlayingRequest");
    if (!R) { emit(@"ObjC: MRNowPlayingRequest class not present"); return; }
    double t = now_s();
    id item = msg0((id)R, "localNowPlayingItem");
    emit(@"ObjC +localNowPlayingItem: %@ (%.1f ms)", item ? NSStringFromClass([item class]) : @"nil", (now_s() - t) * 1e3);
    NSDictionary *npi = msg0(item, "nowPlayingInfo");
    if (npi) {
        emit(@"    nowPlayingInfo: %lu keys", (unsigned long)npi.count);
        for (NSString *k in [npi.allKeys sortedArrayUsingSelector:@selector(compare:)])
            emit(@"      %@ = %@", [k stringByReplacingOccurrencesOfString:@"kMRMediaRemoteNowPlayingInfo" withString:@""], redact(npi[k]));
    }
    id art = msg0(item, "artwork");
    NSData *artData = msg0(art, "imageData");
    NSArray *arts = msg0(item, "artworks");
    id meta = msg0(item, "metadata");
    emit(@"    artwork=%@ imageData=%@ artworks=%lu availableArtworkFormats=%@", art ? NSStringFromClass([art class]) : @"nil",
         redact(artData), (unsigned long)arts.count, msg0(item, "availableArtworkFormats"));
    SEL avail = sel_registerName("artworkAvailable");
    BOOL artAvail = meta && [meta respondsToSelector:avail] ? ((BOOL (*)(id, SEL))objc_msgSend)(meta, avail) : NO;
    emit(@"    metadata=%@ artworkAvailable=%d artworkURL=%@ artworkFileURL=%@ artworkMIMEType=%@", meta ? NSStringFromClass([meta class]) : @"nil",
         artAvail, redact([msg0(meta, "artworkURL") description]), redact([msg0(meta, "artworkFileURL") description]), msg0(meta, "artworkMIMEType"));
    const char *artPath = getenv("MRPROBE_ART");
    if (artData && artPath) [artData writeToFile:[@(artPath) stringByAppendingString:@".objc"] atomically:NO];
    id queue = msg0((id)R, "localPlaybackQueue");
    NSArray *qitems = msg0(queue, "contentItems");
    emit(@"ObjC +localPlaybackQueue: %@ contentItems=%lu first.artwork.imageData=%@", queue ? NSStringFromClass([queue class]) : @"nil",
         (unsigned long)qitems.count, redact(msg0(msg0(qitems.firstObject, "artwork"), "imageData")));
    id path = msg0((id)R, "localNowPlayingPlayerPath");
    id client = msg0(path, "client");
    emit(@"ObjC +localNowPlayingPlayerPath: %@ client=%@ bundle=%@ displayName=%@", path ? NSStringFromClass([path class]) : @"nil",
         client ? NSStringFromClass([client class]) : @"nil", msg0(client, "bundleIdentifier"), msg0(client, "displayName"));
    SEL isp = sel_registerName("localIsPlaying");
    if ([R respondsToSelector:isp]) emit(@"ObjC +localIsPlaying: %d", ((BOOL (*)(id, SEL))objc_msgSend)((id)R, isp));
    SEL pst = sel_registerName("localPlaybackState");
    if ([R respondsToSelector:pst]) emit(@"ObjC +localPlaybackState: %u", ((unsigned (*)(id, SEL))objc_msgSend)((id)R, pst));
    emit(@"ObjC +localLastPlayingDate: %@", msg0((id)R, "localLastPlayingDate"));
    NSArray *cmds = msg0((id)R, "localSupportedCommands");
    emit(@"ObjC +localSupportedCommands: %lu entries", (unsigned long)cmds.count);
}

static void introspect(void) {
    const char *names[] = {"MRNowPlayingRequest", "MRPlayerPath", "MRClient", "MRContentItem", "MRNowPlayingController", NULL};
    for (int i = 0; names[i]; i++) {
        Class c = objc_getClass(names[i]);
        if (!c) { emit(@"%s: absent", names[i]); continue; }
        unsigned n = 0;
        Method *m = class_copyMethodList(object_getClass(c), &n);
        NSMutableArray *sels = [NSMutableArray array];
        for (unsigned j = 0; j < n; j++) [sels addObject:NSStringFromSelector(method_getName(m[j]))];
        free(m);
        emit(@"%s: %u class methods: %@", names[i], n, [[sels sortedArrayUsingSelector:@selector(compare:)] componentsJoinedByString:@" "]);
    }
    // Instance methods that look artwork-related (the info dictionary may omit the bytes).
    const char *inames[] = {"MRContentItem", "MRContentItemMetadata", "MRArtwork", "MRPlaybackQueueRequest", NULL};
    for (int i = 0; inames[i]; i++) {
        Class c = objc_getClass(inames[i]);
        if (!c) { emit(@"%s: absent", inames[i]); continue; }
        unsigned n = 0;
        Method *m = class_copyMethodList(c, &n);
        NSMutableArray *sels = [NSMutableArray array];
        for (unsigned j = 0; j < n; j++) {
            NSString *s = NSStringFromSelector(method_getName(m[j]));
            if ([s.lowercaseString containsString:@"artwork"] || [s.lowercaseString containsString:@"image"]) [sels addObject:s];
        }
        free(m);
        emit(@"%s: %u instance methods, artwork/image ones: %@", inames[i], n, [[sels sortedArrayUsingSelector:@selector(compare:)] componentsJoinedByString:@" "]);
    }
}

static void watch(double secs) {
    if (!pRegister) { emit(@"no register function"); return; }
    dispatch_queue_t q = dispatch_get_main_queue();
    pRegister(q);
    NSArray *names = @[ @"kMRMediaRemoteNowPlayingInfoDidChangeNotification",
                        @"kMRMediaRemoteNowPlayingApplicationIsPlayingDidChangeNotification",
                        @"kMRMediaRemoteNowPlayingApplicationDidChangeNotification",
                        @"kMRMediaRemoteNowPlayingPlaybackQueueChangedNotification",
                        @"kMRMediaRemoteNowPlayingApplicationClientStateDidChange" ];
    for (NSString *sym in names) {
        NSString *n = mr_const(sym.UTF8String) ?: sym;
        [[NSNotificationCenter defaultCenter] addObserverForName:n object:nil queue:nil usingBlock:^(NSNotification *note) {
            emit(@"EVENT %@ userInfo keys=%@", [note.name stringByReplacingOccurrencesOfString:@"kMRMediaRemote" withString:@""],
                 [note.userInfo.allKeys componentsJoinedByString:@","]);
            if ([note.name containsString:@"InfoDidChange"]) dispatch_async(dispatch_get_global_queue(0, 0), ^{ read_c_api(); });
        }];
    }
    emit(@"watching for %.0f s", secs);
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:secs]];
}

static int command(NSString *name) {
    NSDictionary *map = @{ @"play" : @0, @"pause" : @1, @"toggle" : @2, @"stop" : @3, @"next" : @4, @"previous" : @5 };
    NSNumber *c = map[name];
    if (!c || !pSend) { emit(@"unknown command %@", name); return 2; }
    Boolean ok = pSend(c.intValue, NULL);
    emit(@"MRMediaRemoteSendCommand(%@=%@) -> %d", name, c, ok);
    // Give the XPC message time to leave before the process exits.
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.3]];
    return ok ? 0 : 1;
}

static int run(NSArray<NSString *> *args) {
    gT0 = now_s();
    gShow = getenv("MRPROBE_SHOW") && getenv("MRPROBE_SHOW")[0] == '1';
    emit(@"host: pid %d, %s", getpid(), getprogname());
    if (!load_mr()) return 1;
    NSString *mode = args.count ? args[0] : @"info";
    if ([mode isEqual:@"introspect"]) { introspect(); return 0; }
    if ([mode isEqual:@"info"]) { read_c_api(); read_objc_api(); return 0; }
    if ([mode isEqual:@"watch"]) { watch(args.count > 1 ? args[1].doubleValue : 30); return 0; }
    if ([mode isEqual:@"cmd"] && args.count > 1) return command(args[1]);
    if ([mode isEqual:@"presence"]) {
        // What an unentitled process can poll: which app owns now-playing (bundle id), once a second.
        double secs = args.count > 1 ? args[1].doubleValue : 60, worst = 0;
        Class R = objc_getClass("MRNowPlayingRequest");
        NSString *last = nil;
        for (int i = 0; i < (int)secs; i++) {
            double t = now_s();
            NSString *bid = msg0(msg0(msg0((id)R, "localNowPlayingPlayerPath"), "client"), "bundleIdentifier");
            worst = MAX(worst, now_s() - t);
            if (!(bid == last || [bid isEqual:last])) { emit(@"presence: %@", bid ?: @"(none)"); last = bid; }
            [NSThread sleepForTimeInterval:1.0];
        }
        emit(@"presence: worst call %.2f ms", worst * 1e3);
        return 0;
    }
    emit(@"usage: introspect | info | watch <secs> | cmd <play|pause|toggle|stop|next|previous>");
    return 2;
}

// DynaLoader XSUB entry point: void xs(pTHX_ CV*). Arguments come from $MRPROBE_ARGS (space separated).
__attribute__((visibility("default"))) void mrprobe_xs(void *interp, void *cv) {
    (void)interp; (void)cv;
    @autoreleasepool {
        const char *a = getenv("MRPROBE_ARGS");
        NSArray *args = a ? [@(a) componentsSeparatedByString:@" "] : @[];
        exit(run(args));
    }
}

#ifndef MRPROBE_DYLIB
int main(int argc, char **argv) {
    @autoreleasepool {
        NSMutableArray *args = [NSMutableArray array];
        for (int i = 1; i < argc; i++) [args addObject:@(argv[i])];
        return run(args);
    }
}
#endif
