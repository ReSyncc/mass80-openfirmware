#include "board.h"
#include "driver/gpio.h"
#include "esp_check.h"
#include "esp_log.h"
#include "esp_ldo_regulator.h"
#include "esp_lcd_mipi_dsi.h"
#include "esp_lcd_panel_commands.h"
#include "esp_lcd_panel_io.h"
#include "esp_lcd_panel_ops.h"
#include "esp_lcd_st7701.h"
#include "esp_rom_sys.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

static const char *TAG = "board.lcd";
static esp_lcd_panel_handle_t s_panel;
static esp_lcd_panel_io_handle_t s_io;
static void *s_fb;
static volatile bool s_dcs_sleep;      /* dbg.panel_sleep: use DCS display off + sleep in (default: backlight only) */
static bool s_dcs_asleep;              /* the panel was put to sleep with DCS: waking it needs reset + init */

/* The stock firmware's vendor init table, regenerated from re/st7701_init_capture.json by gen_st7701_init.py. */
static const st7701_lcd_init_cmd_t s_vendor_init[] = {
#include "st7701_vendor_init.inc"
};
#define VENDOR_INIT_N (sizeof s_vendor_init / sizeof s_vendor_init[0])

/* RESX (GPIO27, active low): low for BOARD_LCD_RST_LOW_MS, then BOARD_LCD_RST_WAIT_MS before the first command
 * (board_pins.h has the vendor's timing). The pin is configured once, on the first pulse: gpio_config() on GPIO27 --
 * an FSLS PHY 1 pad -- also clears USB_WRAP's pad enable (gpio_ll_func_sel), harmless before TinyUSB starts (it
 * enables the pad again, as after the vendor's identical set-up) but not on a wake while the CDC link is running. */
static void lcd_reset_pulse(void)
{
    static bool configured;
    gpio_set_level(BOARD_LCD_RST_GPIO, 0);   /* latch first: the line goes low the moment the pin becomes an output */
    if (!configured) {
        const gpio_config_t rst = { .pin_bit_mask = 1ULL << BOARD_LCD_RST_GPIO, .mode = GPIO_MODE_OUTPUT };
        gpio_config(&rst);
        configured = true;
    }
    esp_rom_delay_us(BOARD_LCD_RST_LOW_MS * 1000);
    gpio_set_level(BOARD_LCD_RST_GPIO, 1);
    vTaskDelay(pdMS_TO_TICKS(BOARD_LCD_RST_WAIT_MS) + 1);   /* + 1: a tick delay can end up to a tick early */
}

/* What esp_lcd_st7701's panel init sends to a freshly reset panel -- command page 0, MADCTL (RGB order), COLMOD
 * (16 bpp), the vendor table with its delays (sleep-out ... display on) -- without its ID read and without starting
 * the DPI stream again (it is still running). For the wake from a DCS sleep. */
static esp_err_t lcd_send_init(void)
{
    static const uint8_t page0[] = { 0x77, 0x01, 0x00, 0x00, 0x00 };
    static const uint8_t madctl[] = { 0x00 }, colmod[] = { 0x55 };
    ESP_RETURN_ON_ERROR(esp_lcd_panel_io_tx_param(s_io, 0xFF, page0, sizeof page0), TAG, "page 0");
    ESP_RETURN_ON_ERROR(esp_lcd_panel_io_tx_param(s_io, LCD_CMD_MADCTL, madctl, 1), TAG, "MADCTL");
    ESP_RETURN_ON_ERROR(esp_lcd_panel_io_tx_param(s_io, LCD_CMD_COLMOD, colmod, 1), TAG, "COLMOD");
    for (size_t i = 0; i < VENDOR_INIT_N; i++) {
        const st7701_lcd_init_cmd_t *c = &s_vendor_init[i];
        ESP_RETURN_ON_ERROR(esp_lcd_panel_io_tx_param(s_io, c->cmd, c->data, c->data_bytes), TAG, "init table");
        if (c->delay_ms) vTaskDelay(pdMS_TO_TICKS(c->delay_ms));
    }
    return ESP_OK;
}

