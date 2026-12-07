/*
 * The clock (docs/contracts/clock/README.md "Seams" CK1; owner clock-fw; consumers home-fw, clock-power-fw, and
 * svc_control.c through the weak references of CK2). Portable C; consumers REQUIRES clock.
 *
 * Signatures fixed by the contract. Built by clock-fw (clock_esp.c, clock_core.c), which replaced the P2 stub: the
 * state is the record's (none / synced / kept), clock_h12() is NVS clock/h12, TIME_SET keeps the time across restarts
 * and INFO carries "clock".
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef enum { CLOCK_NONE = 0, CLOCK_SYNCED = 1, CLOCK_KEPT = 2 } clock_state_t;

/** README "States". Any task. */
clock_state_t clock_state(void);
/** The keyboard-wide 12-hour setting (control key clock.h12; NVS clock/h12; false = 24-hour). Any task. */
bool clock_h12(void);
/** The clock's own text: "09:41" (24-hour) or "9:41" (12-hour, no AM or PM). Writes at most 6 bytes including the
 *  NUL (n >= 6), returns the length. Pure. fixtures/rows_text.json "format_hm". */
size_t clock_format_hm(char *buf, size_t n, int hour, int minute, bool h12);

/* Called by svc_control.c through weak references (pre-commit P3), on the link task. */
/** TIME_SET was applied: the wall clock just before it (before_us, Unix µs, meaningful iff before_valid), the time it
 *  set (set_us) and the TZ rule now in effect, as applied (README "TIME_SET"). */
void clock_on_time_set(int64_t before_us, bool before_valid, int64_t set_us, const char *tz);
/** Write the INFO entry "clock" (key and value) into the open INFO map (channel.md). */
void clock_info(m80_cbor_writer_t *w);

#ifdef __cplusplus
}
#endif
