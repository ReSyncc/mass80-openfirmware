/*
 * theme_core.c with fakes of every op (theme_ops_t): the activation statuses, the neutral-profile theme in NVS, picks
 * with and without a computer attached (fakes of sd_changed / sd_pending), held-back activations and the three
 * answers, dbg.theme's provenance, the picker list, its ring and pages, wallpaper selection and rotation, the cache
 * clean-up (a fake profile_each_section and directory), dbg.theme_act parsing, and the registrations.
 *
 * No other component's function is defined here: the seams are reached through the ops only (docs/EXTENDING.md, "Host tests share one binary").
 */
#include <string.h>
#include "tiny_test.h"
#include "theme_wallpaper.h"
#include "theme_test_util.h"

/* ------------------------------------------------------------------------------------------------ fakes */

#define MAX_FILES 160
#define MAX_PROFILES 4
static struct {
    ui_theme_t table;              /* the table in effect (the seam) */
    int applies, changes;          /* apply calls; applies that changed something (= full repaints) */
    int apply_lock_depth, lock_depth, max_lock_depth;
    bool lock_held_in_op;          /* an op ran with the state lock held (the core must never do that) */
    bool attached, pending;
    int changed_calls, pending_calls;
    bool nvs_has;
    char nvs[64];
    int nvs_writes;
    bool lit;
    uint8_t missing[8][32];        /* wallpaper files that are not usable */
    int n_missing;
    int usable_calls;
    char files[MAX_FILES][THEME_CACHE_NAME_MAX];
    int n_files;
    int removes;
    struct {
        profile_section_status_t st;
        uint8_t data[1024];
        size_t len;
    } prof[MAX_PROFILES];
    int n_prof;
} F;

static void f_lock(void)
{
    F.lock_depth++;
    if (F.lock_depth > F.max_lock_depth) F.max_lock_depth = F.lock_depth;
}
static void f_unlock(void) { F.lock_depth--; }
static void f_apply_lock(void) { F.apply_lock_depth++; }
static void f_apply_unlock(void) { F.apply_lock_depth--; }
static void in_op(void) { if (F.lock_depth) F.lock_held_in_op = true; }

static bool f_apply(const ui_theme_t *t)
{
    in_op();
    F.applies++;
    bool changed = !theme_same_look(&F.table, t);
    F.table = *t;
    for (int i = 0; i < UI_SWITCH_COUNT; i++) F.table.sw[i] = ui_theme_switch_in_effect((ui_switch_t)i, t->sw[i]);
    if (changed) F.changes++;
    return changed;
}
static const ui_theme_t *f_current(void) { in_op(); return &F.table; }
static bool f_nvs_load(char *buf, size_t n)
{
    in_op();
    if (!F.nvs_has) return false;
    strncpy(buf, F.nvs, n - 1);
    buf[n - 1] = 0;
    return true;
}
static bool f_nvs_store(const char *id)
{
    in_op();
    F.nvs_writes++;
    F.nvs_has = true;
    strncpy(F.nvs, id, sizeof F.nvs - 1);
    return true;
}
static bool f_sd_changed(const char *key)
{
    in_op();
    if (strcmp(key, "theme") == 0) F.changed_calls++;
    if (F.attached) F.pending = true;
    return F.attached;
}
static bool f_sd_pending(const char *key)
{
    in_op();
    F.pending_calls++;
    return strcmp(key, "theme") == 0 && F.pending;
}
static bool f_lit(void) { in_op(); return F.lit; }
static bool f_wp_usable(const uint8_t sha[32])
{
    in_op();
    F.usable_calls++;
    for (int i = 0; i < F.n_missing; i++)
        if (memcmp(F.missing[i], sha, 32) == 0) return false;
    return true;
}
static size_t f_each(const char *name, void (*fn)(void *, const uint8_t[16], const profile_section_data_t *),
                     void *ctx)
{
    in_op();
    static const uint8_t host[16];
    if (strcmp(name, "theme") != 0) return 0;
    for (int i = 0; i < F.n_prof; i++) {
        profile_section_data_t d = {.status = F.prof[i].st,
                                    .data = F.prof[i].st == PROFILE_SECTION_PRESENT ? F.prof[i].data : NULL,
                                    .len = F.prof[i].st == PROFILE_SECTION_PRESENT ? F.prof[i].len : 0};
        fn(ctx, host, &d);
    }
    return (size_t)F.n_prof;
}
static size_t f_cache_list(size_t skip, theme_cache_name_t *names, size_t max)
{
    in_op();
    size_t n = 0;
    for (int i = (int)skip; i < F.n_files && n < max; i++) memcpy(names[n++], F.files[i], THEME_CACHE_NAME_MAX);
    return n;
}
static bool f_cache_remove(const char *name)
{
    in_op();
    for (int i = 0; i < F.n_files; i++)
        if (strcmp(F.files[i], name) == 0) {
            memmove(F.files[i], F.files[i + 1], (size_t)(F.n_files - i - 1) * THEME_CACHE_NAME_MAX);
            F.n_files--;
            F.removes++;
            return true;
        }
    return false;
}

static const theme_ops_t FAKE = {
    .lock = f_lock, .unlock = f_unlock, .apply_lock = f_apply_lock, .apply_unlock = f_apply_unlock,
    .apply = f_apply, .current = f_current, .nvs_load = f_nvs_load, .nvs_store = f_nvs_store,
    .sd_changed = f_sd_changed, .sd_pending = f_sd_pending, .display_lit = f_lit, .wp_usable = f_wp_usable,
    .each_section = f_each, .cache_list = f_cache_list, .cache_remove = f_cache_remove,
};

