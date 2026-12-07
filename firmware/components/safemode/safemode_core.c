/* Safe mode, portable part: boot record + start-up decision (safemode_core.h). Host-tested (test_host/). */
#include "safemode_core.h"
#include <stdio.h>
#include <string.h>

uint32_t sm_crc32_le(uint32_t crc, const void *data, size_t n)
{
    const uint8_t *p = (const uint8_t *)data;
    crc = ~crc;
    while (n--) {
        crc ^= *p++;
        for (int k = 0; k < 8; k++) crc = (crc >> 1) ^ (0xEDB88320u & (0u - (crc & 1u)));
    }
    return ~crc;
}

uint32_t sm_crc32(const void *data, size_t n) { return sm_crc32_le(0, data, n); }

static uint32_t record_crc(const sm_record_t *rec) { return sm_crc32(rec, offsetof(sm_record_t, crc)); }

bool sm_record_valid(const sm_record_t *rec)
{
    return rec->magic == SM_RECORD_MAGIC && rec->version == SM_RECORD_VERSION && rec->crc == record_crc(rec);
}

void sm_record_seal(sm_record_t *rec)
{
    rec->magic = SM_RECORD_MAGIC;
    rec->version = SM_RECORD_VERSION;
    rec->crc = record_crc(rec);
}

void sm_boot_begin(sm_record_t *rec, sm_reset_kind_t reset, sm_result_t *r)
{
    memset(r, 0, sizeof *r);
    r->touch_ready_ms = r->touch_finger_ms = -1;
    r->record_valid = reset != SM_RESET_POWER_ON && sm_record_valid(rec);
    if (!r->record_valid) memset(rec, 0, sizeof *rec);       /* power loss or corruption: start from zero */

    uint32_t failed = rec->boot_count;                        /* includes the boot that ended before this one */
    const uint32_t flags = rec->flags;
    if ((flags & SM_FLAG_RESTART_EXPECTED) && reset == SM_RESET_SOFTWARE && failed > 0) failed--;
    r->escalated = (flags & SM_FLAG_ESCALATED) != 0;
    if (r->escalated && failed > 0) failed--;                 /* layer (b) restarted on purpose: not a failed start */
    r->failed_starts = (uint16_t)(failed > 0xFFFEu ? 0xFFFEu : failed);
    r->bypassed = (flags & SM_FLAG_BYPASS) != 0;
    r->lift_first = r->bypassed && (flags & SM_FLAG_LIFT_FIRST);
    if (!r->bypassed) {
        const uint32_t carried = (flags & SM_FLAG_REASON_MASK) >> SM_FLAG_REASON_SHIFT;
        if (r->escalated)                                     /* the decision of the boot before the full reset */
            r->reason = carried >= SM_REASON_BOOT_LOOP && carried <= SM_REASON_HOME_HOLD ? (sm_reason_t)carried
                                                                                        : SM_REASON_REQUESTED;
        else if (failed >= SM_BOOT_LOOP_LIMIT) r->reason = SM_REASON_BOOT_LOOP;
        else if (flags & SM_FLAG_SAFE_REQUEST)                /* REBOOT safe / bootloader, or the home hold */
            r->reason = carried == SM_REASON_HOME_HOLD ? SM_REASON_HOME_HOLD : SM_REASON_REQUESTED;
        else if (!r->record_valid && reset == SM_RESET_RTC_WDT) {
            /* the RTC watchdog's full reset is how layer (b) restarts; if the record did not survive it, the request
             * it carried is unknown: safe mode anyway, so a lost record cannot loop back into a normal start */
            r->reason = SM_REASON_REQUESTED;
            r->record_lost = true;
        }
        /* flash mode: asked for, or the flash-mode screen was up when layer (b) restarted (whatever the cause) */
        if (r->reason == SM_REASON_REQUESTED || r->escalated) r->flash = (flags & SM_FLAG_FLASH_REQUEST) != 0;
    }
    rec->boot_count = (uint16_t)(r->failed_starts + 1u);      /* the running boot is unconfirmed until proven */
    rec->flags = 0;                                           /* every request is one-shot */
    sm_record_seal(rec);
}

