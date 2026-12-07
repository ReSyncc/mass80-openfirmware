/*
 * deck on the device: what deck_esp.c (the core's ops, the card, the link, the hooks, the two tasks) shares with
 * deck_screen.c (the Quick Actions page). Not portable (ESP-IDF underneath); not a seam: nothing outside this component
 * includes it.
 */
#pragma once
#include "deck_internal.h"

/** The SD card through the VFS (paths from the card's root; POSIX open / read of 32 KiB, so FatFs reads whole sectors
 *  straight into the buffer and releases the volume between reads), file buffers 128-byte aligned in PSRAM (the card's
 *  DMA writes them in place). The deck worker task's (icons, the clean-up's reading) and the clean-up's removals on
 *  the link task; never the LVGL task. */
extern const deck_fs_t DECK_CARD;

/** The page's icon cache: slots on the LVGL task, loads on the deck worker task ("deck_io"). Allocated in PSRAM at boot
 *  (before the UI exists), never NULL afterwards. */
extern deck_icons_t *deck_icon_cache;

/** Uptime in ms (esp_timer), the core's clock. */
uint32_t deck_now_ms(void);

/* deck_screen.c */
/** A slot's file is about to be freed (deck_icon_cache's drop): LVGL's cache entry for its descriptor goes. LVGL task. */
void deck_screen_icon_dropped(void *ctx, int slot);
/** For dbg.deck_io (any task): tiles of the page shown whose icon file is not loaded yet, and the least free stack the
 *  LVGL task has had (bytes; 0 before the page's first refresh). */
void deck_screen_stats(uint32_t *loading, uint32_t *lvgl_stack_free);
