/*
 * M80 Link endpoint: deframing, per-channel dispatch, request/response correlation, EVT sending.
 *
 * Transport- and OS-agnostic: bytes come in through m80_link_feed() and leave through port.write(); the
 * optional lock hooks serialise senders running on different tasks. The ESP-IDF glue (RX task, transports)
 * lives in m80_link_esp.h; host unit tests drive this file directly.
 *
 * Threading model: m80_link_feed() and m80_link_poll() are called from ONE task (the link task); handlers and
 * response callbacks run on that task. m80_link_send_evt() / m80_link_request() may be called from any task.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#include "m80_frame.h"
#include "m80_cbor.h"

#ifdef __cplusplus
extern "C" {
#endif

#define M80_LINK_MAX_PENDING 8
/* A peer may negotiate max_frame down in HELLO, but not below this (the HELLO response itself must fit). */
#define M80_MIN_NEGOTIATED_FRAME 256

/*
 * Duplicate-request suppression (PROTOCOL.md: a REQ may be retried with the same seq). The replies to the last
 * few REQs are remembered, keyed by (chan, seq) plus a fingerprint of method + payload, so a retry is answered
 * from the cache instead of running the handler twice. Replies with larger payloads are not remembered (their
 * handlers are idempotent). The cache is cleared by m80_link_dedupe_clear(), which the control service calls on
 * every HELLO, so a new host session is never answered from a previous session's cache.
 */
#define M80_LINK_DEDUPE_SLOTS 4
/* control.INFO and every smaller reply. INFO with its "panel" and "clock" entries is 243-261 bytes in practice and at
 * most about 316 (every number at its widest, the test build's "build", reset_reason "cpu_lockup"): more than the 256
 * the cache held before the clock contract, so INFO was no longer remembered. 384 keeps it with room to grow, at
 * 4 x 128 bytes of internal RAM over the old limit. (A peer that negotiated max_frame 256 receives at most 247 bytes
 * of payload; a larger INFO is answered ERR 7 "reply exceeds max_frame" instead, cached like any reply.) */
#define M80_LINK_DEDUPE_MAX_PAYLOAD 384
#define M80_LINK_DEDUPE_WINDOW_MS 10000

typedef struct {
    bool used;
    uint8_t chan;
    uint8_t kind;              /* RSP or ERR */
    uint16_t seq;
    uint16_t method;
    uint16_t req_crc;          /* CRC-16 over method (LE) + request payload */
    uint16_t req_len;
    uint16_t len;              /* reply payload length */
    uint32_t at_ms;
    uint8_t payload[M80_LINK_DEDUPE_MAX_PAYLOAD];
} m80_dedupe_entry_t;

typedef struct m80_link m80_link_t;

/** An incoming REQ or EVT, as seen by a channel handler. */
typedef struct {
    m80_link_t *link;
    uint8_t chan;
    uint8_t kind;             /* M80_KIND_REQ or M80_KIND_EVT */
    uint16_t seq;
    uint16_t method;
    const uint8_t *payload;   /* raw CBOR (may be empty) */
    size_t plen;
    m80_cbor_item_t body;     /* validated payload item; body.p == NULL when the payload is empty */
} m80_msg_t;

/** Reply builder handed to handlers for REQs. Write at most one CBOR item; nothing = empty payload. */
typedef struct {
    m80_cbor_writer_t w;
    const char *err_msg;      /* optional text for an ERR reply */
} m80_reply_t;

/**
 * Channel handler. Return 0 to send RSP with whatever was written to reply->w, or an M80_ERR_* code to send
 * ERR {"code", "msg"}. For EVTs the return value and reply are ignored.
 *
 * A handler that has to do slow work (e.g. SD card I/O on a worker task) returns M80_REPLY_DEFERRED instead: the
 * dispatcher then sends nothing, and the reply follows later through m80_link_reply(), from any task. Deferred
 * replies are not kept in the duplicate cache, so a retried REQ reaches the handler again; it must recognise
 * retries itself (still in progress: send nothing; done: send the same reply again).
 */
