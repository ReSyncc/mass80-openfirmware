/* Channel 2 (files): request handling and the upload state machine over an injected filesystem (files_core.h).
 * Portable C99, no allocation; host-tested (test_host/test_files_core.c) under ASan/UBSan. */
#include "files_core.h"
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include "m80_crc16.h"
#include "m80_frame.h"

#define FS (c->env.fs)

/* ------------------------------------------------------------------------------------------------ results */

static int fail(files_result_t *res, int code, const char *msg)
{
    res->code = code;
    res->msg = msg;
    return code;
}

static int failf(files_core_t *c, files_result_t *res, int code, const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(c->msg, sizeof c->msg, fmt, ap);
    va_end(ap);
    return fail(res, code, c->msg);
}

/* A filesystem error as the protocol's error. */
static int fs_fail(files_core_t *c, files_result_t *res, int e)
{
    switch (e) {
    case FILES_E_NOENT: return fail(res, M80_ERR_NOT_FOUND, "not found");
    case FILES_E_NOMEDIA: return fail(res, M80_ERR_NOT_FOUND, "no SD card");
    case FILES_E_NOSPC: return fail(res, M80_ERR_NO_SPACE, "no space left on the SD card");
    case FILES_E_DENIED: return fail(res, M80_ERR_DENIED, "denied by the filesystem");
    case FILES_E_EXIST: return fail(res, M80_ERR_BAD_PAYLOAD, "path: already exists");
    case FILES_E_INVAL: return fail(res, M80_ERR_BAD_PAYLOAD, "path: rejected by the filesystem");
    case FILES_E_TOOLONG: return fail(res, M80_ERR_INTERNAL, "directory tree too deep");
    default: return failf(c, res, M80_ERR_INTERNAL, "SD card I/O error (%d)", e);
    }
}

int files_err_payload(uint8_t *buf, size_t cap, const files_result_t *res)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "code", (uint64_t)res->code);
    m80_cbor_kv_text(&w, "msg", res->msg ? res->msg : "error");
    if (res->has_next) m80_cbor_kv_uint(&w, "next", res->next);
    m80_cbor_map_end(&w);
    return m80_cbor_writer_finish(&w);
}

/* ------------------------------------------------------------------------------------------------ payload */

static bool is_nullish(m80_cbor_item_t v) { return v.n == 1 && (v.p[0] == 0xF6 || v.p[0] == 0xF7); }

/* Optional key: absent and null both mean "not given". */
static bool get_opt(m80_cbor_item_t body, const char *key, m80_cbor_item_t *v)
{
    return m80_cbor_map_get(body, key, v) && !is_nullish(*v);
}

static int get_uint(files_core_t *c, m80_cbor_item_t body, const char *key, uint64_t max, uint64_t *out,
                    files_result_t *res)
{
    m80_cbor_item_t v;
    if (!m80_cbor_map_get(body, key, &v) || !m80_cbor_get_uint(v, out) || *out > max)
        return failf(c, res, M80_ERR_BAD_PAYLOAD, "%s: unsigned integer required", key);
    return 0;
}

static int get_bytes(files_core_t *c, m80_cbor_item_t body, const char *key, const uint8_t **b, size_t *n,
                     files_result_t *res)
{
    m80_cbor_item_t v;
    if (!m80_cbor_map_get(body, key, &v) || !m80_cbor_get_bytes(v, b, n))
        return failf(c, res, M80_ERR_BAD_PAYLOAD, "%s: bytes required", key);
    return 0;
}

/* A validated device path into out (FILES_PATH_MAX + 1 bytes). The staging area is off limits. */
static int get_path(m80_cbor_item_t body, char *out, files_result_t *res)
{
    m80_cbor_item_t v;
    const char *s;
    size_t n;
    if (!m80_cbor_map_get(body, "path", &v) || !m80_cbor_get_text(v, &s, &n))
        return fail(res, M80_ERR_BAD_PAYLOAD, "path: text required");
    files_path_err_t e = files_path_check(s, n);
    if (e != FILES_PATH_OK) return fail(res, M80_ERR_BAD_PAYLOAD, files_path_strerror(e));
    memcpy(out, s, n);
    out[n] = 0;
    if (files_path_is_reserved(out)) return fail(res, M80_ERR_DENIED, "reserved path");
    return 0;
}

static bool is_root(const char *p) { return p[0] == '/' && p[1] == 0; }

/* Parent of a valid non-root path into out ("/a/b" -> "/a", "/a" -> "/"). */
static void parent_of(const char *p, char *out)
{
    size_t n = strlen(p);
    while (n > 0 && p[n - 1] != '/') n--;
    if (n <= 1) {
        out[0] = '/';
        out[1] = 0;
        return;
    }
    memcpy(out, p, n - 1);
    out[n - 1] = 0;
}

