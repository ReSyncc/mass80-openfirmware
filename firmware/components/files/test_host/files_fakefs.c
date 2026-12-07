/* In-memory filesystem and reference SHA-256 for the files host tests (files_fakefs.h). */
#include "files_fakefs.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void die(const char *what)
{
    fprintf(stderr, "fakefs: core misused the filesystem: %s\n", what);
    abort();
}

static unsigned rnd(fakefs_t *f)
{
    unsigned x = f->rng ? f->rng : 0x9E3779B9u;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    return f->rng = x;
}

/* Should this call fail (fault injection)? */
static bool fault(fakefs_t *f, int op)
{
    f->calls[op]++;
    if (!(f->fail_mask & (1u << op)) || !f->fail_one_in) return false;
    if (rnd(f) % f->fail_one_in) return false;
    f->faults++;
    return true;
}

uint32_t fakefs_upcase(uint32_t cp)
{
    if (cp >= 'a' && cp <= 'z') return cp - 'a' + 'A';
    if (cp >= 0xE0 && cp <= 0xFE && cp != 0xF7) return cp - 0x20;   /* Latin-1: à..þ (not ÷) */
    if (cp >= 0x3B1 && cp <= 0x3C9 && cp != 0x3C2) return cp - 0x20; /* Greek α..ω (not final sigma) */
    if (cp >= 0x430 && cp <= 0x44F) return cp - 0x20;                 /* Cyrillic а..я */
    if (cp >= 0x450 && cp <= 0x45F) return cp - 0x50;                 /* Cyrillic ѐ..џ */
    return cp;
}

/* The next code point of UTF-8 text s[*i..n) (names are valid UTF-8: the core validated them). */
static uint32_t next_cp(const char *s, size_t *i, size_t n)
{
    const uint8_t *p = (const uint8_t *)s + *i;
    uint32_t cp = p[0];
    size_t k = 1;
    if (cp >= 0xF0) { cp &= 0x07; k = 4; }
    else if (cp >= 0xE0) { cp &= 0x0F; k = 3; }
    else if (cp >= 0xC0) { cp &= 0x1F; k = 2; }
    if (k > n - *i) die("truncated UTF-8 in a name");
    for (size_t j = 1; j < k; j++) cp = (cp << 6) | (p[j] & 0x3F);
    *i += k;
    return cp;
}

/* Names compare as FAT compares them: code point by code point, upper-cased (fakefs_upcase, FatFs's ff_wtoupper). */
static bool name_eq(const char *a, const char *b, size_t bn)
{
    size_t an = strlen(a), i = 0, j = 0;
    while (i < an && j < bn)
        if (fakefs_upcase(next_cp(a, &i, an)) != fakefs_upcase(next_cp(b, &j, bn))) return false;
    return i == an && j == bn;
}

static int child(const fakefs_t *f, int dir, const char *name, size_t n)
{
    for (int i = 1; i < FAKE_NODES; i++)
        if (f->n[i].used && f->n[i].parent == dir && name_eq(f->n[i].name, name, n)) return i;
    return -1;
}

/* Resolve path; *parent gets the directory that would hold the last component (or -1), *last its name. */
static int resolve(const fakefs_t *f, const char *path, int *parent, const char **last, size_t *last_n)
{
    if (parent) *parent = -1;
    if (path[0] != '/') die("relative path");
    int cur = 0;
    const char *p = path + 1;
    if (!*p) return 0;
    for (;;) {
        const char *e = strchr(p, '/');
        size_t n = e ? (size_t)(e - p) : strlen(p);
        if (n == 0) die("empty path component");
        if (!e) {
            if (parent) *parent = f->n[cur].dir ? cur : -1;
            if (last) *last = p;
            if (last_n) *last_n = n;
            return child(f, cur, p, n);
        }
        int c = child(f, cur, p, n);
        if (c < 0 || !f->n[c].dir) return -1;
        cur = c;
        p = e + 1;
    }
}

int fakefs_lookup(const fakefs_t *f, const char *path) { return resolve(f, path, NULL, NULL, NULL); }

static uint64_t round_up(uint64_t v, uint32_t c) { return (v + c - 1) / c * c; }

uint64_t fakefs_used(const fakefs_t *f)
{
    uint64_t u = 0;
    for (int i = 1; i < FAKE_NODES; i++)
        if (f->n[i].used) u += f->n[i].dir ? f->cluster : round_up(f->n[i].size, f->cluster);
    return u;
}

int fakefs_nodes(const fakefs_t *f)
{
    int k = 0;
    for (int i = 1; i < FAKE_NODES; i++) k += f->n[i].used;
    return k;
}

