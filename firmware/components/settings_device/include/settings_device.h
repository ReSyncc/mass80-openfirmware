/*
 * settings_device -- reports of settings changed on the keyboard, the firmware seam of the settings-device feature
 * (docs/contracts/settings-device/README.md "Seams", "Firmware: reports"). Owner: the settings-device-fw lane;
 * consumers: theme-fw (key "theme"), power-fw2 (key "power.override"). Portable C, host-testable.
 *
 * A consumer registers its key with SD_KEY from its own component (which REQUIRES settings_device and is declared with
 * m80_component(), i.e. linked whole-archive) and calls sd_changed(key) when the person changes the setting on the
 * keyboard: true = it will be reported to the attached computer (CHANGED, control method 8), false = no computer is
 * attached and the caller applies its no-computer rule.
 *
 * The signatures below are fixed by the contract; settings-device-fw replaces the bodies (sd_keys_stub.c, committed
 * by the maintainer before the wave-2 lanes branched) and keeps them.
 */
#pragma once
#include <stdbool.h>
#include "m80_reg.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef enum { SD_OUTCOME_OK, SD_OUTCOME_REJECTED, SD_OUTCOME_DROPPED } sd_outcome_t;

typedef struct sd_key {
    struct sd_key *next;        /* registry use */
    const char *id;             /* set by the macro */
    const char *key;            /* wire key, channel.md "Keys in v1" */
    const char *label;          /* toast "<label> failed: <reason>"; NULL = the consumer shows its own */
    /** Write the key's current value as one CBOR item; false = nothing to report (the slot is cleared). Link task. */
    bool (*encode)(void *ctx, m80_cbor_writer_t *w);
    /** The answer to the last report (README "Delivery"); reason is non-NULL for REJECTED. Link task. */
    void (*outcome)(void *ctx, sd_outcome_t o, const char *reason);
    void *ctx;
} sd_key_t;

/*   SD_KEY(theme_key, .key = "theme", .label = "Theme", .encode = theme_encode, .outcome = theme_outcome);  */
#define SD_KEY(id_, ...)                                                                            \
    static sd_key_t sd_key_##id_;                                                                  \
    M80_REG_CTOR(sd_key_##id_##_ctor) { sd_key_register(&sd_key_##id_); }                         \
    static sd_key_t sd_key_##id_ = { .id = #id_, __VA_ARGS__ }

void sd_key_register(sd_key_t *k);
/** The person changed `key` on the keyboard. true = it will be reported (a computer is attached); false = not (the
 *  caller applies its no-computer rule). Any task. */
bool sd_changed(const char *key);
/** A report of `key` is waiting for its answer (sent or not yet sent). Any task. */
bool sd_pending(const char *key);
/** A computer whose service accepts reports is attached (README "Computer attached"). Any task. */
bool sd_attached(void);

#ifdef __cplusplus
}
#endif