/* ------------------------------------------------------------------------------------------------ CBOR sizes */

static size_t head_len(uint64_t v) { return v < 24 ? 1 : v <= 0xFF ? 2 : v <= 0xFFFF ? 3 : v <= 0xFFFFFFFFull ? 5 : 9; }

/* {"dir": b, "name": t, "size": u[, "mtime": u]} and the LIST envelope {"entries": [...], "more": b} (array head <= 2
 * bytes). */
static size_t list_entry_len(size_t name_len, uint64_t size, uint64_t mtime)
{
    return 16 + head_len(name_len) + name_len + head_len(size) + (mtime ? 6 + head_len(mtime) : 0);
}
#define LIST_ENVELOPE 17
/* {"data": bytes(n >= 256), "eof": b} */
#define READ_ENVELOPE 14

uint32_t files_chunk_size(size_t max_payload, size_t io_len)
{
    /* Leave room for the WRITE_CHUNK envelope (as m80d does: 48 bytes); whole 512-byte sectors when possible so
     * consecutive chunks land sector-aligned on the card. */
    size_t room = max_payload > 48 ? max_payload - 48 : 0;
    if (room > io_len) room = io_len;
    if (room >= 512) return (uint32_t)(room & ~(size_t)511);
    if (room >= 64) return (uint32_t)(room & ~(size_t)63);
    return room ? (uint32_t)room : 1;
}

/* ------------------------------------------------------------------------------------------------ tree removal */

/* Delete the directory tree at c->tree (strlen top_len) with bounded memory: no recursion and one open directory at a
 * time. Files are removed while scanning; on a subdirectory the scan descends into it, and when a directory is empty
 * it is removed and the scan restarts in its parent (entries already removed are gone from it). */
static int delete_tree(files_core_t *c, size_t top_len)
{
    size_t len = top_len;
    for (;;) {
        void *d;
        int e = FS->opendir(FS->ctx, c->tree, &d);
        if (e) return e;
        bool descend = false;
        int r;
        while ((r = FS->readdir(FS->ctx, d, &c->de)) > 0) {
            const char *name = c->de.name;
            size_t nl = strlen(name);
            if (nl == 0 || strcmp(name, ".") == 0 || strcmp(name, "..") == 0) continue;
            if (len + 1 + nl > FILES_TREE_PATH_MAX) {
                FS->closedir(FS->ctx, d);
                return FILES_E_TOOLONG;
            }
            c->tree[len] = '/';
            memcpy(c->tree + len + 1, name, nl + 1);
            if (c->de.dir) {
                len += 1 + nl;
                descend = true;
                break;
            }
            e = FS->remove(FS->ctx, c->tree);
            c->tree[len] = 0;
            if (e) {
                FS->closedir(FS->ctx, d);
                return e;
            }
        }
        FS->closedir(FS->ctx, d);
        if (r < 0) return r;
        if (descend) continue;
        e = FS->remove(FS->ctx, c->tree); /* now empty */
        if (e) return e;
        if (len == top_len) return FILES_OK;
        while (len > top_len && c->tree[len - 1] != '/') len--;
        c->tree[--len] = 0; /* back to the parent */
    }
}

static int remove_tree(files_core_t *c, const char *path)
{
    size_t n = strlen(path);
    memcpy(c->tree, path, n + 1);
    return delete_tree(c, n);
}

/* ------------------------------------------------------------------------------------------------ upload */

static void read_cache_close(files_core_t *c)
{
    if (c->rd.f) FS->close(FS->ctx, c->rd.f);
    c->rd.f = NULL;
    c->rd.path[0] = 0;
}

/* Remove the staging directory once nothing is in it (fails harmlessly while something is). */
static void staging_tidy(files_core_t *c) { (void)FS->remove(FS->ctx, FILES_STAGING); }

static void xfer_discard(files_core_t *c)
{
    if (!c->x.active) return;
    if (c->x.f) FS->close(FS->ctx, c->x.f);
    c->x.f = NULL;
    (void)FS->remove(FS->ctx, c->x.tmp);
    c->x.active = false;
    staging_tidy(c);
}

void files_core_discard(files_core_t *c) { xfer_discard(c); }

void files_core_tick(files_core_t *c, uint32_t now_ms)
{
    if (c->x.active && (uint32_t)(now_ms - c->x.last_ms) >= FILES_IDLE_MS) xfer_discard(c);
    if (c->rd.f && (uint32_t)(now_ms - c->rd.last_ms) >= FILES_IDLE_MS) read_cache_close(c);
}

