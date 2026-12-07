/*
 * What theme-fw keeps and decides (docs/contracts/theme/README.md "Themes on the keyboard", "Applying a theme on the
 * device", "Wallpaper keys"): portable C behind theme_ops_t, host-tested (test_host/test_theme_core.c). The device's
 * ops are installed by theme_esp.c at boot.
 *
 * State: the current profile's activation (`cur`: what the normal path last delivered, decoded), the table theme-fw
 * shows (`want`, with its provenance) and the one it last applied, a keyboard pick and its report, an activation
 * held back while that report is pending, the neutral-profile theme id stored in NVS, and the wallpaper selection.
 *
 * Applying: every change of `want` is applied under apply_lock (the LVGL lock) by sync_apply(): at once for an
 * activation (link task or, at boot, the main task) and for a pick (LVGL task); after a report's answer (SD_KEY
 * outcome, link task, possibly from settings-device's HELLO hook) at the next tick, so the outcome callback never
 * waits for the LVGL lock.
 */
#include <string.h>
#include "theme_internal.h"
#include "theme_wallpaper.h"

const theme_ops_t THEME_OPS_DEFAULT = {
    .current = ui_theme_current,
    .sd_changed = sd_changed,
    .sd_pending = sd_pending,
    .each_section = profile_each_section,
};

typedef struct {
    bool neutral;                 /* the neutral profile (section status NONE) */
    theme_section_t s;            /* decoded; s.why says whether it is used */
    uint64_t wp_usable;           /* bit i: wp entry i named a valid wallpaper file at activation */
} act_t;

static struct {
    const theme_ops_t *ops;
    act_t cur;
    act_t held;
    bool has_held;
    ui_theme_t want;              /* what theme-fw shows */
    theme_src_t src;
    theme_why_t why;
    uint8_t colors;
    bool dirty;                   /* want changed and is not applied yet */
    ui_theme_t applied;           /* the last table theme-fw applied */
    bool has_applied;
    bool pick, pick_reported;
    uint32_t pick_seq;
    char pick_id[UI_THEME_ID_MAX + 1];
    bool stored_present;
    char stored[THEME_STORED_MAX + 1];
    int wp_sel;                   /* index into cur.s.wp, or -1 */
    bool wp_timing;
    uint32_t wp_last_ms;
    uint64_t wp_acc_ms;           /* lit time since the last step */
    uint32_t gen;                 /* bumped whenever cur changes */
    uint32_t wp_gen;              /* bumped whenever the selection (dbg.theme wp, its file) changes: theme_wallpaper.h */
} S;

static act_t s_scratch; /* on_activate's decode buffer (link task, or the main task at boot: never concurrent) */

static const theme_ops_t *ops(void) { return S.ops ? S.ops : &THEME_OPS_DEFAULT; }
static void lock(void) { if (ops()->lock) ops()->lock(); }
static void unlock(void) { if (ops()->unlock) ops()->unlock(); }
static void apply_lock(void) { if (ops()->apply_lock) ops()->apply_lock(); }
static void apply_unlock(void) { if (ops()->apply_unlock) ops()->apply_unlock(); }

/* strnlen (not C99) */
static size_t blen(const char *s, size_t max)
{
    size_t n = 0;
    while (n < max && s[n]) n++;
    return n;
}

static void copy_id(char dst[UI_THEME_ID_MAX + 1], const char *src)
{
    memset(dst, 0, UI_THEME_ID_MAX + 1);
    size_t n = src ? blen(src, UI_THEME_ID_MAX) : 0;
    if (n) memcpy(dst, src, n);
}

static bool act_used(const act_t *a) { return !a->neutral && a->s.why == THEME_WHY_NONE; }

/* ------------------------------------------------------------------------------------------------ init */

void theme_core_init(const theme_ops_t *o)
{
    memset(&S, 0, sizeof S);
    S.ops = o ? o : &THEME_OPS_DEFAULT;
    S.cur.neutral = true;
    S.cur.s.why = THEME_WHY_NO_SECTION;
    theme_default(&S.cur.s.top);
    theme_default(&S.want);
    S.src = THEME_SRC_DEFAULT;
    S.why = THEME_WHY_NO_SECTION;
    S.wp_sel = -1;
}

