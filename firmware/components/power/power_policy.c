/* Display power policy: defaults, validation, CBOR, NVS blob (power_policy.h). Portable C. */
#include "power_policy.h"
#include <string.h>

void power_policy_default(power_policy_t *p)
{
    *p = (power_policy_t){
        .dim_after_s = 120,
        .off_after_s = 300,
        .dim_level = 15,
        .on_lock = POWER_LOCK_OFF,
        .wake_on_touch = true,
        .touch_awake_s = 30,
        .always_on_clock = false,
        .pixel_shift = true,
        .static_limit_s = 600,
    };
}

static const char *const LOCK_NAMES[] = { "off", "dim", "stay" };

const char *power_on_lock_name(uint8_t on_lock) { return on_lock < 3 ? LOCK_NAMES[on_lock] : "off"; }

const char *power_policy_check(const power_policy_t *p)
{
    if (p->dim_after_s < 5 || p->dim_after_s > 86400) return "dim_after_s";
    if (p->off_after_s < p->dim_after_s || p->off_after_s > 86400) return "off_after_s";
    if (p->dim_level < 1 || p->dim_level > 100) return "dim_level";
    if (p->on_lock > POWER_LOCK_STAY) return "on_lock";
    if (p->touch_awake_s < 5 || p->touch_awake_s > 3600) return "touch_awake_s";
    if (p->static_limit_s < 60 || p->static_limit_s > 86400) return "static_limit_s";
    return NULL;
}

static bool get_u32(m80_cbor_item_t v, uint32_t lo, uint32_t hi, uint32_t *out)
{
    uint64_t x;
    if (!m80_cbor_get_uint(v, &x) || x < lo || x > hi) return false;
    *out = (uint32_t)x;
    return true;
}

bool power_policy_apply_cbor(power_policy_t *p, m80_cbor_item_t map, const char **bad_key)
{
    if (m80_cbor_type(map) != M80_CBOR_MAP) {
        *bad_key = "policy";
        return false;
    }
    power_policy_t n = *p;
    m80_cbor_item_t v;
    uint32_t u;
    bool have_dim = false;
    /* contract order: the first bad key is the one reported */
    if (m80_cbor_map_get(map, "dim_after_s", &v)) {
        if (!get_u32(v, 5, 86400, &n.dim_after_s)) { *bad_key = "dim_after_s"; return false; }
        have_dim = true;
    }
    if (m80_cbor_map_get(map, "off_after_s", &v)) {
        if (!get_u32(v, 0, 86400, &n.off_after_s) || n.off_after_s < n.dim_after_s) {
            *bad_key = "off_after_s";
            return false;
        }
    } else if (have_dim && n.off_after_s < n.dim_after_s) {
        *bad_key = "dim_after_s"; /* the new dim_after_s does not fit under the off_after_s in force */
        return false;
    }
    if (m80_cbor_map_get(map, "dim_level", &v)) {
        if (!get_u32(v, 1, 100, &u)) { *bad_key = "dim_level"; return false; }
        n.dim_level = (uint8_t)u;
    }
    if (m80_cbor_map_get(map, "on_lock", &v)) {
        const char *s;
        size_t len;
        int found = -1;
        if (m80_cbor_get_text(v, &s, &len))
            for (int i = 0; i < 3; i++)
                if (strlen(LOCK_NAMES[i]) == len && memcmp(LOCK_NAMES[i], s, len) == 0) found = i;
        if (found < 0) { *bad_key = "on_lock"; return false; }
        n.on_lock = (uint8_t)found;
    }
    if (m80_cbor_map_get(map, "wake_on_touch", &v) && !m80_cbor_get_bool(v, &n.wake_on_touch)) {
        *bad_key = "wake_on_touch";
        return false;
    }
    if (m80_cbor_map_get(map, "touch_awake_s", &v) && !get_u32(v, 5, 3600, &n.touch_awake_s)) {
        *bad_key = "touch_awake_s";
        return false;
    }
    if (m80_cbor_map_get(map, "always_on_clock", &v) && !m80_cbor_get_bool(v, &n.always_on_clock)) {
        *bad_key = "always_on_clock";
        return false;
    }
    if (m80_cbor_map_get(map, "pixel_shift", &v) && !m80_cbor_get_bool(v, &n.pixel_shift)) {
        *bad_key = "pixel_shift";
        return false;
    }
    if (m80_cbor_map_get(map, "static_limit_s", &v) && !get_u32(v, 60, 86400, &n.static_limit_s)) {
        *bad_key = "static_limit_s";
        return false;
    }
    *p = n;
    return true;
}