/* A device that has just been powered on (NVS kept when keep_nvs) and booted: stored id read, neutral activation. */
static void boot(bool keep_nvs)
{
    bool has = F.nvs_has;
    char nvs[64];
    memcpy(nvs, F.nvs, sizeof nvs);
    memset(&F, 0, sizeof F);
    if (keep_nvs) {
        F.nvs_has = has;
        memcpy(F.nvs, nvs, sizeof nvs);
    }
    theme_default(&F.table);
    theme_core_init(&FAKE);
    theme_core_load_stored();
    profile_activation_t a = {.source = PROFILE_SOURCE_NEUTRAL};
    profile_section_data_t d = {.status = PROFILE_SECTION_NONE};
    theme_core_on_activate(&a, &d);
}

static uint8_t g_sec[THEME_SECTION_MAX + 16];

static void activate(profile_section_status_t st, const uint8_t *data, size_t len)
{
    profile_activation_t a = {.source = PROFILE_SOURCE_CACHE, .has_host = true};
    profile_section_data_t d = {.status = st, .data = data, .len = len};
    theme_core_on_activate(&a, &d);
}
static void activate_spec(const sec_spec_t *s) { activate(PROFILE_SECTION_PRESENT, g_sec, sec_build(s, g_sec, sizeof g_sec)); }
static void activate_fixture(int i)
{
    activate(PROFILE_SECTION_PRESENT, THEME_FX_SECTIONS[i].cbor, THEME_FX_SECTIONS[i].cbor_len);
}
static void activate_alt_example(void) { activate(PROFILE_SECTION_PRESENT, THEME_FX_ALT_CBOR, THEME_FX_ALT_CBOR_LEN); }

static bool table_is(const ui_theme_t *t, const char *builtin)
{
    ui_theme_t b;
    ui_theme_from_builtin(&b, ui_theme_builtin(builtin));
    return theme_same_look(t, &b);
}

/* dbg.theme's provenance keys, read back */
typedef struct {
    char source[16], why[16], stored[40];
    bool why_null, stored_null, wp_null;
    uint64_t colors, alt, wp;
} prov_t;

static const prov_t *prov(void)
{
    uint8_t buf[256];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    theme_core_provenance(&w);
    m80_cbor_map_end(&w);
    int n = m80_cbor_writer_finish(&w);
    static prov_t p;
    memset(&p, 0, sizeof p);
    strcpy(p.source, "?");
    m80_cbor_item_t m, v;
    if (n <= 0 || !m80_cbor_parse(buf, (size_t)n, &m)) return &p;
    if (m80_cbor_count(m) != 6) return &p; /* exactly the six keys */
    m80_cbor_map_get(m, "source", &v), m80_cbor_get_text_buf(v, p.source, sizeof p.source);
    m80_cbor_map_get(m, "why", &v);
    p.why_null = !m80_cbor_get_text_buf(v, p.why, sizeof p.why);
    m80_cbor_map_get(m, "colors", &v), m80_cbor_get_uint(v, &p.colors);
    m80_cbor_map_get(m, "alt", &v), m80_cbor_get_uint(v, &p.alt);
    m80_cbor_map_get(m, "stored", &v);
    p.stored_null = !m80_cbor_get_text_buf(v, p.stored, sizeof p.stored);
    m80_cbor_map_get(m, "wp", &v);
    p.wp_null = !m80_cbor_get_uint(v, &p.wp);
    return &p;
}

static theme_snapshot_t snap(void)
{
    theme_snapshot_t s;
    theme_core_snapshot(&s);
    return s;
}

static theme_list_t g_list;
static const theme_entry_t *list_entry(const char *id)
{
    F.apply_lock_depth++;
    theme_core_list(&g_list);
    F.apply_lock_depth--;
    for (int i = 0; i < g_list.n; i++)
        if (strcmp(g_list.e[i].t.id, id) == 0) return &g_list.e[i];
    return NULL;
}

static void pick(const char *id)
{
    const theme_entry_t *e = list_entry(id);
    if (e) theme_core_pick(e);
}

static void tick_ms(uint32_t *now, uint32_t ms)
{
    for (uint32_t t = 0; t < ms; t += 100) {
        *now += 100;
        theme_core_tick(*now);
    }
}

/* ------------------------------------------------------------------------------------------------ registrations */

static void test_section_registration_gets_the_boot_activation(void)
{
    const m80_reg_hook_t *h = m80_reg_hook("profile_boot");
    CHECK(h != NULL && h->init != NULL);
    memset(&F, 0, sizeof F);
    ui_theme_from_builtin(&F.table, ui_theme_builtin("ember")); /* anything but the neutral-profile theme */
    theme_core_init(&FAKE);
    h->init(NULL); /* every PROFILE_SECTION: theme's on_activate with the neutral activation */
    CHECK_EQ_INT(F.applies, 1);
    CHECK(table_is(&F.table, "graphite"));
    theme_snapshot_t s = snap();
    CHECK(s.neutral);
    CHECK_EQ_INT(s.src, THEME_SRC_DEFAULT);
    CHECK_EQ_INT(s.why, THEME_WHY_NO_SECTION);
}

/* ------------------------------------------------------------------------------------------------ activation */

