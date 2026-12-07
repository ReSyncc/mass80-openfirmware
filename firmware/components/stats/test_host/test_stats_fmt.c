/* The stats-screen text formatting (stats_fmt.c). STATS parsing is tested in services/test_host. */
#include "tiny_test.h"
#include "stats_fmt.h"

static void test_fmt_values(void)
{
    char b[M80_FMT_LEN];
    m80_fmt_percent_x10(b, sizeof b, 123); CHECK_STR(b, "12.3%");
    m80_fmt_percent_x10(b, sizeof b, 0); CHECK_STR(b, "0.0%");
    m80_fmt_percent_x10(b, sizeof b, 5000); CHECK_STR(b, "100.0%");
    m80_fmt_temp_x10(b, sizeof b, 455); CHECK_STR(b, "45.5\xC2\xB0" "C");
    m80_fmt_temp_x10(b, sizeof b, -55); CHECK_STR(b, "-5.5\xC2\xB0" "C");
    m80_fmt_mhz(b, sizeof b, 800); CHECK_STR(b, "800 MHz");
    m80_fmt_mhz(b, sizeof b, 3200); CHECK_STR(b, "3.20 GHz");
    m80_fmt_mhz(b, sizeof b, 4995); CHECK_STR(b, "5.00 GHz");
    m80_fmt_mem_mib(b, sizeof b, 8123, 32768); CHECK_STR(b, "7.9 / 32.0 GB");
    m80_fmt_mem_mib(b, sizeof b, 300, 512); CHECK_STR(b, "300 / 512 MB");
    m80_fmt_rate(b, sizeof b, 0); CHECK_STR(b, "0 B/s");
    m80_fmt_rate(b, sizeof b, 1023); CHECK_STR(b, "1023 B/s");
    m80_fmt_rate(b, sizeof b, 1024); CHECK_STR(b, "1.0 KB/s");
    m80_fmt_rate(b, sizeof b, 1048576); CHECK_STR(b, "1.0 MB/s");
    m80_fmt_rate(b, sizeof b, 1048575); CHECK_STR(b, "1.0 MB/s"); /* 1023.999 KB/s rounds into the next unit */
    m80_fmt_rate(b, sizeof b, 12900000); CHECK_STR(b, "12.3 MB/s");
    m80_fmt_rate(b, sizeof b, UINT64_MAX); CHECK(strstr(b, "TB/s") != NULL);
    /* tiny buffers truncate safely */
    char t[4];
    m80_fmt_rate(t, sizeof t, 12900000); CHECK_STR(t, "12.");
}

static void test_stats_format_screen_text(void)
{
    m80_stats_t s;
    memset(&s, 0, sizeof s);
    m80_stats_text_t t;
    m80_stats_format(&s, &t);
    CHECK_STR(t.cpu, "--");
    CHECK_STR(t.mem, "--");
    CHECK_EQ_INT(t.cpu_bar, -1);
    s.present = M80_STAT_CPU | M80_STAT_MEM_USED | M80_STAT_MEM_TOTAL | M80_STAT_NET_DOWN | M80_STAT_CPU_MHZ;
    s.cpu = 987;
    s.mem_used = 8123;
    s.mem_total = 32768;
    s.net_down = 1048576;
    s.cpu_mhz = 3200;
    m80_stats_format(&s, &t);
    CHECK_STR(t.cpu, "98.7%");
    CHECK_EQ_INT(t.cpu_bar, 99);
    CHECK_STR(t.mem, "7.9 / 32.0 GB");
    CHECK_EQ_INT(t.mem_bar, 25);
    CHECK_STR(t.net_down, "1.0 MB/s");
    CHECK_STR(t.net_up, "--");
    CHECK_STR(t.cpu_mhz, "3.20 GHz");
    CHECK_STR(t.gpu, "--");
    s.present |= M80_STAT_MEM_USED | M80_STAT_MEM_TOTAL;
    s.mem_total = 0; /* divide-by-zero guard */
    m80_stats_format(&s, &t);
    CHECK_EQ_INT(t.mem_bar, -1);
}

TT_SUITE(run_stats_fmt_tests, 450)
{
    RUN(test_fmt_values);
    RUN(test_stats_format_screen_text);
}
