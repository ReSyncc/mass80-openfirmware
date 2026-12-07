/*
 * USB CDC-ACM backend (TinyUSB via esp_tinyusb, full-speed USB_OTG11 core): the host link on real hardware.
 *
 * Flow control lives in usb_flow.c (m80_usb_flow.h, host-tested): received data stays in TinyUSB's CDC RX FIFO until
 * the link task reads it (a full FIFO NAKs the host, nothing is dropped); frames are queued into the TX FIFO whole or
 * dropped whole after a bounded wait. This file connects that logic to TinyUSB and FreeRTOS, routes the PHY
 * (board_usb.h) and sets the USB identity (CONFIG_M80_LINK_USB_*).
 *
 * Exercised in the emulator (emu/periph/usb_otg.py + emu/usbhost.py, tests/test_usb_*.py), not yet on hardware.
 * Built in every configuration (sdkconfig.defaults enables TinyUSB CDC) so it is always compile-checked; the UART
 * profile never calls usb_open() and the linker drops all of it there.
 */
#include "m80_transport.h"
#include "sdkconfig.h"

#if CONFIG_TINYUSB_CDC_ENABLED
#include <stdio.h>
#include <string.h>
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "esp_log.h"
#include "esp_mac.h"
#include "esp_timer.h"
#include "tinyusb.h"
#include "tusb_cdc_acm.h"
#include "tusb.h"
#include "board_usb.h"
#include "m80_frame.h"
#include "m80_usb_flow.h"

#define ITF TINYUSB_CDC_ACM_0

#if CONFIG_M80_LINK_TRANSPORT_USB_CDC
/* Frames enter the TX FIFO whole, so it must hold the largest wire frame plus a session delimiter. */
_Static_assert(CONFIG_TINYUSB_CDC_TX_BUFSIZE >= M80_MAX_WIRE + 1,
               "CONFIG_TINYUSB_CDC_TX_BUFSIZE must hold a whole M80 Link frame: firmware/sdkconfig.hw sets it, but an "
               "existing build-hw/sdkconfig keeps its old value -- delete that file and rebuild");
#endif
/* esp_tinyusb truncates string descriptors to 31 characters (MAX_DESC_BUF_SIZE). */
_Static_assert(sizeof(CONFIG_M80_LINK_USB_MANUFACTURER) <= 32 && sizeof(CONFIG_M80_LINK_USB_PRODUCT) <= 32 &&
               sizeof(CONFIG_M80_LINK_USB_INTERFACE) <= 32, "USB strings are limited to 31 characters");

static const char *TAG = "m80.usb";

static SemaphoreHandle_t s_rx_evt, s_tx_evt;
static volatile uint32_t s_tx_progress;
static m80_usb_flow_t s_usb_flow;   /* stats are its first member; tests/usb_util.py reads them via this symbol */

/* ------------------------------------------------------------------------------------------- USB stack callbacks */

static void wake(SemaphoreHandle_t s)
{
    if (s) xSemaphoreGive(s);
}

static void on_rx(int itf, cdcacm_event_t *event)
{
    (void)itf;
    (void)event;
    wake(s_rx_evt);       /* the data stays in TinyUSB's RX FIFO until the link task reads it */
}

static void on_line_state(int itf, cdcacm_event_t *event)
{
    (void)itf;
    const bool dtr = event->line_state_changed_data.dtr;
    ESP_LOGI(TAG, "host %s (DTR=%d)", dtr ? "opened port" : "closed port", dtr);
    m80_usb_flow_line_state(&s_usb_flow, dtr);
    wake(s_rx_evt);
    wake(s_tx_evt);
}

/* The following override TinyUSB's weak callbacks; esp_tinyusb defines none of them with only CDC enabled. */
void tud_cdc_tx_complete_cb(uint8_t itf)
{
    (void)itf;
    s_tx_progress++;
    wake(s_tx_evt);
}

/* display sleep follows the bus (firmware/components/power); weak so the link builds without that component */
extern void power_usb_bus_event(bool suspended) __attribute__((weak));

void tud_suspend_cb(bool remote_wakeup_en)
{
    (void)remote_wakeup_en;
    if (power_usb_bus_event) power_usb_bus_event(true);
    wake(s_tx_evt);         /* a writer waiting for FIFO space gives up now (no session) instead of at its timeout */
}

void tud_resume_cb(void)
{
    if (power_usb_bus_event) power_usb_bus_event(false);
    /* an OUT endpoint a full FIFO left un-armed cannot be re-armed while suspended: let the reader retry now */
    wake(s_rx_evt);
    wake(s_tx_evt);
}

#if CONFIG_TINYUSB_MSC_ENABLED
#error "esp_tinyusb's MSC storage defines tud_mount_cb() too: call m80_usb_flow_mounted() from there instead"
#endif
void tud_mount_cb(void)
{
    m80_usb_flow_mounted(&s_usb_flow);
    wake(s_rx_evt);
    wake(s_tx_evt);
}

/* ------------------------------------------------------------------------------------------- flow port */

static void wait_on(SemaphoreHandle_t s, uint32_t ms)
{
    const TickType_t t = (TickType_t)((ms + portTICK_PERIOD_MS - 1) / portTICK_PERIOD_MS);   /* round up: no spin */
    xSemaphoreTake(s, t ? t : 1);
}

