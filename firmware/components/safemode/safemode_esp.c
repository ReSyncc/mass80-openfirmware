/*
 * Safe mode, ESP-IDF glue (docs/contracts/safemode): the RTC boot record, the hardware behind the triggers, the
 * watchdogs, boot confirmation and every deliberate restart. The decision itself is safemode_core.c (host-tested).
 *
 * Nothing here may hang: safemode_early() runs before NVS, the display, the SD card, the USB PHY switch and TinyUSB.
 *   - M-Panel contacts (docs/contracts/hw-align "M-Panel trigger"): LDO channel 4 at 3.3 V (board_ldo_vo4_acquire --
 *     the pads' supply, and later the SD card's), then GPIO low-level (hal/gpio_ll.h) register access only, no
 *     driver: selects as outputs, the mux data pin as an input with its internal pull-down, as the vendor reads them.
 *     Failing to get the LDO means "not evaluated", never a hang.
 *   - The stored panel id (NVS safemode/panel_seen): read with safemode_nvs.c, which only reads the partition --
 *     never nvs_flash_init(), which may complete or erase half-written pages. Every error = "not armed". It is
 *     written only by a normal boot when it is confirmed (30 s healthy), together with the "late" sample.
 *   - Touch: the legacy I2C driver on I2C0 with a 20 ms transaction timeout, deleted again afterwards (the normal
 *     start-up installs it once more in board_touch_init_ex(), without another reset if this check left the
 *     controller running: safemode_touch_running()). After a power-on the controller is not reset (RSTN is only
 *     driven high): it has been starting since the plug went in. After any other reset it is reset through GPIO22
 *     (low 10 ms) right before it is first addressed. Then sm_finger_held() reads it every 20 ms: until its first
 *     valid report (at most 600 ms; on the unit, after a reset, it answers at once but its first valid report came
 *     ~1.6 s later -- 0.1.1's boot line, three boots), then a 1 s finger window, then the 1.5 s hold. Every failure
 *     means "not triggered". Every read whose outcome changed is kept (s_trace) for the "touch trace" lines and
 *     dbg.safemode "touch_trace".
 *   - USB (safemode_usb.c, docs/contracts/safemode "USB in safe mode"): esp_restart() on the P4 is a CPU reset that
 *     leaves the FSLS PHY mux, USB_OTG11 (TinyUSB's core, still connected) and the USB-Serial-JTAG as they were.
 *     safemode_early() first releases the connector unless it is in its power-on state, decides, and attaches the
 *     USB-Serial-JTAG again once the connector has been without a pull-up for SM_USB_GAP_MS, so the host sees it
 *     leave and arrive (layer (a)). Every deliberate restart releases it first (safemode_restart()). If safe mode then
 *     sees no host reset the console within SM_USB_HOST_WAIT_MS, it restarts once through the RTC watchdog's full
 *     reset with its decision in the RTC record (layer (b), safemode_escalate()).
 *
 * ROM download mode: not entered by the firmware. The force-download-boot flag (LP_SYSTEM_REG_SYS_CTRL_REG bit 2) does
 * nothing on esp_restart(): the P4 ROM decides the boot mode only from the latched strapping value (GPIO_STRAP_REG,
 * read in its main()), never from that bit, and a CPU reset does not latch the straps again -- on the unit,
 * REBOOT "bootloader" (flag + esp_restart()) simply booted m80fw again. The vendor's "Enter Flash Mode" instead hands
 * the connector to the USB-Serial-JTAG and lets the flashing tool reset the chip into the downloader over it (its
 * DTR/RTS reset); REBOOT "bootloader" and the Flash mode button do the same: safe mode with the console on the bus.
 * A flag left set by flash-1's REBOOT "bootloader" would turn the next *core* reset (e.g. the flashing tool's own
 * hard reset after flashing) into download mode again, so safemode_early() clears it.
 */
#include <inttypes.h>
#include <stdio.h>
#include <string.h>
#include "safemode.h"
#include "safemode_internal.h"
#include "safemode_nvs.h"
#include "m80_reg.h"
#include "board.h"
#include "driver/i2c.h"
#include "esp_app_desc.h"
#include "esp_attr.h"
#include "esp_log.h"
#include "esp_partition.h"
#include "esp_rom_sys.h"
#include "soc/reset_reasons.h"
#include "esp_system.h"
#include "esp_task_wdt.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "hal/gpio_ll.h"
#include "hal/wdt_hal.h"
#include "lvgl.h"
#include "nvs.h"
#include "soc/gpio_struct.h"
#include "soc/io_mux_reg.h"
#include "soc/lp_system_reg.h"
#include "soc/lp_system_struct.h"
#include "soc/rtc.h"

static const char *TAG = "safemode";

/* The unit's 2nd-stage bootloader starts the RTC watchdog (9 s, RESET_RTC) and ESP-IDF's start-up stops it again --
 * unless this option is set, in which case the app would have to feed it within 9 s of reset (re/FINDINGS.md 10.2 (g),
 * 10.3 row 15). m80fw arms its own RTC watchdog here instead. firmware/main/CMakeLists.txt refuses the option too. */
#if CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE
#error "CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE must stay off: the unit's bootloader arms a 9 s RTC watchdog"
#endif

#define PANEL_NVS_NS   "safemode"
#define PANEL_NVS_KEY  "panel_seen"

#define RWDT_TIMEOUT_MS  20000u   /* backstop behind the task / interrupt watchdogs */
#define RWDT_FEED_US     (1000 * 1000)
#define UI_ALIVE_MS      2000u    /* the UI heartbeat (500 ms) counts as alive this long */
#define TOUCH_I2C_TIMEOUT_MS 20

/* The boot record: RTC no-init memory (survives software, panic and watchdog resets; random after power loss). */
RTC_NOINIT_ATTR sm_record_t safemode_rtc;
static portMUX_TYPE s_lock = portMUX_INITIALIZER_UNLOCKED;   /* the record is written from several tasks */
static sm_result_t s_res;
static esp_reset_reason_t s_rst = ESP_RST_UNKNOWN;
static soc_reset_reason_t s_rst_raw;
static sm_reset_kind_t s_kind;
static bool s_fdl_cleared;               /* a stale force-download flag was found set and cleared */
static uint8_t s_touch_id[3];            /* FT5x06 0xA3 (chip), 0xA6 (firmware), 0xA8 (vendor), when it became ready */
static bool s_touch_ready;
static bool s_touch_opened;              /* the finger check brought the controller up (with or without a reset) */

