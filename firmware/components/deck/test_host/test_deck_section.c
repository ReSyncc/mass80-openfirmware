/*
 * The deck.cbor decoder (docs/contracts/deck/README.md "Device behaviour when reading the section", "Acceptance tests"
 * firmware, decoder): fixtures/section_example.json decodes to its "decoded"; every case of section_cases.py (each
 * row of the table and each listed example) decodes to its expected layout; the worst-case section, generated here by
 * the rule of fixtures/gen_fixtures.py worst_case(), has the size and SHA-256 of section_worst_case.json and decodes
 * with all 561 buttons.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "deck_fixtures.h"
#include "deck_internal.h"
#include "files_fakefs.h"
#include "tiny_test.h"

static deck_layout_t L;

static void hex(char *out, const uint8_t *b, size_t n)
{
    for (size_t i = 0; i < n; i++) snprintf(out + 2 * i, 3, "%02x", b[i]);
    out[2 * n] = '\0';
}

static const char *kind_name(uint8_t k) { return k == DECK_KIND_TOGGLE ? "toggle" : k == DECK_KIND_FOLDER ? "folder" : "push"; }

static void test_example_decodes_to_its_decoded(void)
{
    deck_section_decode(DECK_FIX_SECTION, DECK_FIX_SECTION_LEN, &L);
    CHECK_EQ_INT(L.why, DECK_WHY_NONE);
    CHECK_EQ_INT(L.n_pages, DECK_FIX_N_PAGES);
    int total = 0;
    for (int p = 0; p < DECK_FIX_N_PAGES; p++) {
        const deck_fix_page_t *F = &DECK_FIX_PAGES[p];
        const deck_page_t *P = &L.pages[p];
        CHECK_STR(P->id, F->id);
        CHECK_EQ_INT(P->cols, F->cols);
        CHECK_EQ_INT(P->rows, F->rows);
        CHECK_EQ_INT(P->n, F->n);
        CHECK_EQ_INT(P->first, total);
        for (int i = 0; i < F->n; i++) {
            const deck_fix_button_t *e = &F->b[i];
            const deck_button_t *b = &L.buttons[P->first + i];
            CHECK_STR(b->id, e->id);
            CHECK_EQ_INT(b->x, e->x);
            CHECK_EQ_INT(b->y, e->y);
            CHECK_EQ_INT(b->w, e->w);
            CHECK_EQ_INT(b->h, e->h);
            CHECK_STR(kind_name(b->kind), e->kind);
            CHECK_STR(b->label, e->label);
            CHECK_EQ_INT(b->hue, e->hue);
            CHECK_EQ_INT(b->fill, e->fill);
            CHECK_EQ_INT(b->has_bg ? (long)b->bg : -1, e->bg);
            CHECK_EQ_INT(b->has_fg ? (long)b->fg : -1, e->fg);
            CHECK_EQ_INT(b->has_icon, e->icon != NULL);
            if (e->icon) {
                char h[65];
                hex(h, b->icon, 32);
                CHECK_STR(h, e->icon);
            }
            if (e->target) {
                CHECK(b->target >= 0);
                CHECK_STR(L.pages[b->target].id, e->target);
            } else {
                CHECK_EQ_INT(b->target, -1);
            }
        }
        total += F->n;
    }
    CHECK_EQ_INT(L.n_buttons, total);
    /* the same bytes twice: identical layouts (zero-filled), so an identical activation is recognised */
    static deck_layout_t again;
    deck_section_decode(DECK_FIX_SECTION, DECK_FIX_SECTION_LEN, &again);
    CHECK(memcmp(&L, &again, sizeof L) == 0);
}

static const char *why_of(uint8_t why) { return why == DECK_WHY_NONE ? "none" : deck_why_name(why); }

