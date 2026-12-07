/*
 * ui_page core (portable, host-tested): when the device sends PAGE_SHOWN {"page"} (docs/contracts/gaps1/README.md
 * "Row 3"). The tick observes the value of GET ui.page (the pager's appstate text "screen") at most every 100 ms:
 *   - a change of the value while a session is live is sent (several changes within one tick: only the last value);
 *   - a change while not linked is remembered and never sent later (the host reads ui.page after its handshake);
 *   - nothing is sent when the value did not change (a HELLO by itself sends nothing), nor for "" (before the UI).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define UI_PAGE_NAME_MAX 16 /* names are [a-z][a-z0-9_]*, shorter than 16 bytes */

typedef struct {
    char seen[UI_PAGE_NAME_MAX]; /* the value at the last tick */
    uint32_t sent;               /* PAGE_SHOWN events sent (diagnostics) */
} ui_page_state_t;

/** One tick with the value now and the link state: true when PAGE_SHOWN {"page": page} is to be sent now. */
bool ui_page_step(ui_page_state_t *s, const char *page, bool linked);
/** PAGE_SHOWN's payload {"page": page}: its length, or -1 if it does not fit. */
int ui_page_payload(const char *page, uint8_t *buf, size_t cap);

#ifdef __cplusplus
}
#endif
