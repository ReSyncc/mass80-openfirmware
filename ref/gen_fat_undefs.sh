#!/bin/sh
# Runs INSIDE the idf container: list every global/weak function of the component
# libraries the target is known to use (+ float libm) so that a "fat" reference link
# keeps all of them.   usage: gen_fat_undefs.sh [builddir] > undefs_fat.txt
B=${1:-build_og}
LIBS="app_update esp_app_format esp_common esp_driver_gpio esp_driver_i2c esp_driver_jpeg esp_driver_ledc
esp_driver_sdmmc esp_driver_uart esp_driver_usb_serial_jtag esp_hw_support esp_lcd esp_mm esp_partition
esp_pm esp_psram esp_ringbuf esp_rom esp_system esp_timer espcoredump fatfs freertos hal heap json log
newlib nvs_flash pthread riscv sdmmc soc spi_flash vfs driver usb
espressif__esp_lcd_st7701 espressif__esp_lcd_touch espressif__esp_lcd_touch_ft5x06 espressif__esp_lvgl_port
espressif__esp_tinyusb espressif__tinyusb lvgl__lvgl"
{
  for l in $LIBS; do
    a="$B/esp-idf/$l/lib$l.a"
    case $l in
      driver) keep='^i2c\.c\.obj:' ;;
      usb) keep='^usb_phy\.c\.obj:' ;;
      espressif__tinyusb) keep='^(tusb|tusb_fifo|usbd|usbd_control|cdc_device|dcd_dwc2|dwc2_common)\.c\.obj:' ;;
      espressif__esp_tinyusb) keep='^(tinyusb|tusb_tasks|descriptors_control|usb_descriptors|cdc|tusb_cdc_acm|vfs_tinyusb)\.c\.obj:' ;;
      *) keep='\.obj:' ;;
    esac
    riscv32-esp-elf-nm -g --defined-only "$a" 2>/dev/null | awk -v keep="$keep" '
      /\.obj:$/ { on = ($0 ~ keep) ; next }
      on && ($2=="T"||$2=="W") { print "-u " $3 }'
  done
  LM=$(riscv32-esp-elf-gcc -march=rv32imafc_zicsr_zifencei -mabi=ilp32f -print-file-name=libm.a)
  riscv32-esp-elf-nm -g --defined-only "$LM" 2>/dev/null | awk '$2=="T"{print "-u " $3}' | grep -E -- '-u [a-z0-9_]*f$|__ieee754_|__kernel_'
  cat main/undefs.txt
} | sort -u
