/*
 * m80reg -- the seams through which firmware features plug in.
 *
 * A feature is one component directory under firmware/components/ that registers everything it adds from its
 * own sources; no shared file lists it. Each registration below is a static struct that a constructor links into
 * an intrusive list before app_main() runs (ESP-IDF's startup runs global constructors first; so does the host
 * test binary before main()). No heap, no init call, and the result never depends on link order: every list is
 * kept sorted by an explicit key.
 *
 *   M80_CHANNEL(id, ...)          a channel handler (+ optional HELLO capability), registered on the link at boot
 *   M80_CHANNEL_DEFAULT(id, ...)  the same, but replaced by any M80_CHANNEL for that channel (placeholders/stubs)
 *   M80_SETTING(id, ...)          a control.GET / control.SET key
 *   M80_INIT(id, phase, order, fn)  a boot hook (m80_phase_t)
 *   M80_TICK(id, order, fn)       a periodic hook on the link task (at most every M80_TICK_MS)
 *   M80_ON_HELLO(id, order, fn)   a hook run on the link task whenever a host HELLO is accepted
 *   UI_SCREEN(id, ...)            a pager screen + dock button -- in ui_screen.h (ui component)
 *
 * `id` is a C identifier naming the registration. It must be unique within its source file (static symbol names
 * are made from it) and should start with the feature name: it is also the tie-breaker in orderings, the key of
 * m80_reg_hook() and what diagnostics print. The struct fields `next`, `id` (and `prio`, `kind`) are set by the
 * macros; pass the others as designated initializers.
 *
 * A component that uses these macros must be linked whole-archive, otherwise the linker drops objects nothing
 * references (and with them the constructors): declare it with m80_component() from
 * firmware/cmake/m80_component.cmake instead of idf_component_register().
 *
 * Everything here is portable C (no ESP-IDF), unit-tested in test_host/.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_link.h"

#ifdef __cplusplus
extern "C" {
#endif

/* Run fn once before main()/app_main(). Use the M80_* macros rather than this directly. */
#define M80_REG_CTOR(fn)                                                                                           \
    static void fn(void) __attribute__((constructor));                                                            \
    static void fn(void)

/* ------------------------------------------------------------------------------------------------- channels */

enum { M80_REG_PRIO_DEFAULT = 0, M80_REG_PRIO_NORMAL = 1 };

/**
 * A channel handler. Exactly one registration per channel is active: the highest priority one (a normal
 * registration beats a DEFAULT one), ties broken by id; a tie is a conflict (m80_reg_conflicts()).
 */
typedef struct m80_reg_channel {
    struct m80_reg_channel *next;  /* registry use */
    const char *id;                /* set by the macro */
    uint8_t prio;                  /* set by the macro */
    uint8_t chan;                  /* channel number (M80_CH_* or the feature contract's number) */
    const char *name;              /* shown in the boot log line "channels registered: ..." */
    m80_handler_t handler;         /* runs on the link task (m80_link.h) */
    void *ctx;                     /* handed to handler */
    const char *cap;               /* HELLO capability string advertised while this registration is active, or NULL */
} m80_reg_channel_t;

/*
 *   M80_CHANNEL(files, .chan = M80_CH_FILES, .name = "files", .handler = files_handler, .cap = "files");
 */
