#include "m80_cobs.h"
#include <string.h>

/* Mirrors tools/m80link.py cobs_encode(): a block is closed as soon as it holds 254 data bytes, so an input
 * that ends exactly on a full block gets a trailing 0x01 code byte. */

static void put_raw(m80_cobs_enc_t *e, uint8_t b)
{
    if (e->len >= e->cap) {
        e->overflow = true;
        return;
    }
    e->out[e->len++] = b;
}

void m80_cobs_enc_begin(m80_cobs_enc_t *e, uint8_t *out, size_t cap)
{
    e->out = out;
    e->cap = cap;
    e->len = 0;
    e->overflow = false;
    e->code = 1;
    e->code_idx = 0;
    put_raw(e, 0); /* placeholder for the first code byte */
}

static void close_block(m80_cobs_enc_t *e)
{
    if (!e->overflow) e->out[e->code_idx] = e->code;
    e->code_idx = e->len;
    put_raw(e, 0);
    e->code = 1;
}

void m80_cobs_enc_put(m80_cobs_enc_t *e, uint8_t b)
{
    if (e->overflow) return;
    if (b == 0) {
        close_block(e);
    } else {
        put_raw(e, b);
        if (++e->code == 0xFF) close_block(e);
    }
}

void m80_cobs_enc_write(m80_cobs_enc_t *e, const uint8_t *data, size_t n)
{
    for (size_t i = 0; i < n && !e->overflow; i++) m80_cobs_enc_put(e, data[i]);
}

size_t m80_cobs_enc_end(m80_cobs_enc_t *e)
{
    if (e->overflow) return 0;
    e->out[e->code_idx] = e->code;
    return e->len;
}

size_t m80_cobs_encode(const uint8_t *in, size_t n, uint8_t *out, size_t cap)
{
    m80_cobs_enc_t e;
    m80_cobs_enc_begin(&e, out, cap);
    m80_cobs_enc_write(&e, in, n);
    return m80_cobs_enc_end(&e);
}

int m80_cobs_decode(const uint8_t *in, size_t n, uint8_t *out, size_t cap)
{
    size_t i = 0, o = 0;
    while (i < n) {
        uint8_t code = in[i];
        if (code == 0 || (size_t)code > n - i) return -1;
        size_t run = (size_t)code - 1;
        if (run > cap - o) return -1;
        for (size_t k = 0; k < run; k++) {
            uint8_t b = in[i + 1 + k];
            if (b == 0) return -1; /* a delimiter can never appear inside an encoded frame */
            out[o++] = b;
        }
        i += code;
        if (code != 0xFF && i < n) {
            if (o >= cap) return -1;
            out[o++] = 0;
        }
    }
    return (int)o;
}
