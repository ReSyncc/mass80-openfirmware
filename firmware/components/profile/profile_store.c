/*
 * The cached profiles on the SD card (profile_internal.h has the layout and the replacement scheme): manifests,
 * COMMIT, boot recovery, eviction, FORGET, the LIST scan and section reads. Portable; runs on the link task (and once
 * on the main task at boot) against files_fs_t / files_hash_t. Bounded memory: everything lives in profile_store_t,
 * one directory scan open at a time, never recursion.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "profile_internal.h"

#define FS (st->fs)

/* ------------------------------------------------------------------------------------------------ names */

bool profile_section_name_ok(const char *s, size_t n)
{
    if (n == 0 || n > PROFILE_SECTION_NAME_MAX || s[0] < 'a' || s[0] > 'z') return false;
    for (size_t i = 1; i < n; i++)
        if (!((s[i] >= 'a' && s[i] <= 'z') || (s[i] >= '0' && s[i] <= '9') || s[i] == '_')) return false;
    return true;
}

bool profile_manifest_path_ok(const char *s, size_t n)
{
    static const char ext[] = ".cbor";
    const size_t e = sizeof ext - 1;
    if (n <= e || memcmp(s + n - e, ext, e) != 0) return false;
    if (n == sizeof PROFILE_MANIFEST_FILE - 1 && memcmp(s, PROFILE_MANIFEST_FILE, n) == 0) return false;
    return profile_section_name_ok(s, n - e);
}

bool profile_name_ok(const char *s, size_t n)
{
    if (n == 0 || n > PROFILE_NAME_MAX) return false;
    const uint8_t *p = (const uint8_t *)s;
    for (size_t i = 0; i < n;) {
        uint8_t c = p[i];
        if (c == 0) return false;
        if (c < 0x80) {
            i++;
            continue;
        }
        size_t k;
        uint32_t cp;
        if ((c & 0xE0) == 0xC0) {
            k = 1;
            cp = c & 0x1F;
        } else if ((c & 0xF0) == 0xE0) {
            k = 2;
            cp = c & 0x0F;
        } else if ((c & 0xF8) == 0xF0) {
            k = 3;
            cp = c & 0x07;
        } else {
            return false;
        }
        if (i + k >= n) return false; /* truncated sequence */
        for (size_t j = 1; j <= k; j++) {
            if ((p[i + j] & 0xC0) != 0x80) return false;
            cp = (cp << 6) | (p[i + j] & 0x3F);
        }
        static const uint32_t min[4] = { 0, 0x80, 0x800, 0x10000 };
        if (cp < min[k] || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF)) return false;
        i += k + 1;
    }
    return true;
}

void profile_hex(const uint8_t id[PROFILE_HOST_ID_LEN], char out[2 * PROFILE_HOST_ID_LEN + 1])
{
    static const char hx[] = "0123456789abcdef";
    for (int i = 0; i < PROFILE_HOST_ID_LEN; i++) {
        out[2 * i] = hx[id[i] >> 4];
        out[2 * i + 1] = hx[id[i] & 15];
    }
    out[2 * PROFILE_HOST_ID_LEN] = 0;
}

static int hexval(char c)
{
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10; /* FAT compares names case-insensitively */
    return -1;
}

/* "<32 hex>", "<32 hex>.new" or "<32 hex>.old" -> PROFILE_DIR_* and the id; 0 for any other name. */
static int parse_host_dir(const char *name, uint8_t id[PROFILE_HOST_ID_LEN])
{
    size_t n = strlen(name);
    if (n != 32 && n != 36) return 0;
    for (int i = 0; i < PROFILE_HOST_ID_LEN; i++) {
        int a = hexval(name[2 * i]), b = hexval(name[2 * i + 1]);
        if (a < 0 || b < 0) return 0;
        id[i] = (uint8_t)(a << 4 | b);
    }
    if (n == 32) return PROFILE_DIR_LIVE;
    char suf[5];
    for (int i = 0; i < 4; i++) suf[i] = (char)(name[32 + i] >= 'A' && name[32 + i] <= 'Z' ? name[32 + i] + 32 : name[32 + i]);
    suf[4] = 0;
    if (strcmp(suf, ".new") == 0) return PROFILE_DIR_NEW;
    if (strcmp(suf, ".old") == 0) return PROFILE_DIR_OLD;
    return 0;
}

/* ------------------------------------------------------------------------------------------------ manifest */

