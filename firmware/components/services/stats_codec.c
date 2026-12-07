#include "stats_codec.h"
#include <stddef.h>
#include <string.h>

/* Read any CBOR number as an int64 (floats truncated toward zero, saturated). */
static bool get_num(m80_cbor_item_t it, int64_t *out)
{
    if (m80_cbor_get_int(it, out)) return true;
    uint64_t u;
    if (m80_cbor_get_uint(it, &u)) { /* > INT64_MAX */
        *out = INT64_MAX;
        return true;
    }
    double d;
    if (m80_cbor_get_double(it, &d)) {
        if (d != d) return false; /* NaN */
        if (d >= 9.2e18) *out = INT64_MAX;
        else if (d <= -9.2e18) *out = INT64_MIN;
        else *out = (int64_t)d;
        return true;
    }
    if (m80_cbor_type(it) == M80_CBOR_NINT) { /* below INT64_MIN */
        *out = INT64_MIN;
        return true;
    }
    return false;
}

static int64_t clamp(int64_t v, int64_t lo, int64_t hi) { return v < lo ? lo : (v > hi ? hi : v); }

typedef enum { F_U16_PCT, F_I32, F_U32, F_U64 } ftype_t;

static const struct {
    const char *key;
    uint32_t bit;
    ftype_t type;
    size_t off;
} FIELDS[] = {
    { "cpu", M80_STAT_CPU, F_U16_PCT, offsetof(m80_stats_t, cpu) },
    { "cpu_mhz", M80_STAT_CPU_MHZ, F_U32, offsetof(m80_stats_t, cpu_mhz) },
    { "cpu_temp", M80_STAT_CPU_TEMP, F_I32, offsetof(m80_stats_t, cpu_temp) },
    { "gpu", M80_STAT_GPU, F_U16_PCT, offsetof(m80_stats_t, gpu) },
    { "gpu_temp", M80_STAT_GPU_TEMP, F_I32, offsetof(m80_stats_t, gpu_temp) },
    { "gpu_mem_used", M80_STAT_GPU_MEM_USED, F_U32, offsetof(m80_stats_t, gpu_mem_used) },
    { "gpu_mem_total", M80_STAT_GPU_MEM_TOTAL, F_U32, offsetof(m80_stats_t, gpu_mem_total) },
    { "mem_used", M80_STAT_MEM_USED, F_U32, offsetof(m80_stats_t, mem_used) },
    { "mem_total", M80_STAT_MEM_TOTAL, F_U32, offsetof(m80_stats_t, mem_total) },
    { "net_up", M80_STAT_NET_UP, F_U64, offsetof(m80_stats_t, net_up) },
    { "net_down", M80_STAT_NET_DOWN, F_U64, offsetof(m80_stats_t, net_down) },
    { "ts", M80_STAT_TS, F_U64, offsetof(m80_stats_t, ts) },
};

bool m80_stats_parse(m80_cbor_item_t body, m80_stats_t *out)
{
    memset(out, 0, sizeof(*out));
    if (m80_cbor_type(body) != M80_CBOR_MAP) return false;
    uint8_t *base = (uint8_t *)out;
    for (size_t i = 0; i < sizeof FIELDS / sizeof FIELDS[0]; i++) {
        m80_cbor_item_t v;
        int64_t n;
        if (!m80_cbor_map_get(body, FIELDS[i].key, &v) || !get_num(v, &n)) continue;
        void *dst = base + FIELDS[i].off;
        switch (FIELDS[i].type) {
        case F_U16_PCT: { uint16_t x = (uint16_t)clamp(n, 0, 1000); memcpy(dst, &x, sizeof x); break; }
        case F_I32: { int32_t x = (int32_t)clamp(n, INT32_MIN, INT32_MAX); memcpy(dst, &x, sizeof x); break; }
        case F_U32: { uint32_t x = (uint32_t)clamp(n, 0, UINT32_MAX); memcpy(dst, &x, sizeof x); break; }
        case F_U64: { uint64_t x = (uint64_t)clamp(n, 0, INT64_MAX); memcpy(dst, &x, sizeof x); break; }
        }
        out->present |= FIELDS[i].bit;
    }
    m80_cbor_item_t cores;
    if (m80_cbor_map_get(body, "cpu_cores", &cores) && m80_cbor_type(cores) == M80_CBOR_ARRAY) {
        int cnt = m80_cbor_count(cores);
        size_t n = 0;
        for (int i = 0; i < cnt && n < M80_STATS_MAX_CORES; i++) {
            m80_cbor_item_t e;
            int64_t v;
            if (!m80_cbor_array_at(cores, (size_t)i, &e) || !get_num(e, &v)) continue;
            out->cores[n++] = (uint16_t)clamp(v, 0, 1000);
        }
        out->n_cores = (uint8_t)n;
        out->present |= M80_STAT_CPU_CORES;
    }
    return true;
}

void m80_stats_write(const m80_stats_t *s, m80_cbor_writer_t *w)
{
    const uint8_t *base = (const uint8_t *)s;
    m80_cbor_map_begin(w);
    for (size_t i = 0; i < sizeof FIELDS / sizeof FIELDS[0]; i++) {
        if (!(s->present & FIELDS[i].bit)) continue;
        const void *src = base + FIELDS[i].off;
        m80_cbor_put_text(w, FIELDS[i].key);
        switch (FIELDS[i].type) {
        case F_U16_PCT: { uint16_t x; memcpy(&x, src, sizeof x); m80_cbor_put_uint(w, x); break; }
        case F_I32: { int32_t x; memcpy(&x, src, sizeof x); m80_cbor_put_int(w, x); break; }
        case F_U32: { uint32_t x; memcpy(&x, src, sizeof x); m80_cbor_put_uint(w, x); break; }
        case F_U64: { uint64_t x; memcpy(&x, src, sizeof x); m80_cbor_put_uint(w, x); break; }
        }
    }
    if (s->present & M80_STAT_CPU_CORES) {
        m80_cbor_put_text(w, "cpu_cores");
        m80_cbor_array_begin(w);
        for (size_t i = 0; i < s->n_cores && i < M80_STATS_MAX_CORES; i++) m80_cbor_put_uint(w, s->cores[i]);
        m80_cbor_array_end(w);
    }
    m80_cbor_map_end(w);
}
