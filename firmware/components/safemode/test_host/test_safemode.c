/* Safe mode decision logic (safemode_core.h): every trigger, their order, the boot counter and its RTC record
 * (corruption, power loss), the self-arming M-Panel trigger (docs/contracts/hw-align: its decision table and the
 * arming rule), and the time bounds of the hardware checks -- against a scripted fake board. */
#include <stdlib.h>
#include "tiny_test.h"
#include "safemode_core.h"

/* ------------------------------------------------------------------------------------------------ fake board */
#define MAX_SCRIPT 8

typedef struct {
    uint32_t now;                  /* fake clock (ms); sleep_ms and every bus access advance it */
    /* pogo: per-sample values (the last one repeats) */
    uint8_t pogo[MAX_SCRIPT]; int npogo, pogo_reads;
    uint32_t pogo_times[MAX_SCRIPT];
    bool power_ok;                 /* pogo_power(): LDO 4 could be acquired */
    int power_calls;
    uint32_t power_time;           /* when pogo_power() ran */
    int seen;                      /* panel_seen(): the stored panel id, < 0 = none / NVS error */
    int seen_calls;
    /* touch: the finger is down from finger_down to finger_up (ms, absolute); -1 = never. The controller answers on
     * I2C at once after its reset (as on the unit) but reports "no touch" and blank identification registers until
     * ready_after ms after the release (-1: never); id_blank: its identification registers stay blank even then
     * (only its touch reports show that it runs) */
    bool open_ok;
    int64_t finger_down, finger_up;
    int nack_until;                /* touch_read() fails while now < nack_until (no answer) */
    int fail_after;                /* touch_read() fails once now >= fail_after (controller lost); -1 = never */
    int ready_after;               /* ms after the reset's release until it scans (FT5x06: ~300) */
    bool id_blank;
    uint32_t read_cost;            /* ms one touch read takes (a slow bus) */
    uint32_t released_at;          /* when touch_open() released the reset (not reset: when it was powered) */
    int64_t powered_at;            /* when the controller got power (the plug went in); ready_after counts from here
                                    * when touch_open() does not reset it */
    int open_calls, opens, closes, touch_reads, resets;
} fake_t;

static uint32_t f_now(void *c) { return ((fake_t *)c)->now; }
static void f_sleep(void *c, uint32_t ms) { ((fake_t *)c)->now += ms; }
static uint8_t f_pogo(void *c)
{
    fake_t *f = c;
    if (f->pogo_reads < MAX_SCRIPT) f->pogo_times[f->pogo_reads] = f->now;
    int i = f->pogo_reads < f->npogo ? f->pogo_reads : f->npogo - 1;
    f->pogo_reads++;
    f->now += 1;                                     /* 8 mux channels x ~20 us, rounded up */
    return f->npogo ? f->pogo[i] : 0xFF;
}
static bool f_power(void *c) { fake_t *f = c; f->power_calls++; f->power_time = f->now; return f->power_ok; }
static int f_seen(void *c) { fake_t *f = c; f->seen_calls++; return f->seen; }
static uint32_t open_cost = 1 + SM_TOUCH_RESET_MS;   /* ms touch_open() takes: the bus and the reset pulse (10 ms low) */
static uint32_t open_cost_no_reset = 1;              /* without the reset: the bus only */
static bool f_open(void *c, bool reset)
{
    fake_t *f = c;
    f->now += reset ? open_cost : open_cost_no_reset;
    f->open_calls++;
    if (reset) f->resets++;
    f->released_at = reset ? f->now : (uint32_t)f->powered_at;
    if (f->open_ok) f->opens++;
    return f->open_ok;
}
static void f_close(void *c) { ((fake_t *)c)->closes++; }
static bool f_finger(const fake_t *f, uint32_t t)
{
    return f->finger_down >= 0 && (int64_t)t >= f->finger_down && (f->finger_up < 0 || (int64_t)t < f->finger_up);
}
static bool f_read(void *c, sm_touch_sample_t *s)
{
    fake_t *f = c;
    f->touch_reads++;
    const uint32_t t = f->now;
    f->now += f->read_cost;
    if ((int64_t)t < f->nack_until) return false;
    if (f->fail_after >= 0 && (int64_t)t >= f->fail_after) return false;
    const bool scanning = f->ready_after >= 0 && t - f->released_at >= (uint32_t)f->ready_after;
    s->ready = scanning && !f->id_blank;
    s->points = scanning && f_finger(f, t) ? 1 : 0;
    return true;
}

static fake_t board(void)
{
    fake_t f = { .now = 1000, .open_ok = true, .finger_down = -1, .finger_up = -1, .nack_until = 0, .fail_after = -1,
                 .ready_after = 300, .read_cost = 1, .power_ok = true, .seen = -1 };
    f.pogo[0] = 0xDF; f.npogo = 1;                 /* a "dark" M-Panel fitted; nothing stored: not armed */
    return f;
}

/* an armed unit (an earlier confirmed boot stored the "dark" panel) */
static fake_t armed_board(void)
{
    fake_t f = board();
    f.seen = 0xDF;
    return f;
}

static sm_hw_t hw_of(fake_t *f)
{
    sm_hw_t hw = { .ctx = f, .now_ms = f_now, .sleep_ms = f_sleep, .pogo_power = f_power, .read_pogo = f_pogo,
                   .panel_seen = f_seen, .touch_open = f_open, .touch_read = f_read, .touch_close = f_close };
    return hw;
}

/* time the panel step takes on the fake board: settle, the reads 10 ms apart, 1 ms per read */
#define PANEL_STEP_MS (SM_PANEL_SETTLE_MS + (SM_PANEL_SAMPLES - 1) * SM_PANEL_SAMPLE_MS + SM_PANEL_SAMPLES)

/* one boot of a device with this RTC record, on a healthy board unless told otherwise */
static sm_reason_t boot(sm_record_t *rec, sm_reset_kind_t reset, sm_result_t *r)
{
    fake_t f = board();
    sm_hw_t hw = hw_of(&f);
    return sm_decide(rec, reset, &hw, r);
}

/* ------------------------------------------------------------------------------------------------ record */
static void test_sm_crc32_reference(void)
{
    CHECK_EQ_INT(sm_crc32("123456789", 9), 0xCBF43926u);       /* the standard CRC-32 check value */
    CHECK_EQ_INT(sm_crc32("", 0), 0);
}

static void test_sm_record_seal_and_validate(void)
{
    sm_record_t rec;
    memset(&rec, 0, sizeof rec);
    CHECK(!sm_record_valid(&rec));
    rec.boot_count = 2;
    sm_record_seal(&rec);
    CHECK(sm_record_valid(&rec));
    CHECK_EQ_INT(sizeof rec, 20);
    /* any single bit flip anywhere is detected */
    for (size_t bit = 0; bit < 8 * sizeof rec; bit++) {
        sm_record_t c = rec;
        ((uint8_t *)&c)[bit / 8] ^= (uint8_t)(1u << (bit % 8));
        CHECK(!sm_record_valid(&c));
    }
    sm_record_t v = rec;
    v.version = SM_RECORD_VERSION + 1;
    v.crc = sm_crc32(&v, offsetof(sm_record_t, crc));            /* a future layout, correctly sealed */
    CHECK(!sm_record_valid(&v));
}

static void test_sm_garbage_record_counts_as_zero(void)
{
    unsigned seed = 0x5AFE;
    for (int i = 0; i < 2000; i++) {                          /* RTC memory after power loss: anything */
        sm_record_t rec;
        for (size_t k = 0; k < sizeof rec; k++) ((uint8_t *)&rec)[k] = (uint8_t)tt_rand(&seed);
        if (i % 3 == 0) rec.magic = SM_RECORD_MAGIC;          /* right magic, wrong CRC */
        if (i % 7 == 0) { rec.magic = SM_RECORD_MAGIC; rec.version = SM_RECORD_VERSION; rec.flags = 0xFFFFFFFF; }
        sm_result_t r;
        CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_NONE);
        CHECK(!r.record_valid);
        CHECK_EQ_INT(r.failed_starts, 0);
        CHECK_EQ_INT(rec.boot_count, 1);
        CHECK(sm_record_valid(&rec));
    }
}

static void test_sm_power_on_resets_the_counter(void)
{
    sm_record_t rec = { 0 };
    rec.boot_count = 5;
    rec.flags = SM_FLAG_SAFE_REQUEST;
    sm_record_seal(&rec);                                     /* intact, but the power was off: not trusted */
    sm_result_t r;
    CHECK_EQ_INT(boot(&rec, SM_RESET_POWER_ON, &r), SM_REASON_NONE);
    CHECK(!r.record_valid);
    CHECK_EQ_INT(r.failed_starts, 0);
    CHECK_EQ_INT(rec.boot_count, 1);
}

/* ------------------------------------------------------------------------------------------------ boot loop */
static void test_sm_three_failed_starts_then_safe_mode(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r;
    CHECK_EQ_INT(boot(&rec, SM_RESET_POWER_ON, &r), SM_REASON_NONE);      /* boot 1 ... crashes */
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_NONE);         /* boot 2 (panic reset) ... crashes */
    CHECK_EQ_INT(r.failed_starts, 1);
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_NONE);         /* boot 3 ... crashes */
    CHECK_EQ_INT(r.failed_starts, 2);
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);    /* boot 4 */
    CHECK_EQ_INT(r.failed_starts, 3);
    CHECK_EQ_INT(r.pogo_samples, 0);                          /* later triggers not evaluated */
    CHECK_EQ_INT(r.touch, SM_TOUCH_NOT_CHECKED);
    char buf[32];
    CHECK_STR(sm_reason_text(r.reason, r.failed_starts, buf, sizeof buf), "3 failed starts");
    /* it stays there: a crash in safe mode counts too */
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);
    CHECK_EQ_INT(r.failed_starts, 4);
}