static bool get_fixed_bytes(m80_cbor_item_t map, const char *key, uint8_t *out, size_t n)
{
    m80_cbor_item_t v;
    const uint8_t *b;
    size_t bn;
    if (!m80_cbor_map_get(map, key, &v) || !m80_cbor_get_bytes(v, &b, &bn) || bn != n) return false;
    memcpy(out, b, n);
    return true;
}

bool profile_files_parse(m80_cbor_item_t map, profile_manifest_t *m)
{
    if (m80_cbor_type(map) != M80_CBOR_MAP) return false;
    int count = m80_cbor_count(map);
    if (count < 0 || count > PROFILE_MAX_FILES) return false;
    m->nfiles = 0;
    for (int i = 0; i < count; i++) {
        m80_cbor_item_t k, v;
        const char *s;
        size_t sn;
        const uint8_t *b;
        size_t bn;
        if (!m80_cbor_map_entry(map, (size_t)i, &k, &v) || !m80_cbor_get_text(k, &s, &sn) ||
            !profile_manifest_path_ok(s, sn) || !m80_cbor_get_bytes(v, &b, &bn) || bn != PROFILE_SHA_LEN)
            return false;
        /* insertion, sorted by path (bytewise); a duplicate is an error */
        profile_file_t f;
        memcpy(f.path, s, sn);
        f.path[sn] = 0;
        memcpy(f.sha256, b, PROFILE_SHA_LEN);
        int at = m->nfiles;
        while (at > 0 && strcmp(m->files[at - 1].path, f.path) > 0) at--;
        if (at > 0 && strcmp(m->files[at - 1].path, f.path) == 0) return false;
        memmove(&m->files[at + 1], &m->files[at], (size_t)(m->nfiles - at) * sizeof m->files[0]);
        m->files[at] = f;
        m->nfiles++;
    }
    return true;
}

void profile_files_write(m80_cbor_writer_t *w, const profile_manifest_t *m)
{
    m80_cbor_map_begin(w);
    for (int i = 0; i < m->nfiles; i++) {
        m80_cbor_put_text(w, m->files[i].path);
        m80_cbor_put_bytes(w, m->files[i].sha256, PROFILE_SHA_LEN);
    }
    m80_cbor_map_end(w);
}

int profile_manifest_encode(const profile_manifest_t *m, uint8_t *buf, size_t cap)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "v", 1);
    m80_cbor_kv_bytes(&w, "host_id", m->host_id, PROFILE_HOST_ID_LEN);
    m80_cbor_kv_bytes(&w, "rev", m->rev, PROFILE_REV_LEN);
    m80_cbor_kv_text(&w, "name", m->name);
    m80_cbor_put_text(&w, "files");
    profile_files_write(&w, m);
    m80_cbor_map_end(&w);
    return m80_cbor_writer_finish(&w);
}

bool profile_manifest_decode(const uint8_t *buf, size_t n, profile_manifest_t *m)
{
    m80_cbor_item_t it, v;
    uint64_t ver;
    const char *s;
    size_t sn;
    if (!m80_cbor_parse(buf, n, &it) || m80_cbor_type(it) != M80_CBOR_MAP) return false;
    if (!m80_cbor_map_get(it, "v", &v) || !m80_cbor_get_uint(v, &ver) || ver != 1) return false;
    if (!get_fixed_bytes(it, "host_id", m->host_id, PROFILE_HOST_ID_LEN)) return false;
    if (!get_fixed_bytes(it, "rev", m->rev, PROFILE_REV_LEN)) return false;
    if (!m80_cbor_map_get(it, "name", &v) || !m80_cbor_get_text(v, &s, &sn) || !profile_name_ok(s, sn)) return false;
    memcpy(m->name, s, sn);
    m->name[sn] = 0;
    return m80_cbor_map_get(it, "files", &v) && profile_files_parse(v, m);
}

const profile_file_t *profile_manifest_find(const profile_manifest_t *m, const char *path)
{
    for (int i = 0; i < m->nfiles; i++)
        if (strcmp(m->files[i].path, path) == 0) return &m->files[i];
    return NULL;
}

/* ------------------------------------------------------------------------------------------------ fs helpers */

void profile_store_init(profile_store_t *st, const files_fs_t *fs, const files_hash_t *hash)
{
    memset(st, 0, sizeof *st);
    st->fs = fs;
    st->hash = hash;
}

bool profile_store_present(profile_store_t *st) { return FS && FS->mounted(FS->ctx) == FILES_OK; }

/* COMMIT steps: every mutating call counts (whether it succeeded or not), and the hook sees each one. */
static void step(profile_store_t *st)
{
    if (!st->in_commit) return;
    st->steps++;
    if (st->step) st->step(st->step_ctx, st->steps);
}

