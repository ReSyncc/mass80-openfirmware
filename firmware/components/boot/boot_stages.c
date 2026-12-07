/*
 * The five built-in start-up stages (design/screens/keyboard/boot.md "Stages": order, id, stage line). Where each
 * begins and ends in the real start-up is listed in boot_stage.h; main.c signals them, except "profile", which the
 * profile component signals around its boot activation (profile_boot, M80_PHASE_SETTINGS 900).
 *
 * Portable: compiled into the host tests too, which check the list (test_host/test_boot_core.c).
 */
#include "boot_stage.h"

M80_BOOT_STAGE(display, .order = 100, .name = "STARTING THE SCREEN");
M80_BOOT_STAGE(storage, .order = 200, .name = "READING THE CARD");
M80_BOOT_STAGE(settings, .order = 300, .name = "LOADING SETTINGS");
M80_BOOT_STAGE(profile, .order = 400, .name = "LOADING PROFILE");
M80_BOOT_STAGE(screens, .order = 500, .name = "DRAWING THE SCREENS");