static void test_sm_confirmed_boot_resets_the_count(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r;
    boot(&rec, SM_RESET_POWER_ON, &r);
    boot(&rec, SM_RESET_OTHER, &r);
    boot(&rec, SM_RESET_OTHER, &r);                           /* two failures behind it, this one runs ... */
    CHECK_EQ_INT(rec.boot_count, 3);
    sm_record_confirm(&rec);                                  /* ... healthy for 30 s */
    CHECK_EQ_INT(rec.boot_count, 0);
    CHECK(sm_record_valid(&rec));
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_NONE);         /* a later crash starts from scratch */
    CHECK_EQ_INT(r.failed_starts, 0);
    boot(&rec, SM_RESET_OTHER, &r);
    boot(&rec, SM_RESET_OTHER, &r);
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);
}

static void test_sm_requested_restarts_do_not_count(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r;
    boot(&rec, SM_RESET_POWER_ON, &r);
    for (int i = 0; i < 10; i++) {                            /* REBOOT normal over and over, never confirmed */
        sm_record_expect_restart(&rec);
        CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_NONE);
        CHECK_EQ_INT(r.failed_starts, 0);
    }
    /* ... but if the "requested" restart turns into a panic, that boot did fail */
    boot(&rec, SM_RESET_OTHER, &r);                           /* failed: 1 */
    sm_record_expect_restart(&rec);
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_NONE);
    CHECK_EQ_INT(r.failed_starts, 2);
    /* a plain software restart nobody announced is a failed start like any other */
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_BOOT_LOOP);
}

static void test_sm_counter_saturates(void)
{
    sm_record_t rec = { 0 };
    rec.boot_count = 0xFFFF;
    sm_record_seal(&rec);
    sm_result_t r;
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);
    CHECK_EQ_INT(rec.boot_count, 0xFFFF);
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);
}

/* ------------------------------------------------------------------------------------------------ request */
static void test_sm_request_is_one_shot(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r;
    boot(&rec, SM_RESET_POWER_ON, &r);
    sm_record_confirm(&rec);
    sm_record_request_safe(&rec, false);                             /* control.REBOOT {"mode": "safe"} */
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_REQUESTED);
    CHECK_EQ_INT(r.failed_starts, 0);                         /* the restart itself was expected */
    CHECK_EQ_INT(r.pogo_samples, 0);
    char buf[32];
    CHECK_STR(sm_reason_text(r.reason, 0, buf, sizeof buf), "requested");
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_NONE);         /* next boot: back to normal */
}

static void test_sm_request_survives_a_panic_but_not_power_loss(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r;
    boot(&rec, SM_RESET_POWER_ON, &r);
    sm_record_request_safe(&rec, false);
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_REQUESTED);    /* the restart turned into a panic */
    sm_record_request_safe(&rec, false);
    CHECK_EQ_INT(boot(&rec, SM_RESET_POWER_ON, &r), SM_REASON_NONE);
}

/* ------------------------------------------------------------------------------------------------ order */
static void test_sm_boot_loop_beats_request(void)
{
    sm_record_t rec = { 0 };
    rec.boot_count = 3;
    rec.flags = SM_FLAG_SAFE_REQUEST;
    sm_record_seal(&rec);
    sm_result_t r;
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);
    CHECK_EQ_INT(rec.flags, 0);                               /* the request is used up either way */
}

static void test_sm_request_beats_panel_and_touch(void)
{
    sm_record_t rec = { 0 };
    sm_record_request_safe(&rec, false);
    fake_t f = armed_board();
    f.pogo[0] = SM_PANEL_NONE;                                /* armed, panel off and a finger on the screen as well */
    f.finger_down = 0;
    sm_hw_t hw = hw_of(&f);
    sm_result_t r;
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_SOFTWARE, &hw, &r), SM_REASON_REQUESTED);
    CHECK_EQ_INT(f.power_calls, 0);                           /* LDO 4 untouched, no sample */
    CHECK_EQ_INT(f.pogo_reads, 0);
    CHECK_EQ_INT(f.open_calls, 0);
    CHECK_EQ_INT(r.early.state, SM_PANEL_NOT_SAMPLED);
    CHECK_EQ_INT(f.seen_calls, 1);                            /* the stored id is still reported (log, read-only) */
    CHECK(r.panel_armed);
}

static void test_sm_panel_removed_beats_touch_and_needs_no_touch_controller(void)
{
    sm_record_t rec = { 0 };
    fake_t f = armed_board();
    f.pogo[0] = SM_PANEL_NONE;                                /* armed, now every contact high */
    f.open_ok = false;                                        /* and the touch controller dead */
    f.finger_down = 0;
    sm_hw_t hw = hw_of(&f);
    sm_result_t r;
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_POWER_ON, &hw, &r), SM_REASON_PANEL_REMOVED);
    CHECK_EQ_INT(f.open_calls, 0);                            /* the touch step never ran */
    CHECK_EQ_INT(r.touch, SM_TOUCH_NOT_CHECKED);
    CHECK_EQ_INT(r.pogo, 0xFF);
    CHECK_EQ_INT(r.early.state, SM_PANEL_STABLE);
    CHECK_EQ_INT(r.early.value, 0xFF);
    CHECK_EQ_INT(r.panel_seen, 0xDF);
    char buf[32];
    CHECK_STR(sm_reason_text(r.reason, 0, buf, sizeof buf), "M-Panel removed");
}

/* ------------------------------------------------------------------------------------------------ panel */
/* one boot's decision on a board with this stored id and these contact reads (the last one repeats) */
static sm_reason_t panel_boot(int seen, const uint8_t *reads, int n, bool power_ok, sm_result_t *r, fake_t *out)
{
    sm_record_t rec = { 0 };
    fake_t f = board();
    f.seen = seen;
    f.power_ok = power_ok;
    for (int i = 0; i < n && i < MAX_SCRIPT; i++) f.pogo[i] = reads[i];
    f.npogo = n;
    sm_hw_t hw = hw_of(&f);
    sm_reason_t reason = sm_decide(&rec, SM_RESET_POWER_ON, &hw, r);
    if (out) *out = f;
    return reason;
}

/* The contract's decision table (docs/contracts/hw-align "Self-arming"). */
static void test_sm_panel_decision_table(void)
{
    static const uint8_t none[] = { 0xFF }, dark[] = { 0xDF }, snow[] = { 0xEF }, zero[] = { 0x00 };
    static const uint8_t bounce[] = { 0xFF, 0xDF, 0xFF }, late_change[] = { 0xFF, 0xFF, 0xDF };
    sm_result_t r;
    /* not armed (nothing stored) + 0xFF: no trigger */
    CHECK_EQ_INT(panel_boot(-1, none, 1, true, &r, NULL), SM_REASON_NONE);
    CHECK(!r.panel_armed);
    CHECK_EQ_INT(r.early.state, SM_PANEL_STABLE);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NO_FINGER);                /* the touch check ran: the panel did not fire */
    /* a stored 0xFF does not arm either */
    CHECK_EQ_INT(panel_boot(0xFF, none, 1, true, &r, NULL), SM_REASON_NONE);
    CHECK(!r.panel_armed);
    CHECK_EQ_INT(r.panel_seen, 0xFF);
    /* armed + 0xFF: trigger */
    CHECK_EQ_INT(panel_boot(0xDF, none, 1, true, &r, NULL), SM_REASON_PANEL_REMOVED);
    CHECK_EQ_INT(panel_boot(0x00, none, 1, true, &r, NULL), SM_REASON_PANEL_REMOVED);   /* any stored id but 0xFF */
    /* armed + anything else: none (the same panel, the other panel, all contacts grounded) */
    CHECK_EQ_INT(panel_boot(0xDF, dark, 1, true, &r, NULL), SM_REASON_NONE);
    CHECK_EQ_INT(panel_boot(0xDF, snow, 1, true, &r, NULL), SM_REASON_NONE);
    CHECK_EQ_INT(panel_boot(0xDF, zero, 1, true, &r, NULL), SM_REASON_NONE);
    for (int v = 0; v < 0xFF; v++) {                          /* every value but 0xFF */
        const uint8_t one[] = { (uint8_t)v };
        CHECK_EQ_INT(panel_boot(0xDF, one, 1, true, &r, NULL), SM_REASON_NONE);
    }
    /* unstable: none, even armed and mostly 0xFF */
    CHECK_EQ_INT(panel_boot(0xDF, bounce, 3, true, &r, NULL), SM_REASON_NONE);
    CHECK_EQ_INT(r.early.state, SM_PANEL_UNSTABLE);
    CHECK_EQ_INT(panel_boot(0xDF, late_change, 3, true, &r, NULL), SM_REASON_NONE);
    CHECK_EQ_INT(r.early.state, SM_PANEL_UNSTABLE);
    /* NVS error (the glue reports every error as < 0; garbage out of range is "none" too): none */
    CHECK_EQ_INT(panel_boot(-1, none, 1, true, &r, NULL), SM_REASON_NONE);
    CHECK_EQ_INT(panel_boot(-7, none, 1, true, &r, NULL), SM_REASON_NONE);
    CHECK_EQ_INT(r.panel_seen, -1);
    CHECK_EQ_INT(panel_boot(0x1DF, none, 1, true, &r, NULL), SM_REASON_NONE);
    CHECK_EQ_INT(r.panel_seen, -1);
    CHECK(!r.panel_armed);
    /* the contacts cannot be powered (LDO 4): not evaluated, no reads, the touch check still runs */
    fake_t f;
    CHECK_EQ_INT(panel_boot(0xDF, none, 1, false, &r, &f), SM_REASON_NONE);
    CHECK_EQ_INT(r.early.state, SM_PANEL_NO_POWER);
    CHECK_EQ_INT(f.pogo_reads, 0);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NO_FINGER);
}

