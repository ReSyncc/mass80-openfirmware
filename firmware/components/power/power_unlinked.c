/* power.unlinked_off_s: its rules, texts and the control key (power_unlinked.h). Portable C. */
#include "power_unlinked.h"
#include <stdio.h>
#include <string.h>
#include "m80_reg.h"
#include "power_core.h"

const power_unlinked_choice_t POWER_UNLINKED_CHOICE[POWER_UNLINKED_CHOICES] = {
    { 300, "power_unlinked_300", POWER_UNLINKED_LABEL_300 },
    { 900, "power_unlinked_900", POWER_UNLINKED_LABEL_900 },
    { 1800, "power_unlinked_1800", POWER_UNLINKED_LABEL_1800 },
    { 3600, "power_unlinked_3600", POWER_UNLINKED_LABEL_3600 },
    { 0, "power_unlinked_0", POWER_UNLINKED_LABEL_0 },
};

bool power_unlinked_valid(uint64_t s) { return s == 0 || (s >= 60 && s <= POWER_UNLINKED_MAX_S && s % 60 == 0); }

bool power_unlinked_from_cbor(m80_cbor_item_t v, uint32_t *out)
{
    uint64_t x;
    if (m80_cbor_type(v) != M80_CBOR_UINT || !m80_cbor_get_uint(v, &x) || !power_unlinked_valid(x)) return false;
    *out = (uint32_t)x;
    return true;
}

size_t power_unlinked_text(char *buf, size_t n, uint32_t s)
{
    int r;
    const uint32_t m = s / 60;
    if (s == 0) r = snprintf(buf, n, "NEVER");
    else if (m < 60) r = snprintf(buf, n, "%lu MIN", (unsigned long)m);
    else if (m % 60 == 0) r = m == 60 ? snprintf(buf, n, "1 HOUR") : snprintf(buf, n, "%lu HOURS", (unsigned long)(m / 60));
    else r = snprintf(buf, n, "%lu H %lu MIN", (unsigned long)(m / 60), (unsigned long)(m % 60));
    if (r < 0) r = 0;
    return n ? ((size_t)r < n ? (size_t)r : n - 1) : 0;
}

const power_unlinked_choice_t *power_unlinked_choice(uint32_t s)
{
    for (int i = 0; i < POWER_UNLINKED_CHOICES; i++)
        if (POWER_UNLINKED_CHOICE[i].value == s) return &POWER_UNLINKED_CHOICE[i];
    return NULL;
}

size_t power_unlinked_caption(char *buf, size_t n, uint32_t s)
{
    int r;
    if (power_unlinked_choice(s)) {
        r = snprintf(buf, n, "APPLIES WHILE NO COMPUTER IS CONNECTED.");
    } else {
        char t[24];
        power_unlinked_text(t, sizeof t, s);
        r = snprintf(buf, n, "NOW %s, SET FROM A COMPUTER.", t);
    }
    if (r < 0) r = 0;
    return n ? ((size_t)r < n ? (size_t)r : n - 1) : 0;
}

/* ---- control GET / SET "power.unlinked_off_s" (docs/contracts/clock/channel.md "Settings keys") ---- */
static int get_unlinked(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_put_uint(&r->w, power_core_unlinked_off());
    return 0;
}

static int set_unlinked(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    uint32_t s;
    if (!power_unlinked_from_cbor(value, &s)) {
        r->err_msg = POWER_UNLINKED_KEY;
        return M80_ERR_BAD_PAYLOAD;
    }
    power_core_set_unlinked_off(s); /* stored (NVS, when it changed) and used at once; a pending report changes nothing */
    return 0;
}
M80_SETTING(power_unlinked, .key = POWER_UNLINKED_KEY, .get = get_unlinked, .set = set_unlinked);
