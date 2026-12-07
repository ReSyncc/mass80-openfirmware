/* files core over the in-memory filesystem: every method, the upload state machine, LIST paging, RENAME (the
 * contract's case table and golden frames), retries, the deferred-reply path of the link, and fuzz runs of random
 * request sequences (with and without injected faults). */
#include <stdlib.h>
#include "tiny_test.h"
#include "vectors.h"
#include "files_core.h"
#include "files_fakefs.h"
#include "files_rename_cases.h" /* generated from docs/contracts/gaps1/fixtures/files_rename_cases.json */
#include "m80_frame.h"
#include "m80_link.h"

typedef struct {
    fakefs_t fs;
    ref_sha256_t sha;
    files_hash_t hash;
    uint8_t io[FILES_IO_MIN];
    files_core_t core;
    uint8_t rbuf[M80_MAX_PAYLOAD];
    size_t rlen;
    files_result_t res;
    m80_cbor_item_t rsp; /* the RSP payload, or the ERR payload */
    uint32_t now;
    size_t max_payload;
} env_t;

static env_t *T;

static void setup(uint64_t capacity)
{
    T = calloc(1, sizeof *T);
    fakefs_init(&T->fs, capacity, 512);
    T->hash = ref_sha256_ops(&T->sha);
    files_env_t env = { &T->fs.ops, &T->hash, T->io, sizeof T->io, 1 };
    files_core_init(&T->core, &env);
    T->now = 1000;
    T->max_payload = M80_MAX_PAYLOAD;
}

static void teardown(void)
{
    fakefs_free(&T->fs);
    free(T);
    T = NULL;
}

static void fatal(const char *what)
{
    fprintf(stderr, "  FATAL [%s] %s\n", tt_current, what);
    abort();
}

/* ------------------------------------------------------------------------------------------------ requests */

static uint8_t qbuf[M80_MAX_PAYLOAD + 512];
static m80_cbor_writer_t qw;

static void q_begin(void)
{
    m80_cbor_writer_init(&qw, qbuf, sizeof qbuf);
    m80_cbor_map_begin(&qw);
}

static int call_raw(uint16_t method, const uint8_t *p, size_t n)
{
    m80_cbor_item_t body = { NULL, 0 };
    if (n && !m80_cbor_parse(p, n, &body)) fatal("test built bad CBOR");
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, T->rbuf, T->max_payload);
    int code = files_core_request(&T->core, method, body, T->now, T->max_payload, &w, &T->res);
    if (code != T->res.code) fatal("return value != res.code");
    int len;
    if (code == 0) {
        len = m80_cbor_writer_finish(&w);
        if (len < 0) fatal("RSP did not fit max_payload");
    } else {
        if (!T->res.msg) fatal("ERR without message");
        len = files_err_payload(T->rbuf, sizeof T->rbuf, &T->res);
        if (len < 0) fatal("ERR payload");
    }
    T->rlen = (size_t)len;
    if (!m80_cbor_parse(T->rbuf, T->rlen, &T->rsp)) fatal("reply is not one CBOR item");
    return code;
}

static int q_send(uint16_t method)
{
    m80_cbor_map_end(&qw);
    int n = m80_cbor_writer_finish(&qw);
    if (n < 0) fatal("request too large");
    return call_raw(method, qbuf, (size_t)n);
}

static uint64_t r_uint(const char *k)
{
    m80_cbor_item_t v;
    uint64_t x = 0;
    if (!m80_cbor_map_get(T->rsp, k, &v) || !m80_cbor_get_uint(v, &x)) fatal(k);
    return x;
}

static bool r_has(const char *k)
{
    m80_cbor_item_t v;
    return m80_cbor_map_get(T->rsp, k, &v);
}

static bool r_bool(const char *k)
{
    m80_cbor_item_t v;
    bool b = false;
    if (!m80_cbor_map_get(T->rsp, k, &v) || !m80_cbor_get_bool(v, &b)) fatal(k);
    return b;
}

static const uint8_t *r_bytes(const char *k, size_t *n)
{
    m80_cbor_item_t v;
    const uint8_t *b = NULL;
    if (!m80_cbor_map_get(T->rsp, k, &v) || !m80_cbor_get_bytes(v, &b, n)) fatal(k);
    return b;
}

static const char *r_msg(void)
{
    static char m[128];
    m80_cbor_item_t v;
    if (!m80_cbor_map_get(T->rsp, "msg", &v) || !m80_cbor_get_text_buf(v, m, sizeof m)) return "";
    return m;
}

static int stat_(const char *path)
{
    q_begin();
    m80_cbor_kv_text(&qw, "path", path);
    return q_send(FILES_STAT);
}

static int list_(const char *path, const char *after)
{
    q_begin();
    m80_cbor_kv_text(&qw, "path", path);
    if (after) m80_cbor_kv_text(&qw, "after", after);
    return q_send(FILES_LIST);
}

static int begin_(const char *path, uint64_t size, const uint8_t sha[32])
{
    q_begin();
    m80_cbor_kv_text(&qw, "path", path);
    m80_cbor_kv_uint(&qw, "size", size);
    m80_cbor_kv_bytes(&qw, "sha256", sha, 32);
    return q_send(FILES_WRITE_BEGIN);
}

static int chunk_(uint64_t xfer, uint64_t off, const uint8_t *d, size_t n)
{
    q_begin();
    m80_cbor_kv_uint(&qw, "xfer", xfer);
    m80_cbor_kv_uint(&qw, "off", off);
    m80_cbor_kv_bytes(&qw, "data", d, n);
    return q_send(FILES_WRITE_CHUNK);
}

static int end_(uint64_t xfer)
{
    q_begin();
    m80_cbor_kv_uint(&qw, "xfer", xfer);
    return q_send(FILES_WRITE_END);
}

static int read_(const char *path, uint64_t off, uint64_t len)
{
    q_begin();
    m80_cbor_kv_text(&qw, "path", path);
    m80_cbor_kv_uint(&qw, "off", off);
    m80_cbor_kv_uint(&qw, "len", len);
    return q_send(FILES_READ);
}

static int delete_(const char *path, int recursive)
{
    q_begin();
    m80_cbor_kv_text(&qw, "path", path);
    if (recursive >= 0) m80_cbor_kv_bool(&qw, "recursive", recursive != 0);
    return q_send(FILES_DELETE);
}

static int mkdir_(const char *path)
{
    q_begin();
    m80_cbor_kv_text(&qw, "path", path);
    return q_send(FILES_MKDIR);
}

/* Whole upload in chunks of the offered size; returns the first non-zero code. */
static int upload(const char *path, const uint8_t *d, size_t n)
{
    uint8_t sha[32];
    ref_sha256(d, n, sha);
    int code = begin_(path, n, sha);
    if (code) return code;
    uint64_t xfer = r_uint("xfer"), chunk = r_uint("chunk");
    for (size_t off = 0; off < n;) {
        size_t k = n - off < chunk ? n - off : (size_t)chunk;
        code = chunk_(xfer, off, d + off, k);
        if (code) return code;
        off = (size_t)r_uint("next");
    }
    return end_(xfer);
}

static bool file_is(const char *path, const void *d, size_t n)
{
    int i = fakefs_lookup(&T->fs, path);
    return i >= 0 && !T->fs.n[i].dir && T->fs.n[i].size == n && (n == 0 || memcmp(T->fs.n[i].data, d, n) == 0);
}

static void fill(uint8_t *d, size_t n, unsigned seed)
{
    for (size_t i = 0; i < n; i++) d[i] = (uint8_t)tt_rand(&seed);
}

/* the upload machinery left nothing behind */
static bool clean(void)
{
    return !T->core.x.active && fakefs_lookup(&T->fs, FILES_STAGING) < 0 &&
           T->fs.open_files == (T->core.rd.f ? 1 : 0) && !T->fs.dh.used;
}

/* ------------------------------------------------------------------------------------------------ tests */

