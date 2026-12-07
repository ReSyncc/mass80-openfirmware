/*
 * The start-up screen's portable core (design/screens/keyboard/boot.md, design/components/keyboard/boot-ring.md): the
 * stage registry and the state the signals drive, and -- as a pure function of that state and the time -- everything
 * the screen shows: which segments are lit, waiting or travelling, the stage line, the long-wait look, the restart look
 * and the moment of the cut to Home. No locking and no clock here: the device glue (boot_esp.c) holds its lock around
 * these calls and passes the time; the host tests (test_host/test_boot_core.c) pass a fake one.
 *
 * Timings are the UI_MOTION_BOOT_* macros of the generated ui_tokens.h, geometry the UI_SIZE_BOOT_* ones.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "boot_stage.h"
#include "ui_tokens.h"

#ifdef __cplusplus
extern "C" {
#endif

#define BOOT_SEGMENTS 12
#define BOOT_LINE_MAX 48               /* "STILL STARTING: " + a name of BOOT_STAGE_NAME_MAX + NUL fits */

/* The layout of design/screens/keyboard/boot.md "Layout" (480 x 480): ring box, wordmark, the three lines. */
#define BOOT_RING_X ((UI_SIZE_CANVAS - UI_SIZE_BOOT_RING) / 2)   /* 164 */
#define BOOT_RING_Y 136
#define BOOT_TEXT_X UI_SIZE_MARGIN                              /* 16 */
#define BOOT_TEXT_W (UI_SIZE_CANVAS - 2 * UI_SIZE_MARGIN)       /* 448 */
#define BOOT_WORDMARK_Y 316
#define BOOT_LINE_Y 404                                         /* the stage line */
#define BOOT_LINE2_Y 424                                        /* the second line (long wait) */
#define BOOT_VERSION_Y 440
#define BOOT_WORDMARK_TRACKING 4                                /* a literal of the wordmark only (boot.md) */
#define BOOT_WORDMARK "MASS 80"
#define BOOT_LONG_HINT "FOR SAFE MODE: PLUG IN, THEN HOLD THE SCREEN"   /* safemode trigger 4's wording rule */
#define BOOT_LONG_PREFIX "STILL STARTING: "
#define BOOT_RESTART_TEXT "RESTARTING"
#define BOOT_RESTART_SAFE_TEXT "RESTARTING IN SAFE MODE"
#define BOOT_RESTART_FLASH_TEXT "RESTARTING IN FLASH MODE"

typedef enum {
    BOOT_SEG_UNLIT = 0,     /* color.track */
    BOOT_SEG_WAITING,       /* color.off: the waiting segment's bright half of the pulse */
    BOOT_SEG_LIT,           /* color.accent */
    BOOT_SEG_TRAVEL,        /* color.muted: the travelling segment of the long wait */
} boot_seg_t;

typedef enum {
    BOOT_LOOK_PROGRESS = 0, /* start, progress, slow stage */
    BOOT_LOOK_DONE,         /* all twelve lit, held until the cut */
    BOOT_LOOK_LONG,         /* past motion.boot-long */
    BOOT_LOOK_RESTART,      /* a restart was requested */
    BOOT_LOOK_HOME,         /* handed over: the start-up screen is gone */
} boot_look_t;

/* The restart looks (boot.md "States"): "RESTARTING", "RESTARTING IN SAFE MODE" (also the home hold), "RESTARTING IN
 * FLASH MODE" (Enter flash mode, REBOOT "bootloader"). */
typedef enum { BOOT_RESTART_NONE = 0, BOOT_RESTART_NORMAL, BOOT_RESTART_SAFE, BOOT_RESTART_FLASH } boot_restart_t;