static void test_activation_statuses(void)
{
    boot(false);
    prov_t p = *prov();
    CHECK_STR(p.source, "default");
    CHECK_STR(p.why, "no_section");
    CHECK(p.stored_null && p.wp_null);
    CHECK_EQ_INT(p.colors, 0);
    CHECK_EQ_INT(p.alt, 0);
    CHECK_STR(F.table.id, "graphite");

    activate_fixture(4); /* paper, from the cache */
    p = *prov();
    CHECK_STR(p.source, "section");
    CHECK(p.why_null);
    CHECK_EQ_INT(p.colors, 49);
    CHECK_STR(F.table.id, "paper");
    CHECK(table_is(&F.table, "paper"));

    activate(PROFILE_SECTION_ABSENT, NULL, 0); /* a profile without theme.cbor: back to the default */
    p = *prov();
    CHECK_STR(p.source, "default");
    CHECK_STR(p.why, "no_section");
    CHECK(table_is(&F.table, "graphite"));

    static const struct {
        profile_section_status_t st;
        const char *why;
    } cases[] = {{PROFILE_SECTION_TOO_LARGE, "unreadable"}, {PROFILE_SECTION_UNREADABLE, "unreadable"}};
    for (int i = 0; i < 2; i++) {
        activate_fixture(4);
        activate(cases[i].st, NULL, 0);
        p = *prov();
        CHECK_STR(p.source, "default");
        CHECK_STR(p.why, cases[i].why);
        CHECK(table_is(&F.table, "graphite"));
    }
    static const uint8_t junk[] = {0xa1, 0x61};
    activate_fixture(4);
    activate(PROFILE_SECTION_PRESENT, junk, sizeof junk);
    p = *prov();
    CHECK_STR(p.why, "malformed");
    CHECK(table_is(&F.table, "graphite"));
    sec_spec_t s = sec_paper();
    s.v = 2;
    activate_spec(&s);
    CHECK_STR(prov()->why, "version");

    /* sync is treated like cache */
    profile_activation_t a = {.source = PROFILE_SOURCE_SYNC, .has_host = true};
    profile_section_data_t d = {.status = PROFILE_SECTION_PRESENT, .data = THEME_FX_SECTIONS[2].cbor,
                                .len = THEME_FX_SECTIONS[2].cbor_len};
    theme_core_on_activate(&a, &d);
    CHECK_STR(prov()->source, "section");
    CHECK(table_is(&F.table, "midnight"));

    /* the neutral profile again: the neutral-profile theme (nothing stored: graphite) */
    a.source = PROFILE_SOURCE_NEUTRAL;
    d.status = PROFILE_SECTION_NONE;
    theme_core_on_activate(&a, &d);
    CHECK(table_is(&F.table, "graphite"));
    CHECK_STR(prov()->why, "no_section");
    CHECK(!F.lock_held_in_op);
    CHECK_EQ_INT(F.max_lock_depth, 1); /* the state lock is a leaf */
}

static void test_reapplying_an_identical_theme_changes_nothing(void)
{
    boot(false);
    activate_fixture(4);
    int changes = F.changes;
    CHECK_EQ_INT(changes, 1);
    for (int i = 0; i < 3; i++) activate_fixture(4); /* the repeated activations of an unchanged profile */
    CHECK_EQ_INT(F.changes, changes);
    activate_fixture(3);
    CHECK_EQ_INT(F.changes, changes + 1);
}

static void test_short_section_mixes_with_the_default(void)
{
    boot(false);
    sec_spec_t s = sec_paper();
    s.c_bytes = 20;
    activate_spec(&s);
    prov_t p = *prov();
    CHECK_STR(p.source, "section");
    CHECK_EQ_INT(p.colors, 10);
    CHECK_EQ_INT(F.table.rgb565[0], fx_words("paper")[0]);
    CHECK_EQ_INT(F.table.rgb565[48], UI_BUILTIN_THEMES[0].rgb565[48]);
}

/* ------------------------------------------------------------------------------------------------ provenance */

static void test_provenance_of_a_table_theme_fw_did_not_apply(void)
{
    boot(false);
    activate_fixture(4);
    ui_theme_from_builtin(&F.table, ui_theme_builtin("slate")); /* SET dbg.theme {"id": "slate"} */
    prov_t p = *prov();
    CHECK_STR(p.source, "pick");
    CHECK(p.why_null);
    CHECK_EQ_INT(p.colors, 0);
    ui_theme_from_builtin(&F.table, ui_theme_builtin("paper")); /* back to what theme-fw applied */
    CHECK_STR(prov()->source, "section");
    CHECK_EQ_INT(prov()->colors, 49);
}

/* ------------------------------------------------------------------------------------------------ neutral theme */

static void test_neutral_profile_theme_from_nvs(void)
{
    memset(&F, 0, sizeof F);
    F.nvs_has = true;
    strcpy(F.nvs, "slate");
    boot(true);
    CHECK(table_is(&F.table, "slate"));
    CHECK_STR(F.table.id, "slate");
    prov_t p = *prov();
    CHECK_STR(p.source, "default");
    CHECK_STR(p.why, "no_section");
    CHECK_STR(p.stored, "slate");
    activate(PROFILE_SECTION_ABSENT, NULL, 0); /* a host profile without a section: the default, not the stored one */
    CHECK(table_is(&F.table, "graphite"));

    strcpy(F.nvs, "aurora"); /* not a built-in */
    boot(true);
    CHECK(table_is(&F.table, "graphite"));
    CHECK_STR(prov()->stored, "aurora");
    CHECK_EQ_INT(F.nvs_writes, 0);
}