static volatile bool s_confirmed;
static volatile uint32_t s_ui_beat_ms;
/* M-Panel diagnostics after the early sample (s_res.early): the late sample and the stored id now (s_lock) */
static sm_panel_sample_t s_late;
static int s_seen = -1;

static uint32_t now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }

/* The finger check's raw reads (for the next hardware session): every read whose outcome differs from the one before
 * -- answered or not, TD_STATUS, the identification registers -- with its time after the controller's reset was
 * released (or, without a reset, after the bus was set up); the first TOUCH_TRACE_MAX changes, and counts. */
#define TOUCH_TRACE_MAX 12
typedef struct {
    uint16_t ms;
    uint8_t ack, td, id[3];
} touch_trace_t;
static touch_trace_t s_trace[TOUCH_TRACE_MAX];
static uint8_t s_ntrace;
static uint16_t s_treads, s_tnacks;
static uint32_t s_topen_ms;

static void trace_read(uint32_t at, bool ack, uint8_t td, const uint8_t id[3])
{
    s_treads++;
    if (!ack) s_tnacks++;
    const touch_trace_t t = { .ms = (uint16_t)(at - s_topen_ms), .ack = ack, .td = ack ? td : 0,
                              .id = { ack ? id[0] : 0, ack ? id[1] : 0, ack ? id[2] : 0 } };
    if (s_ntrace) {
        const touch_trace_t *p = &s_trace[s_ntrace - 1];
        if (p->ack == t.ack && p->td == t.td && !memcmp(p->id, t.id, 3)) return;
    }
    if (s_ntrace < TOUCH_TRACE_MAX) s_trace[s_ntrace++] = t;
}

/* ------------------------------------------------------------------------------------------------ reset reason */
static const char *reset_text(esp_reset_reason_t r)
{
    switch (r) {
    case ESP_RST_POWERON: return "poweron";
    case ESP_RST_EXT: return "ext";
    case ESP_RST_SW: return "sw";
    case ESP_RST_PANIC: return "panic";
    case ESP_RST_INT_WDT: return "int_wdt";
    case ESP_RST_TASK_WDT: return "task_wdt";
    case ESP_RST_WDT: return "wdt";
    case ESP_RST_DEEPSLEEP: return "deepsleep";
    case ESP_RST_BROWNOUT: return "brownout";
    case ESP_RST_SDIO: return "sdio";
    case ESP_RST_USB: return "usb";
    case ESP_RST_JTAG: return "jtag";
    case ESP_RST_EFUSE: return "efuse";
    case ESP_RST_PWR_GLITCH: return "pwr_glitch";
    case ESP_RST_CPU_LOCKUP: return "cpu_lockup";
    default: return "unknown";
    }
}

/* Which resets leave the USB peripherals as they were (CPU and core resets: SOFTWARE / OTHER) and which reset the RTC
 * domain with them (soc/reset_reasons.h "System Reset"). */
static sm_reset_kind_t reset_kind(esp_reset_reason_t r, soc_reset_reason_t raw)
{
    if (r == ESP_RST_POWERON) return SM_RESET_POWER_ON;
    if (raw == RESET_REASON_SYS_RWDT) return SM_RESET_RTC_WDT;
    if (raw == RESET_REASON_SYS_BROWN_OUT || raw == RESET_REASON_SYS_SUPER_WDT || raw == RESET_REASON_CORE_PWR_GLITCH)
        return SM_RESET_FULL;
    if (r == ESP_RST_SW) return SM_RESET_SOFTWARE;   /* esp_reset_reason() reports panics/WDT panics separately */
    return SM_RESET_OTHER;
}

uint32_t safemode_boot_count(void) { return sm_record_valid(&safemode_rtc) ? safemode_rtc.boot_count : 0; }
const char *safemode_reset_reason(void) { return reset_text(s_rst); }
sm_reset_kind_t safemode_reset_kind(void) { return s_kind; }

/* ------------------------------------------------------------------------------------------------ RTC watchdog */
static wdt_hal_context_t s_rwdt = RWDT_HAL_CONTEXT_DEFAULT();
static portMUX_TYPE s_rwdt_lock = portMUX_INITIALIZER_UNLOCKED;

static void rwdt_arm(void)
{
    const uint32_t ticks = (uint32_t)((uint64_t)RWDT_TIMEOUT_MS * rtc_clk_slow_freq_get_hz() / 1000);
    portENTER_CRITICAL(&s_rwdt_lock);
    wdt_hal_init(&s_rwdt, WDT_RWDT, 0, false);
    wdt_hal_write_protect_disable(&s_rwdt);
    wdt_hal_config_stage(&s_rwdt, WDT_STAGE0, ticks, WDT_STAGE_ACTION_RESET_SYSTEM);
    wdt_hal_enable(&s_rwdt);
    wdt_hal_write_protect_enable(&s_rwdt);
    portEXIT_CRITICAL(&s_rwdt_lock);
}

void safemode_rwdt_feed(void)
{
    portENTER_CRITICAL(&s_rwdt_lock);
    wdt_hal_write_protect_disable(&s_rwdt);
    wdt_hal_feed(&s_rwdt);
    wdt_hal_write_protect_enable(&s_rwdt);
    portEXIT_CRITICAL(&s_rwdt_lock);
}

static void rwdt_feed_cb(void *arg)
{
    (void)arg;
    safemode_rwdt_feed();
    sm_usb_poll();                             /* normal start: note when (if) a host enumerated the console */
}

