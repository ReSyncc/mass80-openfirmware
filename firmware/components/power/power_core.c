/* The power feature's instance: state machine + lock + platform (power_core.h). Portable C. */
#include "power_core.h"
#include <stdio.h>
#include <string.h>
#include "m80_frame.h"
#include "power_unlinked.h"

static uint64_t default_now(void) { return 0; }
static const power_platform_t DEFAULT_PLATFORM = { .now_ms = default_now };
static const power_platform_t *P = &DEFAULT_PLATFORM;

static power_sm_t S;
static bool s_inited;
static bool s_notify_pending; /* a HELLO changed the display state: tell the platform at the next tick */
static uint32_t s_held;       /* POLICY_SET levels held back for a pending keyboard report (diagnostics) */

/* The last keyboard request (power_core_keyboard_override), for its report (power.override). */
static struct {
    bool valid;                 /* one was made since boot */
    bool reportable;            /* a computer was attached when it was made (sd_changed true) */
    uint32_t gen;               /* bumped per request: pairs sd_changed's answer with its request */
    uint32_t seq;               /* the state machine's ovr_seq of the request */
    power_ovr_t mode;
    bool timed;
    uint64_t end_ms;            /* awake: the end chosen on the keyboard */
} s_kb;

void power_core_set_platform(const power_platform_t *p) { P = p ? p : &DEFAULT_PLATFORM; }

static void lock(void) { if (P->lock) P->lock(); }
static void unlock(void) { if (P->unlock) P->unlock(); }
static uint64_t now(void) { return P->now_ms ? P->now_ms() : 0; }
/* after an input let go of the lock: the platform sends what on_transition queued (on the link task) */
static void unlocked(void) { if (P->unlocked) P->unlocked(); }

/* Tell the platform about the display state (lock held): after a transition, or one a HELLO left pending. */
static void notify_locked(bool changed)
{
    if (!changed && !s_notify_pending) return;
    s_notify_pending = false;
    if (P->on_transition) P->on_transition(&S);
}

/* Run an input under the lock; tell the platform if the display state changed. */
#define WITH_SM(expr)                                                                                              \
    do {                                                                                                           \
        lock();                                                                                                    \
        if (!s_inited) init_locked(NULL);                                                                          \
        notify_locked(expr);                                                                                       \
        unlock();                                                                                                  \
        unlocked();                                                                                                \
    } while (0)

static void init_locked(const power_policy_t *policy)
{
    power_policy_t def;
    if (!policy) {
        power_policy_default(&def);
        policy = &def;
    }
    power_sm_init(&S, policy, now());
    s_inited = true;
    s_notify_pending = false;
    memset(&s_kb, 0, sizeof s_kb);
}

void power_core_init(const power_policy_t *policy)
{
    lock();
    init_locked(policy);
    const power_policy_t in_force = S.policy;
    if (P->on_transition) P->on_transition(&S); /* boot: the actuators start from ON (no DISPLAY EVT is sent) */
    unlock();
    if (P->on_policy) P->on_policy(&in_force, false);
}

void power_core_user_state(power_user_t u, uint32_t idle_s) { WITH_SM(power_sm_user_state(&S, u, idle_s, now())); }

int power_core_set_policy_cbor(m80_cbor_item_t body, const char **err_msg)
{
    /* asked before taking the lock: the report's encode runs under settings-device's lock and takes ours */
    const bool held = P->sd_pending && P->sd_pending(POWER_BRIGHTNESS_KEY);
    lock();
    if (!s_inited) init_locked(NULL);
    power_policy_t p = S.policy;
    const char *bad = NULL;
    bool have_level = false;
    uint8_t level = 0;
    /* every key is checked before anything applies; brightness after every other key (gaps1 "Row 6") */
    bool ok = power_policy_apply_cbor(&p, body, &bad);
    if (ok && !power_policy_brightness_cbor(body, &have_level, &level)) {
        ok = false;
        bad = POWER_BRIGHTNESS_KEY;
    }
    if (ok && have_level && held) s_held++;
    unlock();
    if (!ok) {
        *err_msg = bad;
        return M80_ERR_BAD_PAYLOAD;
    }
    /* the level first (outside the lock: it writes NVS); the person's value stays while their report is pending */
    if (have_level && !held && P->set_brightness && !P->set_brightness(level)) {
        *err_msg = POWER_BRIGHTNESS_KEY;
        return M80_ERR_INTERNAL; /* as control SET brightness answers when it cannot store; the policy is untouched */
    }
    lock();
    const bool changed = memcmp(&p, &S.policy, sizeof p) != 0;
    notify_locked(power_sm_set_policy(&S, &p, now()));
    const power_policy_t in_force = S.policy;
    unlock();
    if (P->on_policy) P->on_policy(&in_force, changed); /* (NVS when it changed: never under the lock) */
    unlocked();
    return 0;
}

