/*
 * The page's icon cache and its loader hand-off (deck_icons.c; deck_internal.h "The icon cache"): files asked for are
 * loaded by the worker one at a time and only adopted into slots by the page; a missing or invalid file is known as
 * such until forgotten; a file being loaded, or loaded and not adopted, is not asked for twice; a new wanted list
 * replaces the old one (a page left: its other files are not read); nothing is loaded while nothing is wanted (the
 * page cannot be seen); at most DECK_ICON_DONE loads wait to be adopted, and adopting wakes the loader again; the byte
 * budget holds, least recently used first out, and a slot a tile draws is never dropped; the loader holds no lock while
 * it reads the card.
 */
#include <string.h>
#include "deck_fixtures.h"
#include "deck_test_util.h"

static int g_locked, g_wakes, g_drops;
static int g_dropped[64];
static deck_icons_t C_;

static void ilock(void *ctx)
{
    (void)ctx;
    CHECK_EQ_INT(g_locked, 0);
    g_locked++;
}
static void iunlock(void *ctx)
{
    (void)ctx;
    g_locked--;
}
static void iwake(void *ctx)
{
    (void)ctx;
    g_wakes++;
}
static void idrop(void *ctx, int slot)
{
    (void)ctx;
    if (g_drops < 64) g_dropped[g_drops] = slot;
    g_drops++;
}

static deck_icons_t *cache(size_t budget)
{
    g_locked = g_wakes = g_drops = 0;
    const deck_icons_env_t env = {.fs = &DT_FS, .lock = ilock, .unlock = iunlock, .wake = iwake, .drop = idrop,
                                  .budget = budget};
    deck_icons_init(&C_, &env);
    return &C_;
}

static void release(deck_icons_t *c)
{
    for (int i = 0; i < DECK_ICON_SLOTS; i++)
        if (c->slot[i].ok) deck_icon_free(&DT_FS, &c->slot[i].ic);
    for (int d = 0; d < c->n_done; d++) deck_icon_free(&DT_FS, &c->done[d].ic);
    memset(c, 0, sizeof *c);
}

static void put_file(const uint8_t sha[32], const uint8_t *data, size_t len)
{
    char p[96];
    deck_icon_path(p, sizeof p, sha);
    dt_put(p, data, len);
}

/* an fmt 2 file of w x w (12 + w * w bytes) at the path of sha {tag, 0, ...} */
static void fmt2_file(uint8_t tag, int w, uint8_t sha[32])
{
    memset(sha, 0, 32);
    sha[0] = tag;
    sha[31] = 1;
    static uint8_t buf[12 + 200 * 200];
    memcpy(buf, "M80I", 4);
    buf[4] = (uint8_t)w, buf[5] = 0, buf[6] = (uint8_t)w, buf[7] = 0, buf[8] = 2, buf[9] = buf[10] = buf[11] = 0;
    memset(buf + 12, tag, (size_t)(w * w));
    put_file(sha, buf, 12 + (size_t)(w * w));
}

static void want1(deck_icons_t *c, const uint8_t sha[32])
{
    uint8_t l[1][32];
    memcpy(l[0], sha, 32);
    deck_icons_want(c, (const uint8_t (*)[32])l, 1);
}

static void test_load_then_adopt(void)
{
    dt_card_reset();
    uint8_t sha[32];
    dt_unhex(DECK_FIX_ICONS[0].sha, sha, 32);
    put_file(sha, DECK_FIX_ICONS[0].data, DECK_FIX_ICONS[0].len);
    deck_icons_t *c = cache(0);
    CHECK(!deck_icons_work(c));                           /* nothing wanted: nothing read */
    CHECK_EQ_INT(dt_card.opens, 0);
    CHECK_EQ_INT(deck_icons_find(c, sha), DECK_ICONS_UNKNOWN);
    CHECK(!deck_icons_pending(c));
    want1(c, sha);
    CHECK_EQ_INT(g_wakes, 1);
    CHECK(deck_icons_pending(c));
    CHECK(deck_icons_work(c));
    CHECK(!deck_icons_work(c));
    CHECK_EQ_INT(dt_card.opens, 1);                        /* one open (one path walk) per file */
    CHECK_EQ_INT(deck_icons_find(c, sha), DECK_ICONS_UNKNOWN); /* loaded, not adopted: the page draws it once adopted */
    uint8_t got[DECK_ICON_DONE][32];
    CHECK_EQ_INT(deck_icons_adopt(c, 0, got, DECK_ICON_DONE), 1);
    CHECK_MEM(got[0], 32, sha, 32);
    int k = deck_icons_find(c, sha);
    CHECK(k >= 0);
    CHECK_MEM(c->slot[k].ic.data, c->slot[k].ic.len, DECK_FIX_ICONS[0].data, DECK_FIX_ICONS[0].len);
    CHECK_EQ_INT(c->slot[k].ic.im.fmt, DECK_FIX_ICONS[0].fmt);
    CHECK_EQ_INT(c->bytes, DECK_FIX_ICONS[0].len);
    CHECK_EQ_INT(c->loads, 1);
    CHECK(!deck_icons_pending(c));
    CHECK_EQ_INT(g_locked, 0);
    release(c);
    dt_card_reset();
}

