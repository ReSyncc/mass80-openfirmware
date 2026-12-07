/* Display power state machine (power_sm.h). Portable, single-threaded, pure function of its inputs. */
#include "power_sm.h"
#include <string.h>

static const char *const STATE_NAMES[] = { "on", "dim", "off", "ambient" };
static const char *const WHY_NAMES[POWER_WHY_COUNT] = {
    "boot", "host_active", "host_idle", "host_display_off", "host_locked", "host_suspending", "touch", "timer",
    "usb_suspend", "usb_resume", "host_lost", "override", "static_watchdog",
};
static const char *const USER_NAMES[] = { "active", "idle", "display_off", "locked", "suspending" };

const char *power_state_name(power_state_t s) { return (unsigned)s < 4 ? STATE_NAMES[s] : "?"; }
const char *power_why_name(power_why_t w) { return (unsigned)w < POWER_WHY_COUNT ? WHY_NAMES[w] : "?"; }
const char *power_user_name(power_user_t u) { return (unsigned)u < 5 ? USER_NAMES[u] : "?"; }

bool power_user_parse(const char *s, size_t n, power_user_t *out)
{
    for (unsigned i = 0; i < 5; i++) {
        if (strlen(USER_NAMES[i]) == n && memcmp(USER_NAMES[i], s, n) == 0) {
            *out = (power_user_t)i;
            return true;
        }
    }
    return false;
}

int power_state_rank(power_state_t s)
{
    switch (s) {
    case POWER_ON: return 3;
    case POWER_DIM: return 2;
    case POWER_AMBIENT: return 1;
    default: return 0;
    }
}

/* ------------------------------------------------------------------------------------------------ internals */
#define NO_CAUSE (-1)

static void record(power_sm_t *s, power_state_t st, power_why_t why, uint64_t now)
{
    s->hist[s->hist_head] = (power_event_t){ .state = (uint8_t)st, .why = (uint8_t)why, .t_ms = now };
    s->hist_head = (uint8_t)((s->hist_head + 1) % POWER_HISTORY_LEN);
    if (s->hist_n < POWER_HISTORY_LEN) s->hist_n++;
}

static void transition(power_sm_t *s, power_state_t st, power_why_t why, uint64_t now)
{
    s->state = st;
    s->why = why;
    s->since_ms = now;
    s->state_gen = s->activity_gen;
    record(s, st, why, now);
}

static void activity(power_sm_t *s, uint64_t now)
{
    s->activity_gen++;
    if (now > s->activity_ms) s->activity_ms = now;
}

static bool host_active_now(const power_sm_t *s)
{
    return s->host == POWER_HOST_LIVE && s->user == POWER_USER_ACTIVE && !s->user_stale;
}

/* Activity that lasts as long as its condition holds (the host's live "active", an awake override). */
static bool continuous_activity(const power_sm_t *s) { return host_active_now(s) || s->ovr == POWER_OVR_AWAKE; }

static uint64_t last_activity(const power_sm_t *s, uint64_t now)
{
    if (continuous_activity(s)) return now;
    return s->host_input_ms > s->activity_ms ? s->host_input_ms : s->activity_ms;
}

uint64_t power_sm_idle_ms(const power_sm_t *s, uint64_t now)
{
    uint64_t a = last_activity(s, now);
    return now > a ? now - a : 0;
}

/* The override in force ends at `at` (D4): an awake counts as activity until then; a sleep leaves the display as it
 * is (the monotonic rule keeps it from brightening). */
static void end_override(power_sm_t *s, uint64_t at, power_ovr_end_t how)
{
    if (s->ovr == POWER_OVR_NONE) return;
    if (s->ovr == POWER_OVR_AWAKE && at > s->activity_ms) s->activity_ms = at;
    s->ovr = POWER_OVR_NONE;
    s->ovr_end = (uint8_t)how;
}

/* Overrides due by time `t`, the earlier end first: the timed end (for_s) and, for a link override, lost contact
 * (D2: POWER_CONTACT_MS after the last contact). A D2 ending makes later timer transitions say host_lost. */
