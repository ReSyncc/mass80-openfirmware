// sound_probe: what the public CoreAudio API tells an ordinary process about the computer's sound, for the sound
// contract (docs/research/sound.md, docs/contracts/sound/). Build and run with ../run.sh.
//
//   sound_probe info            default devices; per device: transport, streams, output and input volume and mute
//                               (present, settable, value), running somewhere
//   sound_probe procs           the HAL's process objects: pid, bundle id, running input / output, devices used
//   sound_probe watch <secs>    listener blocks (no polling) on the system object, the default output device and
//                               every device with input streams; prints each callback; at the end this process's
//                               own CPU time and wake-ups over the window, measured after the listeners were added
//   sound_probe idle <secs>     the same measurement with one read and no listener (the baseline)
//   sound_probe watchfn <secs>  function-pointer listeners (AudioObjectAddPropertyListener, no blocks) on the system
//                               object with no run loop anywhere: delivered, and on which thread
//   sound_probe same-volume     THE ONLY WRITE: the default output's virtual main volume set to the exact value just
//   sound_probe same-mute       read (same-mute: its mute), only if the property exists and reports settable
//
// Hard rules: never opens a stream (no IO proc, no AudioUnit), never sets a value other than the one just read,
// never touches the default device or any other setting. Names and bundle ids print as their byte length unless
// SOUND_PROBE_SHOW=1 (a device name can carry a person's name).
#include <AudioToolbox/AudioToolbox.h>
#include <CoreAudio/CoreAudio.h>
#include <CoreFoundation/CoreFoundation.h>
#include <dispatch/dispatch.h>
#include <libproc.h>
#include <mach/mach_time.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <unistd.h>

static int g_show;
static dispatch_queue_t g_q;
static uint64_t g_t0_ns;

static AudioObjectPropertyAddress A(AudioObjectPropertySelector s, AudioObjectPropertyScope sc,
                                    AudioObjectPropertyElement el) {
    AudioObjectPropertyAddress a = {s, sc, el};
    return a;
}

static const char *cc(UInt32 v, char b[5]) {
    for (int i = 0; i < 4; i++) {
        char c = (char)((v >> (24 - 8 * i)) & 0xff);
        b[i] = (c >= 32 && c < 127) ? c : '.';
    }
    b[4] = 0;
    return b;
}

static double now_s(void) {
    struct timeval tv;
    gettimeofday(&tv, NULL);
    return tv.tv_sec + tv.tv_usec / 1e6;
}

static void put_text(const char *label, CFStringRef s) {
    if (!s) {
        printf(" %s=null", label);
        return;
    }
    char buf[1024];
    if (!CFStringGetCString(s, buf, sizeof buf, kCFStringEncodingUTF8)) buf[0] = 0;
    if (g_show)
        printf(" %s=\"%s\"", label, buf);
    else
        printf(" %s=<%zu bytes%s>", label, strlen(buf), strncmp(buf, "com.apple.", 10) == 0 ? ", com.apple." : "");
}

static CFStringRef get_cfstr(AudioObjectID o, AudioObjectPropertySelector sel) {
    AudioObjectPropertyAddress a = A(sel, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain);
    if (!AudioObjectHasProperty(o, &a)) return NULL;
    CFStringRef s = NULL;
    UInt32 n = sizeof s;
    if (AudioObjectGetPropertyData(o, &a, 0, NULL, &n, &s) != noErr) return NULL;
    return s;
}

static int get_u32(AudioObjectID o, AudioObjectPropertyAddress a, UInt32 *v) {
    if (!AudioObjectHasProperty(o, &a)) return 0;
    UInt32 n = sizeof *v;
    return AudioObjectGetPropertyData(o, &a, 0, NULL, &n, v) == noErr;
}

static AudioObjectID default_dev(AudioObjectPropertySelector sel) {
    AudioObjectID d = kAudioObjectUnknown;
    AudioObjectPropertyAddress a = A(sel, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain);
    UInt32 n = sizeof d;
    AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, NULL, &n, &d);
    return d;
}

