/*
 * The clock's portable core (docs/contracts/clock/README.md "Where the time lives", "TIME_SET", "On the keyboard";
 * the reference model is fixtures/gen_fixtures.py): the record in RTC memory (layout, CRC, validity), the restore
 * decision, what a TIME_SET does to the clock's state, the anchors, INFO "clock" and the Settings rows' texts. No
 * ESP-IDF or LVGL: compiled into the host unit tests (test_host/). clock_esp.c (the device: RTC memory, the LP timer,
 * the anchor timer, NVS, control keys) and clock_rows.c (the Settings rows) call it.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <time.h>
#include "clock.h"
#include "m80_cbor.h"

#ifdef __cplusplus
extern "C" {
#endif

#define CLOCK_MAGIC 0x4B43384Du          /* "M8CK" as little-endian bytes (the safe-mode record is "M8SM") */
#define CLOCK_VERSION 1u
#define CLOCK_FLAG_HAS_SKEW 0x0001u      /* skew_ms and span_s are meaningful */
#define CLOCK_TZ_LEN 64
#define CLOCK_REC_SIZE 120
#define CLOCK_REC_BODY 116               /* the bytes the CRC covers */
#define CLOCK_FLOOR_MS 1767225600000LL   /* 2026-01-01T00:00:00Z: earlier times are never kept (C7) */
#define CLOCK_GAP_MAX_US 3600000000ULL   /* a restore over a longer gap is refused (C5) */
#define CLOCK_SKEW_MIN_SPAN_S 60         /* a skew is recorded only after this long keeping time alone (C13) */
#define CLOCK_CAL_FRACT 19               /* the slow-clock period: µs with 19 fractional bits (RTC_CLK_CAL_FRACT) */
#define CLOCK_DELTA_MAX (1ULL << 40)     /* LP ticks: above it the gap is "too long" (and the product could overflow) */
#define CLOCK_ANCHOR_MS 1000             /* an anchor every second while the clock is kept (C3) */

/* One slot of the record (README "The record"): exactly the contract's 120 little-endian bytes (checked in
 * clock_core.c), so RTC memory holds the struct itself. */
typedef struct {
    uint32_t magic;
    uint16_t version;
    uint16_t flags;
    uint32_t seq;            /* +1 at every write; the newer of two valid slots wins (serial-number order) */
    uint32_t reserved;
    uint64_t anchor_unix_us; /* the wall clock (Unix µs, UTC) at the anchor */
    uint64_t anchor_lp;      /* the LP timer count taken at the same moment */
    uint64_t set_ms;         /* the time the last TIME_SET set (Unix ms) */
    int64_t skew_ms;         /* the keyboard's clock minus that time, just before it (HAS_SKEW) */
    uint32_t span_s;         /* how long the keyboard had kept time alone before it (HAS_SKEW) */
    char tz[CLOCK_TZ_LEN];   /* the TZ rule in effect as applied, NUL-terminated, NUL-padded */
    uint32_t crc;            /* CRC-32 (IEEE, zlib's crc32) of the 116 bytes before it */
} clock_record_t;

/* this boot's restore outcome (dbg.clock_keep "why") */
typedef enum {
    CLOCK_WHY_KEPT = 0,
    CLOCK_WHY_POWER_LOSS,    /* reset cause 0x01, 0x0F or 0x13: the slots are not read */
    CLOCK_WHY_NO_RECORD,     /* no valid slot */
    CLOCK_WHY_COUNTER_RESET, /* the newest slot's LP count is ahead of the counter now */
    CLOCK_WHY_GAP_TOO_LONG,  /* over 2^40 ticks or over 3600 s */
    CLOCK_WHY_NOT_KEPT,      /* a TIME_SET before the floor ended the record in this boot */
} clock_why_t;

const char *clock_state_name(clock_state_t s);   /* "none" / "synced" / "kept" */
const char *clock_why_name(clock_why_t w);

/* ---- the record ------------------------------------------------------------------------------------------- */
uint32_t clock_rec_crc(const clock_record_t *r);
void clock_rec_seal(clock_record_t *r);
/** Magic, version and CRC match, tz has a NUL within its 64 bytes, the anchor is not before the floor. */
bool clock_rec_valid(const clock_record_t *r);
/** seq a is newer than seq b (serial-number order: (int32_t)(a - b) > 0). */
bool clock_seq_newer(uint32_t a, uint32_t b);
/** The slot holding the newest valid record (equal seq: slot 0), or -1 without one. */
int clock_rec_newest(const clock_record_t slots[2]);
/** Both slots invalid (their magic cleared). */
void clock_rec_invalidate(clock_record_t slots[2]);

/* ---- restore (README "Restore") --------------------------------------------------------------------------- */
/** floor(delta x cal / 2^19) µs, formed as ((lo x cal) >> 19) + ((hi x cal) << 13): exact for delta <= 2^40. */
uint64_t clock_gap_us(uint64_t delta, uint32_t cal);
/** The reset cause (the ROM's soc_reset_reason_t) is a power loss: 0x01, 0x0F, 0x13 (C6). */
bool clock_reset_is_power_loss(uint32_t cause);