static void test_pick_without_computer(void)
{
    boot(false);
    pick("slate"); /* a built-in: applied at once, stored */
    CHECK_EQ_INT(F.changes, 1);
    CHECK(table_is(&F.table, "slate"));
    CHECK_EQ_INT(F.changed_calls, 1);
    CHECK_EQ_INT(F.nvs_writes, 1);
    CHECK_STR(F.nvs, "slate");
    prov_t p = *prov();
    CHECK_STR(p.source, "pick");
    CHECK(p.why_null);
    CHECK_STR(p.stored, "slate");
    CHECK(!snap().pick_reported);
    uint8_t buf[32];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    CHECK(theme_core_encode(&w)); /* (never asked for without a computer; harmless) */
    boot(true); /* restart: starts in slate */
    CHECK(table_is(&F.table, "slate"));
    CHECK_STR(prov()->stored, "slate");
    CHECK_STR(prov()->source, "default");

    /* an alt theme: applied, not stored; the next activation replaces it; after a restart it is gone */
    activate_alt_example();
    CHECK(table_is(&F.table, "graphite"));
    CHECK_EQ_INT(prov()->alt, 2);
    pick("tide");
    CHECK_STR(F.table.id, "tide");
    CHECK_EQ_INT(F.nvs_writes, 0);
    CHECK_STR(prov()->stored, "slate");
    CHECK_STR(prov()->source, "pick");
    CHECK_EQ_INT(prov()->colors, 49); /* its words came from the section's alt entry */
    activate_alt_example();
    CHECK_STR(F.table.id, "graphite");
    CHECK_STR(prov()->source, "section");
    pick("dawn");
    boot(true);
    CHECK(table_is(&F.table, "slate"));
    CHECK_EQ_INT(F.nvs_writes, 0);
}

static void test_pick_with_computer_attached(void)
{
    uint8_t buf[32];
    m80_cbor_writer_t w;
    boot(false);
    activate_alt_example();
    F.attached = true;
    pick("slate");
    CHECK(table_is(&F.table, "slate")); /* applied at once */
    CHECK_EQ_INT(F.changed_calls, 1);
    CHECK_EQ_INT(F.nvs_writes, 0); /* stored: unchanged */
    CHECK(prov()->stored_null);
    CHECK(snap().pick_reported);
    m80_cbor_writer_init(&w, buf, sizeof buf);
    CHECK(theme_core_encode(&w)); /* the report's value: the picked id */
    CHECK_EQ_INT(m80_cbor_writer_finish(&w), 6);
    CHECK_MEM(buf, 6, "\x65slate", 6);

    /* pending: an activation is held back, the pick stays on screen */
    int changes = F.changes;
    activate_fixture(4);
    CHECK(table_is(&F.table, "slate"));
    CHECK_EQ_INT(F.changes, changes);
    theme_snapshot_t s = snap();
    CHECK(s.held);
    CHECK_STR(s.held_id, "paper");
    CHECK_STR(prov()->source, "pick");
    activate_fixture(3); /* the latest one is kept */
    s = snap();
    CHECK_STR(s.held_id, "ember");

    /* rejected: the held-back activation (at the next tick) */
    F.pending = false;
    theme_core_outcome(SD_OUTCOME_REJECTED, "unknown theme");
    CHECK(snap().dirty);
    theme_core_tick(100);
    CHECK(table_is(&F.table, "ember"));
    CHECK_STR(prov()->source, "section");
    CHECK(!snap().held);

    /* rejected without a held-back activation: the current profile's theme again */
    pick("midnight");
    theme_core_outcome(SD_OUTCOME_REJECTED, "theme needs fixing");
    theme_core_tick(200);
    CHECK(table_is(&F.table, "ember"));
    CHECK_STR(prov()->source, "section");

    /* ok with a held-back activation of the picked id: applied, source section */
    pick("paper");
    activate_fixture(4);
    CHECK(snap().held);
    CHECK_STR(prov()->source, "pick");
    F.pending = false;
    theme_core_outcome(SD_OUTCOME_OK, NULL);
    theme_core_tick(300);
    CHECK(table_is(&F.table, "paper"));
    CHECK_STR(prov()->source, "section");
    CHECK(!snap().pick);

    /* ok with a held-back activation of another id (it predates the pick): the pick stays */
    F.pending = true;
    pick("midnight");
    activate_alt_example();
    F.pending = false;
    theme_core_outcome(SD_OUTCOME_OK, NULL);
    theme_core_tick(400);
    CHECK(table_is(&F.table, "midnight"));
    CHECK_STR(prov()->source, "pick");
    CHECK_EQ_INT(prov()->alt, 2); /* its profile data is current */
    activate_fixture(1);         /* ... and the next activation applies as usual */
    CHECK(table_is(&F.table, "slate"));
    CHECK_STR(prov()->source, "section");

    /* ok without a held-back activation: the pick stays until the next activation */
    pick("ember");
    F.pending = false;
    theme_core_outcome(SD_OUTCOME_OK, NULL);
    theme_core_tick(500);
    CHECK(table_is(&F.table, "ember"));
    CHECK_STR(prov()->source, "pick");
    activate_fixture(1);
    CHECK(table_is(&F.table, "slate"));

    /* dropped: the held-back activation if any, else the pick stays */
    pick("paper");
    activate_fixture(2);
    F.pending = false;
    theme_core_outcome(SD_OUTCOME_DROPPED, NULL);
    theme_core_tick(600);
    CHECK(table_is(&F.table, "midnight"));
    CHECK_STR(prov()->source, "section");
    pick("paper");
    F.pending = false;
    theme_core_outcome(SD_OUTCOME_DROPPED, NULL);
    theme_core_tick(700);
    CHECK(table_is(&F.table, "paper"));
    CHECK_STR(prov()->source, "pick");

    CHECK_EQ_INT(F.nvs_writes, 0); /* nothing is ever stored on these paths */
    CHECK(prov()->stored_null);
    CHECK(!F.lock_held_in_op);
    CHECK_EQ_INT(F.max_lock_depth, 1);
}

