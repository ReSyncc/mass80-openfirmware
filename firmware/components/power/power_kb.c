/*
 * The settings-device key power.override (docs/contracts/settings-device/README.md "Keys"; docs/contracts/power/
 * README.md "Keyboard overrides", "Follow-up lanes" item 3): Sleep now and Keep awake on the keyboard, reported to the
 * attached computer, which applies them as power.override and answers with an OVERRIDE (origin link from then on).
 *
 * encode: the last keyboard request (power_core_keyboard_encode). outcome: REJECTED ends the keyboard override if it
 * is still the keyboard's and shows "Keep awake failed: <reason>" / "Sleep now failed: <reason>" (.label NULL: the
 * toast is ours); OK changes nothing (the service's OVERRIDE brings the state); DROPPED does nothing.
 *
 * The keyboard-wide key power.unlinked_off_s (docs/contracts/clock/ "Keys", K2): picked on the Screen off page and
 * reported to an attached computer, which only acknowledges (its time feature); whatever the answer -- {"ok": true},
 * ERR 4 from a service without the key, a refusal no service sends -- the keyboard keeps its value and shows nothing
 * (.label NULL, no revert).
 *
 * Portable C (host-tested: test_host/test_power_kb.c, test_power_unlinked.c).
 */
#include "power_kb.h"
#include "power_core.h"
#include "power_unlinked.h"

static bool kb_encode(void *ctx, m80_cbor_writer_t *w)
{
    (void)ctx;
    return power_core_keyboard_encode(w);
}

static void kb_outcome(void *ctx, sd_outcome_t o, const char *reason)
{
    (void)ctx;
    if (o == SD_OUTCOME_REJECTED) power_core_keyboard_rejected(reason);
}

SD_KEY(power_key, .key = POWER_KB_KEY, .label = NULL, .encode = kb_encode, .outcome = kb_outcome);

const sd_key_t *power_kb_key(void) { return &sd_key_power_key; }

static bool unlinked_encode(void *ctx, m80_cbor_writer_t *w)
{
    (void)ctx;
    m80_cbor_put_uint(w, power_core_unlinked_off());
    return true;
}

static void unlinked_outcome(void *ctx, sd_outcome_t o, const char *reason)
{
    (void)ctx;
    (void)o;
    (void)reason; /* the keyboard owns the value: nothing to revert, nothing to show */
}

SD_KEY(power_unlinked_key, .key = POWER_UNLINKED_KEY, .label = NULL, .encode = unlinked_encode,
       .outcome = unlinked_outcome);

const sd_key_t *power_unlinked_sd_key(void) { return &sd_key_power_unlinked_key; }
