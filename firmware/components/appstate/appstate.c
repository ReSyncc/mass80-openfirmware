#include "appstate.h"
#include <string.h>
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "esp_timer.h"

#define UI_TEXT_MAX 24
#define UI_KEY_LEN 16
#define UI_VAL_LEN 48

static struct {
    SemaphoreHandle_t mu;
    bool hello;
    bool rx_seen;               /* a valid frame arrived since boot (appstate_rx_age_ms) */
    int64_t last_rx_us;
    char host[32];
    char host_ver[24];
    bool has_host_id;
    uint8_t host_id[APPSTATE_HOST_ID_LEN];
    char host_name[64];
    bool time_valid;
    m80_stats_t stats;
    uint32_t stats_gen;
    uint8_t brightness;
    uint8_t pogo;
    char screen_req[16];
    struct { char key[UI_KEY_LEN]; char val[UI_VAL_LEN]; } ui[UI_TEXT_MAX];
    size_t ui_n;
} S;

#define LOCK() xSemaphoreTake(S.mu, portMAX_DELAY)
#define UNLOCK() xSemaphoreGive(S.mu)

static void copy(char *dst, size_t n, const char *src)
{
    if (!n) return;
    size_t l = src ? strnlen(src, n - 1) : 0;
    if (l) memcpy(dst, src, l);
    dst[l] = 0;
}

void appstate_init(void)
{
    if (!S.mu) S.mu = xSemaphoreCreateMutex();
}

void appstate_note_rx(void)
{
    LOCK();
    S.rx_seen = true;
    S.last_rx_us = esp_timer_get_time();
    UNLOCK();
}

uint32_t appstate_rx_age_ms(void)
{
    LOCK();
    bool seen = S.rx_seen;
    int64_t last = S.last_rx_us;
    UNLOCK();
    if (!seen) return UINT32_MAX;
    int64_t age = (esp_timer_get_time() - last) / 1000;
    if (age < 0) return 0;
    return age < (int64_t)UINT32_MAX ? (uint32_t)age : UINT32_MAX - 1; /* UINT32_MAX means "never" */
}

void appstate_set_host(const char *host, const char *ver, const uint8_t *host_id, const char *host_name)
{
    LOCK();
    S.hello = true;
    S.rx_seen = true;
    S.last_rx_us = esp_timer_get_time();
    copy(S.host, sizeof S.host, host);
    copy(S.host_ver, sizeof S.host_ver, ver);
    S.has_host_id = host_id != NULL;
    if (host_id) memcpy(S.host_id, host_id, APPSTATE_HOST_ID_LEN);
    else memset(S.host_id, 0, sizeof S.host_id);
    copy(S.host_name, sizeof S.host_name, host_name);
    UNLOCK();
}

bool appstate_get_host_id(uint8_t out[APPSTATE_HOST_ID_LEN])
{
    LOCK();
    bool r = S.has_host_id;
    if (r) memcpy(out, S.host_id, APPSTATE_HOST_ID_LEN);
    UNLOCK();
    return r;
}

void appstate_get_host_name(char *out, size_t n)
{
    LOCK();
    copy(out, n, S.host_name);
    UNLOCK();
}

bool appstate_linked(void)
{
    LOCK();
    bool r = S.hello && (esp_timer_get_time() - S.last_rx_us) < (int64_t)APPSTATE_LINK_TIMEOUT_MS * 1000;
    UNLOCK();
    return r;
}

void appstate_get_host(char *host, size_t n, char *ver, size_t vn)
{
    LOCK();
    copy(host, n, S.host);
    copy(ver, vn, S.host_ver);
    UNLOCK();
}

void appstate_set_time_valid(void) { LOCK(); S.time_valid = true; UNLOCK(); }
bool appstate_time_valid(void) { LOCK(); bool r = S.time_valid; UNLOCK(); return r; }

void appstate_set_stats(const m80_stats_t *s)
{
    LOCK();
    S.stats = *s;
    if (++S.stats_gen == 0) S.stats_gen = 1;
    UNLOCK();
}

uint32_t appstate_get_stats(m80_stats_t *out)
{
    LOCK();
    *out = S.stats;
    uint32_t g = S.stats_gen;
    UNLOCK();
    return g;
}

void appstate_set_brightness(uint8_t pct) { LOCK(); S.brightness = pct; UNLOCK(); }
uint8_t appstate_brightness(void) { LOCK(); uint8_t v = S.brightness; UNLOCK(); return v; }
void appstate_set_pogo(uint8_t v) { LOCK(); S.pogo = v; UNLOCK(); }
uint8_t appstate_pogo(void) { LOCK(); uint8_t v = S.pogo; UNLOCK(); return v; }

void appstate_request_screen(const char *name) { LOCK(); copy(S.screen_req, sizeof S.screen_req, name); UNLOCK(); }

bool appstate_take_screen_request(char *name, size_t n)
{
    LOCK();
    bool r = S.screen_req[0] != 0;
    if (r) {
        copy(name, n, S.screen_req);
        S.screen_req[0] = 0;
    }
    UNLOCK();
    return r;
}

void appstate_set_ui_text(const char *key, const char *value)
{
    LOCK();
    size_t i;
    for (i = 0; i < S.ui_n; i++)
        if (strncmp(S.ui[i].key, key, UI_KEY_LEN) == 0) break;
    if (i == S.ui_n && S.ui_n < UI_TEXT_MAX) {
        copy(S.ui[i].key, UI_KEY_LEN, key);
        S.ui_n++;
    }
    if (i < S.ui_n) copy(S.ui[i].val, UI_VAL_LEN, value);
    UNLOCK();
}

bool appstate_get_ui_text(const char *key, char *out, size_t n)
{
    bool found = false;
    LOCK();
    for (size_t i = 0; i < S.ui_n; i++) {
        if (strncmp(S.ui[i].key, key, UI_KEY_LEN) == 0) {
            copy(out, n, S.ui[i].val);
            found = true;
            break;
        }
    }
    UNLOCK();
    return found;
}

bool appstate_ui_text_at(size_t idx, char *key, size_t kn, char *val, size_t vn)
{
    LOCK();
    bool ok = idx < S.ui_n;
    if (ok) {
        copy(key, kn, S.ui[idx].key);
        copy(val, vn, S.ui[idx].val);
    }
    UNLOCK();
    return ok;
}