static int s_mkdir(profile_store_t *st, const char *p)
{
    int e = FS->mkdir(FS->ctx, p);
    step(st);
    return e;
}

static int s_remove(profile_store_t *st, const char *p)
{
    int e = FS->remove(FS->ctx, p);
    step(st);
    return e;
}

static int s_rename(profile_store_t *st, const char *a, const char *b)
{
    int e = FS->rename(FS->ctx, a, b);
    step(st);
    return e;
}

static int s_open_write(profile_store_t *st, const char *p, void **f)
{
    int e = FS->open_write(FS->ctx, p, f);
    step(st);
    return e;
}

static int s_write(profile_store_t *st, void *f, const uint8_t *b, size_t n)
{
    int e = FS->write(FS->ctx, f, b, n);
    step(st);
    return e;
}

static int s_close_w(profile_store_t *st, void *f)
{
    int e = FS->close(FS->ctx, f);
    step(st);
    return e;
}

static void join(char *out, size_t cap, const char *a, const char *b)
{
    snprintf(out, cap, "%s/%s", a, b);
}

static void dirs_of(profile_store_t *st, const uint8_t id[PROFILE_HOST_ID_LEN])
{
    char hx[2 * PROFILE_HOST_ID_LEN + 1];
    profile_hex(id, hx);
    snprintf(st->dl, sizeof st->dl, PROFILE_HOSTS_DIR "/%s", hx);
    snprintf(st->dn, sizeof st->dn, PROFILE_HOSTS_DIR "/%s.new", hx);
    snprintf(st->dold, sizeof st->dold, PROFILE_HOSTS_DIR "/%s.old", hx);
}

static bool is_dir(profile_store_t *st, const char *p)
{
    return FS->stat(FS->ctx, p, &st->st) == FILES_OK && st->st.dir;
}

/* Delete the tree at st->tree (files' delete_tree: no recursion, one open directory at a time). NOENT if absent. */
static int delete_tree(profile_store_t *st, size_t top_len)
{
    size_t len = top_len;
    for (;;) {
        void *d;
        int e = FS->opendir(FS->ctx, st->tree, &d);
        if (e) return e;
        bool descend = false;
        int r;
        while ((r = FS->readdir(FS->ctx, d, &st->de)) > 0) {
            const char *name = st->de.name;
            size_t nl = strlen(name);
            if (nl == 0 || strcmp(name, ".") == 0 || strcmp(name, "..") == 0) continue;
            if (len + 1 + nl > FILES_TREE_PATH_MAX) {
                FS->closedir(FS->ctx, d);
                return FILES_E_TOOLONG;
            }
            st->tree[len] = '/';
            memcpy(st->tree + len + 1, name, nl + 1);
            if (st->de.dir) {
                len += 1 + nl;
                descend = true;
                break;
            }
            e = s_remove(st, st->tree);
            st->tree[len] = 0;
            if (e) {
                FS->closedir(FS->ctx, d);
                return e;
            }
        }
        FS->closedir(FS->ctx, d);
        if (r < 0) return r;
        if (descend) continue;
        e = s_remove(st, st->tree);
        if (e) return e;
        if (len == top_len) return FILES_OK;
        while (len > top_len && st->tree[len - 1] != '/') len--;
        st->tree[--len] = 0;
    }
}

/* Remove a file or directory tree; absent is fine. */
static int remove_tree(profile_store_t *st, const char *path)
{
    size_t n = strlen(path);
    if (n > FILES_TREE_PATH_MAX) return FILES_E_TOOLONG;
    if (FS->stat(FS->ctx, path, &st->st) != FILES_OK) return FILES_OK; /* absent (or unreadable: left alone) */
    if (!st->st.dir) return s_remove(st, path);
    memcpy(st->tree, path, n + 1);
    int e = delete_tree(st, n);
    return e == FILES_E_NOENT ? FILES_OK : e;
}

/* Read a whole small file into buf (at most cap bytes). FILES_E_NOENT if absent; FILES_E_INVAL if larger. */
static int read_small(profile_store_t *st, const char *path, uint8_t *buf, size_t cap, size_t *n)
{
    void *f;
    uint64_t size;
    int e = FS->open_read(FS->ctx, path, &f, &size);
    if (e) return e;
    if (size > cap) {
        FS->close(FS->ctx, f);
        return FILES_E_INVAL;
    }
    size_t got = 0;
    while (got < size && !e) {
        size_t k = 0, want = (size_t)size - got;
        if (want > sizeof st->io) want = sizeof st->io;
        e = FS->read(FS->ctx, f, got, buf + got, want, &k);
        if (!e && k == 0) e = FILES_E_IO; /* shorter than its size */
        got += k;
    }
    FS->close(FS->ctx, f);
    *n = got;
    return e;
}