static int do_write_begin(files_core_t *c, m80_cbor_item_t body, uint32_t now_ms, size_t max_payload,
                          m80_cbor_writer_t *w, files_result_t *res)
{
    uint64_t size;
    const uint8_t *sha;
    size_t sha_len;
    if (get_path(body, c->path, res) || get_uint(c, body, "size", UINT64_MAX, &size, res) ||
        get_bytes(c, body, "sha256", &sha, &sha_len, res))
        return res->code;
    if (sha_len != 32) return fail(res, M80_ERR_BAD_PAYLOAD, "sha256: 32 bytes required");
    if (is_root(c->path)) return fail(res, M80_ERR_BAD_PAYLOAD, "path: cannot write the root");
    if (c->x.active) return fail(res, M80_ERR_BUSY, "busy: another upload is in progress");
    if (size > 0xFFFFFFFFull) return fail(res, M80_ERR_BAD_PAYLOAD, "size: larger than a FAT file can be");

    parent_of(c->path, c->path2);
    int e;
    if (!is_root(c->path2)) {
        e = FS->stat(FS->ctx, c->path2, &c->st);
        if (e == FILES_E_NOENT) return fail(res, M80_ERR_NOT_FOUND, "parent directory does not exist");
        if (e) return fs_fail(c, res, e);
        if (!c->st.dir) return fail(res, M80_ERR_BAD_PAYLOAD, "path: parent is not a directory");
    }
    e = FS->stat(FS->ctx, c->path, &c->st);
    if (e == FILES_OK && c->st.dir) return fail(res, M80_ERR_BAD_PAYLOAD, "path is a directory");
    if (e && e != FILES_E_NOENT) return fs_fail(c, res, e);

    uint64_t free_bytes = 0;
    uint32_t cluster = 0;
    e = FS->space(FS->ctx, &free_bytes, &cluster);
    if (e) return fs_fail(c, res, e);
    if (!cluster) cluster = 1;
    uint64_t need = (size + cluster - 1) / cluster * cluster;
    if (FS->stat(FS->ctx, FILES_STAGING, &c->st) == FILES_E_NOENT) need += cluster; /* the staging directory */
    if (need > free_bytes)
        return failf(c, res, M80_ERR_NO_SPACE, "no space: %llu bytes needed, %llu free", (unsigned long long)need,
                     (unsigned long long)free_bytes);

    e = FS->mkdir(FS->ctx, FILES_STAGING);
    if (e && e != FILES_E_EXIST) return fs_fail(c, res, e);
    uint32_t id = c->next_xfer++;
    if (c->next_xfer == 0) c->next_xfer = 1;
    snprintf(c->x.tmp, sizeof c->x.tmp, "%s/xfer%lu.part", FILES_STAGING, (unsigned long)id);
    e = FS->open_write(FS->ctx, c->x.tmp, &c->x.f);
    if (e) {
        c->x.f = NULL;
        staging_tidy(c);
        return fs_fail(c, res, e);
    }
    c->env.hash->start(c->env.hash->ctx);
    c->x.active = true;
    c->x.id = id;
    c->x.chunk = files_chunk_size(max_payload, c->env.io_len);
    c->x.size = size;
    c->x.written = 0;
    c->x.last_ms = now_ms;
    memcpy(c->x.sha256, sha, 32);
    memcpy(c->x.path, c->path, sizeof c->x.path);

    m80_cbor_map_begin(w);
    m80_cbor_kv_uint(w, "xfer", id);
    m80_cbor_kv_uint(w, "chunk", c->x.chunk);
    m80_cbor_map_end(w);
    return 0;
}

/* The upload named by "xfer", or an error. */
static int find_xfer(files_core_t *c, m80_cbor_item_t body, uint32_t now_ms, files_result_t *res)
{
    uint64_t id;
    if (get_uint(c, body, "xfer", 0xFFFFFFFFull, &id, res)) return res->code;
    if (!c->x.active || c->x.id != id) return fail(res, M80_ERR_NOT_FOUND, "unknown transfer");
    c->x.last_ms = now_ms;
    return 0;
}