#define M80_CHANNEL(id, ...) M80_REG__CHANNEL(id, M80_REG_PRIO_NORMAL, __VA_ARGS__)
#define M80_CHANNEL_DEFAULT(id, ...) M80_REG__CHANNEL(id, M80_REG_PRIO_DEFAULT, __VA_ARGS__)
#define M80_REG__CHANNEL(id_, prio_, ...)                                                                          \
    static m80_reg_channel_t m80_reg_channel_##id_;                                                               \
    M80_REG_CTOR(m80_reg_channel_##id_##_ctor) { m80_reg_add_channel(&m80_reg_channel_##id_); }                   \
    static m80_reg_channel_t m80_reg_channel_##id_ = { .id = #id_, .prio = (prio_), __VA_ARGS__ }

void m80_reg_add_channel(m80_reg_channel_t *c);

/** The active registration for a channel, or NULL. */
const m80_reg_channel_t *m80_reg_channel(uint8_t chan);
/** Iterate the active registrations in ascending channel order: first, then next(c) until NULL. */
const m80_reg_channel_t *m80_reg_channels(void);
const m80_reg_channel_t *m80_reg_channel_next(const m80_reg_channel_t *c);
/** m80_link_register() every active channel; returns how many. */
size_t m80_reg_attach(m80_link_t *link);
/** HELLO "caps": the non-NULL caps of the active channels, ascending channel order. Returns the count. */
#define M80_REG_MAX_CAPS 16
size_t m80_reg_caps(const char **out, size_t max);
/** Active channel names joined by ", " in ascending channel order (truncated to fit). Returns the length. */
size_t m80_reg_channel_names(char *buf, size_t n);

/* ------------------------------------------------------------------------------------------------- settings */

/* Keys are compared in a buffer of this size: a key of M80_SETTING_KEY_MAX bytes or more can never match (a
 * GET/SET naming one is answered ERR 2), so registered keys must be shorter. */
#define M80_SETTING_KEY_MAX 24

/**
 * get: write exactly one CBOR item -- the value -- to r->w; the reply becomes {"value": <item>}. Return 0, or an
 *      M80_ERR_* code (+ optional r->err_msg) to answer ERR instead.
 * set: validate and apply `value`; return 0 (reply {}) or an M80_ERR_* code (+ optional r->err_msg).
 * Either may be NULL: GET of a key without get, or SET of a key without set, is ERR 4 "unknown key".
 * Both run on the link task.
 */
typedef int (*m80_setting_get_t)(void *ctx, const m80_msg_t *m, m80_reply_t *r);
typedef int (*m80_setting_set_t)(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r);

typedef struct m80_reg_setting {
    struct m80_reg_setting *next;  /* registry use */
    const char *id;                /* set by the macro */
    const char *key;               /* e.g. "brightness", "dbg.screen"; shorter than M80_SETTING_KEY_MAX */
    m80_setting_get_t get;
    m80_setting_set_t set;
    void *ctx;                     /* handed to get/set */
} m80_reg_setting_t;

/*
 *   M80_SETTING(brightness, .key = "brightness", .get = get_brightness, .set = set_brightness);
 */
#define M80_SETTING(id_, ...)                                                                                      \
    static m80_reg_setting_t m80_reg_setting_##id_;                                                               \
    M80_REG_CTOR(m80_reg_setting_##id_##_ctor) { m80_reg_add_setting(&m80_reg_setting_##id_); }                   \
    static m80_reg_setting_t m80_reg_setting_##id_ = { .id = #id_, __VA_ARGS__ }

void m80_reg_add_setting(m80_reg_setting_t *s);

/** The registration for a key (the first by id if several claim it), or NULL. */
const m80_reg_setting_t *m80_reg_setting(const char *key);
/** control.GET: body {"key": text} -> {"value": ...}. Returns 0 or an M80_ERR_* code, like a channel handler. */
int m80_reg_get(const m80_msg_t *m, m80_reply_t *r);
/** control.SET: body {"key": text, "value": any} -> {}. */
int m80_reg_set(const m80_msg_t *m, m80_reply_t *r);

/* ------------------------------------------------------------------------------------------------- hooks */

/** Boot phases, in the order main.c runs them (each exactly once, from the main task). */
typedef enum {
    /* NVS is open and the persisted settings are loaded into appstate; the start-up screen is showing (display,
     * touch and LVGL are up, the backlight is on) and the SD card is mounted if present; no UI or link yet. Hooks
     * before the boot activation (profile_boot, 900) are the start-up stage "settings"; the profile component signals
     * the stage "profile" around that activation (components/boot, boot_stage.h). */
    M80_PHASE_SETTINGS = 0,
    /* The UI (every UI_SCREEN) is built; runs WITH the LVGL lock held, so LVGL may be called directly (e.g. to add an
     * overlay on lv_layer_top()). The start-up screen still covers it: nothing is drawn until the cut to Home, which
     * follows M80_PHASE_LINK. */
    M80_PHASE_UI = 1,
    /* The SD card is mounted (if present), the link transport is open and every channel is registered; the link
     * task has not started, so no request has been handled yet. `link` is valid from here on. */
    M80_PHASE_LINK = 2,
} m80_phase_t;

#define M80_TICK_MS 100

enum { M80_REG_HOOK_TICK = 16, M80_REG_HOOK_HELLO = 17 }; /* hook kinds besides the phases */

struct m80_hello_req; /* m80_hello_req_t, services/include/hello_codec.h */

typedef struct m80_reg_hook {
    struct m80_reg_hook *next;     /* registry use */
    const char *id;
    uint8_t kind;                  /* m80_phase_t or M80_REG_HOOK_* */
    int order;                     /* ascending within a kind, ties by id */
    void (*init)(m80_link_t *link);                                   /* phases: link is NULL before M80_PHASE_LINK */
    void (*tick)(m80_link_t *link, uint32_t now_ms);                  /* M80_TICK */
    void (*hello)(m80_link_t *link, const struct m80_hello_req *req); /* M80_ON_HELLO */
} m80_reg_hook_t;

/*
 * M80_INIT(id, phase, order, fn)  void fn(m80_link_t *link)
 *     Once, at the given boot phase (link is NULL before M80_PHASE_LINK).
 * M80_TICK(id, order, fn)         void fn(m80_link_t *link, uint32_t now_ms)
 *     On the link task -- the task that runs every channel handler, so state shared with your handler needs no
 *     lock -- after the link's own housekeeping, at most every M80_TICK_MS (later while the link task is busy;
 *     use now_ms, not a tick count, for timing). Must not block. Sending EVTs/REQs from here is fine.
 * M80_ON_HELLO(id, order, fn)     void fn(m80_link_t *link, const struct m80_hello_req *req)
 *     On the link task, for every accepted HELLO (a new host session), after the session state (appstate host,
 *     host_id, host_name) is updated and before the HELLO response is sent: reset per-session state here. Do not
 *     send frames from it (they would precede the response); defer them to your tick.
 */
#define M80_INIT(id, phase, order, fn) M80_REG__HOOK(id, phase, order, .init = (fn))
#define M80_TICK(id, order, fn) M80_REG__HOOK(id, M80_REG_HOOK_TICK, order, .tick = (fn))
#define M80_ON_HELLO(id, order, fn) M80_REG__HOOK(id, M80_REG_HOOK_HELLO, order, .hello = (fn))
#define M80_REG__HOOK(id_, kind_, order_, ...)                                                                     \
    static m80_reg_hook_t m80_reg_hook_##id_;                                                                     \
    M80_REG_CTOR(m80_reg_hook_##id_##_ctor) { m80_reg_add_hook(&m80_reg_hook_##id_); }                            \
    static m80_reg_hook_t m80_reg_hook_##id_ = { .id = #id_, .kind = (kind_), .order = (order_), __VA_ARGS__ }

void m80_reg_add_hook(m80_reg_hook_t *h);

/** Run the hooks of one boot phase (main.c). A non-NULL link is remembered for m80_reg_link(). */
void m80_reg_run_init(m80_phase_t phase, m80_link_t *link);
/** Link task, after every m80_link_poll(): runs the M80_TICK hooks if M80_TICK_MS passed since the last run. */
void m80_reg_tick(m80_link_t *link, uint32_t now_ms);
/** Link task, control.HELLO handler: runs the M80_ON_HELLO hooks. */
void m80_reg_run_hello(m80_link_t *link, const struct m80_hello_req *req);
/** The link, once M80_PHASE_LINK has run (NULL before). Any task may send EVTs on it (m80_link_send_evt). */
m80_link_t *m80_reg_link(void);
/** A hook registration by id, or NULL (diagnostics, tests). */
const m80_reg_hook_t *m80_reg_hook(const char *id);

/* ------------------------------------------------------------------------------------------------- checks */

/**
 * Report registrations that lost a tie (two normal -- or two DEFAULT -- registrations of one channel, or two of one
 * setting key): fn(ctx, message) per conflict. Returns the count. services logs these at boot.
 */
size_t m80_reg_conflicts(void (*fn)(void *ctx, const char *msg), void *ctx);

/* ------------------------------------------------------------------------------------------------- tests */

/** Every list and the run-time state. Host tests swap in an empty one to test the registry in isolation. */
typedef struct {
    m80_reg_channel_t *channels;
    m80_reg_setting_t *settings;
    m80_reg_hook_t *hooks;
    m80_link_t *link;
    bool ticked;
    uint32_t last_tick_ms;
} m80_reg_state_t;

/** Exchange the global registry with *st (call twice to restore). */
void m80_reg_swap_state(m80_reg_state_t *st);

#ifdef __cplusplus
}
#endif
