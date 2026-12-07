idf_component_register(
    SRCS main.c
    PRIV_REQUIRES board boot ui services m80link m80reg appstate safemode espressif__esp_lvgl_port esp_lcd log
)

# The unit's 2nd-stage bootloader arms the RTC watchdog with a 9 s RESET_RTC stage; ESP-IDF's start-up disarms it
# unless CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE is set, and then nothing in m80fw would feed it within 9 s of reset
# (re/FINDINGS.md 10.2 (g), 10.3 row 15). Refuse such a configuration (components/safemode checks it again in C).
if(CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE)
    message(FATAL_ERROR "CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE is set: the MASS80's bootloader starts a 9 s RTC "
                        "watchdog that m80fw relies on ESP-IDF to stop -- remove the option (docs/contracts/hw-align B7)")
endif()
