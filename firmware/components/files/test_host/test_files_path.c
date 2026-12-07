/* files_path_check(): every rule, then a fuzz run against an independently written reference validator. */
#include <stdlib.h>
#include "tiny_test.h"
#include "files_core.h"
#include "files_path_cases.h" /* generated from docs/contracts/files/fixtures/paths.json (shared with the Rust tests) */

static files_path_err_t chk(const char *p) { return files_path_check(p, strlen(p)); }

static void test_path_rules(void)
{
    CHECK_EQ_INT(chk("/"), FILES_PATH_OK);
    CHECK_EQ_INT(chk("/a"), FILES_PATH_OK);
    CHECK_EQ_INT(chk("/plugins/clock/manifest.json"), FILES_PATH_OK);
    CHECK_EQ_INT(chk("/.hidden"), FILES_PATH_OK);
    CHECK_EQ_INT(chk("/a.b.c"), FILES_PATH_OK);
    CHECK_EQ_INT(chk("/ leading space"), FILES_PATH_OK);
    CHECK_EQ_INT(chk("/caf\xc3\xa9/\xe2\x82\xac/\xf0\x9f\x98\x80.png"), FILES_PATH_OK); /* é € 😀 */
    CHECK_EQ_INT(chk("/a+b,c;d=e[f]g"), FILES_PATH_OK);                                /* legal in long names */
    CHECK_EQ_INT(chk("/...a"), FILES_PATH_OK);

    CHECK_EQ_INT(chk(""), FILES_PATH_NOT_ABSOLUTE);
    CHECK_EQ_INT(chk("plugins"), FILES_PATH_NOT_ABSOLUTE);
    CHECK_EQ_INT(chk("a/b"), FILES_PATH_NOT_ABSOLUTE);
    CHECK_EQ_INT(chk("\\a"), FILES_PATH_NOT_ABSOLUTE);
    CHECK_EQ_INT(chk("/a/../b"), FILES_PATH_DOTDOT);
    CHECK_EQ_INT(chk("/.."), FILES_PATH_DOTDOT);
    CHECK_EQ_INT(chk("/a/.."), FILES_PATH_DOTDOT);
    CHECK_EQ_INT(chk("/a//b"), FILES_PATH_BAD_COMPONENT);
    CHECK_EQ_INT(chk("//"), FILES_PATH_BAD_COMPONENT);
    CHECK_EQ_INT(chk("/a/"), FILES_PATH_BAD_COMPONENT);
    CHECK_EQ_INT(chk("/a/./b"), FILES_PATH_BAD_COMPONENT);
    CHECK_EQ_INT(chk("/."), FILES_PATH_BAD_COMPONENT);
    CHECK_EQ_INT(files_path_check("/a\0b", 4), FILES_PATH_CONTROL);
    CHECK_EQ_INT(files_path_check("/a\0", 3), FILES_PATH_CONTROL);
    CHECK_EQ_INT(chk("/a\tb"), FILES_PATH_CONTROL);
    CHECK_EQ_INT(chk("/a\nb"), FILES_PATH_CONTROL);
    CHECK_EQ_INT(chk("/a\x1f"), FILES_PATH_CONTROL);
    CHECK_EQ_INT(chk("/a\x7f"), FILES_PATH_CONTROL);
    CHECK_EQ_INT(chk("/a\xc2\x85"), FILES_PATH_CONTROL); /* U+0085 NEL (C1) */
    const char *bad = "\\*:<>|\"?";
    for (const char *b = bad; *b; b++) {
        char p[8] = { '/', 'a', *b, 'b', 0 };
        CHECK_EQ_INT(chk(p), FILES_PATH_BAD_CHAR);
    }
    CHECK_EQ_INT(chk("/a\\b"), FILES_PATH_BAD_CHAR);
    CHECK_EQ_INT(chk("/a\xff"), FILES_PATH_BAD_UTF8);
    CHECK_EQ_INT(chk("/a\x80"), FILES_PATH_BAD_UTF8);              /* stray continuation */
    CHECK_EQ_INT(chk("/a\xc3"), FILES_PATH_BAD_UTF8);              /* truncated */
    CHECK_EQ_INT(chk("/a\xc3/b"), FILES_PATH_BAD_UTF8);            /* truncated by a separator */
    CHECK_EQ_INT(chk("/\xc0\xaf"), FILES_PATH_BAD_UTF8);           /* overlong '/' */
    CHECK_EQ_INT(chk("/\xe0\x80\xaf"), FILES_PATH_BAD_UTF8);       /* overlong */
    CHECK_EQ_INT(chk("/\xf0\x80\x80\xaf"), FILES_PATH_BAD_UTF8);   /* overlong */
    CHECK_EQ_INT(chk("/\xed\xa0\x80"), FILES_PATH_BAD_UTF8);       /* surrogate U+D800 */
    CHECK_EQ_INT(chk("/\xf4\x90\x80\x80"), FILES_PATH_BAD_UTF8);   /* U+110000 */
    CHECK_EQ_INT(chk("/\xf5\x80\x80\x80"), FILES_PATH_BAD_UTF8);
    CHECK_EQ_INT(chk("/a."), FILES_PATH_TRAILING);
    CHECK_EQ_INT(chk("/a "), FILES_PATH_TRAILING);
    CHECK_EQ_INT(chk("/a./b"), FILES_PATH_TRAILING);
    CHECK_EQ_INT(chk("/..."), FILES_PATH_TRAILING);
    CHECK_EQ_INT(chk("/ "), FILES_PATH_TRAILING);

    /* length: 255 bytes is the limit for the whole path */
    char p[300];
    p[0] = '/';
    memset(p + 1, 'x', 254);
    CHECK_EQ_INT(files_path_check(p, 255), FILES_PATH_OK);
    memset(p + 1, 'x', 255);
    CHECK_EQ_INT(files_path_check(p, 256), FILES_PATH_TOO_LONG);
    CHECK_EQ_INT(files_path_check(p, 299), FILES_PATH_TOO_LONG);
    /* every error has a message naming the path */
    for (int e = FILES_PATH_NOT_ABSOLUTE; e <= FILES_PATH_TRAILING; e++)
        CHECK(strstr(files_path_strerror((files_path_err_t)e), "path") != NULL);
}

