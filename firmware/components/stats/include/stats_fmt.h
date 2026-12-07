/* Human-readable formatting of host metrics for the stats screen. Pure C (host-tested). */
#pragma once
#include <stddef.h>
#include <stdint.h>
#include "m80_stats.h"

#ifdef __cplusplus
extern "C" {
#endif

#define M80_FMT_NONE "--"   /* shown for metrics the host did not send */
#define M80_FMT_LEN 24

void m80_fmt_percent_x10(char *buf, size_t n, uint32_t v);         /* 123 -> "12.3%" */
void m80_fmt_temp_x10(char *buf, size_t n, int32_t v);             /* 455 -> "45.5°C" */
void m80_fmt_mhz(char *buf, size_t n, uint32_t mhz);               /* 800 -> "800 MHz", 3200 -> "3.20 GHz" */
void m80_fmt_mem_mib(char *buf, size_t n, uint32_t used, uint32_t total); /* "7.9 / 32.0 GB" */
void m80_fmt_rate(char *buf, size_t n, uint64_t bytes_per_s);      /* "1.0 MB/s" (binary multiples) */

/** Every string shown on the stats screen, M80_FMT_NONE where the metric is missing. */
typedef struct {
    char cpu[M80_FMT_LEN];
    char gpu[M80_FMT_LEN];
    char cpu_mhz[M80_FMT_LEN];
    char cpu_temp[M80_FMT_LEN];
    char gpu_temp[M80_FMT_LEN];
    char mem[M80_FMT_LEN];
    char net_up[M80_FMT_LEN];
    char net_down[M80_FMT_LEN];
    int cpu_bar;   /* 0..100 for bar widgets, -1 if missing */
    int gpu_bar;
    int mem_bar;
} m80_stats_text_t;

void m80_stats_format(const m80_stats_t *s, m80_stats_text_t *t);

#ifdef __cplusplus
}
#endif
