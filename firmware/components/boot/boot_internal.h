/* Shared between boot_esp.c (signals, NVS, restarts, dbg.boot) and boot_screen.c (LVGL). Device only. */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "boot_core.h"

uint32_t boot_now_ms(void);
/* The core's lock (a spinlock: never log or block while holding it). */
void boot_lock(void);
void boot_unlock(void);
/* A consistent view of the core at the current time. */
void boot_view_now(boot_view_t *v);

/* The built-in theme whose id is stored in NVS (Graphite if none / unknown); remembers what was read for dbg.boot. */
const ui_builtin_theme_t *boot_theme_read(void);
/* What boot_theme_read() found: the stored text (NULL if none could be read). */
const char *boot_theme_stored(void);

/* boot_screen.c */
bool boot_screen_is_up(void);           /* the start-up screen was drawn this boot (its timer exists) */
bool boot_screen_on_lvgl_task(void);    /* the caller is the LVGL task */
void boot_screen_kick(void);            /* have the screen's timer run now (restart look) */
void boot_screen_poke(void);            /* wake the LVGL task: the view may have changed (any task, never blocks) */
void boot_screen_restart_here(void);    /* draw the restart look now: on the LVGL task, LVGL lock held */
extern volatile bool boot_restart_drawn; /* the restart look is on the panel */
extern volatile bool boot_home_drawn;    /* the cut to Home has been drawn */