/* ------------------------------------------------------------------------------------------------ trigger hardware */
static uint32_t hw_now(void *ctx) { (void)ctx; return now_ms(); }
static void hw_sleep(void *ctx, uint32_t ms)
{
    (void)ctx;
    /* the USB-Serial-JTAG goes back on the connector as soon as its gap is over, while the checks run: by the end of
     * the finger window a host has enumerated it and the boot line reaches the console */
    if (sm_usb_gap_left_ms() == 0) sm_usb_attach();
    if (ms <= 10) {                             /* the M-Panel sample spacing: exact, a busy wait of 10 ms */
        esp_rom_delay_us(ms * 1000);
        return;
    }
    const uint32_t t0 = now_ms();               /* at least `ms`: a 1-tick delay can end right after it started */
    do vTaskDelay(1);
    while (now_ms() - t0 < ms);
}

/* Power the contacts (LDO channel 4) and set the pins up the vendor's way. GPIO register access only. */
static bool hw_pogo_power(void *ctx)
{
    (void)ctx;
    static const int sel[3] = { BOARD_POGO_S0_GPIO, BOARD_POGO_S1_GPIO, BOARD_POGO_S2_GPIO };
    if (board_ldo_vo4_acquire() != ESP_OK) return false;
    for (int i = 0; i < 3; i++) {                  /* IO MUX -> GPIO; selects as plain push-pull outputs */
        gpio_ll_func_sel(&GPIO, sel[i], PIN_FUNC_GPIO);
        gpio_ll_matrix_out_default(&GPIO, sel[i]);
        gpio_ll_pullup_dis(&GPIO, sel[i]);
        gpio_ll_pulldown_dis(&GPIO, sel[i]);
        gpio_ll_output_enable(&GPIO, sel[i]);
    }
    gpio_ll_func_sel(&GPIO, BOARD_POGO_MUX_GPIO, PIN_FUNC_GPIO);
    gpio_ll_output_disable(&GPIO, BOARD_POGO_MUX_GPIO);
    gpio_ll_pullup_dis(&GPIO, BOARD_POGO_MUX_GPIO);
    gpio_ll_pulldown_en(&GPIO, BOARD_POGO_MUX_GPIO);      /* as both vendor builds configure it */
    gpio_ll_input_enable(&GPIO, BOARD_POGO_MUX_GPIO);
    return true;
}

static uint8_t hw_pogo(void *ctx)
{
    (void)ctx;
    static const int sel[3] = { BOARD_POGO_S0_GPIO, BOARD_POGO_S1_GPIO, BOARD_POGO_S2_GPIO };
    uint8_t v = 0;
    for (int ch = 0; ch < 8; ch++) {
        for (int i = 0; i < 3; i++) gpio_ll_set_level(&GPIO, sel[i], (ch >> i) & 1);
        esp_rom_delay_us(20);                  /* mux settling, as board_pogo.c */
        if (gpio_ll_get_level(&GPIO, BOARD_POGO_MUX_GPIO)) v |= (uint8_t)(1u << ch);
    }
    return v;
}

/* The stored panel id, straight from the partition (safemode_nvs.c: read-only); < 0 for none and for any error. */
static bool nvs_part_read(void *ctx, uint32_t off, void *buf, size_t n)
{
    return esp_partition_read((const esp_partition_t *)ctx, off, buf, n) == ESP_OK;
}

static int hw_panel_seen(void *ctx)
{
    (void)ctx;
    static uint8_t page[SM_NVS_PAGE_SIZE];         /* not on the main task's stack */
    const esp_partition_t *part = esp_partition_find_first(ESP_PARTITION_TYPE_DATA, ESP_PARTITION_SUBTYPE_DATA_NVS,
                                                           "nvs");
    if (!part) return -1;
    uint8_t v;
    const sm_nvs_status_t st = sm_nvs_get_u8(nvs_part_read, (void *)part, part->size, page, PANEL_NVS_NS,
                                             PANEL_NVS_KEY, &v);
    if (st == SM_NVS_READ_ERROR) ESP_LOGW(TAG, "NVS partition unreadable: M-Panel trigger not armed");
    return st == SM_NVS_FOUND ? v : -1;
}

/* FT5x06 RSTN (GPIO22, active low): pulsed before the controller is first addressed, as its driver does at init. Returns
 * right after the release: sm_finger_held() counts from here and waits for the first valid report itself. */
static void touch_reset_pulse(void)
{
    gpio_ll_set_level(&GPIO, BOARD_TOUCH_RST_GPIO, 0);    /* latch first: low the moment the pin becomes an output */
    gpio_ll_func_sel(&GPIO, BOARD_TOUCH_RST_GPIO, PIN_FUNC_GPIO);
    gpio_ll_matrix_out_default(&GPIO, BOARD_TOUCH_RST_GPIO);
    gpio_ll_output_enable(&GPIO, BOARD_TOUCH_RST_GPIO);
    esp_rom_delay_us(SM_TOUCH_RESET_MS * 1000);
    gpio_ll_set_level(&GPIO, BOARD_TOUCH_RST_GPIO, 1);
}

static bool hw_touch_open(void *ctx, bool reset)
{
    (void)ctx;
    const i2c_config_t cfg = {
        .mode = I2C_MODE_MASTER,
        .sda_io_num = BOARD_TOUCH_SDA_GPIO,
        .scl_io_num = BOARD_TOUCH_SCL_GPIO,
        .sda_pullup_en = GPIO_PULLUP_ENABLE,
        .scl_pullup_en = GPIO_PULLUP_ENABLE,
        .master.clk_speed = BOARD_TOUCH_I2C_HZ,
    };
    if (i2c_param_config(BOARD_TOUCH_I2C_PORT, &cfg) != ESP_OK) return false;
    if (i2c_driver_install(BOARD_TOUCH_I2C_PORT, I2C_MODE_MASTER, 0, 0, 0) != ESP_OK) return false;
    s_touch_opened = true;
    if (!reset) {
        /* power-on: the controller has been powered -- starting and calibrating -- since the plug went in,
         * about 1.6 s before app_main on the unit; a reset now would start that over (on the unit its first report
         * came ~1.6 s after the reset). RSTN is only driven high, never low: released, as it may have floated. */
        gpio_ll_set_level(&GPIO, BOARD_TOUCH_RST_GPIO, 1);
        gpio_ll_func_sel(&GPIO, BOARD_TOUCH_RST_GPIO, PIN_FUNC_GPIO);
        gpio_ll_matrix_out_default(&GPIO, BOARD_TOUCH_RST_GPIO);
        gpio_ll_output_enable(&GPIO, BOARD_TOUCH_RST_GPIO);
    } else {
        touch_reset_pulse();
    }
    s_topen_ms = now_ms();
    return true;
}