bool sm_panel_sample(const sm_hw_t *hw, sm_panel_sample_t *s)
{
    memset(s, 0, sizeof *s);
    const uint32_t t0 = hw->now_ms(hw->ctx);
    if (hw->pogo_power && !hw->pogo_power(hw->ctx)) {         /* no supply for the pads: nothing to read */
        s->state = SM_PANEL_NO_POWER;
        s->ms = hw->now_ms(hw->ctx) - t0;
        return false;
    }
    hw->sleep_ms(hw->ctx, SM_PANEL_SETTLE_MS);
    bool same = true;
    for (unsigned i = 0; i < SM_PANEL_SAMPLES; i++) {         /* always all of them: the log shows every read */
        if (i) hw->sleep_ms(hw->ctx, SM_PANEL_SAMPLE_MS);
        s->raw[i] = hw->read_pogo(hw->ctx);
        s->nraw++;
        if (s->raw[i] != s->raw[0]) same = false;
    }
    s->state = same ? SM_PANEL_STABLE : SM_PANEL_UNSTABLE;
    s->value = same ? s->raw[0] : 0;
    s->ms = hw->now_ms(hw->ctx) - t0;
    return same;
}

bool sm_panel_armed(int seen) { return seen >= 0 && seen <= 0xFF && seen != (int)SM_PANEL_NONE; }

bool sm_panel_removed(bool armed, const sm_panel_sample_t *early)
{
    return armed && early->state == SM_PANEL_STABLE && early->value == SM_PANEL_NONE;
}

bool sm_panel_arm_value(const sm_panel_sample_t *early, int stored, uint8_t *value)
{
    if (early->state != SM_PANEL_STABLE || early->value == SM_PANEL_NONE) return false;
    if (stored == (int)early->value) return false;            /* already armed with this panel: no write */
    *value = early->value;
    return true;
}

bool sm_finger_held(const sm_hw_t *hw, bool reset, sm_result_t *r)
{
#define NOW() (hw->now_ms(hw->ctx))
    const uint32_t t0 = NOW();
    r->touch_ready_ms = r->touch_finger_ms = -1;
    r->touch_reset = reset;
    if (!hw->touch_open(hw->ctx, reset)) {
        r->touch = SM_TOUCH_NO_CONTROLLER;
        r->touch_ms = NOW() - t0;
        return false;
    }
    const uint32_t rel = NOW();                   /* the controller's reset was released just now (or not reset) */
    sm_touch_t out = SM_TOUCH_NO_FINGER;
    sm_touch_sample_t s;
    bool answered = false;
    int32_t down = -1;                            /* the finger's first sample, ms after rel */
    uint32_t window_from;                         /* ms after rel */

    /* 1. its first valid report: it says it has started, or reports a touch. An FT5x06 answers on I2C at once after
     *    its reset but reports "no touch" until it scans, so a single early read proves nothing (seen on the unit). */
    for (;;) {
        const uint32_t at = NOW() - rel;
        s.ready = false;
        s.points = -1;
        const bool ok = hw->touch_read(hw->ctx, &s);
        if (ok) answered = true;
        if (ok && (s.ready || s.points > 0)) {
            r->touch_ready_ms = (int32_t)at;
            if (s.points > 0) down = (int32_t)at;
            window_from = at;
            break;
        }
        const uint32_t e = NOW() - rel;
        if (!answered && e >= SM_TOUCH_ABSENT_MS) { out = SM_TOUCH_NO_CONTROLLER; goto done; }
        if (e >= SM_TOUCH_READY_MAX_MS) { window_from = e; break; }   /* never ready: the window runs from here */
        hw->sleep_ms(hw->ctx, SM_TOUCH_POLL_MS);
    }

    /* 2. the window: a finger that is down at its start (held since before power-on) or arrives during it */
    while (down < 0) {
        if (NOW() - rel >= window_from + SM_TOUCH_WINDOW_MS) {
            out = r->touch_ready_ms >= 0 ? SM_TOUCH_NO_FINGER : SM_TOUCH_NOT_READY;
            goto done;
        }
        if (NOW() - t0 + SM_TOUCH_POLL_MS > SM_TOUCH_BUDGET_MS) { out = SM_TOUCH_TIMEOUT; goto done; }
        hw->sleep_ms(hw->ctx, SM_TOUCH_POLL_MS);
        const uint32_t at = NOW() - rel;
        s.ready = false;
        s.points = -1;
        if (!hw->touch_read(hw->ctx, &s)) continue;           /* no answer this time: nothing seen */
        if (s.points > 0) down = (int32_t)at;
        if ((s.ready || s.points > 0) && r->touch_ready_ms < 0) r->touch_ready_ms = (int32_t)at;   /* a late start */
    }
    r->touch_finger_ms = down;

    /* 3. the hold: continuously down for SM_TOUCH_HOLD_MS from its first sample */
    for (;;) {
        if (NOW() - rel - (uint32_t)down >= SM_TOUCH_HOLD_MS) { out = SM_TOUCH_HELD; break; }
        if (NOW() - t0 + SM_TOUCH_POLL_MS > SM_TOUCH_BUDGET_MS) { out = SM_TOUCH_TIMEOUT; break; }
        hw->sleep_ms(hw->ctx, SM_TOUCH_POLL_MS);
        s.ready = false;
        s.points = -1;
        if (!hw->touch_read(hw->ctx, &s) || s.points < 0) { out = SM_TOUCH_LOST; break; }
        if (s.points == 0) { out = SM_TOUCH_RELEASED; break; }
    }
done:
    hw->touch_close(hw->ctx);
    r->touch = out;
    r->touch_ms = NOW() - t0;
#undef NOW
    return out == SM_TOUCH_HELD;
}