static void test_path_reserved(void)
{
    CHECK(files_path_is_reserved("/m80tmp"));
    CHECK(files_path_is_reserved("/M80TMP"));
    CHECK(files_path_is_reserved("/m80Tmp/xfer1.part"));
    CHECK(!files_path_is_reserved("/m80tmpx"));
    CHECK(!files_path_is_reserved("/m80tm"));
    CHECK(!files_path_is_reserved("/a/m80tmp"));
    CHECK(!files_path_is_reserved("/"));
    CHECK(!files_path_is_reserved("/.m80tmp"));
    CHECK(files_name_is_staging("m80tmp") && files_name_is_staging("M80TMP"));
    CHECK(!files_name_is_staging("m80tmp1") && !files_name_is_staging("m80tm") && !files_name_is_staging(""));
}

/* The table shared with m80-proto's validate_path: what the device does with every case (a refused path names its
 * rule; "reserved" = a valid path inside the staging directory, refused by the request handlers with ERR 5). */
static const char *rule_name(files_path_err_t e)
{
    switch (e) {
    case FILES_PATH_OK: return NULL;
    case FILES_PATH_NOT_ABSOLUTE: return "not_absolute";
    case FILES_PATH_TOO_LONG: return "too_long";
    case FILES_PATH_DOTDOT: return "dotdot";
    case FILES_PATH_BAD_COMPONENT: return "bad_component";
    case FILES_PATH_CONTROL: return "control";
    case FILES_PATH_BAD_CHAR: return "bad_char";
    case FILES_PATH_BAD_UTF8: return "bad_utf8";
    case FILES_PATH_TRAILING: return "trailing";
    }
    return "?";
}

static void test_path_contract_fixture(void)
{
    CHECK(FILES_PATH_CASE_COUNT > 50);
    for (int i = 0; i < FILES_PATH_CASE_COUNT; i++) {
        const files_path_case_t *c = &FILES_PATH_CASES[i];
        char *p = malloc(c->len + 1); /* exact size + NUL for files_path_is_reserved (only called on valid paths) */
        memcpy(p, c->path, c->len);
        p[c->len] = 0;
        const files_path_err_t e = files_path_check(p, c->len);
        const char *got = e != FILES_PATH_OK ? rule_name(e) : files_path_is_reserved(p) ? "reserved" : NULL;
        const int same = c->ok ? got == NULL : got != NULL && strcmp(got, c->rule) == 0;
        if (!same) {
            fprintf(stderr, "  paths.json case %d (%zu bytes):", i, c->len);
            for (size_t k = 0; k < c->len; k++) fprintf(stderr, " %02x", (unsigned char)c->path[k]);
            fprintf(stderr, ": fixture %s, device %s\n", c->ok ? "ok" : c->rule, got ? got : "ok");
        }
        CHECK(same);
        free(p);
    }
}

/* ------------------------------------------------------------------------------------------------ fuzz */