bool power_policy_brightness_cbor(m80_cbor_item_t map, bool *present, uint8_t *level)
{
    m80_cbor_item_t v;
    uint64_t x;
    *present = m80_cbor_type(map) == M80_CBOR_MAP && m80_cbor_map_get(map, POWER_BRIGHTNESS_KEY, &v);
    if (!*present) return true;
    if (!m80_cbor_get_uint(v, &x) || x > 100) return false;
    *level = (uint8_t)x;
    return true;
}

void power_policy_write_cbor(const power_policy_t *p, int brightness, m80_cbor_writer_t *w)
{
    m80_cbor_map_begin(w); /* m80_cbor_map_end sorts the keys canonically */
    if (brightness >= 0 && brightness <= 100) m80_cbor_kv_uint(w, POWER_BRIGHTNESS_KEY, (uint64_t)brightness);
    m80_cbor_kv_uint(w, "dim_after_s", p->dim_after_s);
    m80_cbor_kv_uint(w, "off_after_s", p->off_after_s);
    m80_cbor_kv_uint(w, "dim_level", p->dim_level);
    m80_cbor_kv_text(w, "on_lock", power_on_lock_name(p->on_lock));
    m80_cbor_kv_bool(w, "wake_on_touch", p->wake_on_touch);
    m80_cbor_kv_uint(w, "touch_awake_s", p->touch_awake_s);
    m80_cbor_kv_bool(w, "always_on_clock", p->always_on_clock);
    m80_cbor_kv_bool(w, "pixel_shift", p->pixel_shift);
    m80_cbor_kv_uint(w, "static_limit_s", p->static_limit_s);
    m80_cbor_map_end(w);
}

/* ---- NVS blob: "PW" + version + 21 bytes of fields, little endian ---- */
#define BLOB_VER 1

static void put32(uint8_t *b, uint32_t v)
{
    b[0] = (uint8_t)v;
    b[1] = (uint8_t)(v >> 8);
    b[2] = (uint8_t)(v >> 16);
    b[3] = (uint8_t)(v >> 24);
}

static uint32_t get32(const uint8_t *b) { return b[0] | (uint32_t)b[1] << 8 | (uint32_t)b[2] << 16 | (uint32_t)b[3] << 24; }

size_t power_policy_pack(const power_policy_t *p, uint8_t out[POWER_POLICY_BLOB_LEN])
{
    memset(out, 0, POWER_POLICY_BLOB_LEN);
    out[0] = 'P';
    out[1] = 'W';
    out[2] = BLOB_VER;
    put32(out + 3, p->dim_after_s);
    put32(out + 7, p->off_after_s);
    out[11] = p->dim_level;
    out[12] = p->on_lock;
    out[13] = (uint8_t)((p->wake_on_touch ? 1 : 0) | (p->always_on_clock ? 2 : 0) | (p->pixel_shift ? 4 : 0));
    put32(out + 14, p->touch_awake_s);
    put32(out + 18, p->static_limit_s);
    uint8_t sum = 0;
    for (size_t i = 0; i < POWER_POLICY_BLOB_LEN - 1; i++) sum = (uint8_t)(sum * 31 + out[i]);
    out[POWER_POLICY_BLOB_LEN - 1] = sum;
    return POWER_POLICY_BLOB_LEN;
}

bool power_policy_unpack(power_policy_t *p, const uint8_t *b, size_t n)
{
    if (n != POWER_POLICY_BLOB_LEN || b[0] != 'P' || b[1] != 'W' || b[2] != BLOB_VER || (b[13] & ~7u)) return false;
    uint8_t sum = 0;
    for (size_t i = 0; i < POWER_POLICY_BLOB_LEN - 1; i++) sum = (uint8_t)(sum * 31 + b[i]);
    if (sum != b[POWER_POLICY_BLOB_LEN - 1]) return false;
    power_policy_t q = {
        .dim_after_s = get32(b + 3),
        .off_after_s = get32(b + 7),
        .dim_level = b[11],
        .on_lock = b[12],
        .wake_on_touch = b[13] & 1,
        .always_on_clock = (b[13] & 2) != 0,
        .pixel_shift = (b[13] & 4) != 0,
        .touch_awake_s = get32(b + 14),
        .static_limit_s = get32(b + 18),
    };
    if (power_policy_check(&q)) return false;
    *p = q;
    return true;
}
