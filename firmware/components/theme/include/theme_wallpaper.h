/*
 * The wallpaper selection theme-fw keeps for the active profile, for the component that draws it (imaging-fw):
 * docs/contracts/imaging/README.md "Seams this contract uses" (theme amendment T2, docs/contracts/theme/README.md).
 * Implemented in theme_core.c from its selection state; the consumer component REQUIRES theme.
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>

/** The active profile's selected wallpaper (theme contract "Wallpaper keys"): true and its SHA-256, or false when
 *  none is selected (dbg.theme "wp" null). Any task. */
bool theme_wallpaper_selected(uint8_t sha[32]);
/** Changes whenever the selection changes (activation, rotation step, an entry skipped). Any task. */
uint32_t theme_wallpaper_gen(void);