static void test_missing_known_until_forgotten(void)
{
    dt_card_reset();
    uint8_t sha[32] = {9, 9, 9};
    deck_icons_t *c = cache(0);
    want1(c, sha);
    CHECK(deck_icons_work(c));
    CHECK_EQ_INT(deck_icons_adopt(c, 0, NULL, 0), 1);      /* (adopted as missing; no hashes asked for) */
    CHECK_EQ_INT(deck_icons_find(c, sha), DECK_ICONS_MISSING);
    CHECK_EQ_INT(c->missing, 1);
    /* a file with a bad header counts as missing too */
    uint8_t bad[32] = {7};
    put_file(bad, (const uint8_t *)"M80X\x04\0\x04\0\x02\0\0\0" "0123456789abcdef", 28);
    want1(c, bad);
    deck_icons_work(c);
    deck_icons_adopt(c, 0, NULL, 0);
    CHECK_EQ_INT(deck_icons_find(c, bad), DECK_ICONS_MISSING);
    /* uploaded since: looked for again only after forget_missing (the next layout or page) */
    put_file(sha, DECK_FIX_ICONS[1].data, DECK_FIX_ICONS[1].len);
    CHECK_EQ_INT(deck_icons_find(c, sha), DECK_ICONS_MISSING);
    deck_icons_forget_missing(c, 0);
    CHECK_EQ_INT(deck_icons_find(c, sha), DECK_ICONS_UNKNOWN);
    want1(c, sha);
    deck_icons_work(c);
    deck_icons_adopt(c, 0, NULL, 0);
    CHECK(deck_icons_find(c, sha) >= 0);
    release(c);
    dt_card_reset();
}

static deck_icons_t *s_c;
static uint8_t s_sha_a[32], s_sha_b[32];
/* inside the loader's read of A: the page asks for A again (it is on its way: not added), and for B; the loader holds
 * no lock while it reads */
static void ask_again_while_loading(void)
{
    CHECK_EQ_INT(g_locked, 0);
    uint8_t l[2][32];
    memcpy(l[0], s_sha_a, 32);
    memcpy(l[1], s_sha_b, 32);
    deck_icons_want(s_c, (const uint8_t (*)[32])l, 2);
}

static void test_no_file_asked_for_twice(void)
{
    dt_card_reset();
    fmt2_file(0x11, 8, s_sha_a);
    fmt2_file(0x22, 8, s_sha_b);
    deck_icons_t *c = s_c = cache(0);
    /* the same file twice in one list: one load */
    uint8_t l[3][32];
    memcpy(l[0], s_sha_a, 32);
    memcpy(l[1], s_sha_a, 32);
    memcpy(l[2], s_sha_a, 32);
    deck_icons_want(c, (const uint8_t (*)[32])l, 3);
    CHECK_EQ_INT(c->n_want, 1);
    /* asked for again while it is being read */
    dt_card.hook_path = "/cache/icons/11";
    dt_card.hook = ask_again_while_loading;
    CHECK(deck_icons_work(c));
    CHECK(dt_card.hook == NULL);
    CHECK_EQ_INT(c->n_want, 1);                            /* only B */
    CHECK(deck_icons_work(c));                             /* B */
    CHECK(!deck_icons_work(c));
    /* loaded and not adopted yet: not asked for again either */
    deck_icons_want(c, (const uint8_t (*)[32])l, 1);
    CHECK_EQ_INT(c->n_want, 0);
    CHECK_EQ_INT(dt_card.opens, 2);
    CHECK_EQ_INT(deck_icons_adopt(c, 0, NULL, 0), 2);
    release(c);
    dt_card_reset();
}