typedef struct {
    clock_state_t state;     /* CLOCK_KEPT or CLOCK_NONE */
    clock_why_t why;
    int slot;                /* the slot restored from, -1 */
    uint64_t gap_ms;         /* kept: the gap measured with the slow clock */
    uint64_t unix_us;        /* kept: the wall clock now = anchor + gap */
} clock_restore_t;

/** The first rule that applies decides: power loss, no valid slot, counter went back, gap too long, else kept. */
clock_restore_t clock_restore_decide(uint32_t reset_cause, const clock_record_t slots[2], uint64_t lp_now,
                                     uint32_t cal);

/* ---- the clock's state in RAM ----------------------------------------------------------------------------- */
typedef struct {
    clock_state_t state;
    clock_why_t why;         /* this boot's restore outcome; NOT_KEPT once a TIME_SET before the floor ended it */
    int restored_slot;       /* -1 unless kept at start-up */
    uint64_t gap_ms;         /* the restore's gap (restored_slot >= 0) */
    bool keeping;            /* the record is kept: anchors are written (state not none, time not before the floor) */
    bool have_set;           /* set_ms is known: a TIME_SET since the last power loss, or carried by a kept restore */
    int64_t set_ms;
    bool has_skew;
    int64_t skew_ms;
    uint32_t span_s;
    char tz[CLOCK_TZ_LEN];   /* the rule as applied ("" while none) */
    uint32_t writes;         /* anchors written since start-up */
} clock_core_t;

void clock_core_init(clock_core_t *c);
/** Take this boot's restore outcome; kept: the last sync's facts and the zone come from the restored slot and
 *  anchoring starts (the caller sets the wall clock and TZ, then writes an anchor at once). */
void clock_core_restored(clock_core_t *c, const clock_restore_t *r, const clock_record_t slots[2]);
/** README "TIME_SET": returns true when the time set is before the floor -- the caller invalidates both slots and
 *  stops anchoring (c->keeping is false); otherwise the caller writes an anchor at once (c->keeping is true). */
bool clock_core_time_set(clock_core_t *c, int64_t before_us, bool before_valid, int64_t set_us, const char *tz);
/** Write an anchor (unix_us, lp read back to back) into the slot that does not hold the newest valid record, seq =
 *  newest + 1, the CRC last; nothing unless c->keeping and unix_us is not before the floor. `between`, if not NULL,
 *  runs after the fields and before the CRC (tests: a reset in the middle of a write). Returns true if written. */
bool clock_core_anchor(clock_core_t *c, clock_record_t slots[2], int64_t unix_us, uint64_t lp,
                       void (*between)(void *arg), void *arg);
/** dbg.clock_keep {"forget": true}: both slots invalid, no anchors until the next TIME_SET (the state stays). */
void clock_core_forget(clock_core_t *c, clock_record_t slots[2]);
/** INFO "clock"'s value (channel.md): {"state", "set_ms", "skew_ms", "span_s"}, nulls as the contract says. */
void clock_core_info_value(const clock_core_t *c, m80_cbor_writer_t *w);

/* ---- texts (README "Settings (C11)"; fixtures/rows_text.json) --------------------------------------------- */
#define CLOCK_DASH "\xE2\x80\x94"        /* — (type.mono-s has it) */
#define CLOCK_DOT "\xC2\xB7"             /* · */
/** The 24-hour switch's level: on (1) = 24-hour, i.e. clock.h12 false. */
int clock_switch_level(bool h12);
/** A time inside a Settings row: 24-hour as the clock ("10:41"), 12-hour with AM / PM ("9:41 AM"). */
size_t clock_hm_row(char *buf, size_t n, int hour, int minute, bool h12);
/** Time row: "10:41 · SAT 14 NOV" ("9:41 AM · …" in 12-hour); "—" while the state is none. */
void clock_row_time(char *buf, size_t n, clock_state_t st, const struct tm *local, bool h12);
/** Clock row: "SYNCED 10:12" (the TIME_SET's local time, today) / "SYNCED 12 NOV" / "KEPT SINCE RESTART" /
 *  "NOT SET". */
void clock_row_clock(char *buf, size_t n, clock_state_t st, const struct tm *now, const struct tm *synced, bool h12);
/** Time zone row: "MST · UTC-07:00" (the name only when it is 3-6 ASCII letters and not LOC or UTC), "UTC+05:30",
 *  "UTC" (offset 0); "—" while none. offset_min: the local offset east of UTC; name: tzname[isdst] or NULL. */
void clock_row_tz(char *buf, size_t n, clock_state_t st, int offset_min, const char *name);
/** The local offset east of UTC in minutes, from localtime_r() and gmtime_r() of the same instant (svc_control.c's
 *  way). */
int clock_offset_min(const struct tm *local, const struct tm *utc);

#ifdef __cplusplus
}
#endif
