/*
 * profile -- section activation, the firmware seam of the profiles feature (docs/contracts/profiles/README.md
 * "Seams", "Firmware: section activation"). Owner: the profiles-fw lane; consumers: theme-fw (sections),
 * settings-device-fw (profile_active_name for the Computer row and the chip), later deck-fw.
 *
 * A consumer registers a section with PROFILE_SECTION from its own component (which REQUIRES profile and is declared
 * with m80_component(), i.e. linked whole-archive). Every activation of a profile -- the neutral one at boot, the
 * session host's cached one after a HELLO, the one a COMMIT installed -- calls every registered section's on_activate
 * exactly once, in ascending order (ties by id), with that section's file of the activated profile.
 *
 * The signatures below are fixed by the contract; profiles-fw replaces the bodies (profile_stub.c, committed by the
 * maintainer before the wave-2 lanes branched) and keeps them.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_reg.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef enum { PROFILE_SOURCE_NEUTRAL = 0, PROFILE_SOURCE_CACHE = 1, PROFILE_SOURCE_SYNC = 2 } profile_source_t;

typedef struct {
    profile_source_t source;
    bool has_host;                /* false for the neutral profile */
    uint8_t host_id[16];          /* valid when has_host */
    uint8_t rev[8];               /* valid when has_host */
    char name[49];                /* the profile's name, "" for neutral */
} profile_activation_t;

typedef enum {
    PROFILE_SECTION_NONE = 0,     /* neutral profile: no host profile is active */
    PROFILE_SECTION_ABSENT,       /* the active host profile has no <name>.cbor */
    PROFILE_SECTION_PRESENT,      /* data, len: the whole file */
    PROFILE_SECTION_TOO_LARGE,    /* the file is larger than max_bytes (not read) */
    PROFILE_SECTION_UNREADABLE,   /* an I/O error while reading it */
} profile_section_status_t;

typedef struct {
    profile_section_status_t status;
    const uint8_t *data;          /* PRESENT only; valid until the callback returns */
    size_t len;
} profile_section_data_t;

typedef struct profile_section {
    struct profile_section *next; /* registry use */
    const char *id;               /* set by the macro */
    const char *name;             /* section name, [a-z][a-z0-9_]{0,23}: file "<name>.cbor" */
    uint32_t max_bytes;           /* largest file handed over (theme: 8192) */
    int order;                    /* callbacks run in ascending order, ties by id */
    void (*on_activate)(void *ctx, const profile_activation_t *a, const profile_section_data_t *d);
    void (*on_store_changed)(void *ctx);  /* optional: after every COMMIT, FORGET and eviction */
    void *ctx;
} profile_section_t;

/*   PROFILE_SECTION(theme_section, .name = "theme", .max_bytes = 8192, .order = 100,
 *                   .on_activate = theme_on_activate, .on_store_changed = theme_on_store);   */
#define PROFILE_SECTION(id_, ...)                                                                      \
    static profile_section_t profile_section_##id_;                                                   \
    M80_REG_CTOR(profile_section_##id_##_ctor) { profile_section_register(&profile_section_##id_); }  \
    static profile_section_t profile_section_##id_ = { .id = #id_, __VA_ARGS__ }

void profile_section_register(profile_section_t *s);

/** The active profile (any task; a consistent copy). */
void profile_active(profile_activation_t *out);
/** The active host profile's name into buf (NUL-terminated, cut to n); false (buf "") for the neutral profile. */
bool profile_active_name(char *buf, size_t n);

/** Calls fn once per cached profile with that profile's section `name` (status ABSENT, PRESENT, TOO_LARGE or
 *  UNREADABLE; data valid during fn). Link task only. Returns the number of profiles visited. For clean-up of
 *  shared caches (theme: /cache/wallpapers/). */
size_t profile_each_section(const char *name,
                            void (*fn)(void *ctx, const uint8_t host_id[16], const profile_section_data_t *d),
                            void *ctx);

/*
 * Rules (normative for profiles-fw; consumers may rely on them), from the contract:
 *  - The boot activation is the hook M80_INIT(profile_boot, M80_PHASE_SETTINGS, 900, ...): a consumer that needs its
 *    own initialisation first does it at M80_PHASE_SETTINGS with an order below 900, or lazily inside on_activate.
 *  - Every activation calls every registered section's on_activate exactly once, in order, also when the section's
 *    bytes did not change (re-applying identical content must be a no-op for the consumer). neutral -> status NONE;
 *    cache / sync -> PRESENT, ABSENT, TOO_LARGE or UNREADABLE.
 *  - The boot activation (neutral) runs on the main task before the UI is built; every other one on the link task.
 *    Callbacks must not block on the link (they may take the LVGL lock and read the card).
 *  - on_store_changed runs on the link task after the activation callbacks of a COMMIT, after a FORGET (and its
 *    neutral activation, if any) and after an eviction.
 *  - For the neutral profile, screens that show the computer's name fall back to appstate_get_host_name().
 */

#ifdef __cplusplus
}
#endif
