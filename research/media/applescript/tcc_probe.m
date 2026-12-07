// tcc_probe.m: which consent-gated paths could this process use, asked WITHOUT showing any prompt.
//
//   * Apple Events / Automation per target app: AEDeterminePermissionToAutomateTarget(..., askUserIfNeeded = false)
//       0      granted          -1743 denied (errAEEventNotPermitted)
//       -1744  would prompt     -600  target not running (procNotFound; consent cannot be read then)
//   * Accessibility (AXIsProcessTrusted), PostEvent (CGPreflightPostEventAccess: needed to synthesize media keys),
//     ListenEvent (CGPreflightListenEventAccess).
// TCC attributes all of these to the *responsible* process (the app that launched this one, e.g. the
// terminal), so the answers describe that app, not a future m80d launch agent.
//
// Build: clang -fobjc-arc -framework Foundation -framework CoreServices -framework ApplicationServices tcc_probe.m

#import <Foundation/Foundation.h>
#import <CoreServices/CoreServices.h>
#import <ApplicationServices/ApplicationServices.h>

static const char *meaning(OSStatus s) {
    switch (s) {
        case noErr: return "granted";
        case errAEEventNotPermitted: return "denied";
        case errAEEventWouldRequireUserConsent: return "would prompt (not asked)";
        case procNotFound: return "target not running (unknown)";
        default: return "other";
    }
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IOLBF, 0);
    @autoreleasepool {
        NSArray *targets = argc > 1 ? [[NSProcessInfo processInfo].arguments subarrayWithRange:NSMakeRange(1, argc - 1)] : @[
            @"com.apple.Music", @"com.spotify.client", @"com.apple.Safari", @"com.google.Chrome", @"com.brave.Browser",
            @"org.mozilla.firefox", @"org.videolan.vlc", @"com.apple.QuickTimePlayerX", @"com.apple.podcasts", @"com.apple.TV",
            @"com.apple.systemevents"
        ];
        for (NSString *bid in targets) {
            NSAppleEventDescriptor *t = [NSAppleEventDescriptor descriptorWithBundleIdentifier:bid];
            OSStatus s = AEDeterminePermissionToAutomateTarget(t.aeDesc, typeWildCard, typeWildCard, false);
            printf("AppleEvents -> %-28s %6d  %s\n", bid.UTF8String, (int)s, meaning(s));
        }
        printf("AXIsProcessTrusted (Accessibility)        %d\n", AXIsProcessTrusted());
        printf("CGPreflightPostEventAccess (media keys)    %d\n", CGPreflightPostEventAccess());
        printf("CGPreflightListenEventAccess               %d\n", CGPreflightListenEventAccess());
    }
    return 0;
}
