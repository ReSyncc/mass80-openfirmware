/*
 * settings_device internals shared by its own sources and host tests (not part of the seam: settings_device.h and
 * sd_rows.h are). Portable C, compiled into the host tests (test_host/host.mk): the key registry, the (page, order,
 * id) ranking the row registry uses, registration conflicts, and the delivery of CHANGED reports
 * (docs/contracts/settings-device/README.md "Reporting a change (device)") with the platform behind sd_ops_t, so the
 * host tests drive it with a fake link and clock. The device glue is sd_link.c; the page is sd_page.c (LVGL).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "settings_device.h"

#ifdef __cplusplus
extern "C" {
#endif

#define SD_MAX_KEYS 16              /* SD_KEY registrations kept (more are reported as conflicts and ignored) */
#define SD_MAX_ROWS 32              /* SD_ROW registrations kept */
#define SD_HOST_ID_LEN 16
#define SD_REASON_MAX 48            /* bytes of a refusal's reason (channel.md: 1-48) */
#define SD_VALUE_MAX 256            /* bytes of one encoded value (channel.md "Limits") */
#define SD_KEY_WIRE_MAX 23          /* a wire key matches [a-z][a-z0-9_.]{0,22} */
#define SD_ANSWER_TIMEOUT_MS 10000  /* no answer within this: retried like ERR 3 */
#define SD_METHOD_CHANGED 8         /* control method 8 CHANGED, device -> service */
#define SD_NOT_ACCEPTED "not accepted"

/* ------------------------------------------------------------------------------------------------ registry */

/** The registration of a wire key, or NULL. */
const sd_key_t *sd_key_find(const char *key);
/** Registered keys in (key, id) order: the i-th, or NULL past the end. */
const sd_key_t *sd_key_at(size_t i);
size_t sd_key_count(void);
/** A wire key the contract allows: [a-z][a-z0-9_.]{0,22}. */
bool sd_key_valid(const char *key);

/** (page, order, id) order of rows: < 0 when a sorts before b, 0 for the same rank. NULL ids sort as "". */
int sd_rank_cmp(int page_a, int order_a, const char *id_a, int page_b, int order_b, const char *id_b);

/** A sorted registry of items ranked by (page, order, id) -- the SD_ROW registry (sd_page.c) keeps its rows in one. */
typedef struct {
    void *item;
    int page, order;
    const char *id;
} sd_rank_t;
typedef struct {
    sd_rank_t *v;       /* storage of cap entries */
    size_t n, cap;
    const char *what;   /* "row": names the registry in conflict reports */
} sd_ranks_t;
/** Insert in (page, order, id) order; false (and a conflict noted) when the id is already registered -- the second
 *  registration is ignored -- or the registry is full. */
bool sd_ranks_insert(sd_ranks_t *l, void *item, int page, int order, const char *id);

/**
 * A registration that was refused (a second registration of a row id or a key, a key that is not a valid wire key,
 * or the registry is full): kept for the boot log, in the style of m80_reg_conflicts(). `what` is "row" or "key";
 * the strings must live forever (ids and keys of static registrations). Constructors run before any log exists, so
 * sd_link.c logs them at boot.
 */
void sd_conflict_note(const char *what, const char *name, const char *kept_id, const char *ignored_id);
/** fn(ctx, message) per refused registration; returns the count. */
size_t sd_conflicts(void (*fn)(void *ctx, const char *msg), void *ctx);

/* ------------------------------------------------------------------------------------------------ delivery */

/** The platform under the delivery core. */
typedef struct {
    uint32_t (*now_ms)(void *ctx);                           /* monotonic ms */
    bool (*linked)(void *ctx);                               /* appstate_linked(): a HELLO and a frame within 15 s */
    bool (*host_id)(void *ctx, uint8_t out[SD_HOST_ID_LEN]); /* the session's host_id; false = none */
    /** Send CHANGED with this payload; the answer comes back through sd_core_answer(token, ...). >= 0 = sent. */
    int (*send)(void *ctx, const uint8_t *payload, size_t plen, uint32_t token);
    void (*toast)(void *ctx, const char *text);              /* the failure toast */
    void (*lock)(void *ctx);                                 /* short sections only; nothing is called inside */
    void (*unlock)(void *ctx);
    void *ctx;
} sd_ops_t;

/** Install the platform (NULL: no computer is ever attached, nothing is sent -- before boot, other host tests). */
void sd_core_set_ops(const sd_ops_t *ops);
const sd_ops_t *sd_core_ops(void);
/** Forget every slot, the ERR 1 state and the counters (host tests). */
void sd_core_reset(void);
/** Link task, periodically: timeouts, sending what is due. Encode and outcome callbacks run from here. */
void sd_core_tick(void);
/** Link task: the answer to the request sent with `token`; kind M80_KIND_RSP, M80_KIND_ERR or -1 (no answer). */
void sd_core_answer(uint32_t token, int kind, const uint8_t *payload, size_t plen);
/** Link task, every accepted HELLO (M80_ON_HELLO, before the response): host_id of the new session or NULL. */
void sd_core_hello(const uint8_t *host_id);
/** CHANGED requests sent since boot. */
uint32_t sd_core_sent(void);
/** Wire keys with a pending report, in key order; returns how many were written (at most max). */
size_t sd_core_pending_keys(const char **out, size_t max);
/** ms from a failed attempt to the next one, after `failures` failed attempts in a row (1, 2, 3, 4+). */
uint32_t sd_retry_delay_ms(unsigned failures);

/** settings_device.c: send one CHANGED as a device REQ on control method 8 over `link` (NULL: m80_reg_link()); its
 *  answer, or the link's 10 s timeout, goes to sd_core_answer(token, ...). 0 = sent, < 0 = not sent. */
int sd_link_send(m80_link_t *link, const uint8_t *payload, size_t plen, uint32_t token);

#ifdef __cplusplus
}
#endif
