// dnc_observe <seconds> [name...]: print distributed notifications as they arrive (no Apple Events, no
// consent). Default names are the per-app now-playing broadcasts: Music (and the old iTunes name), Spotify,
// VLC. "all" observes every distributed notification (nil name) to discover what an app posts.
// userInfo values are redacted to their type/length unless DNC_SHOW=1.
// Build: clang -fobjc-arc -framework Foundation dnc_observe.m
#import <Foundation/Foundation.h>

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IOLBF, 0);
    @autoreleasepool {
        double secs = argc > 1 ? atof(argv[1]) : 30;
        BOOL show = getenv("DNC_SHOW") && getenv("DNC_SHOW")[0] == '1';
        NSMutableArray *names = [NSMutableArray array];
        for (int i = 2; i < argc; i++) [names addObject:@(argv[i])];
        if (!names.count) [names addObjectsFromArray:@[ @"com.apple.Music.playerInfo", @"com.apple.iTunes.playerInfo",
                                                        @"com.spotify.client.PlaybackStateChanged", @"org.videolan.vlc.playerInfo" ]];
        NSDate *t0 = [NSDate date];
        NSDistributedNotificationCenter *c = [NSDistributedNotificationCenter defaultCenter];
        for (NSString *n in names) {
            [c addObserverForName:[n isEqual:@"all"] ? nil : n object:nil queue:nil usingBlock:^(NSNotification *note) {
                NSMutableArray *kv = [NSMutableArray array];
                for (NSString *k in note.userInfo) {
                    id v = note.userInfo[k];
                    NSString *d = show ? [v description]
                                : [v isKindOfClass:[NSString class]] ? [NSString stringWithFormat:@"<%lu chars>", (unsigned long)[v length]]
                                                                       : [v isKindOfClass:[NSNumber class]] ? [v description] : NSStringFromClass([v class]);
                    [kv addObject:[NSString stringWithFormat:@"%@=%@", k, d]];
                }
                printf("[%7.3f] %s object=%s {%s}\n", -t0.timeIntervalSinceNow, note.name.UTF8String,
                       [note.object description].UTF8String ?: "-", [kv componentsJoinedByString:@", "].UTF8String);
            }];
        }
        printf("observing %s for %.0f s\n", [names componentsJoinedByString:@" "].UTF8String, secs);
        [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:secs]];
    }
    return 0;
}
