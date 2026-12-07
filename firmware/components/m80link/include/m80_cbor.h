/*
 * Minimal CBOR (RFC 8949) codec for M80 Link payloads.
 *
 * Writer: definite-length items only. Maps and arrays are closed with *_end(), which back-patches the
 * header; maps are emitted in RFC 8949 deterministic order (keys sorted bytewise by their encoding), so
 * output is byte-identical to Python's cbor2.dumps(..., canonical=True) for the types used by the protocol.
 *
 * Reader: m80_cbor_check() validates one complete item (bounded nesting, no indefinite lengths, no reads past
 * the buffer); afterwards the accessor functions operate on validated items and cannot overrun.
 *
 * Portable C99, no allocation.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

#define M80_CBOR_MAX_DEPTH 16

/* ------------------------------------------------------------------ writer */
typedef struct {
    uint8_t *buf;
    size_t cap;
    size_t len;
    bool overflow;          /* sticky: a write did not fit, or nesting was misused */
    int depth;
    struct {
        size_t start;       /* offset of the container's first content byte */
        uint32_t count;     /* items written at this level */
        bool is_map;
    } stack[M80_CBOR_MAX_DEPTH];
} m80_cbor_writer_t;

void m80_cbor_writer_init(m80_cbor_writer_t *w, uint8_t *buf, size_t cap);
void m80_cbor_put_uint(m80_cbor_writer_t *w, uint64_t v);
void m80_cbor_put_int(m80_cbor_writer_t *w, int64_t v);
void m80_cbor_put_bool(m80_cbor_writer_t *w, bool v);
void m80_cbor_put_null(m80_cbor_writer_t *w);
void m80_cbor_put_text(m80_cbor_writer_t *w, const char *s);
void m80_cbor_put_textn(m80_cbor_writer_t *w, const char *s, size_t n);
void m80_cbor_put_bytes(m80_cbor_writer_t *w, const uint8_t *b, size_t n);
/** Append an already-encoded, complete CBOR item verbatim. */
void m80_cbor_put_raw(m80_cbor_writer_t *w, const uint8_t *item, size_t n);
void m80_cbor_map_begin(m80_cbor_writer_t *w);
void m80_cbor_map_end(m80_cbor_writer_t *w);
void m80_cbor_array_begin(m80_cbor_writer_t *w);
void m80_cbor_array_end(m80_cbor_writer_t *w);
/** Encoded length, or -1 if anything overflowed / containers are unbalanced. */
int m80_cbor_writer_finish(const m80_cbor_writer_t *w);

/* Convenience for map entries with text keys. */
static inline void m80_cbor_kv_uint(m80_cbor_writer_t *w, const char *k, uint64_t v) { m80_cbor_put_text(w, k); m80_cbor_put_uint(w, v); }
static inline void m80_cbor_kv_int(m80_cbor_writer_t *w, const char *k, int64_t v) { m80_cbor_put_text(w, k); m80_cbor_put_int(w, v); }
static inline void m80_cbor_kv_text(m80_cbor_writer_t *w, const char *k, const char *v) { m80_cbor_put_text(w, k); m80_cbor_put_text(w, v); }
static inline void m80_cbor_kv_bool(m80_cbor_writer_t *w, const char *k, bool v) { m80_cbor_put_text(w, k); m80_cbor_put_bool(w, v); }
static inline void m80_cbor_kv_bytes(m80_cbor_writer_t *w, const char *k, const uint8_t *b, size_t n) { m80_cbor_put_text(w, k); m80_cbor_put_bytes(w, b, n); }

/* ------------------------------------------------------------------ reader */
typedef enum {
    M80_CBOR_UINT = 0, M80_CBOR_NINT = 1, M80_CBOR_BYTES = 2, M80_CBOR_TEXT = 3,
    M80_CBOR_ARRAY = 4, M80_CBOR_MAP = 5, M80_CBOR_TAG = 6, M80_CBOR_SIMPLE = 7,
    M80_CBOR_INVALID = -1,
} m80_cbor_type_t;

/** A view of one complete, validated CBOR item. */
typedef struct {
    const uint8_t *p;
    size_t n;
} m80_cbor_item_t;

/**
 * Validate that buf starts with exactly one well-formed item. Returns its length, or -1 if malformed,
 * truncated, too deeply nested or using indefinite lengths. If require_exact, trailing bytes are an error.
 */
int m80_cbor_check(const uint8_t *buf, size_t n, bool require_exact);
/** Validate and wrap a whole buffer as one item (trailing bytes rejected). */
bool m80_cbor_parse(const uint8_t *buf, size_t n, m80_cbor_item_t *out);

m80_cbor_type_t m80_cbor_type(m80_cbor_item_t it);
bool m80_cbor_get_uint(m80_cbor_item_t it, uint64_t *v);
/** Accepts major types 0 and 1 within int64 range. */
bool m80_cbor_get_int(m80_cbor_item_t it, int64_t *v);
/** Accepts integers and half/single/double floats. */
bool m80_cbor_get_double(m80_cbor_item_t it, double *v);
bool m80_cbor_get_bool(m80_cbor_item_t it, bool *v);
bool m80_cbor_get_text(m80_cbor_item_t it, const char **s, size_t *n);
bool m80_cbor_get_bytes(m80_cbor_item_t it, const uint8_t **b, size_t *n);
/** Copy a text item into a NUL-terminated buffer; fails if it does not fit. */
bool m80_cbor_get_text_buf(m80_cbor_item_t it, char *dst, size_t cap);
/** Number of entries of an array (elements) or map (pairs); -1 for other types. */
int m80_cbor_count(m80_cbor_item_t it);
bool m80_cbor_array_at(m80_cbor_item_t arr, size_t idx, m80_cbor_item_t *out);
/** Look up a text key in a map. */
bool m80_cbor_map_get(m80_cbor_item_t map, const char *key, m80_cbor_item_t *out);
/** Iterate map entries: idx in [0, count). */
bool m80_cbor_map_entry(m80_cbor_item_t map, size_t idx, m80_cbor_item_t *key, m80_cbor_item_t *val);

#ifdef __cplusplus
}
#endif
