/*
 * Device log over the M80 Link (channel 255, docs/protocol/chan-255-log.md): the portable part, host-tested
 * (test_host/test_logfwd.c). The ESP-IDF glue -- the esp_log vprintf hook, the link-task pump, GET/SET dbg.log -- is
 * logfwd.c; its public face is logfwd.h.
 *
 *   producers (any task)   logfwd_capture(): format one esp_log line into one of a few static buffers, split it into
 *                          level / timestamp / tag / message, store it in the ring under the caller's lock. Never
 *                          blocks except on that lock (a spinlock on the device, held for one bounded copy), never
 *                          allocates, never logs. A line that does not fit is dropped and counted, never waited for.
 *   consumer (one task)    logfwd_pump(): take lines oldest first and hand each to send() as a LINE payload, within
 *                          a byte budget (token bucket) and a line limit per call. A line the transport did not take
 *                          is kept and offered again on a later call; lost lines are reported in place by a "dropped"
 *                          line (the drop marker).
 *
 * Portable C99 plus GCC/Clang __atomic builtins (counters and the formatting-buffer claim); no allocation.
 */
#pragma once
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define LOGFWD_METHOD_LINE 1        /* chan 255, EVT */

/* Limits (docs/protocol/chan-255-log.md "Truncation"): the largest LINE payload stays below LOGFWD_PAYLOAD_MAX, which
 * fits a frame at the smallest max_frame a host may negotiate (256). */
#define LOGFWD_TAG_MAX 24           /* bytes; a longer tag is cut at a UTF-8 character boundary */
#define LOGFWD_MSG_MAX 180          /* bytes; a longer message is cut and ends in "..." ("trunc": true) */
#define LOGFWD_PAYLOAD_MAX 247      /* 256 - 7 header bytes - 2 CRC bytes */
#define LOGFWD_LINE_MAX 256         /* one formatted line, prefix and newline included (longer ones are cut) */
#define LOGFWD_SCRATCH_SLOTS 4      /* lines formatted at the same time; a fifth concurrent one is dropped */
#define LOGFWD_ENTRY_HDR 16         /* bytes per stored line besides its tag and message */

/* Forwarding budget (docs/protocol/chan-255-log.md "Rate limit"). */
#define LOGFWD_RATE_BPS 4096        /* payload bytes per second, sustained */
#define LOGFWD_BURST_BYTES 4096     /* payload bytes that may go out at once after a quiet period */
#define LOGFWD_LINES_PER_PUMP 16    /* LINE frames per logfwd_pump() call */

#define LOGFWD_LEVEL_DEFAULT 3      /* info and above (ESP-IDF levels: 1 error .. 5 verbose; 0 = forward nothing) */

/** One log line: slices into the formatting buffer (logfwd_parse) or into an entry (logfwd_ring_pop). */
typedef struct {
    uint8_t lvl;                    /* 1..5 */
    bool has_ms;
    bool trunc;                     /* the message was cut */
    uint32_t ms;                    /* the esp_log timestamp: ms since boot */
    const char *tag;
    uint8_t tag_len;
    const char *msg;
    uint16_t msg_len;
} logfwd_line_t;

/** The level of an esp_log format string (LOG_FORMAT: optional ANSI colour, then E/W/I/D/V and " ("), 0 if none. */
int logfwd_format_level(const char *fmt);

/**
 * Split one formatted esp_log line in place: "I (1234) tag: message\n", optionally with ANSI colours. The tag and the
 * message are made valid UTF-8 without control characters (an invalid byte or a control character becomes '?', a line
 * break a space; the length never changes), the tag is cut to LOGFWD_TAG_MAX and the message to LOGFWD_MSG_MAX
 * (ending in "..."). `cut`: the formatter already had to shorten the text (it is marked trunc too). Text without the
 * esp_log prefix becomes a message with an empty tag, level `fallback_lvl` (3 if 0) and no timestamp. Returns false
 * when nothing is left to forward (an empty line).
 */
bool logfwd_parse(char *text, size_t n, bool cut, int fallback_lvl, logfwd_line_t *out);

/* ------------------------------------------------------------------------------------------------------- ring */

/** Byte ring of stored lines. Not thread-safe by itself: logfwd_t serialises it with its lock. */
typedef struct {
    uint8_t *buf;
    uint32_t cap;
    uint32_t head, tail, used;      /* write / read offsets in [0, cap), bytes stored */
    uint32_t lines;                 /* lines stored */
    uint32_t pending_drop;          /* lines lost since the last stored one (carried by the next one) */
    uint32_t high_water;            /* largest `used` seen */
} logfwd_ring_t;

/** A line taken out of the ring, with its own copy of the text. */
typedef struct {
    logfwd_line_t line;             /* tag / msg point into text */
    uint32_t dropped_before;        /* lines lost just before this one */
    char text[LOGFWD_TAG_MAX + LOGFWD_MSG_MAX];
} logfwd_entry_t;

