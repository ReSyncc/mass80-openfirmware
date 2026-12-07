/*
 * Host metrics pushed over system.STATS (docs/PROTOCOL.md "system (chan 1)").
 * Every field is optional: `present` says which ones the host sent in the latest STATS.
 * Plain data, no dependencies (shared by services, UI and the host unit tests).
 */
#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    M80_STAT_CPU = 1u << 0,
    M80_STAT_CPU_CORES = 1u << 1,
    M80_STAT_CPU_MHZ = 1u << 2,
    M80_STAT_CPU_TEMP = 1u << 3,
    M80_STAT_GPU = 1u << 4,
    M80_STAT_GPU_TEMP = 1u << 5,
    M80_STAT_GPU_MEM_USED = 1u << 6,
    M80_STAT_GPU_MEM_TOTAL = 1u << 7,
    M80_STAT_MEM_USED = 1u << 8,
    M80_STAT_MEM_TOTAL = 1u << 9,
    M80_STAT_NET_UP = 1u << 10,
    M80_STAT_NET_DOWN = 1u << 11,
    M80_STAT_TS = 1u << 12,
};

#define M80_STATS_MAX_CORES 64

typedef struct {
    uint32_t present;            /* M80_STAT_* bits */
    uint16_t cpu;                /* percent x10, 0..1000 */
    uint16_t gpu;                /* percent x10, 0..1000 */
    int32_t cpu_temp;            /* degC x10 */
    int32_t gpu_temp;            /* degC x10 */
    uint32_t cpu_mhz;
    uint32_t gpu_mem_used;       /* MiB */
    uint32_t gpu_mem_total;      /* MiB */
    uint32_t mem_used;           /* MiB */
    uint32_t mem_total;          /* MiB */
    uint64_t net_up;             /* bytes/s */
    uint64_t net_down;           /* bytes/s */
    uint64_t ts;                 /* unix ms */
    uint8_t n_cores;
    uint16_t cores[M80_STATS_MAX_CORES]; /* percent x10 */
} m80_stats_t;

#ifdef __cplusplus
}
#endif