int fakefs_children(const fakefs_t *f, const char *path)
{
    int d = fakefs_lookup(f, path);
    if (d < 0 || !f->n[d].dir) return -1;
    int k = 0;
    for (int i = 1; i < FAKE_NODES; i++) k += f->n[i].used && f->n[i].parent == d;
    return k;
}

static int new_node(fakefs_t *f, int parent, const char *name, size_t n, bool dir)
{
    for (int i = 1; i < FAKE_NODES; i++) {
        if (f->n[i].used) continue;
        fake_node_t *x = &f->n[i]; /* the lowest free slot, as FAT reuses deleted directory entries */
        x->used = true;
        x->dir = dir;
        x->parent = parent;
        memcpy(x->name, name, n);
        x->name[n] = 0;
        x->size = 0;
        x->mtime = f->now;
        return i;
    }
    return -1;
}

static void free_node(fakefs_t *f, int i)
{
    free(f->n[i].data);
    f->n[i].data = NULL;
    f->n[i].cap = f->n[i].size = 0;
    f->n[i].used = false;
    f->n[i].gen++;
}

/* ------------------------------------------------------------------------------------------------ files_fs_t */

static int op_mounted(void *ctx) { return ((fakefs_t *)ctx)->mounted ? FILES_OK : FILES_E_NOMEDIA; }

static int op_stat(void *ctx, const char *path, files_stat_t *st)
{
    fakefs_t *f = ctx;
    if (strcmp(path, "/") == 0) die("stat of the root");
    if (fault(f, FAKE_OP_STAT)) return FILES_E_IO;
    int i = fakefs_lookup(f, path);
    if (i < 0) return FILES_E_NOENT;
    st->dir = f->n[i].dir;
    st->size = f->n[i].dir ? 0 : f->n[i].size;
    st->mtime = f->n[i].mtime;
    return FILES_OK;
}

static int fh_alloc(fakefs_t *f, int node)
{
    for (int i = 0; i < FAKE_FILES; i++) {
        if (f->fh[i].used) continue;
        f->fh[i].used = true;
        f->fh[i].node = node;
        f->fh[i].gen = f->n[node].gen;
        f->open_files++;
        return i;
    }
    die("more than FAKE_FILES open files");
    return -1;
}

static int fh_index(fakefs_t *f, void *h)
{
    ptrdiff_t i = (char *)h - (char *)f->fh;
    if (i < 0 || i % (ptrdiff_t)sizeof f->fh[0] || i / (ptrdiff_t)sizeof f->fh[0] >= FAKE_FILES) die("bad file handle");
    int k = (int)(i / (ptrdiff_t)sizeof f->fh[0]);
    if (!f->fh[k].used) die("use of a closed file handle");
    return k;
}

/* The node behind a handle, or -1 if it was deleted meanwhile. */
static int fh_node(fakefs_t *f, int k)
{
    int n = f->fh[k].node;
    return f->n[n].used && f->n[n].gen == f->fh[k].gen ? n : -1;
}

static int op_open_read(void *ctx, const char *path, void **out, uint64_t *size)
{
    fakefs_t *f = ctx;
    if (fault(f, FAKE_OP_OPEN)) return FILES_E_IO;
    int i = fakefs_lookup(f, path);
    if (i < 0 || f->n[i].dir) return FILES_E_NOENT; /* FatFs: FR_NO_FILE for a directory too */
    int k = fh_alloc(f, i);
    *out = &f->fh[k];
    *size = f->n[i].size;
    return FILES_OK;
}

static int op_open_write(void *ctx, const char *path, void **out)
{
    fakefs_t *f = ctx;
    if (fault(f, FAKE_OP_OPEN)) return FILES_E_IO;
    int parent;
    const char *last;
    size_t ln;
    int i = resolve(f, path, &parent, &last, &ln);
    if (i >= 0 && f->n[i].dir) return FILES_E_DENIED;
    if (i < 0) {
        if (parent < 0) return FILES_E_NOENT;
        i = new_node(f, parent, last, ln, false);
        if (i < 0) return FILES_E_NOSPC;
    }
    f->n[i].size = 0; /* truncate */
    f->n[i].mtime = f->now;
    int k = fh_alloc(f, i);
    *out = &f->fh[k];
    return FILES_OK;
}

