/*
 * profile -- internals shared by the component's portable sources and its host tests (not a seam: consumers use
 * include/profile.h only). Contract: docs/contracts/profiles/ (README "Device storage", "Activation (device)",
 * channel.md).
 *
 *   profile_store.c   the cached profiles on the card: layout, manifest, COMMIT with atomic replacement, boot
 *                     recovery, eviction, FORGET, LIST scan, section reads
 *   profile.c         the PROFILE_SECTION registry, activation and the seam functions of profile.h, the boot hook
 *   profile_chan.c    channel 7 (STATE/BEGIN/COMMIT/FORGET/LIST, ACTIVE), the tick and HELLO hooks, dbg.profile
 *   profile_esp.c     ESP-IDF only: the card (FatFs), SHA-256 (mbedTLS), clock, lock, boot recovery
 *
 * Everything but profile_esp.c is portable C (no ESP-IDF), compiled into the host tests, and runs against an injected
 * environment (profile_env_t): the filesystem and hash types are the files component's (files_core.h), so the host
 * tests run the store over the files component's in-memory FAT-like filesystem.
 *
 * Card layout (README "Device storage"):
 *
 *   /hosts/<host_id hex>/manifest.cbor   {"v": 1, "host_id": bytes(16), "rev": bytes(8), "name": text,
 *                                         "files": {text: bytes(32)}}; written last: it makes a profile complete
 *   /hosts/<host_id hex>/<section>.cbor  one per manifest entry
 *   /hosts/<host_id hex>/last_used       CBOR uint, Unix seconds of the last activation (absent = 0; device-private,
 *                                        never a section name: those end in ".cbor"; not part of the rev or of "bytes")
 *   /hosts/<host_id hex>/.incoming/      staging, filled by the host through the files channel
 *
 * Atomic replacement (COMMIT): the complete new profile is built in /hosts/<hex>.new (copies of the staged and the
 * kept files, then last_used, then the manifest), then /hosts/<hex> is renamed to /hosts/<hex>.old and
 * /hosts/<hex>.new to /hosts/<hex> -- that rename is the commit point -- and /hosts/<hex>.old is deleted. Boot
 * recovery (profile_store_recover) finishes or rolls back whatever a reset interrupted, before the first activation:
 * a valid /hosts/<hex> wins (leftover .new / .old are deleted); otherwise a complete .new (every file re-hashed) is
 * renamed into place; otherwise a valid .old is renamed back. Staging and incomplete profile directories are removed.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "files_core.h"
#include "m80_cbor.h"
#include "profile.h"

#ifdef __cplusplus
extern "C" {
#endif

enum { PROFILE_STATE = 1, PROFILE_BEGIN = 2, PROFILE_COMMIT = 3, PROFILE_ACTIVE = 4, PROFILE_FORGET = 5,
       PROFILE_LIST = 6 };

#define PROFILE_CHAN 7
#define PROFILE_HOST_ID_LEN 16
#define PROFILE_REV_LEN 8
#define PROFILE_SHA_LEN 32
#define PROFILE_NAME_MAX 48           /* bytes of UTF-8 */
#define PROFILE_MAX_FILES 16          /* manifest entries */
#define PROFILE_MAX_PROFILES 16       /* BEGIN evicts beyond this */
#define PROFILE_SECTION_NAME_MAX 24   /* [a-z][a-z0-9_]{0,23} */
#define PROFILE_PATH_MAX 30           /* "<section>.cbor" + NUL */
#define PROFILE_SCAN_MAX 40           /* profile directories looked at (the card may hold more than 16 if a computer
                                         copied them there; the rest are ignored) */
#define PROFILE_MANIFEST_MAX 1280     /* largest manifest.cbor (16 entries of the longest names fit) */
#define PROFILE_DBG_SECTIONS 16       /* sections dbg.profile reports */

#define PROFILE_HOSTS_DIR "/hosts"
#define PROFILE_MANIFEST_FILE "manifest.cbor"
#define PROFILE_LAST_USED_FILE "last_used"
#define PROFILE_STAGING_DIR ".incoming"

/* ------------------------------------------------------------------------------------------------ names */

