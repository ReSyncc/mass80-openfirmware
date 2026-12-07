/*
 * Safe mode, portable part (docs/contracts/safemode): the boot record kept in RTC memory and the start-up decision.
 * No ESP-IDF here -- the hardware (pogo contacts, touch controller, clock, the stored panel id) comes in through
 * sm_hw_t, so all of it is unit-tested on the host (test_host/, ASan + UBSan); safemode_esp.c supplies the real
 * callbacks.
 *
 * Triggers, evaluated in this order (the first one that fires wins; later ones are not evaluated):
 *   1. boot loop      >= SM_BOOT_LOOP_LIMIT consecutive boots that started and were never confirmed
 *   2. request        a one-shot flag in the record (control.REBOOT {"mode": "safe"}, or the UI)
 *   3. panel removed  self-arming (docs/contracts/hw-align "M-Panel trigger"): fires only if this unit is *armed* --
 *                     an earlier confirmed boot stored the id of the panel it saw (NVS safemode/panel_seen, not
 *                     0xFF) -- and the early sample now reads a stable SM_PANEL_NONE (0xFF, the vendor 0.13.4 rule
 *                     for "no panel"). A unit whose panel reads 0xFF, or reads nothing sensible this early, never
 *                     arms, so a wrong guess about the contacts can never force safe mode.
 *   4. finger held    the touch controller is watched (sm_finger_held): first, bounded by SM_TOUCH_READY_MAX_MS,
 *                     until it gives its first valid report (an FT5x06 answers on I2C at once but reports nothing for
 *                     a while after its reset -- on the unit ~1.6 s, see docs/contracts/safemode); then for
 *                     SM_TOUCH_WINDOW_MS. A finger seen in that window that stays down for SM_TOUCH_HOLD_MS triggers.
 *                     No valid report by the bound: the window runs anyway. After a power-on the controller is not
 *                     reset (it has been starting since the plug went in, so it is normally ready at once and the
 *                     window starts at once); after every other reset kind it is reset first, as in 0.1.1. A finger
 *                     resting on the glass while the controller calibrates may become its baseline and never be
 *                     reported: this trigger sees a finger put down just after plugging in.
 *   5. home hold      not at start-up but on the normal start's home screen (sm_home_hold_step, fed by
 *                     safemode_home.c from every touch read): a finger held still (within SM_HOME_HOLD_SLOP_PX) on
 *                     Home for SM_HOME_HOLD_MS, put down within SM_HOME_WINDOW_MS of Home first appearing, restarts
 *                     into safe mode with reason SM_REASON_HOME_HOLD (carried in the record like a request). After
 *                     "Start normally" out of that safe mode a press counts only after a finger has been seen on
 *                     Home and lifted (SM_FLAG_LIFT_FIRST): a resting hand cannot loop.
 *
 * Layer (b) of the USB re-attach (docs/contracts/safemode "USB in safe mode"): if safe mode was entered from a reset
 * that leaves the USB peripherals as they were (sm_reset_kind_t SOFTWARE / OTHER), this boot had to re-attach the
 * USB-Serial-JTAG, and no host has reset it within SM_USB_HOST_WAIT_MS, the firmware restarts once through the RTC
 * watchdog's full (RTC-domain) reset with the decision carried in the record (sm_record_escalate). That boot
 * (SM_RESET_RTC_WDT) restores the decision and never escalates again; one with no valid record enters safe mode as
 * requested, so a record lost in that reset cannot turn into a loop.
 *
 * The early sample (sm_panel_sample): power the contacts (LDO channel 4) and set the pins up (GPIO45 pull-down), wait
 * SM_PANEL_SETTLE_MS, read the 8 contacts SM_PANEL_SAMPLES times SM_PANEL_SAMPLE_MS apart; all reads equal = stable.
 * Arming (sm_panel_arm_value) happens when a normal boot is confirmed: a stable, non-0xFF early sample that differs
 * from the stored id is written. The same method gives the "late" sample at confirmation (diagnostics only).
 *
 * The boot counter: sm_record_t.boot_count is the number of consecutive unconfirmed boots *including the running
 * one*. sm_boot_begin() adds the running boot; a boot that runs healthily for SM_CONFIRM_MS is confirmed
 * (sm_record_confirm(): 0). The boot-loop trigger looks at the count before the running boot was added, i.e. how
 * many earlier starts failed: three injected crashes before confirmation -> safe mode on the 4th boot.
 *   - A restart the firmware asked for (sm_record_expect_restart(): REBOOT, settings) does not count: if the next
 *     reset really is that software restart, the previous boot is taken off again.
 *   - "Start normally" (sm_record_start_normally()) leaves the count at 1 for the boot it resumes, so a firmware
 *     that keeps crashing is back in safe mode once the count reaches SM_BOOT_LOOP_LIMIT again.
 *   - The record carries a magic, a version and a CRC-32: after power loss (power-on reset) or any corruption it
 *     is treated as all-zero.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SM_RECORD_MAGIC           0x4D53384DU   /* "M8SM" */
