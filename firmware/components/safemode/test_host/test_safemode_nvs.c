/* The read-only NVS lookup (safemode_nvs.h) the safe-mode decision uses for the stored M-Panel id: ESP-IDF v2 pages
 * built here entry by entry -- found / missing / erased / corrupt / duplicate cases, read errors, and random garbage
 * (never a crash, never an answer from a page NVS would not read). The emulator tests read pages that ESP-IDF's own
 * NVS wrote (tests/test_m80fw_hwalign*.py). */
#include <stdlib.h>
#include "tiny_test.h"
#include "safemode_core.h"
#include "safemode_nvs.h"

#define PAGES 6
#define PAGE SM_NVS_PAGE_SIZE

static uint8_t part[PAGES * PAGE];
static uint8_t scratch[PAGE];
static int fail_reads_at = -1;               /* the read covering this offset fails */
static int reads;

static bool mem_read(void *ctx, uint32_t off, void *buf, size_t n)
{
    (void)ctx;
    reads++;
    if (off + n > sizeof part) return false;
    if (fail_reads_at >= 0 && (uint32_t)fail_reads_at >= off && (uint32_t)fail_reads_at < off + n) return false;
    memcpy(buf, part + off, n);
    return true;
}

static void wr32(uint8_t *p, uint32_t v) { p[0] = (uint8_t)v; p[1] = (uint8_t)(v >> 8); p[2] = (uint8_t)(v >> 16); p[3] = (uint8_t)(v >> 24); }

static void erase_all(void) { memset(part, 0xFF, sizeof part); fail_reads_at = -1; reads = 0; }

static uint8_t *page_init(int n, uint32_t state, uint32_t seq)
{
    uint8_t *p = part + n * PAGE;
    memset(p, 0xFF, PAGE);
    wr32(p, state);
    wr32(p + 4, seq);
    p[8] = 0xFE;
    wr32(p + 28, sm_crc32_le(0xFFFFFFFFu, p + 4, 24));
    return p;
}

static void mark(uint8_t *page, int i, unsigned state)
{
    page[32 + i / 4] &= (uint8_t)~((~state & 3u) << ((i % 4) * 2));
}

/* One 32-byte entry (data: 8 bytes, 0xFF beyond `value` for a u8), marked written. */
static uint8_t *entry(uint8_t *page, int i, uint8_t ns, uint8_t type, uint8_t span, const char *key, uint8_t value)
{
    uint8_t *e = page + 64 + 32 * i;
    memset(e, 0, 32);
    e[0] = ns; e[1] = type; e[2] = span; e[3] = 0xFF;
    strncpy((char *)e + 8, key, 16);
    memset(e + 24, 0xFF, 8);
    e[24] = value;
    uint32_t c = sm_crc32_le(0xFFFFFFFFu, e, 4);
    wr32(e + 4, sm_crc32_le(c, e + 8, 24));
    const int sh = (i % 4) * 2;                               /* exactly "written", whatever was there */
    page[32 + i / 4] = (uint8_t)((page[32 + i / 4] & ~(3 << sh)) | (2 << sh));
    return e;
}

static sm_nvs_status_t lookup(uint8_t *out) { return sm_nvs_get_u8(mem_read, NULL, sizeof part, scratch, "safemode", "panel_seen", out); }

/* a page as NVS leaves it after the first boot that stored the id: namespace "safemode" = index 3, the key */
static uint8_t *armed_page(int n, uint32_t seq, uint8_t value)
{
    uint8_t *p = page_init(n, 0xFFFFFFFE, seq);
    entry(p, 0, 0, 0x01, 1, "settings", 1);
    entry(p, 1, 1, 0x01, 1, "brightness", 80);
    entry(p, 2, 0, 0x01, 1, "power", 2);
    entry(p, 3, 0, 0x01, 1, "safemode", 3);
    entry(p, 4, 3, 0x01, 1, "panel_seen", value);
    return p;
}

static void test_nvs_crc_matches_esp_rom(void)
{
    /* esp_rom_crc32_le(0xffffffff, "123456789", 9) == zlib.crc32(b"123456789", 0xFFFFFFFF) */
    CHECK_EQ_INT(sm_crc32_le(0xFFFFFFFFu, "123456789", 9), 0xD202D277u);
    CHECK_EQ_INT(sm_crc32_le(0, "123456789", 9), 0xCBF43926u);
    /* chaining = one pass over the concatenation */
    CHECK_EQ_INT(sm_crc32_le(sm_crc32_le(0xFFFFFFFFu, "1234", 4), "56789", 5), 0xD202D277u);
}