static void test_stat_and_errors(void)
{
    setup(1 << 20);
    fakefs_put(&T->fs, "/d/a.txt", "hello", 5);
    CHECK_EQ_INT(stat_("/"), 0);
    CHECK(r_bool("dir") && r_uint("size") == 0);
    CHECK_EQ_INT(stat_("/d/a.txt"), 0);
    CHECK(!r_bool("dir") && r_uint("size") == 5 && r_uint("mtime") == T->fs.now);
    CHECK_EQ_INT(stat_("/D/A.TXT"), 0); /* FAT names are case-insensitive */
    CHECK_EQ_INT(stat_("/d"), 0);
    CHECK(r_bool("dir"));
    CHECK_EQ_INT(stat_("/nope"), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(stat_("/nope/x"), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(stat_("/d/a.txt/x"), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(stat_("/a/../b"), M80_ERR_BAD_PAYLOAD);
    CHECK(strstr(r_msg(), "..") != NULL);
    CHECK_EQ_INT(stat_("rel"), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(stat_("/m80tmp"), M80_ERR_DENIED);
    CHECK_EQ_INT(stat_("/M80TMP/xfer1.part"), M80_ERR_DENIED);
    /* payload shape */
    CHECK_EQ_INT(call_raw(FILES_STAT, NULL, 0), M80_ERR_BAD_PAYLOAD);
    const uint8_t arr[] = { 0x81, 0x01 };
    CHECK_EQ_INT(call_raw(FILES_STAT, arr, sizeof arr), M80_ERR_BAD_PAYLOAD);
    q_begin();
    m80_cbor_kv_uint(&qw, "path", 7);
    CHECK_EQ_INT(q_send(FILES_STAT), M80_ERR_BAD_PAYLOAD);
    CHECK(strstr(r_msg(), "path") != NULL);
    q_begin();
    CHECK_EQ_INT(q_send(FILES_READ), M80_ERR_BAD_PAYLOAD);
    /* unknown method, then no card: ERR 4 for every method */
    q_begin();
    CHECK_EQ_INT(q_send(FILES_RENAME + 1), M80_ERR_UNKNOWN_METHOD);
    q_begin();
    CHECK_EQ_INT(q_send(0), M80_ERR_UNKNOWN_METHOD);
    T->fs.mounted = false;
    for (uint16_t m = FILES_STAT; m <= FILES_RENAME; m++) {
        q_begin();
        m80_cbor_kv_text(&qw, "path", "/d/a.txt");
        CHECK_EQ_INT(q_send(m), M80_ERR_NOT_FOUND);
        CHECK_STR(r_msg(), "no SD card");
    }
    CHECK_EQ_INT(call_raw(FILES_LIST, NULL, 0), M80_ERR_NOT_FOUND);
    teardown();
}

static void test_upload_round_trip_and_replace(void)
{
    setup(8 << 20);
    static uint8_t d[100000];
    fill(d, sizeof d, 7);
    CHECK_EQ_INT(mkdir_("/up"), 0);
    CHECK_EQ_INT(upload("/up/big.bin", d, sizeof d), 0);
    CHECK(file_is("/up/big.bin", d, sizeof d));
    CHECK(clean());
    /* replace with other content, keep case of the new name lookup-insensitive */
    CHECK_EQ_INT(upload("/UP/BIG.BIN", d + 5, 777), 0);
    CHECK(file_is("/up/big.bin", d + 5, 777));
    CHECK(clean());
    /* empty file */
    CHECK_EQ_INT(upload("/empty", d, 0), 0);
    CHECK(file_is("/empty", d, 0));
    /* chunk size offered for the full frame and for small negotiated frames */
    uint8_t sha[32];
    ref_sha256(d, 10, sha);
    CHECK_EQ_INT(begin_("/c", 10, sha), 0);
    CHECK_EQ_INT(r_uint("chunk"), 3584);
    CHECK(r_uint("xfer") >= 1);
    files_core_discard(&T->core);
    T->max_payload = 247;
    CHECK_EQ_INT(begin_("/c", 10, sha), 0);
    CHECK_EQ_INT(r_uint("chunk"), 192);
    files_core_discard(&T->core);
    CHECK(clean());
    CHECK_EQ_INT(files_chunk_size(4087, 4096), 3584);
    CHECK_EQ_INT(files_chunk_size(1000, 4096), 512);
    CHECK_EQ_INT(files_chunk_size(100, 4096), 52);
    CHECK_EQ_INT(files_chunk_size(4087, 1024), 1024);
    teardown();
}

static void test_upload_rules(void)
{
    setup(1 << 20);
    static uint8_t d[9000];
    fill(d, sizeof d, 3);
    uint8_t sha[32], bad[32];
    ref_sha256(d, sizeof d, sha);
    memcpy(bad, sha, 32);
    bad[0] ^= 1;

    /* where an upload may go */
    CHECK_EQ_INT(begin_("/", 1, sha), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(begin_("/no/x", 1, sha), M80_ERR_NOT_FOUND);
    fakefs_put(&T->fs, "/file", "x", 1);
    CHECK_EQ_INT(begin_("/file/x", 1, sha), M80_ERR_BAD_PAYLOAD);
    fakefs_mkdirs(&T->fs, "/dir");
    CHECK_EQ_INT(begin_("/dir", 1, sha), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(begin_("/m80tmp/x", 1, sha), M80_ERR_DENIED);
    CHECK_EQ_INT(begin_("/x", 1ull << 32, sha), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(begin_("/x", 2 << 20, sha), M80_ERR_NO_SPACE);
    q_begin();
    m80_cbor_kv_text(&qw, "path", "/x");
    m80_cbor_kv_uint(&qw, "size", 1);
    m80_cbor_kv_bytes(&qw, "sha256", sha, 31);
    CHECK_EQ_INT(q_send(FILES_WRITE_BEGIN), M80_ERR_BAD_PAYLOAD);
    CHECK(strstr(r_msg(), "sha256") != NULL);
    CHECK(clean());

    /* one at a time */
    CHECK_EQ_INT(begin_("/x", sizeof d, sha), 0);
    uint64_t xfer = r_uint("xfer"), chunk = r_uint("chunk");
    CHECK_EQ_INT(begin_("/y", 1, sha), M80_ERR_BUSY);
    CHECK_EQ_INT(begin_("/x", sizeof d, sha), M80_ERR_BUSY);

    /* chunks: unknown id, too big, wrong offsets (ERR 2 + next), beyond the size */
    CHECK_EQ_INT(chunk_(xfer + 1, 0, d, 10), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(chunk_(xfer, 0, d, (size_t)chunk + 1), M80_ERR_BAD_PAYLOAD);
    CHECK(!r_has("next"));
    CHECK_EQ_INT(chunk_(xfer, 0, d, 1000), 0);
    CHECK_EQ_INT(r_uint("next"), 1000);
    CHECK_EQ_INT(chunk_(xfer, 0, d, 1000), M80_ERR_BAD_PAYLOAD); /* stale (a lost reply) */
    CHECK_EQ_INT(r_uint("code"), 2);
    CHECK_EQ_INT(r_uint("next"), 1000);
    CHECK_EQ_INT(chunk_(xfer, 2000, d + 2000, 10), M80_ERR_BAD_PAYLOAD); /* gap */
    CHECK_EQ_INT(r_uint("next"), 1000);
    CHECK_EQ_INT(chunk_(xfer, 1000, d + 1000, 10), 0); /* the host resumes from next */
    CHECK_EQ_INT(r_uint("next"), 1010);
    CHECK_EQ_INT(chunk_(xfer, 1010, d + 1010, 0), 0); /* empty chunk: harmless */
    CHECK_EQ_INT(r_uint("next"), 1010);
    for (size_t off = 1010; off < sizeof d;) {
        size_t k = sizeof d - off < chunk ? sizeof d - off : (size_t)chunk;
        CHECK_EQ_INT(chunk_(xfer, off, d + off, k), 0);
        off = (size_t)r_uint("next");
    }
    CHECK_EQ_INT(chunk_(xfer, sizeof d, d, 1), M80_ERR_BAD_PAYLOAD); /* beyond the declared size */
    CHECK(fakefs_lookup(&T->fs, "/x") < 0);                         /* nothing at the target before END */
    CHECK_EQ_INT(end_(xfer), 0);
    CHECK(file_is("/x", d, sizeof d));
    CHECK(clean());
    CHECK_EQ_INT(end_(xfer), M80_ERR_NOT_FOUND); /* done */

    /* hash mismatch: ERR 7, nothing left, the old file untouched */
    CHECK_EQ_INT(begin_("/x", 100, bad), 0);
    xfer = r_uint("xfer");
    CHECK_EQ_INT(chunk_(xfer, 0, d + 1, 100), 0);
    CHECK_EQ_INT(end_(xfer), M80_ERR_INTERNAL);
    CHECK_STR(r_msg(), "hash mismatch");
    CHECK(file_is("/x", d, sizeof d));
    CHECK(clean());
    CHECK_EQ_INT(begin_("/new", 100, bad), 0);
    xfer = r_uint("xfer");
    CHECK_EQ_INT(chunk_(xfer, 0, d, 100), 0);
    CHECK_EQ_INT(end_(xfer), M80_ERR_INTERNAL);
    CHECK(fakefs_lookup(&T->fs, "/new") < 0);
    CHECK(clean());

    /* cancel: WRITE_END before all data arrived cannot match the hash -> ERR 7, nothing left; the old file stays */
    CHECK_EQ_INT(begin_("/inc", 100, sha), 0);
    xfer = r_uint("xfer");
    CHECK_EQ_INT(chunk_(xfer, 0, d, 50), 0);
    CHECK_EQ_INT(end_(xfer), M80_ERR_INTERNAL);
    CHECK_STR(r_msg(), "hash mismatch");
    CHECK(fakefs_lookup(&T->fs, "/inc") < 0);
    CHECK(clean());
    CHECK_EQ_INT(begin_("/x", 100, sha), 0); /* replacing /x, cancelled before any data */
    xfer = r_uint("xfer");
    CHECK_EQ_INT(end_(xfer), M80_ERR_INTERNAL);
    CHECK(file_is("/x", d, sizeof d));
    CHECK(clean());
    CHECK_EQ_INT(chunk_(xfer, 0, d, 0), M80_ERR_NOT_FOUND); /* gone */

    /* resume probe (after a reconnect without HELLO): an empty chunk at the last acknowledged offset */
    ref_sha256(d, 3000, sha);
    CHECK_EQ_INT(begin_("/probe", 3000, sha), 0);
    xfer = r_uint("xfer");
    CHECK_EQ_INT(chunk_(xfer, 0, d, 0), 0);
    CHECK_EQ_INT(r_uint("next"), 0);
    CHECK_EQ_INT(chunk_(xfer, 0, d, 1200), 0);
    CHECK_EQ_INT(chunk_(xfer, 1200, d, 0), 0); /* still there, continue at 1200 */
    CHECK_EQ_INT(r_uint("next"), 1200);
    CHECK_EQ_INT(chunk_(xfer, 600, d, 0), M80_ERR_BAD_PAYLOAD); /* the host is behind: resume from next */
    CHECK_EQ_INT(r_uint("next"), 1200);
    CHECK_EQ_INT(chunk_(xfer, 3000, d, 0), M80_ERR_BAD_PAYLOAD); /* ahead */
    CHECK_EQ_INT(r_uint("next"), 1200);
    CHECK_EQ_INT(chunk_(xfer + 1000, 1200, d, 0), M80_ERR_NOT_FOUND); /* unknown transfer */
    CHECK(!r_has("next"));
    CHECK_EQ_INT(chunk_(xfer, 1200, d + 1200, 1800), 0);
    CHECK_EQ_INT(end_(xfer), 0);
    CHECK(file_is("/probe", d, 3000));
    CHECK(clean());

    /* the target became a directory meanwhile */
    ref_sha256(d, 10, sha);
    CHECK_EQ_INT(begin_("/later", 10, sha), 0);
    xfer = r_uint("xfer");
    CHECK_EQ_INT(chunk_(xfer, 0, d, 10), 0);
    CHECK_EQ_INT(mkdir_("/later"), 0);
    CHECK_EQ_INT(end_(xfer), M80_ERR_BAD_PAYLOAD);
    CHECK(clean());
    /* the parent was deleted meanwhile */
    CHECK_EQ_INT(mkdir_("/p"), 0);
    CHECK_EQ_INT(begin_("/p/f", 10, sha), 0);
    xfer = r_uint("xfer");
    CHECK_EQ_INT(chunk_(xfer, 0, d, 10), 0);
    CHECK_EQ_INT(delete_("/p", 1), 0);
    CHECK_EQ_INT(end_(xfer), M80_ERR_NOT_FOUND);
    CHECK(clean());
    teardown();
}

static void test_idle_timeout_and_hello(void)
{
    setup(1 << 20);
    uint8_t d[64] = { 1, 2, 3 }, sha[32];
    ref_sha256(d, sizeof d, sha);
    CHECK_EQ_INT(begin_("/a", sizeof d, sha), 0);
    uint64_t xfer = r_uint("xfer");
    CHECK_EQ_INT(chunk_(xfer, 0, d, 10), 0);
    T->now += FILES_IDLE_MS - 1;
    files_core_tick(&T->core, T->now);
    CHECK(T->core.x.active);
    CHECK_EQ_INT(chunk_(xfer, 10, d + 10, 10), 0); /* activity restarts the clock */
    T->now += FILES_IDLE_MS - 1;
    files_core_tick(&T->core, T->now);
    CHECK(T->core.x.active);
    T->now += 1;
    files_core_tick(&T->core, T->now);
    CHECK(clean());
    CHECK_EQ_INT(chunk_(xfer, 20, d + 20, 10), M80_ERR_NOT_FOUND);
    CHECK(fakefs_lookup(&T->fs, "/a") < 0);
    /* any request after expiry may start a new upload (no ERR 3) */
    CHECK_EQ_INT(begin_("/a", sizeof d, sha), 0);
    uint64_t x2 = r_uint("xfer");
    CHECK(x2 != xfer);
    CHECK_EQ_INT(chunk_(x2, 0, d, 30), 0);
    /* HELLO: discarded at once */
    files_core_discard(&T->core);
    CHECK(clean());
    CHECK_EQ_INT(end_(x2), M80_ERR_NOT_FOUND);
    /* time wraps around 2^32 ms */
    T->now = 0xFFFFFF00u;
    CHECK_EQ_INT(begin_("/a", sizeof d, sha), 0);
    T->now += 0x200;
    files_core_tick(&T->core, T->now);
    CHECK(T->core.x.active);
    files_core_discard(&T->core);
    /* boot: an interrupted upload's leftovers are cleared */
    fakefs_put(&T->fs, "/m80tmp/xfer9.part", "junk", 4);
    fakefs_put(&T->fs, "/m80tmp/deep/er/x", "junk", 4);
    files_core_boot(&T->core);
    CHECK(clean());
    teardown();
}

static void test_space(void)
{
    setup(64 * 1024);
    static uint8_t d[64 * 1024];
    fill(d, sizeof d, 5);
    uint8_t sha[32];
    ref_sha256(d, sizeof d, sha);
    CHECK_EQ_INT(begin_("/big", sizeof d + 1, sha), M80_ERR_NO_SPACE);
    CHECK(strstr(r_msg(), "65536 free") != NULL);
    CHECK_EQ_INT(begin_("/big", sizeof d - 511, sha), M80_ERR_NO_SPACE); /* + a cluster for the staging directory */
    CHECK_EQ_INT(begin_("/big", sizeof d - 512, sha), 0);
    files_core_discard(&T->core);
    CHECK(clean());
    CHECK_EQ_INT(upload("/a", d, 40000), 0);
    CHECK_EQ_INT(upload("/b", d, 30000), M80_ERR_NO_SPACE);
    CHECK(clean());
    CHECK_EQ_INT(upload("/b", d, 20000), 0);
    /* the card fills up while an upload runs: ERR 6, discarded */
    CHECK_EQ_INT(delete_("/b", -1), 0);
    ref_sha256(d, 20000, sha);
    CHECK_EQ_INT(begin_("/c", 20000, sha), 0);
    uint64_t xfer = r_uint("xfer");
    fakefs_put(&T->fs, "/hog", d, 15000);
    int code = 0;
    for (size_t off = 0; off < 20000 && !code; off += 3584)
        code = chunk_(xfer, off, d + off, 20000 - off < 3584 ? 20000 - off : 3584);
    CHECK_EQ_INT(code, M80_ERR_NO_SPACE);
    CHECK(clean());
    CHECK(fakefs_lookup(&T->fs, "/c") < 0);
    /* MKDIR on a full card */
    fakefs_put(&T->fs, "/hog", d, 25000);
    CHECK_EQ_INT(mkdir_("/newdir"), M80_ERR_NO_SPACE);
    teardown();
}

static void test_read(void)
{
    setup(1 << 20);
    static uint8_t d[10000];
    fill(d, sizeof d, 9);
    fakefs_put(&T->fs, "/f", d, sizeof d);
    CHECK_EQ_INT(read_("/f", 0, 100), 0);
    size_t n;
    const uint8_t *b = r_bytes("data", &n);
    CHECK(n == 100 && memcmp(b, d, 100) == 0 && !r_bool("eof"));
    CHECK_EQ_INT(read_("/f", 9990, 100), 0);
    b = r_bytes("data", &n);
    CHECK(n == 10 && memcmp(b, d + 9990, 10) == 0 && r_bool("eof"));
    CHECK_EQ_INT(read_("/f", 20000, 100), 0);
    b = r_bytes("data", &n);
    CHECK(n == 0 && r_bool("eof"));
    CHECK_EQ_INT(read_("/f", 0, 0), 0);
    b = r_bytes("data", &n);
    CHECK(n == 0 && !r_bool("eof"));
    /* whole file in replies bounded by the frame */
    size_t sizes[] = { M80_MAX_PAYLOAD, 1000, 247 };
    for (int s = 0; s < 3; s++) {
        T->max_payload = sizes[s];
        size_t off = 0;
        bool eof = false;
        while (!eof) {
            CHECK_EQ_INT(read_("/f", off, 1u << 31), 0);
            CHECK(T->rlen <= sizes[s]);
            b = r_bytes("data", &n);
            CHECK(memcmp(b, d + off, n) == 0);
            off += n;
            eof = r_bool("eof");
            CHECK(n > 0 || eof);
        }
        CHECK_EQ_INT(off, sizeof d);
    }
    T->max_payload = M80_MAX_PAYLOAD;
    CHECK_EQ_INT(T->fs.open_files, 1); /* the READ cache */
    /* replacing or deleting the file drops the cached handle */
    CHECK_EQ_INT(upload("/f", d + 1, 50), 0);
    CHECK_EQ_INT(read_("/f", 0, 100), 0);
    b = r_bytes("data", &n);
    CHECK(n == 50 && memcmp(b, d + 1, 50) == 0 && r_bool("eof"));
    CHECK_EQ_INT(delete_("/f", -1), 0);
    CHECK_EQ_INT(T->fs.open_files, 0);
    CHECK_EQ_INT(read_("/f", 0, 1), M80_ERR_NOT_FOUND);
    /* idle cache is closed by the tick */
    fakefs_put(&T->fs, "/g", d, 10);
    CHECK_EQ_INT(read_("/g", 0, 1), 0);
    T->now += FILES_IDLE_MS;
    files_core_tick(&T->core, T->now);
    CHECK_EQ_INT(T->fs.open_files, 0);
    /* errors */
    fakefs_mkdirs(&T->fs, "/dir");
    CHECK_EQ_INT(read_("/dir", 0, 1), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(read_("/", 0, 1), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(read_("/m80tmp/x", 0, 1), M80_ERR_DENIED);
    teardown();
}

static void test_delete_and_mkdir(void)
{
    setup(4 << 20);
    CHECK_EQ_INT(mkdir_("/a/b/c"), 0); /* parents */
    CHECK(fakefs_lookup(&T->fs, "/a/b/c") > 0);
    CHECK_EQ_INT(mkdir_("/a/b/c"), 0); /* exists: fine */
    CHECK_EQ_INT(mkdir_("/A/B"), 0);
    CHECK_EQ_INT(mkdir_("/"), 0);
    fakefs_put(&T->fs, "/a/f", "x", 1);
    CHECK_EQ_INT(mkdir_("/a/f"), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(mkdir_("/a/f/g"), M80_ERR_BAD_PAYLOAD);
    CHECK(strstr(r_msg(), "/a/f") != NULL);
    CHECK_EQ_INT(mkdir_("/m80tmp"), M80_ERR_DENIED);
    CHECK_EQ_INT(mkdir_("/a//b"), M80_ERR_BAD_PAYLOAD);

    CHECK_EQ_INT(delete_("/", 1), M80_ERR_DENIED);
    CHECK_EQ_INT(delete_("/m80tmp", 1), M80_ERR_DENIED);
    CHECK_EQ_INT(delete_("/nope", -1), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(delete_("/a", -1), M80_ERR_DENIED);
    CHECK_STR(r_msg(), "directory not empty");
    CHECK_EQ_INT(delete_("/a", 0), M80_ERR_DENIED);
    q_begin();
    m80_cbor_kv_text(&qw, "path", "/a");
    m80_cbor_kv_uint(&qw, "recursive", 1);
    CHECK_EQ_INT(q_send(FILES_DELETE), M80_ERR_BAD_PAYLOAD);
    q_begin();
    m80_cbor_kv_text(&qw, "path", "/a/b/c");
    m80_cbor_put_text(&qw, "recursive");
    m80_cbor_put_null(&qw); /* null = absent */
    CHECK_EQ_INT(q_send(FILES_DELETE), 0);
    CHECK_EQ_INT(delete_("/a/f", -1), 0);

    /* a wide and deep tree: 20 levels, files and directories at every level */
    int before = fakefs_nodes(&T->fs);
    char path[512] = "/t";
    for (int depth = 0; depth < 20; depth++) {
        for (int k = 0; k < 4; k++) {
            char f[600];
            snprintf(f, sizeof f, "%s/file%d.bin", path, k);
            CHECK_EQ_INT(fakefs_put(&T->fs, f, "abc", 3), 0);
            snprintf(f, sizeof f, "%s/empty%d", path, k);
            CHECK_EQ_INT(fakefs_mkdirs(&T->fs, f), 0);
        }
        strcat(path, "/sub");
    }
    CHECK(fakefs_nodes(&T->fs) > before + 150);
    CHECK_EQ_INT(delete_("/t", 1), 0);
    CHECK_EQ_INT(fakefs_nodes(&T->fs), before);
    CHECK(!T->fs.dh.used);
    /* deeper than the bounded path buffer: refused, not overflowed */
    static char deep[FILES_TREE_PATH_MAX + 300];
    strcpy(deep, "/z");
    while (strlen(deep) + 100 <= FILES_TREE_PATH_MAX) {
        size_t l = strlen(deep);
        deep[l] = '/';
        memset(deep + l + 1, 'q', 99);
        deep[l + 100] = 0;
    }
    CHECK_EQ_INT(fakefs_mkdirs(&T->fs, deep), 0);
    size_t dl = strlen(deep);
    deep[dl] = '/';
    memset(deep + dl + 1, 'w', 99);
    deep[dl + 100] = 0;
    CHECK(strlen(deep) > FILES_TREE_PATH_MAX);
    CHECK_EQ_INT(fakefs_put(&T->fs, deep, "x", 1), 0); /* the computer that wrote the card had no limit */
    CHECK_EQ_INT(delete_("/z", 1), M80_ERR_INTERNAL);
    CHECK(!T->fs.dh.used);
    teardown();
}

/* ------------------------------------------------------------------------------------------------ LIST */

static int cmp_str(const void *a, const void *b) { return strcmp(*(const char *const *)a, *(const char *const *)b); }

static size_t head(uint64_t v) { return v < 24 ? 1 : v <= 0xFF ? 2 : v <= 0xFFFF ? 3 : v <= 0xFFFFFFFFull ? 5 : 9; }

static void test_list_paging(void)
{
    setup(64 << 20);
    enum { N = 150 };
    static char names[N + 3][300];
    static uint8_t filler[260 * 1000];
    const char *sorted[N + 3];
    unsigned seed = 42;
    int n = 0;
    for (; n < N; n++) {
        int len = 1 + (int)(tt_rand(&seed) % 40);
        if (n % 37 == 0) len = 200 + (int)(tt_rand(&seed) % 54); /* long names */
        int k = 0;
        names[n][k++] = (char)('a' + n % 26);
        while (k < len) {
            unsigned r = tt_rand(&seed) % 40;
            if (r < 26) names[n][k++] = (char)('a' + r);
            else if (r < 36) names[n][k++] = (char)('0' + r - 26);
            else if (r < 38 && k + 2 <= len) { names[n][k++] = (char)0xC3; names[n][k++] = (char)0xA9; } /* é */
            else names[n][k++] = '_';
        }
        names[n][k] = 0;
        char p[300];
        snprintf(p, sizeof p, "/many/%s", names[n]);
        if (fakefs_lookup(&T->fs, p) >= 0) { n--; continue; } /* case-insensitive duplicate */
        T->fs.now = n % 7 == 3 ? 0 : 1794500000u + (unsigned)n * 3600u; /* some entries without a timestamp */
        if (n % 5 == 0) CHECK_EQ_INT(fakefs_mkdirs(&T->fs, p), 0);
        else CHECK_EQ_INT(fakefs_put(&T->fs, p, filler, (size_t)k * 1000), 0);
    }
    for (int i = 0; i < n; i++) sorted[i] = names[i];
    qsort(sorted, (size_t)n, sizeof sorted[0], cmp_str);

    size_t sizes[] = { M80_MAX_PAYLOAD, 1500, 400, 247 };
    for (int s = 0; s < 4; s++) {
        T->max_payload = sizes[s];
        /* names whose entry cannot fit this frame size even alone are never listed */
        const char *expect[N];
        int ne = 0;
        for (int i = 0; i < n; i++) {
            char p[300];
            snprintf(p, sizeof p, "/many/%s", sorted[i]);
            int node = fakefs_lookup(&T->fs, p);
            uint64_t sz = T->fs.n[node].dir ? 0 : T->fs.n[node].size, mt = T->fs.n[node].mtime;
            size_t nl = strlen(sorted[i]);
            if (17 + 16 + head(nl) + nl + head(sz) + (mt ? 6 + head(mt) : 0) <= sizes[s]) expect[ne++] = sorted[i];
        }
        char after[300] = "";
        int got = 0, pages = 0;
        bool more = true;
        while (more) {
            CHECK_EQ_INT(list_("/many", pages ? after : NULL), 0);
            CHECK(T->rlen <= sizes[s]);
            pages++;
            more = r_bool("more");
            m80_cbor_item_t ents, e, v;
            CHECK(m80_cbor_map_get(T->rsp, "entries", &ents));
            int cnt = m80_cbor_count(ents);
            CHECK(cnt <= FILES_LIST_MAX_ENTRIES);
            CHECK(cnt > 0 || !more);
            for (int i = 0; i < cnt; i++) {
                char name[300];
                uint64_t size;
                bool dir;
                CHECK(m80_cbor_array_at(ents, (size_t)i, &e));
                CHECK(m80_cbor_map_get(e, "name", &v) && m80_cbor_get_text_buf(v, name, sizeof name));
                CHECK(m80_cbor_map_get(e, "size", &v) && m80_cbor_get_uint(v, &size));
                CHECK(m80_cbor_map_get(e, "dir", &v) && m80_cbor_get_bool(v, &dir));
                CHECK(got < ne);
                CHECK_STR(name, expect[got]);
                char p[300];
                snprintf(p, sizeof p, "/many/%s", name);
                int node = fakefs_lookup(&T->fs, p);
                CHECK(node > 0 && dir == T->fs.n[node].dir && size == (dir ? 0 : T->fs.n[node].size));
                uint64_t mt = 0;
                bool has_mt = m80_cbor_map_get(e, "mtime", &v);
                CHECK(!has_mt || m80_cbor_get_uint(v, &mt));
                CHECK(has_mt == (T->fs.n[node].mtime != 0) && mt == T->fs.n[node].mtime);
                got++;
                memcpy(after, name, strlen(name) + 1);
            }
            CHECK(pages < 200);
        }
        CHECK_EQ_INT(got, ne);
        if (s == 0) {
            CHECK_EQ_INT(ne, n);
            CHECK(pages >= 3); /* > 100 entries: several pages */
        }
    }
    T->max_payload = M80_MAX_PAYLOAD;
    /* after a name that is not there, after the last one */
    CHECK_EQ_INT(list_("/many", "m"), 0);
    m80_cbor_item_t ents, e, v;
    CHECK(m80_cbor_map_get(T->rsp, "entries", &ents) && m80_cbor_array_at(ents, 0, &e));
    char first[300];
    CHECK(m80_cbor_map_get(e, "name", &v) && m80_cbor_get_text_buf(v, first, sizeof first));
    CHECK(strcmp(first, "m") > 0);
    CHECK_EQ_INT(list_("/many", sorted[n - 1]), 0);
    CHECK(m80_cbor_map_get(T->rsp, "entries", &ents) && m80_cbor_count(ents) == 0 && !r_bool("more"));
    /* errors */
    CHECK_EQ_INT(list_("/nope", NULL), M80_ERR_NOT_FOUND);
    fakefs_put(&T->fs, "/file", "x", 1);
    CHECK_EQ_INT(list_("/file", NULL), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(list_("/m80tmp", NULL), M80_ERR_DENIED);
    q_begin();
    m80_cbor_kv_text(&qw, "path", "/");
    m80_cbor_kv_uint(&qw, "after", 3);
    CHECK_EQ_INT(q_send(FILES_LIST), M80_ERR_BAD_PAYLOAD);
    teardown();
}

static void test_list_hides_staging(void)
{
    setup(1 << 20);
    T->fs.now = 0; /* no timestamp: no "mtime" */
    fakefs_put(&T->fs, "/a", "1", 1);
    fakefs_mkdirs(&T->fs, "/m80tmp");
    T->fs.now = 0x6A000000;
    fakefs_put(&T->fs, "/z", "1", 1);
    CHECK_EQ_INT(list_("/", NULL), 0);
    m80_cbor_item_t ents, e, v;
    CHECK(m80_cbor_map_get(T->rsp, "entries", &ents));
    CHECK_EQ_INT(m80_cbor_count(ents), 2);
    char name[16];
    CHECK(m80_cbor_array_at(ents, 1, &e) && m80_cbor_map_get(e, "name", &v) && m80_cbor_get_text_buf(v, name, 16));
    CHECK_STR(name, "z");
    /* exactly canonical CBOR: {"more": false, "entries": [{"dir": false, "name": "a", "size": 1}, ...]} */
    CHECK_EQ_INT(T->rbuf[0], 0xA2);
    CHECK(memcmp(T->rbuf + 1, "\x64more\xf4\x67" "entries\x82\xa3\x63" "dir\xf4\x64name\x61" "a\x64size\x01", 34) == 0);
    CHECK(memcmp(T->rbuf + 35, "\xa4\x63" "dir\xf4\x64name\x61" "z\x64size\x01\x65mtime\x1a\x6a\x00\x00\x00", 30) == 0);
    CHECK_EQ_INT(T->rlen, 65);
    CHECK_EQ_INT(stat_("/a"), 0);
    CHECK_EQ_INT(r_uint("mtime"), 0); /* STAT always carries mtime */
    /* a subdirectory named like the staging area is listed */
    fakefs_mkdirs(&T->fs, "/d/m80tmp");
    CHECK_EQ_INT(list_("/d", NULL), 0);
    CHECK(m80_cbor_map_get(T->rsp, "entries", &ents) && m80_cbor_count(ents) == 1);
    teardown();
}

/* ------------------------------------------------------------------------------------------------ rename */

static int rename_(const char *from, const char *to)
{
    q_begin();
    if (from) m80_cbor_kv_text(&qw, "from", from);
    if (to) m80_cbor_kv_text(&qw, "to", to);
    return q_send(FILES_RENAME);
}

/* The stored path of what a path names (names exactly as on the card), or "" if nothing is there. */
static const char *stored(const char *path)
{
    static char p[FILES_TREE_PATH_MAX + 1];
    if (fakefs_path(&T->fs, fakefs_lookup(&T->fs, path), p, sizeof p) < 0) p[0] = 0;
    return p;
}

/* A card as the fixtures write one: a path ending in '/' is a directory, anything else an empty file. */
static void make_card(const char *const *paths, size_t n)
{
    for (size_t i = 0; i < n; i++) {
        char p[FILES_PATH_MAX + 2];
        size_t l = strlen(paths[i]);
        memcpy(p, paths[i], l + 1);
        if (l > 1 && p[l - 1] == '/') {
            p[l - 1] = 0;
            if (fakefs_mkdirs(&T->fs, p)) fatal("make_card: mkdirs");
        } else if (fakefs_put(&T->fs, p, "", 0)) {
            fatal("make_card: put");
        }
    }
}

/* Every entry on the card as the fixtures list them (directories with a trailing '/'), with its timestamp. */
#define TREE_MAX 64
typedef struct {
    int n;
    char p[TREE_MAX][FILES_PATH_MAX + 2];
    uint64_t mtime[TREE_MAX];
} tree_t;

static void tree_get(tree_t *t)
{
    t->n = 0;
    for (int i = 1; i < FAKE_NODES; i++) {
        if (!T->fs.n[i].used) continue;
        if (t->n == TREE_MAX) fatal("tree_get: too many entries");
        int len = fakefs_path(&T->fs, i, t->p[t->n], FILES_PATH_MAX + 1);
        if (len < 0) fatal("tree_get: no path (a cycle?)");
        if (T->fs.n[i].dir) memcpy(t->p[t->n] + len, "/", 2);
        t->mtime[t->n++] = T->fs.n[i].mtime;
    }
}

/* The card holds exactly these paths (names compared exactly, case included). */
static bool tree_is(const tree_t *t, const char *const *want, size_t n)
{
    if ((size_t)t->n != n) {
        fprintf(stderr, "  %d entries on the card, %zu expected\n", t->n, n);
        return false;
    }
    for (size_t i = 0; i < n; i++) {
        bool found = false;
        for (int j = 0; j < t->n && !found; j++) found = strcmp(t->p[j], want[i]) == 0;
        if (!found) {
            fprintf(stderr, "  not on the card: %s\n", want[i]);
            return false;
        }
    }
    return true;
}

static void rename_case(const files_rename_case_t *k)
{
    static tree_t after;
    setup(1 << 20);
    make_card(FILES_RENAME_BEFORE, FILES_RENAME_BEFORE_COUNT);
    const uint64_t t0 = T->fs.now;
    T->fs.now += 3600; /* anything re-stamped would show */
    int code = rename_(k->from, k->to);
    if (k->ok) {
        CHECK_EQ_INT(code, 0);
        CHECK(T->rlen == 1 && T->rbuf[0] == 0xA0); /* {} */
    } else {
        CHECK_EQ_INT(code, k->code);
        if (k->msg) CHECK_STR(r_msg(), k->msg);
        else CHECK(strncmp(r_msg(), k->msg_prefix, strlen(k->msg_prefix)) == 0 && strlen(r_msg()) > strlen(k->msg_prefix));
    }
    tree_get(&after);
    CHECK(tree_is(&after, k->after, k->after_n));
    for (int i = 0; i < after.n; i++) CHECK_EQ_INT(after.mtime[i], t0); /* the timestamp travels with the entry */
    CHECK(T->fs.open_files == 0 && !T->fs.dh.used && !T->core.x.active);
    teardown();
}

/* docs/contracts/gaps1/fixtures/files_rename_cases.json, case by case, each on a fresh card. */
static void test_rename_case_table(void)
{
    CHECK_EQ_INT(FILES_RENAME_CASE_COUNT, 18);
    for (int i = 0; i < FILES_RENAME_CASE_COUNT; i++) {
        int before = tt_failures;
        rename_case(&FILES_RENAME_CASES[i]);
        if (tt_failures != before) fprintf(stderr, "  ^ in rename case \"%s\"\n", FILES_RENAME_CASES[i].name);
    }
}

/* The golden frames of RENAME (docs/contracts/gaps1/fixtures/vectors.json): the core's replies, byte for byte. */
static void test_rename_golden_vectors(void)
{
    const golden_vec_t *req = golden_find("gaps1_files_rename_req"), *rsp = golden_find("gaps1_files_rename_rsp");
    CHECK(req && rsp);
    CHECK(req->chan == M80_CH_FILES && req->kind == M80_KIND_REQ && req->method == FILES_RENAME);
    CHECK(rsp->chan == M80_CH_FILES && rsp->kind == M80_KIND_RSP && rsp->method == FILES_RENAME && rsp->seq == req->seq);
    setup(1 << 20);
    make_card(FILES_RENAME_BEFORE, FILES_RENAME_BEFORE_COUNT);
    CHECK_EQ_INT(call_raw(req->method, req->payload, req->payload_len), 0); /* /pictures/desk.jpg -> /wallpapers/ */
    CHECK_MEM(T->rbuf, T->rlen, rsp->payload, rsp->payload_len);
    CHECK_STR(stored("/wallpapers/desk.jpg"), "/wallpapers/desk.jpg");
    CHECK(fakefs_lookup(&T->fs, "/pictures/desk.jpg") < 0);
    teardown();

    static const struct { const char *vec, *from, *to; } errs[] = {
        { "gaps1_files_rename_not_found_err", "/nope.txt", "/yes.txt" },
        { "gaps1_files_rename_exists_err", "/notes.txt", "/pictures/desk.jpg" },
        { "gaps1_files_rename_no_parent_err", "/notes.txt", "/archive/notes.txt" },
        { "gaps1_files_rename_inside_err", "/pictures", "/pictures/old/pictures" },
        { "gaps1_files_rename_root_err", "/", "/x" },
        { "gaps1_files_rename_reserved_err", "/m80tmp", "/x" },
    };
    setup(1 << 20);
    make_card(FILES_RENAME_BEFORE, FILES_RENAME_BEFORE_COUNT);
    for (size_t i = 0; i < sizeof errs / sizeof errs[0]; i++) {
        const golden_vec_t *v = golden_find(errs[i].vec);
        CHECK(v && v->chan == M80_CH_FILES && v->kind == M80_KIND_ERR && v->method == FILES_RENAME);
        CHECK(rename_(errs[i].from, errs[i].to) != 0);
        CHECK_MEM(T->rbuf, T->rlen, v->payload, v->payload_len);
    }
    /* what a firmware before RENAME answered (as it answers any method it does not know) */
    const golden_vec_t *old = golden_find("gaps1_files_rename_old_err");
    CHECK(old && old->kind == M80_KIND_ERR && old->method == FILES_RENAME);
    q_begin();
    CHECK_EQ_INT(q_send(FILES_RENAME + 1), M80_ERR_UNKNOWN_METHOD);
    CHECK_MEM(T->rbuf, T->rlen, old->payload, old->payload_len);
    teardown();
}

/* Checks 1-8 in the contract's order: each request below fails several of them; the first one is answered. */
static void test_rename_check_order(void)
{
    setup(1 << 20);
    fakefs_put(&T->fs, "/d/a.txt", "hello", 5);
    fakefs_put(&T->fs, "/f.txt", "", 0);
    /* 1. both are text, `from` first (before any path rule) */
    q_begin();
    CHECK_EQ_INT(q_send(FILES_RENAME), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "from: text required");
    CHECK_EQ_INT(rename_(NULL, "/x"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "from: text required");
    CHECK_EQ_INT(rename_("/d/a.txt", NULL), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "to: text required");
    q_begin();
    m80_cbor_kv_uint(&qw, "from", 1);
    m80_cbor_kv_text(&qw, "to", "/x");
    CHECK_EQ_INT(q_send(FILES_RENAME), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "from: text required");
    q_begin();
    m80_cbor_kv_text(&qw, "from", "rel");
    m80_cbor_kv_bytes(&qw, "to", (const uint8_t *)"/x", 2);
    CHECK_EQ_INT(q_send(FILES_RENAME), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "to: text required");
    q_begin();
    m80_cbor_put_text(&qw, "from");
    m80_cbor_put_null(&qw);
    m80_cbor_kv_text(&qw, "to", "/x");
    CHECK_EQ_INT(q_send(FILES_RENAME), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "from: text required");
    /* 2. the path rules, `from` first, the key leading the rule's own text; the staging directory is ERR 5 */
    CHECK_EQ_INT(rename_("rel", "/a?b"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "from: path must start with '/'");
    CHECK_EQ_INT(rename_("/d/a.txt", "/a?b"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "to: path contains a character FAT does not allow (\\ * : < > | \" ?)");
    CHECK_EQ_INT(rename_("/a/../b", "/x"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "from: path must not contain '..'");
    CHECK_EQ_INT(rename_("/d/a.txt", "/x."), M80_ERR_BAD_PAYLOAD);
    CHECK(strncmp(r_msg(), "to: path component ends with", 28) == 0);
    CHECK_EQ_INT(rename_("/m80tmp/xfer1.part", "rel"), M80_ERR_DENIED); /* from's rules, reserved included, first */
    CHECK_STR(r_msg(), "reserved path");
    CHECK_EQ_INT(rename_("rel", "/m80tmp"), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(rename_("/d/a.txt", "/M80TMP"), M80_ERR_DENIED);
    CHECK_EQ_INT(rename_("/d/a.txt", "/m80tmp/a.txt"), M80_ERR_DENIED);
    CHECK_EQ_INT(rename_("/", "/m80tmp"), M80_ERR_DENIED);
    CHECK_STR(r_msg(), "reserved path");
    /* 3. the root, before whether anything exists */
    CHECK_EQ_INT(rename_("/", "/d"), M80_ERR_DENIED);
    CHECK_STR(r_msg(), "cannot rename the root");
    CHECK_EQ_INT(rename_("/nope", "/"), M80_ERR_DENIED);
    CHECK_STR(r_msg(), "cannot rename the root");
    /* 4. inside, by name (case-insensitively), before whether `from` exists; also under a file */
    CHECK_EQ_INT(rename_("/nope", "/NOPE/x"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "to: inside from");
    CHECK_EQ_INT(rename_("/d/a.txt", "/d/A.TXT/x"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "to: inside from");
    CHECK_EQ_INT(rename_("/d", "/D/e/f/g"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "to: inside from");
    /* 5. `from` exists, before anything about `to` */
    CHECK_EQ_INT(rename_("/nope", "/missing/x"), M80_ERR_NOT_FOUND);
    CHECK_STR(r_msg(), "not found");
    CHECK_EQ_INT(rename_("/nope", "/d/a.txt"), M80_ERR_NOT_FOUND);
    CHECK_STR(r_msg(), "not found");
    CHECK_EQ_INT(rename_("/f.txt/a", "/x"), M80_ERR_NOT_FOUND); /* through a file */
    /* 7. `to`'s parent, before whether `to` exists */
    CHECK_EQ_INT(rename_("/d/a.txt", "/f.txt/x"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "to: parent is not a directory");
    CHECK_EQ_INT(rename_("/d/a.txt", "/f.txt/x/y"), M80_ERR_NOT_FOUND); /* as WRITE_BEGIN answers it */
    CHECK_STR(r_msg(), "parent directory does not exist");
    CHECK_EQ_INT(rename_("/d/a.txt", "/no/x"), M80_ERR_NOT_FOUND);
    CHECK_STR(r_msg(), "parent directory does not exist");
    /* 8. nothing at `to`, as FAT compares names; a directory counts */
    CHECK_EQ_INT(rename_("/d/a.txt", "/F.TXT"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "to: already exists");
    CHECK_EQ_INT(rename_("/f.txt", "/D"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "to: already exists");
    CHECK_EQ_INT(rename_("/d", "/f.txt"), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "to: already exists");
    CHECK_EQ_INT(rename_("/d/a.txt", "/d"), M80_ERR_BAD_PAYLOAD); /* its own parent */
    CHECK_STR(r_msg(), "to: already exists");
    /* no card, and a payload that is not a map, as for every files method (the card first) */
    const uint8_t arr[] = { 0x81, 0x01 };
    T->fs.mounted = false;
    CHECK_EQ_INT(rename_("/d/a.txt", "/b"), M80_ERR_NOT_FOUND);
    CHECK_STR(r_msg(), "no SD card");
    CHECK_EQ_INT(call_raw(FILES_RENAME, arr, sizeof arr), M80_ERR_NOT_FOUND);
    T->fs.mounted = true;
    CHECK_EQ_INT(call_raw(FILES_RENAME, NULL, 0), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r_msg(), "payload must be a map");
    CHECK_EQ_INT(call_raw(FILES_RENAME, arr, sizeof arr), M80_ERR_BAD_PAYLOAD);
    /* none of that touched the card */
    CHECK_EQ_INT(T->fs.calls[FAKE_OP_RENAME], 0);
    CHECK_EQ_INT(fakefs_nodes(&T->fs), 3);
    CHECK(file_is("/d/a.txt", "hello", 5) && file_is("/f.txt", "", 0));
    CHECK(clean());
    teardown();
}

static void test_rename_moves_and_keeps(void)
{
    setup(4 << 20);
    static uint8_t d[20000];
    fill(d, sizeof d, 11);
    fakefs_put(&T->fs, "/pictures/desk.jpg", d, sizeof d);
    fakefs_put(&T->fs, "/pictures/sub/deep.txt", "deep", 4);
    fakefs_mkdirs(&T->fs, "/wallpapers");
    const uint64_t t0 = T->fs.now;
    T->fs.now += 86400;
    /* a file into another directory, under a new name: the same bytes and timestamp, the name exactly as sent */
    CHECK_EQ_INT(rename_("/pictures/desk.jpg", "/WALLPAPERS/Desk 2.jpg"), 0);
    CHECK(file_is("/wallpapers/Desk 2.jpg", d, sizeof d));
    CHECK_STR(stored("/wallpapers/desk 2.jpg"), "/wallpapers/Desk 2.jpg");
    CHECK_EQ_INT(stat_("/pictures/desk.jpg"), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(stat_("/wallpapers/Desk 2.jpg"), 0);
    CHECK(r_uint("mtime") == t0 && r_uint("size") == sizeof d && !r_bool("dir"));
    /* a directory with everything in it */
    CHECK_EQ_INT(rename_("/pictures", "/wallpapers/pictures"), 0);
    CHECK(file_is("/wallpapers/pictures/sub/deep.txt", "deep", 4));
    CHECK_EQ_INT(stat_("/pictures"), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(stat_("/wallpapers/pictures"), 0);
    CHECK(r_bool("dir") && r_uint("mtime") == t0);
    CHECK_EQ_INT(list_("/wallpapers", NULL), 0);
    m80_cbor_item_t ents, e, v;
    char name[64];
    CHECK(m80_cbor_map_get(T->rsp, "entries", &ents) && m80_cbor_count(ents) == 2);
    CHECK(m80_cbor_array_at(ents, 0, &e) && m80_cbor_map_get(e, "name", &v) && m80_cbor_get_text_buf(v, name, sizeof name));
    CHECK_STR(name, "Desk 2.jpg");
    CHECK(m80_cbor_array_at(ents, 1, &e) && m80_cbor_map_get(e, "name", &v) && m80_cbor_get_text_buf(v, name, sizeof name));
    CHECK_STR(name, "pictures");
    CHECK_EQ_INT(list_("/", NULL), 0);
    CHECK(m80_cbor_map_get(T->rsp, "entries", &ents) && m80_cbor_count(ents) == 1);
    /* up into the root; a name that merely starts with `from`'s is not inside it */
    CHECK_EQ_INT(rename_("/wallpapers/pictures/sub", "/sub"), 0);
    CHECK_EQ_INT(rename_("/sub", "/sub2"), 0);
    CHECK_EQ_INT(rename_("/sub2", "/sub"), 0);
    CHECK_EQ_INT(rename_("/sub", "/sub-x"), 0);
    CHECK(file_is("/sub-x/deep.txt", "deep", 4));
    CHECK_EQ_INT(fakefs_nodes(&T->fs), 5); /* wallpapers, Desk 2.jpg, pictures, sub-x, deep.txt */
    CHECK(clean());
    teardown();
}

static void test_rename_case_only(void)
{
    setup(1 << 20);
    fakefs_put(&T->fs, "/pictures/Lamp.png", "L", 1);
    /* exactly the same path: answered {}, the card is not touched */
    CHECK_EQ_INT(rename_("/pictures/Lamp.png", "/pictures/Lamp.png"), 0);
    CHECK_EQ_INT(T->fs.calls[FAKE_OP_RENAME], 0);
    /* a change of case only: the entry takes `to`'s name; a parent spelled otherwise keeps its own */
    CHECK_EQ_INT(rename_("/pictures/Lamp.png", "/PICTURES/lamp.png"), 0);
    CHECK_STR(stored("/pictures/lamp.png"), "/pictures/lamp.png");
    CHECK(file_is("/pictures/lamp.png", "L", 1));
    CHECK_EQ_INT(rename_("/pictures", "/Pictures"), 0);
    CHECK_STR(stored("/pictures/lamp.png"), "/Pictures/lamp.png");
    /* beyond ASCII, as FatFs compares long names (ff_wtoupper): Latin-1, Greek, Cyrillic */
    fakefs_put(&T->fs, "/\xc3\x84pfel.txt", "a", 1);                                   /* Äpfel.txt */
    CHECK_EQ_INT(rename_("/\xc3\x84pfel.txt", "/\xc3\xa4PFEL.TXT"), 0);                  /* -> äPFEL.TXT */
    CHECK_STR(stored("/\xc3\xa4pfel.txt"), "/\xc3\xa4PFEL.TXT");
    fakefs_mkdirs(&T->fs, "/\xce\xb1\xce\xb2\xce\xb3");                                   /* αβγ */
    CHECK_EQ_INT(rename_("/\xce\xb1\xce\xb2\xce\xb3", "/\xce\x91\xce\x92\xce\x93"), 0); /* -> ΑΒΓ */
    CHECK_STR(stored("/\xce\xb1\xce\xb2\xce\xb3"), "/\xce\x91\xce\x92\xce\x93");
    fakefs_put(&T->fs, "/x/\xc3\x96lfass", "o", 1);                                       /* Ölfass */
    CHECK_EQ_INT(rename_("/Pictures/lamp.png", "/x/\xc3\xb6LFASS"), M80_ERR_BAD_PAYLOAD);  /* ölFASS: taken */
    CHECK_STR(r_msg(), "to: already exists");
    fakefs_mkdirs(&T->fs, "/\xd1\x84\xd0\xb0\xd0\xb9\xd0\xbb");                           /* файл */
    CHECK_EQ_INT(rename_("/\xd1\x84\xd0\xb0\xd0\xb9\xd0\xbb", "/\xd0\xa4\xd0\x90\xd0\x99\xd0\x9b/x"),
                 M80_ERR_BAD_PAYLOAD);                                                    /* -> ФАЙЛ/x */
    CHECK_STR(r_msg(), "to: inside from");
    /* a code point beyond the BMP compares exactly (FatFs compares its surrogates as they are) */
    fakefs_put(&T->fs, "/a\xf0\x9f\x98\x80", "e", 1);                                     /* a😀 */
    CHECK_EQ_INT(rename_("/a\xf0\x9f\x98\x80", "/A\xf0\x9f\x98\x80"), 0);
    CHECK_STR(stored("/a\xf0\x9f\x98\x80"), "/A\xf0\x9f\x98\x80");
    CHECK_EQ_INT(rename_("/A\xf0\x9f\x98\x80", "/A\xf0\x9f\x98\x81"), 0);                /* another one: a move */
    CHECK(fakefs_lookup(&T->fs, "/a\xf0\x9f\x98\x80") < 0);
    CHECK_EQ_INT(fakefs_nodes(&T->fs), 8);
    CHECK(clean());
    teardown();
}

/* the rest of an upload, from off */
static int send_rest(uint64_t xfer, uint64_t chunk, const uint8_t *d, size_t n, size_t off)
{
    while (off < n) {
        size_t k = n - off < chunk ? n - off : (size_t)chunk;
        int code = chunk_(xfer, off, d + off, k);
        if (code) return code;
        off = (size_t)r_uint("next");
    }
    return 0;
}

static void test_rename_beside_reads_and_uploads(void)
{
    setup(4 << 20);
    static uint8_t d[9000];
    fill(d, sizeof d, 5);
    size_t n;
    const uint8_t *b;
    /* the READ cache holds a file that moves: its old path is gone, the new one reads the same bytes */
    fakefs_put(&T->fs, "/r.bin", d, 3000);
    CHECK_EQ_INT(read_("/r.bin", 0, 100), 0);
    CHECK(T->core.rd.f != NULL);
    CHECK_EQ_INT(rename_("/r.bin", "/s.bin"), 0);
    CHECK_EQ_INT(read_("/r.bin", 100, 100), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(read_("/s.bin", 100, 100), 0);
    b = r_bytes("data", &n);
    CHECK(n == 100 && memcmp(b, d + 100, 100) == 0);
    /* ... or sits in a directory that moves */
    fakefs_put(&T->fs, "/dir/c.bin", d, 500);
    CHECK_EQ_INT(read_("/dir/c.bin", 0, 10), 0);
    CHECK_EQ_INT(rename_("/dir", "/dir2"), 0);
    CHECK_EQ_INT(read_("/dir/c.bin", 10, 10), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(read_("/dir2/c.bin", 10, 10), 0);
    b = r_bytes("data", &n);
    CHECK(n == 10 && memcmp(b, d + 10, 10) == 0);
    /* an upload in progress is neither waited for nor cancelled (never ERR 3) */
    uint8_t sha[32];
    ref_sha256(d, sizeof d, sha);
    fakefs_mkdirs(&T->fs, "/up");
    CHECK_EQ_INT(begin_("/up/new.bin", sizeof d, sha), 0);
    uint64_t x = r_uint("xfer"), ch = r_uint("chunk");
    CHECK_EQ_INT(chunk_(x, 0, d, (size_t)ch), 0);
    CHECK_EQ_INT(rename_("/s.bin", "/up/s.bin"), 0);
    CHECK(T->core.x.active && T->core.x.written == ch);
    CHECK_EQ_INT(send_rest(x, ch, d, sizeof d, (size_t)ch), 0);
    CHECK_EQ_INT(end_(x), 0);
    CHECK(file_is("/up/new.bin", d, sizeof d) && file_is("/up/s.bin", d, 3000));
    /* the upload's target directory moves away: WRITE_END fails as for a vanished parent, nothing is left behind */
    CHECK_EQ_INT(begin_("/up/again.bin", sizeof d, sha), 0);
    x = r_uint("xfer");
    CHECK_EQ_INT(rename_("/up", "/moved"), 0);
    CHECK(T->core.x.active);
    CHECK_EQ_INT(send_rest(x, ch, d, sizeof d, 0), 0);
    CHECK_EQ_INT(end_(x), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(stat_("/up"), M80_ERR_NOT_FOUND);
    CHECK(file_is("/moved/new.bin", d, sizeof d) && fakefs_lookup(&T->fs, "/moved/again.bin") < 0);
    CHECK(clean());
    /* the staging directory stays out of reach while an upload uses it */
    CHECK_EQ_INT(begin_("/z.bin", sizeof d, sha), 0);
    CHECK(fakefs_lookup(&T->fs, FILES_STAGING) > 0);
    CHECK_EQ_INT(rename_("/m80tmp", "/t"), M80_ERR_DENIED);
    CHECK_EQ_INT(rename_("/moved/new.bin", "/M80TMP/new.bin"), M80_ERR_DENIED);
    files_core_discard(&T->core);
    CHECK(clean());
    teardown();
}

/* Step 9: the filesystem's answer as the protocol's error. */
static int g_rename_result;
static int stub_rename(void *ctx, const char *from, const char *to)
{
    (void)ctx;
    (void)from;
    (void)to;
    return g_rename_result;
}

static void test_rename_filesystem_errors(void)
{
    static const struct { int fs_err, code; const char *msg; } map[] = {
        { FILES_E_LOOP, M80_ERR_BAD_PAYLOAD, "to: inside from" }, /* through a short-name alias (FatFs backend) */
        { FILES_E_EXIST, M80_ERR_BAD_PAYLOAD, "to: already exists" },
        { FILES_E_INVAL, M80_ERR_BAD_PAYLOAD, "to: rejected by the filesystem" },
        { FILES_E_NOSPC, M80_ERR_NO_SPACE, "no space left on the SD card" }, /* no entry left in the directory */
        { FILES_E_DENIED, M80_ERR_DENIED, "denied by the filesystem" },
        { FILES_E_NOENT, M80_ERR_NOT_FOUND, "not found" },
        { FILES_E_NOMEDIA, M80_ERR_NOT_FOUND, "no SD card" },
        { FILES_E_IO, M80_ERR_INTERNAL, "SD card I/O error (-4)" },
    };
    setup(1 << 20);
    fakefs_put(&T->fs, "/a.txt", "a", 1);
    fakefs_mkdirs(&T->fs, "/d");
    files_fs_t ops = T->fs.ops;
    ops.rename = stub_rename;
    files_env_t env = { &ops, &T->hash, T->io, sizeof T->io, 1 };
    files_core_init(&T->core, &env);
    for (size_t i = 0; i < sizeof map / sizeof map[0]; i++) {
        g_rename_result = map[i].fs_err;
        CHECK_EQ_INT(rename_("/a.txt", "/d/a.txt"), map[i].code);
        CHECK_STR(r_msg(), map[i].msg);
    }
    teardown();
    /* injected faults: a failing lookup or rename is an error and changes nothing */
    setup(1 << 20);
    fakefs_put(&T->fs, "/a.txt", "a", 1);
    fakefs_mkdirs(&T->fs, "/d");
    T->fs.fail_one_in = 1;
    T->fs.fail_mask = 1u << FAKE_OP_STAT;
    CHECK_EQ_INT(rename_("/a.txt", "/d/a.txt"), M80_ERR_INTERNAL);
    CHECK_STR(r_msg(), "SD card I/O error (-4)");
    T->fs.fail_mask = 1u << FAKE_OP_RENAME;
    CHECK_EQ_INT(rename_("/a.txt", "/d/a.txt"), M80_ERR_INTERNAL);
    CHECK_EQ_INT(rename_("/a.txt", "/A.TXT"), M80_ERR_INTERNAL);
    T->fs.fail_mask = 0;
    CHECK(file_is("/a.txt", "a", 1) && fakefs_lookup(&T->fs, "/d/a.txt") < 0 && fakefs_nodes(&T->fs) == 2);
    CHECK_STR(stored("/a.txt"), "/a.txt");
    teardown();
}

/* ------------------------------------------------------------------------------------------------ rename fuzz */

/* Random RENAMEs among MKDIRs, small files, DELETEs and READs, each checked against an independent statement of the
 * contract's checks (ASCII names, so case-insensitive means lower-cased). RENAME never adds or loses an entry, never
 * makes a cycle, changes nothing when it refuses, and a moved entry keeps its node (data, size, timestamp) under
 * exactly `to`'s last name. With faults injected: the same invariants, and an answer that is the contract's or ERR 7. */
static void fr_path(unsigned *seed, char *out)
{
    static const char *const names[] = { "a", "B", "ab", "c" };
    static const char *const odd[] = { "/", "/m80tmp", "/M80TMP/a", "a", "/a/", "/a?", "/a/../b", "/ab." };
    if (tt_rand(seed) % 100 < 8) {
        strcpy(out, odd[tt_rand(seed) % (sizeof odd / sizeof odd[0])]);
        return;
    }
    int depth = 1 + (int)(tt_rand(seed) % 3);
    size_t len = 0;
    for (int i = 0; i < depth; i++) {
        const char *nm = names[tt_rand(seed) % (sizeof names / sizeof names[0])];
        out[len++] = '/';
        for (const char *s = nm; *s; s++) {
            char ch = *s;
            if (tt_rand(seed) % 4 == 0) ch = (char)(ch >= 'a' ? ch - 32 : ch + 32); /* another case */
            out[len++] = ch;
        }
    }
    out[len] = 0;
}

static void lower_ascii(const char *s, char *out)
{
    size_t i = 0;
    for (; s[i]; i++) out[i] = (char)(s[i] >= 'A' && s[i] <= 'Z' ? s[i] + 32 : s[i]);
    out[i] = 0;
}

/* The contract's answer to RENAME from -> to on the card as it is: the ERR code, or 0 (*moves: the card changes). */
static int fr_expect(const char *from, const char *to, bool *moves)
{
    *moves = false;
    if (files_path_check(from, strlen(from)) != FILES_PATH_OK) return M80_ERR_BAD_PAYLOAD;
    if (files_path_is_reserved(from)) return M80_ERR_DENIED;
    if (files_path_check(to, strlen(to)) != FILES_PATH_OK) return M80_ERR_BAD_PAYLOAD;
    if (files_path_is_reserved(to)) return M80_ERR_DENIED;
    if (strcmp(from, "/") == 0 || strcmp(to, "/") == 0) return M80_ERR_DENIED;
    char lf[FILES_PATH_MAX + 1], lt[FILES_PATH_MAX + 1];
    lower_ascii(from, lf);
    lower_ascii(to, lt);
    size_t n = strlen(lf);
    if (strncmp(lt, lf, n) == 0 && lt[n] == '/') return M80_ERR_BAD_PAYLOAD;
    if (fakefs_lookup(&T->fs, from) < 0) return M80_ERR_NOT_FOUND;
    if (strcmp(lf, lt) == 0) {
        *moves = strcmp(from, to) != 0;
        return 0;
    }
    char parent[FILES_PATH_MAX + 1];
    strcpy(parent, to);
    *strrchr(parent, '/') = 0;
    if (parent[0]) {
        int p = fakefs_lookup(&T->fs, parent);
        if (p < 0) return M80_ERR_NOT_FOUND;
        if (!T->fs.n[p].dir) return M80_ERR_BAD_PAYLOAD;
    }
    if (fakefs_lookup(&T->fs, to) >= 0) return M80_ERR_BAD_PAYLOAD;
    *moves = true;
    return 0;
}

/* FNV-1a over every node but `skip` (-1: all): its slot, place, kind, name, size and timestamp. */
static uint64_t fr_hash(int skip)
{
    uint64_t h = 0xcbf29ce484222325ull;
#define FR_MIX(v) (h = (h ^ (uint64_t)(v)) * 0x100000001b3ull)
    for (int i = 0; i < FAKE_NODES; i++) {
        const fake_node_t *x = &T->fs.n[i];
        if (!x->used || i == skip) continue;
        FR_MIX(i);
        FR_MIX(x->parent);
        FR_MIX(x->dir);
        FR_MIX(x->size);
        FR_MIX(x->mtime);
        for (const char *s = x->name; *s; s++) FR_MIX((uint8_t)*s);
    }
#undef FR_MIX
    return h;
}

static void fuzz_rename_run(unsigned seed, int steps, bool faults)
{
    setup(1 << 20);
    fakefs_mkdirs(&T->fs, "/a/B");
    fakefs_put(&T->fs, "/c", "c", 1);
    fakefs_put(&T->fs, "/a/ab", "ab", 2);
    if (faults) {
        T->fs.rng = seed;
        T->fs.fail_one_in = 10;
        T->fs.fail_mask = ~0u;
    }
    static char from[FILES_PATH_MAX + 1], to[FILES_PATH_MAX + 1], p[FILES_TREE_PATH_MAX + 1];
    int moved = 0, same = 0, restarts = 0, refused[8] = { 0 };
    for (int step = 0; step < steps; step++) {
        unsigned r = tt_rand(&seed) % 100;
        if (r < 70) { /* RENAME */
            fr_path(&seed, from);
            if (tt_rand(&seed) % 5 == 0) { /* a `to` near `from`: inside it, or itself in another case */
                strcpy(to, from);
                if (tt_rand(&seed) % 2) {
                    if (strlen(to) < 200) strcat(to, tt_rand(&seed) % 2 ? "/x" : "/c");
                } else {
                    for (char *s = to; *s; s++)
                        if (tt_rand(&seed) % 3 == 0 && *s >= 'a' && *s <= 'z') *s = (char)(*s - 32);
                }
            } else {
                fr_path(&seed, to);
            }
            bool moves = false;
            int want = fr_expect(from, to, &moves);
            int node = files_path_check(from, strlen(from)) == FILES_PATH_OK ? fakefs_lookup(&T->fs, from) : -1;
            uint64_t size = node > 0 ? T->fs.n[node].size : 0, mtime = node > 0 ? T->fs.n[node].mtime : 0;
            uint64_t all = fr_hash(-1), rest = fr_hash(node > 0 ? node : -1);
            int nodes = fakefs_nodes(&T->fs);
            int code = rename_(from, to);
            if (code != want && (!faults || code != M80_ERR_INTERNAL))
                fprintf(stderr, "  step %d: RENAME %s -> %s: %d (%s), want %d\n", step, from, to, code, r_msg(), want);
            if (faults) CHECK(code == want || code == M80_ERR_INTERNAL);
            else CHECK_EQ_INT(code, want);
            CHECK_EQ_INT(fakefs_nodes(&T->fs), nodes);
            if (code) {
                CHECK(fr_hash(-1) == all); /* refused: nothing changed */
                if (code < 8) refused[code]++;
            } else if (moves) { /* the same node, now at `to` under exactly its last name; nothing else changed */
                CHECK_EQ_INT(fakefs_lookup(&T->fs, to), node);
                CHECK_STR(T->fs.n[node].name, strrchr(to, '/') + 1);
                CHECK(T->fs.n[node].size == size && T->fs.n[node].mtime == mtime);
                CHECK(fr_hash(node) == rest);
                moved++;
            } else { /* exactly the same path */
                CHECK(fr_hash(-1) == all);
                same++;
            }
        } else if (r < 80) { /* MKDIR (odd paths too: refused) */
            fr_path(&seed, p);
            mkdir_(p);
        } else if (r < 88) { /* a small file */
            fr_path(&seed, p);
            if (files_path_check(p, strlen(p)) == FILES_PATH_OK && !files_path_is_reserved(p) && strcmp(p, "/") != 0 &&
                fakefs_lookup(&T->fs, p) < 0)
                (void)fakefs_put(&T->fs, p, p, strlen(p));
        } else if (r < 92) { /* DELETE */
            fr_path(&seed, p);
            delete_(p, 1);
        } else { /* READ: never served from a cache that outlived a move */
            fr_path(&seed, p);
            if (read_(p, 0, 16) == 0) {
                int i = fakefs_lookup(&T->fs, p);
                CHECK(i > 0 && !T->fs.n[i].dir);
            }
        }
        /* invariants: a tree (every entry reachable from the root through directories), nothing left open */
        for (int i = 1; i < FAKE_NODES; i++) {
            if (!T->fs.n[i].used) continue;
            CHECK(fakefs_path(&T->fs, i, p, sizeof p) > 0);
            int parent = T->fs.n[i].parent;
            CHECK(parent >= 0 && T->fs.n[parent].used && T->fs.n[parent].dir);
        }
        CHECK_EQ_INT(T->fs.open_files, (T->core.x.active ? 1 : 0) + (T->core.rd.f ? 1 : 0));
        CHECK(!T->fs.dh.used);
        if (fakefs_nodes(&T->fs) > 100) { /* keep the card small: empty it */
            unsigned mask = T->fs.fail_mask;
            T->fs.fail_mask = 0;
            for (int i = 1; i < FAKE_NODES; i++) {
                if (!T->fs.n[i].used || T->fs.n[i].parent != 0) continue;
                CHECK(fakefs_path(&T->fs, i, p, sizeof p) > 0);
                CHECK_EQ_INT(delete_(p, 1), 0);
            }
            CHECK_EQ_INT(fakefs_nodes(&T->fs), 0);
            T->fs.fail_mask = mask;
            restarts++;
        }
    }
    printf("    rename fuzz%s: %d moved, %d same, refused ERR 2/4/5/7: %d/%d/%d/%d, %d restarts, %u faults\n",
           faults ? " (faults)" : "", moved, same, refused[2], refused[4], refused[5], refused[7], restarts,
           T->fs.faults);
    if (!faults) CHECK(moved > 1000 && same > 100 && refused[2] > 1000 && refused[4] > 500 && refused[5] > 100);
    else CHECK(moved > 200 && refused[7] > 500 && T->fs.faults > 500);
    teardown();
}

static void test_fuzz_rename(void) { fuzz_rename_run(0x5EEDu, 30000, false); }
static void test_fuzz_rename_with_faults(void) { fuzz_rename_run(0xFA17u, 20000, true); }

/* ------------------------------------------------------------------------------------------------ vectors */

static void test_golden_write_chunk_vectors(void)
{
    setup(1 << 20);
    const golden_vec_t *zeros = golden_find("zeros_payload"), *run = golden_find("long_run_no_zero");
    CHECK(zeros && run);
    CHECK(zeros->chan == M80_CH_FILES && zeros->method == FILES_WRITE_CHUNK);
    /* transfer id 0 is never handed out */
    CHECK_EQ_INT(call_raw(zeros->method, zeros->payload, zeros->payload_len), M80_ERR_NOT_FOUND);
    /* {"xfer": 1, "off": 512, "data": 600 x 0xAB} continues an upload whose first 512 bytes arrived */
    uint8_t d[1112];
    memset(d, 0x11, 512);
    memset(d + 512, 0xAB, 600);
    uint8_t sha[32];
    ref_sha256(d, sizeof d, sha);
    CHECK_EQ_INT(begin_("/v.bin", sizeof d, sha), 0);
    CHECK_EQ_INT(r_uint("xfer"), 1);
    CHECK_EQ_INT(chunk_(1, 0, d, 512), 0);
    CHECK_EQ_INT(call_raw(run->method, run->payload, run->payload_len), 0);
    CHECK_EQ_INT(r_uint("next"), 1112);
    CHECK_EQ_INT(end_(1), 0);
    CHECK(file_is("/v.bin", d, sizeof d));
    teardown();
}

/* ------------------------------------------------------------------------------------------------ retries */

static void test_dup_cache(void)
{
    files_dup_t d;
    files_dup_clear(&d);
    const uint8_t p1[] = { 0xA1, 0x61, 0x61, 0x01 }, p2[] = { 0xA1, 0x61, 0x61, 0x02 };
    files_reqkey_t a = files_reqkey(7, 4, p1, sizeof p1), b = files_reqkey(7, 4, p2, sizeof p2);
    files_reqkey_t c = files_reqkey(8, 4, p1, sizeof p1), e = files_reqkey(7, 5, p1, sizeof p1);
    CHECK(!files_reqkey_eq(&a, &b) && !files_reqkey_eq(&a, &c) && !files_reqkey_eq(&a, &e));
    CHECK(files_dup_find(&d, &a, 0) == NULL);
    const uint8_t rsp[] = { 0xA1, 0x64, 'n', 'e', 'x', 't', 0x19, 0x0E, 0x00 };
    files_dup_store(&d, &a, M80_KIND_RSP, rsp, sizeof rsp, 100);
    const files_dup_entry_t *hit = files_dup_find(&d, &a, 100 + FILES_DUP_WINDOW_MS - 1);
    CHECK(hit && hit->kind == M80_KIND_RSP && hit->n == sizeof rsp && memcmp(hit->p, rsp, sizeof rsp) == 0);
    CHECK(files_dup_find(&d, &b, 101) == NULL);
    CHECK(files_dup_find(&d, &a, 100 + FILES_DUP_WINDOW_MS) == NULL); /* too old */
    static uint8_t big[FILES_DUP_MAX_REPLY + 1];
    files_dup_store(&d, &b, M80_KIND_RSP, big, sizeof big, 100); /* not kept */
    CHECK(files_dup_find(&d, &b, 101) == NULL);
    for (uint16_t i = 0; i < FILES_DUP_SLOTS; i++) {
        files_reqkey_t k = files_reqkey((uint16_t)(100 + i), 4, p1, sizeof p1);
        files_dup_store(&d, &k, M80_KIND_ERR, rsp, 3, 200);
    }
    CHECK(files_dup_find(&d, &a, 201) == NULL); /* evicted, oldest first */
    files_reqkey_t last = files_reqkey(100 + FILES_DUP_SLOTS - 1, 4, p1, sizeof p1);
    CHECK(files_dup_find(&d, &last, 201) != NULL);
    files_dup_clear(&d);
    CHECK(files_dup_find(&d, &last, 201) == NULL);
}

/* The link side of deferred replies (m80_link.h: M80_REPLY_DEFERRED, m80_link_reply). */
typedef struct { uint8_t out[16384]; size_t len; } wire_t;
static int wire_write(void *ctx, const uint8_t *d, size_t n)
{
    wire_t *w = ctx;
    if (n > sizeof w->out - w->len) return -1;
    memcpy(w->out + w->len, d, n);
    w->len += n;
    return (int)n;
}
typedef struct { int n; m80_hdr_t h[8]; uint8_t p[8][256]; size_t pl[8]; } frames_t;
static void collect(void *ctx, const m80_hdr_t *h, const uint8_t *p, size_t n)
{
    frames_t *f = ctx;
    if (f->n >= 8) return;
    f->h[f->n] = *h;
    memcpy(f->p[f->n], p, n < 256 ? n : 256);
    f->pl[f->n++] = n;
}
static int g_deferred_calls;
static int deferring_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    (void)r;
    g_deferred_calls++;
    return M80_REPLY_DEFERRED;
}

static void test_link_deferred_reply(void)
{
    static m80_link_t link;
    static wire_t wire;
    static frames_t fr;
    static m80_deframer_t df;
    memset(&wire, 0, sizeof wire);
    m80_link_port_t port = { .write = wire_write, .write_ctx = &wire };
    m80_link_init(&link, &port);
    m80_link_register(&link, M80_CH_FILES, deferring_handler, NULL);
    uint8_t wbuf[256];
    const uint8_t body[] = { 0xA1, 0x64, 'p', 'a', 't', 'h', 0x61, '/' };
    m80_hdr_t h = { M80_PROTO_VER, M80_CH_FILES, M80_KIND_REQ, 77, FILES_STAT };
    int n = m80_frame_encode(&h, body, sizeof body, M80_MAX_FRAME, wbuf, sizeof wbuf);
    CHECK(n > 0);
    g_deferred_calls = 0;
    m80_link_feed(&link, wbuf, (size_t)n);
    CHECK_EQ_INT(g_deferred_calls, 1);
    CHECK_EQ_INT(wire.len, 0); /* nothing sent yet */
    m80_link_feed(&link, wbuf, (size_t)n); /* a retry is not answered from the link's cache */
    CHECK_EQ_INT(g_deferred_calls, 2);
    CHECK_EQ_INT(wire.len, 0);
    const uint8_t rsp[] = { 0xA0 };
    CHECK_EQ_INT(m80_link_reply(&link, M80_CH_FILES, 77, FILES_STAT, M80_KIND_RSP, rsp, 1), M80_OK);
    files_result_t res = { M80_ERR_BAD_PAYLOAD, "off: unexpected offset 9, next is 4", true, 4 };
    uint8_t ep[128];
    int en = files_err_payload(ep, sizeof ep, &res);
    CHECK(en > 0);
    CHECK_EQ_INT(m80_link_reply(&link, M80_CH_FILES, 78, FILES_WRITE_CHUNK, M80_KIND_ERR, ep, (size_t)en), M80_OK);
    CHECK_EQ_INT(m80_link_reply(&link, M80_CH_FILES, 79, FILES_STAT, M80_KIND_EVT, rsp, 1), M80_E_ARG);
    m80_link_set_peer_max_frame(&link, 256); /* a RSP beyond the negotiated frame becomes ERR 7 */
    static uint8_t big[600], zeros[400];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, big, sizeof big);
    m80_cbor_put_bytes(&w, zeros, sizeof zeros);
    int bl = m80_cbor_writer_finish(&w);
    CHECK_EQ_INT(m80_link_reply(&link, M80_CH_FILES, 80, FILES_READ, M80_KIND_RSP, big, (size_t)bl), M80_OK);
    memset(&fr, 0, sizeof fr);
    m80_deframer_init(&df, collect, &fr);
    m80_deframer_feed(&df, wire.out, wire.len);
    CHECK_EQ_INT(fr.n, 3);
    CHECK(fr.h[0].kind == M80_KIND_RSP && fr.h[0].seq == 77 && fr.h[0].method == FILES_STAT && fr.pl[0] == 1);
    CHECK(fr.h[1].kind == M80_KIND_ERR && fr.h[1].seq == 78);
    m80_cbor_item_t it, v;
    uint64_t x;
    CHECK(m80_cbor_parse(fr.p[1], fr.pl[1], &it));
    CHECK(m80_cbor_map_get(it, "code", &v) && m80_cbor_get_uint(v, &x) && x == 2);
    CHECK(m80_cbor_map_get(it, "next", &v) && m80_cbor_get_uint(v, &x) && x == 4);
    CHECK(fr.h[2].kind == M80_KIND_ERR && fr.h[2].seq == 80);
    CHECK(m80_cbor_parse(fr.p[2], fr.pl[2], &it));
    CHECK(m80_cbor_map_get(it, "code", &v) && m80_cbor_get_uint(v, &x) && x == 7);
}

/* ------------------------------------------------------------------------------------------------ fuzz */

#define FZ_PATHS 6
static const char *const fz_paths[FZ_PATHS] = { "/f0", "/f1", "/d/f2", "/d/e/f3", "/D/F2", "/d/e/g/f4" };
static const char *const fz_misc[] = { "/", "/d", "/d/e", "/d/e/g", "/m80tmp", "/f0/x", "/nope", "/d/../f0", "/F1" };

typedef struct {
    bool exists;
    size_t n;
    uint8_t *d;
} model_t;

static int fz_slot(const char *p)
{
    /* /D/F2 and /d/f2 are the same file on FAT */
    if (strcmp(p, "/D/F2") == 0) return 2;
    for (int i = 0; i < FZ_PATHS; i++)
        if (strcmp(p, fz_paths[i]) == 0) return i;
    return -1;
}

static void fuzz_run(unsigned seed, int steps, bool faults)
{
    setup(160 * 1024);
    model_t model[FZ_PATHS];
    memset(model, 0, sizeof model);
    fakefs_mkdirs(&T->fs, "/d/e/g");
    static uint8_t pend[12000];
    size_t pend_n = 0;
    uint64_t pend_xfer = 0, pend_chunk = 0, sent = 0;
    int pend_slot = -1;
    bool pend_good_sha = true;
    if (faults) {
        T->fs.rng = seed;
        T->fs.fail_one_in = 12;
        T->fs.fail_mask = ~0u;
    }
    int ok_ends = 0, mismatches = 0, offsets = 0, busy = 0;
    for (int step = 0; step < steps; step++) {
        unsigned r = tt_rand(&seed) % 100;
        int code = -1;
        bool active_before = T->core.x.active;
        if (r < 14) { /* WRITE_BEGIN */
            static uint8_t nb[sizeof pend];
            int slot = (int)(tt_rand(&seed) % 5);
            size_t nn = tt_rand(&seed) % 4 == 0 ? tt_rand(&seed) % 200 : tt_rand(&seed) % sizeof pend;
            fill(nb, nn, tt_rand(&seed));
            uint8_t sha[32];
            ref_sha256(nb, nn, sha);
            bool good = tt_rand(&seed) % 6 != 0;
            if (!good) sha[tt_rand(&seed) % 32] ^= 0x40;
            code = begin_(fz_paths[slot], nn, sha);
            if (active_before) CHECK_EQ_INT(code, M80_ERR_BUSY);
            if (code == M80_ERR_BUSY) busy++;
            if (code == 0) { /* the data of the upload in progress */
                memcpy(pend, nb, nn);
                pend_n = nn;
                pend_good_sha = good;
                pend_xfer = r_uint("xfer");
                pend_chunk = r_uint("chunk");
                pend_slot = fz_slot(fz_paths[slot]);
                sent = 0;
            }
        } else if (r < 50) { /* WRITE_CHUNK */
            uint64_t xfer = tt_rand(&seed) % 20 ? pend_xfer : pend_xfer + 1;
            uint64_t off = sent;
            if (tt_rand(&seed) % 8 == 0) off = tt_rand(&seed) % (pend_n + 10);
            size_t k = pend_chunk && off < pend_n ? (size_t)(pend_n - off < pend_chunk ? pend_n - off : pend_chunk) : 0;
            if (tt_rand(&seed) % 10 == 0) k = tt_rand(&seed) % 50;
            if (off > pend_n) off = pend_n;
            if (off + k > pend_n) k = (size_t)(pend_n - off);
            bool expect_ok = T->core.x.active && xfer == T->core.x.id && off == T->core.x.written && k <= pend_chunk;
            uint64_t written_before = T->core.x.active ? T->core.x.written : 0;
            code = chunk_(xfer, off, pend + off, k);
            if (expect_ok && !faults) {
                CHECK_EQ_INT(code, 0);
                CHECK_EQ_INT(r_uint("next"), off + k);
            }
            if (code == 0) sent = r_uint("next");
            if (code == M80_ERR_BAD_PAYLOAD && r_has("next")) {
                offsets++;
                CHECK_EQ_INT(r_uint("next"), written_before);
                CHECK(off != written_before);
            }
        } else if (r < 62) { /* WRITE_END */
            uint64_t xfer = tt_rand(&seed) % 15 ? pend_xfer : pend_xfer + 7;
            bool mine = T->core.x.active && xfer == T->core.x.id;
            bool complete = mine && T->core.x.written == T->core.x.size;
            int slot = pend_slot;
            bool target_dir = false, parent_ok = true;
            if (mine) {
                int tn = fakefs_lookup(&T->fs, T->core.x.path);
                target_dir = tn >= 0 && T->fs.n[tn].dir;
                char parent[FILES_PATH_MAX + 1];
                memcpy(parent, T->core.x.path, sizeof parent);
                *strrchr(parent, '/') = 0;
                parent_ok = !parent[0] || fakefs_lookup(&T->fs, parent) >= 0;
            }
            code = end_(xfer);
            if (!mine) CHECK_EQ_INT(code, M80_ERR_NOT_FOUND);
            if (mine) CHECK(!T->core.x.active); /* END always finishes the transfer */
            if (mine && (!complete || !pend_good_sha)) { /* a cancel, or wrong data */
                CHECK_EQ_INT(code, M80_ERR_INTERNAL);
                mismatches++;
            }
            if (complete && pend_good_sha && !faults)
                CHECK_EQ_INT(code, target_dir ? M80_ERR_BAD_PAYLOAD : !parent_ok ? M80_ERR_NOT_FOUND : 0);
            if (code == 0) {
                ok_ends++;
                free(model[slot].d);
                model[slot].d = malloc(pend_n ? pend_n : 1);
                memcpy(model[slot].d, pend, pend_n);
                model[slot].n = pend_n;
                model[slot].exists = true;
            }
        } else if (r < 67) { /* time passes */
            T->now += tt_rand(&seed) % 3 ? tt_rand(&seed) % 5000 : tt_rand(&seed) % 90000;
            bool idle = T->core.x.active && (uint32_t)(T->now - T->core.x.last_ms) >= FILES_IDLE_MS;
            files_core_tick(&T->core, T->now);
            if (idle) CHECK(!T->core.x.active);
        } else if (r < 70) { /* HELLO */
            files_core_discard(&T->core);
            CHECK(!T->core.x.active);
        } else if (r < 78) { /* READ */
            int slot = (int)(tt_rand(&seed) % FZ_PATHS);
            uint64_t off = tt_rand(&seed) % 13000;
            code = read_(fz_paths[slot], off, tt_rand(&seed) % 5000);
            int ms = fz_slot(fz_paths[slot]);
            if (code == 0) {
                size_t n;
                const uint8_t *b = r_bytes("data", &n);
                CHECK(model[ms].exists);
                CHECK(n == 0 || (off + n <= model[ms].n && memcmp(b, model[ms].d + off, n) == 0));
                CHECK(n > 0 || off >= model[ms].n || T->max_payload < 20);
            } else if (!faults) {
                int node = fakefs_lookup(&T->fs, fz_paths[slot]);
                CHECK(!model[ms].exists || node < 0 || T->fs.n[node].dir);
                CHECK_EQ_INT(code, node < 0 ? M80_ERR_NOT_FOUND : M80_ERR_BAD_PAYLOAD);
            }
        } else if (r < 83) { /* DELETE */
            const char *p = tt_rand(&seed) % 2 ? fz_paths[tt_rand(&seed) % FZ_PATHS]
                                               : fz_misc[tt_rand(&seed) % (sizeof fz_misc / sizeof fz_misc[0])];
            code = delete_(p, (int)(tt_rand(&seed) % 3) - 1);
            if (code == 0 || faults) { /* forget what is gone (a failed recursive delete may have removed some) */
                for (int i = 0; i < FZ_PATHS; i++)
                    if (model[i].exists && fakefs_lookup(&T->fs, fz_paths[i]) < 0) model[i].exists = false;
            }
        } else if (r < 89) { /* MKDIR */
            const char *p = fz_misc[tt_rand(&seed) % (sizeof fz_misc / sizeof fz_misc[0])];
            code = mkdir_(tt_rand(&seed) % 2 ? p : "/d/e/g");
        } else if (r < 94) { /* LIST */
            code = list_(tt_rand(&seed) % 2 ? "/" : "/d", NULL);
            if (code == 0) {
                m80_cbor_item_t ents, e, v;
                CHECK(m80_cbor_map_get(T->rsp, "entries", &ents));
                for (int i = 0; i < m80_cbor_count(ents); i++) {
                    char name[300];
                    CHECK(m80_cbor_array_at(ents, (size_t)i, &e) && m80_cbor_map_get(e, "name", &v) &&
                          m80_cbor_get_text_buf(v, name, sizeof name));
                    CHECK(!files_name_is_staging(name));
                }
            }
        } else { /* STAT */
            code = stat_(fz_misc[tt_rand(&seed) % (sizeof fz_misc / sizeof fz_misc[0])]);
        }

        /* invariants after every step */
        CHECK_EQ_INT(T->fs.open_files, (T->core.x.active ? 1 : 0) + (T->core.rd.f ? 1 : 0));
        CHECK(!T->fs.dh.used);
        if (!faults && !T->core.x.active) CHECK(fakefs_lookup(&T->fs, FILES_STAGING) < 0);
        for (int i = 0; i < FZ_PATHS; i++) {
            if (i == 4) continue;
            int node = fakefs_lookup(&T->fs, fz_paths[i]);
            if (node >= 0 && T->fs.n[node].dir) continue; /* MKDIR may put a directory there */
            if (!model[i].exists) {
                /* never a partial or unverified upload at a target */
                if (node >= 0) fprintf(stderr, "  unexpected file %s at step %d\n", fz_paths[i], step);
                CHECK(node < 0);
            } else if (node < 0) {
                CHECK(faults); /* only an injected fault may lose a file (failed replace + failed restore) */
                model[i].exists = false;
            } else {
                CHECK(file_is(fz_paths[i], model[i].d, model[i].n));
            }
        }
    }
    files_core_discard(&T->core);
    T->fs.fail_mask = 0;
    files_core_boot(&T->core);
    CHECK(fakefs_lookup(&T->fs, FILES_STAGING) < 0);
    CHECK(ok_ends > 10 && mismatches > 0 && offsets > 0 && busy > 0);
    if (faults) CHECK(T->fs.faults > 100);
    for (int i = 0; i < FZ_PATHS; i++) free(model[i].d);
    teardown();
}

static void test_fuzz_requests(void) { fuzz_run(0xC0FFEEu, 30000, false); }
static void test_fuzz_requests_with_faults(void) { fuzz_run(0xBADC0DEu, 30000, true); }

/* Random bytes as request payloads (valid CBOR or not) must never crash or leak. */
static void test_fuzz_payloads(void)
{
    setup(1 << 20);
    fakefs_put(&T->fs, "/a/b", "xyz", 3);
    unsigned seed = 99;
    static uint8_t p[600], src[64];
    int handled = 0;
    for (int it = 0; it < 100000; it++) {
        size_t n = tt_rand(&seed) % sizeof p;
        if (tt_rand(&seed) % 2) { /* a map with plausible keys and random values */
            m80_cbor_writer_t w;
            m80_cbor_writer_init(&w, p, sizeof p);
            m80_cbor_map_begin(&w);
            static const char *keys[] = { "path", "after", "size", "sha256", "xfer", "off", "data", "len",
                                          "recursive", "from", "to" };
            int nk = (int)(tt_rand(&seed) % 6);
            for (int k = 0; k < nk; k++) {
                m80_cbor_put_text(&w, keys[tt_rand(&seed) % (sizeof keys / sizeof keys[0])]);
                switch (tt_rand(&seed) % 6) {
                case 0: m80_cbor_put_uint(&w, tt_rand(&seed) % 3 ? tt_rand(&seed) % 5000 : UINT64_MAX); break;
                case 1: { /* paths that exist, one that does not (RENAME moves things there and back) */
                    static const char *texts[] = { "/a/b", "/a", "/c", "/A/B" };
                    m80_cbor_put_text(&w, texts[tt_rand(&seed) % 4]);
                    break;
                }
                case 2: m80_cbor_put_bytes(&w, src, tt_rand(&seed) % 40); break;
                case 3: m80_cbor_put_bool(&w, tt_rand(&seed) & 1); break;
                case 4: m80_cbor_put_null(&w); break;
                default: m80_cbor_put_int(&w, -5); break;
                }
            }
            m80_cbor_map_end(&w);
            int len = m80_cbor_writer_finish(&w);
            if (len < 0) continue;
            n = (size_t)len;
        } else {
            for (size_t k = 0; k < n; k++) p[k] = (uint8_t)tt_rand(&seed);
        }
        m80_cbor_item_t body;
        if (n && !m80_cbor_parse(p, n, &body)) continue; /* the dispatcher rejects malformed CBOR itself */
        call_raw((uint16_t)(1 + tt_rand(&seed) % 10), p, n); /* every method and one unknown */
        handled++;
        CHECK_EQ_INT(T->fs.open_files, (T->core.x.active ? 1 : 0) + (T->core.rd.f ? 1 : 0));
        if (tt_rand(&seed) % 100 == 0) files_core_discard(&T->core);
    }
    CHECK(handled > 40000);
    teardown();
}

TT_SUITE(run_files_core_tests, 1000)
{
    RUN(test_stat_and_errors);
    RUN(test_upload_round_trip_and_replace);
    RUN(test_upload_rules);
    RUN(test_idle_timeout_and_hello);
    RUN(test_space);
    RUN(test_read);
    RUN(test_delete_and_mkdir);
    RUN(test_list_paging);
    RUN(test_list_hides_staging);
    RUN(test_rename_case_table);
    RUN(test_rename_golden_vectors);
    RUN(test_rename_check_order);
    RUN(test_rename_moves_and_keeps);
    RUN(test_rename_case_only);
    RUN(test_rename_beside_reads_and_uploads);
    RUN(test_rename_filesystem_errors);
    RUN(test_fuzz_rename);
    RUN(test_fuzz_rename_with_faults);
    RUN(test_golden_write_chunk_vectors);
    RUN(test_dup_cache);
    RUN(test_link_deferred_reply);
    RUN(test_fuzz_requests);
    RUN(test_fuzz_requests_with_faults);
    RUN(test_fuzz_payloads);
}