/** [a-z][a-z0-9_]{0,23} */
bool profile_section_name_ok(const char *s, size_t n);
/** A manifest path: "<section>.cbor" with a valid section name, not "manifest.cbor". */
bool profile_manifest_path_ok(const char *s, size_t n);
/** A profile name: 1..48 bytes of well-formed UTF-8 without NUL. */
bool profile_name_ok(const char *s, size_t n);
/** "<32 lowercase hex>" into out[33]. */
void profile_hex(const uint8_t id[PROFILE_HOST_ID_LEN], char out[2 * PROFILE_HOST_ID_LEN + 1]);

/* ------------------------------------------------------------------------------------------------ manifest */

typedef struct {
    char path[PROFILE_PATH_MAX];
    uint8_t sha256[PROFILE_SHA_LEN];
} profile_file_t;

typedef struct {
    uint8_t host_id[PROFILE_HOST_ID_LEN];
    uint8_t rev[PROFILE_REV_LEN];
    char name[PROFILE_NAME_MAX + 1];
    uint8_t nfiles;
    profile_file_t files[PROFILE_MAX_FILES]; /* sorted by path (bytewise) */
} profile_manifest_t;

/** Parse a manifest map {text: bytes(32)} (COMMIT "manifest", the stored "files"): at most 16 entries, valid paths,
 *  32-byte hashes, no duplicates. Fills files/nfiles sorted by path. */
bool profile_files_parse(m80_cbor_item_t map, profile_manifest_t *m);
/** Write the {path: sha} map. */
void profile_files_write(m80_cbor_writer_t *w, const profile_manifest_t *m);
/** Encode the stored manifest.cbor (canonical CBOR). Returns its length or -1. */
int profile_manifest_encode(const profile_manifest_t *m, uint8_t *buf, size_t cap);
/** Decode and validate a stored manifest.cbor (v 1, host_id 16, rev 8, name, files). */
bool profile_manifest_decode(const uint8_t *buf, size_t n, profile_manifest_t *m);
/** The entry for path, or NULL. */
const profile_file_t *profile_manifest_find(const profile_manifest_t *m, const char *path);

/* ------------------------------------------------------------------------------------------------ store */

enum { PROFILE_DIR_LIVE = 1, PROFILE_DIR_NEW = 2, PROFILE_DIR_OLD = 4 }; /* /hosts/<hex>, <hex>.new, <hex>.old */

/** Called after every mutating filesystem step of a COMMIT (1, 2, ...): the test builds' power-loss hook. */
typedef void (*profile_step_fn)(void *ctx, unsigned step);

typedef struct {
    const files_fs_t *fs;       /* NULL: no card */
    const files_hash_t *hash;
    profile_step_fn step;       /* COMMIT steps (optional) */
    void *step_ctx;
    unsigned steps;             /* mutating steps of the COMMIT in progress / the last one */
    unsigned commit_point;      /* the first step of the last COMMIT after which a reset keeps the new profile (boot
                                   recovery finishes it): the current profile renamed aside, or -- with no complete
                                   profile in place -- the new manifest written; 0 = none */
    bool in_commit;
    char tree[FILES_TREE_PATH_MAX + 1];
    char p1[96], p2[96];
    char dl[48], dn[48], dold[48];  /* /hosts/<hex>, /hosts/<hex>.new, /hosts/<hex>.old */
    struct {
        uint8_t id[PROFILE_HOST_ID_LEN];
        uint8_t kinds;          /* PROFILE_DIR_* bits */
    } hosts[PROFILE_SCAN_MAX];
    files_dirent_t de;
    files_stat_t st;
    uint8_t io[512];            /* copy / hash chunks (the SHA accelerator's CPU-fed block size) */
    uint8_t mbuf[PROFILE_MANIFEST_MAX];
    profile_manifest_t cur;     /* COMMIT: the profile being replaced */
    profile_manifest_t chk;     /* recovery and validation scratch */
} profile_store_t;

/** One cached profile, as LIST reports it. */
typedef struct {
    uint8_t host_id[PROFILE_HOST_ID_LEN];
    uint8_t rev[PROFILE_REV_LEN];
    char name[PROFILE_NAME_MAX + 1];
    uint64_t bytes;
    uint64_t last_used;
} profile_info_t;