M80_REG_CTOR(theme_core_ctor) { theme_core_init(NULL); } /* before any boot hook (or host test) runs */

void theme_core_load_stored(void)
{
    char buf[THEME_STORED_MAX + 1];
    memset(buf, 0, sizeof buf);
    bool ok = ops()->nvs_load && ops()->nvs_load(buf, sizeof buf);
    buf[THEME_STORED_MAX] = '\0';
    lock();
    S.stored_present = ok;
    memset(S.stored, 0, sizeof S.stored);
    if (ok) memcpy(S.stored, buf, strlen(buf));
    unlock();
}

/* ------------------------------------------------------------------------------------------------ applying */

/* The neutral-profile theme: the stored built-in, else the default (also for a stored id that is not a built-in). */
static void neutral_theme(ui_theme_t *t)
{
    const ui_builtin_theme_t *b = S.stored_present ? ui_theme_builtin(S.stored) : NULL;
    if (b) ui_theme_from_builtin(t, b);
    else theme_default(t);
}

static int first_usable(const act_t *a)
{
    if (!act_used(a)) return -1;
    for (int i = 0; i < a->s.n_wp; i++)
        if ((a->wp_usable >> i) & 1) return i;
    return -1;
}

/* The selected entry's hash (lock held); false when none is selected. */
static bool wp_selected(uint8_t sha[32])
{
    if (S.wp_sel < 0) return false;
    memcpy(sha, S.cur.s.wp[S.wp_sel], 32);
    return true;
}

/* Make *a the current profile (lock held): the wallpaper selection starts over at its first usable entry. */
static void adopt(const act_t *a)
{
    uint8_t was[32], now[32];
    int was_sel = S.wp_sel;
    bool had = wp_selected(was);
    if (a != &S.cur) S.cur = *a;
    S.gen++;
    S.wp_sel = first_usable(&S.cur);
    S.wp_timing = false;
    S.wp_acc_ms = 0;
    bool has = wp_selected(now);
    if (S.wp_sel != was_sel || had != has || (has && memcmp(was, now, 32) != 0)) S.wp_gen++;
}

/* Show the current profile's theme (lock held): any pick is over. */
static void want_cur(void)
{
    const act_t *a = &S.cur;
    if (a->neutral) {
        neutral_theme(&S.want);
        S.src = THEME_SRC_DEFAULT;
        S.why = THEME_WHY_NO_SECTION;
        S.colors = 0;
    } else if (a->s.why != THEME_WHY_NONE) {
        theme_default(&S.want);
        S.src = THEME_SRC_DEFAULT;
        S.why = a->s.why;
        S.colors = 0;
    } else {
        S.want = a->s.top;
        S.src = THEME_SRC_SECTION;
        S.why = THEME_WHY_NONE;
        S.colors = a->s.colors;
    }
    S.pick = S.pick_reported = false;
    S.dirty = true;
}

/* Apply `want` if it changed, serialised by apply_lock so concurrent appliers end on the newest want. */
static void sync_apply(void)
{
    apply_lock();
    lock();
    bool dirty = S.dirty;
    ui_theme_t t = S.want;
    S.dirty = false;
    unlock();
    if (dirty) {
        if (ops()->apply) ops()->apply(&t); /* an identical table: the seam does nothing */
        lock();
        S.applied = t;
        S.has_applied = true;
        unlock();
    }
    apply_unlock();
}

