// cost <seconds> <pid> [pid...]: CPU time and wake-ups each process spends over a window, from
// proc_pid_rusage (RUSAGE_INFO_V4; same-user processes, no root needed). Prints, per pid: user+system CPU
// ms, % of one core, package idle wake-ups and interrupt wake-ups (both per second), resident size.
// Build: clang -O1 -o cost cost.c
#include <libproc.h>
#include <mach/mach_time.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <unistd.h>

static int sample(pid_t pid, struct rusage_info_v4 *ri) {
    return proc_pid_rusage(pid, RUSAGE_INFO_V4, (rusage_info_t *)ri);
}

int main(int argc, char **argv) {
    if (argc < 3) { fprintf(stderr, "usage: cost <seconds> <pid>...\n"); return 2; }
    double secs = atof(argv[1]);
    int n = argc - 2;
    struct rusage_info_v4 *a = calloc(n, sizeof *a), *b = calloc(n, sizeof *b);
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    for (int i = 0; i < n; i++)
        if (sample(atoi(argv[i + 2]), &a[i])) { perror(argv[i + 2]); return 1; }
    usleep((useconds_t)(secs * 1e6));
    for (int i = 0; i < n; i++) {
        if (sample(atoi(argv[i + 2]), &b[i])) { printf("pid %s: gone\n", argv[i + 2]); continue; }
        // ri_user_time / ri_system_time are in mach absolute time units.
        double cpu_ms = (double)((b[i].ri_user_time - a[i].ri_user_time) + (b[i].ri_system_time - a[i].ri_system_time)) * tb.numer / tb.denom / 1e6;
        printf("pid %-6s cpu %8.1f ms (%.3f %% of one core)  idle-wakeups %6.2f/s  intr-wakeups %6.2f/s  rss %.1f MB\n",
               argv[i + 2], cpu_ms, cpu_ms / (secs * 10.0),
               (double)(b[i].ri_pkg_idle_wkups - a[i].ri_pkg_idle_wkups) / secs,
               (double)(b[i].ri_interrupt_wkups - a[i].ri_interrupt_wkups) / secs,
               b[i].ri_resident_size / 1048576.0);
    }
    return 0;
}
