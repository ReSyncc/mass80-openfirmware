/*
 * The theme.cbor decoder (docs/contracts/theme/README.md "Profile section", "Device behaviour when reading the
 * section"). Portable, host-tested (test_host/test_theme_section.c).
 *
 * The first six rows of the contract's table are checked in order and the first that applies decides: the section
 * is then not used at all (default theme, no alt entries, no wallpapers). Otherwise the remaining rows apply key by
 * key and the result is always a complete table: missing colours from the default theme, unknown or unrenderable
 * switch values at their defaults. Any valid CBOR item is accepted as long as it uses definite lengths (the shared
 * reader, m80_cbor.h, rejects indefinite lengths, which the service's canonical encoding never produces): such a
 * file reads as malformed.
 */
#include <string.h>
#include "theme_internal.h"

static const ui_builtin_theme_t *default_builtin(void) { return &UI_BUILTIN_THEMES[UI_BUILTIN_THEME_DEFAULT]; }

void theme_default(ui_theme_t *out) { ui_theme_from_builtin(out, default_builtin()); }

bool theme_same_look(const ui_theme_t *a, const ui_theme_t *b)
{
    if (memcmp(a->rgb565, b->rgb565, sizeof a->rgb565) != 0) return false;
    for (int i = 0; i < UI_SWITCH_COUNT; i++)
        if (ui_theme_switch_in_effect((ui_switch_t)i, a->sw[i]) != ui_theme_switch_in_effect((ui_switch_t)i, b->sw[i]))
            return false;
    return true;
}

/* A text item of 1..max bytes without NUL into dst (max + 1 bytes); false otherwise. */
static bool get_text(m80_cbor_item_t it, char *dst, size_t max)
{
    const char *s;
    size_t n;
    if (!m80_cbor_get_text(it, &s, &n) || n == 0 || n > max || memchr(s, '\0', n)) return false;
    memcpy(dst, s, n);
    dst[n] = '\0';
    return true;
}

/* c (a byte string): its first UI_TK_COUNT little-endian words, the rest from the default theme. Returns how many
 * words came from c (a trailing odd byte is ignored). */
static uint8_t take_colors(m80_cbor_item_t c, uint16_t out[UI_TK_COUNT])
{
    const uint8_t *b = NULL;
    size_t n = 0;
    (void)m80_cbor_get_bytes(c, &b, &n);
    size_t words = n / 2;
    if (words > UI_TK_COUNT) words = UI_TK_COUNT;
    for (size_t i = 0; i < UI_TK_COUNT; i++)
        out[i] = i < words ? (uint16_t)(b[2 * i] | (b[2 * i + 1] << 8)) : default_builtin()->rgb565[i];
    return (uint8_t)words;
}

/* "sw" of a map: absent or not an array -> every switch at its default; missing positions at their defaults, extra
 * entries ignored; an entry that is not a uint, or a value this firmware does not know or cannot render, at its
 * default. Stored as the values that will be in effect. */
static void take_switches(m80_cbor_item_t map, uint8_t sw[UI_SWITCH_COUNT])
{
    memcpy(sw, default_builtin()->switches, UI_SWITCH_COUNT);
    m80_cbor_item_t a, e;
    if (!m80_cbor_map_get(map, "sw", &a) || m80_cbor_type(a) != M80_CBOR_ARRAY) return;
    int n = m80_cbor_count(a);
    for (int i = 0; i < UI_SWITCH_COUNT && i < n; i++) {
        uint64_t v;
        if (m80_cbor_array_at(a, (size_t)i, &e) && m80_cbor_get_uint(e, &v) && v <= 0xFF)
            sw[i] = ui_theme_switch_in_effect((ui_switch_t)i, (uint8_t)v);
    }
}

/* "scheme": 0 or 1, else dark. */
static uint8_t take_scheme(m80_cbor_item_t map)
{
    m80_cbor_item_t s;
    uint64_t v;
    if (m80_cbor_map_get(map, "scheme", &s) && m80_cbor_get_uint(s, &v) && v < UI_SCHEME_COUNT) return (uint8_t)v;
    return UI_SCHEME_DARK;
}