sm_reason_t sm_decide(sm_record_t *rec, sm_reset_kind_t reset, const sm_hw_t *hw, sm_result_t *r)
{
    sm_boot_begin(rec, reset, r);
    const int seen = hw->panel_seen ? hw->panel_seen(hw->ctx) : -1;   /* read-only, every error = "none" */
    r->panel_seen = (int16_t)(seen >= 0 && seen <= 0xFF ? seen : -1);
    r->panel_armed = sm_panel_armed(r->panel_seen);
    if (r->reason != SM_REASON_NONE || r->bypassed) return r->reason;
    sm_panel_sample(hw, &r->early);
    r->pogo_samples = r->early.nraw;
    r->pogo = r->early.nraw ? r->early.raw[r->early.nraw - 1] : 0;
    r->panel_ms = r->early.ms;
    if (sm_panel_removed(r->panel_armed, &r->early)) r->reason = SM_REASON_PANEL_REMOVED;
    /* power-on: the controller has been starting since the plug went in -- a reset would start that over */
    else if (sm_finger_held(hw, reset != SM_RESET_POWER_ON, r)) r->reason = SM_REASON_FINGER_HELD;
    return r->reason;
}

void sm_record_confirm(sm_record_t *rec)
{
    if (!sm_record_valid(rec)) memset(rec, 0, sizeof *rec);
    rec->boot_count = 0;
    sm_record_seal(rec);
}

void sm_record_expect_restart(sm_record_t *rec)
{
    if (!sm_record_valid(rec)) memset(rec, 0, sizeof *rec);
    rec->flags |= SM_FLAG_RESTART_EXPECTED;
    sm_record_seal(rec);
}

void sm_record_request_safe(sm_record_t *rec, bool flash)
{
    if (!sm_record_valid(rec)) memset(rec, 0, sizeof *rec);
    rec->flags |= SM_FLAG_SAFE_REQUEST | SM_FLAG_RESTART_EXPECTED | (flash ? SM_FLAG_FLASH_REQUEST : 0u);
    sm_record_seal(rec);
}

void sm_record_request_home_hold(sm_record_t *rec)
{
    if (!sm_record_valid(rec)) memset(rec, 0, sizeof *rec);
    rec->flags = (rec->flags & ~SM_FLAG_REASON_MASK) | SM_FLAG_SAFE_REQUEST | SM_FLAG_RESTART_EXPECTED |
                 ((uint32_t)SM_REASON_HOME_HOLD << SM_FLAG_REASON_SHIFT);
    sm_record_seal(rec);
}

void sm_record_escalate(sm_record_t *rec, const sm_result_t *r)
{
    if (!sm_record_valid(rec)) memset(rec, 0, sizeof *rec);
    /* boot_count stays as this boot set it (failed_starts + 1): the next boot takes this one off again */
    rec->flags = SM_FLAG_ESCALATED | ((uint32_t)r->reason << SM_FLAG_REASON_SHIFT & SM_FLAG_REASON_MASK) |
                 (r->flash ? SM_FLAG_FLASH_REQUEST : 0u);
    sm_record_seal(rec);
}

bool sm_usb_should_escalate(sm_reset_kind_t reset, const sm_result_t *r, bool usb_acted, bool host_seen,
                            uint32_t since_attach_ms)
{
    if (reset != SM_RESET_SOFTWARE && reset != SM_RESET_OTHER) return false;  /* the USB was reset already */
    if (r->escalated || r->record_lost) return false;                          /* at most once */
    return usb_acted && !host_seen && since_attach_ms >= SM_USB_HOST_WAIT_MS;
}

