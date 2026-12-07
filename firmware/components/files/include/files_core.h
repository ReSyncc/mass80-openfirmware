/*
 * Channel 2 (files) on the device: the portable core (docs/protocol/chan-2-files.md, docs/contracts/files/).
 *
 *   files_path_check()   device path validation (absolute, '/'-separated, UTF-8, nothing FAT would reject or alter)
 *   files_core_*()       every request (STAT, LIST, WRITE_BEGIN/CHUNK/END, READ, DELETE, MKDIR, RENAME) and the upload
 *                        state machine, against an injected filesystem (files_fs_t) and SHA-256 (files_hash_t)
 *   files_dup_*()        replies of completed requests, for retried REQs (deferred replies bypass the link's cache)
 *
 * No OS, no allocation, no threads: the ESP-IDF glue (files_esp.c) runs the core on one worker task and the FatFs /
 * mbedTLS backends live in files_fatfs.c; the host tests (test_host/) drive the core over an in-memory filesystem.
 *
 * Upload rules (v1 clarifications): one transfer at a time (a second WRITE_BEGIN is ERR 3); data is staged in
 * FILES_STAGING (reserved, hidden from LIST), hashed while it streams in and renamed into place by WRITE_END only if
 * the SHA-256 matches (else ERR 7 "hash mismatch" and the staged data is deleted -- also for a WRITE_END before all
 * data arrived, which is how a host cancels an upload); a chunk at an offset other than the expected one is ERR 2
 * carrying "next" (an empty chunk at the expected offset just reports "next": a host probing whether its upload still
 * exists); a transfer idle for 60 s, or any transfer when a HELLO arrives, is discarded. Sizes are bytes. LIST
 * entries carry "mtime" (Unix seconds) when the card has a valid timestamp for them; STAT always does (0 = none).
 *
 * RENAME (docs/contracts/gaps1/README.md "Row 24"): moves a file or directory anywhere on the card, keeping its
 * timestamp, never replacing anything; the contract's checks run in its order (files_core.c do_rename). Names compare
 * as FAT compares them: case-insensitively, through the filesystem's upcase() (a change of case only renames). It
 * neither waits for nor cancels an upload, and never answers ERR 3.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"

#ifdef __cplusplus
extern "C" {
#endif

enum {
    FILES_STAT = 1, FILES_LIST = 2, FILES_WRITE_BEGIN = 3, FILES_WRITE_CHUNK = 4, FILES_WRITE_END = 5,
    FILES_READ = 6, FILES_DELETE = 7, FILES_MKDIR = 8, FILES_RENAME = 9,
};

#define FILES_PATH_MAX 255          /* bytes in a device path (= m80-proto MAX_PATH_LEN) */
#define FILES_NAME_MAX 255          /* bytes in a listed entry name (FatFs FF_LFN_BUF) */
#define FILES_TREE_PATH_MAX 1024    /* deepest path a recursive DELETE can reach (cards written by a computer) */
/* Upload staging directory: reserved (ERR 5), hidden from LIST, removed when no upload needs it. A plain 8.3 name on
 * purpose: FAT gives a long name such as ".m80tmp" a second, short alias ("M80TMP~1") that would bypass the
 * reservation, while "m80tmp" is a single short entry that FAT matches case-insensitively, as the check does. */
#define FILES_STAGING "/m80tmp"
#define FILES_IDLE_MS 60000u        /* an upload without WRITE_* for this long is discarded */
#define FILES_LIST_MAX_ENTRIES 64   /* per LIST page (fewer if the page would not fit the negotiated frame) */
#define FILES_IO_MIN 4096           /* the I/O buffer must hold a whole chunk / READ reply */

/* ------------------------------------------------------------------------------------------------ paths */

typedef enum {
    FILES_PATH_OK = 0,
    FILES_PATH_NOT_ABSOLUTE,  /* empty or not starting with '/' */
    FILES_PATH_TOO_LONG,      /* > FILES_PATH_MAX bytes */
    FILES_PATH_DOTDOT,        /* a ".." component */
    FILES_PATH_BAD_COMPONENT, /* an empty ("//", trailing '/') or "." component */
    FILES_PATH_CONTROL,       /* NUL or another control character (C0, DEL, C1) */
    FILES_PATH_BAD_CHAR,      /* a character FAT rejects: \ * : < > | " ? */
    FILES_PATH_BAD_UTF8,      /* malformed, overlong, surrogate or > U+10FFFF */
    FILES_PATH_TRAILING,      /* a component ending in '.' or ' ' (FatFs would silently drop them) */
} files_path_err_t;