#define SM_RECORD_VERSION         1u
#define SM_BOOT_LOOP_LIMIT        3u            /* failed starts before safe mode */
#define SM_CONFIRM_MS             30000u        /* healthy running before a boot counts as good */
#define SM_PANEL_NONE             0xFFu         /* 0.13.4: every contact high = no M-Panel */
#define SM_PANEL_SETTLE_MS        20u           /* power + pins -> first read [a guess: the vendor reads seconds later] */
#define SM_PANEL_SAMPLES          3u
#define SM_PANEL_SAMPLE_MS        10u
/* The finger hold (trigger 4). Times are counted from the release of the controller's reset (without a reset: from
 * touch_open()'s return) unless noted. */
#define SM_TOUCH_ABSENT_MS        100u          /* no I2C answer at all this long: no controller (a quick normal start) */
#define SM_TOUCH_READY_MAX_MS     600u          /* wait at most this long for the first valid report (FT5x06: ~300 ms) */
#define SM_TOUCH_WINDOW_MS        1000u         /* then watch for a finger this long (the owner's "1 second") */
#define SM_TOUCH_HOLD_MS          1500u         /* a finger first seen in the window must stay down this long */
#define SM_TOUCH_POLL_MS          20u           /* one sample every 20 ms (50 Hz) */
#define SM_TOUCH_RESET_MS         10u           /* RSTN low before the release (part of touch_open) */
/* Hard cap of the whole step from touch_open() on, controller reset included: whatever the bus does, it ends here. */
#define SM_TOUCH_BUDGET_MS        (SM_TOUCH_RESET_MS + SM_TOUCH_READY_MAX_MS + SM_TOUCH_WINDOW_MS + SM_TOUCH_HOLD_MS + \
                                   4u * SM_TOUCH_POLL_MS)
/* The step without a finger: ready at R ms -> about SM_TOUCH_RESET_MS + R + SM_TOUCH_WINDOW_MS; at most this. */
#define SM_TOUCH_NO_FINGER_MAX_MS (SM_TOUCH_RESET_MS + SM_TOUCH_READY_MAX_MS + SM_TOUCH_WINDOW_MS + 2u * SM_TOUCH_POLL_MS)

/* Trigger 5, the home hold (normal start-up, sm_home_hold_step). */
#define SM_HOME_HOLD_MS           3000u         /* held still this long ... */
#define SM_HOME_WINDOW_MS         10000u        /* ... put down within this long after Home first appeared */
#define SM_HOME_HOLD_SLOP_PX      8             /* still: never further than this from where it went down, in x and in
                                                 * y (LVGL starts a swipe at 10 px, its default scroll limit) */

/* Layer (b) of the USB re-attach: how long safe mode waits for a host to reset the re-attached USB-Serial-JTAG. */
#define SM_USB_HOST_WAIT_MS       3000u

enum {
    SM_FLAG_SAFE_REQUEST     = 1u << 0,   /* enter safe mode at the next boot (one-shot) */
    SM_FLAG_RESTART_EXPECTED = 1u << 1,   /* the firmware itself restarted the chip: that boot did not fail */
    SM_FLAG_BYPASS           = 1u << 2,   /* "Start normally": skip every trigger at the next boot (one-shot) */
    SM_FLAG_FLASH_REQUEST    = 1u << 3,   /* with SAFE_REQUEST: asked for flash mode (REBOOT "bootloader") */
    SM_FLAG_ESCALATED        = 1u << 4,   /* layer (b): the previous boot was in safe mode and restarted through the
                                           * RTC watchdog on purpose; its reason is in SM_FLAG_REASON (one-shot) */
    SM_FLAG_LIFT_FIRST       = 1u << 5,   /* with BYPASS: "Start normally" out of a home-hold safe mode; that boot's
                                           * home hold counts only a press made after the screen was seen untouched */
};
#define SM_FLAG_REASON_SHIFT      8u      /* bits [11:8]: the carried sm_reason_t (with SM_FLAG_ESCALATED, or with
                                           * SM_FLAG_SAFE_REQUEST: SM_REASON_HOME_HOLD; otherwise 0 = "requested") */