static int op_read(void *ctx, void *h, uint64_t off, uint8_t *buf, size_t n, size_t *got)
{
    fakefs_t *f = ctx;
    int k = fh_index(f, h);
    *got = 0;
    if (fault(f, FAKE_OP_READ)) return FILES_E_IO;
    int i = fh_node(f, k);
    if (i < 0) return FILES_E_IO;
    if (off >= f->n[i].size) return FILES_OK;
    size_t m = f->n[i].size - (size_t)off;
    if (m > n) m = n;
    memcpy(buf, f->n[i].data + off, m);
    *got = m;
    return FILES_OK;
}

static int op_write(void *ctx, void *h, const uint8_t *buf, size_t n)
{
    fakefs_t *f = ctx;
    int k = fh_index(f, h);
    if (fault(f, FAKE_OP_WRITE)) return rnd(f) & 1 ? FILES_E_IO : FILES_E_NOSPC;
    int i = fh_node(f, k);
    if (i < 0) return FILES_E_IO;
    fake_node_t *x = &f->n[i];
    uint64_t grow = round_up(x->size + n, f->cluster) - round_up(x->size, f->cluster);
    if (fakefs_used(f) + grow > f->capacity) return FILES_E_NOSPC;
    if (x->size + n > x->cap) {
        size_t cap = x->cap ? x->cap : 256;
        while (cap < x->size + n) cap *= 2;
        uint8_t *d = realloc(x->data, cap);
        if (!d) die("out of memory");
        x->data = d;
        x->cap = cap;
    }
    memcpy(x->data + x->size, buf, n); /* the core writes sequentially */
    x->size += n;
    x->mtime = f->now;
    return FILES_OK;
}

static int op_close(void *ctx, void *h)
{
    fakefs_t *f = ctx;
    int k = fh_index(f, h);
    f->fh[k].used = false;
    f->open_files--;
    if (fault(f, FAKE_OP_CLOSE)) return FILES_E_IO; /* closed anyway, like f_close() */
    return FILES_OK;
}

static int op_opendir(void *ctx, const char *path, void **out)
{
    fakefs_t *f = ctx;
    if (f->dh.used) die("nested directory scans");
    if (fault(f, FAKE_OP_OPENDIR)) return FILES_E_IO;
    int i = fakefs_lookup(f, path);
    if (i < 0) return FILES_E_NOENT;
    if (!f->n[i].dir) return FILES_E_NOENT;
    f->dh.used = true;
    f->dh.node = i;
    f->dh.cursor = 0;
    *out = &f->dh;
    return FILES_OK;
}

static int op_readdir(void *ctx, void *h, files_dirent_t *e)
{
    fakefs_t *f = ctx;
    if (h != &f->dh || !f->dh.used) die("bad directory handle");
    if (fault(f, FAKE_OP_READDIR)) return FILES_E_IO;
    for (int i = f->dh.cursor + 1; i < FAKE_NODES; i++) {
        if (!f->n[i].used || f->n[i].parent != f->dh.node) continue;
        f->dh.cursor = i;
        memcpy(e->name, f->n[i].name, sizeof e->name);
        e->dir = f->n[i].dir;
        e->size = f->n[i].dir ? 0 : f->n[i].size;
        e->mtime = f->n[i].mtime;
        return 1;
    }
    f->dh.cursor = FAKE_NODES;
    return 0;
}

static void op_closedir(void *ctx, void *h)
{
    fakefs_t *f = ctx;
    if (h != &f->dh || !f->dh.used) die("bad directory handle");
    f->dh.used = false;
}

static int op_mkdir(void *ctx, const char *path)
{
    fakefs_t *f = ctx;
    if (fault(f, FAKE_OP_MKDIR)) return FILES_E_IO;
    int parent;
    const char *last;
    size_t ln;
    int i = resolve(f, path, &parent, &last, &ln);
    if (i >= 0) return FILES_E_EXIST;
    if (parent < 0) return FILES_E_NOENT;
    if (fakefs_used(f) + f->cluster > f->capacity) return FILES_E_NOSPC;
    if (new_node(f, parent, last, ln, true) < 0) return FILES_E_NOSPC;
    return FILES_OK;
}

static int op_remove(void *ctx, const char *path)
{
    fakefs_t *f = ctx;
    if (strcmp(path, "/") == 0) die("remove of the root");
    if (fault(f, FAKE_OP_REMOVE)) return FILES_E_IO;
    int i = fakefs_lookup(f, path);
    if (i < 0) return FILES_E_NOENT;
    if (f->n[i].dir) {
        if (f->dh.used && f->dh.node == i) die("removing the directory being scanned");
        for (int j = 1; j < FAKE_NODES; j++)
            if (f->n[j].used && f->n[j].parent == i) return FILES_E_DENIED;
    }
    free_node(f, i);
    return FILES_OK;
}