/** Validate a device path of n bytes (not NUL-terminated; an embedded NUL is an error). "/" (the root) is valid. */
files_path_err_t files_path_check(const char *p, size_t n);
const char *files_path_strerror(files_path_err_t e);
/** True if a valid path is the staging directory or inside it (ASCII case-insensitive, as FAT compares names). */
bool files_path_is_reserved(const char *p);
/** True if a directory entry name (in the root) is the staging directory's. */
bool files_name_is_staging(const char *name);

/* ------------------------------------------------------------------------------------------------ backends */

/* Filesystem results: 0 or one of these. */
enum {
    FILES_OK = 0,
    FILES_E_NOENT = -1,    /* no such file or directory (or a parent is missing) */
    FILES_E_EXIST = -2,    /* already exists */
    FILES_E_NOSPC = -3,    /* card full (or its root directory is) */
    FILES_E_IO = -4,       /* anything else the card or filesystem reports */
    FILES_E_NOMEDIA = -5,  /* no card mounted */
    FILES_E_DENIED = -6,   /* not allowed (directory not empty, read-only entry) */
    FILES_E_INVAL = -7,    /* the filesystem rejected a name */
    FILES_E_TOOLONG = -8,  /* a path deeper than FILES_TREE_PATH_MAX */
    FILES_E_LOOP = -9,     /* rename: `to` is inside the directory `from` (also when reached through another name) */
};

typedef struct {
    bool dir;
    uint64_t size;          /* 0 for directories */
    uint64_t mtime;         /* Unix seconds, 0 if unknown */
} files_stat_t;

typedef struct {
    char name[FILES_NAME_MAX + 1];
    bool dir;
    uint64_t size;
    uint64_t mtime;         /* Unix seconds, 0 if unknown */
} files_dirent_t;

/** All paths are absolute device paths (validated, NUL-terminated). Handles are opaque. One call at a time. */
typedef struct {
    void *ctx;
    int (*mounted)(void *ctx);                                              /* FILES_OK or FILES_E_NOMEDIA */
    int (*stat)(void *ctx, const char *path, files_stat_t *st);             /* never asked for "/" */
    int (*open_read)(void *ctx, const char *path, void **f, uint64_t *size);
    int (*open_write)(void *ctx, const char *path, void **f);               /* create or truncate */
    /* read up to n bytes at off; *got < n only at the end of the file */
    int (*read)(void *ctx, void *f, uint64_t off, uint8_t *buf, size_t n, size_t *got);
    int (*write)(void *ctx, void *f, const uint8_t *buf, size_t n);         /* all n bytes, or an error */
    int (*close)(void *ctx, void *f);                                       /* flushes; reports a failed flush */
    int (*opendir)(void *ctx, const char *path, void **d);
    int (*readdir)(void *ctx, void *d, files_dirent_t *e);                  /* 1 entry, 0 end, < 0 error */
    void (*closedir)(void *ctx, void *d);
    int (*mkdir)(void *ctx, const char *path);                              /* parent must exist */
    int (*remove)(void *ctx, const char *path);                             /* a file or an empty directory */
    /* A file or a directory (with everything in it), keeping its timestamp. `to` must not exist, except as `from`
     * itself under another case (then only the case changes, as FatFs does); FILES_E_LOOP for a directory moved
     * into itself. */
    int (*rename)(void *ctx, const char *from, const char *to);
    int (*space)(void *ctx, uint64_t *free_bytes, uint32_t *cluster_bytes);
    /* Optional: a BMP code point (U+0080..U+FFFF) upper-cased as the filesystem compares names (FatFs ff_wtoupper);
     * NULL compares ASCII letters case-insensitively and everything else exactly. */
    uint32_t (*upcase)(void *ctx, uint32_t cp);
} files_fs_t;

/** Streaming SHA-256 (one upload at a time, so one context). */
typedef struct {
    void *ctx;
    void (*start)(void *ctx);
    void (*update)(void *ctx, const uint8_t *data, size_t n);
    void (*finish)(void *ctx, uint8_t out[32]);
} files_hash_t;

/* ------------------------------------------------------------------------------------------------ core */

typedef struct {
    const files_fs_t *fs;
    const files_hash_t *hash;
    uint8_t *io;            /* scratch for chunk data and READ replies (DMA-capable on the device) */
    size_t io_len;          /* >= FILES_IO_MIN */
    uint32_t first_xfer;    /* first transfer id (0 is never used) */
} files_env_t;