/* Write a whole file (create or truncate). */
static int write_file(profile_store_t *st, const char *path, const uint8_t *data, size_t n)
{
    void *f;
    int e = s_open_write(st, path, &f);
    if (e) return e;
    if (n) e = s_write(st, f, data, n);
    int c = s_close_w(st, f);
    return e ? e : c;
}

/* SHA-256 (and size) of a file. */
static int hash_file(profile_store_t *st, const char *path, uint8_t out[PROFILE_SHA_LEN], uint64_t *size_out)
{
    void *f;
    uint64_t size;
    int e = FS->open_read(FS->ctx, path, &f, &size);
    if (e) return e;
    st->hash->start(st->hash->ctx);
    uint64_t off = 0;
    while (off < size && !e) {
        size_t k = 0;
        e = FS->read(FS->ctx, f, off, st->io, sizeof st->io, &k);
        if (!e && k == 0) e = FILES_E_IO;
        if (!e) st->hash->update(st->hash->ctx, st->io, k);
        off += k;
    }
    st->hash->finish(st->hash->ctx, out);
    FS->close(FS->ctx, f);
    if (size_out) *size_out = size;
    return e;
}

/* Copy src to dst (created), hashing what was read. */
static int copy_file(profile_store_t *st, const char *src, const char *dst, uint8_t out[PROFILE_SHA_LEN])
{
    void *in, *o;
    uint64_t size;
    int e = FS->open_read(FS->ctx, src, &in, &size);
    if (e) return e;
    e = s_open_write(st, dst, &o);
    if (e) {
        FS->close(FS->ctx, in);
        return e;
    }
    st->hash->start(st->hash->ctx);
    uint64_t off = 0;
    while (off < size && !e) {
        size_t k = 0;
        e = FS->read(FS->ctx, in, off, st->io, sizeof st->io, &k);
        if (!e && k == 0) e = FILES_E_IO;
        if (!e) {
            st->hash->update(st->hash->ctx, st->io, k);
            e = s_write(st, o, st->io, k);
        }
        off += k;
    }
    st->hash->finish(st->hash->ctx, out);
    FS->close(FS->ctx, in);
    int c = s_close_w(st, o);
    return e ? e : c;
}

/* Directory /hosts into st->hosts (merged by id). Returns the count or a negative FILES_E_*. */
static int list_hosts(profile_store_t *st)
{
    void *d;
    int n = 0;
    int e = FS->opendir(FS->ctx, PROFILE_HOSTS_DIR, &d);
    if (e == FILES_E_NOENT) return 0;
    if (e) return e;
    int r;
    while ((r = FS->readdir(FS->ctx, d, &st->de)) > 0) {
        uint8_t id[PROFILE_HOST_ID_LEN];
        int kind = st->de.dir ? parse_host_dir(st->de.name, id) : 0;
        if (!kind) continue;
        int i = 0;
        while (i < n && memcmp(st->hosts[i].id, id, sizeof id) != 0) i++;
        if (i == n) {
            if (n == PROFILE_SCAN_MAX) continue;
            memcpy(st->hosts[n].id, id, sizeof id);
            st->hosts[n].kinds = 0;
            n++;
        }
        st->hosts[i].kinds |= (uint8_t)kind;
    }
    FS->closedir(FS->ctx, d);
    return r < 0 ? r : n;
}

/*
 * Is dir a complete profile of id? 0 yes (m filled, *bytes the section files' total), 1 definitely not (no or bad
 * manifest, another host's, a listed file missing; with verify, a listed file that does not hash to its entry), or a
 * negative FILES_E_* (an I/O error: nothing is known, so nothing may be deleted on its account).
 */
static int check_dir(profile_store_t *st, const char *dir, const uint8_t id[PROFILE_HOST_ID_LEN], bool verify,
                     profile_manifest_t *m, uint64_t *bytes)
{
    size_t n = 0;
    join(st->p1, sizeof st->p1, dir, PROFILE_MANIFEST_FILE);
    int e = read_small(st, st->p1, st->mbuf, sizeof st->mbuf, &n);
    if (e == FILES_E_NOENT || e == FILES_E_INVAL) return 1;
    if (e) return e;
    if (!profile_manifest_decode(st->mbuf, n, m) || memcmp(m->host_id, id, PROFILE_HOST_ID_LEN) != 0) return 1;
    uint64_t total = 0;
    for (int i = 0; i < m->nfiles; i++) {
        join(st->p1, sizeof st->p1, dir, m->files[i].path);
        e = FS->stat(FS->ctx, st->p1, &st->st);
        if (e == FILES_E_NOENT || (!e && st->st.dir)) return 1;
        if (e) return e;
        total += st->st.size;
        if (verify) {
            uint8_t h[PROFILE_SHA_LEN];
            e = hash_file(st, st->p1, h, NULL);
            if (e) return e == FILES_E_NOENT ? 1 : e;
            if (memcmp(h, m->files[i].sha256, PROFILE_SHA_LEN) != 0) return 1;
        }
    }
    if (bytes) *bytes = total;
    return 0;
}

