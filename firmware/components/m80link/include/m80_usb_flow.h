/*
 * Flow control of the USB CDC-ACM transport (src/transport_usb_cdc.c). Portable C99 without ESP-IDF or TinyUSB, so
 * the host tests (test_host/test_usb_flow.c, ASan + UBSan) drive it against a simulated CDC function and host. The
 * ESP-IDF glue supplies the endpoint FIFOs and the waits through m80_usb_port_t.
 *
 * RX -- lossless by construction: received bytes stay in the CDC class's RX FIFO until the link task reads them.
 *       While that FIFO cannot take another packet the bulk OUT endpoint stays un-armed, the device NAKs, and USB
 *       flow control holds the host off. port.read() drains the FIFO and re-arms the endpoint as soon as a packet
 *       fits again (TinyUSB's tud_cdc_n_read() does both), so reception resumes on the read itself, not on some
 *       later packet. With the FIFO empty the read blocks on port.wait_rx() (signalled by the RX, line-state, mount
 *       and resume callbacks) for at most its timeout; every call reads at least once, which also re-arms an
 *       endpoint a lost race or a suspend left idle. Nothing in this module ever discards received data.
 * TX -- whole frames only: a frame is queued into the TX FIFO in one piece once there is room for all of it (the
 *       FIFO must hold the largest wire frame). While the host is not reading, the writer waits for room for at most
 *       tx_timeout_ms and then drops the frame whole (stats.tx_drop_full, write returns -1). After such a drop the
 *       transport is "stalled": further frames that do not fit are dropped at once, without waiting, until the host
 *       has taken data again (port.tx_progress() moved), so a host that stops reading costs one timeout, not one per
 *       frame, and the link task keeps draining RX. Without a host session (port.connected() false: DTR low, bus
 *       suspended or unconfigured) frames are discarded whole and reported as written (stats.tx_drop_closed).
 * Sessions -- a DTR rising edge (the host opened the port; after every (re)configuration the first DTR=1 counts as
 *       one) starts a new session. The next read then returns a lone 0x00 before any data, and the next frame is
 *       sent with a 0x00 in front, so a frame torn by a bus reset, unplug or port close can never swallow the first
 *       frame of the new session on either side (receivers ignore empty frames between delimiters).
 *
 * Threading: m80_usb_flow_read() on the link task only; m80_usb_flow_write() from any task, serialised by the
 * caller (m80_link's port lock); m80_usb_flow_line_state() / _mounted() from the USB stack's task. The session
 * counter has a single writer and is only compared by the others, so no lock is needed.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* All uint32_t, in this order: tests/usb_util.py reads them from the emulated firmware's memory. */
typedef struct m80_usb_stats {
    uint32_t rx_bytes;          /* bytes handed to the link */
    uint32_t rx_resyncs;        /* delimiters inserted into the RX stream at the start of a host session */
    uint32_t tx_frames;         /* frames queued whole */
    uint32_t tx_bytes;          /* their bytes (without resync delimiters) */
    uint32_t tx_waits;          /* frames that had to wait for TX FIFO space */
    uint32_t tx_drop_full;      /* frames dropped whole: no room within tx_timeout_ms, or stalled (host not reading) */
    uint32_t tx_drop_closed;    /* frames discarded whole: no host session */
    uint32_t tx_drop_oversize;  /* frames larger than the TX FIFO (configuration error) */
    uint32_t sessions;          /* host sessions started (DTR rising edges) */
} m80_usb_stats_t;

typedef struct {
    void *ctx;
    /* RX */
    size_t (*read)(void *ctx, uint8_t *buf, size_t cap);         /* take <= cap bytes from the RX FIFO; re-arms OUT */
    void (*wait_rx)(void *ctx, uint32_t ms);                     /* block until an RX event or ms elapsed */
    /* TX */
    bool (*connected)(void *ctx);                                /* host session open: configured, awake, DTR set */
    size_t (*tx_space)(void *ctx);                               /* free bytes in the TX FIFO */
    void (*tx_queue)(void *ctx, const uint8_t *data, size_t n);  /* append n <= tx_space() bytes */
    void (*tx_kick)(void *ctx);                                  /* start the IN pipe if it is idle with data queued */
    uint32_t (*tx_progress)(void *ctx);                          /* bumped on every completed IN transfer */
    void (*wait_tx)(void *ctx, uint32_t ms);                     /* block until a TX/line event or ms elapsed */
    uint32_t (*now_ms)(void *ctx);
    size_t tx_capacity;                                          /* TX FIFO size */
} m80_usb_port_t;

typedef struct {
    m80_usb_stats_t stats;      /* first member: see m80_usb_stats_t */
    const m80_usb_port_t *port;
    uint32_t tx_timeout_ms;
    volatile uint32_t session;  /* bumped on every session start (USB stack task) */
    volatile bool dtr;          /* last DTR seen since the last (re)configuration (USB stack task) */
    uint32_t rx_session;        /* session the RX stream is in (link task) */
    uint32_t tx_session;        /* session the TX stream is in (writers) */
    bool tx_stalled;            /* a frame timed out and the host has not taken data since */
    uint32_t tx_stall_progress; /* port.tx_progress() when the stall was declared */
} m80_usb_flow_t;

void m80_usb_flow_init(m80_usb_flow_t *f, const m80_usb_port_t *port, uint32_t tx_timeout_ms);
/** SET_CONTROL_LINE_STATE reached the function. A DTR rising edge starts a new session. */
void m80_usb_flow_line_state(m80_usb_flow_t *f, bool dtr);
/** The host (re)configured the device (after a bus reset / re-plug): the next DTR=1 starts a new session. */
void m80_usb_flow_mounted(m80_usb_flow_t *f);
/**
 * m80_transport_t.read: up to cap bytes, waiting at most timeout_ms for the first. Returns the byte count (a lone
 * 0x00 at the start of a session), or 0 on timeout. Never fails and never drops data.
 */
int m80_usb_flow_read(m80_usb_flow_t *f, uint8_t *buf, size_t cap, uint32_t timeout_ms);
/**
 * m80_transport_t.write for one whole wire frame. Returns n when the frame was queued (or discarded because no host
 * session is open), -1 when it was dropped whole (no room in time / stalled / larger than the FIFO). Blocks at most
 * tx_timeout_ms. Never queues part of a frame.
 */
int m80_usb_flow_write(m80_usb_flow_t *f, const uint8_t *buf, size_t n);

#ifdef __cplusplus
}
#endif