void logfwd_ring_init(logfwd_ring_t *r, uint8_t *buf, uint32_t cap);
/** Store a copy of the line; false (and one more pending drop) when there is no room. */
bool logfwd_ring_push(logfwd_ring_t *r, const logfwd_line_t *l);
/** A line was lost before it reached the ring (it is reported with the next stored line). */
void logfwd_ring_drop(logfwd_ring_t *r);
/** Take the oldest line; false when the ring is empty. */
bool logfwd_ring_pop(logfwd_ring_t *r, logfwd_entry_t *e);
/** With the ring empty: the pending drops that no stored line carries (and forget them). */
uint32_t logfwd_ring_take_drops(logfwd_ring_t *r);

/* ------------------------------------------------------------------------------------------------- payloads */

/** The LINE payload {"lvl", "tag", "msg", "ms"?, "trunc"?} (canonical CBOR). Length, or < 0 if it does not fit. */
int logfwd_encode_line(const logfwd_line_t *l, uint8_t *buf, size_t cap);
/** The drop marker {"lvl": 2, "tag": "logfwd", "msg": "<n> log line(s) dropped here", "dropped": n}. */
int logfwd_encode_dropped(uint32_t n, uint8_t *buf, size_t cap);

/* ------------------------------------------------------------------------------------------------ forwarder */

typedef void (*logfwd_lock_t)(void *ctx);
/** Sends one LINE payload: 0 = sent, LOGFWD_SEND_RETRY = the transport did not take it now (kept, offered again on a
 *  later pump), anything else = rejected (the line is lost and counted). */
typedef int (*logfwd_send_t)(void *ctx, const uint8_t *payload, size_t n);
#define LOGFWD_SEND_RETRY (-7)      /* = M80_E_IO, what m80_link_send_evt() returns when the transport fails */

typedef struct {
    uint32_t captured;              /* lines stored */
    uint32_t sent;                  /* LINE frames sent, drop markers not included */
    uint32_t markers;               /* drop markers sent */
    uint32_t dropped;               /* lines lost: ring full, all formatting buffers busy, interrupt context, rejected */
    uint32_t filtered;              /* lines above the level filter (never stored, or skipped at sending) */
    uint32_t suppressed;            /* lines the sending task logged while sending (never stored: no feedback loop) */
    uint32_t isr;                   /* of `dropped`: logged from an interrupt */
    uint32_t busy;                  /* of `dropped`: every formatting buffer was in use */
    uint32_t retries;               /* sends the transport did not take (the line was kept) */
} logfwd_counters_t;

typedef struct {
    logfwd_ring_t ring;             /* producers and the consumer, under lock */
    logfwd_lock_t lock, unlock;
    void *lock_ctx;
    uint8_t level;                  /* atomic */
    uint32_t scratch_busy;          /* atomic bitmask of claimed formatting buffers */
    uint32_t unplaced;              /* atomic: lines lost in interrupt context, reported in the next drop marker */
    char scratch[LOGFWD_SCRATCH_SLOTS][LOGFWD_LINE_MAX];
    logfwd_counters_t c;            /* atomic increments */
    /* consumer only */
    logfwd_entry_t held;            /* taken from the ring, not sent yet */
    bool have_held;
    uint32_t marker;                /* drops to report before `held` (or on their own) */
    uint32_t tokens;                /* budget, in thousandths of a payload byte */
    uint32_t last_ms;
    bool budget_started;
} logfwd_t;

/** lock/unlock serialise the ring between producers and the consumer; they must not block for long (a spinlock).
 *  NULL for single-threaded use. Level starts at LOGFWD_LEVEL_DEFAULT. */
void logfwd_init(logfwd_t *f, uint8_t *ring_buf, uint32_t ring_cap, logfwd_lock_t lock, logfwd_lock_t unlock,
                 void *lock_ctx);
/** Forward lines with lvl <= level; 0 = nothing (capture stops too). Values above 5 are clamped. */
void logfwd_set_level(logfwd_t *f, unsigned level);
unsigned logfwd_level(const logfwd_t *f);

/** Producer: one esp_log vprintf call (fmt + its arguments). Any task, never from an interrupt. */
void logfwd_capture(logfwd_t *f, const char *fmt, va_list ap);
/** Producer, interrupt context: the line is not formatted and no lock is taken -- three atomic increments. It is
 *  reported in the next drop marker the consumer sends (its place in the stream is not known). */
void logfwd_note_isr(logfwd_t *f);
/** Producer: the line is deliberately not kept (the consumer's own task while it sends). */
void logfwd_note_suppressed(logfwd_t *f);

typedef enum {
    LOGFWD_PUMP_IDLE = 0,           /* nothing left to send */
    LOGFWD_PUMP_MORE = 1,           /* stopped by the budget or the line limit; call again later */
    LOGFWD_PUMP_BLOCKED = 2,        /* the transport did not take a frame; it is kept */
} logfwd_pump_t;

/** Consumer (one task): send what the budget allows. now_ms: a monotonic millisecond clock. */
logfwd_pump_t logfwd_pump(logfwd_t *f, uint32_t now_ms, logfwd_send_t send, void *send_ctx);

typedef struct {
    logfwd_counters_t c;
    unsigned level;
    uint32_t pending;               /* lines waiting: in the ring, plus one taken but not sent yet */
    uint32_t used, size, high_water;  /* ring bytes */
} logfwd_stats_t;

void logfwd_stats(logfwd_t *f, logfwd_stats_t *out);

#ifdef __cplusplus
}
#endif