static void test_sm_panel_rule_helpers(void)
{
    CHECK(!sm_panel_armed(-1));
    CHECK(!sm_panel_armed(0xFF));
    CHECK(!sm_panel_armed(0x100));
    CHECK(sm_panel_armed(0));
    CHECK(sm_panel_armed(0xDF));
    sm_panel_sample_t s = { .state = SM_PANEL_STABLE, .value = 0xFF };
    CHECK(sm_panel_removed(true, &s));
    CHECK(!sm_panel_removed(false, &s));
    s.state = SM_PANEL_UNSTABLE;
    CHECK(!sm_panel_removed(true, &s));
    s.state = SM_PANEL_NO_POWER;
    CHECK(!sm_panel_removed(true, &s));
    s.state = SM_PANEL_NOT_SAMPLED;
    CHECK(!sm_panel_removed(true, &s));
    s.state = SM_PANEL_STABLE;
    s.value = 0xDF;
    CHECK(!sm_panel_removed(true, &s));
}

/* Arming (at confirmation): only a stable, non-0xFF early sample, only when it differs from what is stored. The
 * decision itself never writes anything: sm_hw_t has no way to. */
static void test_sm_panel_arming_rule(void)
{
    sm_panel_sample_t s = { .state = SM_PANEL_STABLE, .value = 0xDF };
    uint8_t v = 0;
    CHECK(sm_panel_arm_value(&s, -1, &v));                    /* nothing stored: write */
    CHECK_EQ_INT(v, 0xDF);
    v = 0;
    CHECK(sm_panel_arm_value(&s, 0xEF, &v));                  /* the other panel stored: write (swap) */
    CHECK_EQ_INT(v, 0xDF);
    CHECK(sm_panel_arm_value(&s, 0xFF, &v));                  /* a stored 0xFF (never ours): write */
    v = 0x55;
    CHECK(!sm_panel_arm_value(&s, 0xDF, &v));                 /* unchanged: no write */
    CHECK_EQ_INT(v, 0x55);
    s.value = 0xFF;                                           /* no panel: never arms */
    CHECK(!sm_panel_arm_value(&s, -1, &v));
    CHECK(!sm_panel_arm_value(&s, 0xDF, &v));
    s.value = 0xDF;
    s.state = SM_PANEL_UNSTABLE;
    CHECK(!sm_panel_arm_value(&s, -1, &v));
    s.state = SM_PANEL_NO_POWER;
    CHECK(!sm_panel_arm_value(&s, -1, &v));
    s.state = SM_PANEL_NOT_SAMPLED;                           /* trigger 1/2 or "Start normally": not sampled */
    CHECK(!sm_panel_arm_value(&s, -1, &v));
    CHECK_EQ_INT(v, 0x55);
}

/* A whole life: first boot with a panel (arms at confirmation), panel removed (safe mode), forget (disarmed), a unit
 * whose panel reads 0xFF (never arms), and a panel swap. The stored id is a variable here; safemode_esp.c keeps it in
 * NVS. */
static void test_sm_panel_lifecycle(void)
{
    int stored = -1;
    sm_record_t rec = { 0 };
    sm_result_t r;
    uint8_t v;
    fake_t f = board();                                       /* "dark" fitted, nothing stored */
    sm_hw_t hw = hw_of(&f);
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_POWER_ON, &hw, &r), SM_REASON_NONE);
    CHECK(sm_panel_arm_value(&r.early, stored, &v));          /* confirmed: armed with 0xDF */
    stored = v;
    sm_record_confirm(&rec);
    f = board(); f.seen = stored; f.pogo[0] = 0xFF;           /* next boot: panel removed */
    hw = hw_of(&f);
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_POWER_ON, &hw, &r), SM_REASON_PANEL_REMOVED);
    stored = -1;                                              /* forget (dbg.safemode_panel) */
    f = board(); f.seen = stored; f.pogo[0] = 0xFF;
    hw = hw_of(&f);
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_POWER_ON, &hw, &r), SM_REASON_NONE);
    CHECK(!sm_panel_arm_value(&r.early, stored, &v));         /* 0xFF never arms */
    for (int boot_no = 0; boot_no < 5; boot_no++) {           /* a unit that never sees a panel: normal every time */
        f = board(); f.seen = stored; f.pogo[0] = 0xFF;
        hw = hw_of(&f);
        CHECK_EQ_INT(sm_decide(&rec, SM_RESET_OTHER, &hw, &r), SM_REASON_NONE);
        CHECK(!sm_panel_arm_value(&r.early, stored, &v));
        sm_record_confirm(&rec);
    }
    CHECK_EQ_INT(stored, -1);
    f = board(); f.seen = stored; f.pogo[0] = 0xEF;           /* snowMonster fitted: arms with it */
    hw = hw_of(&f);
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_OTHER, &hw, &r), SM_REASON_NONE);
    CHECK(sm_panel_arm_value(&r.early, stored, &v));
    stored = v;
    CHECK_EQ_INT(stored, 0xEF);
    f = board(); f.seen = stored; f.pogo[0] = 0xDF;           /* swapped for "dark": normal start, id updated */
    hw = hw_of(&f);
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_OTHER, &hw, &r), SM_REASON_NONE);
    CHECK(sm_panel_arm_value(&r.early, stored, &v));
    CHECK_EQ_INT(v, 0xDF);
}

static void test_sm_panel_sample_timing(void)
{
    fake_t f = board();
    f.pogo[0] = 0xDF; f.npogo = 1;
    sm_hw_t hw = hw_of(&f);
    sm_panel_sample_t s;
    CHECK(sm_panel_sample(&hw, &s));
    CHECK_EQ_INT(f.power_calls, 1);
    CHECK_EQ_INT(f.pogo_reads, 3);
    CHECK_EQ_INT(s.nraw, 3);
    CHECK(f.pogo_times[0] - f.power_time >= SM_PANEL_SETTLE_MS);     /* powered, settled, then read */
    CHECK(f.pogo_times[1] - f.pogo_times[0] >= SM_PANEL_SAMPLE_MS);
    CHECK(f.pogo_times[2] - f.pogo_times[1] >= SM_PANEL_SAMPLE_MS);
    CHECK(s.ms <= PANEL_STEP_MS);
    CHECK_EQ_INT(s.state, SM_PANEL_STABLE);
    CHECK_EQ_INT(s.value, 0xDF);
    /* every read is taken (the log shows them), even once they disagree */
    f = board();
    f.pogo[0] = 0xDF; f.pogo[1] = 0xFF; f.pogo[2] = 0xDF; f.npogo = 3;
    hw = hw_of(&f);
    CHECK(!sm_panel_sample(&hw, &s));
    CHECK_EQ_INT(f.pogo_reads, 3);
    CHECK_EQ_INT(s.raw[1], 0xFF);
    /* no power: nothing read, no settling */
    f = board();
    f.power_ok = false;
    hw = hw_of(&f);
    const uint32_t t0 = f.now;
    CHECK(!sm_panel_sample(&hw, &s));
    CHECK_EQ_INT(s.state, SM_PANEL_NO_POWER);
    CHECK_EQ_INT(f.pogo_reads, 0);
    CHECK_EQ_INT(f.now, t0);
    /* no power callback at all (a board without a switchable supply): sampled */
    f = board();
    hw = hw_of(&f);
    hw.pogo_power = NULL;
    CHECK(sm_panel_sample(&hw, &s));
}

static void test_sm_panel_texts(void)
{
    char buf[48];
    sm_panel_sample_t s = { .state = SM_PANEL_STABLE, .value = 0xDF, .nraw = 3, .raw = { 0xDF, 0xDF, 0xDF } };
    CHECK_STR(sm_panel_text(&s, buf, sizeof buf), "0xDF");
    s.state = SM_PANEL_UNSTABLE; s.raw[1] = 0xDD;
    CHECK_STR(sm_panel_text(&s, buf, sizeof buf), "- (unstable: 0xDF 0xDD 0xDF)");
    char tiny[10];
    CHECK_STR(sm_panel_text(&s, tiny, sizeof tiny), "- (unstab");                 /* truncates safely */
    s.state = SM_PANEL_NOT_SAMPLED;
    CHECK_STR(sm_panel_text(&s, buf, sizeof buf), "- (not sampled)");
    s.state = SM_PANEL_NO_POWER;
    CHECK_STR(sm_panel_text(&s, buf, sizeof buf), "- (no LDO 4)");
    CHECK_STR(sm_seen_text(0xEF, buf, sizeof buf), "0xEF");
    CHECK_STR(sm_seen_text(-1, buf, sizeof buf), "-");
    CHECK_STR(sm_panel_state_id(SM_PANEL_STABLE), "stable");
    CHECK_STR(sm_panel_state_id(SM_PANEL_UNSTABLE), "unstable");
    CHECK_STR(sm_panel_state_id(SM_PANEL_NO_POWER), "no_power");
    CHECK_STR(sm_panel_state_id(SM_PANEL_NOT_SAMPLED), "not_sampled");
}