static uint64_t read_last_used(profile_store_t *st, const char *dir)
{
    uint8_t b[16];
    size_t n = 0;
    uint64_t t = 0;
    m80_cbor_item_t it;
    join(st->p1, sizeof st->p1, dir, PROFILE_LAST_USED_FILE);
    if (read_small(st, st->p1, b, sizeof b, &n) || !m80_cbor_parse(b, n, &it) || !m80_cbor_get_uint(it, &t)) return 0;
    return t;
}

static int encode_uint(uint8_t *b, size_t cap, uint64_t v)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, b, cap);
    m80_cbor_put_uint(&w, v);
    return m80_cbor_writer_finish(&w);
}

/* ------------------------------------------------------------------------------------------------ queries */

int profile_store_load(profile_store_t *st, const uint8_t host_id[PROFILE_HOST_ID_LEN], profile_manifest_t *m,
                       uint64_t *bytes, uint64_t *last_used)
{
    if (!profile_store_present(st)) return FILES_E_NOMEDIA;
    dirs_of(st, host_id);
    int v = check_dir(st, st->dl, host_id, false, m, bytes);
    if (v) return v > 0 ? FILES_E_NOENT : v;
    if (last_used) *last_used = read_last_used(st, st->dl);
    return FILES_OK;
}

int profile_store_scan(profile_store_t *st, profile_info_t *out, size_t max)
{
    if (!profile_store_present(st)) return FILES_E_NOMEDIA;
    int nh = list_hosts(st);
    if (nh < 0) return nh;
    size_t n = 0;
    for (int i = 0; i < nh && n < max; i++) {
        if (!(st->hosts[i].kinds & PROFILE_DIR_LIVE)) continue;
        uint8_t id[PROFILE_HOST_ID_LEN];
        memcpy(id, st->hosts[i].id, sizeof id);
        profile_info_t *p = &out[n];
        if (profile_store_load(st, id, &st->chk, &p->bytes, &p->last_used) != FILES_OK) continue;
        memcpy(p->host_id, id, sizeof id);
        memcpy(p->rev, st->chk.rev, PROFILE_REV_LEN);
        memcpy(p->name, st->chk.name, sizeof p->name);
        /* sorted by host id */
        size_t at = n;
        while (at > 0 && memcmp(out[at - 1].host_id, id, sizeof id) > 0) at--;
        if (at != n) {
            profile_info_t tmp = *p;
            memmove(&out[at + 1], &out[at], (n - at) * sizeof *out);
            out[at] = tmp;
        }
        n++;
    }
    return (int)n;
}

void profile_store_clear_staging(profile_store_t *st)
{
    if (!profile_store_present(st)) return;
    int nh = list_hosts(st);
    for (int i = 0; i < nh; i++) {
        if (!(st->hosts[i].kinds & PROFILE_DIR_LIVE)) continue;
        dirs_of(st, st->hosts[i].id);
        join(st->p2, sizeof st->p2, st->dl, PROFILE_STAGING_DIR);
        remove_tree(st, st->p2);
    }
}

bool profile_store_has_staging(profile_store_t *st)
{
    if (!profile_store_present(st)) return false;
    int nh = list_hosts(st);
    for (int i = 0; i < nh; i++) {
        if (!(st->hosts[i].kinds & PROFILE_DIR_LIVE)) continue;
        dirs_of(st, st->hosts[i].id);
        join(st->p2, sizeof st->p2, st->dl, PROFILE_STAGING_DIR);
        if (is_dir(st, st->p2)) return true;
    }
    return false;
}