static void test_pick_of_an_alt_entry_with_a_builtin_id_is_not_stored(void)
{
    boot(false);
    sec_spec_t s = sec_paper();
    s.alt_n = 1;
    s.alt[0] = alt_from("slate", "Not Slate", "ember");
    activate_spec(&s);
    const theme_entry_t *e = list_entry("slate");
    CHECK(e && e->kind == THEME_ENTRY_BUILTIN);
    CHECK_EQ_INT(g_list.n, 6);
    CHECK_EQ_INT(g_list.e[5].kind, THEME_ENTRY_ALT);
    CHECK_STR(g_list.e[5].name, "Not Slate");
    theme_core_pick(&g_list.e[5]);
    CHECK(table_is(&F.table, "ember"));
    CHECK_EQ_INT(F.nvs_writes, 0);
    list_entry("x"); /* two cards with the id "slate": the ring goes to the one that also looks like the table */
    CHECK_EQ_INT(g_list.ring, 5);
    pick("slate");
    list_entry("x");
    CHECK_EQ_INT(g_list.ring, 1);
}

/* ------------------------------------------------------------------------------------------------ the picker */

static void test_list_names_and_ring(void)
{
    char name[64];
    boot(false);
    list_entry("x");
    CHECK_EQ_INT(g_list.n, 5);
    CHECK_EQ_INT(g_list.ring, 0);
    static const char *const ids[] = {"graphite", "slate", "midnight", "ember", "paper"};
    static const char *const names[] = {"Graphite", "Slate", "Midnight", "Ember", "Paper"};
    for (int i = 0; i < 5; i++) {
        CHECK_STR(g_list.e[i].t.id, ids[i]);
        CHECK_STR(g_list.e[i].name, names[i]);
        CHECK_EQ_INT(g_list.e[i].kind, THEME_ENTRY_BUILTIN);
        CHECK(table_is(&g_list.e[i].t, ids[i])); /* each card in its own theme */
    }
    theme_core_active_name(name, sizeof name);
    CHECK_STR(name, "Graphite");

    activate_alt_example(); /* the two alt themes follow the built-ins */
    list_entry("x");
    CHECK_EQ_INT(g_list.n, 7);
    CHECK_STR(g_list.e[5].t.id, "tide");
    CHECK_STR(g_list.e[6].t.id, "dawn");
    CHECK_STR(g_list.e[5].name, "Tide");
    CHECK_EQ_INT(g_list.e[5].kind, THEME_ENTRY_ALT);
    CHECK_EQ_INT(g_list.ring, 0);
    /* the fixture's tide has exactly slate's colours and switches (and dawn paper's): the ring goes by id first, so
     * Tide is ringed, not Slate (and Dawn, not Paper) */
    pick("tide");
    list_entry("x");
    CHECK_EQ_INT(g_list.ring, 5);
    theme_core_active_name(name, sizeof name);
    CHECK_STR(name, "Tide");
    pick("dawn");
    list_entry("x");
    CHECK_EQ_INT(g_list.ring, 6);
    pick("paper");
    list_entry("x");
    CHECK_EQ_INT(g_list.ring, 4);
    {
        sec_spec_t m = sec_paper(); /* an alt theme that looks like no built-in: ringed itself once picked */
        m.alt_n = 1;
        m.alt[0] = alt_from("moss", "Moss", "slate");
        m.alt[0].c_bytes = 96;
        activate_spec(&m);
        pick("moss");
        list_entry("x");
        CHECK_EQ_INT(g_list.ring, 5);
    }

    /* the active theme in neither list (a ninth user theme): listed last, named by its id, and ringed by its id even
     * though it looks exactly like ember */
    sec_spec_t s = sec_paper();
    s.id_text = "ninth";
    s.words = fx_words("ember");
    for (int i = 0; i < 4; i++) s.sw[i] = THEME_FX_SECTIONS[3].sw[i];
    s.alt_n = 1;
    s.alt[0] = alt_from("tide", "Tide", "slate");
    activate_spec(&s);
    list_entry("x");
    CHECK_EQ_INT(g_list.n, 7);
    CHECK_EQ_INT(g_list.e[6].kind, THEME_ENTRY_ACTIVE);
    CHECK_STR(g_list.e[6].name, "ninth");
    CHECK_STR(g_list.e[6].t.id, "ninth");
    CHECK_EQ_INT(g_list.ring, 6);
    theme_core_active_name(name, sizeof name);
    CHECK_STR(name, "ninth");

    /* one that equals no other card: the extra card, again */
    s.sw[2] = 1; /* solid bars: unlike ember */
    activate_spec(&s);
    list_entry("x");
    CHECK_EQ_INT(g_list.ring, 6);

    /* the active theme's id is an alt entry's: no extra card, the alt name is shown */
    s = sec_paper();
    s.id_text = "tide";
    s.words = fx_words("slate");
    s.alt_n = 1;
    s.alt[0] = alt_from("tide", "Tide", "slate");
    activate_spec(&s);
    list_entry("x");
    CHECK_EQ_INT(g_list.n, 6);
    theme_core_active_name(name, sizeof name);
    CHECK_STR(name, "Tide");

    /* two lists of the same state compare equal byte for byte (the picker diffs them) */
    theme_list_t a, b;
    theme_core_list(&a);
    theme_core_list(&b);
    CHECK(memcmp(&a, &b, sizeof a) == 0);
}

/* The ring by id first; only if no card has the active id, the first card that looks like the table in effect;
 * else none (contract "Themes on the keyboard", decision 2026-11-13). */
