/*
 * The theme seam's portable half (ui_theme.h): the runtime token table, the built-in lookup, switch sanitising and
 * the apply / no-op decision. No LVGL and no locking here -- the device half (ui_theme.c) holds the LVGL lock around
 * every call that changes the table. Host-tested in test_host/test_ui_theme.c.
 */
#include <string.h>
#include "ui_theme.h"

static ui_theme_t s_cur;
static ui_theme_listener_t *s_listeners;

static const ui_builtin_theme_t *default_theme(void) { return &UI_BUILTIN_THEMES[UI_BUILTIN_THEME_DEFAULT]; }

/* ------------------------------------------------------------------------------------------------ built-ins */
const ui_builtin_theme_t *ui_theme_builtin(const char *id)
{
    if (!id) return NULL;
    for (int i = 0; i < UI_BUILTIN_THEME_COUNT; i++)
        if (strcmp(UI_BUILTIN_THEMES[i].id, id) == 0) return &UI_BUILTIN_THEMES[i];
    return NULL;
}

void ui_theme_from_builtin(ui_theme_t *out, const ui_builtin_theme_t *b)
{
    memset(out, 0, sizeof *out);
    size_t n = strlen(b->id);
    if (n <= UI_THEME_ID_MAX) memcpy(out->id, b->id, n);
    out->scheme = b->scheme;
    memcpy(out->sw, b->switches, sizeof out->sw);
    memcpy(out->rgb565, b->rgb565, sizeof out->rgb565);
}

/* ------------------------------------------------------------------------------------------------ the table */
uint32_t ui_rgb565_to_rgb888(uint16_t c)
{
    uint32_t r5 = (c >> 11) & 0x1F, g6 = (c >> 5) & 0x3F, b5 = c & 0x1F;
    uint32_t r = (r5 << 3) | (r5 >> 2), g = (g6 << 2) | (g6 >> 4), b = (b5 << 3) | (b5 >> 2);
    return (r << 16) | (g << 8) | b;
}

uint16_t ui_tk_rgb565(ui_token_t tk)
{
    if ((unsigned)tk >= UI_TK_COUNT) tk = UI_TK_TEXT;
    return s_cur.rgb565[tk];
}

uint32_t ui_tk_rgb888(ui_token_t tk) { return ui_rgb565_to_rgb888(ui_tk_rgb565(tk)); }

uint8_t ui_switch(ui_switch_t sw) { return (unsigned)sw < UI_SWITCH_COUNT ? s_cur.sw[sw] : 0; }

uint8_t ui_radius(ui_radius_t r)
{
    if ((unsigned)r >= UI_RADIUS_COUNT) return 0;
    return UI_RADIUS_TABLE[s_cur.sw[UI_SWITCH_RADIUS]][r]; /* the switch is sanitised: always a valid set */
}

const ui_theme_t *ui_theme_current(void) { return &s_cur; }

uint8_t ui_theme_switch_in_effect(ui_switch_t sw, uint8_t v)
{
    static const uint8_t count[UI_SWITCH_COUNT] = {UI_TILE_STYLE_COUNT, UI_RADIUS_SET_COUNT, UI_BAR_STYLE_COUNT,
                                                   UI_TYPEFACE_COUNT};
    if ((unsigned)sw >= UI_SWITCH_COUNT) return 0;
    bool ok = v < count[sw];
    if (sw == UI_SWITCH_TYPEFACE && v == UI_TYPEFACE_ALEXANDRIA && !UI_THEME_HAVE_ALEXANDRIA) ok = false;
    return ok ? v : default_theme()->switches[sw];
}

/* ------------------------------------------------------------------------------------------------ applying */
void ui_theme_listen(ui_theme_listener_t *l)
{
    ui_theme_listener_t **p = &s_listeners;
    while (*p && ((*p)->order < l->order || ((*p)->order == l->order && strcmp((*p)->id, l->id) <= 0)))
        p = &(*p)->next;
    l->next = *p;
    *p = l;
}

void ui_theme_core_reset(void) { ui_theme_from_builtin(&s_cur, default_theme()); }

M80_REG_CTOR(ui_theme_core_ctor) { ui_theme_core_reset(); } /* the default theme from the first instruction on */

bool ui_theme_core_apply(const ui_theme_t *t, const ui_theme_ops_t *ops)
{
    ui_theme_t next = *t;
    if (memchr(next.id, '\0', sizeof next.id) == NULL) next.id[0] = '\0'; /* no terminator: an id that does not fit */
    next.id[UI_THEME_ID_MAX] = '\0';
    if (next.scheme >= UI_SCHEME_COUNT) next.scheme = UI_SCHEME_DARK;
    for (int i = 0; i < UI_SWITCH_COUNT; i++) next.sw[i] = ui_theme_switch_in_effect((ui_switch_t)i, next.sw[i]);

    bool changed = memcmp(next.sw, s_cur.sw, sizeof next.sw) != 0 ||
                   memcmp(next.rgb565, s_cur.rgb565, sizeof next.rgb565) != 0;
    s_cur = next; /* id and scheme are taken over even when nothing visible changes */
    if (!changed) return false;
    if (ops && ops->restyle) ops->restyle(ops->ctx);
    for (ui_theme_listener_t *l = s_listeners; l; l = l->next)
        if (l->fn) l->fn(&s_cur);
    if (ops && ops->repaint) ops->repaint(ops->ctx);
    return true;
}