void sm_record_start_normally(sm_record_t *rec, sm_reason_t from)
{
    if (!sm_record_valid(rec)) memset(rec, 0, sizeof *rec);
    rec->boot_count = 0;                                      /* sm_boot_begin() makes it 1 for the resumed boot */
    rec->flags = SM_FLAG_BYPASS | (from == SM_REASON_HOME_HOLD ? SM_FLAG_LIFT_FIRST : 0u);
    sm_record_seal(rec);
}

void sm_record_note_safe_entry(sm_record_t *rec)
{
    if (!sm_record_valid(rec)) memset(rec, 0, sizeof *rec);
    if (rec->safe_entries != 0xFFFFFFFFu) rec->safe_entries++;
    sm_record_seal(rec);
}

const char *sm_reason_id(sm_reason_t reason)
{
    switch (reason) {
    case SM_REASON_NONE: return "none";
    case SM_REASON_BOOT_LOOP: return "boot_loop";
    case SM_REASON_REQUESTED: return "requested";
    case SM_REASON_PANEL_REMOVED: return "panel_removed";
    case SM_REASON_FINGER_HELD: return "finger_held";
    case SM_REASON_HOME_HOLD: return "home_hold";
    }
    return "?";
}

const char *sm_touch_id(sm_touch_t t)
{
    switch (t) {
    case SM_TOUCH_NOT_CHECKED: return "not_checked";
    case SM_TOUCH_NO_CONTROLLER: return "no_controller";
    case SM_TOUCH_NO_FINGER: return "no_finger";
    case SM_TOUCH_RELEASED: return "released";
    case SM_TOUCH_LOST: return "lost";
    case SM_TOUCH_TIMEOUT: return "timeout";
    case SM_TOUCH_HELD: return "held";
    case SM_TOUCH_NOT_READY: return "not_ready";
    }
    return "?";
}

const char *sm_panel_state_id(sm_panel_state_t st)
{
    switch (st) {
    case SM_PANEL_NOT_SAMPLED: return "not_sampled";
    case SM_PANEL_NO_POWER: return "no_power";
    case SM_PANEL_UNSTABLE: return "unstable";
    case SM_PANEL_STABLE: return "stable";
    }
    return "?";
}

const char *sm_panel_text(const sm_panel_sample_t *s, char *buf, size_t n)
{
    switch (s->state) {
    case SM_PANEL_STABLE: snprintf(buf, n, "0x%02X", s->value); break;
    case SM_PANEL_NOT_SAMPLED: snprintf(buf, n, "- (not sampled)"); break;
    case SM_PANEL_NO_POWER: snprintf(buf, n, "- (no LDO 4)"); break;
    case SM_PANEL_UNSTABLE: {
        int k = snprintf(buf, n, "- (unstable:");
        for (unsigned i = 0; i < s->nraw && k >= 0 && (size_t)k < n; i++)
            k += snprintf(buf + k, n - (size_t)k, " 0x%02X", s->raw[i]);
        if (k >= 0 && (size_t)k < n) snprintf(buf + k, n - (size_t)k, ")");
        break;
    }
    default: snprintf(buf, n, "-"); break;
    }
    return buf;
}

const char *sm_seen_text(int seen, char *buf, size_t n)
{
    if (seen >= 0 && seen <= 0xFF) snprintf(buf, n, "0x%02X", seen);
    else snprintf(buf, n, "-");
    return buf;
}

const char *sm_reason_text(sm_reason_t reason, unsigned failed_starts, char *buf, size_t n)
{
    switch (reason) {
    case SM_REASON_BOOT_LOOP: snprintf(buf, n, "%u failed starts", failed_starts); break;
    case SM_REASON_REQUESTED: snprintf(buf, n, "requested"); break;
    case SM_REASON_PANEL_REMOVED: snprintf(buf, n, "M-Panel removed"); break;
    case SM_REASON_FINGER_HELD: snprintf(buf, n, "finger held"); break;
    case SM_REASON_HOME_HOLD: snprintf(buf, n, "held on Home"); break;
    default: snprintf(buf, n, "-"); break;
    }
    return buf;
}

/* ------------------------------------------------------------------------------------------------ trigger 5 */
void sm_home_hold_init(sm_home_hold_t *h, bool lift_first)
{
    memset(h, 0, sizeof *h);
    h->state = SM_HOME_WAITING;
    h->lift_first = lift_first;
}

