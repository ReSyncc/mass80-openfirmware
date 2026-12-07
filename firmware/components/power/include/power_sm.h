/*
 * Device display power state machine (docs/DESIGN-sleep.md, docs/contracts/power/README.md "State table").
 *
 * Pure and single-threaded: every input carries the time it happened (ms, monotonic, 64-bit so it never wraps)
 * and every function returns whether the display state changed. No I/O -- power_core.c wraps it with a lock,
 * the link and the actuators. Host-tested, including the property test of DESIGN-sleep.md.
 *
 * Rules, in priority order (the first that applies picks the target state and the reason):
 *   1. a touch within touch_awake_s (wake_on_touch)            -> ON          "touch"
 *   2. USB bus suspended                                        -> OFF         "usb_suspend"
 *   3. host says suspending                                     -> OFF         "host_suspending"
 *   4. override "sleep"                                         -> OFF         "override"
 *   5. override "awake"                                         -> ON          "override"
 *   6. host says display_off / locked + on_lock "off"           -> OFF         "host_display_off" / "host_locked"
 *   7. inactivity timers from the last activity: ON, DIM after dim_after_s, OFF after off_after_s
 *      ("timer"; "host_idle" when an idle USER_STATE itself crossed a threshold, "host_lost" once the host's
 *      heartbeat is lost or lost contact ended an override); locked + on_lock "dim" caps ON at DIM ("host_locked");
 *      host active = activity "now". While no computer is linked (power_sm_link, docs/contracts/clock/ "Screen off
 *      without a computer", K3) the timers are power.unlinked_off_s's instead of the policy's: T - min(60, T / 2) and
 *      T, none for T = 0 (power_sm_unlinked_timers); they run from the last activity like the policy's, so a link that
 *      drops or comes up applies the other timers at once, and the monotonic rule below keeps a longer timer from
 *      brightening the display
 *   then: always_on_clock turns every OFF into AMBIENT except the hard ones (usb_suspend, host_suspending,
 *   override sleep); a static-watchdog latch turns ON into AMBIENT ("static_watchdog").
 * Monotonic: without new activity (touch, a host active state, override awake, boot, USB resume with no live
 * host) the display never gets brighter (OFF < AMBIENT < DIM < ON), so nothing but activity wakes it.
 * Activity = touch, USER_STATE active (continuous while it is the live host's latest word), override awake
 * (continuous while in force), boot, USB resume while no host is live.
 * Host liveness (the host's user state, D6): a USER_STATE within POWER_HEARTBEAT_MS; otherwise the device runs on
 * its local timers only. Other traffic does not refresh it; a HELLO drops it.
 *
 * Overrides and lost contact (docs/contracts/power/README.md, D1-D6):
 *   D1 every override has an origin: link (OVERRIDE on channel 6) or keyboard (the Settings page's rows);
 *   D2 contact = any valid frame from the host (power_sm_contact, and every frame-borne input: USER_STATE, a link
 *      OVERRIDE, HELLO); a link override ends once POWER_CONTACT_MS pass without contact -- at the last contact +
 *      POWER_CONTACT_MS, also when the next frame arrives later than that;
 *   D3 a HELLO ends every override, link and keyboard alike;
 *   D4 ending never brightens: an awake counts as activity until it ended, a sleep leaves the display as it is;
 *      after a D2 ending every timer transition says host_lost until the next USER_STATE or HELLO;
 *   D5 an override also ends at its for_s, by another override (any origin, "none" too), and a sleep by a touch;
 *      a keyboard override does not end by D2. A sleep (either origin) also ends the touch window, so pressing
 *      the keyboard's own Sleep now (a touch) does not keep the display on for touch_awake_s.
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "power_policy.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef enum { POWER_ON = 0, POWER_DIM = 1, POWER_OFF = 2, POWER_AMBIENT = 3 } power_state_t;

typedef enum {
    POWER_WHY_BOOT = 0,
    POWER_WHY_HOST_ACTIVE,
    POWER_WHY_HOST_IDLE,
    POWER_WHY_HOST_DISPLAY_OFF,
    POWER_WHY_HOST_LOCKED,
    POWER_WHY_HOST_SUSPENDING,
    POWER_WHY_TOUCH,
    POWER_WHY_TIMER,
    POWER_WHY_USB_SUSPEND,
    POWER_WHY_USB_RESUME,
    POWER_WHY_HOST_LOST,
    POWER_WHY_OVERRIDE,
    POWER_WHY_STATIC_WATCHDOG,
    POWER_WHY_COUNT,
} power_why_t;

typedef enum { POWER_USER_ACTIVE = 0, POWER_USER_IDLE, POWER_USER_DISPLAY_OFF, POWER_USER_LOCKED, POWER_USER_SUSPENDING } power_user_t;
typedef enum { POWER_OVR_NONE = 0, POWER_OVR_AWAKE, POWER_OVR_SLEEP } power_ovr_t;
typedef enum { POWER_HOST_NONE = 0, POWER_HOST_LIVE, POWER_HOST_LOST } power_host_t;
/** Who set an override (D1). */
typedef enum { POWER_ORIGIN_LINK = 0, POWER_ORIGIN_KEYBOARD } power_origin_t;
/** How the override of the last request ended (the keyboard's report re-sends one ended only by a HELLO). */
typedef enum { POWER_END_NONE = 0 /* in force */, POWER_END_OTHER, POWER_END_HELLO } power_ovr_end_t;