/** Outcome of a store operation: code 0 or an M80_ERR_* with msg (msg points into the store or a literal). */
typedef struct {
    int code;
    const char *msg;
    char buf[64];
} profile_result_t;

void profile_store_init(profile_store_t *st, const files_fs_t *fs, const files_hash_t *hash);
/** Card present and mounted. */
bool profile_store_present(profile_store_t *st);
/** Boot: finish or roll back interrupted replacements, remove every staging directory and every incomplete profile
 *  directory. */
void profile_store_recover(profile_store_t *st);
/** The valid cached profile of host_id into m (bytes / last_used optional). 0, FILES_E_NOENT (not cached) or an I/O
 *  error. */
int profile_store_load(profile_store_t *st, const uint8_t host_id[PROFILE_HOST_ID_LEN], profile_manifest_t *m,
                       uint64_t *bytes, uint64_t *last_used);
/** Every valid cached profile (by host id), at most max. Returns the count, or a negative FILES_E_*. */
int profile_store_scan(profile_store_t *st, profile_info_t *out, size_t max);
/** Remove every profile's staging directory (HELLO). */
void profile_store_clear_staging(profile_store_t *st);
/** True if any profile directory has a staging directory. */
bool profile_store_has_staging(profile_store_t *st);
/** BEGIN: empty staging for host_id (created with its parents). */
int profile_store_begin(profile_store_t *st, const uint8_t host_id[PROFILE_HOST_ID_LEN], profile_result_t *res);
/** BEGIN's eviction: while at least PROFILE_MAX_PROFILES valid profiles exist and none is session's, remove the least
 *  recently used one that is neither session's nor active's (active may be NULL). Ties: smallest host id. scratch
 *  holds the scan (max entries). Returns the number evicted, or a negative FILES_E_*. */
int profile_store_evict(profile_store_t *st, profile_info_t *scratch, size_t max, const uint8_t *session,
                        const uint8_t *active);
/** COMMIT: install the profile `want` (host_id, rev, name, files) from the staging and the current profile, atomically.
 *  last_used is written into the new profile when non-zero. */
int profile_store_commit(profile_store_t *st, const profile_manifest_t *want, uint64_t last_used,
                         profile_result_t *res);
/** FORGET: remove a valid cached profile (FILES_E_NOENT if there is none). The manifest goes first, so an
 *  interrupted removal leaves an incomplete directory, which boot removes. */
int profile_store_forget(profile_store_t *st, const uint8_t host_id[PROFILE_HOST_ID_LEN]);
/** Record a profile's last activation (Unix seconds; 0 removes the record). Errors are not fatal (LIST shows 0). */
int profile_store_set_last_used(profile_store_t *st, const uint8_t host_id[PROFILE_HOST_ID_LEN], uint64_t t);

/** Read section file `path` of the cached profile host_id (m: its manifest): ABSENT if m does not list it, TOO_LARGE
 *  if larger than max (not read; *len = its size), else read into a buffer from alloc (PRESENT, *len bytes) or
 *  UNREADABLE. The caller frees *buf whenever it is not NULL. */
profile_section_status_t profile_store_read(profile_store_t *st, const uint8_t host_id[PROFILE_HOST_ID_LEN],
                                            const profile_manifest_t *m, const char *path, uint32_t max,
                                            void *(*alloc)(size_t), uint8_t **buf, size_t *len);

/* ------------------------------------------------------------------------------------------------ core */

typedef struct {
    void *ctx;
    const files_fs_t *fs;                         /* NULL: no card */
    const files_hash_t *hash;
    bool (*clock_valid)(void *ctx);               /* the clock is known (TIME_SET, or kept across a restart) */
    uint64_t (*now_s)(void *ctx);                 /* Unix seconds */
    void (*send_evt)(void *ctx, uint16_t method, const uint8_t *payload, size_t n);
    void (*lock)(void *ctx);                      /* guards the active profile (profile_active from any task) */
    void (*unlock)(void *ctx);
    void *(*alloc)(size_t n);                     /* section data (default malloc) */
    void (*free)(void *p);
    void (*halt)(void *ctx, unsigned step);       /* test builds: dbg.profile "halt_at" reached (never returns) */
    uint32_t (*stack_free)(void *ctx);            /* optional: the calling task's least free stack so far, bytes */
    void (*boot_stage)(void *ctx, bool done);     /* optional: the start-up stage "profile" (components/boot) begins
                                                     (false) / ends (true) around the boot activation */
} profile_env_t;