static void lapse_override(power_sm_t *s, uint64_t t, int *cause)
{
    if (s->ovr == POWER_OVR_NONE) return;
    const uint64_t t_end = s->ovr_timed ? s->ovr_until_ms : UINT64_MAX;
    const uint64_t t_lost = s->ovr_origin == POWER_ORIGIN_LINK && s->has_contact ? s->contact_ms + POWER_CONTACT_MS
                                                                                  : UINT64_MAX;
    if (t_end <= t && t_end <= t_lost) {
        end_override(s, t_end, POWER_END_OTHER);
        if (*cause == NO_CAUSE) *cause = POWER_WHY_OVERRIDE;
    } else if (t_lost <= t) {
        end_override(s, t_lost, POWER_END_OTHER);
        s->lost_why = true;
        if (*cause == NO_CAUSE) *cause = POWER_WHY_HOST_LOST;
    }
}

/* Expire overrides and the host heartbeat; a timeout becomes the cause if there is none yet. */
static void update_timers(power_sm_t *s, uint64_t now, int *cause)
{
    lapse_override(s, now, cause);
    if (s->host == POWER_HOST_LIVE && now - s->user_rx_ms >= POWER_HEARTBEAT_MS) {
        s->host = POWER_HOST_LOST;
        s->lost_why = true;
        if (*cause == NO_CAUSE) *cause = POWER_WHY_HOST_LOST;
    }
}

void power_sm_unlinked_timers(uint32_t t, uint32_t *dim_s, uint32_t *off_s)
{
    const uint32_t lead = t / 2 < 60 ? t / 2 : 60;
    *dim_s = t ? t - lead : 0;
    *off_s = t;
}

void power_sm_timers(const power_sm_t *s, uint32_t *dim_s, uint32_t *off_s)
{
    if (s->unlinked) {
        power_sm_unlinked_timers(s->unlinked_off_s, dim_s, off_s);
    } else {
        *dim_s = s->policy.dim_after_s;
        *off_s = s->policy.off_after_s;
    }
}

static void target(const power_sm_t *s, uint64_t now, int cause, power_state_t *out, power_why_t *why_out)
{
    const power_policy_t *p = &s->policy;
    const bool live = s->host == POWER_HOST_LIVE;
    power_state_t st;
    power_why_t why;
    bool hard = false; /* OFF that always_on_clock does not turn into AMBIENT */

    if (p->wake_on_touch && s->has_touch && now - s->touch_ms < (uint64_t)p->touch_awake_s * 1000) {
        *out = POWER_ON;
        *why_out = POWER_WHY_TOUCH;
        return;
    }
    if (s->usb_suspended) {
        st = POWER_OFF, why = POWER_WHY_USB_SUSPEND, hard = true;
    } else if (live && s->user == POWER_USER_SUSPENDING) {
        st = POWER_OFF, why = POWER_WHY_HOST_SUSPENDING, hard = true;
    } else if (s->ovr == POWER_OVR_SLEEP) {
        st = POWER_OFF, why = POWER_WHY_OVERRIDE, hard = true;
    } else if (s->ovr == POWER_OVR_AWAKE) {
        st = POWER_ON, why = POWER_WHY_OVERRIDE;
    } else if (live && s->user == POWER_USER_DISPLAY_OFF) {
        st = POWER_OFF, why = POWER_WHY_HOST_DISPLAY_OFF;
    } else if (live && s->user == POWER_USER_LOCKED && p->on_lock == POWER_LOCK_OFF) {
        st = POWER_OFF, why = POWER_WHY_HOST_LOCKED;
    } else {
        const uint64_t idle = power_sm_idle_ms(s, now);
        uint32_t dim_s, off_s;
        power_sm_timers(s, &dim_s, &off_s); /* the computer's policy, or power.unlinked_off_s's without one (K3) */
        if (off_s && idle >= (uint64_t)off_s * 1000) st = POWER_OFF;
        else if (dim_s && idle >= (uint64_t)dim_s * 1000) st = POWER_DIM;
        else st = POWER_ON;
        why = cause != NO_CAUSE ? (power_why_t)cause : s->lost_why ? POWER_WHY_HOST_LOST : POWER_WHY_TIMER;
        if (st == POWER_ON && live && s->user == POWER_USER_LOCKED && p->on_lock == POWER_LOCK_DIM) {
            st = POWER_DIM;
            why = POWER_WHY_HOST_LOCKED;
        }
    }
    if (st == POWER_OFF && !hard && p->always_on_clock) st = POWER_AMBIENT;
    if (st == POWER_ON && s->wd_latched) {
        st = POWER_AMBIENT;
        why = POWER_WHY_STATIC_WATCHDOG;
    }
    *out = st;
    *why_out = why;
}