#define SM_FLAG_REASON_MASK       (0xFu << SM_FLAG_REASON_SHIFT)

/* Lives in RTC no-init memory (survives software, panic and watchdog resets; garbage after power loss). */
typedef struct {
    uint32_t magic;
    uint16_t version;
    uint16_t boot_count;    /* consecutive unconfirmed boots, including the running one */
    uint32_t flags;         /* SM_FLAG_* */
    uint32_t safe_entries;  /* times safe mode was entered since the record was last valid (diagnostics) */
    uint32_t crc;           /* CRC-32 (IEEE 802.3) of the bytes before it */
} sm_record_t;

/* How the chip came out of reset, as far as the counter cares. */
typedef enum {
    SM_RESET_POWER_ON,      /* power-on: RTC memory is not trustworthy, start from zero */
    SM_RESET_SOFTWARE,      /* esp_restart() (not a panic): may be a restart the firmware asked for */
    SM_RESET_OTHER,         /* panic, watchdog CPU/core resets, USB-Serial-JTAG reset, unknown: like SOFTWARE they
                             * leave the USB peripherals as they were */
    SM_RESET_FULL,          /* brownout, super watchdog, power glitch: the RTC domain (and the USB with it) was reset */
    SM_RESET_RTC_WDT,       /* the RTC watchdog's full reset (stage action RESET_RTC): what layer (b) uses */
} sm_reset_kind_t;

typedef enum {
    SM_REASON_NONE = 0,
    SM_REASON_BOOT_LOOP,
    SM_REASON_REQUESTED,
    SM_REASON_PANEL_REMOVED,
    SM_REASON_FINGER_HELD,
    SM_REASON_HOME_HOLD,      /* trigger 5: a finger held on the normal start's home screen (sm_home_hold_step) */
} sm_reason_t;

typedef enum {
    SM_TOUCH_NOT_CHECKED = 0,
    SM_TOUCH_NO_CONTROLLER,   /* no I2C answer within SM_TOUCH_ABSENT_MS of the reset (or the bus could not be set up) */
    SM_TOUCH_NO_FINGER,       /* valid reports, no finger in the window */
    SM_TOUCH_RELEASED,        /* a finger in the window, lifted before SM_TOUCH_HOLD_MS (a tap) */
    SM_TOUCH_LOST,            /* the controller failed while the finger was down */
    SM_TOUCH_TIMEOUT,         /* SM_TOUCH_BUDGET_MS ran out first (slow bus) */
    SM_TOUCH_HELD,
    SM_TOUCH_NOT_READY,       /* it answered but never gave a valid report (window watched anyway, no finger) */
} sm_touch_t;

/* One read of the touch controller (sm_hw_t.touch_read). */
typedef struct {
    bool ready;               /* it has started: its identification registers are set (FT5x06 0xA3/0xA6/0xA8) */
    int points;               /* touches reported (0..5); < 0: the report is out of range (not a valid report) */
} sm_touch_sample_t;

typedef enum {
    SM_PANEL_NOT_SAMPLED = 0, /* not taken (an earlier trigger fired, or "Start normally" skipped the checks) */
    SM_PANEL_NO_POWER,        /* the contacts could not be powered (LDO channel 4): not evaluated */
    SM_PANEL_UNSTABLE,        /* the reads disagreed: not evaluated */
    SM_PANEL_STABLE,          /* every read gave `value` */
} sm_panel_state_t;

/* One sample of the M-Panel contacts: SM_PANEL_SAMPLES reads. */
typedef struct {
    sm_panel_state_t state;
    uint8_t value;                  /* the contacts (bit n = contact n); meaningful iff state == SM_PANEL_STABLE */
    uint8_t nraw;                   /* reads taken */
    uint8_t raw[SM_PANEL_SAMPLES];  /* each read */
    uint32_t ms;                    /* time the sample took, settling included */
} sm_panel_sample_t;