/* ------------------------------------------------------------------------------------------------ touch */
static int bus_leaks, touch_boots;                            /* touch_open() without touch_close() */

static sm_reason_t touch_boot(fake_t *f, sm_result_t *r, uint32_t *elapsed)
{
    sm_record_t rec = { 0 };
    sm_hw_t hw = hw_of(f);
    const uint32_t t0 = f->now;
    /* the controller is reset first (today's sequence: every reset kind but power-on) */
    sm_reason_t reason = sm_decide(&rec, SM_RESET_FULL, &hw, r);
    *elapsed = f->now - t0;
    touch_boots++;
    if (f->opens != f->closes) bus_leaks++;
    return reason;
}

static void test_sm_touch_bus_always_released(void)
{
    CHECK(touch_boots >= 10);
    CHECK_EQ_INT(bus_leaks, 0);
}

/* when the decision's touch step starts on the fake board (after the panel sample) */
static uint32_t touch_start(const fake_t *f) { return f->now + PANEL_STEP_MS; }
/* the reset is released open_cost ms after that */
static uint32_t release_time(const fake_t *f) { return touch_start(f) + open_cost; }

/* The unit's case (first flash): finger on the screen before the keyboard was plugged in; the controller answers at
 * once but reports nothing for its first ~300 ms. A single read 20 ms after the reset (flash-1) saw "no finger". */
static void test_sm_finger_held_from_before_power_on(void)
{
    fake_t f = board();
    f.finger_down = 0;
    sm_result_t r;
    uint32_t t;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_FINGER_HELD);
    CHECK_EQ_INT(r.touch, SM_TOUCH_HELD);
    CHECK(r.touch_ready_ms >= 300 && r.touch_ready_ms <= (int32_t)(300 + SM_TOUCH_POLL_MS + 2));   /* its first valid report */
    CHECK_EQ_INT(r.touch_finger_ms, r.touch_ready_ms);                                  /* the finger was on it */
    CHECK(r.touch_ms >= open_cost + 300 + SM_TOUCH_HOLD_MS && r.touch_ms <= SM_TOUCH_BUDGET_MS);
    CHECK(r.touch_ms <= open_cost + 300 + SM_TOUCH_HOLD_MS + 3 * SM_TOUCH_POLL_MS);
    CHECK(t <= SM_TOUCH_BUDGET_MS + PANEL_STEP_MS);
    char buf[32];
    CHECK_STR(sm_reason_text(r.reason, 0, buf, sizeof buf), "finger held");
}

/* A controller that needs longer (up to the bound) or starts at once: the window always follows its first report. */
static void test_sm_window_follows_the_first_report(void)
{
    const int readies[] = {0, 40, 300, 550};
    for (size_t i = 0; i < sizeof readies / sizeof readies[0]; i++) {
        fake_t f = board();
        f.ready_after = readies[i];
        sm_result_t r;
        uint32_t t;
        CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_NONE);
        CHECK_EQ_INT(r.touch, SM_TOUCH_NO_FINGER);
        CHECK(r.touch_ready_ms >= readies[i] && r.touch_ready_ms <= readies[i] + (int32_t)SM_TOUCH_POLL_MS + 2);
        CHECK_EQ_INT(r.touch_finger_ms, -1);
        const uint32_t expect = open_cost + (uint32_t)r.touch_ready_ms + SM_TOUCH_WINDOW_MS;
        CHECK(r.touch_ms >= expect && r.touch_ms <= expect + SM_TOUCH_POLL_MS + 2);
        CHECK(r.touch_ms <= SM_TOUCH_NO_FINGER_MAX_MS);
    }
}

/* A finger arriving during the window counts; it must then stay down for the hold time from when it was first seen. */
static void test_sm_finger_arriving_in_the_window(void)
{
    const uint32_t offsets[] = {10, 500, SM_TOUCH_WINDOW_MS - 30};
    for (size_t i = 0; i < sizeof offsets / sizeof offsets[0]; i++) {
        fake_t f = board();
        f.finger_down = release_time(&f) + 300 + offsets[i];
        sm_result_t r;
        uint32_t t;
        CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_FINGER_HELD);
        CHECK(r.touch_finger_ms >= (int32_t)(300 + offsets[i]) && r.touch_finger_ms <= (int32_t)(300 + offsets[i] + 25));
        CHECK(r.touch_ms >= open_cost + (uint32_t)r.touch_finger_ms + SM_TOUCH_HOLD_MS);
        CHECK(r.touch_ms <= SM_TOUCH_BUDGET_MS);
    }
    /* ... but not after it */
    fake_t f = board();
    f.finger_down = release_time(&f) + 300 + SM_TOUCH_WINDOW_MS + 40;
    sm_result_t r;
    uint32_t t;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_NONE);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NO_FINGER);
    CHECK_EQ_INT(r.touch_finger_ms, -1);
}

/* Lifted before the hold time ends (a tap, or a finger taken away early): a normal start, as soon as it is lifted. */
static void test_sm_finger_lifted_before_the_hold_ends(void)
{
    for (uint32_t hold = 50; hold < SM_TOUCH_HOLD_MS; hold += 300) {
        fake_t f = board();
        f.finger_down = 0;
        const uint32_t seen = release_time(&f) + 300;
        f.finger_up = seen + hold;
        sm_result_t r;
        uint32_t t;
        CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_NONE);
        CHECK_EQ_INT(r.touch, SM_TOUCH_RELEASED);
        CHECK(f.now <= f.finger_up + 2 * SM_TOUCH_POLL_MS + 5);              /* ends as soon as it is lifted */
    }
    /* held just past the hold time: triggers */
    fake_t f = board();
    f.finger_down = 0;
    f.finger_up = release_time(&f) + 300 + SM_TOUCH_HOLD_MS + 2 * SM_TOUCH_POLL_MS;
    sm_result_t r;
    uint32_t t;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_FINGER_HELD);
}

/* Nothing answers: a quick normal start (no controller fitted, dead chip, stuck bus) */
static void test_sm_no_touch_controller_is_a_quick_normal_boot(void)
{
    fake_t f = board();
    f.nack_until = 0x7FFFFFFF;
    f.finger_down = 0;
    sm_result_t r;
    uint32_t t;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_NONE);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NO_CONTROLLER);
    CHECK(r.touch_ms >= open_cost + SM_TOUCH_ABSENT_MS && r.touch_ms <= open_cost + SM_TOUCH_ABSENT_MS + SM_TOUCH_POLL_MS + 2);
    CHECK_EQ_INT(r.touch_ready_ms, -1);
    CHECK(f.touch_reads >= 4);                                /* it did retry within that time */
    /* every read timing out (stuck bus, 20 ms each): still within the same bound plus one read */
    f = board();
    f.nack_until = 0x7FFFFFFF;
    f.read_cost = 20;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_NONE);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NO_CONTROLLER);
    CHECK(r.touch_ms <= open_cost + SM_TOUCH_ABSENT_MS + SM_TOUCH_POLL_MS + 2 * 20);
    /* the bus cannot even be set up */
    f = board();
    f.open_ok = false;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_NONE);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NO_CONTROLLER);
    CHECK_EQ_INT(f.touch_reads, 0);
    CHECK(r.touch_ms <= open_cost);
}

/* It answers but never starts: bounded wait, then the window anyway, then a normal start ("not_ready") */
static void test_sm_controller_that_never_becomes_ready(void)
{
    fake_t f = board();
    f.ready_after = -1;
    f.finger_down = 0;                                        /* (a finger it never reports) */
    sm_result_t r;
    uint32_t t;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_NONE);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NOT_READY);
    CHECK_EQ_INT(r.touch_ready_ms, -1);
    const uint32_t expect = open_cost + SM_TOUCH_READY_MAX_MS + SM_TOUCH_WINDOW_MS;
    CHECK(r.touch_ms >= expect && r.touch_ms <= SM_TOUCH_NO_FINGER_MAX_MS);
    /* identification registers that never fill, but touch reports: a reported touch is a valid report too */
    f = board();
    f.id_blank = true;
    f.finger_down = 0;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_FINGER_HELD);
    CHECK(r.touch_ready_ms >= 300 && r.touch_ready_ms <= (int32_t)(300 + SM_TOUCH_POLL_MS + 2));
    /* ... and without a finger such a controller cannot be told from one that never starts: window from the bound */
    f = board();
    f.id_blank = true;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_NONE);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NOT_READY);
    CHECK(r.touch_ms <= SM_TOUCH_NO_FINGER_MAX_MS);
    /* starting later than the bound: the window still catches a finger it reports during the window */
    f = board();
    f.ready_after = SM_TOUCH_READY_MAX_MS + 200;
    f.finger_down = 0;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_FINGER_HELD);
    CHECK(r.touch_ready_ms >= (int32_t)(SM_TOUCH_READY_MAX_MS + 200));
    CHECK(r.touch_ms <= SM_TOUCH_BUDGET_MS);
}

/* No answer for its first 40 ms, then the normal start-up of the controller */
static void test_sm_controller_still_starting_up(void)
{
    fake_t f = board();
    f.nack_until = (int)(release_time(&f) + 40);
    f.finger_down = 0;
    sm_result_t r;
    uint32_t t;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_FINGER_HELD);
    CHECK(r.touch_ms <= SM_TOUCH_BUDGET_MS);
    f = board();
    f.nack_until = (int)(release_time(&f) + 40);
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_NONE);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NO_FINGER);
    CHECK(r.touch_ms <= SM_TOUCH_NO_FINGER_MAX_MS);
}

