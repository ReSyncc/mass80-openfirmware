/* Screen protection, portable part: pixel-shift orbit, static watchdog, ambient walk (protect_core.h). */
#include "protect_core.h"
#include <string.h>

/* ---------------------------------------------------------------------------------------------- pixel shift */
/* Square spiral from the centre: right 1, down 1, left 2, up 2, right 3, down 3, ... clipped to the 7x7 square;
 * the outward half visits every point of the square once, the inward half retraces it, so the orbit is closed
 * and every move is one pixel. */
static void spiral(uint32_t n, int *dx, int *dy)
{
    int x = 0, y = 0;
    uint32_t i = 0;
    for (int len = 1; i < n; len++) {
        const int dir1 = (len & 1) ? 1 : -1;
        for (int k = 0; k < len && i < n; k++, i++) x += dir1;   /* horizontal leg */
        for (int k = 0; k < len && i < n; k++, i++) y += dir1;   /* vertical leg */
    }
    *dx = x;
    *dy = y;
}

void protect_orbit(uint32_t i, int *dx, int *dy)
{
    const uint32_t out = (2 * PROTECT_SHIFT_MAX + 1) * (2 * PROTECT_SHIFT_MAX + 1); /* 49 points: 0..48 */
    i %= PROTECT_ORBIT_LEN;
    /* the 7x7 spiral ends with a final partial leg; positions 0..48 stay inside +-3 */
    spiral(i < out ? i : PROTECT_ORBIT_LEN - i, dx, dy);
}

void protect_shift_at(uint64_t now_ms, int *dx, int *dy)
{
    protect_orbit((uint32_t)((now_ms / PROTECT_SHIFT_STEP_MS) % PROTECT_ORBIT_LEN), dx, dy);
}

/* ---------------------------------------------------------------------------------------------- watchdog */
void protect_wd_init(protect_wd_t *wd, uint32_t limit_ms, uint64_t now)
{
    memset(wd, 0, sizeof *wd);
    wd->limit_ms = limit_ms;
    wd->static_since_ms = now;
}

void protect_wd_set_limit(protect_wd_t *wd, uint32_t limit_ms) { wd->limit_ms = limit_ms; }

void protect_wd_reset(protect_wd_t *wd, uint64_t now)
{
    wd->have_ref = false;
    wd->fired = false;
    wd->static_since_ms = now;
}

void protect_wd_rebase(protect_wd_t *wd, const uint8_t luma[PROTECT_WD_N])
{
    memcpy(wd->ref, luma, PROTECT_WD_N);
    wd->have_ref = true;
}

bool protect_wd_feed(protect_wd_t *wd, const uint8_t luma[PROTECT_WD_N], bool lit, uint64_t now)
{
    if (!lit) {
        protect_wd_reset(wd, now);
        return false;
    }
    if (!wd->have_ref) {
        protect_wd_rebase(wd, luma);
        return false;
    }
    unsigned changed = 0;
    for (unsigned i = 0; i < PROTECT_WD_N; i++) {
        const int d = (int)luma[i] - (int)wd->ref[i];
        if (d > PROTECT_WD_TOL || d < -PROTECT_WD_TOL) changed++;
    }
    wd->last_permille = (uint16_t)(changed * 1000u / PROTECT_WD_N);
    if (wd->last_permille >= PROTECT_WD_CHANGE_PERMILLE) {
        /* the picture changed: a new spell starts from this frame */
        protect_wd_rebase(wd, luma);
        wd->fired = false;
        wd->static_since_ms = now;
        return false;
    }
    if (!wd->fired && now - wd->static_since_ms >= wd->limit_ms) {
        wd->fired = true;
        return true;
    }
    return false;
}

static uint8_t luma565(uint16_t p)
{
    const unsigned r = (p >> 11) & 0x1F, g = (p >> 5) & 0x3F, b = p & 0x1F;
    /* 8-bit channels, then Y ~ (2R + 5G + B) / 8 */
    const unsigned r8 = (r << 3) | (r >> 2), g8 = (g << 2) | (g >> 4), b8 = (b << 3) | (b >> 2);
    return (uint8_t)((2 * r8 + 5 * g8 + b8) / 8);
}

void protect_wd_sample_rgb565(const uint16_t *fb, int w, int h, int stride, uint8_t luma[PROTECT_WD_N])
{
    for (int gy = 0; gy < PROTECT_WD_GRID; gy++) {
        const int y = (2 * gy + 1) * h / (2 * PROTECT_WD_GRID);
        for (int gx = 0; gx < PROTECT_WD_GRID; gx++) {
            const int x = (2 * gx + 1) * w / (2 * PROTECT_WD_GRID);
            luma[gy * PROTECT_WD_GRID + gx] = luma565(fb[(size_t)y * (size_t)stride + (size_t)x]);
        }
    }
}

/* ---------------------------------------------------------------------------------------------- ambient walk */
static int tri(uint32_t t, int range)
{
    if (range <= 0) return 0;
    const uint32_t period = 2u * (uint32_t)range;
    const uint32_t m = t % period;
    return (int)(m <= (uint32_t)range ? m : period - m);
}

void protect_ambient_pos(uint32_t k, int w, int h, int scr_w, int scr_h, int *x, int *y)
{
    /* start near the centre, then bounce around the free area */
    const int rx = scr_w - w, ry = scr_h - h;
    *x = tri(k * 37u + (uint32_t)(rx > 0 ? rx / 2 : 0), rx);
    *y = tri(k * 23u + (uint32_t)(ry > 0 ? ry / 2 : 0), ry);
}