static bool touch_regs(uint8_t reg, uint8_t *buf, size_t n)
{
    return i2c_master_write_read_device(BOARD_TOUCH_I2C_PORT, BOARD_TOUCH_I2C_ADDR, &reg, 1, buf, n,
                                        pdMS_TO_TICKS(TOUCH_I2C_TIMEOUT_MS)) == ESP_OK;
}

/* An identification register that is set: its firmware runs (before that the FT5x06 reads 0x00 everywhere). */
static bool touch_id_set(uint8_t v) { return v != 0x00 && v != 0xFF; }

/* One read: TD_STATUS (0x02, touches 0..5), and until it has started its identification registers 0xA3..0xA8 (chip id
 * 0xA3, firmware id 0xA6, vendor id 0xA8). Two I2C transactions at most, each bounded by TOUCH_I2C_TIMEOUT_MS. */
static bool hw_touch_read(void *ctx, sm_touch_sample_t *s)
{
    (void)ctx;
    uint8_t st[3];                             /* DEVICE_MODE, GEST_ID, TD_STATUS */
    static const uint8_t none[3];
    const uint32_t at = now_ms();
    if (!touch_regs(0x00, st, sizeof st)) {
        trace_read(at, false, 0, none);
        return false;
    }
    const uint8_t n = st[2] & 0x0F;
    s->points = n <= 5 ? n : -1;
    uint8_t ids[3] = { s_touch_id[0], s_touch_id[1], s_touch_id[2] };
    if (!s_touch_ready) {
        uint8_t id[6];                         /* 0xA3 chip .. 0xA8 vendor */
        if (touch_regs(0xA3, id, sizeof id)) {
            ids[0] = id[0];
            ids[1] = id[3];
            ids[2] = id[5];
            if (touch_id_set(id[0]) || touch_id_set(id[3]) || touch_id_set(id[5])) {
                s_touch_ready = true;
                memcpy(s_touch_id, ids, sizeof s_touch_id);
            }
        }
    }
    trace_read(at, true, st[2], ids);
    s->ready = s_touch_ready;
    return true;
}

static void hw_touch_close(void *ctx)
{
    (void)ctx;
    i2c_driver_delete(BOARD_TOUCH_I2C_PORT);
}

static sm_hw_t hw_callbacks(void)
{
    const sm_hw_t hw = {
        .now_ms = hw_now, .sleep_ms = hw_sleep, .pogo_power = hw_pogo_power, .read_pogo = hw_pogo,
        .panel_seen = hw_panel_seen, .touch_open = hw_touch_open, .touch_read = hw_touch_read,
        .touch_close = hw_touch_close,
    };
    return hw;
}

/* The four M-Panel values, as control.INFO "panel" reports them (start-up log and again at confirmation). */
static void log_panel(const char *when)
{
    char early[40], late[40], seen[8];
    portENTER_CRITICAL(&s_lock);
    const sm_panel_sample_t l = s_late;
    const int st = s_seen;
    portEXIT_CRITICAL(&s_lock);
    ESP_LOGI(TAG, "M-Panel %s: early %s, late %s, seen %s, armed %s", when, sm_panel_text(&s_res.early, early, sizeof early),
             sm_panel_text(&l, late, sizeof late), sm_seen_text(st, seen, sizeof seen), sm_panel_armed(st) ? "yes" : "no");
}

/* ------------------------------------------------------------------------------------------------ boot */
/* The finger check's timing, after the boot line's closing parenthesis (parsers of the older line still match it):
 * when the controller gave its first valid report and when the finger was first seen, both in ms after its reset was
 * released, and its identification registers (chip/firmware/vendor). Short: the link's log capture keeps 180 bytes of
 * a line, and the whole boot line fits (the window length is in dbg.safemode). */
static const char *touch_suffix(char *buf, size_t n)
{
    if (s_res.touch == SM_TOUCH_NOT_CHECKED || s_res.touch == SM_TOUCH_NO_CONTROLLER) {
        snprintf(buf, n, "%s", s_res.touch == SM_TOUCH_NO_CONTROLLER && !s_res.touch_reset ? "; touch not reset" : "");
        return buf;
    }
    char ready[16] = "none", finger[16] = "-", chip[24] = "";
    if (s_res.touch_ready_ms >= 0) snprintf(ready, sizeof ready, "%" PRId32 " ms", s_res.touch_ready_ms);
    if (s_res.touch_finger_ms >= 0) snprintf(finger, sizeof finger, "%" PRId32 " ms", s_res.touch_finger_ms);
    if (s_touch_ready) snprintf(chip, sizeof chip, ", id %02X/%02X/%02X", s_touch_id[0], s_touch_id[1], s_touch_id[2]);
    snprintf(buf, n, "; touch first report %s, finger %s%s%s", ready, finger, chip, s_res.touch_reset ? "" : ", not reset");
    return buf;
}

/* The finger check's raw reads (s_trace): "touch trace, ms after reset (or: not reset): <ms> <TD_STATUS> <ids>, ...,
 * <ms> nack, ...; <reads> reads, <nacks> no answer" -- every read whose outcome differed from the one before, at most
 * TRACE_PER_LINE per line (the link's log capture keeps 180 bytes of a line), continued as "touch trace, more: ...". */