/* Reference: decode the whole path into code points first, then apply the rules to code points. */
static int ref_check(const unsigned char *p, size_t n)
{
    static uint32_t cp[600];
    size_t m = 0;
    if (n == 0 || p[0] != '/') return 0;
    if (n > 255) return 0;
    for (size_t i = 0; i < n;) {
        uint32_t c = p[i];
        size_t len = c < 0x80 ? 1 : (c >> 5) == 6 ? 2 : (c >> 4) == 14 ? 3 : (c >> 3) == 30 ? 4 : 0;
        if (!len || i + len > n) return 0;
        uint32_t v = len == 1 ? c : len == 2 ? (c & 0x1F) : len == 3 ? (c & 0x0F) : (c & 0x07);
        for (size_t k = 1; k < len; k++) {
            if ((p[i + k] & 0xC0) != 0x80) return 0;
            v = v << 6 | (p[i + k] & 0x3F);
        }
        static const uint32_t min_for_len[5] = { 0, 0, 0x80, 0x800, 0x10000 };
        if (v < min_for_len[len] || v > 0x10FFFF || (v >= 0xD800 && v <= 0xDFFF)) return 0;
        cp[m++] = v;
        i += len;
    }
    if (m == 1) return 1; /* "/" */
    size_t start = 1;
    for (size_t i = 1; i <= m; i++) {
        if (i < m && cp[i] != '/') continue;
        size_t len = i - start;
        if (len == 0) return 0;
        if (len == 1 && cp[start] == '.') return 0;
        if (len == 2 && cp[start] == '.' && cp[start + 1] == '.') return 0;
        if (cp[i - 1] == '.' || cp[i - 1] == ' ') return 0;
        size_t units = 0;
        for (size_t k = start; k < i; k++) {
            uint32_t c = cp[k];
            if (c < 0x20 || (c >= 0x7F && c <= 0x9F)) return 0;
            if (c < 0x80 && strchr("\\*:<>|\"?", (int)c)) return 0;
            units += c >= 0x10000 ? 2 : 1;
        }
        if (units > 255) return 0;
        start = i + 1;
    }
    return 1;
}

static void test_path_fuzz_against_reference(void)
{
    static const char *atoms[] = {
        "/", "/", "/", "a", "Z", "0", ".", "..", " ", "-", "_", "\\", ":", "*", "?", "\"", "<", ">", "|", "\x01",
        "\x1f", "\x7f", "\xc3\xa9", "\xe2\x82\xac", "\xf0\x9f\x98\x80", "\xc2\x85", "\xc2\xa0", "\xc0\xaf", "\xc3",
        "\x80", "\xed\xa0\x80", "\xef\xbf\xbf", "\xf4\x8f\xbf\xbf", "\xf4\x90\x80\x80", "\xff", "\xe0\xa0\x80",
        "abcdefghijklmnopqrstuvwxyz0123456789", "m80tmp",
    };
    const int natoms = (int)(sizeof atoms / sizeof atoms[0]);
    unsigned seed = 0xF11E5u;
    unsigned char buf[400];
    int accepted = 0;
    for (int it = 0; it < 200000; it++) {
        size_t n = 0;
        int parts = (int)(tt_rand(&seed) % 24);
        if (tt_rand(&seed) % 8) buf[n++] = '/';
        for (int k = 0; k < parts; k++) {
            const char *a = atoms[tt_rand(&seed) % (unsigned)natoms];
            size_t l = strlen(a);
            if (n + l > sizeof buf) break;
            memcpy(buf + n, a, l);
            n += l;
        }
        if (tt_rand(&seed) % 16 == 0) { /* raw random bytes, NUL included */
            size_t extra = tt_rand(&seed) % 8;
            for (size_t k = 0; k < extra && n < sizeof buf; k++) buf[n++] = (unsigned char)tt_rand(&seed);
        }
        if (tt_rand(&seed) % 64 == 0) { /* around the length limit */
            n = 0;
            buf[n++] = '/';
            size_t want = 250 + tt_rand(&seed) % 10;
            while (n < want) buf[n++] = 'a';
        }
        /* exact-size heap copy: ASan catches any read past the end */
        unsigned char *p = malloc(n ? n : 1);
        memcpy(p, buf, n);
        files_path_err_t got = files_path_check((const char *)p, n);
        int want = ref_check(p, n);
        if ((got == FILES_PATH_OK) != (want == 1)) {
            fprintf(stderr, "  path fuzz mismatch at iteration %d: got %d, reference %d, %zu bytes:", it, got, want, n);
            for (size_t k = 0; k < n; k++) fprintf(stderr, " %02x", p[k]);
            fprintf(stderr, "\n");
        }
        CHECK((got == FILES_PATH_OK) == (want == 1));
        accepted += got == FILES_PATH_OK;
        free(p);
    }
    CHECK(accepted > 1000); /* the generator reaches valid paths too */
}

TT_SUITE(run_files_path_tests, 1000)
{
    RUN(test_path_rules);
    RUN(test_path_reserved);
    RUN(test_path_contract_fixture);
    RUN(test_path_fuzz_against_reference);
}