profile_section_status_t profile_store_read(profile_store_t *st, const uint8_t host_id[PROFILE_HOST_ID_LEN],
                                            const profile_manifest_t *m, const char *path, uint32_t max,
                                            void *(*alloc)(size_t), uint8_t **buf, size_t *len)
{
    *buf = NULL;
    *len = 0;
    if (!profile_manifest_find(m, path)) return PROFILE_SECTION_ABSENT;
    if (!profile_store_present(st)) return PROFILE_SECTION_UNREADABLE;
    char hx[2 * PROFILE_HOST_ID_LEN + 1];
    profile_hex(host_id, hx);
    snprintf(st->p2, sizeof st->p2, PROFILE_HOSTS_DIR "/%s/%s", hx, path);
    void *f;
    uint64_t size;
    if (FS->open_read(FS->ctx, st->p2, &f, &size) != FILES_OK) return PROFILE_SECTION_UNREADABLE;
    if (size > max) {
        FS->close(FS->ctx, f);
        *len = (size_t)size; /* for diagnostics; nothing was read */
        return PROFILE_SECTION_TOO_LARGE;
    }
    uint8_t *b = alloc((size_t)size ? (size_t)size : 1);
    if (!b) {
        FS->close(FS->ctx, f);
        return PROFILE_SECTION_UNREADABLE;
    }
    size_t got = 0;
    int e = FILES_OK;
    while (got < size && !e) {
        size_t k = 0, want = (size_t)size - got;
        if (want > sizeof st->io) want = sizeof st->io; /* small reads: FatFs serves them from its own buffer */
        e = FS->read(FS->ctx, f, got, b + got, want, &k);
        if (!e && k == 0) e = FILES_E_IO;
        got += k;
    }
    FS->close(FS->ctx, f);
    *buf = b;
    if (e) return PROFILE_SECTION_UNREADABLE; /* the caller frees *buf */
    *len = got;
    return PROFILE_SECTION_PRESENT;
}

/* ------------------------------------------------------------------------------------------------ changes */

static int fail(profile_result_t *res, int code, const char *msg)
{
    res->code = code;
    res->msg = msg;
    return code;
}

static int fail_path(profile_result_t *res, int code, const char *what, const char *path)
{
    snprintf(res->buf, sizeof res->buf, "%s%s", what, path);
    return fail(res, code, res->buf);
}

static int fail_io(profile_result_t *res, int e)
{
    if (e == FILES_E_NOSPC) return fail(res, 6 /* M80_ERR_NO_SPACE */, "no space");
    if (e == FILES_E_NOMEDIA) return fail(res, 4 /* M80_ERR_NOT_FOUND */, "no sd card");
    return fail(res, 7 /* M80_ERR_INTERNAL */, "i/o error");
}

static int ensure_dir(profile_store_t *st, const char *p)
{
    int e = s_mkdir(st, p);
    if (e == FILES_E_EXIST) return is_dir(st, p) ? FILES_OK : FILES_E_EXIST;
    return e;
}

int profile_store_begin(profile_store_t *st, const uint8_t host_id[PROFILE_HOST_ID_LEN], profile_result_t *res)
{
    res->code = 0;
    if (!profile_store_present(st)) return fail_io(res, FILES_E_NOMEDIA);
    dirs_of(st, host_id);
    /* leftovers of an earlier COMMIT that failed part-way (boot recovery handles interrupted ones) */
    if (is_dir(st, st->dl)) {
        remove_tree(st, st->dn);
        remove_tree(st, st->dold);
    }
    join(st->p2, sizeof st->p2, st->dl, PROFILE_STAGING_DIR);
    int e = remove_tree(st, st->p2);
    if (!e) e = ensure_dir(st, PROFILE_HOSTS_DIR);
    if (!e) e = ensure_dir(st, st->dl);
    if (!e) e = s_mkdir(st, st->p2);
    return e ? fail_io(res, e) : 0;
}

int profile_store_forget(profile_store_t *st, const uint8_t host_id[PROFILE_HOST_ID_LEN])
{
    if (!profile_store_present(st)) return FILES_E_NOMEDIA;
    dirs_of(st, host_id);
    int v = check_dir(st, st->dl, host_id, false, &st->chk, NULL);
    if (v) return v > 0 ? FILES_E_NOENT : v;
    join(st->p2, sizeof st->p2, st->dl, PROFILE_MANIFEST_FILE);
    int e = s_remove(st, st->p2); /* from here on the profile no longer exists */
    if (e) return e;
    return remove_tree(st, st->dl);
}

int profile_store_set_last_used(profile_store_t *st, const uint8_t host_id[PROFILE_HOST_ID_LEN], uint64_t t)
{
    if (!profile_store_present(st)) return FILES_E_NOMEDIA;
    dirs_of(st, host_id);
    if (!is_dir(st, st->dl)) return FILES_E_NOENT;
    join(st->p2, sizeof st->p2, st->dl, PROFILE_LAST_USED_FILE);
    if (t == 0) {
        int e = s_remove(st, st->p2);
        return e == FILES_E_NOENT ? FILES_OK : e;
    }
    uint8_t b[16];
    int n = encode_uint(b, sizeof b, t);
    return n < 0 ? FILES_E_IO : write_file(st, st->p2, b, (size_t)n);
}

