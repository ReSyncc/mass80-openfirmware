/*
 * The start-up screen's portable core (boot_core.h): stage registry, signals and the view. Host-tested
 * (test_host/test_boot_core.c); no ESP-IDF, no LVGL, no locking, no clock.
 */
#include <stdio.h>
#include <string.h>
#include "boot_core.h"
#include "ui_theme.h"

static boot_core_state_t S;

void boot_core_swap_state(boot_core_state_t *st)
{
    boot_core_state_t t = S;
    S = *st;
    *st = t;
}

/* ------------------------------------------------------------------------------------------------ helpers */
/* now - since, or 0 if `since` is later (a view asked for a moment before a signal it already knows about) */
static uint32_t since(uint32_t now, uint32_t t) { return (int32_t)(now - t) > 0 ? now - t : 0; }

uint8_t boot_fill(unsigned completed, unsigned total)
{
    if (total == 0 || completed >= total) return BOOT_SEGMENTS;
    /* round(12 k / S), halves up: floor((24 k + S) / 2 S) */
    return (uint8_t)((2u * BOOT_SEGMENTS * completed + total) / (2u * total));
}

void boot_segment_xy(int i, int *x, int *y)
{
    /* grid cell (column, row) of segments 1..12, clockwise from the top-left corner; the middle 2 x 2 is empty */
    static const uint8_t COL[BOOT_SEGMENTS] = {0, 1, 2, 3, 3, 3, 3, 2, 1, 0, 0, 0};
    static const uint8_t ROW[BOOT_SEGMENTS] = {0, 0, 0, 0, 1, 2, 3, 3, 3, 3, 2, 1};
    if (i < 0 || i >= BOOT_SEGMENTS) i = 0;
    *x = BOOT_RING_X + COL[i] * (UI_SIZE_BOOT_SEGMENT + UI_SIZE_BOOT_GAP);
    *y = BOOT_RING_Y + ROW[i] * (UI_SIZE_BOOT_SEGMENT + UI_SIZE_BOOT_GAP);
}

const ui_builtin_theme_t *boot_theme_pick(const char *id)
{
    const ui_builtin_theme_t *t = (id && id[0]) ? ui_theme_builtin(id) : NULL;
    return t ? t : ui_theme_builtin(UI_THEME_DEFAULT_ID);
}

uint8_t boot_badge_radius(const ui_builtin_theme_t *t)
{
    uint8_t set = t ? t->switches[UI_SWITCH_RADIUS] : UI_THEME_DEFAULT_RADIUS;
    if (set >= UI_RADIUS_SET_COUNT) set = UI_THEME_DEFAULT_RADIUS;
    return UI_RADIUS_TABLE[set][UI_RADIUS_BADGE];
}

/* ------------------------------------------------------------------------------------------------ the registry */
static bool before(const boot_stage_t *a, const boot_stage_t *b)
{
    if (a->order != b->order) return a->order < b->order;
    return strcmp(a->id ? a->id : "", b->id ? b->id : "") < 0;
}

void boot_stage_register(boot_stage_t *s)
{
    boot_stage_t **p = &S.stages;
    while (*p && !before(s, *p)) p = &(*p)->next;
    s->next = *p;
    *p = s;
}

size_t boot_core_count(void)
{
    size_t n = 0;
    for (const boot_stage_t *s = S.stages; s; s = s->next) n++;
    return n;
}

const boot_stage_t *boot_core_first(void) { return S.stages; }

static boot_stage_t *find(const char *id)
{
    if (!id) return NULL;
    for (boot_stage_t *s = S.stages; s; s = s->next)
        if (s->id && strcmp(s->id, id) == 0) return s;
    return NULL;
}

const boot_stage_t *boot_core_find(const char *id) { return find(id); }

int boot_core_index(const boot_stage_t *s)
{
    int i = 0;
    for (const boot_stage_t *t = S.stages; t; t = t->next, i++)
        if (t == s) return i;
    return -1;
}

