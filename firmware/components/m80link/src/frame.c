#include "m80_frame.h"
#include "m80_crc16.h"
#include <string.h>

static void put_hdr(const m80_hdr_t *h, uint8_t out[M80_HDR_LEN])
{
    out[0] = M80_PROTO_VER;
    out[1] = h->chan;
    out[2] = h->kind;
    out[3] = (uint8_t)(h->seq & 0xFF);
    out[4] = (uint8_t)(h->seq >> 8);
    out[5] = (uint8_t)(h->method & 0xFF);
    out[6] = (uint8_t)(h->method >> 8);
}

int m80_frame_encode(const m80_hdr_t *h, const uint8_t *payload, size_t plen, size_t max_frame,
                     uint8_t *out, size_t cap)
{
    if (!h || !out || (plen && !payload)) return M80_E_ARG;
    if (max_frame > M80_MAX_FRAME) max_frame = M80_MAX_FRAME;
    if (plen > max_frame || M80_MIN_FRAME + plen > max_frame) return M80_E_ARG;

    uint8_t hdr[M80_HDR_LEN];
    put_hdr(h, hdr);
    uint16_t crc = m80_crc16_update(M80_CRC16_INIT, hdr, sizeof hdr);
    crc = m80_crc16_update(crc, payload, plen);
    uint8_t tail[M80_CRC_LEN] = { (uint8_t)(crc & 0xFF), (uint8_t)(crc >> 8) };

    if (cap < 1) return M80_E_SPACE;
    m80_cobs_enc_t e;
    m80_cobs_enc_begin(&e, out, cap - 1); /* reserve the delimiter */
    m80_cobs_enc_write(&e, hdr, sizeof hdr);
    m80_cobs_enc_write(&e, payload, plen);
    m80_cobs_enc_write(&e, tail, sizeof tail);
    size_t n = m80_cobs_enc_end(&e);
    if (n == 0) return M80_E_SPACE;
    out[n++] = 0x00;
    return (int)n;
}

int m80_frame_decode(const uint8_t *wire, size_t n, uint8_t *buf, size_t cap,
                     m80_hdr_t *h, const uint8_t **payload, size_t *plen)
{
    if (!wire || !buf || !h) return M80_E_ARG;
    if (cap > M80_MAX_FRAME) cap = M80_MAX_FRAME;
    int len = m80_cobs_decode(wire, n, buf, cap);
    if (len < 0) {
        /* distinguish "too long" from "malformed" for diagnostics */
        return n > M80_COBS_MAX_ENCODED(M80_MAX_FRAME) ? M80_E_LEN : M80_E_COBS;
    }
    if (len < M80_MIN_FRAME || len > M80_MAX_FRAME) return M80_E_LEN;
    uint16_t want = (uint16_t)(buf[len - 2] | (buf[len - 1] << 8));
    if (m80_crc16(buf, (size_t)len - 2) != want) return M80_E_CRC;
    if (buf[0] != M80_PROTO_VER) return M80_E_VER;
    h->ver = buf[0];
    h->chan = buf[1];
    h->kind = buf[2];
    h->seq = (uint16_t)(buf[3] | (buf[4] << 8));
    h->method = (uint16_t)(buf[5] | (buf[6] << 8));
    if (payload) *payload = buf + M80_HDR_LEN;
    if (plen) *plen = (size_t)len - M80_MIN_FRAME;
    return M80_OK;
}

void m80_deframer_init(m80_deframer_t *d, m80_frame_cb_t cb, void *ctx)
{
    d->len = 0;
    d->discarding = false;
    d->frames = 0;
    d->dropped = 0;
    d->cb = cb;
    d->ctx = ctx;
}

void m80_deframer_feed(m80_deframer_t *d, const uint8_t *data, size_t n)
{
    for (size_t i = 0; i < n; i++) {
        uint8_t b = data[i];
        if (b != 0) {
            if (d->discarding) continue;
            if (d->len >= sizeof d->wire - 1) { /* cannot be a valid frame any more */
                d->discarding = true;
                d->len = 0;
                d->dropped++;
                continue;
            }
            d->wire[d->len++] = b;
            continue;
        }
        /* delimiter */
        if (d->discarding) {
            d->discarding = false;
            continue;
        }
        if (d->len == 0) continue; /* idle delimiters are allowed for resync */
        m80_hdr_t h;
        const uint8_t *payload;
        size_t plen;
        int st = m80_frame_decode(d->wire, d->len, d->decoded, sizeof d->decoded, &h, &payload, &plen);
        d->len = 0;
        if (st != M80_OK) {
            d->dropped++;
            continue;
        }
        d->frames++;
        if (d->cb) d->cb(d->ctx, &h, payload, plen);
    }
}