static void take_alt(m80_cbor_item_t root, theme_section_t *out)
{
    m80_cbor_item_t a;
    if (!m80_cbor_map_get(root, "alt", &a) || m80_cbor_type(a) != M80_CBOR_ARRAY) return;
    int n = m80_cbor_count(a);
    for (int i = 0; i < THEME_ALT_MAX && i < n; i++) { /* only the first 8 are considered, usable or not */
        m80_cbor_item_t e, v;
        if (!m80_cbor_array_at(a, (size_t)i, &e) || m80_cbor_type(e) != M80_CBOR_MAP) continue;
        theme_alt_t *t = &out->alt[out->n_alt];
        memset(t, 0, sizeof *t);
        if (!m80_cbor_map_get(e, "id", &v) || !get_text(v, t->t.id, UI_THEME_ID_MAX)) continue;
        if (!m80_cbor_map_get(e, "name", &v) || !get_text(v, t->name, THEME_NAME_MAX)) continue;
        m80_cbor_item_t c;
        if (!m80_cbor_map_get(e, "c", &c) || m80_cbor_type(c) != M80_CBOR_BYTES) continue;
        bool dup = false; /* an id equal to an earlier (usable) entry's */
        for (int k = 0; k < out->n_alt && !dup; k++) dup = strcmp(out->alt[k].t.id, t->t.id) == 0;
        if (dup) continue;
        t->colors = take_colors(c, t->t.rgb565);
        take_switches(e, t->t.sw);
        t->t.scheme = take_scheme(e);
        out->n_alt++;
    }
}

static void take_wallpapers(m80_cbor_item_t root, theme_section_t *out)
{
    m80_cbor_item_t a, e;
    uint64_t v;
    if (m80_cbor_map_get(root, "wp", &a) && m80_cbor_type(a) == M80_CBOR_ARRAY) {
        int n = m80_cbor_count(a);
        if (n > THEME_WP_MAX) n = THEME_WP_MAX; /* entries beyond 64 are ignored */
        for (int i = 0; i < n; i++) {
            const uint8_t *b;
            size_t len;
            if (m80_cbor_array_at(a, (size_t)i, &e) && m80_cbor_get_bytes(e, &b, &len) && len == 32) {
                memcpy(out->wp[i], b, 32);
                out->wp_ok |= 1ull << i;
            }
        }
        out->n_wp = (uint8_t)(n > 0 ? n : 0);
    }
    if (m80_cbor_map_get(root, "wp_rotate_s", &e) && m80_cbor_get_uint(e, &v))
        out->wp_rotate_s = v > UINT32_MAX ? UINT32_MAX : (uint32_t)v;
}

void theme_section_decode(const uint8_t *data, size_t len, theme_section_t *out)
{
    memset(out, 0, sizeof *out);
    theme_default(&out->top);
    if (len > THEME_SECTION_MAX) {
        out->why = THEME_WHY_UNREADABLE;
        return;
    }
    m80_cbor_item_t root, v, c;
    uint64_t ver;
    if (!data || len == 0 || !m80_cbor_parse(data, len, &root) || m80_cbor_type(root) != M80_CBOR_MAP ||
        !m80_cbor_map_get(root, "v", &v) || !m80_cbor_get_uint(v, &ver)) {
        out->why = THEME_WHY_MALFORMED;
        return;
    }
    if (ver != UI_THEME_SECTION_VERSION) { /* the whole section is ignored, alt and wallpaper keys included */
        out->why = THEME_WHY_VERSION;
        return;
    }
    if (!m80_cbor_map_get(root, "c", &c) || m80_cbor_type(c) != M80_CBOR_BYTES) {
        out->why = THEME_WHY_MALFORMED;
        return;
    }
    out->why = THEME_WHY_NONE;
    out->colors = take_colors(c, out->top.rgb565);
    take_switches(root, out->top.sw);
    out->top.scheme = take_scheme(root);
    m80_cbor_item_t id;
    memset(out->top.id, 0, sizeof out->top.id); /* absent, not text or longer than 32 bytes: applied, id "" */
    if (m80_cbor_map_get(root, "id", &id)) (void)get_text(id, out->top.id, UI_THEME_ID_MAX);
    take_alt(root, out);
    take_wallpapers(root, out);
}
