/*
 * Building theme.cbor sections for theme's host tests (m80_cbor's writer: canonical CBOR, as the service writes).
 * A spec starts from sec_paper() -- the paper fixture's content -- and each test changes what it needs.
 */
#pragma once
#include <string.h>
#include "m80_cbor.h"
#include "theme_fixtures.h"
#include "theme_internal.h"

#define T_ABSENT (-1000) /* the key is left out */
#define T_TEXT (-1001)   /* the key holds a text ("1" for v, "x" in sw, "nope" elsewhere) */
#define T_UINT (-1002)   /* the key holds the uint 7 (where text is expected) */

typedef struct {
    int id_len;            /* T_ABSENT, T_UINT, or the length of an id made of 'a'..; 0 = id_text */
    const char *id_text;
    int name_len;          /* T_ABSENT, T_UINT, or the length; 0 = name_text */
    const char *name_text;
    int c_bytes;           /* T_ABSENT, T_TEXT, or the byte count (bytes of words, then 0xEE) */
    const uint16_t *words;
    int scheme;            /* T_ABSENT or a uint */
    int sw_n;              /* T_ABSENT, T_TEXT (not an array), or the entry count */
    int sw[8];             /* T_TEXT = "x" */
    bool not_a_map;        /* the entry is the uint 5 */
    bool unknown;          /* add an unknown key */
} alt_spec_t;

typedef struct {
    int v;                 /* T_ABSENT, T_TEXT ("1"), or a uint */
    int c_bytes;           /* T_ABSENT, T_TEXT, or the byte count */
    const uint16_t *words; /* 49 words; bytes beyond 98 are 0xEE */
    int sw_n;              /* T_ABSENT, T_TEXT, or the entry count */
    int sw[8];
    int scheme;            /* T_ABSENT, T_TEXT, or a uint */
    int id_len;            /* as alt_spec_t */
    const char *id_text;
    bool unknown;          /* unknown top-level keys */
    int alt_n;             /* T_ABSENT, T_TEXT (not an array), or the entry count */
    alt_spec_t alt[10];
    int wp_n;              /* T_ABSENT, T_TEXT, or the entry count */
    int wp_len[80];        /* per entry: byte length (default 32 when 0) */
    uint8_t wp_seed;       /* entry i's bytes: wp_seed + i, repeated */
    int wp_rotate_s;       /* T_ABSENT, T_TEXT, or a uint */
    size_t pad;            /* an unknown key "zz" holding this many bytes */
} sec_spec_t;

static inline const uint16_t *fx_words(const char *id)
{
    for (int i = 0; i < THEME_FX_SECTION_COUNT; i++)
        if (strcmp(THEME_FX_SECTIONS[i].id, id) == 0) return THEME_FX_SECTIONS[i].words;
    return NULL;
}

static inline sec_spec_t sec_paper(void)
{
    const theme_fx_section_t *p = &THEME_FX_SECTIONS[4];
    sec_spec_t s;
    memset(&s, 0, sizeof s);
    s.v = 1;
    s.c_bytes = 98;
    s.words = p->words;
    s.sw_n = 4;
    for (int i = 0; i < 4; i++) s.sw[i] = p->sw[i];
    s.scheme = p->scheme;
    s.id_text = p->id;
    s.alt_n = T_ABSENT;
    s.wp_n = T_ABSENT;
    s.wp_rotate_s = T_ABSENT;
    return s;
}

static inline alt_spec_t alt_from(const char *id, const char *name, const char *words_of)
{
    alt_spec_t a;
    memset(&a, 0, sizeof a);
    a.id_text = id;
    a.name_text = name;
    a.c_bytes = 98;
    a.words = fx_words(words_of);
    a.scheme = T_ABSENT;
    a.sw_n = T_ABSENT;
    return a;
}

static inline void put_words(m80_cbor_writer_t *w, const uint16_t *words, int nbytes)
{
    uint8_t b[256];
    for (int i = 0; i < nbytes && i < (int)sizeof b; i++)
        b[i] = i < 98 ? (uint8_t)(i % 2 ? words[i / 2] >> 8 : words[i / 2] & 0xFF) : 0xEE;
    m80_cbor_put_bytes(w, b, (size_t)nbytes);
}

static inline void put_text_len(m80_cbor_writer_t *w, int len, const char *text, char base)
{
    char s[128];
    if (len == T_UINT) {
        m80_cbor_put_uint(w, 7);
        return;
    }
    if (len == 0) {
        m80_cbor_put_text(w, text);
        return;
    }
    for (int i = 0; i < len && i < (int)sizeof s - 1; i++) s[i] = (char)(base + i % 26);
    m80_cbor_put_textn(w, s, (size_t)len);
}