static UInt32 n_streams(AudioObjectID d, AudioObjectPropertyScope sc) {
    AudioObjectPropertyAddress a = A(kAudioDevicePropertyStreams, sc, kAudioObjectPropertyElementMain);
    UInt32 n = 0;
    if (AudioObjectGetPropertyDataSize(d, &a, 0, NULL, &n) != noErr) return 0;
    return n / sizeof(AudioStreamID);
}

static UInt32 list(AudioObjectID o, AudioObjectPropertyAddress a, AudioObjectID **out) {
    UInt32 n = 0;
    *out = NULL;
    if (!AudioObjectHasProperty(o, &a) || AudioObjectGetPropertyDataSize(o, &a, 0, NULL, &n) != noErr || n == 0)
        return 0;
    *out = malloc(n);
    if (AudioObjectGetPropertyData(o, &a, 0, NULL, &n, *out) != noErr) {
        free(*out);
        *out = NULL;
        return 0;
    }
    return n / sizeof(AudioObjectID);
}

/* One control: absent, or its value and whether the HAL says it is settable. */
static void ctl(const char *label, AudioObjectID d, AudioObjectPropertySelector sel, AudioObjectPropertyScope sc,
                AudioObjectPropertyElement el, int is_float) {
    AudioObjectPropertyAddress a = A(sel, sc, el);
    if (!AudioObjectHasProperty(d, &a)) {
        printf(" %s=absent", label);
        return;
    }
    Boolean w = false;
    OSStatus sw = AudioObjectIsPropertySettable(d, &a, &w);
    if (is_float) {
        Float32 v = -1;
        UInt32 n = sizeof v;
        OSStatus s = AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &v);
        if (s) printf(" %s=err%d", label, (int)s);
        else printf(" %s=%.4f", label, v);
    } else {
        UInt32 v = 0;
        UInt32 n = sizeof v;
        OSStatus s = AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &v);
        if (s) printf(" %s=err%d", label, (int)s);
        else printf(" %s=%u", label, (unsigned)v);
    }
    if (sw) printf("(settable?err%d)", (int)sw);
    else printf("(%s)", w ? "settable" : "read-only");
}

static void scope_controls(AudioObjectID d, AudioObjectPropertyScope sc) {
    ctl("vmvc", d, kAudioHardwareServiceDeviceProperty_VirtualMainVolume, sc, kAudioObjectPropertyElementMain, 1);
    ctl("volm[main]", d, kAudioDevicePropertyVolumeScalar, sc, kAudioObjectPropertyElementMain, 1);
    ctl("volm[1]", d, kAudioDevicePropertyVolumeScalar, sc, 1, 1);
    ctl("volm[2]", d, kAudioDevicePropertyVolumeScalar, sc, 2, 1);
    ctl("mute[main]", d, kAudioDevicePropertyMute, sc, kAudioObjectPropertyElementMain, 0);
    ctl("mute[1]", d, kAudioDevicePropertyMute, sc, 1, 0);
}

