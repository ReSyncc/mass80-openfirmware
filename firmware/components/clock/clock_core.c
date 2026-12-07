/*
 * The clock's portable core (clock_core.h; docs/contracts/clock/README.md, model fixtures/gen_fixtures.py).
 * Host-tested (test_host/test_clock.c, against every fixture).
 */
#include <stdio.h>
#include <string.h>
#include "clock_core.h"
#include "safemode_core.h" /* sm_crc32: the safe-mode record's CRC-32 (IEEE, zlib's crc32) */

_Static_assert(sizeof(clock_record_t) == CLOCK_REC_SIZE, "the record is 120 bytes");
_Static_assert(offsetof(clock_record_t, seq) == 8 && offsetof(clock_record_t, anchor_unix_us) == 16 &&
                   offsetof(clock_record_t, anchor_lp) == 24 && offsetof(clock_record_t, set_ms) == 32 &&
                   offsetof(clock_record_t, skew_ms) == 40 && offsetof(clock_record_t, span_s) == 48 &&
                   offsetof(clock_record_t, tz) == 52 && offsetof(clock_record_t, crc) == CLOCK_REC_BODY,
               "the record's layout is the contract's (fixtures/record_layout.json)");

const char *clock_state_name(clock_state_t s)
{
    switch (s) {
    case CLOCK_SYNCED: return "synced";
    case CLOCK_KEPT: return "kept";
    default: return "none";
    }
}

const char *clock_why_name(clock_why_t w)
{
    switch (w) {
    case CLOCK_WHY_KEPT: return "kept";
    case CLOCK_WHY_POWER_LOSS: return "power_loss";
    case CLOCK_WHY_NO_RECORD: return "no_record";
    case CLOCK_WHY_COUNTER_RESET: return "counter_reset";
    case CLOCK_WHY_GAP_TOO_LONG: return "gap_too_long";
    default: return "not_kept";
    }
}

/* ------------------------------------------------------------------------------------------------ the record */
uint32_t clock_rec_crc(const clock_record_t *r) { return sm_crc32(r, CLOCK_REC_BODY); }

void clock_rec_seal(clock_record_t *r) { r->crc = clock_rec_crc(r); }

bool clock_rec_valid(const clock_record_t *r)
{
    return r->magic == CLOCK_MAGIC && r->version == CLOCK_VERSION && r->crc == clock_rec_crc(r) &&
           memchr(r->tz, 0, sizeof r->tz) != NULL && r->anchor_unix_us >= (uint64_t)CLOCK_FLOOR_MS * 1000u;
}

bool clock_seq_newer(uint32_t a, uint32_t b) { return (int32_t)(a - b) > 0; }

int clock_rec_newest(const clock_record_t slots[2])
{
    int best = -1;
    for (int i = 0; i < 2; i++)
        if (clock_rec_valid(&slots[i]) && (best < 0 || clock_seq_newer(slots[i].seq, slots[best].seq))) best = i;
    return best;
}

void clock_rec_invalidate(clock_record_t slots[2])
{
    for (int i = 0; i < 2; i++) slots[i].magic = 0;
}

/* ------------------------------------------------------------------------------------------------ restore */
uint64_t clock_gap_us(uint64_t delta, uint32_t cal)
{
    const uint64_t lo = delta & UINT32_MAX, hi = delta >> 32;
    return ((lo * cal) >> CLOCK_CAL_FRACT) + ((hi * cal) << (32 - CLOCK_CAL_FRACT));
}

bool clock_reset_is_power_loss(uint32_t cause) { return cause == 0x01 || cause == 0x0F || cause == 0x13; }

clock_restore_t clock_restore_decide(uint32_t reset_cause, const clock_record_t slots[2], uint64_t lp_now,
                                     uint32_t cal)
{
    clock_restore_t r = {.state = CLOCK_NONE, .slot = -1};
    if (clock_reset_is_power_loss(reset_cause)) {
        r.why = CLOCK_WHY_POWER_LOSS;
        return r;
    }
    const int i = clock_rec_newest(slots);
    if (i < 0) {
        r.why = CLOCK_WHY_NO_RECORD;
        return r;
    }
    const clock_record_t *s = &slots[i];
    if (s->anchor_lp > lp_now) {
        r.why = CLOCK_WHY_COUNTER_RESET;
        return r;
    }
    const uint64_t delta = lp_now - s->anchor_lp;
    if (delta > CLOCK_DELTA_MAX) {
        r.why = CLOCK_WHY_GAP_TOO_LONG;
        return r;
    }
    const uint64_t gap = clock_gap_us(delta, cal);
    if (gap > CLOCK_GAP_MAX_US) {
        r.why = CLOCK_WHY_GAP_TOO_LONG;
        return r;
    }
    r.state = CLOCK_KEPT;
    r.why = CLOCK_WHY_KEPT;
    r.slot = i;
    r.gap_ms = gap / 1000u;
    r.unix_us = s->anchor_unix_us + gap;
    return r;
}