static inline void put_sw(m80_cbor_writer_t *w, int n, const int *sw)
{
    m80_cbor_put_text(w, "sw");
    if (n == T_TEXT) {
        m80_cbor_put_text(w, "nope");
        return;
    }
    m80_cbor_array_begin(w);
    for (int i = 0; i < n; i++) {
        if (sw[i] == T_TEXT) m80_cbor_put_text(w, "x");
        else m80_cbor_put_uint(w, (uint64_t)sw[i]);
    }
    m80_cbor_array_end(w);
}

static inline void put_alt(m80_cbor_writer_t *w, const alt_spec_t *a)
{
    if (a->not_a_map) {
        m80_cbor_put_uint(w, 5);
        return;
    }
    m80_cbor_map_begin(w);
    if (a->id_len != T_ABSENT) {
        m80_cbor_put_text(w, "id");
        put_text_len(w, a->id_len, a->id_text, 'a');
    }
    if (a->name_len != T_ABSENT) {
        m80_cbor_put_text(w, "name");
        put_text_len(w, a->name_len, a->name_text, 'A');
    }
    if (a->c_bytes != T_ABSENT) {
        m80_cbor_put_text(w, "c");
        if (a->c_bytes == T_TEXT) m80_cbor_put_text(w, "nope");
        else put_words(w, a->words, a->c_bytes);
    }
    if (a->scheme != T_ABSENT) m80_cbor_kv_uint(w, "scheme", (uint64_t)a->scheme);
    if (a->sw_n != T_ABSENT) put_sw(w, a->sw_n, a->sw);
    if (a->unknown) m80_cbor_kv_text(w, "zz_unknown", "ignored");
    m80_cbor_map_end(w);
}

/* Encode spec into buf; returns the length (0 if it did not fit). */
static inline size_t sec_build(const sec_spec_t *s, uint8_t *buf, size_t cap)
{
    static uint8_t pad[9000];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    if (s->v == T_TEXT) m80_cbor_kv_text(&w, "v", "1");
    else if (s->v != T_ABSENT) m80_cbor_kv_uint(&w, "v", (uint64_t)s->v);
    if (s->c_bytes == T_TEXT) m80_cbor_kv_text(&w, "c", "nope");
    else if (s->c_bytes != T_ABSENT) {
        m80_cbor_put_text(&w, "c");
        put_words(&w, s->words, s->c_bytes);
    }
    if (s->sw_n != T_ABSENT) put_sw(&w, s->sw_n, s->sw);
    if (s->scheme == T_TEXT) m80_cbor_kv_text(&w, "scheme", "1");
    else if (s->scheme != T_ABSENT) m80_cbor_kv_uint(&w, "scheme", (uint64_t)s->scheme);
    if (s->id_len != T_ABSENT && (s->id_len != 0 || s->id_text)) {
        m80_cbor_put_text(&w, "id");
        put_text_len(&w, s->id_len, s->id_text, 'a');
    }
    if (s->unknown) {
        m80_cbor_kv_uint(&w, "future", 3);
        m80_cbor_put_text(&w, "more");
        m80_cbor_map_begin(&w);
        m80_cbor_kv_text(&w, "x", "y");
        m80_cbor_map_end(&w);
    }
    if (s->alt_n == T_TEXT) m80_cbor_kv_text(&w, "alt", "nope");
    else if (s->alt_n != T_ABSENT) {
        m80_cbor_put_text(&w, "alt");
        m80_cbor_array_begin(&w);
        for (int i = 0; i < s->alt_n; i++) put_alt(&w, &s->alt[i]);
        m80_cbor_array_end(&w);
    }
    if (s->wp_n == T_TEXT) m80_cbor_kv_text(&w, "wp", "nope");
    else if (s->wp_n != T_ABSENT) {
        m80_cbor_put_text(&w, "wp");
        m80_cbor_array_begin(&w);
        for (int i = 0; i < s->wp_n; i++) {
            uint8_t h[64];
            int len = s->wp_len[i] ? s->wp_len[i] : 32;
            memset(h, (uint8_t)(s->wp_seed + i), sizeof h);
            m80_cbor_put_bytes(&w, h, (size_t)len);
        }
        m80_cbor_array_end(&w);
    }
    if (s->wp_rotate_s == T_TEXT) m80_cbor_kv_text(&w, "wp_rotate_s", "60");
    else if (s->wp_rotate_s != T_ABSENT) m80_cbor_kv_uint(&w, "wp_rotate_s", (uint64_t)s->wp_rotate_s);
    if (s->pad) {
        memset(pad, 0x55, sizeof pad);
        m80_cbor_put_text(&w, "zz");
        m80_cbor_put_bytes(&w, pad, s->pad < sizeof pad ? s->pad : sizeof pad);
    }
    m80_cbor_map_end(&w);
    int n = m80_cbor_writer_finish(&w);
    return n > 0 ? (size_t)n : 0;
}

/* The wp hash sec_build writes for entry i. */
static inline void wp_hash(const sec_spec_t *s, int i, uint8_t out[32]) { memset(out, (uint8_t)(s->wp_seed + i), 32); }
