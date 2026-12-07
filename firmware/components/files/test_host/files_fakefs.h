/*
 * Test doubles for the files core (host tests only): an in-memory filesystem with FAT's semantics where they matter
 * (case-insensitive names, also beyond ASCII; rename refuses an existing target but changes the case of the entry
 * itself, keeps the timestamp and refuses moving a directory into itself; deleted directory entries are reused,
 * removing a non-empty directory is refused, open files can be deleted from under their handle), capacity accounting in
 * clusters, fault injection, and strict checks of how the core uses it (abort() on a double close, a leaked or
 * nested directory scan, a stat of "/"). Plus a reference SHA-256.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "files_core.h"

#define FAKE_NODES 1024
#define FAKE_FILES 4

enum { FAKE_OP_STAT, FAKE_OP_OPEN, FAKE_OP_READ, FAKE_OP_WRITE, FAKE_OP_CLOSE, FAKE_OP_OPENDIR, FAKE_OP_READDIR,
       FAKE_OP_MKDIR, FAKE_OP_REMOVE, FAKE_OP_RENAME, FAKE_OP_SPACE, FAKE_OP_COUNT };

typedef struct {
    bool used, dir;
    int parent;
    uint32_t gen;               /* bumped when the slot is freed: stale handles notice */
    char name[FILES_NAME_MAX + 1];
    uint8_t *data;
    size_t size, cap;
    uint64_t mtime;
} fake_node_t;

typedef struct {
    fake_node_t n[FAKE_NODES];
    struct { bool used; int node; uint32_t gen; } fh[FAKE_FILES];
    struct { bool used; int node; int cursor; } dh;
    uint64_t capacity;
    uint32_t cluster;
    bool mounted;
    uint64_t now;               /* mtime given to written files */
    /* fault injection: every op whose bit is set in fail_mask fails with probability 1/fail_one_in */
    unsigned fail_mask, fail_one_in, rng;
    unsigned faults;            /* injected so far */
    int open_files;
    unsigned calls[FAKE_OP_COUNT];
    files_fs_t ops;
} fakefs_t;

void fakefs_init(fakefs_t *f, uint64_t capacity, uint32_t cluster);
void fakefs_free(fakefs_t *f);
/** Node index of a path ("/" = 0), or -1. Case-insensitive like FAT. */
int fakefs_lookup(const fakefs_t *f, const char *path);
/** Test setup: mkdir -p the parent, then create/replace a file. Returns 0 or a FILES_E_* code. */
int fakefs_put(fakefs_t *f, const char *path, const void *data, size_t n);
int fakefs_mkdirs(fakefs_t *f, const char *path);
/** The full path of a node with its names as stored ("/" for 0) into out; its length, or -1 (unused node, a cycle,
 *  or cap too small). */
int fakefs_path(const fakefs_t *f, int node, char *out, size_t cap);
/** Upper case of a code point as the fake compares names (ASCII, Latin-1, Greek, Cyrillic: FatFs's ff_wtoupper there). */
uint32_t fakefs_upcase(uint32_t cp);
/** Children of a directory (-1 if it is not one). */
int fakefs_children(const fakefs_t *f, const char *path);
uint64_t fakefs_used(const fakefs_t *f);
int fakefs_nodes(const fakefs_t *f);

typedef struct {
    uint32_t h[8];
    uint64_t len;
    uint8_t buf[64];
    size_t n;
} ref_sha256_t;

void ref_sha256_init(ref_sha256_t *s);
void ref_sha256_update(ref_sha256_t *s, const uint8_t *d, size_t n);
void ref_sha256_final(ref_sha256_t *s, uint8_t out[32]);
void ref_sha256(const void *d, size_t n, uint8_t out[32]);
/** files_hash_t over ctx */
files_hash_t ref_sha256_ops(ref_sha256_t *ctx);