static void test_ring_by_id_then_by_look(void)
{
    boot(false);
    /* a table applied by someone else (SET dbg.theme-style): id graphite, paper's colours -> Graphite, by id */
    ui_theme_from_builtin(&F.table, ui_theme_builtin("paper"));
    memset(F.table.id, 0, sizeof F.table.id);
    strcpy(F.table.id, "graphite");
    list_entry("x");
    CHECK_EQ_INT(g_list.n, 5);
    CHECK_EQ_INT(g_list.ring, 0);

    /* an id no card has, as the table in effect has no id: the first card that looks like it -- Slate */
    ui_theme_from_builtin(&F.table, ui_theme_builtin("slate"));
    memset(F.table.id, 0, sizeof F.table.id);
    list_entry("x");
    CHECK_EQ_INT(g_list.n, 5); /* (a theme without an id gets no card of its own) */
    CHECK_EQ_INT(g_list.ring, 1);

    /* ... and one that looks like no card: nothing is ringed */
    F.table.rgb565[UI_TK_ACCENT] ^= 0x0841;
    list_entry("x");
    CHECK_EQ_INT(g_list.n, 5);
    CHECK_EQ_INT(g_list.ring, -1);

    /* the same through a section without an id: equal to paper -> Paper ringed; unlike anything -> none */
    sec_spec_t s = sec_paper();
    s.id_len = T_ABSENT;
    activate_spec(&s);
    CHECK_STR(F.table.id, "");
    CHECK_STR(prov()->source, "section");
    list_entry("x");
    CHECK_EQ_INT(g_list.n, 5);
    CHECK_EQ_INT(g_list.ring, 4);
    s.c_bytes = 96;
    activate_spec(&s);
    list_entry("x");
    CHECK_EQ_INT(g_list.n, 5);
    CHECK_EQ_INT(g_list.ring, -1);
    char name[64];
    theme_core_active_name(name, sizeof name);
    CHECK_STR(name, "");
}

static void test_list_of_fourteen(void)
{
    boot(false);
    sec_spec_t s = sec_paper();
    s.id_text = "zeta";
    s.words = fx_words("midnight");
    s.c_bytes = 90; /* unlike any card */
    s.alt_n = 8;
    static const char *const ids[] = {"a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8"};
    for (int i = 0; i < 8; i++) s.alt[i] = alt_from(ids[i], ids[i], i % 2 ? "slate" : "paper");
    activate_spec(&s);
    list_entry("x");
    CHECK_EQ_INT(g_list.n, 14);
    CHECK_EQ_INT(g_list.ring, 13);
    CHECK_EQ_INT(theme_pages(g_list.n), 3);
    CHECK_EQ_INT(theme_page_of(g_list.n, g_list.ring), 2);
}

static void check_slots(int n, int page, const int8_t want[THEME_SLOTS])
{
    int8_t got[THEME_SLOTS];
    theme_page_slots(n, page, got);
    CHECK_MEM(got, THEME_SLOTS, want, THEME_SLOTS);
}

static void test_pages(void)
{
    enum { H = THEME_SLOT_HINT, M = THEME_SLOT_MORE, E = THEME_SLOT_EMPTY };
    CHECK_EQ_INT(theme_pages(5), 1);
    CHECK_EQ_INT(theme_pages(6), 1);
    CHECK_EQ_INT(theme_pages(7), 2);
    CHECK_EQ_INT(theme_pages(10), 2);
    CHECK_EQ_INT(theme_pages(11), 3);
    CHECK_EQ_INT(theme_pages(13), 3);
    CHECK_EQ_INT(theme_pages(14), 3);
    check_slots(5, 0, (const int8_t[]){0, 1, 2, 3, 4, H});
    check_slots(3, 0, (const int8_t[]){0, 1, 2, H, E, E});
    check_slots(6, 0, (const int8_t[]){0, 1, 2, 3, 4, 5});
    check_slots(7, 0, (const int8_t[]){0, 1, 2, 3, 4, M});
    check_slots(7, 1, (const int8_t[]){5, 6, E, E, E, M});
    check_slots(10, 1, (const int8_t[]){5, 6, 7, 8, 9, M});
    check_slots(14, 2, (const int8_t[]){10, 11, 12, 13, E, M});
    check_slots(14, 3, (const int8_t[]){0, 1, 2, 3, 4, M}); /* out of range: the first page */
    CHECK_EQ_INT(theme_page_of(6, 5), 0);
    CHECK_EQ_INT(theme_page_of(7, 4), 0);
    CHECK_EQ_INT(theme_page_of(7, 5), 1);
    CHECK_EQ_INT(theme_page_of(10, 9), 1);
    CHECK_EQ_INT(theme_page_of(14, 13), 2);
    CHECK_EQ_INT(theme_page_of(14, -1), 0);
}

/* ------------------------------------------------------------------------------------------------ wallpapers */

