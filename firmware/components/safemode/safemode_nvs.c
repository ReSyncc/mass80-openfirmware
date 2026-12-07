/* Read-only NVS lookup (safemode_nvs.h). Portable, host-tested. */
#include "safemode_nvs.h"
#include <string.h>
#include "safemode_core.h"

#define PAGE_ACTIVE   0xFFFFFFFEu
#define PAGE_FULL     0xFFFFFFFCu
#define PAGE_FREEING  0xFFFFFFF8u
#define PAGE_VERSION  0xFEu
#define ENTRY_TABLE   32u
#define ENTRY_FIRST   64u
#define ENTRY_SIZE    32u
#define ENTRY_COUNT   126u
#define STATE_WRITTEN 2u
#define TYPE_U8       0x01u
#define KEY_LEN       16u

static uint32_t rd32(const uint8_t *p) { return p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24; }
static uint32_t nvs_crc(const uint8_t *p, size_t n) { return sm_crc32_le(0xFFFFFFFFu, p, n); }

/* The page holds data NVS would read: a data state, its header CRC right, our page version. */
static bool page_usable(const uint8_t *page, uint32_t *seq)
{
    const uint32_t state = rd32(page);
    if (state != PAGE_ACTIVE && state != PAGE_FULL && state != PAGE_FREEING) return false;
    if (page[8] != PAGE_VERSION || rd32(page + 28) != nvs_crc(page + 4, 24)) return false;
    *seq = rd32(page + 4);
    return true;
}

static unsigned entry_state(const uint8_t *page, unsigned i) { return (page[ENTRY_TABLE + i / 4] >> ((i % 4) * 2)) & 3u; }

static bool entry_crc_ok(const uint8_t *e)
{
    uint32_t c = sm_crc32_le(0xFFFFFFFFu, e, 4);
    c = sm_crc32_le(c, e + 8, 24);
    return c == rd32(e + 4);
}

static bool key_is(const uint8_t *e, const char *key)
{
    const char *k = (const char *)(e + 8);
    const size_t n = strlen(key);
    return n < KEY_LEN && memcmp(k, key, n) == 0 && k[n] == '\0';
}

typedef struct {
    bool found;
    uint32_t seq;
    unsigned index;
    uint8_t value;
} best_t;

/* Newest live u8 entry (namespace index ns, key) over every usable page. */
static sm_nvs_status_t find(sm_nvs_read_t read, void *ctx, uint32_t part_size, uint8_t *page, uint8_t ns,
                            const char *key, best_t *best)
{
    memset(best, 0, sizeof *best);
    for (uint32_t off = 0; off + SM_NVS_PAGE_SIZE <= part_size; off += SM_NVS_PAGE_SIZE) {
        if (!read(ctx, off, page, SM_NVS_PAGE_SIZE)) return SM_NVS_READ_ERROR;
        uint32_t seq;
        if (!page_usable(page, &seq)) continue;
        for (unsigned i = 0; i < ENTRY_COUNT;) {
            const uint8_t *e = page + ENTRY_FIRST + ENTRY_SIZE * i;
            if (entry_state(page, i) != STATE_WRITTEN || !entry_crc_ok(e)) {  /* NVS erases a bad entry on load */
                i++;
                continue;
            }
            const unsigned span = e[2];
            if (e[0] == ns && e[1] == TYPE_U8 && span == 1 && key_is(e, key) &&
                (!best->found || seq > best->seq || (seq == best->seq && i > best->index))) {
                best->found = true;
                best->seq = seq;
                best->index = i;
                best->value = e[24];
            }
            i += (span >= 1 && span <= ENTRY_COUNT - i) ? span : 1;   /* skip the data entries of a string / blob */
        }
    }
    return best->found ? SM_NVS_FOUND : SM_NVS_MISSING;
}

sm_nvs_status_t sm_nvs_get_u8(sm_nvs_read_t read, void *ctx, uint32_t part_size, uint8_t *page, const char *ns,
                              const char *key, uint8_t *out)
{
    best_t b;
    sm_nvs_status_t st = find(read, ctx, part_size, page, 0, ns, &b);   /* namespace entries live in namespace 0 */
    if (st != SM_NVS_FOUND) return st;
    if (b.value == 0 || b.value == 0xFF) return SM_NVS_MISSING;          /* not an index NVS would hand out */
    st = find(read, ctx, part_size, page, b.value, key, &b);
    if (st == SM_NVS_FOUND) *out = b.value;
    return st;
}