static void home_end(sm_home_hold_t *h, sm_home_end_t why)
{
    h->last_end = why;
    h->state = SM_HOME_ARMED;
}

bool sm_home_hold_step(sm_home_hold_t *h, uint32_t now_ms, bool on_home, bool pressed, int32_t x, int32_t y)
{
    if (h->state == SM_HOME_FIRED || h->state == SM_HOME_OVER) return false;
    if (h->state == SM_HOME_WAITING) {
        if (!on_home) return false;               /* reads before Home appeared count for nothing */
        h->state = SM_HOME_ARMED;
        h->home_ms = now_ms;
    }
    const bool in_window = now_ms - h->home_ms < SM_HOME_WINDOW_MS;
    if (!pressed) {
        if (h->state == SM_HOME_HOLDING) home_end(h, SM_HOME_END_RELEASED);
        if (h->down) h->lifted = true;            /* a finger seen on Home, then lifted */
        h->down = false;
        if (!in_window) h->state = SM_HOME_OVER;
        return false;
    }
    if (!h->down) {                               /* a new press (or the finger that was down when Home appeared) */
        h->down = true;
        if (!in_window) h->last_end = SM_HOME_END_LATE;
        else if (!on_home) h->last_end = SM_HOME_END_LEFT_HOME;
        else if (h->lift_first && !h->lifted) h->last_end = SM_HOME_END_NOT_LIFTED;
        else {
            h->state = SM_HOME_HOLDING;
            h->down_ms = now_ms;
            h->x0 = x;
            h->y0 = y;
            h->moved_px = 0;
            if (h->presses != 0xFFFFu) h->presses++;
        }
        if (h->state != SM_HOME_HOLDING && !in_window) h->state = SM_HOME_OVER;
        return false;
    }
    if (h->state != SM_HOME_HOLDING) {            /* a press that does not count: wait for its lift */
        if (!in_window) h->state = SM_HOME_OVER;
        return false;
    }
    if (!on_home) {
        home_end(h, SM_HOME_END_LEFT_HOME);
        return false;
    }
    const int32_t dx = x > h->x0 ? x - h->x0 : h->x0 - x, dy = y > h->y0 ? y - h->y0 : h->y0 - y;
    const int32_t moved = dx > dy ? dx : dy;
    if (moved > h->moved_px) h->moved_px = moved;
    const uint32_t held = now_ms - h->down_ms;
    if (held > h->longest_ms) h->longest_ms = held;
    if (moved > SM_HOME_HOLD_SLOP_PX) {
        home_end(h, SM_HOME_END_MOVED);
        return false;
    }
    if (held < SM_HOME_HOLD_MS) return false;
    h->state = SM_HOME_FIRED;
    h->fired_down_ms = h->down_ms - h->home_ms;
    return true;
}

uint8_t sm_home_cue_segments(const sm_home_hold_t *h, uint32_t now_ms, uint32_t appear_ms)
{
    if (h->state != SM_HOME_HOLDING || appear_ms >= SM_HOME_HOLD_MS) return 0;
    const uint32_t held = now_ms - h->down_ms;
    if (held < appear_ms) return 0;
    const uint32_t step = (SM_HOME_HOLD_MS - appear_ms) / SM_HOME_CUE_SEGMENTS;
    const uint32_t lit = step ? 1u + (held - appear_ms) / step : SM_HOME_CUE_SEGMENTS;
    return (uint8_t)(lit < SM_HOME_CUE_SEGMENTS ? lit : SM_HOME_CUE_SEGMENTS);
}

const char *sm_home_state_id(sm_home_state_t s)
{
    switch (s) {
    case SM_HOME_WAITING: return "waiting";
    case SM_HOME_ARMED: return "armed";
    case SM_HOME_HOLDING: return "holding";
    case SM_HOME_FIRED: return "fired";
    case SM_HOME_OVER: return "over";
    }
    return "?";
}

const char *sm_home_end_id(sm_home_end_t e)
{
    switch (e) {
    case SM_HOME_END_NONE: return "none";
    case SM_HOME_END_RELEASED: return "released";
    case SM_HOME_END_MOVED: return "moved";
    case SM_HOME_END_LEFT_HOME: return "left_home";
    case SM_HOME_END_NOT_LIFTED: return "not_lifted";
    case SM_HOME_END_LATE: return "late";
    }
    return "?";
}
