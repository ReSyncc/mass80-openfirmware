/*
 * Screen protection, the portable part (docs/DESIGN-sleep.md "Display protection"): the pixel-shift orbit, the
 * static-content watchdog and the ambient clock's walk. Pure functions of injected time and samples; host-tested.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- pixel shift: a square spiral out to +-PROTECT_SHIFT_MAX and back in, one 1-px step per period -------- */
#define PROTECT_SHIFT_MAX 3
#define PROTECT_SHIFT_STEP_MS 60000u
#define PROTECT_ORBIT_LEN 96          /* 49 points out (the whole 7x7 square), 47 back */

/** Offset at orbit position i (any i; the orbit repeats). Consecutive positions are 1 px apart (8-neighbours). */
void protect_orbit(uint32_t i, int *dx, int *dy);
/** Offset at time now_ms: protect_orbit(now_ms / PROTECT_SHIFT_STEP_MS). */
void protect_shift_at(uint64_t now_ms, int *dx, int *dy);

/* ---- static-content watchdog -------------------------------------------------------------------------------- */
/* The frame is sampled on a grid (luma, 0..255). The frame "changed" when at least PROTECT_WD_CHANGE_PERMILLE of
 * the samples differ from the reference by more than PROTECT_WD_TOL; anything less (a clock digit, a counter) is
 * "nearly unchanged". While lit, a frame nearly unchanged for limit_ms fires the watchdog (once per static spell). */
#define PROTECT_WD_GRID 30            /* 30 x 30 samples */
#define PROTECT_WD_N (PROTECT_WD_GRID * PROTECT_WD_GRID)
#define PROTECT_WD_TOL 24
#define PROTECT_WD_CHANGE_PERMILLE 100

typedef struct {
    uint8_t ref[PROTECT_WD_N];
    bool have_ref;
    bool fired;
    uint32_t limit_ms;
    uint64_t static_since_ms;
    uint16_t last_permille;           /* share of samples that differed from the reference at the last feed */
} protect_wd_t;

void protect_wd_init(protect_wd_t *wd, uint32_t limit_ms, uint64_t now);
void protect_wd_set_limit(protect_wd_t *wd, uint32_t limit_ms);
/** Start a new static spell (touch, or the display is not lit). The reference is taken at the next feed. */
void protect_wd_reset(protect_wd_t *wd, uint64_t now);
/** The frame was moved on purpose (pixel shift): take this as the new reference, the spell goes on. */
void protect_wd_rebase(protect_wd_t *wd, const uint8_t luma[PROTECT_WD_N]);
/** A new sample. Returns true exactly when the spell reaches the limit while lit. */
bool protect_wd_feed(protect_wd_t *wd, const uint8_t luma[PROTECT_WD_N], bool lit, uint64_t now);
/** Sample an RGB565 frame (w x h, stride in pixels) on the grid, cell centres. */
void protect_wd_sample_rgb565(const uint16_t *fb, int w, int h, int stride, uint8_t luma[PROTECT_WD_N]);

/* ---- ambient clock: a slow walk over the whole screen --------------------------------------------------------- */
#define PROTECT_AMBIENT_STEP_MS 30000u

/** Top-left of a w x h box at walk step k, inside a scr_w x scr_h screen (triangle waves, 37 / 23 px per step). */
void protect_ambient_pos(uint32_t k, int w, int h, int scr_w, int scr_h, int *x, int *y);

#ifdef __cplusplus
}
#endif