static void build_act(act_t *x, const profile_section_data_t *d)
{
    memset(x, 0, sizeof *x);
    theme_default(&x->s.top);
    switch (d ? d->status : PROFILE_SECTION_NONE) {
    case PROFILE_SECTION_NONE:
        x->neutral = true;
        x->s.why = THEME_WHY_NO_SECTION;
        break;
    case PROFILE_SECTION_ABSENT: x->s.why = THEME_WHY_NO_SECTION; break;
    case PROFILE_SECTION_PRESENT: theme_section_decode(d->data, d->len, &x->s); break;
    case PROFILE_SECTION_TOO_LARGE:
    case PROFILE_SECTION_UNREADABLE:
    default: x->s.why = THEME_WHY_UNREADABLE; break;
    }
    if (act_used(x) && ops()->wp_usable)
        for (int i = 0; i < x->s.n_wp; i++)
            if (((x->s.wp_ok >> i) & 1) && ops()->wp_usable(x->s.wp[i])) x->wp_usable |= 1ull << i;
}

void theme_core_on_activate(const profile_activation_t *a, const profile_section_data_t *d)
{
    (void)a; /* cache and sync are treated alike; neutral is status NONE */
    build_act(&s_scratch, d); /* decode and the wallpaper files: no lock held */
    bool pending = ops()->sd_pending && ops()->sd_pending(THEME_KEY);
    lock();
    if (S.pick && pending) { /* a reported pick waits for its answer: keep showing it, keep the latest activation */
        S.held = s_scratch;
        S.has_held = true;
        unlock();
        return;
    }
    S.has_held = false;
    adopt(&s_scratch);
    want_cur();
    unlock();
    sync_apply();
}

void theme_core_pick(const theme_entry_t *e)
{
    if (!e) return;
    apply_lock();
    lock();
    S.pick = true;
    S.pick_reported = false;
    uint32_t mine = ++S.pick_seq;
    copy_id(S.pick_id, e->t.id);
    S.want = e->t;
    S.src = THEME_SRC_PICK;
    S.why = THEME_WHY_NONE;
    S.colors = e->colors;
    S.dirty = true;
    unlock();
    sync_apply(); /* at once: one full repaint */

    bool attached = ops()->sd_changed && ops()->sd_changed(THEME_KEY);
    /* no computer attached: a built-in becomes the neutral-profile theme; an alt (user) theme or the active one only
     * stays until the next activation (its data lives in a profile section) */
    bool store = !attached && e->kind == THEME_ENTRY_BUILTIN && ui_theme_builtin(e->t.id) != NULL;
    bool stored = store && ops()->nvs_store && ops()->nvs_store(e->t.id);
    lock();
    if (S.pick && S.pick_seq == mine) S.pick_reported = attached;
    if (stored) {
        S.stored_present = true;
        memset(S.stored, 0, sizeof S.stored);
        memcpy(S.stored, e->t.id, blen(e->t.id, THEME_STORED_MAX));
    }
    unlock();
    apply_unlock();
}

bool theme_core_encode(m80_cbor_writer_t *w)
{
    char id[UI_THEME_ID_MAX + 1];
    lock();
    bool has = S.pick;
    memcpy(id, S.pick_id, sizeof id);
    unlock();
    if (!has || !w) return false;
    m80_cbor_put_text(w, id);
    return true;
}

void theme_core_outcome(sd_outcome_t o, const char *reason)
{
    (void)reason; /* the toast "Theme failed: <reason>" is settings-device's (SD_KEY .label) */
    lock();
    S.pick_reported = false;
    switch (o) {
    case SD_OUTCOME_REJECTED: /* the held-back activation, or else the current profile's theme again */
        if (S.has_held) adopt(&S.held);
        S.has_held = false;
        want_cur();
        break;
    case SD_OUTCOME_OK:
        if (S.has_held) {
            /* a held-back activation carrying the picked theme confirms it (source becomes section); one that differs
             * predates the pick: its profile data is current, the pick stays on screen until the next activation */
            bool confirms = act_used(&S.held) && strcmp(S.held.s.top.id, S.pick_id) == 0;
            adopt(&S.held);
            S.has_held = false;
            if (confirms || !S.pick) want_cur();
        }
        break;
    case SD_OUTCOME_DROPPED: /* never stored; the held-back activation if any, else the pick until the next one */
    default:
        if (S.has_held) {
            adopt(&S.held);
            S.has_held = false;
            want_cur();
        }
        break;
    }
    unlock(); /* applied by the next tick (no LVGL lock from an outcome callback) */
}