int profile_store_evict(profile_store_t *st, profile_info_t *scratch, size_t max, const uint8_t *session,
                        const uint8_t *active)
{
    int evicted = 0;
    for (;;) {
        int n = profile_store_scan(st, scratch, max);
        if (n < 0) return n;
        if (n < PROFILE_MAX_PROFILES) return evicted;
        int victim = -1;
        for (int i = 0; i < n; i++) {
            if (memcmp(scratch[i].host_id, session, PROFILE_HOST_ID_LEN) == 0) return evicted; /* this host's: kept */
            if (active && memcmp(scratch[i].host_id, active, PROFILE_HOST_ID_LEN) == 0) continue;
            /* scan order is by host id: the first of the oldest wins ties */
            if (victim < 0 || scratch[i].last_used < scratch[victim].last_used) victim = i;
        }
        if (victim < 0) return evicted;
        int e = profile_store_forget(st, scratch[victim].host_id);
        if (e) return e;
        evicted++;
    }
}

int profile_store_commit(profile_store_t *st, const profile_manifest_t *want, uint64_t last_used,
                         profile_result_t *res)
{
    res->code = 0;
    if (!profile_store_present(st)) return fail_io(res, FILES_E_NOMEDIA);
    const uint8_t *id = want->host_id;
    dirs_of(st, id);
    int cv = check_dir(st, st->dl, id, false, &st->cur, NULL);
    if (cv < 0) return fail_io(res, cv);
    const bool have_cur = cv == 0;

    /* 1. Every entry staged (and hashing to it) or kept from the current profile with that hash. Changes nothing. */
    bool staged[PROFILE_MAX_FILES];
    uint64_t need = 0;
    uint64_t free_bytes = 0;
    uint32_t cluster = 0;
    int e = FS->space(FS->ctx, &free_bytes, &cluster);
    if (e) return fail_io(res, e);
    if (cluster == 0) cluster = 1;
    for (int i = 0; i < want->nfiles; i++) {
        const profile_file_t *f = &want->files[i];
        snprintf(st->p1, sizeof st->p1, "%s/" PROFILE_STAGING_DIR "/%s", st->dl, f->path);
        uint64_t size = 0;
        e = FS->stat(FS->ctx, st->p1, &st->st);
        staged[i] = e == FILES_OK && !st->st.dir;
        if (e && e != FILES_E_NOENT) return fail_io(res, e);
        if (staged[i]) {
            uint8_t h[PROFILE_SHA_LEN];
            e = hash_file(st, st->p1, h, &size);
            if (e) return fail_io(res, e);
            if (memcmp(h, f->sha256, PROFILE_SHA_LEN) != 0) return fail_path(res, 7, "hash mismatch ", f->path);
        } else {
            const profile_file_t *k = have_cur ? profile_manifest_find(&st->cur, f->path) : NULL;
            if (!k || memcmp(k->sha256, f->sha256, PROFILE_SHA_LEN) != 0) return fail_path(res, 4, "missing ", f->path);
            join(st->p1, sizeof st->p1, st->dl, f->path);
            if (FS->stat(FS->ctx, st->p1, &st->st) == FILES_OK) size = st->st.size;
        }
        need += (size + cluster - 1) / cluster * cluster;
    }
    /* the new directory, its manifest and last_used: a cluster each */
    need += 3ull * cluster;
    if (free_bytes < need) return fail(res, 6, "no space");

    /* 2. Build the complete new profile beside the current one. */
    st->in_commit = true;
    st->steps = 0;
    st->commit_point = 0;
    remove_tree(st, st->dn);
    remove_tree(st, st->dold);
    e = ensure_dir(st, PROFILE_HOSTS_DIR);
    if (!e) e = s_mkdir(st, st->dn);
    for (int i = 0; i < want->nfiles && !e; i++) {
        const profile_file_t *f = &want->files[i];
        if (staged[i]) snprintf(st->p1, sizeof st->p1, "%s/" PROFILE_STAGING_DIR "/%s", st->dl, f->path);
        else join(st->p1, sizeof st->p1, st->dl, f->path);
        join(st->p2, sizeof st->p2, st->dn, f->path);
        uint8_t h[PROFILE_SHA_LEN];
        e = copy_file(st, st->p1, st->p2, h);
        if (!e && memcmp(h, f->sha256, PROFILE_SHA_LEN) != 0) {
            /* changed since step 1 (a host writing during its own COMMIT), or a kept file the card corrupted */
            remove_tree(st, st->dn);
            st->in_commit = false;
            return staged[i] ? fail_path(res, 7, "hash mismatch ", f->path) : fail_path(res, 4, "missing ", f->path);
        }
    }
    if (!e && last_used) {
        uint8_t b[16];
        int n = encode_uint(b, sizeof b, last_used);
        join(st->p2, sizeof st->p2, st->dn, PROFILE_LAST_USED_FILE);
        e = n < 0 ? FILES_E_IO : write_file(st, st->p2, b, (size_t)n);
    }
    if (!e) {
        int n = profile_manifest_encode(want, st->mbuf, sizeof st->mbuf);
        join(st->p2, sizeof st->p2, st->dn, PROFILE_MANIFEST_FILE);
        e = n < 0 ? FILES_E_IO : write_file(st, st->p2, st->mbuf, (size_t)n); /* last: the new profile is complete */
        /* with no complete profile in place, a reset from here on keeps the new one (boot finishes the swap) */
        if (!e && !have_cur) st->commit_point = st->steps;
    }
    if (e) {
        remove_tree(st, st->dn);
        st->in_commit = false;
        st->commit_point = 0;
        return fail_io(res, e);
    }

    /* 3. Swap: the current directory (profile and staging) aside, the new one into place -- the commit point. */
    const bool had_dir = FS->stat(FS->ctx, st->dl, &st->st) == FILES_OK;
    if (had_dir) {
        e = s_rename(st, st->dl, st->dold);
        /* the current profile is aside and the new one complete: from here on a reset keeps the new one */
        if (!e && have_cur) st->commit_point = st->steps;
    }
    if (!e) {
        e = s_rename(st, st->dn, st->dl);
        if (e && had_dir) s_rename(st, st->dold, st->dl); /* put the current profile back */
    }
    if (e) {
        remove_tree(st, st->dn);
        st->in_commit = false;
        st->commit_point = 0;
        return fail_io(res, e);
    }
    if (!st->commit_point) st->commit_point = st->steps;

    /* 4. The previous profile and the staging go. A reset from here on keeps the new profile (boot deletes .old). */
    remove_tree(st, st->dold);
    st->in_commit = false;
    return 0;
}