#define POWER_HEARTBEAT_MS 90000u        /* the host's user state counts this long after its USER_STATE (D6) */
#define POWER_UNLINKED_DEFAULT_S 1800u   /* power.unlinked_off_s's default (docs/contracts/clock/ C10, N5) */
#define POWER_CONTACT_MS 90000u          /* a link override ends after this long without any host frame (D2) */
#define POWER_HISTORY_LEN 32

const char *power_state_name(power_state_t s);   /* "on" "dim" "off" "ambient" */
const char *power_why_name(power_why_t w);       /* the contract's `why` texts */
/** Parse a USER_STATE text; false if unknown. */
bool power_user_parse(const char *s, size_t n, power_user_t *out);
const char *power_user_name(power_user_t u);
/** Brightness rank: OFF 0 < AMBIENT 1 < DIM 2 < ON 3. */
int power_state_rank(power_state_t s);

typedef struct {
    uint8_t state;     /* power_state_t */
    uint8_t why;       /* power_why_t */
    uint64_t t_ms;
} power_event_t;

typedef struct {
    power_policy_t policy;

    /* output */
    power_state_t state;
    power_why_t why;
    uint64_t since_ms;

    /* inputs */
    power_host_t host;
    power_user_t user;
    uint64_t user_rx_ms;        /* last USER_STATE */
    uint64_t host_input_ms;     /* the host's last user input (active: receipt; idle: receipt - idle_s) */
    bool user_stale;            /* USB suspended since the last USER_STATE: wait for a fresh one */
    bool has_touch;
    uint64_t touch_ms;
    uint64_t activity_ms;       /* newest discrete activity (boot, touch, USB resume, end of override awake) */
    uint32_t activity_gen;      /* bumped on every activity; brightening needs a new one since the transition */
    uint32_t state_gen;
    bool usb_suspended;
    power_ovr_t ovr;            /* the override in force */
    uint8_t ovr_origin;         /* power_origin_t of ovr (meaningful while ovr != NONE) */
    bool ovr_timed;
    uint64_t ovr_until_ms;
    uint32_t ovr_seq;           /* bumped by every override request, any origin and mode ("none" too) */
    uint8_t ovr_req;            /* power_ovr_t the request ovr_seq asked for */
    uint8_t ovr_end;            /* power_ovr_end_t: how that request's override ended (NONE while in force) */
    bool has_contact;
    uint64_t contact_ms;        /* last valid frame from the host (D2) */
    bool lost_why;              /* timer transitions say host_lost: the user state lapsed or D2 ended an override,
                                   and no USER_STATE or HELLO since (D4) */
    bool wd_latched;            /* static watchdog fired; cleared by touch, fresh host active, override awake */
    bool unlinked;              /* no computer linked (K3): power.unlinked_off_s's timers instead of the policy's */
    uint32_t unlinked_off_s;    /* power.unlinked_off_s (0: no timer while unlinked) */

    /* history ring: last POWER_HISTORY_LEN transitions */
    power_event_t hist[POWER_HISTORY_LEN];
    uint8_t hist_head;          /* next slot */
    uint8_t hist_n;
} power_sm_t;