/* ------------------------------------------------------------------------------------------------ the tick */

static void rotate(uint32_t now)
{
    static uint8_t cand[THEME_WP_MAX];
    static uint8_t sha[THEME_WP_MAX][32];
    bool lit = ops()->display_lit && ops()->display_lit();
    lock();
    uint32_t rs = act_used(&S.cur) ? S.cur.s.wp_rotate_s : 0;
    if (S.wp_sel < 0 || rs == 0) { /* nothing selected, or no rotation */
        S.wp_timing = false;
        unlock();
        return;
    }
    if (!S.wp_timing) { /* the first tick after an activation starts the interval */
        S.wp_timing = true;
        S.wp_last_ms = now;
        S.wp_acc_ms = 0;
        unlock();
        return;
    }
    uint32_t dt = now - S.wp_last_ms;
    S.wp_last_ms = now;
    if (lit) S.wp_acc_ms += dt; /* only while the display is ON or DIM */
    uint64_t period = (uint64_t)(rs < 60 ? 60 : rs) * 1000u; /* 1-59 act as 60 */
    if (S.wp_acc_ms < period) {
        unlock();
        return;
    }
    S.wp_acc_ms = 0;
    int n = S.cur.s.n_wp, sel = S.wp_sel, k = 0;
    for (int j = 1; j <= n; j++) { /* the following entries, wrapping, the selected one last */
        int i = (sel + j) % n;
        if ((S.cur.s.wp_ok >> i) & 1) {
            cand[k] = (uint8_t)i;
            memcpy(sha[k], S.cur.s.wp[i], 32);
            k++;
        }
    }
    uint32_t gen = S.gen;
    unlock();
    int next = -1; /* missing or invalid files are skipped (checked again now) */
    for (int j = 0; j < k && next < 0; j++)
        if (ops()->wp_usable && ops()->wp_usable(sha[j])) next = cand[j];
    lock();
    if (S.gen == gen && S.wp_sel != next) {
        S.wp_sel = next;
        S.wp_gen++;
    }
    unlock();
}

void theme_core_tick(uint32_t now_ms)
{
    lock();
    bool dirty = S.dirty;
    unlock();
    if (dirty) sync_apply();
    rotate(now_ms);
}

/* ------------------------------------------------------------------------------------------------ theme_wallpaper.h */

bool theme_wallpaper_selected(uint8_t sha[32])
{
    lock();
    bool has = wp_selected(sha);
    unlock();
    return has;
}

uint32_t theme_wallpaper_gen(void)
{
    lock();
    uint32_t g = S.wp_gen;
    unlock();
    return g;
}

/* ------------------------------------------------------------------------------------------------ cache clean-up */

#define CLEAN_BATCH 64

static struct {
    size_t n;
    bool unknown;                 /* a cached profile's theme.cbor could not be read: its references are unknown */
    bool is_hash[CLEAN_BATCH];
    bool keep[CLEAN_BATCH];
    uint8_t sha[CLEAN_BATCH][32];
} s_mark;

static int hexval(char c)
{
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    return -1; /* upper case is not a cache name */
}

static bool parse_hash(const char *name, uint8_t out[32])
{
    if (strlen(name) != 64) return false;
    for (int i = 0; i < 32; i++) {
        int h = hexval(name[2 * i]), l = hexval(name[2 * i + 1]);
        if (h < 0 || l < 0) return false;
        out[i] = (uint8_t)(h << 4 | l);
    }
    return true;
}