/* ------------------------------------------------------------------------------------------------ state */
static void set_tz(clock_core_t *c, const char *tz)
{
    memset(c->tz, 0, sizeof c->tz);
    if (tz) strncpy(c->tz, tz, sizeof c->tz - 1);
}

void clock_core_init(clock_core_t *c)
{
    memset(c, 0, sizeof *c);
    c->state = CLOCK_NONE;
    c->why = CLOCK_WHY_NO_RECORD;
    c->restored_slot = -1;
}

void clock_core_restored(clock_core_t *c, const clock_restore_t *r, const clock_record_t slots[2])
{
    const uint32_t writes = c->writes;
    clock_core_init(c);
    c->writes = writes;
    c->why = r->why;
    if (r->state != CLOCK_KEPT || r->slot < 0 || r->slot > 1) return;   /* none: nothing written until a TIME_SET */
    const clock_record_t *s = &slots[r->slot];
    c->state = CLOCK_KEPT;
    c->restored_slot = r->slot;
    c->gap_ms = r->gap_ms;
    c->keeping = true;
    c->have_set = true;
    c->set_ms = (int64_t)s->set_ms;
    c->has_skew = (s->flags & CLOCK_FLAG_HAS_SKEW) != 0;
    c->skew_ms = c->has_skew ? s->skew_ms : 0;
    c->span_s = c->has_skew ? s->span_s : 0;
    set_tz(c, s->tz);
}

/* Division rounding down (the reference model's //), for a value that may be negative. */
static int64_t div_floor(int64_t a, int64_t b)
{
    int64_t q = a / b;
    return (a % b != 0 && (a < 0) != (b < 0)) ? q - 1 : q;
}

bool clock_core_time_set(clock_core_t *c, int64_t before_us, bool before_valid, int64_t set_us, const char *tz)
{
    const int64_t set_ms = div_floor(set_us, 1000);
    set_tz(c, tz);
    c->state = CLOCK_SYNCED;
    if (set_ms < CLOCK_FLOOR_MS) {
        /* applied for this boot (svc_control.c did it), not kept: the record ends, no skew against it */
        c->have_set = true;
        c->set_ms = set_ms;
        c->has_skew = false;
        c->skew_ms = 0;
        c->span_s = 0;
        c->keeping = false;
        c->why = CLOCK_WHY_NOT_KEPT;
        return true;
    }
    if (before_valid && c->have_set && c->set_ms >= CLOCK_FLOOR_MS) {
        const int64_t before_ms = div_floor(before_us, 1000);
        const int64_t span = div_floor(before_ms - c->set_ms, 1000);
        if (span >= CLOCK_SKEW_MIN_SPAN_S) { /* a shorter span keeps the earlier measurement */
            c->has_skew = true;
            c->skew_ms = before_ms - set_ms;
            c->span_s = span > (int64_t)UINT32_MAX ? UINT32_MAX : (uint32_t)span;
        }
    }
    c->have_set = true;
    c->set_ms = set_ms;
    c->keeping = true;
    return false;
}

bool clock_core_anchor(clock_core_t *c, clock_record_t slots[2], int64_t unix_us, uint64_t lp,
                       void (*between)(void *arg), void *arg)
{
    if (!c->keeping || unix_us < CLOCK_FLOOR_MS * 1000) return false;
    const int newest = clock_rec_newest(slots);
    const int to = newest < 0 ? 0 : 1 - newest;
    const uint32_t seq = newest < 0 ? slots[0].seq + 1u : slots[newest].seq + 1u;
    clock_record_t *s = &slots[to];
    s->magic = CLOCK_MAGIC;
    s->version = CLOCK_VERSION;
    s->flags = c->has_skew ? CLOCK_FLAG_HAS_SKEW : 0;
    s->seq = seq;
    s->reserved = 0;
    s->anchor_unix_us = (uint64_t)unix_us;
    s->anchor_lp = lp;
    s->set_ms = (uint64_t)c->set_ms;
    s->skew_ms = c->has_skew ? c->skew_ms : 0;
    s->span_s = c->has_skew ? c->span_s : 0;
    memcpy(s->tz, c->tz, sizeof s->tz);
    s->tz[sizeof s->tz - 1] = 0;
    if (between) between(arg);
    __asm__ __volatile__("" ::: "memory"); /* the CRC last: a reset before it leaves the slot invalid */
    clock_rec_seal(s);
    c->writes++;
    return true;
}

void clock_core_forget(clock_core_t *c, clock_record_t slots[2])
{
    clock_rec_invalidate(slots);
    c->keeping = false;
}

void clock_core_info_value(const clock_core_t *c, m80_cbor_writer_t *w)
{
    const bool known = c->state != CLOCK_NONE;
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "state", clock_state_name(c->state));
    m80_cbor_put_text(w, "set_ms");
    if (known && c->have_set && c->set_ms >= 0) m80_cbor_put_uint(w, (uint64_t)c->set_ms);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "skew_ms");
    if (known && c->has_skew) m80_cbor_put_int(w, c->skew_ms);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "span_s");
    if (known && c->has_skew) m80_cbor_put_uint(w, c->span_s);
    else m80_cbor_put_null(w);
    m80_cbor_map_end(w);
}