static void test_sm_controller_lost_mid_hold_is_not_triggered(void)
{
    fake_t f = board();
    f.finger_down = 0;
    f.fail_after = (int)(release_time(&f) + 300 + 600);
    sm_result_t r;
    uint32_t t;
    CHECK_EQ_INT(touch_boot(&f, &r, &t), SM_REASON_NONE);
    CHECK_EQ_INT(r.touch, SM_TOUCH_LOST);
    CHECK(r.touch_ms < open_cost + 300 + SM_TOUCH_HOLD_MS);
}

static void test_sm_slow_bus_stays_inside_the_budget(void)
{
    /* every read takes up to 120 ms: the hold is still recognised or the step times out, never beyond the budget */
    for (uint32_t cost = 1; cost <= 120; cost += 17) {
        fake_t f = board();
        f.finger_down = 0;
        f.read_cost = cost;
        sm_result_t r;
        uint32_t t;
        sm_reason_t reason = touch_boot(&f, &r, &t);
        CHECK(r.touch == SM_TOUCH_HELD || r.touch == SM_TOUCH_TIMEOUT);
        CHECK_EQ_INT(reason == SM_REASON_FINGER_HELD, r.touch == SM_TOUCH_HELD);
        CHECK(r.touch_ms <= SM_TOUCH_BUDGET_MS + cost);
        f = board();
        f.read_cost = cost;
        touch_boot(&f, &r, &t);
        CHECK_EQ_INT(r.touch, SM_TOUCH_NO_FINGER);
        CHECK(r.touch_ms <= SM_TOUCH_NO_FINGER_MAX_MS + cost);
    }
}

/* The budgets: the step's worst cases, from the constants */
static void test_sm_touch_budget_constants(void)
{
    CHECK_EQ_INT(SM_TOUCH_WINDOW_MS, 1000);
    CHECK_EQ_INT(SM_TOUCH_HOLD_MS, 1500);
    CHECK(SM_TOUCH_NO_FINGER_MAX_MS <= 1700);                /* "about a second" more than before */
    CHECK(SM_TOUCH_BUDGET_MS <= 3200);
    CHECK(SM_TOUCH_BUDGET_MS >= SM_TOUCH_RESET_MS + SM_TOUCH_READY_MAX_MS + SM_TOUCH_WINDOW_MS + SM_TOUCH_HOLD_MS);
}

/* ------------------------------------------------------------------------------------------------ start normally */
static void test_sm_start_normally(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r;
    boot(&rec, SM_RESET_POWER_ON, &r);
    boot(&rec, SM_RESET_OTHER, &r);
    boot(&rec, SM_RESET_OTHER, &r);
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);
    sm_record_note_safe_entry(&rec);
    CHECK_EQ_INT(rec.safe_entries, 1);
    sm_record_start_normally(&rec, r.reason);                 /* the user taps "Start normally" */
    /* the resumed boot skips every trigger, even armed with the panel off and a finger down */
    fake_t f = armed_board();
    f.pogo[0] = SM_PANEL_NONE;
    f.finger_down = 0;
    sm_hw_t hw = hw_of(&f);
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_SOFTWARE, &hw, &r), SM_REASON_NONE);
    CHECK(r.bypassed);
    CHECK_EQ_INT(f.pogo_reads, 0);
    CHECK_EQ_INT(r.early.state, SM_PANEL_NOT_SAMPLED);         /* not sampled, so this boot never arms */
    CHECK_EQ_INT(rec.boot_count, 1);                          /* "resets the boot-loop counter to 1, not 0" */
    CHECK_EQ_INT(rec.safe_entries, 1);
    /* only for that boot: the panel and the finger are looked at again next time */
    f = armed_board();
    f.pogo[0] = SM_PANEL_NONE;
    hw = hw_of(&f);
    sm_record_expect_restart(&rec);
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_SOFTWARE, &hw, &r), SM_REASON_PANEL_REMOVED);
}

static void test_sm_start_normally_then_crashing_again(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r;
    rec.boot_count = 4;
    sm_record_seal(&rec);
    sm_record_start_normally(&rec, SM_REASON_BOOT_LOOP);
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_NONE);      /* resumed boot (count 1) crashes */
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_NONE);         /* count 2, crashes */
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_NONE);         /* count 3, crashes */
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);    /* back in safe mode */
}

/* ------------------------------------------------------------------------------------------------ layer (b) */
static void test_sm_escalation_rule(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r;
    boot(&rec, SM_RESET_POWER_ON, &r);
    sm_record_confirm(&rec);
    sm_record_request_safe(&rec, false);
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_REQUESTED);
    CHECK(!r.escalated && !r.record_lost && !r.flash);
    /* escalate only after the wait, only if the connector had to be taken back, only if no host came */
    CHECK(!sm_usb_should_escalate(SM_RESET_SOFTWARE, &r, true, false, SM_USB_HOST_WAIT_MS - 1));
    CHECK(sm_usb_should_escalate(SM_RESET_SOFTWARE, &r, true, false, SM_USB_HOST_WAIT_MS));
    CHECK(sm_usb_should_escalate(SM_RESET_OTHER, &r, true, false, SM_USB_HOST_WAIT_MS));      /* a crash loop */
    CHECK(!sm_usb_should_escalate(SM_RESET_SOFTWARE, &r, true, true, 99999));                 /* a host came */
    CHECK(!sm_usb_should_escalate(SM_RESET_SOFTWARE, &r, false, false, 99999));               /* as at power-on */
    /* never after a reset that already reset the USB with the RTC domain */
    CHECK(!sm_usb_should_escalate(SM_RESET_POWER_ON, &r, true, false, 99999));
    CHECK(!sm_usb_should_escalate(SM_RESET_FULL, &r, true, false, 99999));
    CHECK(!sm_usb_should_escalate(SM_RESET_RTC_WDT, &r, true, false, 99999));
    /* the restart through the RTC watchdog: the next boot restores the decision ... */
    sm_record_escalate(&rec, &r);
    sm_result_t r2;
    CHECK_EQ_INT(boot(&rec, SM_RESET_RTC_WDT, &r2), SM_REASON_REQUESTED);
    CHECK(r2.escalated && r2.record_valid && !r2.record_lost);
    CHECK_EQ_INT(r2.failed_starts, r.failed_starts);                       /* not counted as a failed start */
    /* ... and can never escalate again, whatever reset it reports */
    CHECK(!sm_usb_should_escalate(SM_RESET_RTC_WDT, &r2, true, false, 99999));
    CHECK(!sm_usb_should_escalate(SM_RESET_SOFTWARE, &r2, true, false, 99999));
    CHECK(!sm_usb_should_escalate(SM_RESET_OTHER, &r2, true, false, 99999));
    /* one-shot: Start normally from there, then a normal boot */
    sm_record_start_normally(&rec, r2.reason);
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r2), SM_REASON_NONE);
    CHECK(r2.bypassed && !r2.escalated);
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r2), SM_REASON_NONE);
    CHECK(!r2.bypassed && !r2.escalated);
}

/* Every cause survives the escalation as it was decided: reason, failed starts, flash -- the triggers that needed the
 * hardware (finger, panel) are not evaluated again (the finger is usually gone by then) */
static void test_sm_escalation_keeps_the_cause(void)
{
    /* boot loop */
    sm_record_t rec = { 0 };
    rec.boot_count = 3;
    sm_record_seal(&rec);
    sm_result_t r, r2;
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);
    sm_record_escalate(&rec, &r);
    CHECK_EQ_INT(boot(&rec, SM_RESET_RTC_WDT, &r2), SM_REASON_BOOT_LOOP);
    CHECK_EQ_INT(r2.failed_starts, 3);
    CHECK(r2.escalated);
    char buf[32];
    CHECK_STR(sm_reason_text(r2.reason, r2.failed_starts, buf, sizeof buf), "3 failed starts");
    /* finger held */
    memset(&rec, 0, sizeof rec);
    fake_t f = board();
    f.finger_down = 0;
    sm_hw_t hw = hw_of(&f);
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_SOFTWARE, &hw, &r), SM_REASON_FINGER_HELD);
    sm_record_escalate(&rec, &r);
    f = board();                                                            /* lifted by now */
    hw = hw_of(&f);
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_RTC_WDT, &hw, &r2), SM_REASON_FINGER_HELD);
    CHECK_EQ_INT(r2.touch, SM_TOUCH_NOT_CHECKED);
    CHECK_EQ_INT(f.open_calls, 0);
    /* M-Panel removed */
    memset(&rec, 0, sizeof rec);
    f = armed_board();
    f.pogo[0] = SM_PANEL_NONE;
    hw = hw_of(&f);
    CHECK_EQ_INT(sm_decide(&rec, SM_RESET_OTHER, &hw, &r), SM_REASON_PANEL_REMOVED);
    sm_record_escalate(&rec, &r);
    CHECK_EQ_INT(boot(&rec, SM_RESET_RTC_WDT, &r2), SM_REASON_PANEL_REMOVED);
    /* flash mode */
    memset(&rec, 0, sizeof rec);
    sm_record_request_safe(&rec, true);
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_REQUESTED);
    CHECK(r.flash);
    sm_record_escalate(&rec, &r);
    CHECK_EQ_INT(boot(&rec, SM_RESET_RTC_WDT, &r2), SM_REASON_REQUESTED);
    CHECK(r2.flash && r2.escalated);
}