static void mark_visit(void *ctx, const uint8_t host_id[16], const profile_section_data_t *d)
{
    (void)ctx;
    (void)host_id;
    if (d->status == PROFILE_SECTION_TOO_LARGE || d->status == PROFILE_SECTION_UNREADABLE) {
        s_mark.unknown = true;
        return;
    }
    m80_cbor_item_t root, a, e;
    if (d->status != PROFILE_SECTION_PRESENT || !m80_cbor_parse(d->data, d->len, &root) ||
        m80_cbor_type(root) != M80_CBOR_MAP || !m80_cbor_map_get(root, "wp", &a) ||
        m80_cbor_type(a) != M80_CBOR_ARRAY)
        return; /* references nothing (any v: a section of a newer layout keeps its files too) */
    int n = m80_cbor_count(a);
    for (int i = 0; i < n && i < THEME_WP_MAX; i++) {
        const uint8_t *b;
        size_t len;
        if (!m80_cbor_array_at(a, (size_t)i, &e) || !m80_cbor_get_bytes(e, &b, &len) || len != 32) continue;
        for (size_t k = 0; k < s_mark.n; k++)
            if (s_mark.is_hash[k] && memcmp(s_mark.sha[k], b, 32) == 0) s_mark.keep[k] = true;
    }
}

void theme_core_store_changed(void)
{
    static theme_cache_name_t names[CLEAN_BATCH];
    const theme_ops_t *o = ops();
    if (!o->cache_list || !o->cache_remove || !o->each_section) return;
    size_t kept = 0; /* files kept so far: the first `kept` of the directory, in its order */
    for (;;) {
        size_t n = o->cache_list(kept, names, CLEAN_BATCH);
        if (n == 0 || n > CLEAN_BATCH) return;
        memset(&s_mark, 0, sizeof s_mark);
        s_mark.n = n;
        for (size_t i = 0; i < n; i++) {
            names[i][THEME_CACHE_NAME_MAX - 1] = '\0';
            s_mark.is_hash[i] = parse_hash(names[i], s_mark.sha[i]);
        }
        o->each_section(THEME_KEY, mark_visit, NULL);
        if (s_mark.unknown) return; /* keep everything rather than remove a file a profile may need */
        size_t removed = 0;
        for (size_t i = 0; i < n; i++)
            if (!(s_mark.is_hash[i] && s_mark.keep[i]) && o->cache_remove(names[i])) removed++;
        kept += n - removed;
        if (n < CLEAN_BATCH) return;
    }
}

/* ------------------------------------------------------------------------------------------------ diagnostics */

static const char *const SRC_NAME[] = {"default", "section", "pick"};
static const char *const WHY_NAME[] = {NULL, "no_section", "unreadable", "malformed", "version"};

void theme_core_snapshot(theme_snapshot_t *s)
{
    memset(s, 0, sizeof *s);
    lock();
    s->src = S.src;
    s->why = S.why;
    s->colors = S.colors;
    s->alt = act_used(&S.cur) ? S.cur.s.n_alt : 0;
    s->neutral = S.cur.neutral;
    s->stored_present = S.stored_present;
    memcpy(s->stored, S.stored, sizeof s->stored);
    s->wp = S.wp_sel;
    s->pick = S.pick;
    s->pick_reported = S.pick_reported;
    s->held = S.has_held;
    if (S.has_held && act_used(&S.held)) memcpy(s->held_id, S.held.s.top.id, sizeof s->held_id);
    s->dirty = S.dirty;
    s->want = S.want;
    unlock();
}

bool theme_core_provenance(m80_cbor_writer_t *w)
{
    ui_theme_t eff, applied;
    bool have_eff = false, has_applied;
    theme_snapshot_t s;
    apply_lock(); /* the table in effect and theme-fw's view of it, consistently */
    if (ops()->current) {
        eff = *ops()->current();
        have_eff = true;
    }
    theme_core_snapshot(&s);
    lock();
    applied = S.applied;
    has_applied = S.has_applied;
    unlock();
    apply_unlock();

    /* a table theme-fw did not apply itself (e.g. SET dbg.theme {"id"}) reads as a pick */
    bool foreign = have_eff && has_applied && !theme_same_look(&eff, &applied);
    m80_cbor_kv_text(w, "source", foreign ? "pick" : SRC_NAME[s.src]);
    m80_cbor_put_text(w, "why");
    if (foreign || s.why == THEME_WHY_NONE || (unsigned)s.why >= sizeof WHY_NAME / sizeof WHY_NAME[0])
        m80_cbor_put_null(w);
    else
        m80_cbor_put_text(w, WHY_NAME[s.why]);
    m80_cbor_kv_uint(w, "colors", foreign ? 0 : s.colors);
    m80_cbor_kv_uint(w, "alt", s.alt);
    m80_cbor_put_text(w, "stored");
    if (s.stored_present) m80_cbor_put_text(w, s.stored);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "wp");
    if (s.wp >= 0) m80_cbor_put_uint(w, (uint64_t)s.wp);
    else m80_cbor_put_null(w);
    return true;
}

