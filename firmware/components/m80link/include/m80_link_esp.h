/* ESP-IDF glue: runs an m80_link_t on a FreeRTOS task over an m80_transport_t. */
#pragma once
#include "m80_link.h"
#include "m80_transport.h"
#include "esp_err.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef void (*m80_rx_hook_t)(void *ctx, const m80_hdr_t *h);
typedef void (*m80_poll_hook_t)(void *ctx, m80_link_t *link);

/** Allocate the link and open the transport. Register channel handlers before calling m80_link_esp_run(). */
esp_err_t m80_link_esp_create(const m80_transport_t *t, m80_rx_hook_t on_rx, void *on_rx_ctx, m80_link_t **out);
/**
 * Optional: called on the link task after every m80_link_poll() -- after each transport read, which returns with
 * data or after at most ~100 ms. Set before m80_link_esp_run().
 */
void m80_link_esp_set_poll_hook(m80_link_t *link, m80_poll_hook_t fn, void *ctx);
/** Start the RX/dispatch task. */
esp_err_t m80_link_esp_run(m80_link_t *link);

#ifdef __cplusplus
}
#endif