/* An RTC-watchdog reset with no valid record: the record of a layer (b) restart may not have survived it -- safe mode
 * anyway, so it cannot loop back into a crashing normal start. Other full resets with a bad record start normally. */
static void test_sm_rtc_reset_without_a_record_is_safe_mode(void)
{
    sm_record_t rec;
    memset(&rec, 0xA5, sizeof rec);
    sm_result_t r;
    CHECK_EQ_INT(boot(&rec, SM_RESET_RTC_WDT, &r), SM_REASON_REQUESTED);
    CHECK(r.record_lost && !r.record_valid && !r.escalated && !r.flash);
    CHECK(!sm_usb_should_escalate(SM_RESET_RTC_WDT, &r, true, false, 99999));
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_NONE);       /* one-shot */
    memset(&rec, 0xA5, sizeof rec);
    CHECK_EQ_INT(boot(&rec, SM_RESET_FULL, &r), SM_REASON_NONE);           /* e.g. a brownout */
    CHECK(!r.record_lost);
    /* a valid record and nothing carried: an RTC-watchdog reset counts like any other failed start */
    memset(&rec, 0, sizeof rec);
    boot(&rec, SM_RESET_POWER_ON, &r);
    CHECK_EQ_INT(boot(&rec, SM_RESET_RTC_WDT, &r), SM_REASON_NONE);
    CHECK_EQ_INT(r.failed_starts, 1);
    CHECK(!r.record_lost && !r.escalated);
}

static void test_sm_flash_request(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r;
    boot(&rec, SM_RESET_POWER_ON, &r);
    sm_record_confirm(&rec);
    sm_record_request_safe(&rec, true);                       /* control.REBOOT {"mode": "bootloader"} */
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_REQUESTED);
    CHECK(r.flash);
    CHECK_EQ_INT(r.failed_starts, 0);
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_NONE);       /* one-shot */
    CHECK(!r.flash);
    /* a boot loop beats it, and then it is not a flash request */
    memset(&rec, 0, sizeof rec);
    rec.boot_count = 3;
    rec.flags = SM_FLAG_SAFE_REQUEST | SM_FLAG_FLASH_REQUEST;
    sm_record_seal(&rec);
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);
    CHECK(!r.flash);
}

static void test_sm_ids(void)
{
    CHECK_STR(sm_reason_id(SM_REASON_NONE), "none");
    CHECK_STR(sm_reason_id(SM_REASON_BOOT_LOOP), "boot_loop");
    CHECK_STR(sm_reason_id(SM_REASON_REQUESTED), "requested");
    CHECK_STR(sm_reason_id(SM_REASON_PANEL_REMOVED), "panel_removed");
    CHECK_STR(sm_reason_id(SM_REASON_FINGER_HELD), "finger_held");
    CHECK_STR(sm_touch_id(SM_TOUCH_HELD), "held");
    CHECK_STR(sm_touch_id(SM_TOUCH_NO_CONTROLLER), "no_controller");
    CHECK_STR(sm_touch_id(SM_TOUCH_NOT_READY), "not_ready");
    CHECK_STR(sm_touch_id(SM_TOUCH_NO_FINGER), "no_finger");
    char small[4];
    CHECK_STR(sm_reason_text(SM_REASON_BOOT_LOOP, 12, small, sizeof small), "12 ");   /* truncates safely */
}


/* ------------------------------------------------------------------------------------------------ hw-fix2 */
/* the unit after a power-on: the controller has been powered since the plug went in (~1.6 s before app_main) */
static sm_reason_t power_on_touch_boot(fake_t *f, sm_result_t *r)
{
    sm_record_t rec = { 0 };
    sm_hw_t hw = hw_of(f);
    const sm_reason_t reason = sm_decide(&rec, SM_RESET_POWER_ON, &hw, r);
    touch_boots++;
    if (f->opens != f->closes) bus_leaks++;
    return reason;
}

/* Option A: after a power-on the controller is not reset; ready at once, the window starts at once. */
static void test_sm_power_on_does_not_reset_the_controller(void)
{
    fake_t f = board();                                       /* powered at 0, ready 300 ms later, check at ~1000 */
    sm_result_t r;
    CHECK_EQ_INT(power_on_touch_boot(&f, &r), SM_REASON_NONE);
    CHECK_EQ_INT(f.resets, 0);
    CHECK(!r.touch_reset);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NO_FINGER);
    CHECK_EQ_INT(r.touch_ready_ms, 0);                        /* its first read is valid */
    CHECK(r.touch_ms >= open_cost_no_reset + SM_TOUCH_WINDOW_MS);
    CHECK(r.touch_ms <= open_cost_no_reset + SM_TOUCH_WINDOW_MS + SM_TOUCH_POLL_MS + 2);   /* ~0.6 s shorter */
    /* a finger put down just after plugging in and still there: seen on the first read, held 1.5 s */
    f = board();
    f.finger_down = 500;
    CHECK_EQ_INT(power_on_touch_boot(&f, &r), SM_REASON_FINGER_HELD);
    CHECK_EQ_INT(r.touch_finger_ms, 0);
    CHECK(r.touch_ms >= SM_TOUCH_HOLD_MS && r.touch_ms <= SM_TOUCH_HOLD_MS + 2 * SM_TOUCH_POLL_MS + 2);
    /* ... or put down during the window */
    f = board();
    f.finger_down = f.now + PANEL_STEP_MS + 400;
    CHECK_EQ_INT(power_on_touch_boot(&f, &r), SM_REASON_FINGER_HELD);
    CHECK(r.touch_finger_ms >= 390 && r.touch_finger_ms <= 400 + (int32_t)SM_TOUCH_POLL_MS + 2);
    /* every other reset kind resets it first, as in 0.1.1 */
    const sm_reset_kind_t kinds[] = { SM_RESET_SOFTWARE, SM_RESET_OTHER, SM_RESET_FULL, SM_RESET_RTC_WDT };
    for (size_t i = 0; i < sizeof kinds / sizeof kinds[0]; i++) {
        sm_record_t rec = { 0 };
        f = board();
        sm_hw_t hw = hw_of(&f);
        sm_decide(&rec, kinds[i], &hw, &r);
        if (r.reason != SM_REASON_NONE) continue;              /* RTC_WDT with no record: safe mode, no check */
        CHECK_EQ_INT(f.resets, 1);
        CHECK(r.touch_reset);
        CHECK(r.touch_ready_ms >= 300);
    }
}

/* Option A's bound: a controller still not ready at app_main, without a reset, never makes the start longer than the
 * reset sequence does (0.1.1's worst case) -- and one that does not answer at all is a quick normal start. */
static void test_sm_power_on_not_ready_stays_bounded(void)
{
    const int readies[] = { 2000, 2400, 2700, 4000, -1 };      /* ms after power-on; the check starts at ~1000 */
    for (size_t i = 0; i < sizeof readies / sizeof readies[0]; i++) {
        fake_t f = board();
        f.ready_after = readies[i];
        sm_result_t r;
        CHECK_EQ_INT(power_on_touch_boot(&f, &r), SM_REASON_NONE);
        CHECK(r.touch == SM_TOUCH_NO_FINGER || r.touch == SM_TOUCH_NOT_READY);
        CHECK(r.touch_ms <= SM_TOUCH_NO_FINGER_MAX_MS);
        CHECK_EQ_INT(f.resets, 0);
    }
    fake_t f = board();
    f.nack_until = 1 << 30;                                    /* no answer without a reset */
    sm_result_t r;
    CHECK_EQ_INT(power_on_touch_boot(&f, &r), SM_REASON_NONE);
    CHECK_EQ_INT(r.touch, SM_TOUCH_NO_CONTROLLER);
    CHECK(!r.touch_reset);
    CHECK(r.touch_ms <= open_cost_no_reset + SM_TOUCH_ABSENT_MS + SM_TOUCH_POLL_MS + 2);
    /* a finger on a controller that starts during the window is still seen if it holds */
    f = board();
    f.ready_after = 1700;
    f.finger_down = 0;
    CHECK_EQ_INT(power_on_touch_boot(&f, &r), SM_REASON_FINGER_HELD);
    CHECK(r.touch_ms <= SM_TOUCH_BUDGET_MS);
}

/* Layer (b) on the way to flash mode: whatever this safe mode's reason, the flash-mode screen comes back. */
static void test_sm_escalation_carries_the_flash_screen(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r, r2;
    sm_record_request_safe(&rec, false);                      /* REBOOT safe ... */
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_REQUESTED);
    CHECK(!r.flash);
    sm_result_t carried = r;                                  /* ... then the Flash mode button: safemode_escalate(true) */
    carried.flash = true;
    sm_record_escalate(&rec, &carried);
    CHECK_EQ_INT(boot(&rec, SM_RESET_RTC_WDT, &r2), SM_REASON_REQUESTED);
    CHECK(r2.flash && r2.escalated);
    /* also from a safe mode that was not requested (boot loop, finger, home hold) */
    const sm_reason_t reasons[] = { SM_REASON_FINGER_HELD, SM_REASON_PANEL_REMOVED, SM_REASON_HOME_HOLD };
    for (size_t i = 0; i < sizeof reasons / sizeof reasons[0]; i++) {
        memset(&rec, 0, sizeof rec);
        memset(&carried, 0, sizeof carried);
        carried.reason = reasons[i];
        carried.flash = true;
        sm_record_escalate(&rec, &carried);
        CHECK_EQ_INT(boot(&rec, SM_RESET_RTC_WDT, &r2), reasons[i]);
        CHECK(r2.flash && r2.escalated);
        carried.flash = false;                                /* the safe-mode screen: back to it */
        sm_record_escalate(&rec, &carried);
        CHECK_EQ_INT(boot(&rec, SM_RESET_RTC_WDT, &r2), reasons[i]);
        CHECK(!r2.flash);
    }
}