static void test_wallpaper_selection_and_rotation(void)
{
    uint32_t now = 0;
    boot(false);
    sec_spec_t s = sec_paper();
    s.wp_n = 5;
    s.wp_seed = 0x40;
    s.wp_len[2] = 31; /* not a 32-byte string: skipped */
    wp_hash(&s, 0, F.missing[0]); /* entry 0's file is missing */
    F.n_missing = 1;
    s.wp_rotate_s = 0;
    F.lit = true;
    activate_spec(&s);
    CHECK_EQ_INT(prov()->wp, 1); /* the first usable entry */
    CHECK(!prov()->wp_null);
    tick_ms(&now, 600000); /* wp_rotate_s 0: never */
    CHECK_EQ_INT(prov()->wp, 1);

    s.wp_rotate_s = 60;
    activate_spec(&s);
    CHECK_EQ_INT(prov()->wp, 1);
    tick_ms(&now, 59900); /* (the first tick starts the interval) */
    CHECK_EQ_INT(prov()->wp, 1);
    tick_ms(&now, 200);
    CHECK_EQ_INT(prov()->wp, 3); /* 2 skipped */
    tick_ms(&now, 60000);
    CHECK_EQ_INT(prov()->wp, 4);
    tick_ms(&now, 60000);
    CHECK_EQ_INT(prov()->wp, 1); /* wraps; 0 skipped */
    F.lit = false;              /* display OFF or AMBIENT: no advance */
    tick_ms(&now, 300000);
    CHECK_EQ_INT(prov()->wp, 1);
    F.lit = true;
    tick_ms(&now, 60100);
    CHECK_EQ_INT(prov()->wp, 3);
    wp_hash(&s, 4, F.missing[1]); /* a file gone since the activation: skipped at its turn */
    F.n_missing = 2;
    tick_ms(&now, 60000);
    CHECK_EQ_INT(prov()->wp, 1);

    s.wp_rotate_s = 1; /* 1-59 act as 60 */
    F.n_missing = 1;
    activate_spec(&s);
    tick_ms(&now, 59900);
    CHECK_EQ_INT(prov()->wp, 1);
    tick_ms(&now, 200);
    CHECK_EQ_INT(prov()->wp, 3);

    s.wp_n = 1; /* nothing usable: null */
    activate_spec(&s);
    CHECK(prov()->wp_null);
    tick_ms(&now, 120000);
    CHECK(prov()->wp_null);
    s.wp_n = T_ABSENT;
    activate_spec(&s);
    CHECK(prov()->wp_null);
    s.wp_n = 3;
    s.v = 2; /* ignored with the rest of the section */
    activate_spec(&s);
    CHECK(prov()->wp_null);
    CHECK_STR(prov()->why, "version");
    s.v = 1;
    activate_spec(&s);
    CHECK_EQ_INT(prov()->wp, 1);
    activate(PROFILE_SECTION_ABSENT, NULL, 0);
    CHECK(prov()->wp_null);
    CHECK(!F.lock_held_in_op);
}

/* theme_wallpaper.h (theme amendment T2): the selection dbg.theme "wp" names, and a generation that changes exactly
 * when that selection changes. */
static void test_wallpaper_seam_follows_the_selection(void)
{
    uint32_t now = 0;
    uint8_t sha[32], want[32];
    boot(false);
    CHECK(!theme_wallpaper_selected(sha));
    uint32_t g = theme_wallpaper_gen();
    sec_spec_t s = sec_paper();
    s.wp_n = 3;
    s.wp_seed = 0x60;
    s.wp_rotate_s = 60;
    F.lit = true;
    activate_spec(&s); /* selects entry 0 */
    CHECK_EQ_INT(prov()->wp, 0);
    CHECK(theme_wallpaper_selected(sha));
    wp_hash(&s, 0, want);
    CHECK(memcmp(sha, want, 32) == 0);
    CHECK(theme_wallpaper_gen() != g);
    g = theme_wallpaper_gen();
    activate_spec(&s); /* the same selection again: no change */
    CHECK_EQ_INT(theme_wallpaper_gen(), g);
    tick_ms(&now, 30000); /* within the interval */
    CHECK_EQ_INT(theme_wallpaper_gen(), g);
    tick_ms(&now, 30100); /* a rotation step: entry 1 */
    CHECK_EQ_INT(prov()->wp, 1);
    CHECK(theme_wallpaper_gen() != g);
    CHECK(theme_wallpaper_selected(sha));
    wp_hash(&s, 1, want);
    CHECK(memcmp(sha, want, 32) == 0);
    g = theme_wallpaper_gen();
    s.wp_seed = 0x70; /* another profile, the same index, another picture */
    activate_spec(&s);
    CHECK_EQ_INT(prov()->wp, 0);
    CHECK(theme_wallpaper_gen() != g);
    g = theme_wallpaper_gen();
    activate(PROFILE_SECTION_ABSENT, NULL, 0); /* none selected */
    CHECK(prov()->wp_null);
    CHECK(!theme_wallpaper_selected(sha));
    CHECK(theme_wallpaper_gen() != g);
    g = theme_wallpaper_gen();
    activate(PROFILE_SECTION_ABSENT, NULL, 0);
    CHECK_EQ_INT(theme_wallpaper_gen(), g);
    CHECK(!F.lock_held_in_op);
}

static void add_file(const char *name) { strncpy(F.files[F.n_files++], name, THEME_CACHE_NAME_MAX - 1); }

static void hex_of(const uint8_t sha[32], char out[65])
{
    static const char *const D = "0123456789abcdef";
    for (int i = 0; i < 32; i++) out[2 * i] = D[sha[i] >> 4], out[2 * i + 1] = D[sha[i] & 15];
    out[64] = 0;
}

static void add_profile(profile_section_status_t st, const sec_spec_t *s)
{
    F.prof[F.n_prof].st = st;
    F.prof[F.n_prof].len = s ? sec_build(s, F.prof[F.n_prof].data, sizeof F.prof[F.n_prof].data) : 0;
    F.n_prof++;
}

static bool has_file(const char *name)
{
    for (int i = 0; i < F.n_files; i++)
        if (strcmp(F.files[i], name) == 0) return true;
    return false;
}