static void test_a_new_list_replaces_the_old(void)
{
    dt_card_reset();
    uint8_t s[5][32];
    for (int i = 0; i < 5; i++) fmt2_file((uint8_t)(0x30 + i), 4, s[i]);
    deck_icons_t *c = cache(0);
    deck_icons_want(c, (const uint8_t (*)[32])s, 3);       /* a page needing 0, 1, 2 */
    CHECK(deck_icons_work(c));                             /* 0 */
    deck_icons_want(c, (const uint8_t (*)[32])&s[3], 1);   /* another page: 3 only */
    CHECK(deck_icons_work(c));
    CHECK(!deck_icons_work(c));                            /* 1 and 2 are not read */
    CHECK_EQ_INT(dt_card.opens, 2);
    uint8_t got[DECK_ICON_DONE][32];
    CHECK_EQ_INT(deck_icons_adopt(c, 0, got, DECK_ICON_DONE), 2);
    CHECK_MEM(got[0], 32, s[0], 32);
    CHECK_MEM(got[1], 32, s[3], 32);
    /* the page cannot be seen: nothing wanted, nothing read */
    deck_icons_want(c, (const uint8_t (*)[32])&s[4], 1);
    deck_icons_want(c, NULL, 0);
    CHECK(!deck_icons_work(c));
    CHECK(!deck_icons_pending(c));
    release(c);
    dt_card_reset();
}

static void test_finished_loads_wait_for_the_page(void)
{
    dt_card_reset();
    uint8_t s[12][32];
    for (int i = 0; i < 12; i++) fmt2_file((uint8_t)(0x40 + i), 4, s[i]);
    deck_icons_t *c = cache(0);
    deck_icons_want(c, (const uint8_t (*)[32])s, 12);
    int loaded = 0;
    while (deck_icons_work(c)) loaded++;
    CHECK_EQ_INT(loaded, DECK_ICON_DONE);                  /* then it waits for the page to adopt them */
    const int wakes = g_wakes;
    CHECK_EQ_INT(deck_icons_adopt(c, 0, NULL, 0), DECK_ICON_DONE);
    CHECK_EQ_INT(g_wakes, wakes + 1);                      /* and the loader is woken for the rest */
    while (deck_icons_work(c)) loaded++;
    CHECK_EQ_INT(loaded, 12);
    CHECK_EQ_INT(deck_icons_adopt(c, 0, NULL, 0), 4);
    for (int i = 0; i < 12; i++) CHECK(deck_icons_find(c, s[i]) >= 0);
    release(c);
    dt_card_reset();
}

static void test_the_budget_and_the_drawn_slots(void)
{
    dt_card_reset();
    /* files of 12 + 30 x 30 = 912 bytes; a budget of 3 of them */
    uint8_t s[6][32];
    for (int i = 0; i < 6; i++) fmt2_file((uint8_t)(0x50 + i), 30, s[i]);
    deck_icons_t *c = cache(3 * 912);
    for (int i = 0; i < 6; i++) {
        want1(c, s[i]);
        CHECK(deck_icons_work(c));
        deck_icons_adopt(c, 0, NULL, 0);
        CHECK(c->bytes <= 3 * 912);
    }
    /* the three most recent stay; the others were dropped least recently used first, LVGL told first */
    for (int i = 0; i < 3; i++) CHECK_EQ_INT(deck_icons_find(c, s[i]), DECK_ICONS_UNKNOWN);
    for (int i = 3; i < 6; i++) CHECK(deck_icons_find(c, s[i]) >= 0);
    CHECK_EQ_INT(g_drops, 3);
    /* a use counts: 3 used now, so 4 is the one to go next */
    deck_icons_find(c, s[3]);
    want1(c, s[0]);
    deck_icons_work(c);
    deck_icons_adopt(c, 0, NULL, 0);
    CHECK(deck_icons_find(c, s[3]) >= 0 && deck_icons_find(c, s[4]) == DECK_ICONS_UNKNOWN);
    /* every loaded slot drawn: the budget is exceeded rather than a drawn icon dropped */
    uint64_t shown = 0;
    for (int i = 0; i < DECK_ICON_SLOTS; i++)
        if (c->slot[i].used) shown |= 1ull << i;
    want1(c, s[1]);
    deck_icons_work(c);
    const int drops = g_drops;
    deck_icons_adopt(c, shown, NULL, 0);
    CHECK_EQ_INT(g_drops, drops);
    CHECK_EQ_INT(c->bytes, 4 * 912);
    CHECK(deck_icons_find(c, s[1]) >= 0);
    release(c);
    dt_card_reset();
}

TT_SUITE(run_deck_icons_tests, 1000)
{
    RUN(test_load_then_adopt);
    RUN(test_missing_known_until_forgotten);
    RUN(test_no_file_asked_for_twice);
    RUN(test_a_new_list_replaces_the_old);
    RUN(test_finished_loads_wait_for_the_page);
    RUN(test_the_budget_and_the_drawn_slots);
}