/* ------------------------------------------------------------------------------------------------ the picker */

static void entry_from_builtin(theme_entry_t *e, const ui_builtin_theme_t *b)
{
    e->kind = THEME_ENTRY_BUILTIN;
    e->colors = 0;
    size_t n = blen(b->name, THEME_NAME_MAX);
    memcpy(e->name, b->name, n);
    ui_theme_from_builtin(&e->t, b);
}

void theme_core_list(theme_list_t *out)
{
    memset(out, 0, sizeof *out);
    out->ring = -1;
    ui_theme_t eff;
    theme_default(&eff);
    if (ops()->current) eff = *ops()->current();
    for (int i = 0; i < UI_BUILTIN_THEME_COUNT; i++) entry_from_builtin(&out->e[out->n++], &UI_BUILTIN_THEMES[i]);

    bool listed = ui_theme_builtin(eff.id) != NULL;
    lock();
    if (act_used(&S.cur))
        for (int i = 0; i < S.cur.s.n_alt; i++) {
            const theme_alt_t *a = &S.cur.s.alt[i];
            theme_entry_t *e = &out->e[out->n++];
            e->kind = THEME_ENTRY_ALT;
            e->colors = a->colors;
            memcpy(e->name, a->name, sizeof e->name);
            e->t = a->t;
            if (strcmp(a->t.id, eff.id) == 0) listed = true;
        }
    uint8_t colors = S.colors;
    unlock();

    /* the active theme itself, named by its id, when that id is neither a built-in's nor in alt. A theme without an
     * id (a section whose "id" is absent or unusable: reported as "") is not listed: it has nothing to be named,
     * picked or reported by. */
    if (!listed && eff.id[0]) {
        theme_entry_t *e = &out->e[out->n++];
        e->kind = THEME_ENTRY_ACTIVE;
        e->colors = colors;
        memcpy(e->name, eff.id, blen(eff.id, UI_THEME_ID_MAX));
        e->t = eff;
    }
    /* The ring (contract "Themes on the keyboard"): the card whose id is the active theme's -- of several with that
     * id (an alt entry may reuse a built-in's), the first that also looks like the table in effect, else the first;
     * only if no card has the id, the first card whose colours and switches equal the table in effect; else none. */
    if (eff.id[0]) {
        for (int i = 0; i < out->n && out->ring < 0; i++)
            if (strcmp(out->e[i].t.id, eff.id) == 0 && theme_same_look(&out->e[i].t, &eff)) out->ring = (int8_t)i;
        for (int i = 0; i < out->n && out->ring < 0; i++)
            if (strcmp(out->e[i].t.id, eff.id) == 0) out->ring = (int8_t)i;
    }
    for (int i = 0; i < out->n && out->ring < 0; i++)
        if (theme_same_look(&out->e[i].t, &eff)) out->ring = (int8_t)i;
}

void theme_core_active_name(char *buf, size_t n)
{
    if (!buf || n == 0) return;
    char id[UI_THEME_ID_MAX + 1] = "";
    if (ops()->current) copy_id(id, ops()->current()->id);
    const char *name = id;
    char alt_name[THEME_NAME_MAX + 1] = "";
    const ui_builtin_theme_t *b = ui_theme_builtin(id);
    if (b) {
        name = b->name;
    } else {
        lock();
        if (act_used(&S.cur))
            for (int i = 0; i < S.cur.s.n_alt && !alt_name[0]; i++)
                if (strcmp(S.cur.s.alt[i].t.id, id) == 0) memcpy(alt_name, S.cur.s.alt[i].name, sizeof alt_name);
        unlock();
        if (alt_name[0]) name = alt_name;
    }
    size_t l = blen(name, n - 1);
    memcpy(buf, name, l);
    buf[l] = '\0';
}

