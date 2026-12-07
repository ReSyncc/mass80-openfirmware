/* Power-loss and fault wrapper around a files_fs_t for the profile host tests (profile_testfs.h). */
#include "profile_testfs.h"
#include <string.h>

#define T ((testfs_t *)ctx)
#define IN (T->inner)

static bool take(void **set, void *h)
{
    for (int i = 0; i < TESTFS_HANDLES; i++)
        if (set[i] == h) {
            set[i] = NULL;
            return true;
        }
    return false;
}

static void put(void **set, void *h)
{
    for (int i = 0; i < TESTFS_HANDLES; i++)
        if (!set[i]) {
            set[i] = h;
            return;
        }
}

static bool has(void *const *set, const void *h)
{
    for (int i = 0; i < TESTFS_HANDLES; i++)
        if (set[i] == h) return true;
    return false;
}

/* A mutating call happened: count it; the power goes after the budget. */
static void mutated(testfs_t *t)
{
    t->mutations++;
    if (t->armed && t->budget > 0 && --t->budget == 0) t->dead = true;
}

static int w_mounted(void *ctx) { return T->no_media ? FILES_E_NOMEDIA : IN->mounted(IN->ctx); }

static int w_stat(void *ctx, const char *path, files_stat_t *st)
{
    if (T->dead) return FILES_E_IO;
    return IN->stat(IN->ctx, path, st);
}

static int w_open_read(void *ctx, const char *path, void **f, uint64_t *size)
{
    if (T->dead) return FILES_E_IO;
    int e = IN->open_read(IN->ctx, path, f, size);
    if (!e && T->fail_read[0] && strcmp(path, T->fail_read) == 0) put(T->bad, *f);
    return e;
}

static int w_open_write(void *ctx, const char *path, void **f)
{
    if (T->dead) return FILES_E_IO;
    int e = IN->open_write(IN->ctx, path, f);
    if (!e) put(T->wr, *f);
    mutated(T);
    return e;
}

static int w_read(void *ctx, void *f, uint64_t off, uint8_t *buf, size_t n, size_t *got)
{
    *got = 0;
    if (T->dead || has(T->bad, f)) return FILES_E_IO;
    return IN->read(IN->ctx, f, off, buf, n, got);
}

static int w_write(void *ctx, void *f, const uint8_t *buf, size_t n)
{
    if (T->dead) return FILES_E_IO;
    int e = IN->write(IN->ctx, f, buf, n);
    mutated(T);
    return e;
}

static int w_close(void *ctx, void *f)
{
    take(T->bad, f);
    const bool written = take(T->wr, f);
    const bool dead = T->dead;
    int e = IN->close(IN->ctx, f); /* the handle is released either way */
    if (dead) return FILES_E_IO;
    if (written) mutated(T);
    return e;
}

static int w_opendir(void *ctx, const char *path, void **d)
{
    if (T->dead) return FILES_E_IO;
    return IN->opendir(IN->ctx, path, d);
}

static int w_readdir(void *ctx, void *d, files_dirent_t *e)
{
    if (T->dead) return FILES_E_IO;
    return IN->readdir(IN->ctx, d, e);
}

static void w_closedir(void *ctx, void *d) { IN->closedir(IN->ctx, d); }

static int w_mkdir(void *ctx, const char *path)
{
    if (T->dead) return FILES_E_IO;
    int e = IN->mkdir(IN->ctx, path);
    mutated(T);
    return e;
}

static int w_remove(void *ctx, const char *path)
{
    if (T->dead) return FILES_E_IO;
    int e = IN->remove(IN->ctx, path);
    mutated(T);
    return e;
}

static int w_rename(void *ctx, const char *from, const char *to)
{
    if (T->dead) return FILES_E_IO;
    int e = IN->rename(IN->ctx, from, to);
    mutated(T);
    return e;
}

static int w_space(void *ctx, uint64_t *free_bytes, uint32_t *cluster)
{
    if (T->dead) return FILES_E_IO;
    return IN->space(IN->ctx, free_bytes, cluster);
}

void testfs_init(testfs_t *t, const files_fs_t *inner)
{
    memset(t, 0, sizeof *t);
    t->inner = inner;
    const files_fs_t ops = {
        .ctx = t, .mounted = w_mounted, .stat = w_stat, .open_read = w_open_read, .open_write = w_open_write,
        .read = w_read, .write = w_write, .close = w_close, .opendir = w_opendir, .readdir = w_readdir,
        .closedir = w_closedir, .mkdir = w_mkdir, .remove = w_remove, .rename = w_rename, .space = w_space,
    };
    t->ops = ops;
}

void testfs_cut_after(testfs_t *t, unsigned n)
{
    t->armed = true;
    t->budget = n;
    t->dead = n == 0;
}

void testfs_revive(testfs_t *t)
{
    t->armed = false;
    t->dead = false;
    t->budget = 0;
}