static boot_stage_t *stage_at(size_t i)
{
    boot_stage_t *s = S.stages;
    while (s && i--) s = s->next;
    return s;
}

size_t boot_core_completed(void)
{
    size_t k = 0;
    for (const boot_stage_t *s = S.stages; s && s->done; s = s->next) k++;
    return k;
}

size_t boot_core_check(void (*fn)(void *ctx, const boot_stage_t *s), void *ctx)
{
    size_t n = 0;
    for (const boot_stage_t *s = S.stages; s; s = s->next) {
        if (s->name && s->name[0] && strlen(s->name) <= BOOT_STAGE_NAME_MAX) continue;
        n++;
        if (fn) fn(ctx, s);
    }
    return n;
}

/* ------------------------------------------------------------------------------------------------ signals */
static void complete(boot_stage_t *s, int index, uint32_t now, uint32_t *mask)
{
    if (s->done) return;
    s->done = true;
    s->done_ms = now;
    if (!s->started) {             /* never signalled: it ran from the end of the stage before it */
        s->started = true;
        s->started_ms = now;
    }
    if (mask && index >= 0 && index < 32) *mask |= 1u << index;
}

/* After stages completed: the lit count, the pulse, the long-wait clock and the end of start-up follow. */
static void advanced(size_t k_before, uint32_t now)
{
    const size_t total = boot_core_count();
    const size_t k = boot_core_completed();
    if (k == k_before) return;
    /* the stage the long wait waited for has completed after all: the progress look returns, and the long-wait
     * clock starts over for whatever comes next */
    if (S.lit && !S.finished && since(now, S.long_ms) >= UI_MOTION_BOOT_LONG_MS) S.long_ms = now;
    const uint8_t f = boot_fill((unsigned)k, (unsigned)total);
    if (f != S.fill) {
        S.fill = f;
        S.pulse_ms = now;          /* a new waiting segment starts its pulse in color.off */
    }
    if (k == total && !S.finished) {
        S.finished = true;
        S.finished_ms = now;
    }
}

bool boot_core_start(const char *id, uint32_t now, uint32_t *completed)
{
    if (completed) *completed = 0;
    boot_stage_t *s = find(id);
    if (!s) return false;
    const size_t k = boot_core_completed();
    int i = 0;
    for (boot_stage_t *t = S.stages; t && t != s; t = t->next, i++) complete(t, i, now, completed);
    if (!s->started) {
        s->started = true;
        s->started_ms = now;
    }
    advanced(k, now);
    return true;
}

bool boot_core_done(const char *id, uint32_t now, uint32_t *completed)
{
    if (completed) *completed = 0;
    boot_stage_t *s = find(id);
    if (!s) return false;
    const size_t k = boot_core_completed();
    int i = 0;
    for (boot_stage_t *t = S.stages; t; t = t->next, i++) {
        complete(t, i, now, completed);
        if (t == s) break;
    }
    advanced(k, now);
    return true;
}

uint32_t boot_core_finish(uint32_t now)
{
    uint32_t mask = 0;
    const size_t k = boot_core_completed();
    int i = 0;
    for (boot_stage_t *t = S.stages; t; t = t->next, i++) complete(t, i, now, &mask);
    advanced(k, now);
    if (!S.finished) {             /* no stage at all */
        S.finished = true;
        S.finished_ms = now;
        S.fill = BOOT_SEGMENTS;
    }
    return mask;
}

void boot_core_shown(uint32_t now)
{
    if (S.shown) return;
    S.shown = true;
    S.shown_ms = now;
    S.pulse_ms = now;
}

void boot_core_lit(uint32_t now)
{
    if (S.lit) return;
    S.lit = true;
    S.lit_ms = now;
    S.long_ms = now;
    if (!S.shown) boot_core_shown(now);
}

void boot_core_home(uint32_t now)
{
    if (S.home) return;
    S.home = true;
    S.home_ms = now;
}

void boot_core_restart(boot_restart_t r)
{
    if (S.restart == BOOT_RESTART_NONE && r != BOOT_RESTART_NONE) S.restart = (uint8_t)r;
}

