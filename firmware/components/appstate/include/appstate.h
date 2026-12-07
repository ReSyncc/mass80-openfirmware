/*
 * Shared application state ("model") between the host-link services (writers, link task) and the UI (reader,
 * LVGL task). All functions are thread-safe; the UI polls generation counters instead of being called back,
 * so no LVGL call ever happens outside the LVGL task.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_stats.h"

#ifdef __cplusplus
extern "C" {
#endif

#define APPSTATE_LINK_TIMEOUT_MS 15000   /* "linked" = HELLO seen and a frame within this window */
#define APPSTATE_HOST_ID_LEN 16

void appstate_init(void);

/* ---- host link ---- */
void appstate_note_rx(void);                                 /* any valid frame from the host */
/** Contact: ms since the last valid frame from the host (any channel; appstate_note_rx / a HELLO), UINT32_MAX before
 *  any. Seam for power-fw2 (docs/contracts/power/README.md "Follow-up lanes", item 2: D2's 90 s contact timeout). */
uint32_t appstate_rx_age_ms(void);
/** On HELLO. host_id (16 bytes) and host_name are the optional session identity (NULL / "" when absent). */
void appstate_set_host(const char *host, const char *host_ver, const uint8_t *host_id, const char *host_name);
/** The host_id of the last HELLO; false if it carried none. */
bool appstate_get_host_id(uint8_t out[APPSTATE_HOST_ID_LEN]);
void appstate_get_host_name(char *out, size_t n);
bool appstate_linked(void);
void appstate_get_host(char *host, size_t n, char *ver, size_t vn);

/* ---- wall clock: valid = the clock is known (TIME_SET, or kept across a restart: docs/contracts/clock/) ---- */
void appstate_set_time_valid(void);
bool appstate_time_valid(void);

/* ---- host metrics ---- */
void appstate_set_stats(const m80_stats_t *s);
/** Copies the latest stats; returns its generation (0 = nothing received yet). */
uint32_t appstate_get_stats(m80_stats_t *out);

/* ---- settings mirrored for display/INFO ---- */
void appstate_set_brightness(uint8_t pct);
uint8_t appstate_brightness(void);
void appstate_set_pogo(uint8_t v);
uint8_t appstate_pogo(void);

/* ---- UI <-> link (debug / remote control) ---- */
/** Ask the UI to show a screen by name; the UI picks it up on its next refresh. */
void appstate_request_screen(const char *name);
bool appstate_take_screen_request(char *name, size_t n);
/** The UI publishes what it currently displays (key/value text), readable over the link for tests. */
void appstate_set_ui_text(const char *key, const char *value);
bool appstate_get_ui_text(const char *key, char *out, size_t n);
/** Iterate published UI texts: returns false past the end. */
bool appstate_ui_text_at(size_t idx, char *key, size_t kn, char *val, size_t vn);

#ifdef __cplusplus
}
#endif