static int op_rename(void *ctx, const char *from, const char *to)
{
    fakefs_t *f = ctx;
    if (fault(f, FAKE_OP_RENAME)) return FILES_E_IO;
    int i = fakefs_lookup(f, from);
    if (i <= 0) return FILES_E_NOENT;
    int parent;
    const char *last;
    size_t ln;
    int j = resolve(f, to, &parent, &last, &ln);
    if (j >= 0 && j != i) return FILES_E_EXIST; /* the entry itself under another case: renamed, as FatFs does */
    if (parent < 0) return FILES_E_NOENT;
    for (int a = parent; a > 0; a = f->n[a].parent)
        if (a == i) return FILES_E_LOOP; /* into itself */
    f->n[i].parent = parent; /* the entry keeps everything else: data, size, mtime */
    memcpy(f->n[i].name, last, ln);
    f->n[i].name[ln] = 0;
    return FILES_OK;
}

static uint32_t op_upcase(void *ctx, uint32_t cp)
{
    (void)ctx;
    if (cp < 0x80 || cp > 0xFFFF) die("upcase outside the BMP's non-ASCII range");
    return fakefs_upcase(cp);
}

static int op_space(void *ctx, uint64_t *free_bytes, uint32_t *cluster)
{
    fakefs_t *f = ctx;
    if (fault(f, FAKE_OP_SPACE)) return FILES_E_IO;
    uint64_t u = fakefs_used(f);
    *free_bytes = u < f->capacity ? f->capacity - u : 0;
    *cluster = f->cluster;
    return FILES_OK;
}

void fakefs_init(fakefs_t *f, uint64_t capacity, uint32_t cluster)
{
    memset(f, 0, sizeof *f);
    f->capacity = capacity;
    f->cluster = cluster;
    f->mounted = true;
    f->now = 1794500000;
    f->n[0].used = true;
    f->n[0].dir = true;
    f->n[0].parent = -1;
    files_fs_t ops = {
        .ctx = f, .mounted = op_mounted, .stat = op_stat, .open_read = op_open_read, .open_write = op_open_write,
        .read = op_read, .write = op_write, .close = op_close, .opendir = op_opendir, .readdir = op_readdir,
        .closedir = op_closedir, .mkdir = op_mkdir, .remove = op_remove, .rename = op_rename, .space = op_space,
        .upcase = op_upcase,
    };
    f->ops = ops;
}

void fakefs_free(fakefs_t *f)
{
    for (int i = 0; i < FAKE_NODES; i++) free(f->n[i].data);
    memset(f->n, 0, sizeof f->n);
}

int fakefs_path(const fakefs_t *f, int node, char *out, size_t cap)
{
    if (node < 0 || node >= FAKE_NODES || !f->n[node].used) return -1;
    if (node == 0) {
        if (cap < 2) return -1;
        out[0] = '/';
        out[1] = 0;
        return 1;
    }
    /* the names from the node up to the root, then reversed into place */
    int chain[FAKE_NODES], k = 0;
    for (int i = node; i > 0; i = f->n[i].parent) {
        if (k == FAKE_NODES) return -1; /* a cycle */
        chain[k++] = i;
    }
    size_t len = 0;
    while (k > 0) {
        const char *name = f->n[chain[--k]].name;
        size_t nl = strlen(name);
        if (len + 1 + nl + 1 > cap) return -1;
        out[len++] = '/';
        memcpy(out + len, name, nl);
        len += nl;
    }
    out[len] = 0;
    return (int)len;
}

int fakefs_mkdirs(fakefs_t *f, const char *path)
{
    char buf[FILES_TREE_PATH_MAX + 1];
    size_t n = strlen(path);
    if (n > FILES_TREE_PATH_MAX) return FILES_E_TOOLONG;
    memcpy(buf, path, n + 1);
    for (size_t i = 1; i <= n; i++) {
        if (i < n && buf[i] != '/') continue;
        char c = buf[i];
        buf[i] = 0;
        int parent;
        const char *last;
        size_t ln;
        int k = resolve(f, buf, &parent, &last, &ln);
        if (k < 0) {
            if (parent < 0 || new_node(f, parent, last, ln, true) < 0) return FILES_E_NOENT;
        } else if (!f->n[k].dir) {
            return FILES_E_EXIST;
        }
        buf[i] = c;
    }
    return FILES_OK;
}