void boot_core_times(boot_times_t *t)
{
    t->shown = S.shown;
    t->lit = S.lit;
    t->finished = S.finished;
    t->home = S.home;
    t->shown_ms = S.shown_ms;
    t->lit_ms = S.lit_ms;
    t->finished_ms = S.finished_ms;
    t->home_ms = S.home_ms;
    t->restart = S.restart;
}

/* ------------------------------------------------------------------------------------------------ the view */
/* When the stage start-up is in began: its start signal, else the end of the stage before it, else the first draw. */
static uint32_t stage_began(size_t k)
{
    const boot_stage_t *s = stage_at(k);
    if (s && s->started) return s->started_ms;
    const boot_stage_t *prev = k ? stage_at(k - 1) : NULL;
    return prev ? prev->done_ms : S.shown_ms;
}

void boot_core_view(uint32_t now, boot_view_t *v)
{
    memset(v, 0, sizeof *v);
    v->waiting = v->travel = -1;
    v->version = true;
    const size_t total = boot_core_count();
    const size_t k = boot_core_completed();
    v->stage = k < total ? stage_at(k) : NULL;

    if (S.restart != BOOT_RESTART_NONE) {           /* all unlit, no waiting segment, the restart line */
        v->look = BOOT_LOOK_RESTART;
        snprintf(v->line, sizeof v->line, "%s", S.restart == BOOT_RESTART_SAFE    ? BOOT_RESTART_SAFE_TEXT
                                                : S.restart == BOOT_RESTART_FLASH ? BOOT_RESTART_FLASH_TEXT
                                                                                  : BOOT_RESTART_TEXT);
        return;
    }
    if (S.home) {
        v->look = BOOT_LOOK_HOME;
        return;
    }
    if (S.finished) {                               /* all twelve lit for motion.boot-hold, the minimum time wins */
        v->look = BOOT_LOOK_DONE;
        v->lit = BOOT_SEGMENTS;
        memset(v->seg, BOOT_SEG_LIT, sizeof v->seg);
        v->handover = S.lit && since(now, S.finished_ms) >= UI_MOTION_BOOT_HOLD_MS &&
                      since(now, S.lit_ms) >= UI_MOTION_BOOT_MIN_MS;
        return;
    }
    if (S.lit && since(now, S.long_ms) >= UI_MOTION_BOOT_LONG_MS) {
        /* no accent anywhere: one muted segment travels clockwise from where the waiting segment was */
        v->look = BOOT_LOOK_LONG;
        const uint32_t entered = S.long_ms + UI_MOTION_BOOT_LONG_MS;
        v->travel = (int8_t)((S.fill % BOOT_SEGMENTS + since(now, entered) / UI_MOTION_BOOT_TRAVEL_MS) % BOOT_SEGMENTS);
        v->seg[v->travel] = BOOT_SEG_TRAVEL;
        v->wordmark_off = true;
        v->second_line = true;
        v->version = false;
        snprintf(v->line, sizeof v->line, BOOT_LONG_PREFIX "%s", v->stage && v->stage->name ? v->stage->name : "");
        return;
    }
    v->look = BOOT_LOOK_PROGRESS;
    v->lit = S.fill;
    for (int i = 0; i < S.fill && i < BOOT_SEGMENTS; i++) v->seg[i] = BOOT_SEG_LIT;
    if (S.fill < BOOT_SEGMENTS) {
        v->waiting = (int8_t)S.fill;
        /* off, unlit, off, ... every motion.boot-pulse */
        v->seg[S.fill] = (since(now, S.pulse_ms) / UI_MOTION_BOOT_PULSE_MS) % 2 ? BOOT_SEG_UNLIT : BOOT_SEG_WAITING;
    }
    if (v->stage && since(now, stage_began(k)) >= UI_MOTION_BOOT_STAGE_HINT_MS)
        snprintf(v->line, sizeof v->line, "%s", v->stage->name ? v->stage->name : "");
}
