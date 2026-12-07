// Reference app: only exists so that the linker keeps the same library code as
// the target firmware.  The real API surface is pulled in through undefs.txt.
#include <stdio.h>
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "esp_log.h"
#include "nvs_flash.h"

static const char *TAG = "example";

void app_main(void)
{
    ESP_ERROR_CHECK(nvs_flash_init());
    ESP_LOGI(TAG, "reference build");
    while (1) {
        vTaskDelay(pdMS_TO_TICKS(1000));
    }
}