/** What the screen shows at a given moment. */
typedef struct {
    boot_look_t look;
    uint8_t seg[BOOT_SEGMENTS];     /* boot_seg_t per segment, segment 1 (top-left) first, clockwise */
    uint8_t lit;                    /* segments lit by the fill rule (0 in the long-wait and restart looks) */
    int8_t waiting;                 /* index of the waiting segment, -1 if none */
    int8_t travel;                  /* index of the travelling segment, -1 if none */
    char line[BOOT_LINE_MAX];       /* the stage line, "" when not shown */
    bool second_line;               /* BOOT_LONG_HINT (long wait) */
    bool version;                   /* "M80FW <version>" (not in the long-wait look) */
    bool wordmark_off;              /* the wordmark in color.off instead of color.text (long wait) */
    const boot_stage_t *stage;      /* the stage start-up is in (the first not completed), NULL once all are */
    bool handover;                  /* done, held long enough and on screen long enough: cut to Home now */
} boot_view_t;

/** Fill rule: with `total` stages, when the first `completed` have completed, segments 1 to round(12 x completed /
 *  total) are lit, halves rounded up (0 stages: 12). */
uint8_t boot_fill(unsigned completed, unsigned total);

/** Screen position of segment i (0-based; boot-ring.md "Anatomy": clockwise from the top-left corner). */
void boot_segment_xy(int i, int *x, int *y);

/** The built-in theme whose id is `id`, else Graphite (no id, "" or not a built-in: a user theme is never used). */
const ui_builtin_theme_t *boot_theme_pick(const char *id);
/** radius.badge of a built-in theme's radius set (the segments' corners). */
uint8_t boot_badge_radius(const ui_builtin_theme_t *t);

/* ------------------------------------------------------------------------------------------------ the registry */
size_t boot_core_count(void);
const boot_stage_t *boot_core_first(void);           /* then s->next */
const boot_stage_t *boot_core_find(const char *id);
/** Index (position in the sequence) of stage s, or -1. */
int boot_core_index(const boot_stage_t *s);
/** How many stages, from the first, have completed. */
size_t boot_core_completed(void);
/** Registrations whose name is missing or longer than BOOT_STAGE_NAME_MAX: fn(ctx, stage) each; returns the count. */
size_t boot_core_check(void (*fn)(void *ctx, const boot_stage_t *s), void *ctx);

/* ------------------------------------------------------------------------------------------------ signals */
/* Each returns false for an unknown id. *completed (may be NULL) gets a bit per stage (bit = index, first 32 only)
 * that this call completed. */
bool boot_core_start(const char *id, uint32_t now, uint32_t *completed);
bool boot_core_done(const char *id, uint32_t now, uint32_t *completed);
uint32_t boot_core_finish(uint32_t now);
/** The start-up screen was drawn for the first time (before the backlight). */
void boot_core_shown(uint32_t now);
/** The backlight is on: the screen is visible (motion.boot-min and motion.boot-long count from here). */
void boot_core_lit(uint32_t now);
/** The cut to Home happened. */
void boot_core_home(uint32_t now);
/** A restart was requested (NORMAL, SAFE or FLASH; the first request stands). */
void boot_core_restart(boot_restart_t r);

/** What to show at `now`. */
void boot_core_view(uint32_t now, boot_view_t *v);

typedef struct {
    bool shown, lit, finished, home;
    uint32_t shown_ms, lit_ms, finished_ms, home_ms;
    uint8_t restart;                /* boot_restart_t */
} boot_times_t;
void boot_core_times(boot_times_t *t);

/* ------------------------------------------------------------------------------------------------ tests */
typedef struct {
    boot_stage_t *stages;           /* registered, sorted by (order, id) */
    bool shown, lit, finished, home;
    uint32_t shown_ms, lit_ms, finished_ms, home_ms;
    uint32_t pulse_ms;              /* the waiting segment last moved: its pulse starts over (color.off first) */
    uint32_t long_ms;               /* origin of the long-wait clock: lit, then every completion that ended a long wait */
    uint8_t fill;                   /* lit segments now */
    uint8_t restart;                /* boot_restart_t */
} boot_core_state_t;

/** Exchange the global state with *st (call twice to restore); a zeroed one is an empty registry before start-up. */
void boot_core_swap_state(boot_core_state_t *st);

#ifdef __cplusplus
}
#endif