/* The hardware the checks need. All callbacks are bounded by the implementation (I2C timeouts etc.). */
typedef struct {
    void *ctx;
    uint32_t (*now_ms)(void *ctx);                /* monotonic milliseconds */
    void (*sleep_ms)(void *ctx, uint32_t ms);
    bool (*pogo_power)(void *ctx);                /* power the contacts, set the pins up; false = cannot (NULL: ok) */
    uint8_t (*read_pogo)(void *ctx);              /* the 8 M-Panel contacts, bit n = contact n */
    int (*panel_seen)(void *ctx);                 /* the stored panel id 0..255, < 0 if none / unreadable (NULL: none) */
    bool (*touch_open)(void *ctx, bool reset);    /* bring up the bus and, if reset, pulse the controller's reset
                                                   * (returns right after the release); false = not usable */
    bool (*touch_read)(void *ctx, sm_touch_sample_t *s); /* one read; false = no answer (NACK, bus timeout) */
    void (*touch_close)(void *ctx);               /* release the bus (called iff touch_open returned true) */
} sm_hw_t;

typedef struct {
    sm_reason_t reason;
    uint16_t failed_starts;   /* unconfirmed boots before this one, as the boot-loop trigger saw them */
    bool record_valid;        /* the record was intact (false also after a power-on reset) */
    bool bypassed;            /* "Start normally" skipped the triggers for this boot */
    bool flash;               /* flash mode: asked for (REBOOT "bootloader"), or carried through layer (b) */
    bool escalated;           /* the previous boot restarted through the RTC watchdog on purpose (layer (b)) */
    bool record_lost;         /* an RTC-watchdog reset with no valid record: safe mode in case it was layer (b) */
    bool lift_first;          /* "Start normally" out of a home-hold safe mode: this boot's home hold needs a lift */
    uint8_t pogo;             /* last contact read (0 when not sampled) */
    uint8_t pogo_samples;     /* reads taken */
    sm_panel_sample_t early;  /* the early sample (trigger 3) */
    int16_t panel_seen;       /* the stored panel id at the start of this boot, -1 = none / unreadable */
    bool panel_armed;         /* panel_seen exists and is not SM_PANEL_NONE */
    sm_touch_t touch;
    uint32_t panel_ms, touch_ms; /* time each check took (touch: from touch_open(), the controller reset included) */
    bool touch_reset;         /* the check reset the controller first (every reset kind but power-on) */
    int32_t touch_ready_ms;   /* first valid report, ms after the controller's reset was released; -1 = none */
    int32_t touch_finger_ms;  /* the finger's first sample in the window, ms after the release; -1 = none */
} sm_result_t;

uint32_t sm_crc32(const void *data, size_t n);
/** CRC-32 (IEEE) continued from `crc`, zlib-style: sm_crc32_le(0, d, n) == sm_crc32(d, n); ESP-IDF's NVS seeds it
 *  with 0xFFFFFFFF (esp_rom_crc32_le). */
uint32_t sm_crc32_le(uint32_t crc, const void *data, size_t n);
bool sm_record_valid(const sm_record_t *rec);
void sm_record_seal(sm_record_t *rec);

/** Start of a boot: validate (power-on / corruption -> zero), count this boot, evaluate triggers 1-2, clear the
 *  one-shot flags. Fills r->reason/failed_starts/record_valid/bypassed. */
void sm_boot_begin(sm_record_t *rec, sm_reset_kind_t reset, sm_result_t *r);

/** Take one sample of the contacts (power, settle, SM_PANEL_SAMPLES reads SM_PANEL_SAMPLE_MS apart). Returns
 *  whether it is stable. Used for the early sample and, at confirmation, the late one. */
bool sm_panel_sample(const sm_hw_t *hw, sm_panel_sample_t *s);
/** A stored panel id arms the trigger: it exists (>= 0) and is not SM_PANEL_NONE. */
bool sm_panel_armed(int seen);
/** Trigger 3's rule: armed, and the sample is a stable SM_PANEL_NONE. */
bool sm_panel_removed(bool armed, const sm_panel_sample_t *early);
/** Arming at confirmation: true (and *value set) iff the early sample is stable, not SM_PANEL_NONE, and differs
 *  from `stored` (the stored id, < 0 if none) -- i.e. iff panel_seen must be written. */