static void test_nvs_found(void)
{
    erase_all();
    armed_page(0, 0, 0xDF);
    uint8_t v = 0;
    CHECK_EQ_INT(lookup(&v), SM_NVS_FOUND);
    CHECK_EQ_INT(v, 0xDF);
    CHECK_EQ_INT(reads, 2 * PAGES);                            /* two passes over every page, nothing else */
    /* the key in a FULL page, a FREEING page (data still valid while it is being moved) */
    erase_all();
    wr32(armed_page(2, 7, 0xEF), 0xFFFFFFFC);
    uint8_t *p = part + 2 * PAGE;
    wr32(p + 28, sm_crc32_le(0xFFFFFFFFu, p + 4, 24));
    CHECK_EQ_INT(lookup(&v), SM_NVS_FOUND);
    CHECK_EQ_INT(v, 0xEF);
    wr32(p, 0xFFFFFFF8);
    CHECK_EQ_INT(lookup(&v), SM_NVS_FOUND);
}

static void test_nvs_missing(void)
{
    uint8_t v = 0x55;
    erase_all();                                              /* blank partition (never initialised) */
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    uint8_t *p = page_init(0, 0xFFFFFFFE, 0);                 /* namespace exists, key does not */
    entry(p, 0, 0, 0x01, 1, "safemode", 1);
    entry(p, 1, 1, 0x01, 1, "other", 9);
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    page_init(0, 0xFFFFFFFE, 0);                              /* the key, but in another namespace */
    entry(p, 0, 0, 0x01, 1, "settings", 1);
    entry(p, 1, 1, 0x01, 1, "panel_seen", 0xDF);
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    page_init(0, 0xFFFFFFFE, 0);                              /* similar keys */
    entry(p, 0, 0, 0x01, 1, "safemode", 1);
    entry(p, 1, 1, 0x01, 1, "panel_seen2", 0xDF);
    entry(p, 2, 1, 0x01, 1, "panel_see", 0xDF);
    entry(p, 3, 0, 0x01, 1, "safemode2", 2);
    entry(p, 4, 2, 0x01, 1, "panel_seen", 0xDF);
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    CHECK_EQ_INT(v, 0x55);                                    /* untouched unless found */
}

static void test_nvs_erased_and_rewritten(void)
{
    uint8_t v;
    erase_all();
    uint8_t *p = armed_page(0, 0, 0xDF);
    mark(p, 4, 0);                                            /* dbg.safemode_panel forget: the entry is erased */
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    entry(p, 5, 3, 0x01, 1, "panel_seen", 0xEF);              /* armed again later */
    CHECK_EQ_INT(lookup(&v), SM_NVS_FOUND);
    CHECK_EQ_INT(v, 0xEF);
    mark(p, 3, 0);                                            /* the namespace entry itself erased */
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    p = armed_page(0, 0, 0xDF);                               /* an "illegal" (01) state is not "written" */
    p[32 + 1] = (uint8_t)((p[32 + 1] & ~0x03) | 0x01);
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
}

static void test_nvs_duplicates_newest_wins(void)
{
    uint8_t v;
    erase_all();
    armed_page(0, 4, 0xEF);                                   /* an older page still holds the old value ... */
    uint8_t *p = page_init(1, 0xFFFFFFFE, 9);                 /* ... power lost before NVS erased it */
    entry(p, 0, 3, 0x01, 1, "panel_seen", 0xDF);
    CHECK_EQ_INT(lookup(&v), SM_NVS_FOUND);
    CHECK_EQ_INT(v, 0xDF);
    erase_all();                                              /* the newer page first on flash: still by sequence */
    p = page_init(0, 0xFFFFFFFE, 9);
    entry(p, 0, 3, 0x01, 1, "panel_seen", 0xDF);
    wr32(armed_page(1, 4, 0xEF), 0xFFFFFFFC);
    p = part + PAGE;
    wr32(p + 28, sm_crc32_le(0xFFFFFFFFu, p + 4, 24));
    CHECK_EQ_INT(lookup(&v), SM_NVS_FOUND);
    CHECK_EQ_INT(v, 0xDF);
    erase_all();                                              /* within one page: the later entry */
    p = armed_page(0, 0, 0xEF);
    entry(p, 9, 3, 0x01, 1, "panel_seen", 0xDF);
    CHECK_EQ_INT(lookup(&v), SM_NVS_FOUND);
    CHECK_EQ_INT(v, 0xDF);
}

static void test_nvs_corruption_is_missing(void)
{
    uint8_t v;
    erase_all();
    uint8_t *p = armed_page(0, 0, 0xDF);
    p[64 + 32 * 4 + 24] ^= 0x01;                              /* value bit flipped: entry CRC wrong */
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    p = armed_page(0, 0, 0xDF);
    p[64 + 32 * 4 + 1] = 0x11;                                /* stored as another type (i8) */
    uint8_t *e = p + 64 + 32 * 4;
    wr32(e + 4, sm_crc32_le(sm_crc32_le(0xFFFFFFFFu, e, 4), e + 8, 24));
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    p = armed_page(0, 0, 0xDF);
    p[5] ^= 0x40;                                             /* header CRC wrong: NVS calls the page corrupt */
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    p = armed_page(0, 0, 0xDF);
    p[8] = 0xFF;                                              /* page version 1 (an IDF from before v4.1) */
    wr32(p + 28, sm_crc32_le(0xFFFFFFFFu, p + 4, 24));
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    static const uint32_t not_data[] = { 0xFFFFFFFFu, 0xFFFFFFF0u, 0u, 0x12345678u };   /* empty, corrupt, invalid */
    for (size_t k = 0; k < sizeof not_data / sizeof not_data[0]; k++) {
        p = armed_page(0, 0, 0xDF);
        wr32(p, not_data[k]);
        CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    }
    p = armed_page(0, 0, 0xDF);                               /* namespace index 0 / 0xFF are never handed out */
    entry(p, 3, 0, 0x01, 1, "safemode", 0xFF);
    entry(p, 4, 0xFF, 0x01, 1, "panel_seen", 0xDF);
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
}

