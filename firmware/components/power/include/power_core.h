/*
 * The power feature's single instance: the state machine (power_sm.h) behind a lock, fed by the channel handler
 * (link task), the touch hook (LVGL task), the static watchdog (LVGL task), the USB transport (TinyUSB task) and the
 * keyboard's Settings rows (LVGL task), with its side effects and the seams it reads behind an injectable platform
 * (power_esp.c on the device, fakes in the host tests). Portable C.
 *
 * Contact (docs/contracts/power/README.md D2): every tick reads the platform's contact age (appstate_rx_age_ms on
 * the device: ms since the last valid frame from the host) and hands it to the state machine.
 *
 * Keyboard overrides (README "Keyboard overrides", "Follow-up lanes" item 3): Sleep now / Keep awake on the keyboard
 * set an override of origin keyboard at once and report the request to the computer (settings-device key
 * power.override, through the platform's sd_changed). The report's value is the last keyboard request -- mode and,
 * for awake, the seconds left until the end chosen on the keyboard -- for as long as that request has not ended for
 * a reason other than a HELLO (power_core_keyboard_encode); a request made with no computer attached is never
 * reported. A refusal (REJECTED) ends the keyboard override if it is still the keyboard's and shows the toast.
 *
 * Brightness (docs/contracts/gaps1/ "Row 6"): POLICY_SET may carry the user's backlight level `brightness`, applied
 * through the platform exactly as control SET `brightness` (set_brightness: the backlight through the arbiter, the
 * settings NVS key -- not the policy blob), unless a keyboard report of `brightness` is pending (sd_pending): then the
 * rest of the policy applies and the level on the screen stays the person's; the report's answer settles it.
 * POLICY_GET reports the level in force. REFRESH ("Row 9") starts one refresh pass through the platform while the
 * display is ON and none runs.
 *
 * Without a computer (docs/contracts/clock/ "Screen off without a computer"): every tick reads whether a computer is
 * linked (the platform's `linked`, appstate_linked) and hands it to the state machine, whose inactivity timers are
 * then power.unlinked_off_s's (power_unlinked.h) instead of the policy's. The value is the keyboard's own (K2): set by
 * control SET or the Screen off page, stored through the platform (save_unlinked_off), reported when picked on the
 * keyboard with a computer attached (sd_changed "power.unlinked_off_s").
 *
 * Nothing slow runs under the lock (the LVGL task's touch hook takes it): on_policy (which may write NVS), the
 * brightness and the DISPLAY EVTs on_transition queues (sent by the platform's `unlocked` hook on the link task) all
 * happen after it is released.
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "m80_cbor.h"
#include "power_sm.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    uint64_t (*now_ms)(void);                       /* monotonic ms */
    void (*lock)(void);                             /* optional */
    void (*unlock)(void);
    /** A transition happened (lock held): queue the DISPLAY EVT, drive the actuators. Must not block (no I/O). */
    void (*on_transition)(const power_sm_t *sm);
    /** The policy in force (persist: it changed): persist it, hand it to the protection layers. Called without the
     *  lock, on the task that set it (POLICY_SET: the link task; boot). */
    void (*on_policy)(const power_policy_t *p, bool persist);
    /** Optional: an input released the lock -- the platform may now do what on_transition queued (the device sends
     *  the DISPLAY EVTs when this runs on the link task). Not called from the HELLO hook (no frames there). */
    void (*unlocked)(void);
    /** Optional: ms since the last valid frame from the host, UINT32_MAX before any (appstate_rx_age_ms). Read on
     *  every tick, lock held. NULL = no contact source (only the frames the core sees itself count). */
    uint32_t (*contact_age_ms)(void);
    /** Optional: the person changed `key` on the keyboard (sd_changed): true = it will be reported. Called without
     *  the lock (the report's encode takes it). NULL = never attached. */
    bool (*sd_changed)(const char *key);
    /** Optional: the failure toast over any page (sd_toast(SD_TOAST_FAILED, text)). Called without the lock. */
    void (*toast_failed)(const char *text);
    /** Optional: a keyboard report of `key` is waiting for its answer (sd_pending). Called without the lock. NULL =
     *  never pending. */
    bool (*sd_pending)(const char *key);
    /** Optional: the user's backlight level in force, 0-100 (the settings key `brightness`; POLICY_GET reports it).
     *  NULL = not reported. Called without the lock. */
    uint8_t (*brightness)(void);
    /** Optional: set the user's level exactly as control SET `brightness` does; false if it could not be stored.
     *  Called without the lock. NULL = POLICY_SET's brightness is checked and ignored. */
    bool (*set_brightness)(uint8_t level);
    /** Optional: a computer is linked (appstate_linked: a HELLO and a frame within 15 s). Read every tick, lock held.
     *  NULL = always (only the policy's timers, as before docs/contracts/clock/). */
    bool (*linked)(void);
    /** Optional: power.unlinked_off_s changed: store it (NVS). Called without the lock. */
    void (*save_unlinked_off)(uint32_t s);
    /** Optional: start one refresh pass ("clear ghosting", the Settings row's); returns at once. */
    void (*refresh_start)(void);
    /** Optional: a refresh pass is requested or running. */
    bool (*refresh_busy)(void);
} power_platform_t;