static void test_every_case(void)
{
    for (int c = 0; c < DECK_N_CASES; c++) {
        const deck_case_t *K = &DECK_CASES[c];
        deck_section_decode(K->len ? K->data : NULL, K->len, &L);
        if (strcmp(why_of(L.why), K->why) != 0) fprintf(stderr, "  case \"%s\"\n", K->name);
        CHECK_STR(why_of(L.why), K->why);
        if (L.n_pages != K->n_pages) fprintf(stderr, "  case \"%s\": %d pages\n", K->name, L.n_pages);
        CHECK_EQ_INT(L.n_pages, K->n_pages);
        int total = 0;
        for (int p = 0; p < K->n_pages; p++) {
            const deck_case_page_t *F = &K->pages[p];
            const deck_page_t *P = &L.pages[p];
            CHECK_STR(P->id, F->id);
            CHECK_EQ_INT(P->cols, F->cols);
            CHECK_EQ_INT(P->rows, F->rows);
            if (P->n != F->n) fprintf(stderr, "  case \"%s\" page %s: %d buttons\n", K->name, F->id, P->n);
            CHECK_EQ_INT(P->n, F->n);
            for (int i = 0; i < F->n; i++) {
                const deck_case_button_t *e = &F->b[i];
                const deck_button_t *b = &L.buttons[P->first + i];
                if (strcmp(b->id, e->id) != 0) fprintf(stderr, "  case \"%s\" button %d\n", K->name, i);
                CHECK_STR(b->id, e->id);
                CHECK_EQ_INT(b->x, e->x);
                CHECK_EQ_INT(b->y, e->y);
                CHECK_EQ_INT(b->w, e->w);
                CHECK_EQ_INT(b->h, e->h);
                CHECK_STR(kind_name(b->kind), e->kind);
                CHECK_STR(b->label, e->label);
                CHECK_EQ_INT(b->hue, e->hue);
                CHECK_EQ_INT(b->fill, e->fill);
                CHECK_EQ_INT(b->has_bg ? (long)b->bg : -1, e->bg);
                CHECK_EQ_INT(b->has_fg ? (long)b->fg : -1, e->fg);
                CHECK_EQ_INT(b->has_icon, e->icon != NULL);
                if (e->icon) {
                    char h[65];
                    hex(h, b->icon, 32);
                    CHECK_STR(h, e->icon);
                }
                CHECK_EQ_INT(b->target, e->target);
            }
            total += F->n;
        }
        CHECK_EQ_INT(L.n_buttons, total);
    }
}

/* fixtures/gen_fixtures.py worst_case(): 16 pages of 6 x 6, 32-byte ids, every button a folder at every maximum */
static void pid(char out[33], int i)
{
    char tmp[64];
    snprintf(tmp, sizeof tmp, "page%02dxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", i);
    memcpy(out, tmp, 32);
    out[32] = '\0';
}

static int worst_case(uint8_t *buf, size_t cap)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "v", 1);
    m80_cbor_put_text(&w, "pages");
    m80_cbor_array_begin(&w);
    for (int i = 0; i < 16; i++) {
        char id[33], target[33];
        pid(id, i);
        pid(target, (i + 1) % 16 ? (i + 1) % 16 : 1);
        m80_cbor_map_begin(&w);
        m80_cbor_kv_text(&w, "id", id);
        m80_cbor_kv_uint(&w, "cols", 6);
        m80_cbor_kv_uint(&w, "rows", 6);
        m80_cbor_put_text(&w, "buttons");
        m80_cbor_array_begin(&w);
        int n = 0;
        for (int y = 0; y < 6; y++)
            for (int x = 0; x < 6; x++) {
                if (i > 0 && x == 0 && y == 0) continue; /* the Back tile's cell */
                char bid[64];
                snprintf(bid, sizeof bid, "p%02db%02dyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyy", i, n);
                bid[32] = '\0';
                uint8_t icon[32];
                for (int k = 0; k < 16; k++) icon[2 * k] = (uint8_t)i, icon[2 * k + 1] = (uint8_t)n;
                m80_cbor_map_begin(&w);
                m80_cbor_kv_text(&w, "id", bid);
                m80_cbor_kv_uint(&w, "x", (uint64_t)x);
                m80_cbor_kv_uint(&w, "y", (uint64_t)y);
                m80_cbor_kv_text(&w, "kind", "folder");
                m80_cbor_kv_text(&w, "label", "LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL");
                m80_cbor_kv_bytes(&w, "icon", icon, 32);
                m80_cbor_kv_bool(&w, "fill", true);
                m80_cbor_kv_uint(&w, "hue", 8);
                m80_cbor_kv_uint(&w, "bg", 0xFFFFFF);
                m80_cbor_kv_uint(&w, "fg", 0xFFFFFF);
                m80_cbor_kv_text(&w, "target", target);
                m80_cbor_map_end(&w);
                n++;
            }
        m80_cbor_array_end(&w);
        m80_cbor_map_end(&w);
    }
    m80_cbor_array_end(&w);
    m80_cbor_map_end(&w);
    return m80_cbor_writer_finish(&w);
}