static bool evaluate(power_sm_t *s, uint64_t now, int cause)
{
    update_timers(s, now, &cause);
    power_state_t st;
    power_why_t why;
    target(s, now, cause, &st, &why);
    if (st == s->state) return false;
    /* monotonic: only activity makes the display brighter */
    if (power_state_rank(st) > power_state_rank(s->state) && !continuous_activity(s) && s->activity_gen == s->state_gen)
        return false;
    transition(s, st, why, now);
    return true;
}

/* ------------------------------------------------------------------------------------------------ inputs */
void power_sm_init(power_sm_t *s, const power_policy_t *policy, uint64_t now)
{
    memset(s, 0, sizeof *s);
    s->policy = *policy;
    s->unlinked_off_s = POWER_UNLINKED_DEFAULT_S;
    s->host = POWER_HOST_NONE;
    s->activity_ms = now;
    s->activity_gen = 1;
    transition(s, POWER_ON, POWER_WHY_BOOT, now);
}

bool power_sm_user_state(power_sm_t *s, power_user_t u, uint32_t idle_s, uint64_t now)
{
    static const power_why_t CAUSE[] = { POWER_WHY_HOST_ACTIVE, POWER_WHY_HOST_IDLE, POWER_WHY_HOST_DISPLAY_OFF,
                                         POWER_WHY_HOST_LOCKED, POWER_WHY_HOST_SUSPENDING };
    if ((unsigned)u > POWER_USER_SUSPENDING) return false;
    power_sm_contact(s, now); /* a USER_STATE is a frame from the host */
    const bool fresh_active = u == POWER_USER_ACTIVE && !host_active_now(s);
    s->host = POWER_HOST_LIVE;
    s->user = u;
    s->user_rx_ms = now;
    s->user_stale = false;
    s->lost_why = false;
    if (u == POWER_USER_ACTIVE) {
        s->host_input_ms = now; /* the host is the authority on its input: a later idle_s may back-date it */
        if (fresh_active) {
            s->activity_gen++;
            s->wd_latched = false; /* a new spell of host activity; heartbeats of the same spell do not clear it */
        }
    } else {
        const uint64_t back = (uint64_t)idle_s * 1000;
        s->host_input_ms = now > back ? now - back : 0;
    }
    return evaluate(s, now, CAUSE[u]);
}

bool power_sm_touch(power_sm_t *s, uint64_t now)
{
    if (!s->policy.wake_on_touch && (s->state == POWER_OFF || s->state == POWER_AMBIENT)) return false;
    activity(s, now);
    s->has_touch = true;
    s->touch_ms = now;
    s->wd_latched = false;
    if (s->ovr == POWER_OVR_SLEEP) end_override(s, now, POWER_END_OTHER); /* touching the screen ends "sleep now" */
    else if (s->ovr == POWER_OVR_NONE && s->ovr_req == POWER_OVR_SLEEP && s->ovr_end == POWER_END_HELLO)
        s->ovr_end = POWER_END_OTHER; /* a sleep a HELLO ended: the person has woken the screen since */
    return evaluate(s, now, POWER_WHY_TOUCH);
}

bool power_sm_touch_wakes(const power_sm_t *s)
{
    return s->state != POWER_ON && (s->policy.wake_on_touch || s->state != POWER_DIM);
}