#define TRACE_PER_LINE 6
static void log_touch_trace(void)
{
    if (s_res.touch == SM_TOUCH_NOT_CHECKED || !s_touch_opened) return;
    for (unsigned from = 0; from < s_ntrace || from == 0; from += TRACE_PER_LINE) {
        char line[160];
        size_t at = 0;
        line[0] = 0;
        for (unsigned i = from; i < s_ntrace && i < from + TRACE_PER_LINE; i++) {
            const touch_trace_t *t = &s_trace[i];
            int w = t->ack ? snprintf(line + at, sizeof line - at, "%s%u %02X %02X%02X%02X", i > from ? ", " : "",
                                      (unsigned)t->ms, t->td, t->id[0], t->id[1], t->id[2])
                           : snprintf(line + at, sizeof line - at, "%s%u nack", i > from ? ", " : "", (unsigned)t->ms);
            if (w > 0) at += (size_t)w < sizeof line - at ? (size_t)w : sizeof line - at - 1;
        }
        const bool last = from + TRACE_PER_LINE >= s_ntrace;
        ESP_LOGI(TAG, "touch trace, %s: %s%s%u reads, %u no answer%s", from ? "more" : s_res.touch_reset ? "ms after reset"
                 : "ms, not reset", line, s_ntrace ? "; " : "", (unsigned)s_treads, (unsigned)s_tnacks,
                 last ? "" : " (so far)");
        if (last) break;
    }
}

static void log_boot_line(void)
{
    char suffix[128];
    ESP_LOGI(TAG, "boot: reset %s, record %s, failed starts %u%s -> %s (M-Panel 0x%02X, %" PRIu32 " ms; touch %s, %"
             PRIu32 " ms)%s", reset_text(s_rst), s_res.record_valid ? "kept" : "new", (unsigned)s_res.failed_starts,
             s_res.bypassed ? ", checks skipped (start normally)" : "", sm_reason_id(s_res.reason), s_res.pogo,
             s_res.panel_ms, sm_touch_id(s_res.touch), s_res.touch_ms, touch_suffix(suffix, sizeof suffix));
}

/* What the connector looked like at start-up and what this boot did about it (docs/contracts/safemode "USB in safe
 * mode"): one line on the console and in the link's log capture, which keeps LOGFWD_MSG_MAX (180) bytes of a message
 * -- the notes after the action ("; after a full reset (layer b)", "; stale force-download flag cleared") go on a line
 * of their own, "USB at start-up, also: ...", when the one line would be longer. */
#define USB_LINE_MAX 180
static void log_usb_line(void)
{
    const sm_usb_info_t u = sm_usb_info();
    char action[64], line[200], notes[80];
    if (!u.acted) snprintf(action, sizeof action, "untouched");
    else if (u.attached) snprintf(action, sizeof action, "released, USB-Serial-JTAG attached %" PRIu32 " ms later", u.gap_ms);
    else snprintf(action, sizeof action, "released");
    snprintf(notes, sizeof notes, "%s%s", s_res.escalated ? "; after a full reset (layer b)" : "",
             s_fdl_cleared ? "; stale force-download flag cleared" : "");
    const int n = snprintf(line, sizeof line, "USB at start-up: %s (USB_CTRL %" PRIu32 ", USJ CONF0 0x%04" PRIX32
                           ", OTG11 %s, DCTL 0x%08" PRIX32 ", OTG_CONF 0x%05" PRIX32 ") -> %s", sm_usb_found_id(u.found),
                           u.usb_ctrl, u.usj_conf0, u.otg_clock ? "on" : "off", u.otg_dctl, u.otg_conf, action);
    if (n > 0 && (size_t)n + strlen(notes) <= USB_LINE_MAX) {
        ESP_LOGI(TAG, "%s%s", line, notes);
    } else {
        ESP_LOGI(TAG, "%s", line);
        if (notes[0]) ESP_LOGI(TAG, "USB at start-up, also: %s", notes + 2);
    }
    if (s_res.escalated)                       /* why the previous boot restarted: its own line was never seen */
        ESP_LOGI(TAG, "USB: this start follows layer (b): the previous boot attached the console again, no host reset "
                 "it within %u ms, so it restarted through the RTC watchdog", (unsigned)SM_USB_HOST_WAIT_MS);
}

void safemode_early(void)
{
    sm_usb_early();                            /* the connector: released now unless it is as at power-on */
    if (REG_GET_BIT(LP_SYSTEM_REG_SYS_CTRL_REG, LP_SYSTEM_REG_FORCE_DOWNLOAD_BOOT)) {
        REG_CLR_BIT(LP_SYSTEM_REG_SYS_CTRL_REG, LP_SYSTEM_REG_FORCE_DOWNLOAD_BOOT);   /* see the header comment */
        s_fdl_cleared = true;
    }
    rwdt_arm();
    s_rst = esp_reset_reason();
    s_rst_raw = esp_rom_get_reset_reason(0);
    s_kind = reset_kind(s_rst, s_rst_raw);
    const sm_hw_t hw = hw_callbacks();
    sm_decide(&safemode_rtc, s_kind, &hw, &s_res);             /* no other task touches the record yet */
    s_seen = s_res.panel_seen;
    sm_usb_attach_after_gap();                 /* usually done already, during the finger window (hw_sleep) */
    log_boot_line();
    log_touch_trace();
    log_panel("at start-up");
    log_usb_line();
    if (s_res.record_lost)
        ESP_LOGW(TAG, "an RTC-watchdog reset and no boot record: safe mode, in case it was the safe-mode USB reset");

    if (s_res.reason == SM_REASON_NONE) {
        static esp_timer_handle_t feeder;
        const esp_timer_create_args_t args = { .callback = rwdt_feed_cb, .name = "sm_rwdt" };
        if (esp_timer_create(&args, &feeder) != ESP_OK || esp_timer_start_periodic(feeder, RWDT_FEED_US) != ESP_OK)
            ESP_LOGE(TAG, "cannot feed the RTC watchdog: it will reset the chip");
        return;
    }
    portENTER_CRITICAL(&s_lock);
    sm_record_note_safe_entry(&safemode_rtc);
    portEXIT_CRITICAL(&s_lock);
    safemode_run(&s_res);
}

/* The three lines above once more, for the link's log capture (logfwd_start(), services/logfwd.c, which keeps them out
 * of the console): it can only start after the decision, so it would never see them otherwise. The same statements as
 * in safemode_early(): change both together (tests/test_m80fw_diag.py compares the console's lines with the forwarded
 * ones). */
void safemode_log_boot_lines(void)
{
    log_boot_line();
    log_touch_trace();
    log_panel("at start-up");
    log_usb_line();
}