static int do_write_chunk(files_core_t *c, m80_cbor_item_t body, uint32_t now_ms, m80_cbor_writer_t *w,
                          files_result_t *res)
{
    uint64_t off;
    const uint8_t *data;
    size_t n;
    if (find_xfer(c, body, now_ms, res) || get_uint(c, body, "off", UINT64_MAX, &off, res) ||
        get_bytes(c, body, "data", &data, &n, res))
        return res->code;
    if (n > c->x.chunk) return failf(c, res, M80_ERR_BAD_PAYLOAD, "data: more than %lu bytes", (unsigned long)c->x.chunk);
    if (off != c->x.written) {
        res->has_next = true;
        res->next = c->x.written;
        return failf(c, res, M80_ERR_BAD_PAYLOAD, "off: unexpected offset %llu, next is %llu", (unsigned long long)off,
                     (unsigned long long)c->x.written);
    }
    if (n > c->x.size - c->x.written) return fail(res, M80_ERR_BAD_PAYLOAD, "data: beyond the declared size");
    if (n) {
        memcpy(c->env.io, data, n); /* aligned, DMA-capable buffer: whole sectors go to the card directly */
        int e = FS->write(FS->ctx, c->x.f, c->env.io, n);
        if (e) {
            xfer_discard(c);
            return fs_fail(c, res, e);
        }
        c->env.hash->update(c->env.hash->ctx, c->env.io, n);
        c->x.written += n;
    }
    m80_cbor_map_begin(w);
    m80_cbor_kv_uint(w, "next", c->x.written);
    m80_cbor_map_end(w);
    return 0;
}

static int do_write_end(files_core_t *c, m80_cbor_item_t body, uint32_t now_ms, m80_cbor_writer_t *w,
                        files_result_t *res)
{
    if (find_xfer(c, body, now_ms, res)) return res->code;
    if (c->x.written != c->x.size) { /* the hash cannot match: a host cancels an upload this way */
        xfer_discard(c);
        return fail(res, M80_ERR_INTERNAL, "hash mismatch");
    }
    uint8_t digest[32];
    c->env.hash->finish(c->env.hash->ctx, digest);
    if (memcmp(digest, c->x.sha256, 32) != 0) {
        xfer_discard(c);
        return fail(res, M80_ERR_INTERNAL, "hash mismatch");
    }
    int e = FS->close(FS->ctx, c->x.f);
    c->x.f = NULL;
    if (e) {
        xfer_discard(c);
        return fs_fail(c, res, e);
    }
    read_cache_close(c); /* the file it holds may be the one replaced */

    /* FAT cannot rename over an existing file: move the old one aside first, and back if the rename fails. */
    bool replaced = false;
    e = FS->stat(FS->ctx, c->x.path, &c->st);
    if (e == FILES_OK && c->st.dir) {
        xfer_discard(c);
        return fail(res, M80_ERR_BAD_PAYLOAD, "path is a directory");
    }
    snprintf(c->path2, sizeof c->path2, "%s/xfer%lu.old", FILES_STAGING, (unsigned long)c->x.id);
    if (e == FILES_OK) {
        e = FS->rename(FS->ctx, c->x.path, c->path2);
        if (e) {
            xfer_discard(c);
            return fs_fail(c, res, e);
        }
        replaced = true;
    } else if (e != FILES_E_NOENT) {
        xfer_discard(c);
        return fs_fail(c, res, e);
    }
    e = FS->rename(FS->ctx, c->x.tmp, c->x.path);
    if (e) {
        if (replaced) (void)FS->rename(FS->ctx, c->path2, c->x.path);
        xfer_discard(c);
        return fs_fail(c, res, e);
    }
    if (replaced) (void)FS->remove(FS->ctx, c->path2); /* a leftover is cleared at the next boot */
    c->x.active = false;
    staging_tidy(c);
    m80_cbor_map_begin(w);
    m80_cbor_map_end(w);
    return 0;
}

/* ------------------------------------------------------------------------------------------------ other methods */

static int do_stat(files_core_t *c, m80_cbor_item_t body, m80_cbor_writer_t *w, files_result_t *res)
{
    if (get_path(body, c->path, res)) return res->code;
    files_stat_t st = { true, 0, 0 };
    if (!is_root(c->path)) {
        int e = FS->stat(FS->ctx, c->path, &st);
        if (e) return fs_fail(c, res, e);
    }
    m80_cbor_map_begin(w);
    m80_cbor_kv_uint(w, "size", st.dir ? 0 : st.size);
    m80_cbor_kv_bool(w, "dir", st.dir);
    m80_cbor_kv_uint(w, "mtime", st.mtime);
    m80_cbor_map_end(w);
    return 0;
}

/* LIST page state */
typedef struct {
    size_t budget, total, arena_len;
    int count;
    bool more;
} page_t;

static const char *ent_name(const files_core_t *c, int i) { return c->arena + c->list[i].off; }