static void describe(AudioObjectID d, AudioObjectID dout, AudioObjectID din, AudioObjectID dsys) {
    char b[5];
    UInt32 tt = 0, alive = 0, run = 0, hidden = 0;
    get_u32(d, A(kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &tt);
    get_u32(d, A(kAudioDevicePropertyDeviceIsAlive, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &alive);
    int has_run = get_u32(d, A(kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioObjectPropertyScopeGlobal,
                               kAudioObjectPropertyElementMain), &run);
    get_u32(d, A(kAudioDevicePropertyIsHidden, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &hidden);
    UInt32 no = n_streams(d, kAudioObjectPropertyScopeOutput), ni = n_streams(d, kAudioObjectPropertyScopeInput);
    printf("dev %u%s%s%s transport=%s out-streams=%u in-streams=%u alive=%u hidden=%u running-somewhere=%s",
           (unsigned)d, d == dout ? " [default-out]" : "", d == din ? " [default-in]" : "",
           d == dsys ? " [system-out]" : "", cc(tt, b), (unsigned)no, (unsigned)ni, (unsigned)alive, (unsigned)hidden,
           has_run ? (run ? "1" : "0") : "absent");
    CFStringRef name = get_cfstr(d, kAudioObjectPropertyName);
    put_text("name", name);
    if (name) CFRelease(name);
    printf("\n");
    if (no) {
        printf("  out:");
        scope_controls(d, kAudioObjectPropertyScopeOutput);
        printf("\n");
    }
    if (ni) {
        printf("  in: ");
        scope_controls(d, kAudioObjectPropertyScopeInput);
        printf("\n");
    }
}

static int cmd_info(void) {
    AudioObjectID dout = default_dev(kAudioHardwarePropertyDefaultOutputDevice);
    AudioObjectID din = default_dev(kAudioHardwarePropertyDefaultInputDevice);
    AudioObjectID dsys = default_dev(kAudioHardwarePropertyDefaultSystemOutputDevice);
    printf("default-out=%u default-in=%u system-out=%u\n", (unsigned)dout, (unsigned)din, (unsigned)dsys);
    UInt32 active = 99;
    int has_active = get_u32(kAudioObjectSystemObject,
                             A(kAudioHardwarePropertyUserSessionIsActiveOrHeadless, kAudioObjectPropertyScopeGlobal,
                               kAudioObjectPropertyElementMain), &active);
    printf("user-session-active-or-headless=%s\n", has_active ? (active ? "1" : "0") : "absent");
    AudioObjectID *devs;
    UInt32 n = list(kAudioObjectSystemObject,
                    A(kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &devs);
    printf("devices=%u\n", (unsigned)n);
    for (UInt32 i = 0; i < n; i++) describe(devs[i], dout, din, dsys);
    free(devs);
    return 0;
}

static int cmd_procs(void) {
    AudioObjectID *ps;
    UInt32 n = list(kAudioObjectSystemObject,
                    A(kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeGlobal,
                      kAudioObjectPropertyElementMain), &ps);
    printf("process-objects=%u\n", (unsigned)n);
    UInt32 running_in = 0, running_out = 0;
    for (UInt32 i = 0; i < n; i++) {
        pid_t pid = -1;
        UInt32 sz = sizeof pid;
        AudioObjectPropertyAddress a = A(kAudioProcessPropertyPID, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain);
        AudioObjectGetPropertyData(ps[i], &a, 0, NULL, &sz, &pid);
        UInt32 r = 0, ri = 0, ro = 0;
        get_u32(ps[i], A(kAudioProcessPropertyIsRunning, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &r);
        get_u32(ps[i], A(kAudioProcessPropertyIsRunningInput, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &ri);
        get_u32(ps[i], A(kAudioProcessPropertyIsRunningOutput, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &ro);
        running_in += ri;
        running_out += ro;
        AudioObjectID *din, *dout;
        UInt32 nin = list(ps[i], A(kAudioProcessPropertyDevices, kAudioObjectPropertyScopeInput, kAudioObjectPropertyElementMain), &din);
        UInt32 nout = list(ps[i], A(kAudioProcessPropertyDevices, kAudioObjectPropertyScopeOutput, kAudioObjectPropertyElementMain), &dout);
        printf("proc obj=%u pid=%d%s running=%u in=%u out=%u in-devs=[", (unsigned)ps[i], (int)pid,
               pid == getpid() ? " (this probe)" : "", (unsigned)r, (unsigned)ri, (unsigned)ro);
        for (UInt32 k = 0; k < nin; k++) printf("%s%u", k ? "," : "", (unsigned)din[k]);
        printf("] out-devs=[");
        for (UInt32 k = 0; k < nout; k++) printf("%s%u", k ? "," : "", (unsigned)dout[k]);
        printf("]");
        CFStringRef bid = get_cfstr(ps[i], kAudioProcessPropertyBundleID);
        put_text("bundle", bid);
        if (bid) CFRelease(bid);
        printf("\n");
        free(din);
        free(dout);
    }
    printf("summary: %u process objects, %u running input, %u running output\n", (unsigned)n, (unsigned)running_in,
           (unsigned)running_out);
    free(ps);
    return 0;
}

/* ---- listeners -------------------------------------------------------------------------------------------- */

static void say(const char *what, AudioObjectID o, UInt32 n, const AudioObjectPropertyAddress *as) {
    char b[5], c[5];
    for (UInt32 i = 0; i < n; i++) {
        printf("[%7.3f] %s obj=%u sel=%s scope=%s el=%u", now_s() - g_t0_ns / 1e9, what, (unsigned)o,
               cc(as[i].mSelector, b), cc(as[i].mScope, c), (unsigned)as[i].mElement);
        AudioObjectPropertyAddress a = as[i];
        if (a.mSelector == kAudioHardwareServiceDeviceProperty_VirtualMainVolume || a.mSelector == kAudioDevicePropertyVolumeScalar) {
            Float32 v = -1;
            UInt32 sz = sizeof v;
            if (AudioObjectGetPropertyData(o, &a, 0, NULL, &sz, &v) == noErr) printf(" value=%.4f", v);
        } else if (a.mSelector == kAudioDevicePropertyMute || a.mSelector == kAudioDevicePropertyDeviceIsRunningSomewhere ||
                   a.mSelector == kAudioHardwarePropertyDefaultOutputDevice ||
                   a.mSelector == kAudioHardwarePropertyDefaultInputDevice) {
            UInt32 v = 0;
            UInt32 sz = sizeof v;
            if (AudioObjectGetPropertyData(o, &a, 0, NULL, &sz, &v) == noErr) printf(" value=%u", (unsigned)v);
        }
        printf("\n");
        fflush(stdout);
    }
}

static int add_listener(const char *what, AudioObjectID o, AudioObjectPropertySelector sel, AudioObjectPropertyScope sc) {
    AudioObjectPropertyAddress a = A(sel, sc, kAudioObjectPropertyElementMain);
    if (!AudioObjectHasProperty(o, &a)) return 0;
    char b[5];
    const char *w = what;
    OSStatus s = AudioObjectAddPropertyListenerBlock(o, &a, g_q, ^(UInt32 n, const AudioObjectPropertyAddress *as) {
      say(w, o, n, as);
    });
    printf("listener %s obj=%u sel=%s: %s\n", what, (unsigned)o, cc(sel, b), s ? "FAILED" : "ok");
    return s == noErr;
}

static void rusage_now(struct rusage_info_v4 *ri) { proc_pid_rusage(getpid(), RUSAGE_INFO_V4, (rusage_info_t *)ri); }

static void report(const struct rusage_info_v4 *a, const struct rusage_info_v4 *b, double secs) {
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    double cpu_ms = (double)((b->ri_user_time - a->ri_user_time) + (b->ri_system_time - a->ri_system_time)) * tb.numer /
                    tb.denom / 1e6;
    printf("cost over %.0f s: cpu %.2f ms (%.4f %% of one core, %.3f ms/min), idle-wakeups %.3f/s, "
           "interrupt-wakeups %.3f/s, rss %.1f MB\n",
           secs, cpu_ms, cpu_ms / (secs * 10.0), cpu_ms * 60.0 / secs,
           (double)(b->ri_pkg_idle_wkups - a->ri_pkg_idle_wkups) / secs,
           (double)(b->ri_interrupt_wkups - a->ri_interrupt_wkups) / secs, b->ri_resident_size / 1048576.0);
}

static int cmd_watch(double secs, int with_listeners) {
    g_q = dispatch_queue_create("sound_probe", DISPATCH_QUEUE_SERIAL);
    struct timeval tv;
    gettimeofday(&tv, NULL);
    g_t0_ns = (uint64_t)tv.tv_sec * 1000000000ull + (uint64_t)tv.tv_usec * 1000ull;
    AudioObjectID dout = default_dev(kAudioHardwarePropertyDefaultOutputDevice);
    int n = 0;
    if (with_listeners) {
        AudioObjectID sys = kAudioObjectSystemObject;
        n += add_listener("system", sys, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal);
        n += add_listener("system", sys, kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal);
        n += add_listener("system", sys, kAudioHardwarePropertyDefaultInputDevice, kAudioObjectPropertyScopeGlobal);
        n += add_listener("system", sys, kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeGlobal);
        n += add_listener("out", dout, kAudioHardwareServiceDeviceProperty_VirtualMainVolume, kAudioObjectPropertyScopeOutput);
        n += add_listener("out", dout, kAudioDevicePropertyMute, kAudioObjectPropertyScopeOutput);
        n += add_listener("out", dout, kAudioDevicePropertyDeviceIsAlive, kAudioObjectPropertyScopeGlobal);
        AudioObjectID *devs;
        UInt32 nd = list(sys, A(kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &devs);
        for (UInt32 i = 0; i < nd; i++) {
            if (!n_streams(devs[i], kAudioObjectPropertyScopeInput)) continue;
            n += add_listener("in", devs[i], kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioObjectPropertyScopeGlobal);
            n += add_listener("in", devs[i], kAudioDevicePropertyMute, kAudioObjectPropertyScopeInput);
            n += add_listener("in", devs[i], kAudioHardwareServiceDeviceProperty_VirtualMainVolume, kAudioObjectPropertyScopeInput);
        }
        free(devs);
        /* every process object's "running input" flag: how an app using the microphone could be named */
        AudioObjectID *ps;
        UInt32 np = list(sys, A(kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &ps);
        int okp = 0;
        for (UInt32 i = 0; i < np; i++) {
            AudioObjectPropertyAddress a = A(kAudioProcessPropertyIsRunningInput, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain);
            AudioObjectID o = ps[i];
            if (AudioObjectAddPropertyListenerBlock(o, &a, g_q, ^(UInt32 k, const AudioObjectPropertyAddress *as) {
                  say("proc", o, k, as);
                }) == noErr)
                okp++;
        }
        printf("listener proc piri on %d of %u process objects\n", okp, (unsigned)np);
        n += okp;
        free(ps);
    } else {
        UInt32 v = 0;
        get_u32(dout, A(kAudioDevicePropertyDeviceIsAlive, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &v);
        printf("baseline: one read (default-out alive=%u), no listener\n", (unsigned)v);
    }
    printf("listeners installed: %d; watching %.0f s\n", n, secs);
    fflush(stdout);
    usleep(500000); /* let the HAL's own start-up settle before measuring */
    struct rusage_info_v4 a, b;
    rusage_now(&a);
    double t = now_s();
    usleep((useconds_t)(secs * 1e6));
    rusage_now(&b);
    report(&a, &b, now_s() - t);
    return 0;
}

/* ---- function-pointer listeners (what a Rust FFI without blocks would use) -------------------------------------
 * AudioObjectAddPropertyListener with a C callback, the main thread only sleeping (no CFRunLoop runs anywhere in this
 * process): are notifications delivered, and on which thread? */

static OSStatus fn_listener(AudioObjectID o, UInt32 n, const AudioObjectPropertyAddress *as, void *ctx) {
    (void)ctx;
    say(pthread_main_np() ? "fn(main thread)" : "fn(other thread)", o, n, as);
    return noErr;
}

static int cmd_watchfn(double secs) {
    struct timeval tv;
    gettimeofday(&tv, NULL);
    g_t0_ns = (uint64_t)tv.tv_sec * 1000000000ull + (uint64_t)tv.tv_usec * 1000ull;
    AudioObjectPropertyAddress a[] = {
        A(kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain),
        A(kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain),
        A(kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain),
    };
    for (unsigned i = 0; i < sizeof a / sizeof a[0]; i++) {
        char b[5];
        OSStatus s = AudioObjectAddPropertyListener(kAudioObjectSystemObject, &a[i], fn_listener, NULL);
        printf("fn listener system sel=%s: %s\n", cc(a[i].mSelector, b), s ? "FAILED" : "ok");
    }
    printf("main thread sleeping %.0f s, no run loop\n", secs);
    fflush(stdout);
    usleep((useconds_t)(secs * 1e6));
    return 0;
}

/* ---- the one write: the value just read, set again ------------------------------------------------------------ */

static int cmd_same(int mute) {
    g_q = dispatch_queue_create("sound_probe", DISPATCH_QUEUE_SERIAL);
    AudioObjectID d = default_dev(kAudioHardwarePropertyDefaultOutputDevice);
    AudioObjectPropertyAddress a = A(mute ? kAudioDevicePropertyMute : kAudioHardwareServiceDeviceProperty_VirtualMainVolume,
                                     kAudioObjectPropertyScopeOutput, kAudioObjectPropertyElementMain);
    const char *what = mute ? "mute" : "vmvc";
    if (!AudioObjectHasProperty(d, &a)) {
        printf("default-out %u has no %s: not exercised\n", (unsigned)d, what);
        return 0;
    }
    Boolean w = false;
    OSStatus s = AudioObjectIsPropertySettable(d, &a, &w);
    if (s || !w) {
        printf("default-out %u %s settable=%d (status %d): not exercised\n", (unsigned)d, what, (int)w, (int)s);
        return 0;
    }
    struct timeval tv;
    gettimeofday(&tv, NULL);
    g_t0_ns = (uint64_t)tv.tv_sec * 1000000000ull + (uint64_t)tv.tv_usec * 1000ull;
    AudioObjectAddPropertyListenerBlock(d, &a, g_q, ^(UInt32 n, const AudioObjectPropertyAddress *as) {
      say("listener", d, n, as);
    });
    if (mute) {
        UInt32 v = 0, v2 = 99, sz = sizeof v;
        s = AudioObjectGetPropertyData(d, &a, 0, NULL, &sz, &v);
        if (s) { printf("read failed %d: not exercised\n", (int)s); return 1; }
        printf("[%7.3f] read mute=%u; setting the same value\n", now_s() - g_t0_ns / 1e9, (unsigned)v);
        s = AudioObjectSetPropertyData(d, &a, 0, NULL, sizeof v, &v);
        printf("[%7.3f] set status=%d\n", now_s() - g_t0_ns / 1e9, (int)s);
        usleep(1000000);
        sz = sizeof v2;
        AudioObjectGetPropertyData(d, &a, 0, NULL, &sz, &v2);
        printf("read back mute=%u (%s)\n", (unsigned)v2, v2 == v ? "unchanged" : "CHANGED");
    } else {
        Float32 v = -1, v2 = -2;
        UInt32 sz = sizeof v;
        s = AudioObjectGetPropertyData(d, &a, 0, NULL, &sz, &v);
        if (s) { printf("read failed %d: not exercised\n", (int)s); return 1; }
        printf("[%7.3f] read vmvc=%.6f; setting the same value\n", now_s() - g_t0_ns / 1e9, v);
        s = AudioObjectSetPropertyData(d, &a, 0, NULL, sizeof v, &v);
        printf("[%7.3f] set status=%d\n", now_s() - g_t0_ns / 1e9, (int)s);
        usleep(1000000);
        sz = sizeof v2;
        AudioObjectGetPropertyData(d, &a, 0, NULL, &sz, &v2);
        printf("read back vmvc=%.6f (%s)\n", v2, memcmp(&v, &v2, sizeof v) == 0 ? "identical bits" : "DIFFERENT");
    }
    return 0;
}

int main(int argc, char **argv) {
    const char *e = getenv("SOUND_PROBE_SHOW");
    g_show = e && *e == '1';
    const char *m = argc > 1 ? argv[1] : "";
    if (!strcmp(m, "info")) return cmd_info();
    if (!strcmp(m, "procs")) return cmd_procs();
    if (!strcmp(m, "watch")) return cmd_watch(argc > 2 ? atof(argv[2]) : 30, 1);
    if (!strcmp(m, "idle")) return cmd_watch(argc > 2 ? atof(argv[2]) : 30, 0);
    if (!strcmp(m, "watchfn")) return cmd_watchfn(argc > 2 ? atof(argv[2]) : 10);
    if (!strcmp(m, "same-volume")) return cmd_same(0);
    if (!strcmp(m, "same-mute")) return cmd_same(1);
    fprintf(stderr, "usage: sound_probe info | procs | watch <secs> | idle <secs> | watchfn <secs> | same-volume | same-mute\n");
    return 2;
}
