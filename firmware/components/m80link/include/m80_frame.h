/*
 * M80 Link v1 frame codec (docs/PROTOCOL.md "Framing").
 *
 *   decoded frame = ver(1) chan(1) kind(1) seq(2 LE) method(2 LE) payload(n) crc16(2 LE)
 *   wire          = COBS(decoded frame) 0x00
 *
 * Portable C99, no allocation.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#include "m80_cobs.h"

#ifdef __cplusplus
extern "C" {
#endif

#define M80_PROTO_VER   1
#define M80_HDR_LEN     7
#define M80_CRC_LEN     2
#define M80_MIN_FRAME   (M80_HDR_LEN + M80_CRC_LEN)
#define M80_MAX_FRAME   4096                                    /* max decoded frame, header + payload + crc */
#define M80_MAX_PAYLOAD (M80_MAX_FRAME - M80_MIN_FRAME)
#define M80_MAX_WIRE    (M80_COBS_MAX_ENCODED(M80_MAX_FRAME) + 1) /* + 0x00 delimiter */

typedef enum { M80_KIND_REQ = 0, M80_KIND_RSP = 1, M80_KIND_EVT = 2, M80_KIND_ERR = 3 } m80_kind_t;

enum {
    M80_CH_CONTROL = 0,
    M80_CH_SYSTEM = 1,
    M80_CH_FILES = 2,
    M80_CH_PLUGINS = 3,
    M80_CH_KEYBOARD = 4,
    M80_CH_LOG = 255,
};

/* ERR payload codes */
enum {
    M80_ERR_UNKNOWN_METHOD = 1,
    M80_ERR_BAD_PAYLOAD = 2,
    M80_ERR_BUSY = 3,
    M80_ERR_NOT_FOUND = 4,
    M80_ERR_DENIED = 5,
    M80_ERR_NO_SPACE = 6,
    M80_ERR_INTERNAL = 7,
    M80_ERR_UNSUPPORTED = 8,
};

typedef struct {
    uint8_t ver;
    uint8_t chan;
    uint8_t kind;
    uint16_t seq;
    uint16_t method;
} m80_hdr_t;

typedef enum {
    M80_OK = 0,
    M80_E_ARG = -1,       /* bad argument / payload too large for the protocol */
    M80_E_SPACE = -2,     /* output buffer too small */
    M80_E_COBS = -3,      /* malformed COBS */
    M80_E_LEN = -4,       /* decoded length outside [9, 4096] */
    M80_E_CRC = -5,       /* checksum mismatch */
    M80_E_VER = -6,       /* unsupported protocol version */
    M80_E_IO = -7,        /* the transport did not take the frame (m80_link: port.write failed) */
} m80_status_t;

/**
 * Encode one frame into out (COBS + trailing 0x00). max_frame bounds the decoded size (pass M80_MAX_FRAME or the
 * peer's negotiated limit). Returns the wire length, or a negative m80_status_t.
 */
int m80_frame_encode(const m80_hdr_t *h, const uint8_t *payload, size_t plen, size_t max_frame,
                     uint8_t *out, size_t cap);

/**
 * Decode one frame (wire bytes WITHOUT the 0x00 delimiter). buf receives the decoded frame and must hold
 * M80_MAX_FRAME bytes; *payload points into it. Returns M80_OK or a negative m80_status_t.
 */
int m80_frame_decode(const uint8_t *wire, size_t n, uint8_t *buf, size_t cap,
                     m80_hdr_t *h, const uint8_t **payload, size_t *plen);

/* ------------------------------------------------------------------ stream deframer */
typedef void (*m80_frame_cb_t)(void *ctx, const m80_hdr_t *h, const uint8_t *payload, size_t plen);

typedef struct {
    uint8_t wire[M80_MAX_WIRE];
    uint8_t decoded[M80_MAX_FRAME];
    size_t len;
    bool discarding;          /* oversize frame: skip until the next delimiter */
    uint32_t frames;          /* good frames delivered */
    uint32_t dropped;         /* corrupt / oversize / wrong-version frames */
    m80_frame_cb_t cb;
    void *ctx;
} m80_deframer_t;

void m80_deframer_init(m80_deframer_t *d, m80_frame_cb_t cb, void *ctx);
/** Feed arbitrary chunks of the byte stream; cb is invoked for every valid frame. */
void m80_deframer_feed(m80_deframer_t *d, const uint8_t *data, size_t n);

#ifdef __cplusplus
}
#endif