/* ------------------------------------------------------------------------------------------------ boot */

void profile_store_recover(profile_store_t *st)
{
    if (!profile_store_present(st)) return;
    int nh = list_hosts(st);
    for (int i = 0; i < nh; i++) {
        uint8_t id[PROFILE_HOST_ID_LEN];
        memcpy(id, st->hosts[i].id, sizeof id);
        const uint8_t kinds = st->hosts[i].kinds;
        dirs_of(st, id);
        bool live = kinds & PROFILE_DIR_LIVE;
        int lv = live ? check_dir(st, st->dl, id, false, &st->chk, NULL) : 1;
        if (kinds & (PROFILE_DIR_NEW | PROFILE_DIR_OLD)) {
            if (lv == 0) {
                /* the commit point was not reached (or the clean-up was cut short): the profile in place wins */
                remove_tree(st, st->dn);
                remove_tree(st, st->dold);
            } else if (lv > 0) {
                int nv = (kinds & PROFILE_DIR_NEW) ? check_dir(st, st->dn, id, true, &st->chk, NULL) : 1;
                if (nv == 0) { /* cut between the two renames: finish */
                    if (live) remove_tree(st, st->dl);
                    if (FS->rename(FS->ctx, st->dn, st->dl) == FILES_OK) live = true, lv = 0;
                    remove_tree(st, st->dold);
                } else if (nv > 0) {
                    int ov = (kinds & PROFILE_DIR_OLD) ? check_dir(st, st->dold, id, false, &st->chk, NULL) : 1;
                    if (ov == 0) { /* no complete new profile: the previous one back */
                        remove_tree(st, st->dn);
                        if (live) remove_tree(st, st->dl);
                        if (FS->rename(FS->ctx, st->dold, st->dl) == FILES_OK) live = true, lv = 0;
                    } else if (ov > 0) {
                        remove_tree(st, st->dn);
                        remove_tree(st, st->dold);
                    }
                }
            }
        }
        if (!live) continue;
        if (lv > 0) {
            remove_tree(st, st->dl); /* not a complete profile: it does not exist for any purpose */
            continue;
        }
        join(st->p2, sizeof st->p2, st->dl, PROFILE_STAGING_DIR);
        remove_tree(st, st->p2);
    }
}
