/*
 * power.unlinked_off_s -- the screen's timer while no computer is linked (docs/contracts/clock/ "Screen off without a
 * computer", C10; "Keys"): a keyboard-wide setting (K2), the keyboard its source of truth. 0 (never) or 60-86400 s, a
 * multiple of 60; default 1800. While appstate_linked() is false the state machine's inactivity rule uses
 * dim_after = T - min(60, T / 2) and off_after = T instead of the policy's (power_sm_unlinked_timers); T = 0: no
 * timer dims or turns the screen off. While linked the computer's policy applies (K3).
 *
 *   control GET / SET  "power.unlinked_off_s" (power_unlinked.c): SET stores it (NVS power/unl_off_s, through the
 *                      platform) and it is used at once; ERR 2 "power.unlinked_off_s" for another type or value
 *   Settings           Keyboard -> Screen off (power_rows.c): the row's value is power_unlinked_text(); the Screen
 *                      off page's five choice rows and its caption (power_unlinked_caption())
 *   report             CHANGED "power.unlinked_off_s" when picked on the keyboard with a computer attached (SD_KEY,
 *                      power_kb.c); the computer only acknowledges, whatever it answers the keyboard keeps its value
 *
 * Portable C (host-tested against docs/contracts/clock/fixtures/unlinked_cases.json).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"
#include "power_sm.h" /* POWER_UNLINKED_DEFAULT_S, power_sm_unlinked_timers */

#ifdef __cplusplus
extern "C" {
#endif

#define POWER_UNLINKED_KEY "power.unlinked_off_s"
#define POWER_UNLINKED_MAX_S 86400u

/** 0 or 60-86400 and a multiple of 60. */
bool power_unlinked_valid(uint64_t s);
/** A SET value: an unsigned integer that is valid (no bool, text, float, null or negative). */
bool power_unlinked_from_cbor(m80_cbor_item_t v, uint32_t *out);
/** The value as the Keyboard page shows it: "NEVER", "5 MIN", "1 HOUR", "1 H 30 MIN", "2 HOURS". */
size_t power_unlinked_text(char *buf, size_t n, uint32_t s);
/** The Screen off page's caption: "APPLIES WHILE NO COMPUTER IS CONNECTED." when one of the five choices is the value,
 *  else "NOW <text>, SET FROM A COMPUTER." */
size_t power_unlinked_caption(char *buf, size_t n, uint32_t s);

/** The Screen off page's choices, in page order (design/screens/keyboard/settings.md "Screen off"; the fixture's
 *  "choices"): the rows' titles, shared by the table below and the rows (power_rows.c). */
#define POWER_UNLINKED_LABEL_300 "After 5 minutes"
#define POWER_UNLINKED_LABEL_900 "After 15 minutes"
#define POWER_UNLINKED_LABEL_1800 "After 30 minutes"
#define POWER_UNLINKED_LABEL_3600 "After 1 hour"
#define POWER_UNLINKED_LABEL_0 "Never"
typedef struct {
    uint32_t value;
    const char *row;    /* SD_ROW id */
    const char *label;
} power_unlinked_choice_t;
#define POWER_UNLINKED_CHOICES 5
extern const power_unlinked_choice_t POWER_UNLINKED_CHOICE[POWER_UNLINKED_CHOICES];
/** The choice whose value is s, or NULL (a value a computer set). */
const power_unlinked_choice_t *power_unlinked_choice(uint32_t s);

#ifdef __cplusplus
}
#endif