esp_err_t board_display_init(esp_lcd_panel_io_handle_t *out_io, esp_lcd_panel_handle_t *out_panel)
{
    /* GPIO20 low, the first thing both vendor builds do in app_main (board_pins.h) */
    gpio_set_level(BOARD_REFRESH_MON_GPIO, 0);
    const gpio_config_t mon = { .pin_bit_mask = 1ULL << BOARD_REFRESH_MON_GPIO, .mode = GPIO_MODE_OUTPUT };
    gpio_config(&mon);

    /* MIPI D-PHY supply from an internal LDO channel; must be up before the DSI bus is created. */
    static esp_ldo_channel_handle_t s_phy_ldo;
    esp_ldo_channel_config_t ldo_cfg = {
        .chan_id = BOARD_MIPI_PHY_LDO_CHAN,
        .voltage_mv = BOARD_MIPI_PHY_LDO_MV,
    };
    ESP_RETURN_ON_ERROR(esp_ldo_acquire_channel(&ldo_cfg, &s_phy_ldo), TAG, "MIPI PHY LDO");

    esp_lcd_dsi_bus_handle_t bus;
    esp_lcd_dsi_bus_config_t bus_cfg = {
        .bus_id = 0,
        .num_data_lanes = BOARD_MIPI_DSI_LANES,
        .phy_clk_src = MIPI_DSI_PHY_CLK_SRC_DEFAULT,
        .lane_bit_rate_mbps = BOARD_MIPI_DSI_LANE_MBPS,
    };
    ESP_RETURN_ON_ERROR(esp_lcd_new_dsi_bus(&bus_cfg, &bus), TAG, "DSI bus");

    esp_lcd_panel_io_handle_t io;
    esp_lcd_dbi_io_config_t dbi_cfg = { .virtual_channel = 0, .lcd_cmd_bits = 8, .lcd_param_bits = 8 };
    ESP_RETURN_ON_ERROR(esp_lcd_new_panel_io_dbi(bus, &dbi_cfg, &io), TAG, "DBI IO");

    static const esp_lcd_dpi_panel_config_t dpi_cfg = {
        .virtual_channel = 0,
        .dpi_clk_src = MIPI_DSI_DPI_CLK_SRC_DEFAULT,
        .dpi_clock_freq_mhz = BOARD_DPI_CLK_MHZ,
        .pixel_format = LCD_COLOR_PIXEL_FORMAT_RGB565,
        .num_fbs = 1,
        .video_timing = {
            .h_size = BOARD_LCD_H_RES,
            .v_size = BOARD_LCD_V_RES,
            .hsync_pulse_width = BOARD_DPI_HSYNC,
            .hsync_back_porch = BOARD_DPI_HBP,
            .hsync_front_porch = BOARD_DPI_HFP,
            .vsync_pulse_width = BOARD_DPI_VSYNC,
            .vsync_back_porch = BOARD_DPI_VBP,
            .vsync_front_porch = BOARD_DPI_VFP,
        },
        .flags.use_dma2d = true,
    };
    st7701_vendor_config_t vendor = {
        .init_cmds = s_vendor_init,
        .init_cmds_size = VENDOR_INIT_N,
        .mipi_config = { .dsi_bus = bus, .dpi_config = &dpi_cfg },
        .flags.use_mipi_interface = 1,
    };
    esp_lcd_panel_dev_config_t dev_cfg = {
        .reset_gpio_num = -1,               /* RESX is pulsed here (lcd_reset_pulse), never by the driver */
        .rgb_ele_order = LCD_RGB_ELEMENT_ORDER_RGB,
        .bits_per_pixel = BOARD_LCD_BITS_PER_PIXEL,
        .vendor_config = &vendor,
    };
    esp_lcd_panel_handle_t panel;
    ESP_RETURN_ON_ERROR(esp_lcd_new_panel_st7701(io, &dev_cfg, &panel), TAG, "ST7701 panel");
    /* Hardware reset on every boot, as the vendor does after creating the panel: without it the panel would start
     * from whatever RESX floated to at power-up, and keep its state across esp_restart() and every other chip reset
     * (FINDINGS 10.3 row 1). esp_lcd_panel_reset() is never called: without a reset GPIO it would send SWRESET. */
    lcd_reset_pulse();
    ESP_RETURN_ON_ERROR(esp_lcd_panel_init(panel), TAG, "panel init");
    ESP_LOGI(TAG, "ST7701 %dx%d up (%u vendor init commands)", BOARD_LCD_H_RES, BOARD_LCD_V_RES,
             (unsigned)VENDOR_INIT_N);
    *out_io = io;
    *out_panel = panel;
    s_io = io;
    s_panel = panel;
    s_dcs_asleep = false;
    void *fb = NULL;
    if (esp_lcd_dpi_panel_get_frame_buffer(panel, 1, &fb) == ESP_OK) s_fb = fb;
    return ESP_OK;
}

void board_display_set_dcs_sleep(bool on)
{
    s_dcs_sleep = on;
    ESP_LOGI(TAG, "display off path: %s", on ? "backlight + DCS display off / sleep in" : "backlight only");
}

bool board_display_dcs_sleep(void) { return s_dcs_sleep; }

esp_err_t board_display_sleep(bool sleep)
{
    ESP_RETURN_ON_FALSE(s_panel, ESP_ERR_INVALID_STATE, TAG, "no panel");
    if (sleep) {
        if (!s_dcs_sleep || s_dcs_asleep) return ESP_OK;  /* backlight only: the panel keeps refreshing */
        ESP_RETURN_ON_ERROR(esp_lcd_panel_disp_on_off(s_panel, false), TAG, "display off");
        ESP_RETURN_ON_ERROR(esp_lcd_panel_disp_sleep(s_panel, true), TAG, "sleep in"); /* the driver waits 100 ms */
        s_dcs_asleep = true;
    } else {
        if (!s_dcs_asleep) return ESP_OK;                 /* (whatever the switch says now: how it was put to sleep) */
        /* reset + the whole init sequence instead of a bare sleep-out: the panel then starts from a known state */
        lcd_reset_pulse();
        ESP_RETURN_ON_ERROR(lcd_send_init(), TAG, "re-init");
        s_dcs_asleep = false;
    }
    return ESP_OK;
}

const uint16_t *board_display_framebuffer(void) { return (const uint16_t *)s_fb; }
