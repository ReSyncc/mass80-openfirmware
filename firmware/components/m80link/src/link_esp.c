#include "m80_link_esp.h"
#include <stddef.h>
#include <stdlib.h>
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "esp_check.h"
#include "esp_heap_caps.h"
#include "esp_log.h"
#include "esp_timer.h"

static const char *TAG = "m80link";

typedef struct {
    const m80_transport_t *t;
    SemaphoreHandle_t mutex;
    m80_poll_hook_t on_poll;
    void *on_poll_ctx;
    m80_link_t link;
} esp_link_t;

static esp_link_t *esp_of(m80_link_t *link) { return (esp_link_t *)((uint8_t *)link - offsetof(esp_link_t, link)); }

static int port_write(void *ctx, const uint8_t *d, size_t n)
{
    const m80_transport_t *t = ((esp_link_t *)ctx)->t;
    return t->write(t, d, n);
}

static void port_lock(void *ctx) { xSemaphoreTakeRecursive(((esp_link_t *)ctx)->mutex, portMAX_DELAY); }
static void port_unlock(void *ctx) { xSemaphoreGiveRecursive(((esp_link_t *)ctx)->mutex); }
static uint32_t port_now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }

esp_err_t m80_link_esp_create(const m80_transport_t *t, m80_rx_hook_t on_rx, void *on_rx_ctx, m80_link_t **out)
{
    esp_link_t *e = heap_caps_calloc(1, sizeof(*e), MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT);
    ESP_RETURN_ON_FALSE(e, ESP_ERR_NO_MEM, TAG, "no memory for link");
    e->t = t;
    e->mutex = xSemaphoreCreateRecursiveMutex();
    ESP_RETURN_ON_FALSE(e->mutex, ESP_ERR_NO_MEM, TAG, "no mutex");
    const m80_link_port_t port = {
        .write = port_write, .write_ctx = e,
        .lock = port_lock, .unlock = port_unlock, .lock_ctx = e,
        .now_ms = port_now_ms,
        .on_rx = on_rx, .on_rx_ctx = on_rx_ctx,
    };
    m80_link_init(&e->link, &port);
    if (t->open(t) != 0) {
        ESP_LOGE(TAG, "transport %s failed to open", t->name);
        return ESP_FAIL;
    }
    ESP_LOGI(TAG, "transport %s open", t->name);
    *out = &e->link;
    return ESP_OK;
}

static void link_task(void *arg)
{
    esp_link_t *e = (esp_link_t *)arg;
    static uint8_t buf[512];
    for (;;) {
        int n = e->t->read(e->t, buf, sizeof buf, 100);
        if (n > 0) m80_link_feed(&e->link, buf, (size_t)n);
        else if (n < 0) vTaskDelay(pdMS_TO_TICKS(100)); /* transport down (e.g. USB unplugged) */
        m80_link_poll(&e->link);
        if (e->on_poll) e->on_poll(e->on_poll_ctx, &e->link);
    }
}

void m80_link_esp_set_poll_hook(m80_link_t *link, m80_poll_hook_t fn, void *ctx)
{
    esp_link_t *e = esp_of(link);
    e->on_poll = fn;
    e->on_poll_ctx = ctx;
}

esp_err_t m80_link_esp_run(m80_link_t *link)
{
    esp_link_t *e = esp_of(link);
    BaseType_t ok = xTaskCreate(link_task, "m80link", 6144, e, 5, NULL);
    return ok == pdPASS ? ESP_OK : ESP_ERR_NO_MEM;
}
