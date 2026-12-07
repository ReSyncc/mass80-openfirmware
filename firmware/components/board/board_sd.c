#include "board.h"
#include "esp_check.h"
#include "esp_log.h"
#include "esp_vfs_fat.h"
#include "driver/sdmmc_host.h"
#include "sdmmc_cmd.h"

static const char *TAG = "board.sd";
static sdmmc_card_t *s_card;

/* Test builds: the safemode component's crash/hang injection point (stage 2, SAFEMODE_DBG_SD_MOUNT in safemode.h).
 * A weak reference, so board does not depend on safemode; NULL in every other build. */
extern void safemode_debug_point(int stage) __attribute__((weak));

esp_err_t board_sd_mount(void)
{
    if (s_card) return ESP_OK;
    sdmmc_host_t host = SDMMC_HOST_DEFAULT();
    host.slot = SDMMC_HOST_SLOT_0;
    host.max_freq_khz = SDMMC_FREQ_HIGHSPEED;

    /* LDO channel 4 at a fixed 3.3 V -- the vendor's way (esp_ldo_acquire_channel, no sd_pwr_ctrl: FINDINGS 10.3 row
     * 16). Usually already on: the safe-mode decision turned it on for the M-Panel contacts (board_ldo.c). No
     * pwr_ctrl_handle, so the host never switches the IO voltage: 3.3 V signalling, default / high speed. */
    ESP_RETURN_ON_ERROR(board_ldo_vo4_acquire(), TAG, "SD LDO");
    host.pwr_ctrl_handle = NULL;
    if (safemode_debug_point) safemode_debug_point(2); /* during the mount: card powered, not yet initialised */

    sdmmc_slot_config_t slot = SDMMC_SLOT_CONFIG_DEFAULT();
    slot.width = 4;
    slot.clk = BOARD_SD_CLK_GPIO;
    slot.cmd = BOARD_SD_CMD_GPIO;
    slot.d0 = BOARD_SD_D0_GPIO;
    slot.d1 = BOARD_SD_D1_GPIO;
    slot.d2 = BOARD_SD_D2_GPIO;
    slot.d3 = BOARD_SD_D3_GPIO;

    const esp_vfs_fat_sdmmc_mount_config_t mount_cfg = {
        .format_if_mount_failed = false, /* never touch the user's card contents */
        .max_files = 8,
        .allocation_unit_size = 16 * 1024,
    };
    esp_err_t err = esp_vfs_fat_sdmmc_mount(BOARD_SD_MOUNT_POINT, &host, &slot, &mount_cfg, &s_card);
    if (err != ESP_OK) {
        s_card = NULL;
        ESP_LOGW(TAG, "no SD card mounted (%s)", esp_err_to_name(err));
        return err;
    }
    ESP_LOGI(TAG, "SD card mounted at %s (%llu MB)", BOARD_SD_MOUNT_POINT,
             (unsigned long long)s_card->csd.capacity * s_card->csd.sector_size / (1024 * 1024));
    return ESP_OK;
}

bool board_sd_mounted(void) { return s_card != NULL; }

void board_sd_usage(uint64_t *total, uint64_t *free_bytes)
{
    *total = 0;
    *free_bytes = 0;
    if (s_card) esp_vfs_fat_info(BOARD_SD_MOUNT_POINT, total, free_bytes);
}