bool safemode_touch_running(void)
{
    return s_touch_opened && s_res.touch_ready_ms >= 0 && s_res.touch != SM_TOUCH_LOST &&
           s_res.touch != SM_TOUCH_TIMEOUT && s_res.touch != SM_TOUCH_NO_CONTROLLER;
}

bool safemode_lift_first(void) { return s_res.lift_first; }

/* ------------------------------------------------------------------------------------------------ restarts */
/* The start-up screen's restart look for the mode ("RESTARTING", "RESTARTING IN SAFE MODE" -- the home hold too --,
 * "RESTARTING IN FLASH MODE"; components/boot, boot.h): a weak reference, so safemode does not depend on it. It returns
 * at once where there is no start-up screen -- safe mode's own restarts (Leave flash mode) -- and otherwise within its
 * bound; panics and watchdog resets never come through here. */
extern void boot_restarting(safemode_restart_t mode, uint32_t wait_ms) __attribute__((weak));
#define RESTART_LOOK_WAIT_MS 300

void safemode_restart(safemode_restart_t mode)
{
    portENTER_CRITICAL(&s_lock);
    if (mode == SAFEMODE_RESTART_NORMAL) sm_record_expect_restart(&safemode_rtc);
    else if (mode == SAFEMODE_RESTART_HOME_HOLD) sm_record_request_home_hold(&safemode_rtc);
    else sm_record_request_safe(&safemode_rtc, mode == SAFEMODE_RESTART_BOOTLOADER);
    portEXIT_CRITICAL(&s_lock);
    ESP_LOGW(TAG, "restart (%s)", mode == SAFEMODE_RESTART_SAFE ? "into safe mode"
                                  : mode == SAFEMODE_RESTART_HOME_HOLD ? "into safe mode: home hold"
                                  : mode == SAFEMODE_RESTART_BOOTLOADER ? "into flash mode: safe mode, USB console for "
                                                                          "the flashing tool" : "normal");
    if (boot_restarting) boot_restarting(mode, RESTART_LOOK_WAIT_MS);
    /* the connector without a pull-up from here until the next boot attaches the USB-Serial-JTAG: the host sees the
     * link port go (no ROM download flag: it does nothing on this chip, see the header comment). After the restart
     * look, so the gap the next boot measures starts here, as without a start-up screen. */
    sm_usb_release();
    esp_restart();
}

void safemode_start_normally(void)
{
    portENTER_CRITICAL(&s_lock);
    sm_record_start_normally(&safemode_rtc, s_res.reason);
    portEXIT_CRITICAL(&s_lock);
    ESP_LOGW(TAG, "start normally: restarting without the safe-mode checks for one boot");
    esp_restart();
}

/* Layer (b): the USB-Serial-JTAG was attached again but no host reset it. Restart once through the RTC watchdog's full
 * reset (stage action RESET_RTC, reset cause 0x10, which also resets the RTC domain: the PHY mux, the USB clock and
 * reset controls) after taking the console off the bus for SM_USB_GAP_MS, so that it arrives as after power-on. The
 * decision travels in the RTC record (sm_record_escalate); the next boot cannot escalate again. */
void safemode_escalate(bool flash)
{
    sm_result_t carried = s_res;
    if (flash) carried.flash = true;           /* the flash-mode screen is up: come back to it */
    portENTER_CRITICAL(&s_lock);
    sm_record_escalate(&safemode_rtc, &carried);
    portEXIT_CRITICAL(&s_lock);
    ESP_LOGW(TAG, "USB: no host reset the console within %u ms: one full reset (RTC watchdog) to put the USB back as "
                  "at power-on", (unsigned)SM_USB_HOST_WAIT_MS);
    sm_usb_release();
    for (uint32_t t0 = now_ms(); now_ms() - t0 < SM_USB_GAP_MS;) {
        esp_task_wdt_reset();
        safemode_rwdt_feed();
        vTaskDelay(pdMS_TO_TICKS(50));
    }
    const uint32_t ticks = (uint32_t)((uint64_t)10 * rtc_clk_slow_freq_get_hz() / 1000);   /* 10 ms */
    portENTER_CRITICAL(&s_rwdt_lock);
    wdt_hal_init(&s_rwdt, WDT_RWDT, 0, false);
    wdt_hal_write_protect_disable(&s_rwdt);
    wdt_hal_config_stage(&s_rwdt, WDT_STAGE0, ticks, WDT_STAGE_ACTION_RESET_RTC);
    wdt_hal_enable(&s_rwdt);
    wdt_hal_write_protect_enable(&s_rwdt);
    portEXIT_CRITICAL(&s_rwdt_lock);
    for (;;) {
        esp_task_wdt_reset();                  /* the task watchdog must not panic first: the RWDT ends this */
        vTaskDelay(1);
    }
}

/* ------------------------------------------------------------------------------------------------ normal operation */
/* UI task heartbeat: an LVGL timer (runs on the LVGL task), subscribed to the task watchdog on its first run. */
static void ui_beat(lv_timer_t *t)
{
    (void)t;
    static bool subscribed;
    if (!subscribed) {
        subscribed = true;
        if (esp_task_wdt_add(NULL) == ESP_OK) ESP_LOGI(TAG, "task watchdog: UI task subscribed");
    }
    esp_task_wdt_reset();
    s_ui_beat_ms = now_ms();
    SAFEMODE_DEBUG_POINT(SAFEMODE_DBG_UI_TASK);
}

static void ui_phase(m80_link_t *link)
{
    (void)link;
    lv_timer_create(ui_beat, 500, NULL);
}
M80_INIT(safemode_ui_beat, M80_PHASE_UI, 900, ui_phase);

/* At confirmation, on its own short-lived task: the late M-Panel sample (the vendor's conditions: LDO 4 long on) and
 * arming -- this boot's early sample is written to NVS safemode/panel_seen if it was stable, not 0xFF, and differs
 * from what is stored (docs/contracts/hw-align "Self-arming"). */