static void test_cache_clean_up(void)
{
    char h[8][65];
    uint8_t sha[32];
    boot(false);
    for (int i = 0; i < 8; i++) {
        memset(sha, 0xa0 + i, 32);
        hex_of(sha, h[i]);
    }
    sec_spec_t a = sec_paper(), b = sec_paper(), c = sec_paper();
    a.wp_n = 2, a.wp_seed = 0xa0; /* references h0, h1 */
    b.wp_n = 1, b.wp_seed = 0xa3; /* references h3 */
    c.v = 2, c.wp_n = 1, c.wp_seed = 0xa5; /* a newer layout: its files are kept too */
    add_profile(PROFILE_SECTION_PRESENT, &a);
    add_profile(PROFILE_SECTION_PRESENT, &b);
    add_profile(PROFILE_SECTION_ABSENT, NULL);
    add_profile(PROFILE_SECTION_PRESENT, &c);
    for (int i = 0; i < 8; i++) add_file(h[i]);
    add_file("junk.txt");
    char upper[65];
    strcpy(upper, h[0]);
    for (int i = 0; upper[i]; i++)
        if (upper[i] >= 'a') upper[i] = (char)(upper[i] - 32);
    add_file(upper);
    theme_core_store_changed();
    CHECK_EQ_INT(F.n_files, 4);
    CHECK(has_file(h[0]) && has_file(h[1]) && has_file(h[3]) && has_file(h[5]));

    /* a profile whose section cannot be read: its references are unknown, nothing is removed */
    add_file(h[2]);
    add_file("junk.txt");
    F.prof[2].st = PROFILE_SECTION_UNREADABLE;
    theme_core_store_changed();
    CHECK_EQ_INT(F.n_files, 6);
    F.prof[2].st = PROFILE_SECTION_TOO_LARGE;
    theme_core_store_changed();
    CHECK_EQ_INT(F.n_files, 6);

    /* no cached profile: everything goes */
    F.n_prof = 0;
    theme_core_store_changed();
    CHECK_EQ_INT(F.n_files, 0);

    /* more files than one batch: three referenced, spread over 150 */
    F.n_prof = 0;
    sec_spec_t big = sec_paper();
    big.wp_n = 3;
    big.wp_seed = 0x20;
    add_profile(PROFILE_SECTION_PRESENT, &big);
    for (int i = 0; i < 150; i++) {
        memset(sha, 0, 32);
        sha[0] = (uint8_t)i;
        sha[1] = 0x99;
        if (i == 10 || i == 80 || i == 149) memset(sha, 0x20 + (i == 10 ? 0 : i == 80 ? 1 : 2), 32);
        char n[65];
        hex_of(sha, n);
        add_file(n);
    }
    theme_core_store_changed();
    CHECK_EQ_INT(F.n_files, 3);
    for (int i = 0; i < 3; i++) {
        memset(sha, 0x20 + i, 32);
        char n[65];
        hex_of(sha, n);
        CHECK(has_file(n));
    }
    CHECK(!F.lock_held_in_op);
}

/* ------------------------------------------------------------------------------------------------ dbg.theme_act */

static int parse(const char *src, const char *path, int path_kind, profile_source_t *out_src, char *out_path,
                 bool *has, const char **bad)
{
    uint8_t buf[512];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    if (src) m80_cbor_kv_text(&w, "source", src);
    if (path_kind == 1) m80_cbor_kv_text(&w, "path", path);
    if (path_kind == 2) m80_cbor_put_text(&w, "path"), m80_cbor_put_null(&w);
    if (path_kind == 3) m80_cbor_kv_uint(&w, "path", 3);
    m80_cbor_map_end(&w);
    m80_cbor_item_t it;
    m80_cbor_parse(buf, (size_t)m80_cbor_writer_finish(&w), &it);
    *bad = NULL;
    return theme_act_parse(it, out_src, out_path, 256, has, bad);
}

static void test_act_request(void)
{
    profile_source_t src;
    char path[256];
    bool has;
    const char *bad;
    CHECK_EQ_INT(parse("cache", "/t/paper.cbor", 1, &src, path, &has, &bad), 0);
    CHECK_EQ_INT(src, PROFILE_SOURCE_CACHE);
    CHECK(has);
    CHECK_STR(path, "/t/paper.cbor");
    CHECK_EQ_INT(parse("sync", NULL, 2, &src, path, &has, &bad), 0);
    CHECK_EQ_INT(src, PROFILE_SOURCE_SYNC);
    CHECK(!has);
    CHECK_EQ_INT(parse("neutral", NULL, 0, &src, path, &has, &bad), 0);
    CHECK_EQ_INT(src, PROFILE_SOURCE_NEUTRAL);
    CHECK(!has);
    CHECK_EQ_INT(parse("Cache", "/x", 1, &src, path, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "source");
    CHECK_EQ_INT(parse(NULL, "/x", 1, &src, path, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "source");
    CHECK_EQ_INT(parse("cache", NULL, 3, &src, path, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "path");
    CHECK_EQ_INT(parse("cache", "relative", 1, &src, path, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "path");
    CHECK_EQ_INT(parse("cache", "/a/../b", 1, &src, path, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "path");
    uint8_t one = 0x01;
    m80_cbor_item_t notmap = {&one, 1};
    CHECK_EQ_INT(theme_act_parse(notmap, &src, path, sizeof path, &has, &bad), M80_ERR_BAD_PAYLOAD);
}

TT_SUITE(run_theme_core_tests, 1000)
{
    RUN(test_section_registration_gets_the_boot_activation);
    RUN(test_activation_statuses);
    RUN(test_reapplying_an_identical_theme_changes_nothing);
    RUN(test_short_section_mixes_with_the_default);
    RUN(test_provenance_of_a_table_theme_fw_did_not_apply);
    RUN(test_neutral_profile_theme_from_nvs);
    RUN(test_pick_without_computer);
    RUN(test_pick_with_computer_attached);
    RUN(test_pick_of_an_alt_entry_with_a_builtin_id_is_not_stored);
    RUN(test_list_names_and_ring);
    RUN(test_ring_by_id_then_by_look);
    RUN(test_list_of_fourteen);
    RUN(test_pages);
    RUN(test_wallpaper_selection_and_rotation);
    RUN(test_wallpaper_seam_follows_the_selection);
    RUN(test_cache_clean_up);
    RUN(test_act_request);
    theme_core_init(NULL); /* leave the default ops for any later suite (the profile stub's boot run) */
}