static void test_nvs_skips_multi_entry_items(void)
{
    uint8_t v;
    erase_all();
    uint8_t *p = page_init(0, 0xFFFFFFFE, 0);
    entry(p, 0, 0, 0x01, 1, "safemode", 1);
    entry(p, 1, 1, 0x21, 3, "a_string", 0);                   /* a string over entries 1..3 */
    /* its data entries hold bytes that look like a u8 entry of the key (with a valid CRC): must be skipped */
    entry(p, 2, 1, 0x01, 1, "panel_seen", 0x11);
    entry(p, 3, 1, 0x01, 1, "panel_seen", 0x22);
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
    entry(p, 4, 1, 0x01, 1, "panel_seen", 0xDF);
    CHECK_EQ_INT(lookup(&v), SM_NVS_FOUND);
    CHECK_EQ_INT(v, 0xDF);
    /* a span running past the page end is not trusted: one entry is skipped */
    erase_all();
    p = page_init(0, 0xFFFFFFFE, 0);
    entry(p, 0, 0, 0x01, 1, "safemode", 1);
    entry(p, 124, 1, 0x21, 9, "a_string", 0);
    entry(p, 125, 1, 0x01, 1, "panel_seen", 0xDF);
    CHECK_EQ_INT(lookup(&v), SM_NVS_FOUND);
    /* a u8 must be one entry: a "span 2" u8 entry is not ours */
    erase_all();
    p = page_init(0, 0xFFFFFFFE, 0);
    entry(p, 0, 0, 0x01, 1, "safemode", 1);
    entry(p, 1, 1, 0x01, 2, "panel_seen", 0xDF);
    CHECK_EQ_INT(lookup(&v), SM_NVS_MISSING);
}

static void test_nvs_read_errors(void)
{
    uint8_t v;
    erase_all();
    armed_page(0, 0, 0xDF);
    fail_reads_at = 3 * PAGE + 17;                            /* a later page cannot be read */
    CHECK_EQ_INT(lookup(&v), SM_NVS_READ_ERROR);
    fail_reads_at = 0;
    CHECK_EQ_INT(lookup(&v), SM_NVS_READ_ERROR);
    /* a partition size that is not a whole number of pages: only whole pages are read */
    fail_reads_at = -1;
    CHECK_EQ_INT(sm_nvs_get_u8(mem_read, NULL, PAGE + 100, scratch, "safemode", "panel_seen", &v), SM_NVS_FOUND);
    CHECK_EQ_INT(sm_nvs_get_u8(mem_read, NULL, 100, scratch, "safemode", "panel_seen", &v), SM_NVS_MISSING);
}

static void test_nvs_garbage_never_crashes(void)
{
    unsigned seed = 0x4E5653;
    int found = 0;
    for (int round = 0; round < 300; round++) {
        erase_all();
        for (size_t k = 0; k < sizeof part; k++) part[k] = (uint8_t)tt_rand(&seed);
        for (int n = 0; n < PAGES; n++) {                     /* valid-looking headers, so the entries are parsed */
            if (tt_rand(&seed) % 4 == 0) continue;
            uint8_t *p = part + n * PAGE;
            wr32(p, 0xFFFFFFFE);
            p[8] = 0xFE;
            wr32(p + 28, sm_crc32_le(0xFFFFFFFFu, p + 4, 24));
            if (round % 5 == 0) {                             /* sometimes the real thing in the middle of it */
                entry(p, 40, 0, 0x01, 1, "safemode", 7);
                entry(p, 41, 7, 0x01, 1, "panel_seen", 0xDF);
            }
        }
        uint8_t v = 0;
        const sm_nvs_status_t st = lookup(&v);
        CHECK(st == SM_NVS_FOUND || st == SM_NVS_MISSING);
        if (st == SM_NVS_FOUND) found++;
        if (round % 5 == 0) CHECK(st == SM_NVS_FOUND);       /* random bytes cannot hide a valid entry */
    }
    CHECK(found >= 60);
}

TT_SUITE(run_safemode_nvs_tests, 1001)
{
    RUN(test_nvs_crc_matches_esp_rom);
    RUN(test_nvs_found);
    RUN(test_nvs_missing);
    RUN(test_nvs_erased_and_rewritten);
    RUN(test_nvs_duplicates_newest_wins);
    RUN(test_nvs_corruption_is_missing);
    RUN(test_nvs_skips_multi_entry_items);
    RUN(test_nvs_read_errors);
    RUN(test_nvs_garbage_never_crashes);
}