/* Trigger 5's record: its own reason, an expected restart, one-shot; Start normally out of it needs a lift. */
static void test_sm_home_hold_record(void)
{
    sm_record_t rec = { 0 };
    sm_result_t r;
    boot(&rec, SM_RESET_POWER_ON, &r);
    sm_record_request_home_hold(&rec);
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_HOME_HOLD);
    CHECK_EQ_INT(r.failed_starts, 0);                         /* not counted */
    CHECK(!r.flash && !r.lift_first);
    char buf[32];
    CHECK_STR(sm_reason_id(r.reason), "home_hold");
    CHECK_STR(sm_reason_text(r.reason, 0, buf, sizeof buf), "held on Home");
    sm_record_start_normally(&rec, r.reason);
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_NONE);
    CHECK(r.bypassed && r.lift_first);
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_NONE);    /* one-shot */
    CHECK(!r.bypassed && !r.lift_first);
    /* Start normally out of any other safe mode: no lift needed */
    sm_record_request_safe(&rec, false);
    CHECK_EQ_INT(boot(&rec, SM_RESET_SOFTWARE, &r), SM_REASON_REQUESTED);
    sm_record_start_normally(&rec, r.reason);
    boot(&rec, SM_RESET_SOFTWARE, &r);
    CHECK(r.bypassed && !r.lift_first);
    /* a power cycle forgets it (another power cycle is a new start) */
    sm_record_request_home_hold(&rec);
    boot(&rec, SM_RESET_SOFTWARE, &r);
    sm_record_start_normally(&rec, r.reason);
    CHECK_EQ_INT(boot(&rec, SM_RESET_POWER_ON, &r), SM_REASON_NONE);
    CHECK(!r.lift_first);
    /* a request beats nothing it should not: a boot loop still wins */
    memset(&rec, 0, sizeof rec);
    rec.boot_count = 3;
    sm_record_seal(&rec);
    sm_record_request_home_hold(&rec);
    CHECK_EQ_INT(boot(&rec, SM_RESET_OTHER, &r), SM_REASON_BOOT_LOOP);
    /* layer (b) keeps it */
    memset(&rec, 0, sizeof rec);
    sm_record_request_home_hold(&rec);
    boot(&rec, SM_RESET_SOFTWARE, &r);
    sm_record_escalate(&rec, &r);
    CHECK_EQ_INT(boot(&rec, SM_RESET_RTC_WDT, &r), SM_REASON_HOME_HOLD);
    CHECK(r.escalated);
}

/* feed one read every `step` ms from `from` to `to` */
static bool hh_run(sm_home_hold_t *h, uint32_t *t, uint32_t until, bool on_home, bool pressed, int32_t x, int32_t y)
{
    int fired = 0;
    for (; *t < until; *t += 20)
        if (sm_home_hold_step(h, *t, on_home, pressed, x, y)) fired++;
    if (fired > 1) {
        fprintf(stderr, "  FAIL %s:%d [%s] fired %d times\n", __FILE__, __LINE__, tt_current, fired);
        tt_failures++;
    }
    return fired > 0;
}

static void test_sm_home_hold_rules(void)
{
    sm_home_hold_t h;
    uint32_t t;
    /* 3 s still on Home, put down 1 s after Home appeared: fires once, at 3 s */
    sm_home_hold_init(&h, false);
    t = 5000;
    CHECK(!hh_run(&h, &t, 6000, true, false, 0, 0));
    CHECK_EQ_INT(h.state, SM_HOME_ARMED);
    CHECK_EQ_INT(h.home_ms, 5000);
    bool fired = false;
    uint32_t at = 0;
    for (; t < 10000; t += 20) {
        if (sm_home_hold_step(&h, t, true, true, 200 + (t / 20) % 3, 300)) { fired = true; at = t; break; }
    }
    CHECK(fired);
    CHECK(at >= 6000 + SM_HOME_HOLD_MS && at < 6000 + SM_HOME_HOLD_MS + 20);
    CHECK_EQ_INT(h.state, SM_HOME_FIRED);
    CHECK_EQ_INT(h.fired_down_ms, 1000);
    CHECK(!hh_run(&h, &t, 20000, true, true, 200, 300));     /* never twice */
    /* 2.9 s, then lifted: nothing; a second, full hold in the window fires */
    sm_home_hold_init(&h, false);
    t = 0;
    CHECK(!hh_run(&h, &t, 500, true, false, 0, 0));
    CHECK(!hh_run(&h, &t, 500 + 2900, true, true, 100, 100));
    CHECK(!hh_run(&h, &t, 4000, true, false, 0, 0));
    CHECK_EQ_INT(h.last_end, SM_HOME_END_RELEASED);
    CHECK(h.longest_ms >= 2860 && h.longest_ms < SM_HOME_HOLD_MS);
    CHECK(hh_run(&h, &t, 7100, true, true, 100, 100));
    /* put down after the window (11 s): nothing, ever */
    sm_home_hold_init(&h, false);
    t = 0;
    CHECK(!hh_run(&h, &t, 11000, true, false, 0, 0));
    CHECK_EQ_INT(h.state, SM_HOME_OVER);
    CHECK(!hh_run(&h, &t, 20000, true, true, 100, 100));
    /* put down at 9.9 s: it still counts, fires at 12.9 s */
    sm_home_hold_init(&h, false);
    t = 0;
    CHECK(!hh_run(&h, &t, 9900, true, false, 0, 0));
    CHECK(hh_run(&h, &t, 9900 + SM_HOME_HOLD_MS + 20, true, true, 100, 100));
    /* moved: beyond the slop it stops counting, until lifted (a swipe); within it, it still fires */
    sm_home_hold_init(&h, false);
    t = 0;
    sm_home_hold_step(&h, t, true, false, 0, 0);
    CHECK(!hh_run(&h, &t, 1000, true, true, 100, 100));
    CHECK(!hh_run(&h, &t, 5000, true, true, 100 + SM_HOME_HOLD_SLOP_PX + 1, 100));
    CHECK_EQ_INT(h.last_end, SM_HOME_END_MOVED);
    CHECK(!hh_run(&h, &t, 6000, true, true, 100, 100));      /* back where it was: still the same press */
    sm_home_hold_init(&h, false);
    t = 0;
    CHECK(!hh_run(&h, &t, 1000, true, true, 100, 100));
    CHECK(hh_run(&h, &t, SM_HOME_HOLD_MS + 40, true, true, 100 + SM_HOME_HOLD_SLOP_PX, 100 - SM_HOME_HOLD_SLOP_PX));
    CHECK_EQ_INT(h.moved_px, SM_HOME_HOLD_SLOP_PX);
    /* not on Home (another screen, asleep, an overlay): nothing before Home appears, a press there does not count */
    sm_home_hold_init(&h, false);
    t = 0;
    CHECK(!hh_run(&h, &t, 30000, false, true, 100, 100));
    CHECK_EQ_INT(h.state, SM_HOME_WAITING);
    sm_home_hold_init(&h, false);
    t = 0;
    sm_home_hold_step(&h, t, true, false, 0, 0);
    CHECK(!hh_run(&h, &t, 1000, true, true, 100, 100));
    CHECK(!hh_run(&h, &t, 6000, false, true, 100, 100));     /* Home went away (display off) mid-hold */
    CHECK_EQ_INT(h.last_end, SM_HOME_END_LEFT_HOME);
    CHECK(!hh_run(&h, &t, 7000, true, true, 100, 100));      /* back, same press: no */
    /* a finger down when Home appears counts from then (no lift needed) ... */
    sm_home_hold_init(&h, false);
    t = 0;
    CHECK(!hh_run(&h, &t, 2000, false, true, 100, 100));
    CHECK(hh_run(&h, &t, 2000 + SM_HOME_HOLD_MS + 20, true, true, 100, 100));
    CHECK_EQ_INT(h.fired_down_ms, 0);
    /* ... except after Start normally out of a home hold: it must be lifted first */
    sm_home_hold_init(&h, true);
    t = 0;
    CHECK(!hh_run(&h, &t, 2000, false, true, 100, 100));
    CHECK(!hh_run(&h, &t, 8000, true, true, 100, 100));
    CHECK_EQ_INT(h.last_end, SM_HOME_END_NOT_LIFTED);
    CHECK(!hh_run(&h, &t, 8200, true, false, 0, 0));
    CHECK(hh_run(&h, &t, 8200 + SM_HOME_HOLD_MS + 20, true, true, 50, 60));   /* lifted, then held: it counts */
    /* ... and "no finger" before any press is no lift (a controller still starting reports none): the first press
     * after Home appeared never counts, the one after its lift does */
    sm_home_hold_init(&h, true);
    t = 0;
    CHECK(!hh_run(&h, &t, 1500, true, false, 0, 0));
    CHECK(!h.lifted);
    CHECK(!hh_run(&h, &t, 1500 + SM_HOME_HOLD_MS + 500, true, true, 100, 100));
    CHECK_EQ_INT(h.last_end, SM_HOME_END_NOT_LIFTED);
    CHECK(!hh_run(&h, &t, 6000, true, false, 0, 0));
    CHECK(h.lifted);
    CHECK(hh_run(&h, &t, 6000 + SM_HOME_HOLD_MS + 20, true, true, 100, 100));
    CHECK_STR(sm_home_state_id(h.state), "fired");
    CHECK_STR(sm_home_end_id(SM_HOME_END_NOT_LIFTED), "not_lifted");
    /* the clock wrapping does not matter */
    sm_home_hold_init(&h, false);
    t = 0xFFFFFFFFu - 1000;
    sm_home_hold_step(&h, t, true, false, 0, 0);
    t += 20;
    bool w = false;
    for (int i = 0; i < 200 && !w; i++, t += 20) w = sm_home_hold_step(&h, t, true, true, 10, 10);
    CHECK(w);
}