uint32_t power_core_brightness_held(void)
{
    lock();
    const uint32_t n = s_held;
    unlock();
    return n;
}

void power_core_policy_write(m80_cbor_writer_t *w)
{
    power_policy_t p;
    power_core_get_policy(&p);
    power_policy_write_cbor(&p, P->brightness ? (int)P->brightness() : -1, w);
}

int power_core_refresh(const char **err_msg)
{
    lock();
    if (!s_inited) init_locked(NULL);
    const power_state_t st = S.state;
    unlock();
    if (st != POWER_ON) { /* a pass behind a dark or dimmed screen would do nothing anyone sees (gaps1 "Row 9") */
        *err_msg = POWER_REFRESH_NOT_ON;
        return M80_ERR_BUSY;
    }
    if (P->refresh_busy && P->refresh_busy()) {
        *err_msg = POWER_REFRESH_BUSY;
        return M80_ERR_BUSY;
    }
    if (P->refresh_start) P->refresh_start();
    return 0;
}

void power_core_get_policy(power_policy_t *out)
{
    lock();
    if (!s_inited) init_locked(NULL);
    *out = S.policy;
    unlock();
}

void power_core_override(power_ovr_t mode, uint32_t for_s)
{
    WITH_SM(power_sm_override(&S, mode, (uint64_t)for_s * 1000, now()));
}

bool power_core_touch_down(void)
{
    bool swallow;
    lock();
    if (!s_inited) init_locked(NULL);
    swallow = power_sm_touch_wakes(&S);
    notify_locked(power_sm_touch(&S, now()));
    unlock();
    unlocked(); /* (the LVGL task: the DISPLAY EVT goes out from the link task, never from here) */
    return swallow;
}

void power_core_touch_hold(void)
{
    lock();
    if (s_inited && S.state == POWER_ON) notify_locked(power_sm_touch(&S, now()));
    unlock();
    unlocked();
}

void power_core_usb(bool suspended) { WITH_SM(power_sm_usb(&S, suspended, now())); }
void power_core_static(void) { WITH_SM(power_sm_static(&S, now())); }

void power_core_hello(void)
{
    lock();
    if (!s_inited) init_locked(NULL);
    /* The HELLO applies at once (D3: overrides end, the previous host's word is dropped), so a USER_STATE or an
     * OVERRIDE the new host sends right after the handshake (m80d re-sends a running awake, S1) is kept; only the
     * platform (DISPLAY EVT, actuators) hears of a transition at the next tick: no frame from a HELLO hook. */
    if (power_sm_hello(&S, now())) s_notify_pending = true;
    unlock();
}

void power_core_started(void) { WITH_SM(power_sm_started(&S, now())); }

void power_core_tick(void)
{
    lock();
    if (!s_inited) init_locked(NULL);
    const uint64_t t = now();
    bool changed = false;
    if (P->contact_age_ms) { /* D2: contact is any valid frame from the host, whichever task saw it */
        const uint32_t age = P->contact_age_ms();
        if (age != UINT32_MAX) power_sm_contact(&S, age <= t ? t - age : 0);
    }
    /* K3: the linked computer's policy, else power.unlinked_off_s -- from the last activity, at this tick */
    if (P->linked) changed |= power_sm_link(&S, P->linked(), t);
    changed |= power_sm_tick(&S, t);
    notify_locked(changed);
    unlock();
    unlocked();
}

power_state_t power_core_state(void)
{
    lock();
    power_state_t st = s_inited ? S.state : POWER_ON;
    unlock();
    return st;
}

power_ovr_t power_core_ovr(power_origin_t *origin)
{
    lock();
    const power_ovr_t o = s_inited ? S.ovr : POWER_OVR_NONE;
    if (origin) *origin = s_inited ? (power_origin_t)S.ovr_origin : POWER_ORIGIN_LINK;
    unlock();
    return o;
}

void power_core_snapshot(power_sm_t *out)
{
    lock();
    if (!s_inited) init_locked(NULL);
    *out = S;
    unlock();
}

/* ------------------------------------------------------------------------------------------------ keyboard */
void power_core_keyboard_override(power_ovr_t mode, uint32_t for_s)
{
    if ((unsigned)mode > POWER_OVR_SLEEP) return;
    if (mode != POWER_OVR_AWAKE) for_s = 0;
    if (for_s > POWER_KB_MAX_FOR_S) for_s = POWER_KB_MAX_FOR_S;
    lock();
    if (!s_inited) init_locked(NULL);
    const uint64_t t = now();
    const bool changed = power_sm_override_from(&S, mode, (uint64_t)for_s * 1000, POWER_ORIGIN_KEYBOARD, t);
    const uint32_t gen = ++s_kb.gen;
    s_kb.valid = true;
    s_kb.reportable = true; /* until sd_changed says no computer is attached */
    s_kb.seq = S.ovr_seq;
    s_kb.mode = mode;
    s_kb.timed = for_s > 0;
    s_kb.end_ms = t + (uint64_t)for_s * 1000;
    notify_locked(changed);
    unlock();
    unlocked();
    /* outside the lock: the report's encode (link task) takes it, possibly under settings-device's own lock */
    if (!(P->sd_changed && P->sd_changed(POWER_KB_KEY))) {
        lock();
        if (s_kb.gen == gen) s_kb.reportable = false; /* no computer: the keyboard's own, never reported later */
        unlock();
    }
}