static void page_evict_last(files_core_t *c, page_t *pg)
{
    files_list_ent_t *last = &c->list[pg->count - 1];
    memcpy(c->cutoff, c->arena + last->off, (size_t)last->len + 1);
    pg->more = true;
    pg->total -= list_entry_len(last->len, last->size, last->mtime);
    size_t off = last->off, ln = (size_t)last->len + 1;
    memmove(c->arena + off, c->arena + off + ln, pg->arena_len - off - ln);
    pg->arena_len -= ln;
    pg->count--;
    for (int i = 0; i < pg->count; i++)
        if (c->list[i].off > off) c->list[i].off = (uint16_t)(c->list[i].off - ln);
}

/* Keep the smallest names that fit: insert in order, then drop the largest while the page is too big. */
static void page_add(files_core_t *c, page_t *pg, const char *name, size_t nl, bool dir, uint64_t size,
                     uint64_t mtime)
{
    if (pg->arena_len + nl + 1 > sizeof c->arena) { /* cannot happen: kept names fit one frame */
        if (!pg->more || strcmp(name, c->cutoff) < 0) memcpy(c->cutoff, name, nl + 1);
        pg->more = true;
        return;
    }
    int lo = 0, hi = pg->count;
    while (lo < hi) {
        int mid = (lo + hi) / 2;
        if (strcmp(ent_name(c, mid), name) < 0) lo = mid + 1;
        else hi = mid;
    }
    memcpy(c->arena + pg->arena_len, name, nl + 1);
    memmove(&c->list[lo + 1], &c->list[lo], (size_t)(pg->count - lo) * sizeof c->list[0]);
    c->list[lo].off = (uint16_t)pg->arena_len;
    c->list[lo].len = (uint16_t)nl;
    c->list[lo].dir = dir;
    c->list[lo].size = size;
    c->list[lo].mtime = mtime;
    pg->arena_len += nl + 1;
    pg->count++;
    pg->total += list_entry_len(nl, size, mtime);
    while (pg->count > FILES_LIST_MAX_ENTRIES || LIST_ENVELOPE + pg->total > pg->budget) page_evict_last(c, pg);
}

static int do_list(files_core_t *c, m80_cbor_item_t body, size_t max_payload, m80_cbor_writer_t *w,
                   files_result_t *res)
{
    if (get_path(body, c->path, res)) return res->code;
    m80_cbor_item_t v;
    bool has_after = false;
    if (get_opt(body, "after", &v)) {
        if (!m80_cbor_get_text_buf(v, c->after, sizeof c->after))
            return fail(res, M80_ERR_BAD_PAYLOAD, "after: text of at most 255 bytes required");
        has_after = true;
    }
    bool root = is_root(c->path);
    if (!root) {
        int e = FS->stat(FS->ctx, c->path, &c->st);
        if (e) return fs_fail(c, res, e);
        if (!c->st.dir) return fail(res, M80_ERR_BAD_PAYLOAD, "path: not a directory");
    }
    void *d;
    int e = FS->opendir(FS->ctx, c->path, &d);
    if (e) return fs_fail(c, res, e);
    page_t pg = { max_payload, 0, 0, 0, false };
    int r;
    while ((r = FS->readdir(FS->ctx, d, &c->de)) > 0) {
        const char *name = c->de.name;
        size_t nl = strlen(name);
        uint64_t size = c->de.dir ? 0 : c->de.size;
        if (nl == 0 || strcmp(name, ".") == 0 || strcmp(name, "..") == 0) continue;
        if (root && files_name_is_staging(name)) continue; /* hidden */
        if (has_after && strcmp(name, c->after) <= 0) continue;
        if (pg.more && strcmp(name, c->cutoff) >= 0) continue;
        uint64_t mtime = c->de.mtime;
        if (LIST_ENVELOPE + list_entry_len(nl, size, mtime) > pg.budget) continue; /* never fits this frame */
        page_add(c, &pg, name, nl, c->de.dir, size, mtime);
    }
    FS->closedir(FS->ctx, d);
    if (r < 0) return fs_fail(c, res, r);

    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "entries");
    m80_cbor_array_begin(w);
    for (int i = 0; i < pg.count; i++) {
        m80_cbor_map_begin(w);
        m80_cbor_kv_text(w, "name", ent_name(c, i));
        m80_cbor_kv_uint(w, "size", c->list[i].size);
        m80_cbor_kv_bool(w, "dir", c->list[i].dir);
        if (c->list[i].mtime) m80_cbor_kv_uint(w, "mtime", c->list[i].mtime);
        m80_cbor_map_end(w);
    }
    m80_cbor_array_end(w);
    m80_cbor_kv_bool(w, "more", pg.more);
    m80_cbor_map_end(w);
    return 0;
}