typedef int (*m80_handler_t)(void *ctx, const m80_msg_t *msg, m80_reply_t *reply);
#define M80_REPLY_DEFERRED (-1)

/** Called when a device-originated REQ completes. kind is RSP, ERR, or -1 on timeout (payload empty). */
typedef void (*m80_response_cb_t)(void *ctx, int kind, const uint8_t *payload, size_t plen);

typedef struct {
    int (*write)(void *ctx, const uint8_t *data, size_t n);   /* blocking write of a whole buffer; <0 on error */
    void *write_ctx;
    void (*lock)(void *ctx);                                   /* optional: serialise TX + pending table */
    void (*unlock)(void *ctx);
    void *lock_ctx;
    uint32_t (*now_ms)(void);                                  /* optional: for request timeouts */
    void (*on_rx)(void *ctx, const m80_hdr_t *h);              /* optional: every valid frame (liveness) */
    void *on_rx_ctx;
} m80_link_port_t;

typedef struct {
    uint32_t rx_frames, rx_dropped, rx_unhandled, tx_frames, tx_errors;
    uint32_t rx_replayed;     /* retried REQs answered from the duplicate cache */
} m80_link_stats_t;

struct m80_link {
    m80_link_port_t port;
    m80_deframer_t rx;
    struct { m80_handler_t fn; void *ctx; } handlers[256];
    struct {
        bool used;
        uint8_t chan;
        uint16_t seq;
        uint32_t deadline_ms;
        m80_response_cb_t cb;
        void *ctx;
    } pending[M80_LINK_MAX_PENDING];
    uint16_t next_seq;        /* for device-originated REQs */
    uint16_t evt_seq;         /* free-running EVT counter */
    uint16_t peer_max_frame;  /* negotiated in HELLO; outgoing frames never exceed it */
    m80_link_stats_t stats;
    m80_dedupe_entry_t dedupe[M80_LINK_DEDUPE_SLOTS];  /* link task only */
    uint8_t dedupe_next;
    uint8_t txbuf[M80_MAX_WIRE];
    uint8_t replybuf[M80_MAX_PAYLOAD];
};

void m80_link_init(m80_link_t *l, const m80_link_port_t *port);
/** Register (or replace, or with fn == NULL remove) the handler for a channel. */
void m80_link_register(m80_link_t *l, uint8_t chan, m80_handler_t fn, void *ctx);
void m80_link_feed(m80_link_t *l, const uint8_t *data, size_t n);
/** Expire timed-out device-originated requests. */
void m80_link_poll(m80_link_t *l);
void m80_link_set_peer_max_frame(m80_link_t *l, uint32_t max_frame);
/** Forget remembered replies (call from a handler, i.e. on the link task; the control service does on HELLO). */
void m80_link_dedupe_clear(m80_link_t *l);

int m80_link_send_evt(m80_link_t *l, uint8_t chan, uint16_t method, const uint8_t *payload, size_t plen);
/** Send a REQ; cb fires later on the link task. Returns the seq used, or a negative error. */
int m80_link_request(m80_link_t *l, uint8_t chan, uint16_t method, const uint8_t *payload, size_t plen,
                     uint32_t timeout_ms, m80_response_cb_t cb, void *ctx);

/** Build and send an ERR {"code","msg"} reply (used by the dispatcher, exposed for tests). */
int m80_link_send_err(m80_link_t *l, uint8_t chan, uint16_t seq, uint16_t method, int code, const char *msg);

/**
 * Send the reply to a REQ whose handler returned M80_REPLY_DEFERRED (any task): kind M80_KIND_RSP, or M80_KIND_ERR
 * with an ERR payload ({"code", "msg"} plus any extra keys the channel defines). A RSP that exceeds the peer's
 * max_frame is answered with ERR 7 instead, as for direct replies. Returns M80_OK or a negative m80_status_t.
 */
int m80_link_reply(m80_link_t *l, uint8_t chan, uint16_t seq, uint16_t method, uint8_t kind,
                   const uint8_t *payload, size_t plen);

#ifdef __cplusplus
}
#endif
