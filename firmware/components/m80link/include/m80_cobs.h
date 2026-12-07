/*
 * COBS (Consistent Overhead Byte Stuffing), byte-exact with tools/m80link.py.
 *
 * Portable C99, no allocation. Used by the M80 Link framing layer (docs/PROTOCOL.md).
 */
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Worst-case encoded size (without the 0x00 delimiter) for n input bytes. */
#define M80_COBS_MAX_ENCODED(n) ((n) + (n) / 254 + 1)

/** Streaming encoder: lets the frame layer encode header|payload|crc without copying the payload. */
typedef struct {
    uint8_t *out;
    size_t cap;
    size_t len;       /* bytes written so far (including the pending code byte slot) */
    size_t code_idx;  /* position of the current block's code byte */
    uint8_t code;
    bool overflow;
} m80_cobs_enc_t;

void m80_cobs_enc_begin(m80_cobs_enc_t *e, uint8_t *out, size_t cap);
void m80_cobs_enc_put(m80_cobs_enc_t *e, uint8_t b);
void m80_cobs_enc_write(m80_cobs_enc_t *e, const uint8_t *data, size_t n);
/** Finishes the last block. Returns encoded length (no delimiter), or 0 if the output overflowed. */
size_t m80_cobs_enc_end(m80_cobs_enc_t *e);

/** One-shot encode. Returns encoded length (no delimiter) or 0 on overflow. */
size_t m80_cobs_encode(const uint8_t *in, size_t n, uint8_t *out, size_t cap);

/**
 * Decode one COBS block sequence (no 0x00 delimiter inside).
 * Returns decoded length, or -1 if the input is malformed (zero code byte, block running past the end)
 * or the output does not fit in cap.
 */
int m80_cobs_decode(const uint8_t *in, size_t n, uint8_t *out, size_t cap);

#ifdef __cplusplus
}
#endif
