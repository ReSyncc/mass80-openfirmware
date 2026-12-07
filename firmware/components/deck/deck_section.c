/*
 * The deck.cbor decoder (docs/contracts/deck/README.md "Profile section deck.cbor", "Device behaviour when reading the
 * section"): every fallback, item by item, so a damaged or newer section shows what it can and never fails start-up.
 * Portable C (host-tested: test_host/test_deck_section.c).
 */
#include <string.h>
#include "deck_internal.h"

bool deck_id_ok(const char *s, size_t n)
{
    if (!s || n < 1 || n > DECK_ID_MAX) return false;
    for (size_t i = 0; i < n; i++) {
        char c = s[i];
        if (!((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-'))
            return false;
    }
    return true;
}

const char *deck_why_name(uint8_t why)
{
    static const char *const N[] = {NULL, "neutral", "no_section", "unreadable", "malformed", "version"};
    return why < sizeof N / sizeof N[0] ? N[why] : "malformed";
}

/* ------------------------------------------------------------------------------------------------ CBOR helpers */

/* Sequential iteration over a validated array (m80_cbor_array_at walks from the start for every index). */
typedef struct {
    const uint8_t *p, *end;
    uint32_t left;
} arr_it_t;

static bool arr_begin(m80_cbor_item_t a, arr_it_t *it)
{
    if (m80_cbor_type(a) != M80_CBOR_ARRAY) return false;
    int cnt = m80_cbor_count(a);
    if (cnt < 0) return false;
    uint8_t ai = a.p[0] & 0x1F;
    size_t hs = ai < 24 ? 1 : ai == 24 ? 2 : ai == 25 ? 3 : ai == 26 ? 5 : 9;
    if (hs > a.n) return false;
    it->p = a.p + hs;
    it->end = a.p + a.n;
    it->left = (uint32_t)cnt;
    return true;
}

static bool arr_next(arr_it_t *it, m80_cbor_item_t *out)
{
    if (!it->left || it->p >= it->end) return false;
    int n = m80_cbor_check(it->p, (size_t)(it->end - it->p), false);
    if (n <= 0) return false;
    out->p = it->p;
    out->n = (size_t)n;
    it->p += n;
    it->left--;
    return true;
}

static bool get_uint(m80_cbor_item_t map, const char *key, uint64_t *v, bool *present)
{
    m80_cbor_item_t it;
    *present = m80_cbor_map_get(map, key, &it);
    return *present && m80_cbor_get_uint(it, v);
}

static bool get_id(m80_cbor_item_t map, char out[DECK_ID_MAX + 1])
{
    m80_cbor_item_t it;
    const char *s;
    size_t n;
    if (!m80_cbor_map_get(map, "id", &it) || !m80_cbor_get_text(it, &s, &n) || !deck_id_ok(s, n)) return false;
    memcpy(out, s, n);
    out[n] = '\0';
    return true;
}

/* ------------------------------------------------------------------------------------------------ the decoder */

static int page_index(const deck_layout_t *L, const char *s, size_t n)
{
    for (int i = 0; i < L->n_pages; i++)
        if (strlen(L->pages[i].id) == n && memcmp(L->pages[i].id, s, n) == 0) return i;
    return -1;
}

static bool button_id_taken(const deck_layout_t *L, const char *id)
{
    for (uint16_t i = 0; i < L->n_buttons; i++)
        if (strcmp(L->buttons[i].id, id) == 0) return true;
    return false;
}

/* One entry of a page's buttons array: true if it is accepted (out filled, occupancy updated). */
static bool decode_button(const deck_layout_t *L, int page, m80_cbor_item_t m, uint64_t *occupied, deck_button_t *b)
{
    const deck_page_t *P = &L->pages[page];
    m80_cbor_item_t it;
    memset(b, 0, sizeof *b);
    b->target = -1;
    if (m80_cbor_type(m) != M80_CBOR_MAP) return false;
    if (!get_id(m, b->id) || button_id_taken(L, b->id)) return false;

    uint64_t x, y, w, h;
    bool present;
    if (!get_uint(m, "x", &x, &present) || !get_uint(m, "y", &y, &present)) return false;
    if (!get_uint(m, "w", &w, &present)) {
        if (present) return false; /* present but not an unsigned integer */
        w = 1;
    }
    if (!get_uint(m, "h", &h, &present)) {
        if (present) return false;
        h = 1;
    }
    if (w < 1 || h < 1 || x >= P->cols || y >= P->rows || w > P->cols || h > P->rows || x + w > P->cols ||
        y + h > P->rows)
        return false;
    uint64_t foot = 0;
    for (uint64_t r = y; r < y + h; r++)
        for (uint64_t c = x; c < x + w; c++) foot |= 1ull << (r * 6 + c);
    if (foot & *occupied) return false;           /* overlaps an earlier button of its page */
    if (page > 0 && (foot & 1ull)) return false;  /* covers cell (0, 0) of a folder page: the Back tile's */

    const char *s;
    size_t n;
    if (!m80_cbor_map_get(m, "kind", &it) || !m80_cbor_get_text(it, &s, &n)) return false;
    if (n == 6 && memcmp(s, "toggle", 6) == 0) b->kind = DECK_KIND_TOGGLE;
    else if (n == 6 && memcmp(s, "folder", 6) == 0) b->kind = DECK_KIND_FOLDER;
    else b->kind = DECK_KIND_PUSH;                 /* "push", or any other text: drawn and pressed as push */

    *occupied |= foot;
    b->x = (uint8_t)x;
    b->y = (uint8_t)y;
    b->w = (uint8_t)w;
    b->h = (uint8_t)h;

    if (m80_cbor_map_get(m, "label", &it) && m80_cbor_get_text(it, &s, &n)) deck_copy_cut(b->label, s, n, DECK_LABEL_MAX);
    const uint8_t *bytes;
    if (m80_cbor_map_get(m, "icon", &it) && m80_cbor_get_bytes(it, &bytes, &n) && n == DECK_SHA_LEN) {
        memcpy(b->icon, bytes, DECK_SHA_LEN);
        b->has_icon = true;
    }
    bool f;
    if (m80_cbor_map_get(m, "fill", &it) && m80_cbor_get_bool(it, &f)) b->fill = f;
    uint64_t v;
    if (get_uint(m, "hue", &v, &present) && v <= 8) b->hue = (uint8_t)v;
    if (get_uint(m, "bg", &v, &present) && v <= 0xFFFFFF) {
        b->bg = (uint32_t)v;
        b->has_bg = true;
    }
    if (get_uint(m, "fg", &v, &present) && v <= 0xFFFFFF) {
        b->fg = (uint32_t)v;
        b->has_fg = true;
    }
    if (b->kind == DECK_KIND_FOLDER && m80_cbor_map_get(m, "target", &it) && m80_cbor_get_text(it, &s, &n)) {
        int t = page_index(L, s, n);
        if (t > 0) b->target = (int8_t)t;          /* not the root (index 0), not a missing page */
    }
    return true;
}

static void sort_page(deck_layout_t *L, const deck_page_t *P)
{
    /* insertion sort by (y, x): at most 36, mostly sorted already (the service writes (y, x) order) */
    for (int i = 1; i < P->n; i++) {
        deck_button_t t = L->buttons[P->first + i];
        int j = i - 1;
        while (j >= 0 && (L->buttons[P->first + j].y > t.y ||
                          (L->buttons[P->first + j].y == t.y && L->buttons[P->first + j].x > t.x))) {
            L->buttons[P->first + j + 1] = L->buttons[P->first + j];
            j--;
        }
        L->buttons[P->first + j + 1] = t;
    }
}

void deck_section_decode(const uint8_t *data, size_t len, deck_layout_t *out)
{
    memset(out, 0, sizeof *out);
    m80_cbor_item_t top, it, pages;
    if (!data || !len || !m80_cbor_parse(data, len, &top) || m80_cbor_type(top) != M80_CBOR_MAP) {
        out->why = DECK_WHY_MALFORMED;
        return;
    }
    uint64_t ver;
    if (!m80_cbor_map_get(top, "v", &it) || !m80_cbor_get_uint(it, &ver)) {
        out->why = DECK_WHY_MALFORMED;
        return;
    }
    if (ver != 1) {
        out->why = DECK_WHY_VERSION;
        return;
    }
    arr_it_t ai;
    if (!m80_cbor_map_get(top, "pages", &pages) || !arr_begin(pages, &ai)) {
        out->why = DECK_WHY_MALFORMED;
        return;
    }

    /* pages: the first 16 entries; unusable ones skipped; the first usable one is the root */
    m80_cbor_item_t items[DECK_MAX_PAGES];
    for (int k = 0; k < DECK_MAX_PAGES && arr_next(&ai, &it); k++) {
        deck_page_t *P = &out->pages[out->n_pages];
        uint64_t cols, rows;
        bool present;
        if (m80_cbor_type(it) != M80_CBOR_MAP || !get_id(it, P->id) || page_index(out, P->id, strlen(P->id)) >= 0 ||
            !get_uint(it, "cols", &cols, &present) || !get_uint(it, "rows", &rows, &present) || cols < 1 ||
            cols > 6 || rows < 1 || rows > 6) {
            memset(P, 0, sizeof *P);
            continue;
        }
        P->cols = (uint8_t)cols;
        P->rows = (uint8_t)rows;
        items[out->n_pages++] = it;
    }
    if (out->n_pages == 0) {
        memset(out, 0, sizeof *out);
        out->why = DECK_WHY_MALFORMED;
        return;
    }

    /* buttons: the first 36 entries of each page, item by item */
    for (int p = 0; p < out->n_pages; p++) {
        deck_page_t *P = &out->pages[p];
        P->first = out->n_buttons;
        uint64_t occupied = 0;
        arr_it_t bi;
        if (m80_cbor_map_get(items[p], "buttons", &it) && arr_begin(it, &bi)) {
            m80_cbor_item_t b;
            for (int k = 0; k < DECK_PAGE_BUTTONS && arr_next(&bi, &b); k++) {
                deck_button_t *slot = &out->buttons[out->n_buttons];
                if (decode_button(out, p, b, &occupied, slot)) {
                    out->n_buttons++;
                    P->n++;
                } else {
                    memset(slot, 0, sizeof *slot); /* (zero again: two decodes of one content compare equal) */
                }
            }
        }
        sort_page(out, P);
    }
    out->why = DECK_WHY_NONE;
}

void deck_section_from(const profile_section_data_t *d, deck_layout_t *out)
{
    switch (d ? d->status : PROFILE_SECTION_NONE) {
    case PROFILE_SECTION_NONE:
        memset(out, 0, sizeof *out);
        out->why = DECK_WHY_NEUTRAL;
        break;
    case PROFILE_SECTION_ABSENT:
        memset(out, 0, sizeof *out);
        out->why = DECK_WHY_NO_SECTION;
        break;
    case PROFILE_SECTION_PRESENT:
        deck_section_decode(d->data, d->len, out);
        break;
    default: /* TOO_LARGE, UNREADABLE */
        memset(out, 0, sizeof *out);
        out->why = DECK_WHY_UNREADABLE;
        break;
    }
}

/* ------------------------------------------------------------------------------------------------ icons named */

bool deck_section_icons(const uint8_t *data, size_t len, void (*fn)(void *ctx, const uint8_t sha[DECK_SHA_LEN]),
                        void *ctx)
{
    m80_cbor_item_t top, pages, page, buttons, b, it;
    arr_it_t pi, bi;
    if (!data || !len || !m80_cbor_parse(data, len, &top) || m80_cbor_type(top) != M80_CBOR_MAP ||
        !m80_cbor_map_get(top, "pages", &pages) || !arr_begin(pages, &pi))
        return false;
    while (arr_next(&pi, &page)) {
        if (m80_cbor_type(page) != M80_CBOR_MAP || !m80_cbor_map_get(page, "buttons", &buttons) ||
            !arr_begin(buttons, &bi))
            continue;
        while (arr_next(&bi, &b)) {
            const uint8_t *bytes;
            size_t n;
            if (m80_cbor_type(b) == M80_CBOR_MAP && m80_cbor_map_get(b, "icon", &it) &&
                m80_cbor_get_bytes(it, &bytes, &n) && n == DECK_SHA_LEN)
                fn(ctx, bytes);
        }
    }
    return true;
}