static size_t p_read(void *c, uint8_t *b, size_t cap) { (void)c; return tud_cdc_n_read(ITF, b, (uint32_t)cap); }
static void p_wait_rx(void *c, uint32_t ms) { (void)c; wait_on(s_rx_evt, ms); }
static bool p_connected(void *c) { (void)c; return tud_cdc_n_connected(ITF); }
static size_t p_tx_space(void *c) { (void)c; return tud_cdc_n_write_available(ITF); }
static void p_tx_queue(void *c, const uint8_t *d, size_t n) { (void)c; tud_cdc_n_write(ITF, d, (uint32_t)n); }
static void p_tx_kick(void *c) { (void)c; tud_cdc_n_write_flush(ITF); }
static uint32_t p_tx_progress(void *c) { (void)c; return s_tx_progress; }
static void p_wait_tx(void *c, uint32_t ms) { (void)c; wait_on(s_tx_evt, ms); }
static uint32_t p_now_ms(void *c) { (void)c; return (uint32_t)(esp_timer_get_time() / 1000); }

static const m80_usb_port_t s_port = {
    .read = p_read, .wait_rx = p_wait_rx,
    .connected = p_connected, .tx_space = p_tx_space, .tx_queue = p_tx_queue, .tx_kick = p_tx_kick,
    .tx_progress = p_tx_progress, .wait_tx = p_wait_tx, .now_ms = p_now_ms,
    .tx_capacity = CONFIG_TINYUSB_CDC_TX_BUFSIZE,
};

/* ------------------------------------------------------------------------------------------- USB identity */

static char s_serial[32];
/* Indices of esp_tinyusb's default device and configuration descriptors (iManufacturer 1, iProduct 2,
 * iSerialNumber 3, CDC interface 4); VID / PID / bcdDevice stay esp_tinyusb's Kconfig values. */
static const char *s_strings[] = {
    (const char[]){ 0x09, 0x04 },          /* 0: LANGID en-US */
    CONFIG_M80_LINK_USB_MANUFACTURER,      /* 1 */
    CONFIG_M80_LINK_USB_PRODUCT,           /* 2 */
    s_serial,                              /* 3 */
    CONFIG_M80_LINK_USB_INTERFACE,         /* 4: CDC-ACM interface */
};

static void identity_init(void)
{
#if CONFIG_M80_LINK_USB_SERIAL_FROM_MAC
    /* the chip's factory MAC (eFuse BLK1): unique per chip, so two keyboards enumerate with different serials */
    uint8_t mac[6] = { 0 };
    if (esp_efuse_mac_get_default(mac) != ESP_OK) ESP_LOGW(TAG, "factory MAC unreadable; serial is all zeros");
    snprintf(s_serial, sizeof s_serial, "%s%02X%02X%02X%02X%02X%02X", CONFIG_M80_LINK_USB_SERIAL_PREFIX,
             mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]);
#else
    snprintf(s_serial, sizeof s_serial, "%s", CONFIG_M80_LINK_USB_SERIAL);
#endif
}

/* ------------------------------------------------------------------------------------------- transport */

static int usb_open(const m80_transport_t *t)
{
    (void)t;
    s_rx_evt = xSemaphoreCreateBinary();
    s_tx_evt = xSemaphoreCreateBinary();
    if (!s_rx_evt || !s_tx_evt) return -1;
    m80_usb_flow_init(&s_usb_flow, &s_port, CONFIG_M80_LINK_USB_TX_TIMEOUT_MS);
    if (board_usb_phy_select() != ESP_OK) return -1;   /* before TinyUSB's PHY driver takes the FSLS PHY */
    identity_init();
    ESP_LOGI(TAG, "\"%s\" / \"%s\", serial %s", CONFIG_M80_LINK_USB_MANUFACTURER, CONFIG_M80_LINK_USB_PRODUCT,
             s_serial);
    const tinyusb_config_t usb_cfg = {
        .device_descriptor = NULL,          /* esp_tinyusb's default (Kconfig), as is the configuration descriptor */
        .string_descriptor = s_strings,
        .string_descriptor_count = sizeof s_strings / sizeof s_strings[0],
        .external_phy = false,
    };
    if (tinyusb_driver_install(&usb_cfg) != ESP_OK) return -1;
    const tinyusb_config_cdcacm_t acm_cfg = {
        .usb_dev = TINYUSB_USBDEV_0,
        .cdc_port = ITF,
        .callback_rx = on_rx,
        .callback_line_state_changed = on_line_state,
    };
    return tusb_cdc_acm_init(&acm_cfg) == ESP_OK ? 0 : -1;
}

static int usb_read(const m80_transport_t *t, uint8_t *buf, size_t cap, uint32_t timeout_ms)
{
    (void)t;
    return m80_usb_flow_read(&s_usb_flow, buf, cap, timeout_ms);
}

static int usb_write(const m80_transport_t *t, const uint8_t *buf, size_t n)
{
    (void)t;
    return m80_usb_flow_write(&s_usb_flow, buf, n);
}

static const m80_transport_t s_usb = {
    .name = "usb-cdc",
    .open = usb_open,
    .read = usb_read,
    .write = usb_write,
};

const m80_transport_t *m80_transport_usb_cdc(void) { return &s_usb; }
const struct m80_usb_stats *m80_transport_usb_cdc_stats(void) { return &s_usb_flow.stats; }

#else

const m80_transport_t *m80_transport_usb_cdc(void) { return NULL; }
const struct m80_usb_stats *m80_transport_usb_cdc_stats(void) { return NULL; }

#endif

const m80_transport_t *m80_transport_default(void)
{
#if CONFIG_M80_LINK_TRANSPORT_USB_CDC
    return m80_transport_usb_cdc();
#else
    return m80_transport_uart();
#endif
}