static int do_read(files_core_t *c, m80_cbor_item_t body, uint32_t now_ms, size_t max_payload, m80_cbor_writer_t *w,
                   files_result_t *res)
{
    uint64_t off, len;
    if (get_path(body, c->path, res) || get_uint(c, body, "off", UINT64_MAX, &off, res) ||
        get_uint(c, body, "len", UINT64_MAX, &len, res))
        return res->code;
    if (is_root(c->path)) return fail(res, M80_ERR_BAD_PAYLOAD, "path is a directory");
    if (!c->rd.f || strcmp(c->rd.path, c->path) != 0) {
        read_cache_close(c);
        int e = FS->stat(FS->ctx, c->path, &c->st);
        if (e) return fs_fail(c, res, e);
        if (c->st.dir) return fail(res, M80_ERR_BAD_PAYLOAD, "path is a directory");
        e = FS->open_read(FS->ctx, c->path, &c->rd.f, &c->rd.size);
        if (e) {
            c->rd.f = NULL;
            return fs_fail(c, res, e);
        }
        memcpy(c->rd.path, c->path, sizeof c->rd.path);
    }
    c->rd.last_ms = now_ms;
    size_t room = max_payload > READ_ENVELOPE ? max_payload - READ_ENVELOPE : 0;
    if (room > c->env.io_len) room = c->env.io_len;
    uint64_t left = off < c->rd.size ? c->rd.size - off : 0;
    size_t n = room;
    if (n > len) n = (size_t)len;
    if (n > left) n = (size_t)left;
    size_t got = 0;
    if (n) {
        int e = FS->read(FS->ctx, c->rd.f, off, c->env.io, n, &got);
        if (e) {
            read_cache_close(c);
            return fs_fail(c, res, e);
        }
        if (got > n) got = n;
    }
    m80_cbor_map_begin(w);
    m80_cbor_kv_bytes(w, "data", c->env.io, got);
    m80_cbor_kv_bool(w, "eof", got < n || off + got >= c->rd.size);
    m80_cbor_map_end(w);
    return 0;
}

static int do_delete(files_core_t *c, m80_cbor_item_t body, m80_cbor_writer_t *w, files_result_t *res)
{
    if (get_path(body, c->path, res)) return res->code;
    bool recursive = false;
    m80_cbor_item_t v;
    if (get_opt(body, "recursive", &v) && !m80_cbor_get_bool(v, &recursive))
        return fail(res, M80_ERR_BAD_PAYLOAD, "recursive: bool required");
    if (is_root(c->path)) return fail(res, M80_ERR_DENIED, "cannot delete the root");
    int e = FS->stat(FS->ctx, c->path, &c->st);
    if (e) return fs_fail(c, res, e);
    read_cache_close(c);
    if (c->st.dir && recursive) e = remove_tree(c, c->path);
    else e = FS->remove(FS->ctx, c->path);
    if (e == FILES_E_DENIED && c->st.dir && !recursive) return fail(res, M80_ERR_DENIED, "directory not empty");
    if (e) return fs_fail(c, res, e);
    m80_cbor_map_begin(w);
    m80_cbor_map_end(w);
    return 0;
}

static int do_mkdir(files_core_t *c, m80_cbor_item_t body, m80_cbor_writer_t *w, files_result_t *res)
{
    if (get_path(body, c->path, res)) return res->code;
    /* every prefix that ends at a '/' or at the end of the path, shortest first (the root exists) */
    size_t n = strlen(c->path);
    for (size_t i = 2; i <= n; i++) {
        if (i < n && c->path[i] != '/') continue;
        memcpy(c->path2, c->path, i);
        c->path2[i] = 0;
        int e = FS->stat(FS->ctx, c->path2, &c->st);
        if (e == FILES_OK) {
            if (!c->st.dir) return failf(c, res, M80_ERR_BAD_PAYLOAD, "path: %s is a file", c->path2);
            continue;
        }
        if (e != FILES_E_NOENT) return fs_fail(c, res, e);
        e = FS->mkdir(FS->ctx, c->path2);
        if (e && e != FILES_E_EXIST) return fs_fail(c, res, e);
    }
    m80_cbor_map_begin(w);
    m80_cbor_map_end(w);
    return 0;
}

/* ------------------------------------------------------------------------------------------------ rename */

/* The next code point of a valid UTF-8 string (files_path_check() accepted it), advancing *p. */
static uint32_t next_cp(const char **p)
{
    const uint8_t *s = (const uint8_t *)*p;
    uint32_t cp = s[0];
    size_t n = 1;
    if (cp >= 0xF0) { cp &= 0x07; n = 4; }
    else if (cp >= 0xE0) { cp &= 0x0F; n = 3; }
    else if (cp >= 0xC0) { cp &= 0x1F; n = 2; }
    for (size_t i = 1; i < n; i++) cp = (cp << 6) | (s[i] & 0x3F);
    *p += n;
    return cp;
}