int theme_pages(int n) { return n <= THEME_SLOTS ? 1 : (n + 4) / 5; }

int theme_page_of(int n, int index)
{
    if (n <= THEME_SLOTS || index < 0 || index >= n) return 0;
    return index / 5;
}

void theme_page_slots(int n, int page, int8_t slot[THEME_SLOTS])
{
    for (int k = 0; k < THEME_SLOTS; k++) slot[k] = THEME_SLOT_EMPTY;
    if (n <= THEME_SLOTS) { /* one page: the themes, then the hint card in the next free slot (none for exactly 6) */
        for (int k = 0; k < n && k < THEME_SLOTS; k++) slot[k] = (int8_t)k;
        if (n >= 0 && n < THEME_SLOTS) slot[n] = THEME_SLOT_HINT;
        return;
    }
    if (page < 0 || page >= theme_pages(n)) page = 0;
    for (int k = 0; k < 5; k++)
        if (page * 5 + k < n) slot[k] = (int8_t)(page * 5 + k);
    slot[5] = THEME_SLOT_MORE;
}

/* ------------------------------------------------------------------------------------------------ dbg.theme_act */

int theme_act_parse(m80_cbor_item_t value, profile_source_t *src, char *path, size_t path_n, bool *has_path,
                    const char **bad)
{
    static const char *const NAMES[] = {"neutral", "cache", "sync"};
    m80_cbor_item_t v;
    char s[8];
    path[0] = '\0';
    *has_path = false;
    if (m80_cbor_type(value) != M80_CBOR_MAP || !m80_cbor_map_get(value, "source", &v) ||
        !m80_cbor_get_text_buf(v, s, sizeof s)) {
        *bad = "source";
        return M80_ERR_BAD_PAYLOAD;
    }
    int k = 0;
    while (k < 3 && strcmp(s, NAMES[k]) != 0) k++;
    if (k == 3) {
        *bad = "source";
        return M80_ERR_BAD_PAYLOAD;
    }
    *src = (profile_source_t)k; /* PROFILE_SOURCE_NEUTRAL, _CACHE, _SYNC */
    if (m80_cbor_map_get(value, "path", &v) && !(v.n == 1 && v.p[0] == 0xF6)) { /* absent or null: no file */
        if (!m80_cbor_get_text_buf(v, path, path_n) || path[0] != '/' || strstr(path, "..") != NULL) {
            path[0] = '\0';
            *bad = "path";
            return M80_ERR_BAD_PAYLOAD;
        }
        *has_path = true;
    }
    return 0;
}

/* ------------------------------------------------------------------------------------------------ registrations */

static void section_on_activate(void *ctx, const profile_activation_t *a, const profile_section_data_t *d)
{
    (void)ctx;
    theme_core_on_activate(a, d);
}

static void section_on_store_changed(void *ctx)
{
    (void)ctx;
    theme_core_store_changed();
}

PROFILE_SECTION(theme_section, .name = THEME_KEY, .max_bytes = THEME_SECTION_MAX, .order = 100,
                .on_activate = section_on_activate, .on_store_changed = section_on_store_changed);

static bool key_encode(void *ctx, m80_cbor_writer_t *w)
{
    (void)ctx;
    return theme_core_encode(w);
}

static void key_outcome(void *ctx, sd_outcome_t o, const char *reason)
{
    (void)ctx;
    theme_core_outcome(o, reason);
}

SD_KEY(theme_key, .key = THEME_KEY, .label = "Theme", .encode = key_encode, .outcome = key_outcome);

/* The seam's dbg.theme asks theme-fw for its provenance keys (ui_theme.h; replaces the seam's weak default). */
bool ui_theme_dbg_provenance(m80_cbor_writer_t *w) { return theme_core_provenance(w); }