typedef enum { PROFILE_PEND_NONE = 0, PROFILE_PEND_HANDSHAKE, PROFILE_PEND_SYNC, PROFILE_PEND_NEUTRAL } profile_pend_t;

typedef struct {
    char name[PROFILE_SECTION_NAME_MAX + 1];
    profile_section_status_t status;
    uint32_t bytes;
} profile_dbg_section_t;

typedef struct {
    profile_env_t env;
    profile_section_t *const *sections;           /* list head (the registry, or a test's own list) */
    profile_store_t store;
    /* the active profile (under env.lock) */
    profile_activation_t active;
    uint32_t activations;
    profile_dbg_section_t dbg[PROFILE_DBG_SECTIONS];
    uint8_t ndbg;
    uint32_t store_changes;                       /* on_store_changed rounds so far */
    /* link task only */
    bool session_host;                            /* the session's HELLO carried a host_id */
    uint8_t host_id[PROFILE_HOST_ID_LEN];
    bool begun;                                   /* a BEGIN of this session, not yet committed */
    profile_manifest_t want;                      /* BEGIN: rev + name; COMMIT: + host_id, files */
    profile_manifest_t req;                       /* the COMMIT request being checked */
    profile_pend_t pending;
    bool store_changed;                           /* on_store_changed due after the pending activation */
    bool stamp_due;                               /* the active profile was activated before the clock was valid */
    uint32_t halt_at;                             /* test builds: halt the next COMMIT after this step (0 = off) */
    profile_manifest_t act;                       /* the manifest of the activation in progress */
    profile_manifest_t each;                      /* profile_each_section */
    profile_info_t scan[PROFILE_SCAN_MAX];
    profile_result_t res;
} profile_core_t;

/** env may be NULL (no card, no clock, no events); sections is the registry head to use. */
void profile_core_init(profile_core_t *c, const profile_env_t *env, profile_section_t *const *sections);
/** The boot activation: neutral, no card access (M80_PHASE_SETTINGS, main task). */
void profile_core_boot(profile_core_t *c);
/** Boot recovery on the card (M80_PHASE_LINK, before the link task runs). */
void profile_core_recover(profile_core_t *c);
/** Every HELLO (link task, before the response): the new session; the activation follows in the next tick. */
void profile_core_hello(profile_core_t *c, bool has_host_id, const uint8_t host_id[PROFILE_HOST_ID_LEN]);
/** Link task, every tick and before every channel 7 request: the pending activation (+ ACTIVE, on_store_changed),
 *  and the clock stamp of an activation made before the clock was valid. */
void profile_core_tick(profile_core_t *c);
/** One channel 7 request. body as validated by the link (body.p NULL if empty); max_payload bounds the reply.
 *  Returns 0 (reply written to w) or an M80_ERR_* code with *err_msg. */
int profile_core_request(profile_core_t *c, uint16_t method, m80_cbor_item_t body, size_t max_payload,
                         m80_cbor_writer_t *w, const char **err_msg);
/** dbg.profile value. */
void profile_core_dbg(profile_core_t *c, m80_cbor_writer_t *w);
/** SET dbg.profile {"halt_at": uint}. Returns 0 or an M80_ERR_* code with *err_msg. */
int profile_core_dbg_set(profile_core_t *c, m80_cbor_item_t value, const char **err_msg);
void profile_core_active(profile_core_t *c, profile_activation_t *out);
size_t profile_core_each_section(profile_core_t *c, const char *name,
                                 void (*fn)(void *ctx, const uint8_t host_id[16], const profile_section_data_t *d),
                                 void *ctx);

/** Insert s into the list at *head, sorted by (order, id) (the registry's rule; tests build private lists with it). */
void profile_section_insert(profile_section_t **head, profile_section_t *s);

/** The firmware's core (used by the seam functions, the channel and the hooks) and its environment (profile_esp.c
 *  installs the device's at M80_PHASE_SETTINGS; the host tests run without one: no card). */
profile_core_t *profile_global(void);
void profile_global_install(const profile_env_t *env);

#ifdef __cplusplus
}
#endif
