// tcc_status: the microphone consent state of this process's responsible app, read WITHOUT asking
// (+[AVCaptureDevice authorizationStatusForMediaType:] never prompts; only requestAccess... would). Run it before and
// after the other probes: an unchanged "not determined" shows that nothing here asked for the microphone.
#import <AVFoundation/AVFoundation.h>
#include <stdio.h>

int main(void) {
    @autoreleasepool {
        AVAuthorizationStatus s = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
        const char *t = s == AVAuthorizationStatusNotDetermined ? "not determined"
                        : s == AVAuthorizationStatusRestricted  ? "restricted"
                        : s == AVAuthorizationStatusDenied      ? "denied"
                        : s == AVAuthorizationStatusAuthorized  ? "authorized"
                                                                : "unknown";
        printf("microphone consent (responsible app): %s (%ld)\n", t, (long)s);
    }
    return 0;
}
