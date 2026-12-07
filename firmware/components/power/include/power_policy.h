/*
 * Display power policy (docs/contracts/power/channel.md "Policy map keys"): defaults, validation, CBOR and the NVS
 * blob. Portable C (host-tested).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef enum { POWER_LOCK_OFF = 0, POWER_LOCK_DIM = 1, POWER_LOCK_STAY = 2 } power_on_lock_t;

typedef struct {
    uint32_t dim_after_s;      /* 5..86400 */
    uint32_t off_after_s;      /* dim_after_s..86400 */
    uint8_t dim_level;         /* 1..100 (percent; also the ambient level) */
    uint8_t on_lock;           /* power_on_lock_t */
    bool wake_on_touch;
    uint32_t touch_awake_s;    /* 5..3600 */
    bool always_on_clock;
    bool pixel_shift;
    uint32_t static_limit_s;   /* 60..86400 */
} power_policy_t;

/** The contract's defaults (README "Defaults"): 120, 300, 15, "off", true, 30, false, true, 600. */
void power_policy_default(power_policy_t *p);

/** NULL if *p is within every range, else the first offending key (contract order). */
const char *power_policy_check(const power_policy_t *p);

/**
 * Apply a (possibly partial) policy map onto *p. Unknown keys are ignored. Every given key is type- and
 * range-checked before anything changes: on error *p is untouched, *bad_key names the key (in contract order) and
 * the result is false. A payload that is not a map names "policy".
 */
bool power_policy_apply_cbor(power_policy_t *p, m80_cbor_item_t map, const char **bad_key);

/** The policy as a map with every key (canonical CBOR, the POLICY_GET reply), plus `brightness` when brightness is
 *  0-100 (POLICY_GET always reports the user's level, docs/contracts/gaps1/ "Row 6"; -1 leaves it out). */
void power_policy_write_cbor(const power_policy_t *p, int brightness, m80_cbor_writer_t *w);

/**
 * POLICY_SET's optional `brightness` (docs/contracts/gaps1/ "Row 6"): the user's backlight level, the same value as the
 * control key `brightness`. It is not part of power_policy_t (its only store is the settings key; the policy blob does
 * not carry it). *present says whether the map has the key; false (ERR 2 "brightness") when it is there and not an
 * unsigned integer 0-100 (null included: the service omits the key for a slot without a level). The caller checks it
 * after every other key.
 */
bool power_policy_brightness_cbor(m80_cbor_item_t map, bool *present, uint8_t *level);
#define POWER_BRIGHTNESS_KEY "brightness"

const char *power_on_lock_name(uint8_t on_lock);

/* NVS blob: versioned, fixed size; unpack rejects anything malformed or out of range. */
#define POWER_POLICY_BLOB_LEN 24
size_t power_policy_pack(const power_policy_t *p, uint8_t out[POWER_POLICY_BLOB_LEN]);
bool power_policy_unpack(power_policy_t *p, const uint8_t *buf, size_t n);

#ifdef __cplusplus
}
#endif