/* A code point as FAT compares names: FatFs upper-cases every UTF-16 unit of a long name (ff_wtoupper), so code points
 * beyond the BMP (surrogate pairs) compare exactly. */
static uint32_t fold(const files_core_t *c, uint32_t cp)
{
    if (cp < 0x80) return cp >= 'a' && cp <= 'z' ? cp - 'a' + 'A' : cp;
    if (cp >= 0x10000 || !FS->upcase) return cp;
    return FS->upcase(FS->ctx, cp);
}

/* If the valid path a names the first bytes of the valid path b as FAT compares names, how many bytes of b; else 0.
 * (Code point by code point: an upper-cased letter may be encoded in another number of bytes.) */
static size_t same_prefix(const files_core_t *c, const char *a, const char *b)
{
    const char *pa = a, *pb = b;
    while (*pa) {
        if (!*pb || fold(c, next_cp(&pa)) != fold(c, next_cp(&pb))) return 0;
    }
    return (size_t)(pb - b);
}

static int get_text(files_core_t *c, m80_cbor_item_t body, const char *key, const char **s, size_t *n,
                    files_result_t *res)
{
    m80_cbor_item_t v;
    if (!m80_cbor_map_get(body, key, &v) || !m80_cbor_get_text(v, s, n))
        return failf(c, res, M80_ERR_BAD_PAYLOAD, "%s: text required", key);
    return 0;
}

/* The path rules for one of RENAME's paths (its key leads the message), into out (FILES_PATH_MAX + 1 bytes). */
static int check_path(files_core_t *c, const char *key, const char *s, size_t n, char *out, files_result_t *res)
{
    files_path_err_t e = files_path_check(s, n);
    if (e != FILES_PATH_OK) return failf(c, res, M80_ERR_BAD_PAYLOAD, "%s: %s", key, files_path_strerror(e));
    memcpy(out, s, n);
    out[n] = 0;
    if (files_path_is_reserved(out)) return fail(res, M80_ERR_DENIED, "reserved path");
    return 0;
}

/* RENAME {"from", "to"}: the checks of docs/contracts/gaps1/README.md "Row 24", in its order (the first that fails is
 * answered). It leaves the upload alone (its staged data is in the reserved directory; an upload whose target directory
 * moves away fails at WRITE_END like one whose parent vanished). */
static int do_rename(files_core_t *c, m80_cbor_item_t body, m80_cbor_writer_t *w, files_result_t *res)
{
    const char *fs_, *ts;
    size_t fn, tn;
    /* 1. both are text; 2. the path rules, `from` first */
    if (get_text(c, body, "from", &fs_, &fn, res) || get_text(c, body, "to", &ts, &tn, res) ||
        check_path(c, "from", fs_, fn, c->path, res) || check_path(c, "to", ts, tn, c->path2, res))
        return res->code;
    const char *from = c->path, *to = c->path2;
    /* 3. neither is the root */
    if (is_root(from) || is_root(to)) return fail(res, M80_ERR_DENIED, "cannot rename the root");
    /* 4. `to` is not inside `from` (by name here; the filesystem also refuses it by identity: FILES_E_LOOP) */
    size_t n = same_prefix(c, from, to);
    if (n && to[n] == '/') return fail(res, M80_ERR_BAD_PAYLOAD, "to: inside from");
    /* 5. `from` exists */
    int e = FS->stat(FS->ctx, from, &c->st);
    if (e) return fs_fail(c, res, e); /* FILES_E_NOENT: ERR 4 "not found" */
    /* 6. `to` names `from` itself: exactly (nothing to do), or but for case (renamed below, checks 7 and 8 skipped) */
    bool itself = n && to[n] == 0;
    if (itself && strcmp(from, to) == 0) {
        m80_cbor_map_begin(w);
        m80_cbor_map_end(w);
        return 0;
    }
    if (!itself) {
        /* 7. `to`'s parent is a directory (c->tree: scratch, no directory tree is being deleted) */
        parent_of(to, c->tree);
        if (!is_root(c->tree)) {
            e = FS->stat(FS->ctx, c->tree, &c->st);
            if (e == FILES_E_NOENT) return fail(res, M80_ERR_NOT_FOUND, "parent directory does not exist");
            if (e) return fs_fail(c, res, e);
            if (!c->st.dir) return fail(res, M80_ERR_BAD_PAYLOAD, "to: parent is not a directory");
        }
        /* 8. nothing at `to` (the filesystem's lookup compares names as FAT does) */
        e = FS->stat(FS->ctx, to, &c->st);
        if (e == FILES_OK) return fail(res, M80_ERR_BAD_PAYLOAD, "to: already exists");
        if (e != FILES_E_NOENT) return fs_fail(c, res, e);
    }
    /* 9. the rename; the READ cache may hold the file moved (or one in the directory moved) under its old path */
    read_cache_close(c);
    e = FS->rename(FS->ctx, from, to);
    if (e == FILES_E_EXIST) return fail(res, M80_ERR_BAD_PAYLOAD, "to: already exists");
    if (e == FILES_E_LOOP) return fail(res, M80_ERR_BAD_PAYLOAD, "to: inside from");
    if (e == FILES_E_INVAL) return fail(res, M80_ERR_BAD_PAYLOAD, "to: rejected by the filesystem");
    if (e) return fs_fail(c, res, e);
    m80_cbor_map_begin(w);
    m80_cbor_map_end(w);
    return 0;
}