bool sm_panel_arm_value(const sm_panel_sample_t *early, int stored, uint8_t *value);

/** Trigger 4: reset the controller, wait (at most SM_TOUCH_READY_MAX_MS) for its first valid report, then watch for a
 *  finger for SM_TOUCH_WINDOW_MS; true if a finger seen in the window stays down for SM_TOUCH_HOLD_MS. A report is
 *  valid when the controller says it has started (sm_touch_sample_t.ready) or reports a touch. Without a valid report
 *  by the bound the window runs from the bound. No I2C answer within SM_TOUCH_ABSENT_MS: no controller. Bounded (given
 *  bounded callbacks): SM_TOUCH_NO_FINGER_MAX_MS without a finger, SM_TOUCH_BUDGET_MS in every case. */
bool sm_finger_held(const sm_hw_t *hw, bool reset, sm_result_t *r);

/** The whole decision, in the contract's order: sm_boot_begin() and the stored panel id, then (only if nothing fired
 *  and the boot is not bypassed) the early sample and trigger 3, then (only if that did not fire) the touch check. */
sm_reason_t sm_decide(sm_record_t *rec, sm_reset_kind_t reset, const sm_hw_t *hw, sm_result_t *r);

/** The running boot has been healthy for SM_CONFIRM_MS: the counter goes back to 0. */
void sm_record_confirm(sm_record_t *rec);
/** The firmware is about to restart the chip on purpose (REBOOT normal/bootloader, settings). */
void sm_record_expect_restart(sm_record_t *rec);
/** REBOOT {"mode": "safe"} / UI: safe mode at the next boot (also an expected restart). flash: asked for flash mode
 *  (REBOOT "bootloader": safe mode with the USB-Serial-JTAG on the connector, for the flashing tool's own reset). */
void sm_record_request_safe(sm_record_t *rec, bool flash);
/** Layer (b): this boot (in safe mode for r->reason) restarts through the RTC watchdog on purpose; the next boot
 *  restores the same reason, failed-start count and flash flag (and is not counted as a failed start). Pass r with
 *  flash set when the flash-mode screen is up, so that the next start lands in flash mode again. */
void sm_record_escalate(sm_record_t *rec, const sm_result_t *r);
/** Layer (b)'s rule: escalate iff this boot came from a reset that leaves the USB as it was (SOFTWARE / OTHER), is not
 *  itself the result of an escalation, re-attached the USB-Serial-JTAG (usb_acted) and has seen no host reset it
 *  within SM_USB_HOST_WAIT_MS of the attach (since_attach_ms). */
bool sm_usb_should_escalate(sm_reset_kind_t reset, const sm_result_t *r, bool usb_acted, bool host_seen,
                            uint32_t since_attach_ms);
/** The normal start's home hold fired (trigger 5): safe mode at the next boot with reason SM_REASON_HOME_HOLD (an
 *  expected restart, like sm_record_request_safe()). */
void sm_record_request_home_hold(sm_record_t *rec);
/** Safe mode's "Start normally": the next boot skips every start-up trigger and starts with the counter at 1. from:
 *  this safe mode's reason -- out of SM_REASON_HOME_HOLD, that boot's home hold needs a lift first (no loop). */
void sm_record_start_normally(sm_record_t *rec, sm_reason_t from);
/** Safe mode was entered (diagnostic counter). */
void sm_record_note_safe_entry(sm_record_t *rec);