bool power_core_keyboard_encode(m80_cbor_writer_t *w)
{
    lock();
    if (!s_inited) init_locked(NULL);
    const uint64_t t = now();
    /* the request is the last override request (nothing replaced it) and has not ended for a reason other than a
     * HELLO: an override ended only by a HELLO is still reported, so the same computer re-applies it (D3) */
    bool alive = s_kb.valid && s_kb.reportable && S.ovr_seq == s_kb.seq;
    if (alive && s_kb.mode != POWER_OVR_NONE) alive = S.ovr != POWER_OVR_NONE || S.ovr_end == POWER_END_HELLO;
    uint64_t left_s = 0;
    if (alive && s_kb.mode == POWER_OVR_AWAKE && s_kb.timed) {
        if (t >= s_kb.end_ms) alive = false;                 /* its end passed */
        else left_s = (s_kb.end_ms - t + 999) / 1000;        /* rounded up: never 0 ("until cancelled") */
    }
    const power_ovr_t mode = s_kb.mode;
    const bool timed = s_kb.timed;
    unlock();
    if (!alive) return false;
    static const char *const MODE[] = { "none", "awake", "sleep" };
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "mode", MODE[mode]);
    if (mode == POWER_OVR_AWAKE && timed) m80_cbor_kv_uint(w, "for_s", left_s);
    m80_cbor_map_end(w);
    return true;
}

void power_core_keyboard_rejected(const char *reason)
{
    lock();
    if (!s_inited) init_locked(NULL);
    const bool valid = s_kb.valid;
    const power_ovr_t mode = s_kb.mode;
    if (valid && S.ovr != POWER_OVR_NONE && S.ovr_origin == POWER_ORIGIN_KEYBOARD && S.ovr_seq == s_kb.seq) {
        /* still the keyboard's: it ends (never brightening, D4) */
        notify_locked(power_sm_override_from(&S, POWER_OVR_NONE, 0, POWER_ORIGIN_KEYBOARD, now()));
    }
    unlock();
    unlocked();
    if (!valid) return;
    char text[96];
    snprintf(text, sizeof text, "%s failed: %s", mode == POWER_OVR_SLEEP ? "Sleep now" : "Keep awake",
             reason ? reason : "");
    if (P->toast_failed) P->toast_failed(text);
}

/* ------------------------------------------------------------------------------------------------ unlinked */
void power_core_restore_unlinked_off(uint32_t s)
{
    if (!power_unlinked_valid(s)) s = POWER_UNLINKED_DEFAULT_S;
    WITH_SM(power_sm_set_unlinked_off(&S, s, now()));
}

bool power_core_set_unlinked_off(uint32_t s)
{
    if (!power_unlinked_valid(s)) return false;
    lock();
    if (!s_inited) init_locked(NULL);
    const bool changed = S.unlinked_off_s != s;
    notify_locked(power_sm_set_unlinked_off(&S, s, now()));
    unlock();
    if (changed && P->save_unlinked_off) P->save_unlinked_off(s); /* (NVS: never under the lock) */
    unlocked();
    return true;
}

uint32_t power_core_unlinked_off(void)
{
    lock();
    const uint32_t s = s_inited ? S.unlinked_off_s : POWER_UNLINKED_DEFAULT_S;
    unlock();
    return s;
}

void power_core_keyboard_unlinked_off(uint32_t s)
{
    if (!power_core_set_unlinked_off(s)) return;
    /* keyboard-wide (K2): reported to an attached computer, which only acknowledges; with none it is stored only */
    if (P->sd_changed) P->sd_changed(POWER_UNLINKED_KEY);
}

/* ------------------------------------------------------------------------------------------------ payloads */
void power_display_write(m80_cbor_writer_t *w, power_state_t st, power_why_t why, uint64_t t_ms)
{
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "state", power_state_name(st));
    m80_cbor_kv_text(w, "why", power_why_name(why));
    m80_cbor_kv_uint(w, "t_ms", t_ms);
    m80_cbor_map_end(w);
}

void power_history_write(m80_cbor_writer_t *w, const power_sm_t *sm, unsigned max_events)
{
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "events");
    m80_cbor_array_begin(w);
    for (unsigned i = 0; i < max_events; i++) {
        const power_event_t *e = power_sm_history(sm, i);
        if (!e) break;
        power_display_write(w, (power_state_t)e->state, (power_why_t)e->why, e->t_ms);
    }
    m80_cbor_array_end(w);
    m80_cbor_map_end(w);
}