int fakefs_put(fakefs_t *f, const char *path, const void *data, size_t n)
{
    char dir[FILES_TREE_PATH_MAX + 1];
    size_t l = strlen(path);
    while (l > 0 && path[l - 1] != '/') l--;
    if (l > 1) {
        memcpy(dir, path, l - 1);
        dir[l - 1] = 0;
        int e = fakefs_mkdirs(f, dir);
        if (e) return e;
    }
    int parent;
    const char *last;
    size_t ln;
    int i = resolve(f, path, &parent, &last, &ln);
    if (i < 0) i = new_node(f, parent, last, ln, false);
    if (i < 0 || f->n[i].dir) return FILES_E_EXIST;
    free(f->n[i].data);
    f->n[i].data = n ? malloc(n) : NULL;
    if (n) memcpy(f->n[i].data, data, n);
    f->n[i].size = f->n[i].cap = n;
    return FILES_OK;
}

/* ------------------------------------------------------------------------------------------------ SHA-256 */

static const uint32_t K[64] = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
    0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
    0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
    0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
    0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
    0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
};

static uint32_t ror(uint32_t x, int n) { return (x >> n) | (x << (32 - n)); }

static void block(ref_sha256_t *s, const uint8_t *p)
{
    uint32_t w[64];
    for (int i = 0; i < 16; i++)
        w[i] = (uint32_t)p[4 * i] << 24 | (uint32_t)p[4 * i + 1] << 16 | (uint32_t)p[4 * i + 2] << 8 | p[4 * i + 3];
    for (int i = 16; i < 64; i++) {
        uint32_t s0 = ror(w[i - 15], 7) ^ ror(w[i - 15], 18) ^ (w[i - 15] >> 3);
        uint32_t s1 = ror(w[i - 2], 17) ^ ror(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    uint32_t a = s->h[0], b = s->h[1], c = s->h[2], d = s->h[3], e = s->h[4], f = s->h[5], g = s->h[6], h = s->h[7];
    for (int i = 0; i < 64; i++) {
        uint32_t t1 = h + (ror(e, 6) ^ ror(e, 11) ^ ror(e, 25)) + ((e & f) ^ (~e & g)) + K[i] + w[i];
        uint32_t t2 = (ror(a, 2) ^ ror(a, 13) ^ ror(a, 22)) + ((a & b) ^ (a & c) ^ (b & c));
        h = g; g = f; f = e; e = d + t1; d = c; c = b; b = a; a = t1 + t2;
    }
    s->h[0] += a; s->h[1] += b; s->h[2] += c; s->h[3] += d; s->h[4] += e; s->h[5] += f; s->h[6] += g; s->h[7] += h;
}

void ref_sha256_init(ref_sha256_t *s)
{
    static const uint32_t iv[8] = { 0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                                    0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19 };
    memcpy(s->h, iv, sizeof iv);
    s->len = 0;
    s->n = 0;
}

void ref_sha256_update(ref_sha256_t *s, const uint8_t *d, size_t n)
{
    s->len += n;
    while (n) {
        size_t k = 64 - s->n;
        if (k > n) k = n;
        memcpy(s->buf + s->n, d, k);
        s->n += k;
        d += k;
        n -= k;
        if (s->n == 64) {
            block(s, s->buf);
            s->n = 0;
        }
    }
}

void ref_sha256_final(ref_sha256_t *s, uint8_t out[32])
{
    uint64_t bits = s->len * 8;
    uint8_t pad = 0x80;
    ref_sha256_update(s, &pad, 1);
    pad = 0;
    while (s->n != 56) ref_sha256_update(s, &pad, 1);
    uint8_t l[8];
    for (int i = 0; i < 8; i++) l[i] = (uint8_t)(bits >> (56 - 8 * i));
    ref_sha256_update(s, l, 8);
    for (int i = 0; i < 8; i++) {
        out[4 * i] = (uint8_t)(s->h[i] >> 24);
        out[4 * i + 1] = (uint8_t)(s->h[i] >> 16);
        out[4 * i + 2] = (uint8_t)(s->h[i] >> 8);
        out[4 * i + 3] = (uint8_t)s->h[i];
    }
}

void ref_sha256(const void *d, size_t n, uint8_t out[32])
{
    ref_sha256_t s;
    ref_sha256_init(&s);
    ref_sha256_update(&s, d, n);
    ref_sha256_final(&s, out);
}

static void h_start(void *ctx) { ref_sha256_init(ctx); }
static void h_update(void *ctx, const uint8_t *d, size_t n) { ref_sha256_update(ctx, d, n); }
static void h_finish(void *ctx, uint8_t out[32]) { ref_sha256_final(ctx, out); }

files_hash_t ref_sha256_ops(ref_sha256_t *ctx)
{
    files_hash_t h = { ctx, h_start, h_update, h_finish };
    return h;
}
