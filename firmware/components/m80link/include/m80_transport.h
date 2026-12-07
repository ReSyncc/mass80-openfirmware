/*
 * Byte-stream transport for the M80 Link. The protocol layer only needs "read some bytes" and
 * "write all of these bytes"; framing and resynchronisation are handled above (m80_frame.h).
 */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct m80_transport {
    const char *name;
    /** Bring the transport up. 0 on success. */
    int (*open)(const struct m80_transport *t);
    /** Read up to cap bytes, waiting at most timeout_ms for the first one. Returns bytes read (0 = timeout) or <0. */
    int (*read)(const struct m80_transport *t, uint8_t *buf, size_t cap, uint32_t timeout_ms);
    /** Write all n bytes (blocking). Returns n or <0. */
    int (*write)(const struct m80_transport *t, const uint8_t *buf, size_t n);
} m80_transport_t;

/** UART backend (CONFIG_M80_LINK_UART_*): what the emulator's UART1 model / TCP bridge talks to. */
const m80_transport_t *m80_transport_uart(void);
/** USB CDC-ACM backend (TinyUSB): the real keyboard's host connection. */
const m80_transport_t *m80_transport_usb_cdc(void);
/** Counters of the USB CDC backend (struct m80_usb_stats, m80_usb_flow.h); NULL when TinyUSB CDC is not built. */
struct m80_usb_stats;
const struct m80_usb_stats *m80_transport_usb_cdc_stats(void);
/** The backend selected by CONFIG_M80_LINK_TRANSPORT. */
const m80_transport_t *m80_transport_default(void);

#ifdef __cplusplus
}
#endif