/** Boot: ON "boot" at now (recorded in the history), local mode. The policy's timers apply until power_sm_link says no
 *  computer is linked (unlinked_off_s POWER_UNLINKED_DEFAULT_S). */
void power_sm_init(power_sm_t *s, const power_policy_t *policy, uint64_t now);

/* Inputs: each returns true if the display state changed (then read s->state / why / since_ms). */
bool power_sm_user_state(power_sm_t *s, power_user_t u, uint32_t idle_s, uint64_t now);
bool power_sm_touch(power_sm_t *s, uint64_t now);
bool power_sm_usb(power_sm_t *s, bool suspended, uint64_t now);
/** OVERRIDE from the link (origin link; the frame is contact). for_ms 0 = until cancelled ("none"). */
bool power_sm_override(power_sm_t *s, power_ovr_t mode, uint64_t for_ms, uint64_t now);
/** An override from either origin (keyboard: the Settings page's rows, no contact). for_ms 0 = until cancelled. */
bool power_sm_override_from(power_sm_t *s, power_ovr_t mode, uint64_t for_ms, power_origin_t origin, uint64_t now);
/** The static-content watchdog fired (only acts while ON). */
bool power_sm_static(power_sm_t *s, uint64_t now);
/** A new host session (HELLO, a frame): every override ends (D3) and the previous host's word no longer counts;
 *  local timers until a USER_STATE. */
bool power_sm_hello(power_sm_t *s, uint64_t now);
bool power_sm_set_policy(power_sm_t *s, const power_policy_t *p, uint64_t now);
/** Start-up is over (the start-up screen gives way to Home, components/boot): activity, so the inactivity timers run
 *  from now. The start-up screen counts as activity while it shows -- however long a start-up takes, the display
 *  never dims before Home has been on screen for dim_after_s. */
bool power_sm_started(power_sm_t *s, uint64_t now);
/**
 * Contact (D2): a valid frame from the host arrived at `at` (any channel). An older time than the last contact is
 * ignored. If it came POWER_CONTACT_MS or more after the previous one, a link override in force ended before it (at
 * the previous contact + POWER_CONTACT_MS). Changes no display state by itself: that happens at the next input or
 * tick. USER_STATE, a link OVERRIDE and HELLO count as contact on their own.
 */
void power_sm_contact(power_sm_t *s, uint64_t at);
/** Timers (inactivity, touch window, override expiry, heartbeat loss, lost contact). */
bool power_sm_tick(power_sm_t *s, uint64_t now);
/** Whether a computer is linked (appstate_linked): its policy's inactivity timers, or power.unlinked_off_s's (K3). */
bool power_sm_link(power_sm_t *s, bool linked, uint64_t now);
/** power.unlinked_off_s: the inactivity timers while no computer is linked (0 = none). */
bool power_sm_set_unlinked_off(power_sm_t *s, uint32_t off_s, uint64_t now);
/** The timers of power.unlinked_off_s = t, in s: DIM at t - min(60, t / 2), OFF at t; both 0 (none) for t = 0
 *  (docs/contracts/clock/fixtures/unlinked_cases.json "accepted"). */
void power_sm_unlinked_timers(uint32_t t, uint32_t *dim_s, uint32_t *off_s);
/** The inactivity timers in force, in s (0 = none: T = 0 while not linked). */
void power_sm_timers(const power_sm_t *s, uint32_t *dim_s, uint32_t *off_s);

/** Would a touch now be swallowed as a wake-up (the display is not ON)? And does it wake at all? */
bool power_sm_touch_wakes(const power_sm_t *s);

/** History, newest first: i = 0 .. hist_n-1. */
const power_event_t *power_sm_history(const power_sm_t *s, unsigned i);

/** Milliseconds since the last activity as the timers see it (diagnostics). */
uint64_t power_sm_idle_ms(const power_sm_t *s, uint64_t now);

#ifdef __cplusplus
}
#endif