static void confirm_task(void *arg)
{
    (void)arg;
    const sm_hw_t hw = hw_callbacks();
    sm_panel_sample_t late;
    sm_panel_sample(&hw, &late);
    int stored = -1;
    nvs_handle_t h;
    esp_err_t err = nvs_open(PANEL_NVS_NS, NVS_READONLY, &h);    /* read first: no namespace created needlessly */
    if (err == ESP_OK) {
        uint8_t v;
        if (nvs_get_u8(h, PANEL_NVS_KEY, &v) == ESP_OK) stored = v;
        nvs_close(h);
    }
    uint8_t arm;
    if (sm_panel_arm_value(&s_res.early, stored, &arm)) {
        char was[8];
        err = nvs_open(PANEL_NVS_NS, NVS_READWRITE, &h);
        if (err == ESP_OK) {
            err = nvs_set_u8(h, PANEL_NVS_KEY, arm);
            if (err == ESP_OK) err = nvs_commit(h);
            nvs_close(h);
        }
        if (err == ESP_OK) {
            ESP_LOGI(TAG, "M-Panel trigger armed: panel_seen 0x%02X (was %s)", arm, sm_seen_text(stored, was, sizeof was));
            stored = arm;
        } else {
            ESP_LOGW(TAG, "M-Panel id not stored (%s)", esp_err_to_name(err));
        }
    }
    portENTER_CRITICAL(&s_lock);
    s_late = late;
    s_seen = stored;
    portEXIT_CRITICAL(&s_lock);
    log_panel("at confirmation");
    vTaskDelete(NULL);
}

/* Link task heartbeat (an M80_TICK runs on it) and boot confirmation. */
static void link_tick(m80_link_t *link, uint32_t now)
{
    (void)link;
    static bool subscribed;
    if (!subscribed) {
        subscribed = true;
        if (esp_task_wdt_add(NULL) == ESP_OK) ESP_LOGI(TAG, "task watchdog: link task subscribed");
    }
    esp_task_wdt_reset();
    SAFEMODE_DEBUG_POINT(SAFEMODE_DBG_LINK_TASK);
    const uint32_t ui = s_ui_beat_ms;
    if (!s_confirmed && now >= SM_CONFIRM_MS && ui != 0 && now - ui <= UI_ALIVE_MS) {
        portENTER_CRITICAL(&s_lock);
        sm_record_confirm(&safemode_rtc);
        portEXIT_CRITICAL(&s_lock);
        s_confirmed = true;
        ESP_LOGI(TAG, "boot confirmed (%" PRIu32 " s healthy: UI and link tasks alive)", now / 1000);
        /* the late sample and the NVS write take ~50 ms: not on the link task */
        if (xTaskCreate(confirm_task, "sm_confirm", 4096, NULL, 1, NULL) != pdPASS)
            ESP_LOGW(TAG, "no task for the M-Panel late sample / arming");
    }
}
M80_TICK(safemode_link_beat, 0, link_tick);

/* GET dbg.safemode: what this boot decided and the record (tests, diagnostics). */
static int get_dbg(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_text(&r->w, "reason", sm_reason_id(s_res.reason));
    m80_cbor_kv_uint(&r->w, "failed_starts", s_res.failed_starts);
    m80_cbor_kv_uint(&r->w, "boot_count", safemode_boot_count());
    m80_cbor_kv_bool(&r->w, "confirmed", s_confirmed);
    m80_cbor_kv_bool(&r->w, "record_valid", s_res.record_valid);
    m80_cbor_kv_bool(&r->w, "bypassed", s_res.bypassed);
    m80_cbor_kv_text(&r->w, "reset_reason", reset_text(s_rst));
    m80_cbor_kv_uint(&r->w, "pogo", s_res.pogo);
    m80_cbor_kv_text(&r->w, "touch", sm_touch_id(s_res.touch));
    m80_cbor_kv_uint(&r->w, "panel_ms", s_res.panel_ms);
    m80_cbor_kv_uint(&r->w, "touch_ms", s_res.touch_ms);
    /* the finger check's timing (ms after the controller's reset was released; null = never) and its window */
    m80_cbor_put_text(&r->w, "touch_ready_ms");
    if (s_res.touch_ready_ms >= 0) m80_cbor_put_uint(&r->w, (uint64_t)s_res.touch_ready_ms);
    else m80_cbor_put_null(&r->w);
    m80_cbor_put_text(&r->w, "touch_finger_ms");
    if (s_res.touch_finger_ms >= 0) m80_cbor_put_uint(&r->w, (uint64_t)s_res.touch_finger_ms);
    else m80_cbor_put_null(&r->w);
    m80_cbor_kv_uint(&r->w, "touch_window_ms", SM_TOUCH_WINDOW_MS);
    m80_cbor_put_text(&r->w, "touch_id");                      /* [chip 0xA3, firmware 0xA6, vendor 0xA8] or null */
    if (s_touch_ready) {
        m80_cbor_array_begin(&r->w);
        for (int i = 0; i < 3; i++) m80_cbor_put_uint(&r->w, s_touch_id[i]);
        m80_cbor_array_end(&r->w);
    } else {
        m80_cbor_put_null(&r->w);
    }
    /* the finger check's raw reads (see log_touch_trace): [ms, answered, TD_STATUS, chip, firmware, vendor] per change */
    m80_cbor_kv_bool(&r->w, "touch_reset", s_res.touch_reset);
    m80_cbor_kv_uint(&r->w, "touch_reads", s_treads);
    m80_cbor_kv_uint(&r->w, "touch_nacks", s_tnacks);
    m80_cbor_put_text(&r->w, "touch_trace");
    m80_cbor_array_begin(&r->w);
    for (unsigned i = 0; i < s_ntrace; i++) {
        const touch_trace_t *t = &s_trace[i];
        m80_cbor_array_begin(&r->w);
        m80_cbor_put_uint(&r->w, t->ms);
        m80_cbor_put_bool(&r->w, t->ack);
        m80_cbor_put_uint(&r->w, t->td);
        for (int k = 0; k < 3; k++) m80_cbor_put_uint(&r->w, t->id[k]);
        m80_cbor_array_end(&r->w);
    }
    m80_cbor_array_end(&r->w);
    m80_cbor_kv_uint(&r->w, "safe_entries", sm_record_valid(&safemode_rtc) ? safemode_rtc.safe_entries : 0);
    m80_cbor_kv_uint(&r->w, "reset_raw", (uint64_t)s_rst_raw);
    m80_cbor_kv_bool(&r->w, "escalated", s_res.escalated);
    m80_cbor_kv_bool(&r->w, "lift_first", s_res.lift_first);
    safemode_home_dbg(&r->w);                                  /* trigger 5 (safemode_home.c) */
    m80_cbor_kv_bool(&r->w, "force_download_cleared", s_fdl_cleared);
    /* the USB connector at start-up and what this boot did (docs/contracts/safemode "USB in safe mode") */
    sm_usb_poll();
    const sm_usb_info_t u = sm_usb_info();
    m80_cbor_put_text(&r->w, "usb");
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_text(&r->w, "found", sm_usb_found_id(u.found));
    m80_cbor_kv_uint(&r->w, "usb_ctrl", u.usb_ctrl);
    m80_cbor_kv_uint(&r->w, "usj_conf0", u.usj_conf0);
    m80_cbor_kv_bool(&r->w, "otg_clock", u.otg_clock);
    m80_cbor_kv_uint(&r->w, "otg_dctl", u.otg_dctl);
    m80_cbor_kv_uint(&r->w, "otg_conf", u.otg_conf);
    m80_cbor_kv_bool(&r->w, "acted", u.acted);
    m80_cbor_kv_uint(&r->w, "gap_ms", u.gap_ms);
    m80_cbor_put_text(&r->w, "host_ms");                       /* first bus reset after the attach; null = none seen */
    if (u.host_ms >= 0) m80_cbor_put_uint(&r->w, (uint64_t)u.host_ms);
    else m80_cbor_put_null(&r->w);
    m80_cbor_kv_text(&r->w, "layer", s_res.escalated ? "b" : u.acted ? "a" : "-");
    m80_cbor_map_end(&r->w);
    m80_cbor_map_end(&r->w);
    return 0;
}
M80_SETTING(safemode_dbg_key, .key = "dbg.safemode", .get = get_dbg);

