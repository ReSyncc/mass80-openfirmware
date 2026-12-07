/*
 * Host-test filesystem for the profile store: wraps another files_fs_t (the files component's in-memory fakefs) and
 * adds
 *   - power loss: after the n-th mutating call from now (open for writing, write, close of a written file, mkdir,
 *     remove, rename) the power is off -- that call took effect, every later call fails and changes nothing -- until
 *     testfs_revive() (the next boot);
 *   - a read fault: every read of one path fails (open succeeds), for PROFILE_SECTION_UNREADABLE;
 *   - no card.
 */
#pragma once
#include <stdbool.h>
#include "files_core.h"

#define TESTFS_HANDLES 8

typedef struct {
    files_fs_t ops;               /* hand this to the store */
    const files_fs_t *inner;
    bool armed;
    unsigned budget;              /* mutations allowed before the power goes */
    bool dead;
    unsigned mutations;           /* mutating calls so far (all of them, armed or not) */
    bool no_media;
    char fail_read[128];          /* "" = none */
    void *bad[TESTFS_HANDLES];    /* open handles of fail_read */
    void *wr[TESTFS_HANDLES];     /* open handles for writing */
} testfs_t;

void testfs_init(testfs_t *t, const files_fs_t *inner);
/** Power loss after n more mutating calls (0: now). */
void testfs_cut_after(testfs_t *t, unsigned n);
/** Power back on (and no cut armed). */
void testfs_revive(testfs_t *t);