static void test_worst_case_by_the_rule(void)
{
    size_t cap = DECK_FIX_LIMIT;
    uint8_t *buf = malloc(cap);
    CHECK(buf != NULL);
    int n = worst_case(buf, cap);
    CHECK_EQ_INT(n, DECK_FIX_WORST_BYTES);
    CHECK(n <= DECK_SECTION_MAX);
    uint8_t sha[32];
    char h[65];
    ref_sha256(buf, (size_t)n, sha);
    hex(h, sha, 32);
    CHECK_STR(h, DECK_FIX_WORST_SHA);
    deck_section_decode(buf, (size_t)n, &L);
    CHECK_EQ_INT(L.why, DECK_WHY_NONE);
    CHECK_EQ_INT(L.n_pages, 16);
    CHECK_EQ_INT(L.n_buttons, DECK_FIX_WORST_BUTTONS);
    CHECK_EQ_INT(L.pages[0].n, 36);
    CHECK_EQ_INT(L.pages[15].n, 35);
    const deck_button_t *b = &L.buttons[L.n_buttons - 1];
    CHECK_EQ_INT(strlen(b->id), 32);
    CHECK_EQ_INT(strlen(b->label), 48);
    CHECK(b->fill && b->has_icon && b->has_bg && b->has_fg && b->hue == 8 && b->kind == DECK_KIND_FOLDER);
    CHECK_EQ_INT(b->target, 1);                 /* page 15 -> (15 + 1) % 16 or 1 */
    CHECK_EQ_INT(L.buttons[0].target, 1);       /* page 0 -> page 1 */
    free(buf);
}

static void test_profile_statuses(void)
{
    profile_section_data_t d = {.status = PROFILE_SECTION_NONE};
    deck_section_from(&d, &L);
    CHECK_STR(deck_why_name(L.why), "neutral");
    d.status = PROFILE_SECTION_ABSENT;
    deck_section_from(&d, &L);
    CHECK_STR(deck_why_name(L.why), "no_section");
    d.status = PROFILE_SECTION_TOO_LARGE;
    deck_section_from(&d, &L);
    CHECK_STR(deck_why_name(L.why), "unreadable");
    d.status = PROFILE_SECTION_UNREADABLE;
    deck_section_from(&d, &L);
    CHECK_STR(deck_why_name(L.why), "unreadable");
    d = (profile_section_data_t){.status = PROFILE_SECTION_PRESENT, .data = DECK_FIX_SECTION, .len = 0};
    deck_section_from(&d, &L);
    CHECK_STR(deck_why_name(L.why), "malformed"); /* an empty file */
    d.len = DECK_FIX_SECTION_LEN;
    deck_section_from(&d, &L);
    CHECK(deck_why_name(L.why) == NULL);
    CHECK_EQ_INT(L.n_buttons, 12);
}

static void test_id_rule(void)
{
    CHECK(deck_id_ok("a", 1));
    CHECK(deck_id_ok("A-z_09", 6));
    CHECK(deck_id_ok("12345678901234567890123456789012", 32));
    CHECK(!deck_id_ok("123456789012345678901234567890123", 33));
    CHECK(!deck_id_ok("", 0));
    CHECK(!deck_id_ok("a b", 3));
    CHECK(!deck_id_ok("a.b", 3));
    CHECK(!deck_id_ok("\xc3\xa9", 2));
}

static int n_icons;
static uint8_t icons_seen[32][32];
static void count_icon(void *ctx, const uint8_t sha[32])
{
    (void)ctx;
    if (n_icons < 32) memcpy(icons_seen[n_icons], sha, 32);
    n_icons++;
}

static void test_section_icons(void)
{
    n_icons = 0;
    CHECK(deck_section_icons(DECK_FIX_SECTION, DECK_FIX_SECTION_LEN, count_icon, NULL));
    CHECK_EQ_INT(n_icons, 11); /* every button but signoff */
    CHECK_EQ_INT(n_icons, DECK_FIX_N_ICONS);
    for (int i = 0; i < n_icons; i++) {
        char h[65];
        hex(h, icons_seen[i], 32);
        bool found = false;
        for (int k = 0; k < DECK_FIX_N_ICONS; k++) found |= strcmp(DECK_FIX_ICONS[k].sha, h) == 0;
        CHECK(found);
    }
    n_icons = 0;
    CHECK(!deck_section_icons((const uint8_t *)"\x82\x01\x02", 3, count_icon, NULL));
    CHECK(!deck_section_icons(NULL, 0, count_icon, NULL));
    CHECK_EQ_INT(n_icons, 0);
}

TT_SUITE(run_deck_section_tests, 1000)
{
    RUN(test_example_decodes_to_its_decoded);
    RUN(test_every_case);
    RUN(test_worst_case_by_the_rule);
    RUN(test_profile_statuses);
    RUN(test_id_rule);
    RUN(test_section_icons);
}