/* ------------------------------------------------------------------------------------------------ entry points */

void files_core_init(files_core_t *c, const files_env_t *env)
{
    memset(c, 0, sizeof *c);
    c->env = *env;
    c->next_xfer = env->first_xfer ? env->first_xfer : 1;
}

void files_core_boot(files_core_t *c)
{
    if (FS->mounted(FS->ctx) != FILES_OK) return;
    (void)remove_tree(c, FILES_STAGING); /* usually absent (NOENT) */
}

int files_core_request(files_core_t *c, uint16_t method, m80_cbor_item_t body, uint32_t now_ms, size_t max_payload,
                       m80_cbor_writer_t *w, files_result_t *res)
{
    memset(res, 0, sizeof *res);
    if (method < FILES_STAT || method > FILES_RENAME) return fail(res, M80_ERR_UNKNOWN_METHOD, "unknown method");
    if (max_payload > M80_MAX_PAYLOAD) max_payload = M80_MAX_PAYLOAD;
    if (FS->mounted(FS->ctx) != FILES_OK) return fail(res, M80_ERR_NOT_FOUND, "no SD card");
    if (!body.p || m80_cbor_type(body) != M80_CBOR_MAP) return fail(res, M80_ERR_BAD_PAYLOAD, "payload must be a map");
    switch (method) {
    case FILES_STAT: return do_stat(c, body, w, res);
    case FILES_LIST: return do_list(c, body, max_payload, w, res);
    case FILES_WRITE_BEGIN: return do_write_begin(c, body, now_ms, max_payload, w, res);
    case FILES_WRITE_CHUNK: return do_write_chunk(c, body, now_ms, w, res);
    case FILES_WRITE_END: return do_write_end(c, body, now_ms, w, res);
    case FILES_READ: return do_read(c, body, now_ms, max_payload, w, res);
    case FILES_DELETE: return do_delete(c, body, w, res);
    case FILES_MKDIR: return do_mkdir(c, body, w, res);
    default: return do_rename(c, body, w, res);
    }
}

/* ------------------------------------------------------------------------------------------------ retries */

files_reqkey_t files_reqkey(uint16_t seq, uint16_t method, const uint8_t *payload, size_t plen)
{
    const uint8_t m[2] = { (uint8_t)(method & 0xFF), (uint8_t)(method >> 8) };
    files_reqkey_t k = { seq, method, m80_crc16_update(m80_crc16(m, 2), payload, plen), (uint16_t)plen };
    return k;
}

bool files_reqkey_eq(const files_reqkey_t *a, const files_reqkey_t *b)
{
    return a->seq == b->seq && a->method == b->method && a->crc == b->crc && a->len == b->len;
}

const files_dup_entry_t *files_dup_find(const files_dup_t *d, const files_reqkey_t *k, uint32_t now_ms)
{
    for (int i = 0; i < FILES_DUP_SLOTS; i++) {
        const files_dup_entry_t *e = &d->e[i];
        if (e->used && (uint32_t)(now_ms - e->at_ms) < FILES_DUP_WINDOW_MS && files_reqkey_eq(&e->k, k)) return e;
    }
    return NULL;
}

void files_dup_store(files_dup_t *d, const files_reqkey_t *k, uint8_t kind, const uint8_t *p, size_t n,
                     uint32_t now_ms)
{
    if (n > FILES_DUP_MAX_REPLY) return;
    files_dup_entry_t *e = &d->e[d->next];
    d->next = (uint8_t)((d->next + 1) % FILES_DUP_SLOTS);
    e->used = true;
    e->k = *k;
    e->at_ms = now_ms;
    e->kind = kind;
    e->n = (uint16_t)n;
    if (n) memcpy(e->p, p, n);
}

void files_dup_clear(files_dup_t *d) { memset(d, 0, sizeof *d); }
