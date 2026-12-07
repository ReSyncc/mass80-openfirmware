/*
 * Shared setup of the profile host tests: one card (the files component's in-memory fakefs behind the power-loss /
 * fault wrapper, profile_testfs.h), a reference SHA-256, a controllable clock, captured ACTIVE EVTs, and a private
 * profile core (never the firmware's profile_global(), so no other component's registered section is called).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "files_fakefs.h"
#include "profile_internal.h"
#include "profile_testfs.h"

#define KIT_EVTS 32
#define KIT_CARD_BYTES (64u << 20)
#define KIT_CLUSTER 4096u

typedef struct {
    const char *path;       /* "<section>.cbor" */
    const void *data;
    size_t len;
} kit_file_t;

typedef struct {
    fakefs_t fake;
    testfs_t tfs;
    ref_sha256_t sha_ctx;
    files_hash_t sha;
    profile_env_t env;
    bool clock_valid;
    uint64_t now;
    int nevt;
    struct {
        uint8_t p[96];
        size_t n;
    } evt[KIT_EVTS];
    bool use_link;          /* EVTs go to `link` (wire tests) instead of evt[] */
    m80_link_t *link;
    profile_core_t core;
    uint8_t out[M80_MAX_PAYLOAD];
    size_t out_n;
    const char *msg;
} kit_t;

/** The kit (one static instance): an empty card, clock not valid, a fresh core over `sections` (may be NULL). */
kit_t *kit_start(profile_section_t *const *sections);
/** A device restart: power back on, a fresh core over the same card, boot recovery, the boot activation. */
void kit_reboot(kit_t *k);
/** Release the card's memory. */
void kit_stop(kit_t *k);

/** A complete cached profile written straight onto the card, as a COMMIT leaves it (last_used 0 = no record). */
void kit_seed(kit_t *k, const uint8_t id[16], const uint8_t rev[8], const char *name, const kit_file_t *files, int n,
              uint64_t last_used);
/** A file in a profile's staging, as the files channel leaves it. */
void kit_stage(kit_t *k, const uint8_t id[16], const char *path, const void *data, size_t n);
/** Absolute path of a profile file (suffix "" / ".new" / ".old" for the directory). */
const char *kit_path(const uint8_t id[16], const char *suffix, const char *file);
/** Is the file at path present with exactly these bytes? */
bool kit_file_is(kit_t *k, const char *path, const void *data, size_t n);
bool kit_exists(kit_t *k, const char *path);

/** A HELLO (with host id, or NULL) followed by its tick: the handshake activation. */
void kit_hello(kit_t *k, const uint8_t *host_id);
/** One channel 7 request (payload: canonical CBOR or NULL); reply in k->out / k->out_n, error text in k->msg. */
int kit_req(kit_t *k, uint16_t method, const uint8_t *payload, size_t n);
int kit_req_max(kit_t *k, uint16_t method, const uint8_t *payload, size_t n, size_t max_payload);
/** BEGIN {rev, name} / COMMIT {rev, manifest} / FORGET {host_id} payload builders (into buf, return length). */
size_t kit_begin_payload(uint8_t *buf, size_t cap, const uint8_t rev[8], const char *name);
size_t kit_commit_payload(uint8_t *buf, size_t cap, const uint8_t rev[8], const kit_file_t *files, int n);
size_t kit_forget_payload(uint8_t *buf, size_t cap, const uint8_t id[16]);
/** BEGIN + stage every file + COMMIT; returns the COMMIT's code. */
int kit_sync(kit_t *k, const uint8_t rev[8], const char *name, const kit_file_t *files, int n);

/** sha256 of bytes */
void kit_sha(const void *d, size_t n, uint8_t out[32]);
/** The last captured ACTIVE: host_id (NULL if null), rev, source text. Returns false if none / malformed. */
bool kit_last_active(kit_t *k, uint8_t host_id[16], bool *has_host, uint8_t rev[8], char *source, size_t sn);