/* control.INFO "panel": {"early", "late", "seen": uint|null, "armed": bool} (null = not sampled, unstable or
 * unreadable / nothing stored). */
static void put_sample(m80_cbor_writer_t *w, const char *key, const sm_panel_sample_t *s)
{
    m80_cbor_put_text(w, key);
    if (s->state == SM_PANEL_STABLE) m80_cbor_put_uint(w, s->value);
    else m80_cbor_put_null(w);
}

void safemode_info_panel(m80_cbor_writer_t *w)
{
    portENTER_CRITICAL(&s_lock);
    const sm_panel_sample_t late = s_late;
    const int seen = s_seen;
    portEXIT_CRITICAL(&s_lock);
    m80_cbor_put_text(w, "panel");
    m80_cbor_map_begin(w);
    put_sample(w, "early", &s_res.early);
    put_sample(w, "late", &late);
    m80_cbor_put_text(w, "seen");
    if (seen >= 0) m80_cbor_put_uint(w, (uint64_t)seen);
    else m80_cbor_put_null(w);
    m80_cbor_kv_bool(w, "armed", sm_panel_armed(seen));
    m80_cbor_map_end(w);
}

/* SET dbg.safemode_panel {"forget": true}: erase the stored panel id (disarms trigger 3 until a later confirmed boot
 * with a panel arms it again). Normal boots only (there is no link in safe mode). */
static int set_dbg_panel(void *ctx, const m80_msg_t *m, m80_cbor_item_t v, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_item_t x;
    bool forget;
    if (m80_cbor_type(v) != M80_CBOR_MAP || !m80_cbor_map_get(v, "forget", &x) || !m80_cbor_get_bool(x, &forget)) {
        r->err_msg = "forget: bool expected";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (!forget) return 0;
    nvs_handle_t h;
    esp_err_t err = nvs_open(PANEL_NVS_NS, NVS_READONLY, &h);
    if (err == ESP_OK) {                           /* the namespace exists: erase the key for real */
        nvs_close(h);
        err = nvs_open(PANEL_NVS_NS, NVS_READWRITE, &h);
        if (err == ESP_OK) {
            err = nvs_erase_key(h, PANEL_NVS_KEY);
            if (err == ESP_ERR_NVS_NOT_FOUND) err = ESP_OK;
            if (err == ESP_OK) err = nvs_commit(h);
            nvs_close(h);
        }
    } else if (err == ESP_ERR_NVS_NOT_FOUND) {
        err = ESP_OK;                              /* nothing was ever stored */
    }
    if (err != ESP_OK) {
        r->err_msg = esp_err_to_name(err);
        return M80_ERR_INTERNAL;
    }
    portENTER_CRITICAL(&s_lock);
    s_seen = -1;
    portEXIT_CRITICAL(&s_lock);
    ESP_LOGW(TAG, "M-Panel trigger disarmed: panel_seen erased");
    return 0;
}
M80_SETTING(safemode_dbg_panel_key, .key = "dbg.safemode_panel", .set = set_dbg_panel);

/* ------------------------------------------------------------------------------------------------ test builds */
#if CONFIG_M80_SAFEMODE_DEBUG
#define SAFEMODE_DBG_MAGIC 0x44424721u            /* emu/harness.py Mass80.inject() writes this record */
typedef struct {
    uint32_t magic, stage, action, count;          /* action: 1 abort, 2 hang, 3 hang with interrupts off */
} safemode_dbg_t;
RTC_NOINIT_ATTR safemode_dbg_t safemode_dbg;

void safemode_debug_point(int stage)
{
    if (safemode_dbg.magic != SAFEMODE_DBG_MAGIC || safemode_dbg.stage != (uint32_t)stage || !safemode_dbg.count)
        return;
    safemode_dbg.count--;
    const uint32_t action = safemode_dbg.action;
    ESP_LOGW(TAG, "debug hook: %s at stage %d (%" PRIu32 " more armed)",
             action == 1 ? "abort" : action == 3 ? "hang, interrupts off" : "hang", stage, safemode_dbg.count);
    if (action == 1) abort();
    if (action == 3) portDISABLE_INTERRUPTS();
    for (volatile uint32_t spin = 0;; spin++) {
    }
}
#endif