/* Trigger 5's state: one press at a time, fed with every touch read of the normal start (safemode_home.c). */
typedef enum {
    SM_HOME_WAITING = 0,      /* Home has not appeared yet */
    SM_HOME_ARMED,            /* in the window, no counted press now */
    SM_HOME_HOLDING,          /* a counted press is down */
    SM_HOME_FIRED,            /* held long enough: restart into safe mode */
    SM_HOME_OVER,             /* the window closed with no counted press down: never again this boot */
} sm_home_state_t;
typedef enum {
    SM_HOME_END_NONE = 0,
    SM_HOME_END_RELEASED,     /* lifted before SM_HOME_HOLD_MS */
    SM_HOME_END_MOVED,        /* moved more than SM_HOME_HOLD_SLOP_PX (a swipe, or a drag) */
    SM_HOME_END_LEFT_HOME,    /* Home stopped being the screen shown (another screen, asleep, an overlay) */
    SM_HOME_END_NOT_LIFTED,   /* down when Home appeared after "Start normally" out of a home hold: needs a lift */
    SM_HOME_END_LATE,         /* put down after the window */
} sm_home_end_t;
typedef struct {
    sm_home_state_t state;
    bool lift_first;          /* a press counts only once a finger has been seen on Home and lifted (SM_FLAG_LIFT_FIRST):
                               * "no finger" alone proves nothing -- a controller still starting, or one that took a
                               * resting finger into its baseline, reports none */
    bool lifted;              /* a press seen on Home has been lifted */
    bool down;                /* a finger is down (counted or not) */
    uint32_t home_ms;         /* Home first appeared (the caller's clock) */
    uint32_t down_ms;         /* the counted press went down */
    int32_t x0, y0;           /* ... there */
    /* diagnostics */
    uint16_t presses;         /* counted presses */
    uint32_t longest_ms;      /* the longest counted press so far */
    int32_t moved_px;         /* the counted press's largest offset so far */
    sm_home_end_t last_end;   /* why the last press stopped counting (or did not count) */
    uint32_t fired_down_ms;   /* SM_HOME_FIRED: when the press went down, ms after Home appeared */
} sm_home_hold_t;

void sm_home_hold_init(sm_home_hold_t *h, bool lift_first);
/** One touch read: on_home = Home is the screen shown, settled, lit, nothing over it; pressed/x/y = what the input
 *  device reports to LVGL (a press that woke the display is reported released until lifted). Returns true exactly
 *  once, when a press put down within SM_HOME_WINDOW_MS of Home first appearing has stayed down, on Home, within
 *  SM_HOME_HOLD_SLOP_PX of where it went down, for SM_HOME_HOLD_MS. It never changes what the caller reports. */
bool sm_home_hold_step(sm_home_hold_t *h, uint32_t now_ms, bool on_home, bool pressed, int32_t x, int32_t y);
const char *sm_home_state_id(sm_home_state_t s);   /* "waiting", "armed", "holding", "fired", "over" */

/* The hold cue (design/components/keyboard/hold-cue.md; trigger 5 amended 2026-11-15): how far the counted press has
 * come, for the overlay safemode_home.c shows. It reads the state only -- the hold is decided by sm_home_hold_step()
 * alone. */
#define SM_HOME_CUE_SEGMENTS      8             /* the cue's bar */
/** Segments lit (1..SM_HOME_CUE_SEGMENTS) while a press is counted (state holding) and has been down appear_ms
 *  (UI_MOTION_HOLD_CUE_MS) or more: 1 at appear_ms, one more every (SM_HOME_HOLD_MS - appear_ms) / SM_HOME_CUE_SEGMENTS
 *  ms (250 ms for 1000), all lit one step before SM_HOME_HOLD_MS; 0 (no cue) otherwise -- before appear_ms, and in
 *  every other state (no press counted, fired, over). */
uint8_t sm_home_cue_segments(const sm_home_hold_t *h, uint32_t now_ms, uint32_t appear_ms);
const char *sm_home_end_id(sm_home_end_t e);       /* "none", "released", "moved", "left_home", "not_lifted", "late" */

/** Stable identifiers ("none", "boot_loop", "requested", "panel_removed", "finger_held", "home_hold"), touch outcomes (sm_touch_t,
 *  e.g. "no_finger", "held", "not_ready") and panel sample states ("not_sampled", "no_power", "unstable", "stable"). */
const char *sm_reason_id(sm_reason_t reason);
const char *sm_touch_id(sm_touch_t t);
const char *sm_panel_state_id(sm_panel_state_t s);
/** What the safe-mode screen says: "3 failed starts", "M-Panel removed", "finger held", "requested". */
const char *sm_reason_text(sm_reason_t reason, unsigned failed_starts, char *buf, size_t n);
/** A sample for the log: "0xDF" if stable, otherwise "-" and why ("- (unstable: 0xDF 0xDD 0xDF)", "- (not sampled)",
 *  "- (no LDO 4)"). */
const char *sm_panel_text(const sm_panel_sample_t *s, char *buf, size_t n);
/** A stored id for the log: "0xDF", or "-" when there is none. */
const char *sm_seen_text(int seen, char *buf, size_t n);

#ifdef __cplusplus
}
#endif