/** Outcome of one request: code 0 = RSP (payload in the writer), else an M80_ERR_* code with msg. */
typedef struct {
    int code;
    const char *msg;
    bool has_next;          /* ERR 2 for WRITE_CHUNK at a wrong offset carries "next" */
    uint64_t next;
} files_result_t;

typedef struct {
    uint16_t off, len;      /* name in the arena (NUL-terminated, len excludes it) */
    bool dir;
    uint64_t size;
    uint64_t mtime;         /* 0 = not sent */
} files_list_ent_t;

typedef struct {
    files_env_t env;
    uint32_t next_xfer;
    struct {                /* the upload in progress */
        bool active;
        uint32_t id;
        uint32_t chunk;
        uint64_t size, written;
        uint32_t last_ms;
        void *f;
        uint8_t sha256[32];
        char path[FILES_PATH_MAX + 1];
        char tmp[48];
    } x;
    struct {                /* READ keeps the last file open, so sequential reads need no reopen and re-seek */
        void *f;
        uint64_t size;
        uint32_t last_ms;
        char path[FILES_PATH_MAX + 1];
    } rd;
    files_stat_t st;
    files_dirent_t de;
    char path[FILES_PATH_MAX + 1];
    char path2[FILES_PATH_MAX + 1];
    char tree[FILES_TREE_PATH_MAX + 1];
    char msg[112];
    /* LIST page under construction: the smallest names after `after` that fit */
    files_list_ent_t list[FILES_LIST_MAX_ENTRIES + 1];
    char cutoff[FILES_NAME_MAX + 1];
    char after[FILES_NAME_MAX + 1];
    char arena[4096 + FILES_NAME_MAX + 1];   /* kept names fit one frame, plus the one being inserted */
} files_core_t;

void files_core_init(files_core_t *c, const files_env_t *env);
/** At boot (worker task, before any request): delete whatever an interrupted upload left in the staging area. */
void files_core_boot(files_core_t *c);
/**
 * Handle one request. body is the validated payload (body.p == NULL if empty); max_payload bounds the reply (the
 * negotiated frame minus header and CRC); w writes the RSP payload (capacity >= max_payload). Returns res->code.
 */
int files_core_request(files_core_t *c, uint16_t method, m80_cbor_item_t body, uint32_t now_ms, size_t max_payload,
                       m80_cbor_writer_t *w, files_result_t *res);
/** Periodic (worker): discards an upload idle for FILES_IDLE_MS, closes a READ handle idle as long. */
void files_core_tick(files_core_t *c, uint32_t now_ms);
/** A new host session (HELLO): discard the upload in progress, if any. */
void files_core_discard(files_core_t *c);
/** Encode the ERR payload {"code", "msg"[, "next"]} for a non-zero result. Returns its length or -1. */
int files_err_payload(uint8_t *buf, size_t cap, const files_result_t *res);
/** Chunk size the device offers for a given max payload (also bounded by the I/O buffer). */
uint32_t files_chunk_size(size_t max_payload, size_t io_len);

/* ------------------------------------------------------------------------------------------------ retries */

/* Remembered replies of completed requests, keyed by (seq, method, payload CRC, payload length) like the link's own
 * duplicate cache: a REQ retried with the same seq is answered with the same bytes instead of running again (an
 * upload chunk must not be applied twice). Larger replies (LIST, READ) are not kept: those requests are idempotent. */
#define FILES_DUP_SLOTS 8
#define FILES_DUP_MAX_REPLY 128
#define FILES_DUP_WINDOW_MS 10000u

typedef struct {
    uint16_t seq, method, crc;
    uint16_t len;
} files_reqkey_t;

typedef struct {
    bool used;
    files_reqkey_t k;
    uint32_t at_ms;
    uint8_t kind;           /* M80_KIND_RSP or M80_KIND_ERR */
    uint16_t n;
    uint8_t p[FILES_DUP_MAX_REPLY];
} files_dup_entry_t;

typedef struct {
    files_dup_entry_t e[FILES_DUP_SLOTS];
    uint8_t next;
} files_dup_t;

files_reqkey_t files_reqkey(uint16_t seq, uint16_t method, const uint8_t *payload, size_t plen);
bool files_reqkey_eq(const files_reqkey_t *a, const files_reqkey_t *b);
/** The remembered reply for a retried request, or NULL. */
const files_dup_entry_t *files_dup_find(const files_dup_t *d, const files_reqkey_t *k, uint32_t now_ms);
void files_dup_store(files_dup_t *d, const files_reqkey_t *k, uint8_t kind, const uint8_t *p, size_t n,
                     uint32_t now_ms);
void files_dup_clear(files_dup_t *d);

#ifdef __cplusplus
}
#endif