bool power_sm_usb(power_sm_t *s, bool suspended, uint64_t now)
{
    if (suspended == s->usb_suspended) return false;
    s->usb_suspended = suspended;
    if (suspended) {
        if (s->host == POWER_HOST_LIVE) s->user_stale = true; /* after resume: wait for a fresh USER_STATE */
        return evaluate(s, now, POWER_WHY_USB_SUSPEND);
    }
    if (s->host != POWER_HOST_LIVE) activity(s, now); /* nobody will send USER_STATE: resume wakes */
    return evaluate(s, now, POWER_WHY_USB_RESUME);
}

bool power_sm_override(power_sm_t *s, power_ovr_t mode, uint64_t for_ms, uint64_t now)
{
    return power_sm_override_from(s, mode, for_ms, POWER_ORIGIN_LINK, now);
}

bool power_sm_override_from(power_sm_t *s, power_ovr_t mode, uint64_t for_ms, power_origin_t origin, uint64_t now)
{
    if ((unsigned)mode > POWER_OVR_SLEEP || (unsigned)origin > POWER_ORIGIN_KEYBOARD) return false;
    if (origin == POWER_ORIGIN_LINK) power_sm_contact(s, now); /* an OVERRIDE is a frame from the host */
    int unused = NO_CAUSE;
    lapse_override(s, now, &unused);           /* one already due ended on its own (D2, for_s) */
    end_override(s, now, POWER_END_OTHER);     /* replaced: an awake was activity until now */
    s->ovr_seq++;
    s->ovr_req = (uint8_t)mode;
    s->ovr_end = mode == POWER_OVR_NONE ? POWER_END_OTHER : POWER_END_NONE;
    s->ovr = mode;
    s->ovr_origin = (uint8_t)origin;
    s->ovr_timed = for_ms > 0;
    s->ovr_until_ms = now + for_ms;
    if (mode == POWER_OVR_AWAKE) {
        activity(s, now);
        s->wd_latched = false;
    } else if (mode == POWER_OVR_SLEEP) {
        s->has_touch = false; /* "sleep now" also ends a touch window (the press on Sleep now is itself a touch) */
    }
    return evaluate(s, now, POWER_WHY_OVERRIDE);
}

bool power_sm_static(power_sm_t *s, uint64_t now)
{
    if (s->state != POWER_ON) return false;
    s->wd_latched = true;
    return evaluate(s, now, POWER_WHY_STATIC_WATCHDOG);
}

bool power_sm_hello(power_sm_t *s, uint64_t now)
{
    power_sm_contact(s, now); /* the HELLO is a frame (a link override that had lost contact already ended: D2) */
    int unused = NO_CAUSE;
    lapse_override(s, now, &unused);
    end_override(s, now, POWER_END_HELLO); /* D3: a new session ends every override; an awake was activity until now */
    s->host = POWER_HOST_NONE;
    s->user_stale = false;
    s->lost_why = false;
    return evaluate(s, now, NO_CAUSE);
}

bool power_sm_started(power_sm_t *s, uint64_t now)
{
    activity(s, now);
    return evaluate(s, now, NO_CAUSE);
}

bool power_sm_set_policy(power_sm_t *s, const power_policy_t *p, uint64_t now)
{
    s->policy = *p;
    return evaluate(s, now, NO_CAUSE);
}

void power_sm_contact(power_sm_t *s, uint64_t at)
{
    if (s->has_contact && at <= s->contact_ms) return;
    int unused = NO_CAUSE;
    if (s->has_contact) lapse_override(s, at, &unused); /* a frame 90 s late does not revive a link override */
    s->has_contact = true;
    s->contact_ms = at;
}

bool power_sm_tick(power_sm_t *s, uint64_t now) { return evaluate(s, now, NO_CAUSE); }

bool power_sm_link(power_sm_t *s, bool linked, uint64_t now)
{
    s->unlinked = !linked;
    return evaluate(s, now, NO_CAUSE);
}

bool power_sm_set_unlinked_off(power_sm_t *s, uint32_t off_s, uint64_t now)
{
    s->unlinked_off_s = off_s;
    return evaluate(s, now, NO_CAUSE);
}

const power_event_t *power_sm_history(const power_sm_t *s, unsigned i)
{
    if (i >= s->hist_n) return NULL;
    return &s->hist[(s->hist_head + POWER_HISTORY_LEN - 1 - i) % POWER_HISTORY_LEN];
}
