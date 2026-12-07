// mediakey <play|next|previous>: synthesize one hardware media key press (NX_SYSDEFINED, subtype 8), which
// the system routes to the now-playing app, exactly like the keyboard's own media keys. Needs the
// PostEvent (Accessibility) TCC grant for the responsible process; refuses to run without it rather
// than triggering a request. Transport only: there is no read side.
// Build: clang -fobjc-arc -framework AppKit mediakey.m
#import <AppKit/AppKit.h>

static void post(int key, BOOL down) {
    NSEvent *e = [NSEvent otherEventWithType:NSEventTypeSystemDefined location:NSZeroPoint
                               modifierFlags:(down ? 0xA00 : 0xB00) timestamp:0 windowNumber:0 context:nil
                                     subtype:8 data1:((key << 16) | ((down ? 0xA : 0xB) << 8)) data2:-1];
    CGEventPost(kCGHIDEventTap, e.CGEvent);
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (!CGPreflightPostEventAccess()) { printf("no PostEvent access: not posting (and not asking)\n"); return 1; }
        NSDictionary *keys = @{ @"play" : @16 /* NX_KEYTYPE_PLAY */, @"next" : @17, @"previous" : @18 };
        NSNumber *k = argc > 1 ? keys[@(argv[1])] : nil;
        if (!k) { printf("usage: mediakey play|next|previous\n"); return 2; }
        post(k.intValue, YES);
        post(k.intValue, NO);
        printf("posted media key %s\n", argv[1]);
    }
    return 0;
}