/* The hold cue's progress (hold-cue.md "Timing"): nothing before 1 s held, 1 segment at 1 s, one more every 250 ms, all 8
 * at 2.75 s; only while the press is counted -- and it never changes the hold. */
static void test_sm_home_cue_segments(void)
{
    const uint32_t CUE = 1000;                                  /* UI_MOTION_HOLD_CUE_MS */
    sm_home_hold_t h, twin;
    uint32_t t = 0;
    sm_home_hold_init(&h, false);
    sm_home_hold_init(&twin, false);
    sm_home_hold_step(&h, t, true, false, 0, 0);                /* Home appeared */
    sm_home_hold_step(&twin, t, true, false, 0, 0);
    CHECK_EQ_INT(sm_home_cue_segments(&h, t, CUE), 0);          /* armed, nothing down */
    t = 500;
    CHECK(!sm_home_hold_step(&h, t, true, true, 100, 100));    /* down at 500 */
    sm_home_hold_step(&twin, t, true, true, 100, 100);
    CHECK_EQ_INT(h.state, SM_HOME_HOLDING);
    static const struct { uint32_t held; uint8_t lit; } AT[] = {
        {0, 0}, {900, 0}, {999, 0}, {1000, 1}, {1249, 1}, {1250, 2}, {1499, 2}, {1500, 3}, {1750, 4}, {1800, 4},
        {2000, 5}, {2250, 6}, {2500, 7}, {2749, 7}, {2750, 8}, {2999, 8},
    };
    for (size_t i = 0; i < sizeof AT / sizeof AT[0]; i++) {
        CHECK_EQ_INT(sm_home_cue_segments(&h, 500 + AT[i].held, CUE), AT[i].lit);
    }
    /* every step of a whole hold, read every 10 ms: the same decisions with the cue read as without it */
    bool fired = false;
    uint8_t last = 0;
    for (t = 510; t <= 500 + SM_HOME_HOLD_MS + 20 && !fired; t += 10) {
        const bool a = sm_home_hold_step(&h, t, true, true, 100, 100);
        const uint8_t lit = sm_home_cue_segments(&h, t, CUE);
        CHECK_EQ_INT(a, sm_home_hold_step(&twin, t, true, true, 100, 100));
        CHECK(memcmp(&h, &twin, sizeof h) == 0);
        if (!a) {
            CHECK(lit >= last && lit <= SM_HOME_CUE_SEGMENTS);   /* only ever fills, one step at a time */
            CHECK(lit - last <= 1);
            last = lit;
        }
        fired = a;
        if (a) CHECK_EQ_INT(lit, 0);                            /* fired: the restart look takes over */
    }
    CHECK(fired && last == SM_HOME_CUE_SEGMENTS);
    CHECK_EQ_INT(sm_home_cue_segments(&h, t + 1000, CUE), 0);   /* fired: never again */
    /* lifted at 2 s, moved past the slop, Home left: gone at once */
    for (int how = 0; how < 3; how++) {
        sm_home_hold_init(&h, false);
        sm_home_hold_step(&h, 0, true, false, 0, 0);
        sm_home_hold_step(&h, 100, true, true, 50, 50);
        sm_home_hold_step(&h, 2100, true, true, 50, 50);
        CHECK_EQ_INT(sm_home_cue_segments(&h, 2100, CUE), 5);
        if (how == 0) sm_home_hold_step(&h, 2110, true, false, 0, 0);
        if (how == 1) sm_home_hold_step(&h, 2110, true, true, 50 + SM_HOME_HOLD_SLOP_PX + 4, 50);
        if (how == 2) sm_home_hold_step(&h, 2110, false, true, 50, 50);
        CHECK_EQ_INT(sm_home_cue_segments(&h, 2110, CUE), 0);
        CHECK_EQ_INT(sm_home_cue_segments(&h, 2600, CUE), 0);   /* and stays gone while the finger stays */
    }
    /* presses that are not counted never show it: after the window, before Home, not lifted after Start normally */
    sm_home_hold_init(&h, false);
    sm_home_hold_step(&h, 0, true, false, 0, 0);
    sm_home_hold_step(&h, SM_HOME_WINDOW_MS + 100, true, true, 10, 10);
    CHECK_EQ_INT(sm_home_cue_segments(&h, SM_HOME_WINDOW_MS + 2000, CUE), 0);
    sm_home_hold_init(&h, false);
    sm_home_hold_step(&h, 0, false, true, 10, 10);
    CHECK_EQ_INT(sm_home_cue_segments(&h, 2000, CUE), 0);
    sm_home_hold_init(&h, true);
    sm_home_hold_step(&h, 0, true, true, 10, 10);
    sm_home_hold_step(&h, 2000, true, true, 10, 10);
    CHECK_EQ_INT(h.last_end, SM_HOME_END_NOT_LIFTED);
    CHECK_EQ_INT(sm_home_cue_segments(&h, 2000, CUE), 0);
    /* a press put down at 9.9 s is counted to its end: the cue shows past the window */
    sm_home_hold_init(&h, false);
    sm_home_hold_step(&h, 0, true, false, 0, 0);
    sm_home_hold_step(&h, 9900, true, true, 10, 10);
    sm_home_hold_step(&h, 11500, true, true, 10, 10);
    CHECK_EQ_INT(sm_home_cue_segments(&h, 11500, CUE), 3);
    /* the clock wrapping does not matter */
    sm_home_hold_init(&h, false);
    sm_home_hold_step(&h, 0xFFFFFFFFu - 1500, true, false, 0, 0);
    sm_home_hold_step(&h, 0xFFFFFFFFu - 500, true, true, 10, 10);
    CHECK_EQ_INT(sm_home_cue_segments(&h, 0xFFFFFFFFu - 500 + 1800, CUE), 4);
    /* a cue time at or past the hold's never shows one */
    sm_home_hold_init(&h, false);
    sm_home_hold_step(&h, 0, true, false, 0, 0);
    sm_home_hold_step(&h, 100, true, true, 10, 10);
    CHECK_EQ_INT(sm_home_cue_segments(&h, 100 + 2999, SM_HOME_HOLD_MS), 0);
}

TT_SUITE(run_safemode_tests, 1000)
{
    RUN(test_sm_crc32_reference);
    RUN(test_sm_record_seal_and_validate);
    RUN(test_sm_garbage_record_counts_as_zero);
    RUN(test_sm_power_on_resets_the_counter);
    RUN(test_sm_three_failed_starts_then_safe_mode);
    RUN(test_sm_confirmed_boot_resets_the_count);
    RUN(test_sm_requested_restarts_do_not_count);
    RUN(test_sm_counter_saturates);
    RUN(test_sm_request_is_one_shot);
    RUN(test_sm_request_survives_a_panic_but_not_power_loss);
    RUN(test_sm_boot_loop_beats_request);
    RUN(test_sm_request_beats_panel_and_touch);
    RUN(test_sm_panel_removed_beats_touch_and_needs_no_touch_controller);
    RUN(test_sm_panel_decision_table);
    RUN(test_sm_panel_rule_helpers);
    RUN(test_sm_panel_arming_rule);
    RUN(test_sm_panel_lifecycle);
    RUN(test_sm_panel_sample_timing);
    RUN(test_sm_panel_texts);
    RUN(test_sm_finger_held_from_before_power_on);
    RUN(test_sm_window_follows_the_first_report);
    RUN(test_sm_finger_arriving_in_the_window);
    RUN(test_sm_finger_lifted_before_the_hold_ends);
    RUN(test_sm_no_touch_controller_is_a_quick_normal_boot);
    RUN(test_sm_controller_that_never_becomes_ready);
    RUN(test_sm_controller_still_starting_up);
    RUN(test_sm_controller_lost_mid_hold_is_not_triggered);
    RUN(test_sm_slow_bus_stays_inside_the_budget);
    RUN(test_sm_touch_budget_constants);
    RUN(test_sm_touch_bus_always_released);
    RUN(test_sm_start_normally);
    RUN(test_sm_start_normally_then_crashing_again);
    RUN(test_sm_escalation_rule);
    RUN(test_sm_escalation_keeps_the_cause);
    RUN(test_sm_rtc_reset_without_a_record_is_safe_mode);
    RUN(test_sm_flash_request);
    RUN(test_sm_ids);
    RUN(test_sm_power_on_does_not_reset_the_controller);
    RUN(test_sm_power_on_not_ready_stays_bounded);
    RUN(test_sm_escalation_carries_the_flash_screen);
    RUN(test_sm_home_hold_record);
    RUN(test_sm_home_hold_rules);
    RUN(test_sm_home_cue_segments);
}
