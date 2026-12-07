#include "stats_fmt.h"
#include <stdio.h>
#include <string.h>

/* All formatting uses integer arithmetic with round-half-up so results are identical on host and target. */

static void fmt_x10(char *buf, size_t n, int64_t v, const char *unit)
{
    const char *sign = v < 0 ? "-" : "";
    uint64_t a = (uint64_t)(v < 0 ? -v : v);
    snprintf(buf, n, "%s%llu.%llu%s", sign, (unsigned long long)(a / 10), (unsigned long long)(a % 10), unit);
}

void m80_fmt_percent_x10(char *buf, size_t n, uint32_t v)
{
    if (v > 1000) v = 1000;
    fmt_x10(buf, n, v, "%");
}

void m80_fmt_temp_x10(char *buf, size_t n, int32_t v)
{
    fmt_x10(buf, n, v, "\xC2\xB0" "C");
}

void m80_fmt_mhz(char *buf, size_t n, uint32_t mhz)
{
    if (mhz < 1000) {
        snprintf(buf, n, "%u MHz", (unsigned)mhz);
    } else {
        uint32_t c = (mhz + 5) / 10; /* GHz x100 */
        snprintf(buf, n, "%u.%02u GHz", (unsigned)(c / 100), (unsigned)(c % 100));
    }
}

/* round(value * 10 / div), half up, without overflowing for any uint64 value */
static uint64_t x10_div(uint64_t value, uint64_t div)
{
    return (value / div) * 10 + ((value % div) * 10 + div / 2) / div;
}

/* value/div with one decimal, rounded half up */
static void one_decimal(char *buf, size_t n, uint64_t value, uint64_t div, const char *unit)
{
    uint64_t x10 = x10_div(value, div);
    snprintf(buf, n, "%llu.%llu%s", (unsigned long long)(x10 / 10), (unsigned long long)(x10 % 10), unit);
}

void m80_fmt_mem_mib(char *buf, size_t n, uint32_t used, uint32_t total)
{
    char a[12], b[16];
    if (total >= 1024) {
        one_decimal(a, sizeof a, used, 1024, "");
        one_decimal(b, sizeof b, total, 1024, " GB");
    } else {
        snprintf(a, sizeof a, "%u", (unsigned)used);
        snprintf(b, sizeof b, "%u MB", (unsigned)total);
    }
    snprintf(buf, n, "%s / %s", a, b);
}

void m80_fmt_rate(char *buf, size_t n, uint64_t v)
{
    static const char *units[] = { " KB/s", " MB/s", " GB/s", " TB/s" };
    if (v < 1024) {
        snprintf(buf, n, "%llu B/s", (unsigned long long)v);
        return;
    }
    uint64_t div = 1024;
    int u = 0;
    /* switch unit once the one-decimal value would reach 1024.0 */
    while (u < 3 && x10_div(v, div) >= 10240) {
        div *= 1024;
        u++;
    }
    one_decimal(buf, n, v, div, units[u]);
}

static int pct_bar(uint32_t x10) { return (int)((x10 > 1000 ? 1000 : x10) + 5) / 10; }

void m80_stats_format(const m80_stats_t *s, m80_stats_text_t *t)
{
    memset(t, 0, sizeof(*t));
#define NONE(f) snprintf(t->f, sizeof t->f, "%s", M80_FMT_NONE)
    if (s->present & M80_STAT_CPU) m80_fmt_percent_x10(t->cpu, sizeof t->cpu, s->cpu); else NONE(cpu);
    if (s->present & M80_STAT_GPU) m80_fmt_percent_x10(t->gpu, sizeof t->gpu, s->gpu); else NONE(gpu);
    if (s->present & M80_STAT_CPU_MHZ) m80_fmt_mhz(t->cpu_mhz, sizeof t->cpu_mhz, s->cpu_mhz); else NONE(cpu_mhz);
    if (s->present & M80_STAT_CPU_TEMP) m80_fmt_temp_x10(t->cpu_temp, sizeof t->cpu_temp, s->cpu_temp); else NONE(cpu_temp);
    if (s->present & M80_STAT_GPU_TEMP) m80_fmt_temp_x10(t->gpu_temp, sizeof t->gpu_temp, s->gpu_temp); else NONE(gpu_temp);
    if ((s->present & (M80_STAT_MEM_USED | M80_STAT_MEM_TOTAL)) == (M80_STAT_MEM_USED | M80_STAT_MEM_TOTAL))
        m80_fmt_mem_mib(t->mem, sizeof t->mem, s->mem_used, s->mem_total);
    else NONE(mem);
    if (s->present & M80_STAT_NET_UP) m80_fmt_rate(t->net_up, sizeof t->net_up, s->net_up); else NONE(net_up);
    if (s->present & M80_STAT_NET_DOWN) m80_fmt_rate(t->net_down, sizeof t->net_down, s->net_down); else NONE(net_down);
#undef NONE
    t->cpu_bar = (s->present & M80_STAT_CPU) ? pct_bar(s->cpu) : -1;
    t->gpu_bar = (s->present & M80_STAT_GPU) ? pct_bar(s->gpu) : -1;
    if ((s->present & (M80_STAT_MEM_USED | M80_STAT_MEM_TOTAL)) == (M80_STAT_MEM_USED | M80_STAT_MEM_TOTAL) && s->mem_total)
        t->mem_bar = (int)(((uint64_t)(s->mem_used > s->mem_total ? s->mem_total : s->mem_used) * 100 + s->mem_total / 2) / s->mem_total);
    else
        t->mem_bar = -1;
}