/** NULL restores the default (time 0, no lock, no side effects). */
void power_core_set_platform(const power_platform_t *p);

/** Boot: ON "boot" with this policy (persisted or default). */
void power_core_init(const power_policy_t *policy);

void power_core_user_state(power_user_t u, uint32_t idle_s);
/**
 * Policy map from POLICY_SET, with its optional `brightness` (checked after every other key). 0 = applied;
 * M80_ERR_BAD_PAYLOAD with *err_msg naming the first bad key (nothing changes then); M80_ERR_INTERNAL ("brightness")
 * if the level could not be stored (nothing else changes then either). A level that arrives while a keyboard report of
 * `brightness` is pending is held back (power_core_brightness_held counts them); the rest applies.
 */
int power_core_set_policy_cbor(m80_cbor_item_t body, const char **err_msg);
void power_core_get_policy(power_policy_t *out);
/** POLICY_GET: the policy in force and the user's level (the platform's; left out without one). */
void power_core_policy_write(m80_cbor_writer_t *w);
/** POLICY_SET levels held back because a keyboard report of `brightness` was pending (since boot). */
uint32_t power_core_brightness_held(void);
/**
 * REFRESH (gaps1 "Row 9"): start one refresh pass and return 0 at once; M80_ERR_BUSY with *err_msg "display not on"
 * unless the display is ON, or "busy" while a pass is requested or running (nothing is started then).
 */
int power_core_refresh(const char **err_msg);
void power_core_override(power_ovr_t mode, uint32_t for_s);
/**
 * A touch-down (finger landed). Returns true if this press must be swallowed (not delivered to the UI): the
 * display was not ON, so the press only wakes it (or, with wake_on_touch off and the display dark, is ignored).
 */
bool power_core_touch_down(void);
/** A press that is being delivered continues (keeps the activity timer fresh during long presses / drags). */
void power_core_touch_hold(void);
void power_core_usb(bool suspended);
void power_core_static(void);
/** HELLO (new host session, from the M80_ON_HELLO hook): applies at once (README D3, D6); the platform hears of a
 *  resulting transition at the next tick (no frames may be sent from a HELLO hook). */
void power_core_hello(void);
void power_core_tick(void);
/** Start-up is over (power.c, the last M80_PHASE_LINK hook before the link task and the cut to Home): the inactivity
 *  timers run from now, not from power's boot hook (power_sm_started). */
void power_core_started(void);

power_state_t power_core_state(void);
/** The override in force and its origin (*origin may be NULL). */
power_ovr_t power_core_ovr(power_origin_t *origin);
/** Consistent copy of everything (diagnostics, HISTORY). */
void power_core_snapshot(power_sm_t *out);

/* ---- keyboard overrides (settings-device key power.override) ---- */
#define POWER_KB_KEY "power.override"
#define POWER_KB_MAX_FOR_S (30u * 86400) /* as OVERRIDE (channel.md: 1-2592000) */
/** Sleep now (SLEEP), Keep awake (AWAKE for for_s, 0 = until cancelled), Keep awake off (NONE: ends the override in
 *  force, whatever its origin). Origin keyboard, reported when a computer is attached. Any task but the link task's
 *  report callbacks. */
void power_core_keyboard_override(power_ovr_t mode, uint32_t for_s);
/** The report's value (one CBOR item: {"mode", "for_s"?}); false = nothing to report any more. */
bool power_core_keyboard_encode(m80_cbor_writer_t *w);
/** The computer refused the report: end the keyboard override if it is still the keyboard's, show
 *  "Keep awake failed: <reason>" / "Sleep now failed: <reason>". */
void power_core_keyboard_rejected(const char *reason);

/* ---- power.unlinked_off_s (docs/contracts/clock/ "Screen off without a computer"; power_unlinked.h) ---- */
/** Boot: the stored value (power_unlinked_valid), not saved again. */
void power_core_restore_unlinked_off(uint32_t s);
/** Set it: false for an invalid value (nothing changes); saved through the platform when it changed; the timers use it
 *  at once. Any task. */
bool power_core_set_unlinked_off(uint32_t s);
uint32_t power_core_unlinked_off(void);
/** Picked on the keyboard (the Screen off page, LVGL task): set it, and report it when a computer is attached
 *  (sd_changed; with none it stays on the keyboard and is never reported). */
void power_core_keyboard_unlinked_off(uint32_t s);

/* ---- payloads (channel.md) ---- */
/** DISPLAY EVT payload {"state", "why", "t_ms"}. */
void power_display_write(m80_cbor_writer_t *w, power_state_t st, power_why_t why, uint64_t t_ms);
/** HISTORY reply {"events": [...]} newest first; at most max_events entries. */
void power_history_write(m80_cbor_writer_t *w, const power_sm_t *sm, unsigned max_events);

enum { POWER_M_USER_STATE = 1, POWER_M_POLICY_SET = 2, POWER_M_POLICY_GET = 3, POWER_M_DISPLAY = 4,
       POWER_M_OVERRIDE = 5, POWER_M_HISTORY = 6, POWER_M_REFRESH = 7 };
#define POWER_REFRESH_NOT_ON "display not on"
#define POWER_REFRESH_BUSY "busy"
#define POWER_CHAN 6

#ifdef __cplusplus
}
#endif
