#include "hello_codec.h"
#include <string.h>

static bool get_fixed_bytes(m80_cbor_item_t map, const char *key, uint8_t *dst, size_t len)
{
    m80_cbor_item_t v;
    const uint8_t *b;
    size_t n;
    if (!m80_cbor_map_get(map, key, &v) || !m80_cbor_get_bytes(v, &b, &n) || n != len) return false;
    memcpy(dst, b, len);
    return true;
}

/* Copy a text value, truncating (at a UTF-8 character boundary) instead of failing when it is too long. */
static void get_text_trunc(m80_cbor_item_t map, const char *key, char *dst, size_t cap)
{
    m80_cbor_item_t v;
    const char *s;
    size_t n;
    dst[0] = 0;
    if (!cap || !m80_cbor_map_get(map, key, &v) || !m80_cbor_get_text(v, &s, &n)) return;
    if (n >= cap) {
        n = cap - 1;
        while (n > 0 && ((uint8_t)s[n] & 0xC0) == 0x80) n--; /* do not split a multi-byte character */
    }
    memcpy(dst, s, n);
    dst[n] = 0;
}

bool m80_hello_parse(m80_cbor_item_t body, m80_hello_req_t *out)
{
    memset(out, 0, sizeof *out);
    if (m80_cbor_type(body) != M80_CBOR_MAP) return false;
    m80_cbor_item_t v;
    if (m80_cbor_map_get(body, "proto", &v)) m80_cbor_get_uint(v, &out->proto);
    get_text_trunc(body, "host", out->host, sizeof out->host);
    get_text_trunc(body, "host_ver", out->host_ver, sizeof out->host_ver);
    if (m80_cbor_map_get(body, "max_frame", &v) && m80_cbor_get_uint(v, &out->max_frame)) out->has_max_frame = true;
    out->has_host_id = get_fixed_bytes(body, "host_id", out->host_id, sizeof out->host_id);
    get_text_trunc(body, "host_name", out->host_name, sizeof out->host_name);
    out->has_profile_rev = get_fixed_bytes(body, "profile_rev", out->profile_rev, sizeof out->profile_rev);
    return true;
}

void m80_hello_write_rsp(m80_cbor_writer_t *w, const m80_hello_rsp_t *r)
{
    m80_cbor_map_begin(w);
    m80_cbor_kv_uint(w, "proto", 1);
    m80_cbor_kv_text(w, "fw", r->fw);
    m80_cbor_kv_text(w, "fw_ver", r->fw_ver);
    m80_cbor_kv_bytes(w, "device_id", r->device_id, r->device_id_len);
    m80_cbor_kv_uint(w, "max_frame", r->max_frame);
    m80_cbor_put_text(w, "caps");
    m80_cbor_array_begin(w);
    for (size_t i = 0; i < r->ncaps; i++) m80_cbor_put_text(w, r->caps[i]);
    m80_cbor_array_end(w);
    m80_cbor_kv_uint(w, "boot_id", r->boot_id);
    if (r->build) m80_cbor_kv_text(w, "build", r->build);
    m80_cbor_map_end(w);
}

uint32_t m80_boot_id_make(uint32_t boot_count, uint32_t random)
{
    uint32_t id = (random & 0xFFFF0000u) | (boot_count & 0xFFFFu);
    return id ? id : 1; /* 0 would look like "unset" to a careless host */
}