/* ------------------------------------------------------------------------------------------------ texts */
size_t clock_format_hm(char *buf, size_t n, int hour, int minute, bool h12)
{
    if (h12) hour = (hour + 11) % 12 + 1; /* 0 -> 12, 13 -> 1 */
    int len = snprintf(buf, n, h12 ? "%d:%02d" : "%02d:%02d", hour, minute);
    return len < 0 ? 0 : (size_t)len;
}

int clock_switch_level(bool h12) { return h12 ? 0 : 1; }

size_t clock_hm_row(char *buf, size_t n, int hour, int minute, bool h12)
{
    char hm[8];
    clock_format_hm(hm, sizeof hm, hour, minute, h12);
    int len = h12 ? snprintf(buf, n, "%s %s", hm, hour < 12 ? "AM" : "PM") : snprintf(buf, n, "%s", hm);
    return len < 0 ? 0 : (size_t)len;
}

static const char *const DAYS[7] = {"SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"};
static const char *const MONTHS[12] = {"JAN", "FEB", "MAR", "APR", "MAY", "JUN",
                                       "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"};

static const char *day_name(int wday) { return DAYS[((wday % 7) + 7) % 7]; }
static const char *month_name(int mon) { return MONTHS[((mon % 12) + 12) % 12]; }

void clock_row_time(char *buf, size_t n, clock_state_t st, const struct tm *local, bool h12)
{
    if (st == CLOCK_NONE || !local) {
        snprintf(buf, n, "%s", CLOCK_DASH);
        return;
    }
    char hm[16];
    clock_hm_row(hm, sizeof hm, local->tm_hour, local->tm_min, h12);
    snprintf(buf, n, "%s " CLOCK_DOT " %s %d %s", hm, day_name(local->tm_wday), local->tm_mday,
             month_name(local->tm_mon));
}

void clock_row_clock(char *buf, size_t n, clock_state_t st, const struct tm *now, const struct tm *synced, bool h12)
{
    if (st == CLOCK_NONE || (st == CLOCK_SYNCED && (!now || !synced))) {
        snprintf(buf, n, "NOT SET");
        return;
    }
    if (st == CLOCK_KEPT) {
        snprintf(buf, n, "KEPT SINCE RESTART");
        return;
    }
    if (synced->tm_year == now->tm_year && synced->tm_mon == now->tm_mon && synced->tm_mday == now->tm_mday) {
        char hm[16];
        clock_hm_row(hm, sizeof hm, synced->tm_hour, synced->tm_min, h12);
        snprintf(buf, n, "SYNCED %s", hm);
    } else {
        snprintf(buf, n, "SYNCED %d %s", synced->tm_mday, month_name(synced->tm_mon));
    }
}

static bool zone_name_shown(const char *name)
{
    if (!name) return false;
    size_t len = strlen(name);
    if (len < 3 || len > 6) return false;
    char up[8];
    for (size_t i = 0; i < len; i++) {
        char ch = name[i];
        if (!((ch >= 'A' && ch <= 'Z') || (ch >= 'a' && ch <= 'z'))) return false;
        up[i] = (ch >= 'a' && ch <= 'z') ? (char)(ch - 'a' + 'A') : ch;
    }
    up[len] = 0;
    return strcmp(up, "LOC") != 0 && strcmp(up, "UTC") != 0;
}

void clock_row_tz(char *buf, size_t n, clock_state_t st, int offset_min, const char *name)
{
    if (st == CLOCK_NONE) {
        snprintf(buf, n, "%s", CLOCK_DASH);
        return;
    }
    char off[16];
    if (offset_min == 0) {
        snprintf(off, sizeof off, "UTC");
    } else {
        int a = offset_min < 0 ? -offset_min : offset_min;
        snprintf(off, sizeof off, "UTC%c%02d:%02d", offset_min > 0 ? '+' : '-', a / 60, a % 60);
    }
    if (zone_name_shown(name)) {
        char up[8];
        size_t len = strlen(name);
        for (size_t i = 0; i <= len; i++)
            up[i] = (name[i] >= 'a' && name[i] <= 'z') ? (char)(name[i] - 'a' + 'A') : name[i];
        snprintf(buf, n, "%s " CLOCK_DOT " %s", up, off);
    } else {
        snprintf(buf, n, "%s", off);
    }
}

int clock_offset_min(const struct tm *lt, const struct tm *gt)
{
    int days = lt->tm_yday - gt->tm_yday;
    if (lt->tm_year != gt->tm_year) days = lt->tm_year > gt->tm_year ? 1 : -1;
    return days * 1440 + (lt->tm_hour - gt->tm_hour) * 60 + (lt->tm_min - gt->tm_min);
}
